//! Recurring jobs (02 §Schedule).
use super::{ApiResult, Client};
use lingarr_types::schedule::{JobStartRequest, RecurringJobStatus};

pub async fn jobs() -> ApiResult<Vec<RecurringJobStatus>> {
    Client::new().get("api/schedule/jobs").await
}
pub async fn start(job_name: &str) -> ApiResult<()> {
    Client::new()
        .post::<_, serde_json::Value>(
            "api/schedule/job/start",
            &JobStartRequest {
                job_name: job_name.into(),
            },
        )
        .await
        .map(|_| ())
}
