//! 02 §Image proxy: stream integration bytes; support single byte ranges.
use super::{ApiError, ApiPath, Result};
use crate::app::AppState;
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use futures::TryStreamExt;
use lingarr_core::LingarrError;
use lingarr_integrations::IntegrationKind;
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/movie/{*path}", get(movie))
        .route("/show/{*path}", get(show))
}
async fn movie(
    State(s): State<AppState>,
    ApiPath(p): ApiPath<String>,
    headers: HeaderMap,
) -> Result<Response> {
    fetch(s, p, IntegrationKind::Movie, headers).await
}
async fn show(
    State(s): State<AppState>,
    ApiPath(p): ApiPath<String>,
    headers: HeaderMap,
) -> Result<Response> {
    fetch(s, p, IntegrationKind::Show, headers).await
}
async fn fetch(
    s: AppState,
    path: String,
    kind: IntegrationKind,
    headers: HeaderMap,
) -> Result<Response> {
    let (content_type, stream) = s
        .integrations
        .fetch_image(kind, &path)
        .await
        .map_err(image_error)?;
    if let Some(range) = headers.get(header::RANGE).and_then(|h| h.to_str().ok()) {
        // The integration API exposes a stream without a known length. Buffer only
        // range requests to resolve suffix/open ranges; normal requests stay streamed.
        let chunks: Vec<Vec<u8>> = stream.try_collect().await.map_err(image_error)?;
        let bytes: Vec<u8> = chunks.into_iter().flatten().collect();
        let len = bytes.len();
        if let Some((start, end)) = byte_range(range, len) {
            return Ok((
                StatusCode::PARTIAL_CONTENT,
                [
                    (header::CONTENT_TYPE, content_type),
                    (header::ACCEPT_RANGES, "bytes".into()),
                    (header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}")),
                ],
                bytes[start..=end].to_vec(),
            )
                .into_response());
        }
        return Ok((
            StatusCode::RANGE_NOT_SATISFIABLE,
            [(header::CONTENT_RANGE, format!("bytes */{len}"))],
        )
            .into_response());
    }
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::ACCEPT_RANGES, "bytes".into()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}
fn image_error(e: LingarrError) -> ApiError {
    ApiError(match e {
        LingarrError::ConfigurationMissing(_) => LingarrError::InvalidInput(e.to_string()),
        _ => LingarrError::NotFound("Image not found".into()),
    })
}
fn byte_range(value: &str, len: usize) -> Option<(usize, usize)> {
    if len == 0 {
        return None;
    }
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    if start.is_empty() {
        let suffix = end.parse::<usize>().ok()?;
        return (suffix > 0).then_some((len.saturating_sub(suffix), len - 1));
    }
    let start = start.parse::<usize>().ok()?;
    let end = if end.is_empty() {
        len - 1
    } else {
        end.parse::<usize>().ok()?.min(len - 1)
    };
    (start < len && start <= end).then_some((start, end))
}
