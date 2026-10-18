//! Environment overrides (08 §Environment → setting overrides; 09 Q23).

use lingarr_core::{
    error::Result,
    settings::{self, SettingChanged, SettingsStore},
};
use std::io;

/// The complete, deliberately closed environment-to-setting mapping from 08.
pub const ENV_SETTINGS: &[(&str, &str)] = &[
    ("RADARR_URL", settings::RADARR_URL),
    ("RADARR_API_KEY", settings::RADARR_API_KEY),
    ("SONARR_URL", settings::SONARR_URL),
    ("SONARR_API_KEY", settings::SONARR_API_KEY),
    ("SOURCE_LANGUAGES", settings::SOURCE_LANGUAGES),
    ("TARGET_LANGUAGES", settings::TARGET_LANGUAGES),
    ("SERVICE_TYPE", settings::SERVICE_TYPE),
    ("AI_PROMPT", settings::AI_PROMPT),
    ("OPENAI_MODEL", settings::OPENAI_MODEL),
    ("OPENAI_API_KEY", settings::OPENAI_API_KEY),
    ("ANTHROPIC_MODEL", settings::ANTHROPIC_MODEL),
    ("ANTHROPIC_API_KEY", settings::ANTHROPIC_API_KEY),
    ("ANTHROPIC_VERSION", settings::ANTHROPIC_VERSION),
    ("LOCAL_AI_MODEL", settings::LOCAL_AI_MODEL),
    ("LOCAL_AI_API_KEY", settings::LOCAL_AI_API_KEY),
    ("LOCAL_AI_ENDPOINT", settings::LOCAL_AI_ENDPOINT),
    ("GEMINI_MODEL", settings::GEMINI_MODEL),
    ("GEMINI_API_KEY", settings::GEMINI_API_KEY),
    ("DEEPSEEK_MODEL", settings::DEEPSEEK_MODEL),
    ("DEEPSEEK_API_KEY", settings::DEEPSEEK_API_KEY),
    ("AUTH_ENABLED", settings::AUTH_ENABLED),
];

// Don't derive Debug: a planned write can contain a plaintext secret.
#[derive(Clone, PartialEq, Eq)]
pub struct SettingWrite {
    pub key: String,
    pub value: String,
}

#[derive(Default)]
pub struct OverridePlan {
    pub writes: Vec<SettingWrite>,
    /// Names of _FILE variables that couldn't be read; never their contents.
    pub unreadable_files: Vec<String>,
}

/// Produce a plan from injected snapshots/readers; no writes or process-env access.
/// An unreadable _FILE is ignored, allowing the ordinary variable to supply a value.
pub fn plan_overrides(
    lookup: impl Fn(&str) -> Option<String>,
    read_file: impl Fn(&str) -> io::Result<String>,
    existing_keys: &[&str],
) -> OverridePlan {
    let mut plan = OverridePlan::default();
    for &(name, key) in ENV_SETTINGS {
        if !existing_keys.contains(&key) {
            continue;
        }
        let file_name = format!("{name}_FILE");
        let from_file =
            lookup(&file_name)
                .filter(|p| !p.is_empty())
                .and_then(|path| match read_file(&path) {
                    Ok(contents) => Some(contents.trim_end_matches(['\r', '\n']).to_owned()),
                    Err(_) => {
                        plan.unreadable_files.push(file_name);
                        None
                    }
                });
        if let Some(mut value) = from_file.or_else(|| lookup(name)).filter(|v| !v.is_empty()) {
            if key == settings::SERVICE_TYPE {
                value = settings::service_types_json(&settings::parse_service_types(&value));
            }
            plan.writes.push(SettingWrite {
                key: key.to_owned(),
                value,
            });
        }
    }
    plan
}

/// Recheck existence at the write boundary, and select encryption from the core
/// catalogue rather than trusting any caller-supplied flag (09 Q23).
pub async fn apply_overrides(
    store: &dyn SettingsStore,
    plan: &OverridePlan,
) -> Result<Vec<SettingChanged>> {
    for name in &plan.unreadable_files {
        tracing::warn!(
            variable = name,
            "Unable to read settings override file; ignoring file override"
        );
    }
    let mut changed = Vec::new();
    for write in &plan.writes {
        if !settings::is_known_key(&write.key) || store.get(&write.key).await?.is_none() {
            continue;
        }
        let change = if settings::is_encrypted_key(&write.key) {
            store.set_encrypted(&write.key, &write.value).await?
        } else {
            store.set(&write.key, &write.value).await?
        };
        if let Some(change) = change {
            tracing::info!(key = write.key, "Applied environment setting override");
            changed.push(change);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::InMemorySettingsStore;

    fn plan(vars: &[(&str, &str)], keys: &[&str]) -> OverridePlan {
        plan_overrides(
            |name| {
                vars.iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            },
            |path| std::fs::read_to_string(path),
            keys,
        )
    }

    // 08 §Environment → setting overrides: complete mapping, encrypted-on-write (Q23).
    #[tokio::test]
    async fn all_overrides_and_encryption() {
        let store = InMemorySettingsStore::new();
        let expected = [
            "RADARR_URL",
            "RADARR_API_KEY",
            "SONARR_URL",
            "SONARR_API_KEY",
            "SOURCE_LANGUAGES",
            "TARGET_LANGUAGES",
            "SERVICE_TYPE",
            "AI_PROMPT",
            "OPENAI_MODEL",
            "OPENAI_API_KEY",
            "ANTHROPIC_MODEL",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_VERSION",
            "LOCAL_AI_MODEL",
            "LOCAL_AI_API_KEY",
            "LOCAL_AI_ENDPOINT",
            "GEMINI_MODEL",
            "GEMINI_API_KEY",
            "DEEPSEEK_MODEL",
            "DEEPSEEK_API_KEY",
            "AUTH_ENABLED",
        ];
        assert_eq!(
            ENV_SETTINGS
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>(),
            expected
        );
        let vars: Vec<_> = expected
            .iter()
            .map(|name| {
                (
                    *name,
                    if *name == "SERVICE_TYPE" {
                        "anthropic"
                    } else {
                        "value"
                    },
                )
            })
            .collect();
        let keys: Vec<_> = settings::DEFAULTS.iter().map(|(key, _)| *key).collect();
        let p = plan(&vars, &keys);
        assert_eq!(p.writes.len(), expected.len());
        assert_eq!(
            apply_overrides(&store, &p).await.unwrap().len(),
            expected.len()
        );
        for &(_, key) in ENV_SETTINGS {
            let raw = store.get(key).await.unwrap().unwrap();
            if settings::is_encrypted_key(key) {
                assert_ne!(raw, "value");
                assert_eq!(
                    store.get_decrypted(key).await.unwrap().as_deref(),
                    Some("value")
                );
            } else if key == settings::SERVICE_TYPE {
                assert_eq!(raw, r#"["anthropic"]"#);
            } else {
                assert_eq!(raw, "value");
            }
        }
    }

    // 08 §Environment → setting overrides: _FILE wins, only trailing CR/LF trimmed.
    #[test]
    fn file_precedence_and_empty_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret");
        std::fs::write(&path, "  CaseSensitive \r\n\r\n").unwrap();
        let vars = [
            ("OPENAI_API_KEY", "env"),
            ("OPENAI_API_KEY_FILE", path.to_str().unwrap()),
        ];
        let p = plan(&vars, &[settings::OPENAI_API_KEY]);
        assert_eq!(p.writes[0].value, "  CaseSensitive ");
        std::fs::write(&path, "\r\n").unwrap();
        assert!(plan(&vars, &[settings::OPENAI_API_KEY]).writes.is_empty());
        assert!(
            plan(&[("RADARR_URL", "")], &[settings::RADARR_URL])
                .writes
                .is_empty()
        );
        // Whitespace is a value: don't trim ordinary env variables or spaces in files.
        assert_eq!(
            plan(&[("AI_PROMPT", " \n")], &[settings::AI_PROMPT]).writes[0].value,
            " \n"
        );
    }

    // 08 §Environment → setting overrides: unreadable file ignored (fallback to env).
    #[test]
    fn unreadable_file() {
        let p = plan_overrides(
            |name| match name {
                "RADARR_URL_FILE" => Some("/unreadable".into()),
                "RADARR_URL" => Some("env-url".into()),
                _ => None,
            },
            |_| Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
            &[settings::RADARR_URL],
        );
        assert_eq!(p.unreadable_files, ["RADARR_URL_FILE"]);
        assert_eq!(p.writes[0].value, "env-url");
        let p = plan_overrides(
            |name| (name == "RADARR_URL_FILE").then(|| "/missing".into()),
            |_| Err(io::Error::from(io::ErrorKind::NotFound)),
            &[settings::RADARR_URL],
        );
        assert!(p.writes.is_empty());
        assert_eq!(p.unreadable_files.len(), 1);
    }

    // 08 §Environment → setting overrides; 09 decision 9: removed and malformed ids.
    #[test]
    fn service_type_normalization() {
        for (raw, expected) in [
            ("deepseek", r#"["deepseek"]"#),
            (r#"["deepl","gemini","unknown"]"#, r#"["gemini"]"#),
            ("[]", r#"["openai"]"#),
            ("[broken", r#"["openai"]"#),
            ("libretranslate", r#"["openai"]"#),
            (" ", r#"["openai"]"#),
        ] {
            assert_eq!(
                plan(&[("SERVICE_TYPE", raw)], &[settings::SERVICE_TYPE]).writes[0].value,
                expected
            );
        }
    }

    // 08 §Environment → setting overrides: only existing rows, dropped vars ignored.
    #[tokio::test]
    async fn unknown_and_missing_keys_never_created() {
        assert!(plan(&[("RADARR_URL", "url")], &[]).writes.is_empty());
        let keys: Vec<_> = settings::DEFAULTS.iter().map(|(k, _)| *k).collect();
        assert!(
            plan(
                &[
                    ("DEEPL_API_KEY", "x"),
                    ("LIBRE_TRANSLATE_URL", "x"),
                    ("TELEMETRY_ENABLED", "true"),
                    ("UNKNOWN", "x")
                ],
                &keys
            )
            .writes
            .is_empty()
        );
        let store = InMemorySettingsStore::new();
        let p = OverridePlan {
            writes: vec![SettingWrite {
                key: "unknown".into(),
                value: "x".into(),
            }],
            ..Default::default()
        };
        assert!(apply_overrides(&store, &p).await.unwrap().is_empty());
        assert!(store.get("unknown").await.unwrap().is_none());
    }
}
