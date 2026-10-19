//! 02 §Translation requests; Q5, Q27–29: delegate lifecycle to one service.
use super::{ApiJson, ApiPath, ApiQuery, Result};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use lingarr_types::{
    paging::{ListQuery, PagedResult},
    requests::*,
};
use serde::Deserialize;
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/requests", get(list))
        .route("/active", get(active))
        .route("/{id}", get(detail))
        .route("/cancel", post(cancel))
        .route("/remove", post(remove))
        .route("/retry", post(retry))
        .route("/resume", post(resume))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Query {
    #[serde(alias = "SearchQuery")]
    search_query: Option<String>,
    #[serde(alias = "OrderBy")]
    order_by: Option<String>,
    #[serde(alias = "Ascending")]
    ascending: bool,
    #[serde(alias = "PageSize")]
    page_size: i32,
    #[serde(alias = "PageNumber")]
    page_number: i32,
}
impl Default for Query {
    fn default() -> Self {
        Self {
            search_query: None,
            order_by: None,
            // 02 and 09 decision 18: an omitted ascending query means true.
            ascending: true,
            page_size: 20,
            page_number: 1,
        }
    }
}
async fn list(
    State(state): State<AppState>,
    ApiQuery(q): ApiQuery<Query>,
) -> Result<Json<PagedResult<TranslationRequest>>> {
    Ok(Json(
        state
            .requests
            .list(ListQuery {
                search_query: q.search_query,
                order_by: q.order_by,
                ascending: q.ascending,
                page_size: q.page_size,
                page_number: q.page_number,
            })
            .await?,
    ))
}
async fn detail(
    State(s): State<AppState>,
    ApiPath(id): ApiPath<i32>,
) -> Result<Json<TranslationRequestDetail>> {
    Ok(Json(s.requests.get(id).await?))
}
async fn active(State(s): State<AppState>) -> Result<Json<Vec<ActiveTranslation>>> {
    Ok(Json(s.requests.active().await?))
}
async fn cancel(State(s): State<AppState>, ApiJson(a): ApiJson<RequestAction>) -> Result<String> {
    s.requests.cancel(a.id).await?;
    Ok(format!(
        "Translation request with id {} has been cancelled",
        a.id
    ))
}
async fn remove(State(s): State<AppState>, ApiJson(a): ApiJson<RequestAction>) -> Result<String> {
    s.requests.remove(a.id).await?;
    Ok(format!(
        "Translation request with id {} has been removed",
        a.id
    ))
}
async fn retry(State(s): State<AppState>, ApiJson(a): ApiJson<RequestAction>) -> Result<String> {
    let id = s.requests.retry(a.id).await?;
    let job = s.requests.get(id).await?.job_id.unwrap_or_default();
    Ok(format!(
        "Translation request with id {} has been restarted, new job id {job}",
        a.id
    ))
}
async fn resume(State(s): State<AppState>, ApiJson(a): ApiJson<RequestAction>) -> Result<String> {
    s.requests.resume(a.id).await?;
    let job = s.requests.get(a.id).await?.job_id.unwrap_or_default();
    Ok(format!(
        "Translation request with id {} has been resumed, new job id {job}",
        a.id
    ))
}
