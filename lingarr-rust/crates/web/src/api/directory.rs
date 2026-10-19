//! Directory picker (02 §Directory).
use super::{ApiResult, Client, query_string};
use lingarr_types::directory::DirectoryItem;
pub async fn get(path: &str) -> ApiResult<Vec<DirectoryItem>> {
    Client::new()
        .get(&format!(
            "api/directory/get{}",
            query_string(&[("path", path.to_owned())])
        ))
        .await
}
