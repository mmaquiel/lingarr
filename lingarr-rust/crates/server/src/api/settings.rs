//! 02 §Settings; 04 §Setting reactions; 09 Q9, Q13, Q34, Q37.
use super::ApiPath as Path;
use super::{ApiError, ApiJson, Result, invalid};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use lingarr_core::{
    error::LingarrError,
    jobs::{JobKind, RecurringJobSpec},
    settings::*,
};
use lingarr_db::entities::{episodes, movies};
use lingarr_types::{
    events::{Event, SettingUpdate},
    settings::*,
};
use sea_orm::{EntityTrait, Set};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", post(set))
        .route("/{key}", get(get_one))
        .route("/multiple/get", post(get_many))
        .route("/multiple/set", post(set_many))
        .route("/encrypted", post(encrypted))
        .route("/multiple/encrypted/get", post(get_encrypted))
}
async fn get_one(State(state): State<AppState>, Path(key): Path<String>) -> Result<String> {
    state
        .settings
        .get(&key)
        .await?
        .ok_or_else(|| invalid("Setting not found"))
}
async fn get_many(
    State(state): State<AppState>,
    ApiJson(keys): ApiJson<MultipleGetRequest>,
) -> Result<Json<MultipleGetResponse>> {
    Ok(Json(
        state
            .settings
            .get_many(&keys.iter().map(String::as_str).collect::<Vec<_>>())
            .await?,
    ))
}
async fn get_encrypted(
    State(state): State<AppState>,
    ApiJson(keys): ApiJson<MultipleEncryptedGetRequest>,
) -> Result<Json<MultipleEncryptedGetResponse>> {
    Ok(Json(
        state
            .settings
            .get_many_decrypted(&keys.iter().map(String::as_str).collect::<Vec<_>>())
            .await?,
    ))
}
pub(crate) async fn set(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<SettingRequest>,
) -> Result<()> {
    write(&state, [(input.key, input.value)].into(), false)
        .await
        .map_err(|e| unknown_as(e, SINGLE_NOT_FOUND))
}
async fn encrypted(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<EncryptedSettingRequest>,
) -> Result<()> {
    write(&state, [(input.key, input.value)].into(), true)
        .await
        .map_err(|e| unknown_as(e, ENCRYPTED_NOT_FOUND))
}
async fn set_many(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<MultipleSetRequest>,
) -> Result<()> {
    write(&state, input, false)
        .await
        .map_err(|e| unknown_as(e, MULTIPLE_NOT_FOUND))
}

// 02 §Settings: the write routes answer an unknown key with the original's messages (C2 replay, `02` steps 6, 8, 12).
const SINGLE_NOT_FOUND: &str = "Setting not found or could not be updated.";
const ENCRYPTED_NOT_FOUND: &str = "Setting could not be updated.";
const MULTIPLE_NOT_FOUND: &str = "Some settings were not found or could not be updated.";

fn unknown_as(error: ApiError, message: &str) -> ApiError {
    if matches!(error.0, LingarrError::UnknownSetting(_)) {
        invalid(message)
    } else {
        error
    }
}

pub async fn write(state: &AppState, mut values: SettingsMap, encrypted: bool) -> Result<()> {
    // Serialize validation, commit and reactions so concurrent autosaves cannot
    // validate incompatible snapshots or let an older reaction undo a newer write.
    let guard = state.settings_lock.clone().lock_owned().await;
    for key in values.keys() {
        if !is_known_key(key) {
            return Err(LingarrError::UnknownSetting(key.clone()).into());
        }
    }
    if let Some(value) = values.get_mut(SERVICE_TYPE) {
        *value = normalize_service_type(value);
    }
    if values.contains_key(REMOVE_LANGUAGE_TAG) || values.contains_key(TARGET_LANGUAGES) {
        let remove = match values.get(REMOVE_LANGUAGE_TAG) {
            Some(v) => v.clone(),
            None => state
                .settings
                .get(REMOVE_LANGUAGE_TAG)
                .await?
                .unwrap_or_default(),
        };
        let targets = match values.get(TARGET_LANGUAGES) {
            Some(v) => v.clone(),
            None => state
                .settings
                .get(TARGET_LANGUAGES)
                .await?
                .unwrap_or_default(),
        };
        if remove == "true"
            && serde_json::from_str::<Vec<serde_json::Value>>(&targets)
                .map_or(true, |v| v.len() != 1)
        {
            return Err(invalid(
                "Removing the language tag requires exactly one target language",
            ));
        }
    }
    let changes = if encrypted {
        let mut changes = Vec::new();
        for (key, value) in &values {
            changes.extend(state.settings.set_encrypted(key, value).await?);
        }
        changes
    } else {
        state.settings.set_many(&values).await?
    };
    let state = state.clone();
    tokio::spawn(async move {
        let _guard = guard;
        if let Err(error) = reactions(&state, &changes, &values, encrypted).await {
            tracing::error!(%error, "Setting reaction failed");
        }
    });
    Ok(())
}
/// 03 §setting-updates: every changed non-secret key; encrypted keys never publish.
fn publish(state: &AppState, key: &str, value: &str) {
    if !is_encrypted_key(key) {
        state.events.publish(Event::SettingUpdate(SettingUpdate {
            key: key.into(),
            value: value.into(),
        }));
    }
}
async fn derived(state: &AppState, key: &str, value: &str) -> lingarr_core::error::Result<()> {
    if state.settings.set(key, value).await?.is_some() {
        publish(state, key, value);
    }
    Ok(())
}
/// 04 §Setting reactions: a group runs only when all of its keys are non-empty in the DB.
async fn complete(state: &AppState, keys: &[&str]) -> lingarr_core::error::Result<bool> {
    for key in keys {
        let value = if is_encrypted_key(key) {
            state.settings.get_decrypted(key).await?
        } else {
            state.settings.get(key).await?
        };
        if value.is_none_or(|v| v.is_empty()) {
            return Ok(false);
        }
    }
    Ok(true)
}
async fn reactions(
    state: &AppState,
    changes: &[SettingChanged],
    values: &SettingsMap,
    encrypted: bool,
) -> lingarr_core::error::Result<()> {
    let changed = |keys: &[&str]| changes.iter().any(|c| keys.contains(&c.key.as_str()));
    if !encrypted {
        for change in changes {
            publish(state, &change.key, &values[&change.key]);
        }
    }
    // Keep independent groups running even if one queue/DB operation fails.
    for (url, key, completed, kind) in [
        (
            RADARR_URL,
            RADARR_API_KEY,
            RADARR_SETTINGS_COMPLETED,
            JobKind::SyncMovie,
        ),
        (
            SONARR_URL,
            SONARR_API_KEY,
            SONARR_SETTINGS_COMPLETED,
            JobKind::SyncShow,
        ),
    ] {
        if changed(&[url, key]) {
            let result: lingarr_core::error::Result<()> = async {
                if complete(state, &[url, key]).await? {
                    tracing::info!(
                        integration = url,
                        "Integration settings completed; scheduling sync"
                    );
                    // Completion is also signalled when credentials change on an
                    // already configured integration (03 §setting-updates).
                    state.settings.set(completed, "true").await?;
                    publish(state, completed, "true");
                    state
                        .jobs
                        .enqueue_at(
                            kind.request(),
                            chrono::Utc::now() + chrono::Duration::minutes(1),
                        )
                        .await?;
                }
                Ok(())
            }
            .await;
            if let Err(error) = result {
                tracing::error!(%error, integration = url, "Integration reaction failed");
            }
        }
    }
    const AUTOMATION: &[&str] = &[
        AUTOMATION_ENABLED,
        TRANSLATION_SCHEDULE,
        MAX_TRANSLATIONS_PER_RUN,
    ];
    if changed(AUTOMATION) {
        let result: lingarr_core::error::Result<()> = async {
            if !complete(state, AUTOMATION).await? {
                return Ok(());
            }
            if state.settings.get_bool(AUTOMATION_ENABLED).await? {
                let cron = state
                    .settings
                    .get(TRANSLATION_SCHEDULE)
                    .await?
                    .unwrap_or_default();
                state
                    .jobs
                    .add_or_update_recurring(RecurringJobSpec::for_kind(
                        JobKind::AutomatedTranslation,
                        cron,
                    ))
                    .await?;
            } else {
                state
                    .jobs
                    .remove_recurring(JobKind::AutomatedTranslation.name())
                    .await?;
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::error!(%error, "Automation reaction failed");
        }
    }
    if changed(&[SOURCE_LANGUAGES]) {
        let result: lingarr_core::error::Result<()> = async {
            use sea_orm::TransactionTrait;
            if !complete(state, &[SOURCE_LANGUAGES]).await? {
                return Ok(());
            }
            let tx = state.db.begin().await.map_err(LingarrError::database)?;
            movies::Entity::update_many()
                .col_expr(
                    movies::Column::MediaHash,
                    sea_orm::sea_query::Expr::value(Option::<String>::None),
                )
                .exec(&tx)
                .await
                .map_err(LingarrError::database)?;
            episodes::Entity::update_many()
                .set(episodes::ActiveModel {
                    media_hash: Set(None),
                    ..Default::default()
                })
                .exec(&tx)
                .await
                .map_err(LingarrError::database)?;
            tx.commit().await.map_err(LingarrError::database)?;
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::error!(%error, "Source language reaction failed");
        }
    }
    const SCHEDULES: &[&str] = &[MOVIE_SCHEDULE, SHOW_SCHEDULE];
    if changed(SCHEDULES) {
        match complete(state, SCHEDULES).await {
            Ok(false) => {}
            Ok(true) => {
                for (key, kind) in [
                    (MOVIE_SCHEDULE, JobKind::SyncMovie),
                    (SHOW_SCHEDULE, JobKind::SyncShow),
                ] {
                    let result: lingarr_core::error::Result<()> = async {
                        state
                            .jobs
                            .add_or_update_recurring(RecurringJobSpec::for_kind(
                                kind,
                                state.settings.get(key).await?.unwrap_or_default(),
                            ))
                            .await
                    }
                    .await;
                    if let Err(error) = result {
                        tracing::error!(%error, "Sync schedule reaction failed");
                    }
                }
            }
            Err(error) => tracing::error!(%error, "Sync schedule reaction failed"),
        }
    }
    if let Some(change) = changes.iter().find(|c| c.key == SERVICE_TYPE)
        && complete(state, &[SERVICE_TYPE]).await?
    {
        let previous = parse_service_types(&change.previous)[0];
        let current = parse_service_types(&values[SERVICE_TYPE])[0];
        if current != previous && !current.supports_batch() {
            derived(state, USE_BATCH_TRANSLATION, "false").await?;
        }
    }
    // "true" is non-empty, so the get_bool check also covers the group guard.
    if changed(&[USE_BATCH_TRANSLATION]) && state.settings.get_bool(USE_BATCH_TRANSLATION).await? {
        derived(state, AI_CONTEXT_PROMPT_ENABLED, "false").await?;
    }
    Ok(())
}
