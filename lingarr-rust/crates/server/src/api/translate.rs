//! 02 §Translate; 09 decisions 9–10: shared pipeline, primary-only line/models.
use super::{ApiError, ApiJson, ApiQuery, Result, invalid};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use lingarr_core::{
    settings::{self, ProviderId},
    translation::TranslateRequest,
};
use lingarr_types::translate::*;
use tokio_util::sync::CancellationToken;
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/file", post(file))
        .route("/bulk", post(bulk))
        .route("/line", post(line))
        .route("/content", post(content))
        .route("/languages", get(languages))
        .route("/models", get(models))
}
async fn primary(state: &AppState) -> Result<ProviderId> {
    Ok(settings::parse_service_types(
        &state
            .settings
            .get(settings::SERVICE_TYPE)
            .await?
            .unwrap_or_default(),
    )[0])
}
async fn file(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<FileTranslationRequest>,
) -> Result<Json<TranslationJobResponse>> {
    Ok(Json(TranslationJobResponse {
        job_id: state.requests.create(input).await?,
    }))
}
type TranslationFailure = (StatusCode, Json<TranslationErrorBody>);
fn failure(error: impl std::fmt::Display) -> TranslationFailure {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(TranslationErrorBody {
            error: error.to_string(),
        }),
    )
}
async fn bulk(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<BulkTranslationRequest>,
) -> std::result::Result<(), TranslationFailure> {
    state
        .requests
        .bulk(input)
        .await
        .map(|_| ())
        .map_err(failure)
}
async fn content(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<ContentTranslationRequest>,
) -> std::result::Result<Json<ContentTranslationResponse>, TranslationFailure> {
    state
        .requests
        .translate_content(input)
        .await
        .map(Json)
        .map_err(failure)
}
async fn line(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<LineTranslationRequest>,
) -> Result<String> {
    if input.subtitle_line.is_empty() {
        return Ok(String::new());
    }
    let service = state.factory.create(primary(&state).await?);
    let pair = service
        .language_pair(&input.source_language, &input.target_language)
        .ok_or_else(|| invalid("Unsupported language pair"))?;
    Ok(service
        .translate(
            TranslateRequest {
                text: input.subtitle_line,
                source: pair.source,
                target: pair.target,
                context_before: input.context_lines_before.unwrap_or_default(),
                context_after: input.context_lines_after.unwrap_or_default(),
                translated_before: input.translated_lines_before.unwrap_or_default(),
            },
            &CancellationToken::new(),
        )
        .await?)
}
async fn languages(State(state): State<AppState>) -> Json<LanguagesResponse> {
    Json(state.languages.supported_languages())
}
async fn models(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<ModelsQuery>,
) -> Result<Json<ModelsResponse>> {
    let provider = match query.service {
        Some(id) => id
            .parse::<ProviderId>()
            .ok()
            .ok_or_else(|| invalid("Unknown service"))?,
        None => primary(&state).await?,
    };
    state
        .factory
        .create(provider)
        .models()
        .await
        .map(|mut response| {
            if provider == ProviderId::LocalAi {
                response.message = None;
            }
            Json(response)
        })
        .map_err(|_| {
            ApiError(lingarr_core::LingarrError::Internal(
                "Failed to retrieve available models".into(),
            ))
        })
}
