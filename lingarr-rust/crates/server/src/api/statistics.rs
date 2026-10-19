//! 02 §Statistics; Q10: inventory and translation pairs remain separate.
use super::{ApiPath, Result, message};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use lingarr_types::{error::ErrorBody, statistics::*};
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(statistics))
        .route("/daily", get(default_daily))
        .route("/daily/{days}", get(daily))
        .route("/reset", post(reset))
}
async fn statistics(State(s): State<AppState>) -> Result<Json<Statistics>> {
    Ok(Json(s.requests.statistics().get().await?))
}
async fn daily(
    State(s): State<AppState>,
    ApiPath(days): ApiPath<i32>,
) -> Result<Json<Vec<DailyStatistic>>> {
    Ok(Json(s.requests.statistics().daily(days).await?))
}
async fn default_daily(s: State<AppState>) -> Result<Json<Vec<DailyStatistic>>> {
    daily(s, ApiPath(30)).await
}
async fn reset(State(s): State<AppState>) -> Result<Json<ErrorBody>> {
    s.requests.statistics().reset().await?;
    Ok(message("Statistics have been reset successfully"))
}
