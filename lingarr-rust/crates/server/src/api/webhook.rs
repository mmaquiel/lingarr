//! 02 §Webhooks; Q35: Test succeeds, only Download can enqueue work.
use super::{ApiJson, Result, invalid, message};
use crate::app::AppState;
use axum::{Json, Router, extract::State, routing::post};
use lingarr_core::jobs::JobId;
use lingarr_translation::webhooks::WebhookJob;
use lingarr_types::{error::ErrorBody, webhook::*};
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/radarr", post(radarr))
        .route("/sonarr", post(sonarr))
}
fn enqueue_response(job: Option<JobId>) -> Json<ErrorBody> {
    match job {
        Some(_) => message("Webhook received and queued for processing"),
        None => message("Webhook ignored. Only Download events trigger processing."),
    }
}

async fn radarr(
    State(s): State<AppState>,
    ApiJson(p): ApiJson<RadarrWebhookPayload>,
) -> Result<Json<ErrorBody>> {
    if p.event_type.as_deref() == Some("Test") {
        return Ok(message("Test webhook received successfully"));
    }
    if p.movie.as_ref().is_none_or(|m| m.id <= 0) {
        return Err(invalid("Invalid webhook payload: missing movie data"));
    }
    let job = WebhookJob::enqueue_radarr(s.jobs.as_ref(), &p).await?;
    Ok(enqueue_response(job))
}
async fn sonarr(
    State(s): State<AppState>,
    ApiJson(p): ApiJson<SonarrWebhookPayload>,
) -> Result<Json<ErrorBody>> {
    if p.event_type.as_deref() == Some("Test") {
        return Ok(message("Test webhook received successfully"));
    }
    if p.series.as_ref().is_none_or(|m| m.id <= 0) {
        return Err(invalid(
            "Invalid webhook payload: missing series or episode data",
        ));
    }
    if p.episodes.as_ref().is_none_or(|e| e.is_empty()) {
        return Err(invalid(
            "Invalid webhook payload: missing series or episode data",
        ));
    }
    let job = WebhookJob::enqueue_sonarr(s.jobs.as_ref(), &p).await?;
    Ok(enqueue_response(job))
}
