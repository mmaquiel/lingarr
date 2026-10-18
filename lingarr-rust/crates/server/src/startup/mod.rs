//! Before-serve startup (04 §Startup sequence steps 1–2).

pub(crate) mod db;
pub mod overrides;

use crate::{app::AppState, config::Config};
use anyhow::{Context, Result};
use lingarr_core::settings::{self, SettingsStore};

pub async fn initialize(config: Config) -> Result<AppState> {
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
    initialize_settings(
        store.as_ref(),
        |key| std::env::var(key).ok(),
        |path| std::fs::read_to_string(path),
    )
    .await?;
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

/// Hook for schedule registration, orphaned jobs and request recovery, once the
/// server is accepting requests. Currently intentionally a no-op.
pub async fn after_serve(_state: &AppState) -> Result<()> {
    // TODO(W2-api): 04 §Startup sequence step 3
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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

    // 08 §Deployment: until f3-db lands, startup must fail instead of serving health.
    #[tokio::test]
    async fn unavailable_database_aborts_startup() {
        let config = Config::from_lookup(|_| None).unwrap();
        let error = initialize(config).await.err().unwrap();
        assert!(format!("{error:#}").contains("database layer not available"));
    }

    // 04 §Startup sequence steps 1–2; 07 §Settings catalogue: real migration/seeds.
    #[tokio::test]
    #[ignore = "needs lingarr-db"]
    async fn sqlite_migrates_seeds_and_applies_overrides() {
        let temp = tempfile::tempdir().unwrap();
        let config = Config::from_lookup(|key| match key {
            "SQLITE_DB_PATH" => Some(temp.path().join("app.db").to_str().unwrap().into()),
            "ENCRYPTION_KEYS" => Some(temp.path().join("keys").to_str().unwrap().into()),
            "WEB_ROOT" => Some(temp.path().join("none").to_str().unwrap().into()),
            _ => None,
        })
        .unwrap();
        let state = initialize(config).await.unwrap();
        for &(key, _) in settings::DEFAULTS {
            assert!(state.settings.get(key).await.unwrap().is_some(), "{key}");
        }
        initialize_settings(
            state.settings.as_ref(),
            |key| match key {
                "SONARR_URL" => Some("url".into()),
                "SONARR_API_KEY" => Some("secret".into()),
                _ => None,
            },
            |_| unreachable!(),
        )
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
    }
}
