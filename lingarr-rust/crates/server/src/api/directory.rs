//! 02 §Directory. TODO(Q21): root restrictions need a separate design.
use super::ApiQuery as Query;
use super::{ApiError, Result};
use crate::app::AppState;
use axum::{Json, Router, routing::get};
use lingarr_core::error::LingarrError;
use lingarr_types::directory::{DirectoryItem, DirectoryQuery};
pub fn routes() -> Router<AppState> {
    Router::new().route("/get", get(list))
}
fn io_error(error: std::io::Error, path: &str) -> ApiError {
    match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
            LingarrError::NotFound(format!("Directory not found: {path}"))
        }
        std::io::ErrorKind::PermissionDenied => {
            LingarrError::Forbidden(format!("Access denied to directory: {path}"))
        }
        _ => LingarrError::Io(error),
    }
    .into()
}
async fn list(Query(query): Query<DirectoryQuery>) -> Result<Json<Vec<DirectoryItem>>> {
    let mut directory = tokio::fs::read_dir(&query.path)
        .await
        .map_err(|e| io_error(e, &query.path))?;
    let mut items = Vec::new();
    while let Some(entry) = directory
        .next_entry()
        .await
        .map_err(|e| io_error(e, &query.path))?
    {
        // Follow symlinks; an unreadable entry (dangling link, permissions) is skipped
        // so it cannot fail the whole listing.
        if tokio::fs::metadata(entry.path())
            .await
            .is_ok_and(|m| m.is_dir())
        {
            items.push(DirectoryItem {
                name: entry.file_name().to_string_lossy().into(),
                full_path: entry.path().to_string_lossy().into(),
            });
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(items))
}
