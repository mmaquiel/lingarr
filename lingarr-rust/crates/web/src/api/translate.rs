//! Translation metadata (02 §Translate; 09 decision 10).
use super::{ApiResult, Client, query_string};
use lingarr_types::translate::{LanguagesResponse, ModelsResponse};

pub async fn languages() -> ApiResult<LanguagesResponse> {
    Client::new().get("api/translate/languages").await
}

pub async fn models(service: &str) -> ApiResult<ModelsResponse> {
    Client::new()
        .get(&format!(
            "api/translate/models{}",
            query_string(&[("service", service.to_owned())])
        ))
        .await
}
