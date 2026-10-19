//! Migrations, settings, service recovery and the server/worker lifecycle (04).

pub(crate) mod db;
pub mod overrides;

use crate::{app::AppState, config::Config};
use anyhow::{Context, Result};
use lingarr_core::settings::{self, SettingsStore};

pub async fn initialize(config: Config) -> Result<AppState> {
    initialize_with_lookup(config, |key| std::env::var(key).ok()).await
}

async fn initialize_with_lookup(
    config: Config,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<AppState> {
    let connection = db::connect(config.database.clone())
        .await
        .context("Database connection failed; startup aborted")?;
    tracing::info!("Applying database migrations");
    if let Err(error) = db::migrate(&connection).await {
        tracing::error!(%error, "Database migration failed; startup aborted");
        return Err(error).context("Database migration failed; startup aborted");
    }
    let store = db::settings(&connection, &config.encryption_keys)
        .await
        .context("Unable to initialize encrypted settings store")?;
    initialize_settings(store.as_ref(), lookup, |path| std::fs::read_to_string(path)).await?;
    AppState::new(config, connection, store).await
}

/// Runs against real persisted settings in production and core's in-memory store in
/// unit tests. The file reader and env lookup are injected for deterministic tests.
pub async fn initialize_settings(
    store: &dyn SettingsStore,
    lookup: impl Fn(&str) -> Option<String>,
    read_file: impl Fn(&str) -> std::io::Result<String>,
) -> Result<()> {
    if let Some(raw) = store.get(settings::SERVICE_TYPE).await? {
        let normalized = settings::service_types_json(&settings::parse_service_types(&raw));
        store.set(settings::SERVICE_TYPE, &normalized).await?;
    }
    let keys: Vec<_> = overrides::ENV_SETTINGS
        .iter()
        .map(|(_, key)| *key)
        .collect();
    let existing = store.get_many(&keys).await?;
    let existing_keys: Vec<_> = existing.keys().map(String::as_str).collect();
    let plan = overrides::plan_overrides(lookup, read_file, &existing_keys);
    overrides::apply_overrides(store, &plan).await?;
    for (url, key, completed) in [
        (
            settings::RADARR_URL,
            settings::RADARR_API_KEY,
            settings::RADARR_SETTINGS_COMPLETED,
        ),
        (
            settings::SONARR_URL,
            settings::SONARR_API_KEY,
            settings::SONARR_SETTINGS_COMPLETED,
        ),
    ] {
        // Ciphertext is nonempty even for an undecryptable key: test plaintext.
        if store.get(url).await?.is_some_and(|v| !v.is_empty())
            && store
                .get_decrypted(key)
                .await?
                .is_some_and(|v| !v.is_empty())
            && store.get(completed).await?.is_some()
        {
            store.set(completed, "true").await?;
        }
    }
    Ok(())
}

/// Register schedules, remove orphaned runs, then recover requests before workers.
/// 04 §Startup sequence; the listener must not accept translation traffic yet.
pub async fn prepare_jobs(state: &AppState) -> Result<()> {
    use lingarr_core::jobs::JobQueue;
    lingarr_translation::automation::recurring::register_recurring(
        state.settings.as_ref(),
        state.queue.as_ref(),
    )
    .await;
    state.queue.delete_orphaned_processing().await?;
    state.requests.recover().await?;
    Ok(())
}

pub fn start_jobs(
    state: &AppState,
    shutdown: tokio_util::sync::CancellationToken,
) -> tokio::task::JoinHandle<()> {
    lingarr_jobs::JobRunner::new(
        state.db.as_ref().clone(),
        state.queue.clone(),
        state.registry.clone(),
        state.events.clone(),
        state.config.max_concurrent_jobs,
    )
    .start(shutdown)
}

/// 04 §Startup sequence: recovery completes before HTTP traffic or worker claims.
/// Shutdown interrupts workers and bounds draining, including long-lived SSE clients.
pub async fn serve(
    state: AppState,
    listener: tokio::net::TcpListener,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<()> {
    prepare_jobs(&state).await?;
    let stop = state.shutdown.clone();
    let _cancel_on_drop = stop.clone().drop_guard();
    let runner = start_jobs(&state, stop.clone());
    let server = axum::serve(listener, crate::app::router(state))
        .with_graceful_shutdown(stop.clone().cancelled_owned())
        .into_future();
    tokio::pin!(server);
    let result = tokio::select! {
        result = &mut server => result.context("HTTP server failed"),
        () = shutdown => {
            stop.cancel();
            match tokio::time::timeout(std::time::Duration::from_secs(35), &mut server).await {
                Ok(result) => result.context("HTTP server failed"),
                Err(_) => { tracing::warn!("HTTP shutdown drain timed out"); Ok(()) }
            }
        }
    };
    stop.cancel();
    runner.await.context("Job runner task failed")?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::ConnectionTrait;
    use settings::InMemorySettingsStore;

    // 04 §Startup sequence step 2: normalize stored values before env overrides.
    #[tokio::test]
    async fn normalizes_then_overrides() {
        for (raw, expected) in [
            ("libretranslate", r#"["openai"]"#),
            ("", r#"["openai"]"#),
            ("[malformed", r#"["openai"]"#),
            ("[]", r#"["openai"]"#),
            ("anthropic", r#"["anthropic"]"#),
            (r#"["deepl","gemini"]"#, r#"["gemini"]"#),
        ] {
            let store = InMemorySettingsStore::new().with(&[(settings::SERVICE_TYPE, raw)]);
            initialize_settings(&store, |_| None, |_| unreachable!())
                .await
                .unwrap();
            assert_eq!(
                store.get(settings::SERVICE_TYPE).await.unwrap().as_deref(),
                Some(expected)
            );
            initialize_settings(
                &store,
                |key| (key == "SERVICE_TYPE").then(|| "deepseek".into()),
                |_| unreachable!(),
            )
            .await
            .unwrap();
            assert_eq!(
                store.get(settings::SERVICE_TYPE).await.unwrap().as_deref(),
                Some(r#"["deepseek"]"#)
            );
        }
    }

    // 04 §Startup sequence step 2c; 09 Q23: both nonempty, decrypted credentials.
    #[tokio::test]
    async fn integration_completion() {
        for (url_key, api_key, completed) in [
            (
                settings::RADARR_URL,
                settings::RADARR_API_KEY,
                settings::RADARR_SETTINGS_COMPLETED,
            ),
            (
                settings::SONARR_URL,
                settings::SONARR_API_KEY,
                settings::SONARR_SETTINGS_COMPLETED,
            ),
        ] {
            for (url, key, expected) in [
                ("", "", false),
                ("url", "", false),
                ("", "secret", false),
                ("url", "secret", true),
            ] {
                let store = InMemorySettingsStore::new().with(&[(url_key, url), (api_key, key)]);
                initialize_settings(&store, |_| None, |_| unreachable!())
                    .await
                    .unwrap();
                assert_eq!(store.get_bool(completed).await.unwrap(), expected);
            }
            let store = InMemorySettingsStore::new().with(&[(url_key, "url")]);
            store.set(api_key, "corrupt-ciphertext").await.unwrap();
            initialize_settings(&store, |_| None, |_| unreachable!())
                .await
                .unwrap();
            assert!(!store.get_bool(completed).await.unwrap());
        }
        let store = InMemorySettingsStore::new();
        initialize_settings(
            &store,
            |name| match name {
                "RADARR_URL" => Some("url".into()),
                "RADARR_API_KEY" => Some("secret".into()),
                _ => None,
            },
            |_| unreachable!(),
        )
        .await
        .unwrap();
        assert!(
            store
                .get_bool(settings::RADARR_SETTINGS_COMPLETED)
                .await
                .unwrap()
        );
        // Existing completion flags aren't reset when credentials are cleared.
        store.set(settings::RADARR_URL, "").await.unwrap();
        initialize_settings(&store, |_| None, |_| unreachable!())
            .await
            .unwrap();
        assert!(
            store
                .get_bool(settings::RADARR_SETTINGS_COMPLETED)
                .await
                .unwrap()
        );
    }

    // 08 §Deployment: unreachable database aborts startup before any listener exists.
    #[tokio::test]
    async fn database_failure_aborts_startup() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("not-a-directory");
        std::fs::write(&path, "file").unwrap();
        let config = Config::from_lookup(|key| {
            (key == "SQLITE_DB_PATH").then(|| path.join("app.db").to_str().unwrap().into())
        })
        .unwrap();
        let error = initialize_with_lookup(config, |_| None)
            .await
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("Database connection failed; startup aborted")
        );
    }

    // 08 §Deployment: migration errors abort before key initialization and serving.
    #[tokio::test]
    async fn migration_failure_aborts_startup() {
        let temp = tempfile::tempdir().unwrap();
        let config = Config::from_lookup(|key| match key {
            "SQLITE_DB_PATH" => Some(temp.path().join("app.db").to_str().unwrap().into()),
            "ENCRYPTION_KEYS" => Some(temp.path().join("keys").to_str().unwrap().into()),
            _ => None,
        })
        .unwrap();
        let connection = db::connect(config.database.clone()).await.unwrap();
        connection
            .execute_unprepared("CREATE TABLE settings (unexpected INTEGER)")
            .await
            .unwrap();
        connection.close().await.unwrap();
        let error = initialize_with_lookup(config, |_| None)
            .await
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("Database migration failed; startup aborted")
        );
        assert!(!temp.path().join("keys").exists());
    }

    // 04 §Startup sequence steps 1–2; 07 §Settings catalogue: real migration/seeds.
    #[tokio::test]
    async fn sqlite_migrates_seeds_and_applies_overrides() {
        let temp = tempfile::tempdir().unwrap();
        let config = Config::from_lookup(|key| match key {
            "SQLITE_DB_PATH" => Some(temp.path().join("app.db").to_str().unwrap().into()),
            "ENCRYPTION_KEYS" => Some(temp.path().join("keys").to_str().unwrap().into()),
            "WEB_ROOT" => Some(temp.path().join("none").to_str().unwrap().into()),
            _ => None,
        })
        .unwrap();
        let state = initialize_with_lookup(config.clone(), |_| None)
            .await
            .unwrap();
        for &(key, default) in settings::DEFAULTS {
            assert_eq!(
                state.settings.get(key).await.unwrap().as_deref(),
                Some(default),
                "{key}"
            );
        }
        // Persist a legacy provider chain, then run the entire startup sequence again.
        state
            .settings
            .set(settings::SERVICE_TYPE, "libretranslate")
            .await
            .unwrap();
        state.db.as_ref().clone().close().await.unwrap();
        drop(state);
        let state = initialize_with_lookup(config.clone(), |key| match key {
            "RADARR_URL" => Some("radarr-url".into()),
            "SONARR_URL" => Some("url".into()),
            "SONARR_API_KEY" => Some("secret".into()),
            _ => None,
        })
        .await
        .unwrap();
        assert!(
            state
                .settings
                .get_bool(settings::SONARR_SETTINGS_COMPLETED)
                .await
                .unwrap()
        );
        assert_eq!(
            state
                .settings
                .get_decrypted(settings::SONARR_API_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some("secret")
        );
        assert_ne!(
            state
                .settings
                .get(settings::SONARR_API_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some("secret")
        );
        assert_eq!(
            state
                .settings
                .get(settings::SERVICE_TYPE)
                .await
                .unwrap()
                .as_deref(),
            Some(r#"["openai"]"#)
        );
        assert!(
            !state
                .settings
                .get_bool(settings::RADARR_SETTINGS_COMPLETED)
                .await
                .unwrap()
        );
        assert!(temp.path().join("app.db").is_file());
        let key_path = temp.path().join("keys/lingarr.key");
        let key = std::fs::read(&key_path).unwrap();
        assert_eq!(key.len(), 32);
        let ciphertext = state
            .settings
            .get(settings::SONARR_API_KEY)
            .await
            .unwrap()
            .unwrap();
        assert!(ciphertext.starts_with("v1:"));
        state.db.as_ref().clone().close().await.unwrap();
        drop(state);
        let state = initialize_with_lookup(config, |_| None).await.unwrap();
        assert_eq!(
            state
                .settings
                .get_decrypted(settings::SONARR_API_KEY)
                .await
                .unwrap()
                .as_deref(),
            Some("secret")
        );
        assert_eq!(std::fs::read(key_path).unwrap(), key);
        state.db.as_ref().clone().close().await.unwrap();
    }

    // 04 §Startup sequence step 2; 07 §Behaviours; 09 Q23: all available engines.
    #[tokio::test]
    async fn persisted_settings_startup_on_available_engines() {
        for database in lingarr_db::testing::test_databases().await.unwrap() {
            let temp = tempfile::tempdir().unwrap();
            let store = db::settings(database.db(), temp.path()).await.unwrap();
            store
                .set(settings::SERVICE_TYPE, r#"["deepl","gemini"]"#)
                .await
                .unwrap();
            initialize_settings(
                store.as_ref(),
                |name| match name {
                    "RADARR_URL" | "SONARR_URL" => Some("url".into()),
                    "RADARR_API_KEY" | "SONARR_API_KEY" => Some("secret".into()),
                    _ => None,
                },
                |_| unreachable!(),
            )
            .await
            .unwrap();
            assert_eq!(
                store.get(settings::SERVICE_TYPE).await.unwrap().as_deref(),
                Some(r#"["gemini"]"#)
            );
            for (key, completed) in [
                (
                    settings::RADARR_API_KEY,
                    settings::RADARR_SETTINGS_COMPLETED,
                ),
                (
                    settings::SONARR_API_KEY,
                    settings::SONARR_SETTINGS_COMPLETED,
                ),
            ] {
                assert!(store.get_bool(completed).await.unwrap());
                assert!(store.get(key).await.unwrap().unwrap().starts_with("v1:"));
                assert_eq!(
                    store.get_decrypted(key).await.unwrap().as_deref(),
                    Some("secret")
                );
            }
            drop(store);
            database.close().await.unwrap();
        }
    }
}
