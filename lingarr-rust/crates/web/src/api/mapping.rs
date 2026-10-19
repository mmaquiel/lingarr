//! Path mappings (02 §Mapping).
use super::{ApiResult, Client};
use lingarr_types::mapping::{MappingsResponse, PathMapping};
pub async fn get() -> ApiResult<MappingsResponse> {
    Client::new().get("api/mapping/get").await
}
pub async fn set(rows: &[PathMapping]) -> ApiResult<()> {
    Client::new().post("api/mapping/set", rows).await
}
