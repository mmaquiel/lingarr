//! 02 §Schedule; Q32: expose the queue's persisted state.
use super::{ApiJson, ApiPath, Result};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    routing::{delete, get, post},
};
use lingarr_core::{
    LingarrError,
    jobs::{JobId, JobKind},
};
use lingarr_types::schedule::*;
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/jobs", get(jobs))
        .route("/job/start", post(start))
        .route("/job/automation", get(automation))
        .route("/job/movie", get(movie))
        .route("/job/show", get(show))
        .route("/job/index/movies", post(movie))
        .route("/job/index/shows", post(show))
        .route("/job/remove/{jobId}", delete(remove))
}
async fn jobs(State(s): State<AppState>) -> Result<Json<Vec<RecurringJobStatus>>> {
    Ok(Json(
        s.jobs
            .list_recurring()
            .await?
            .iter()
            .map(|j| j.to_status())
            .collect(),
    ))
}
async fn start(State(s): State<AppState>, ApiJson(a): ApiJson<JobStartRequest>) -> Result<()> {
    if s.jobs.trigger_recurring(&a.job_name).await?.is_none() {
        return Err(LingarrError::NotFound("Job not found".into()).into());
    }
    Ok(())
}
async fn automation(State(s): State<AppState>) -> Result<()> {
    s.jobs
        .enqueue(JobKind::AutomatedTranslation.request())
        .await?;
    Ok(())
}
async fn movie(State(s): State<AppState>) -> Result<()> {
    s.jobs.enqueue(JobKind::SyncMovie.request()).await?;
    Ok(())
}
async fn show(State(s): State<AppState>) -> Result<()> {
    s.jobs.enqueue(JobKind::SyncShow.request()).await?;
    Ok(())
}
async fn remove(
    State(s): State<AppState>,
    ApiPath(id): ApiPath<String>,
) -> Result<(axum::http::StatusCode, String)> {
    if !s.jobs.cancel(&JobId(id.clone())).await? {
        return Ok((
            axum::http::StatusCode::NOT_FOUND,
            format!("Job {id} not found or could not be removed."),
        ));
    }
    Ok((
        axum::http::StatusCode::OK,
        format!("Job {id} has been removed."),
    ))
}
