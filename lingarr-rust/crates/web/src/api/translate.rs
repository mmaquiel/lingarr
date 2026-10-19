//! Translation metadata (02 §Translate; 09 decision 10).
use super::{ApiResult, Client, media::deliver, query_string};
use lingarr_types::translate::{
    BulkTranslationRequest, FileTranslationRequest, LanguagesResponse, ModelsResponse,
    TranslationJobResponse,
};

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

/// `POST /api/translate/file` (01 M8); returns the translation-request id (`jobId`).
pub async fn translate_file(request: &FileTranslationRequest) -> ApiResult<i32> {
    deliver(
        "translate_file",
        Client::new().post::<_, TranslationJobResponse>("api/translate/file", request),
    )
    .await
    .map(|r| r.job_id)
}

/// `POST /api/translate/bulk` (01 M9); 200 with an empty body.
pub async fn translate_bulk(request: &BulkTranslationRequest) -> ApiResult<()> {
    deliver(
        "translate_bulk",
        Client::new().post_text("api/translate/bulk", request),
    )
    .await
    .map(drop)
}
