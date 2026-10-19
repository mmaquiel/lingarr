//! `/api/statistics` (02 §Statistics; 01 D1, D2).

use super::{ApiResult, Client, media::deliver};
use lingarr_types::error::MessageResponse;
use lingarr_types::statistics::{DailyStatistic, Statistics};

/// Days shown by the dashboard chart (01 D1: `daily/30` by default).
pub const DEFAULT_DAYS: u32 = 30;

/// `GET /api/statistics`.
pub async fn get() -> ApiResult<Statistics> {
    deliver("statistics", Client::new().get("api/statistics")).await
}

/// `GET /api/statistics/daily/{days}`: one row per day, oldest first.
pub async fn daily(days: u32) -> ApiResult<Vec<DailyStatistic>> {
    deliver(
        "daily",
        Client::new().get(&format!("api/statistics/daily/{days}")),
    )
    .await
}

/// `POST /api/statistics/reset`.
pub async fn reset() -> ApiResult<MessageResponse> {
    deliver("reset", Client::new().post_empty("api/statistics/reset")).await
}
