//! 02 §Subtitle: use the shared discovery/cache service.
use super::{ApiJson, Result};
use crate::app::AppState;
use axum::{Json, Router, extract::State, routing::post};
use lingarr_types::media::{Subtitle, SubtitleRequest};
pub fn routes() -> Router<AppState> {
    Router::new().route("/all", post(all))
}
async fn all(
    State(state): State<AppState>,
    ApiJson(input): ApiJson<SubtitleRequest>,
) -> Result<Json<Vec<Subtitle>>> {
    Ok(Json(discover(state.media, input.path).await?))
}

pub(crate) async fn discover(
    media: std::sync::Arc<lingarr_media::MediaService>,
    path: String,
) -> Result<Vec<Subtitle>> {
    // The media crate's buffered directory future currently is not Send. Keep
    // it on a blocking-pool thread while its asynchronous I/O uses this runtime.
    let handle = tokio::runtime::Handle::current();
    let subtitles =
        tokio::task::spawn_blocking(move || handle.block_on(media.subtitles_in_directory(path)))
            .await
            .map_err(|e| {
                super::ApiError(lingarr_core::LingarrError::Internal(format!(
                    "Subtitle discovery task failed: {e}"
                )))
            })??;
    Ok(subtitles)
}
