//! Transactional settings with per-key sliding/absolute caching (07 §Behaviours).
use crate::{Encryptor, entities::settings};
use futures::future::BoxFuture;
use lingarr_core::{
    error::{LingarrError, Result},
    settings::{SettingChanged, SettingsMap, SettingsStore, is_known_key},
};
use sea_orm::{
    ActiveModelTrait, DatabaseConnection, DbBackend, EntityTrait, IntoActiveModel, QuerySelect,
    Set, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SLIDING: Duration = Duration::from_secs(30 * 60);
const ABSOLUTE: Duration = Duration::from_secs(60 * 60);
struct Cached {
    value: String,
    inserted: Instant,
    accessed: Instant,
}
#[derive(Default)]
struct Cache {
    entries: HashMap<String, Cached>,
    generations: HashMap<String, u64>,
}
impl Cache {
    fn generation(&self, key: &str) -> u64 {
        self.generations.get(key).copied().unwrap_or_default()
    }

    fn populate(&mut self, key: &str, generation: u64, value: &str) {
        if self.generation(key) == generation {
            let now = Instant::now();
            self.entries.insert(
                key.into(),
                Cached {
                    value: value.into(),
                    inserted: now,
                    accessed: now,
                },
            );
        }
    }

    fn invalidate(&mut self, key: &str) {
        *self.generations.entry(key.into()).or_default() += 1;
        self.entries.remove(key);
    }
}
impl Cached {
    fn valid(&self, now: Instant) -> bool {
        now.duration_since(self.inserted) < ABSOLUTE && now.duration_since(self.accessed) < SLIDING
    }
}

/// Share clones of one store across callers. Reads and writes coordinate cache
/// population with commit/invalidation, so an in-flight read cannot cache stale data.
#[derive(Clone)]
pub struct DbSettingsStore {
    db: DatabaseConnection,
    encryptor: Encryptor,
    cache: Arc<Mutex<Cache>>,
}
impl DbSettingsStore {
    pub fn new(db: DatabaseConnection, encryptor: Encryptor) -> Self {
        Self {
            db,
            encryptor,
            cache: Arc::new(Mutex::new(Cache::default())),
        }
    }
    async fn read(&self, key: &str) -> Result<Option<String>> {
        let generation = {
            let mut cache = self.cache.lock().expect("settings cache poisoned");
            let now = Instant::now();
            if let Some(cached) = cache.entries.get_mut(key).filter(|entry| entry.valid(now)) {
                cached.accessed = now;
                return Ok(Some(cached.value.clone()));
            }
            cache.entries.remove(key);
            cache.generation(key)
        };
        let value = settings::Entity::find_by_id(key)
            .one(&self.db)
            .await
            .map_err(LingarrError::database)?
            .map(|row| row.value);
        if let Some(value) = &value {
            self.cache
                .lock()
                .expect("settings cache poisoned")
                .populate(key, generation, value);
        }
        Ok(value)
    }
    async fn write(
        &self,
        values: &SettingsMap,
        compare_plain: bool,
    ) -> Result<Vec<SettingChanged>> {
        for key in values.keys() {
            if !is_known_key(key) {
                return Err(LingarrError::UnknownSetting(key.clone()));
            }
        }
        let tx = self
            .db
            .begin_with_options(TransactionOptions {
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .map_err(LingarrError::database)?;
        let mut changes = Vec::new();
        for (key, value) in values {
            let mut query = settings::Entity::find_by_id(key);
            if self.db.get_database_backend() == DbBackend::Postgres {
                query = query.lock_exclusive();
            }
            let old = query
                .one(&tx)
                .await
                .map_err(LingarrError::database)?
                .ok_or_else(|| LingarrError::UnknownSetting(key.clone()))?;
            let differs = if compare_plain {
                self.encryptor.decrypt(key, &old.value).unwrap_or_default()
                    != self.encryptor.decrypt(key, value).unwrap_or_default()
            } else {
                old.value != *value
            };
            if differs {
                changes.push(SettingChanged {
                    key: key.clone(),
                    previous: old.value.clone(),
                });
            }
            let mut active = old.into_active_model();
            active.value = Set(value.clone());
            active.update(&tx).await.map_err(LingarrError::database)?;
        }
        tx.commit().await.map_err(LingarrError::database)?;
        let mut cache = self.cache.lock().expect("settings cache poisoned");
        for key in values.keys() {
            cache.invalidate(key);
        }
        Ok(changes)
    }
}
impl SettingsStore for DbSettingsStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(self.read(key))
    }
    fn get_many<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>> {
        Box::pin(async move {
            let mut result = SettingsMap::new();
            for key in keys {
                if let Some(value) = self.read(key).await? {
                    result.insert((*key).into(), value);
                }
            }
            Ok(result)
        })
    }
    fn set<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>> {
        Box::pin(async move {
            Ok(self
                .write(&[(key.into(), value.into())].into(), false)
                .await?
                .into_iter()
                .next())
        })
    }
    fn set_many<'a>(
        &'a self,
        values: &'a SettingsMap,
    ) -> BoxFuture<'a, Result<Vec<SettingChanged>>> {
        Box::pin(self.write(values, false))
    }
    fn get_decrypted<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<String>>> {
        Box::pin(async move {
            Ok(self
                .read(key)
                .await?
                .map(|value| self.encryptor.decrypt(key, &value).unwrap_or_default()))
        })
    }
    fn get_many_decrypted<'a>(&'a self, keys: &'a [&'a str]) -> BoxFuture<'a, Result<SettingsMap>> {
        Box::pin(async move {
            let mut result = SettingsMap::new();
            for key in keys {
                if let Some(value) = self.get_decrypted(key).await? {
                    result.insert((*key).into(), value);
                }
            }
            Ok(result)
        })
    }
    fn set_encrypted<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<Option<SettingChanged>>> {
        Box::pin(async move {
            if !is_known_key(key) {
                return Err(LingarrError::UnknownSetting(key.into()));
            }
            let encrypted = self.encryptor.encrypt(value)?;
            Ok(self
                .write(&[(key.into(), encrypted)].into(), true)
                .await?
                .into_iter()
                .next())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 07 §Behaviours: an older in-flight read cannot refill an invalidated key.
    #[test]
    fn cache_generation_rejects_stale_reads() {
        let mut cache = Cache::default();
        let generation = cache.generation("theme");
        cache.populate("locale", cache.generation("locale"), "en");
        cache.invalidate("theme");
        cache.populate("theme", generation, "old");
        assert!(!cache.entries.contains_key("theme"));
        cache.populate("theme", cache.generation("theme"), "new");
        // Even an old read finishing after a newer read must not overwrite it.
        cache.populate("theme", generation, "old");
        assert_eq!(cache.entries["theme"].value, "new");
        assert_eq!(cache.entries["locale"].value, "en");
    }

    // 07 §Behaviours: sliding access does not extend the absolute lifetime.
    #[test]
    fn cache_lifetimes() {
        let start = Instant::now();
        let mut cached = Cached {
            value: "a".into(),
            inserted: start,
            accessed: start,
        };
        assert!(cached.valid(start + SLIDING - Duration::from_nanos(1)));
        assert!(!cached.valid(start + SLIDING));
        cached.accessed = start + Duration::from_secs(3500);
        assert!(cached.valid(start + ABSOLUTE - Duration::from_nanos(1)));
        assert!(!cached.valid(start + ABSOLUTE));
    }
}
