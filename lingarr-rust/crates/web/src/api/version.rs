//! `/api/version` (02 §Version).

use super::{ApiResult, Client};
use lingarr_types::version::VersionResponse;

/// `GET /api/version` (anonymous).
pub async fn get() -> ApiResult<VersionResponse> {
    Client::new().get("api/version").await
}
