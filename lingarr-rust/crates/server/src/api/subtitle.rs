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
    Ok(media.subtitles_in_directory(path).await?)
}
