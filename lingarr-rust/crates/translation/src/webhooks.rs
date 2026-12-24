//! Vetted minimal webhook arguments and Download-only enqueue helpers (04; Q35).
use crate::{automation::AutomationJobs, chain::check};
use futures::future::BoxFuture;
use lingarr_core::{
    LingarrError, Result,
    jobs::{JobContext, JobHandler, JobId, JobKind, JobQueue, WebhookJobArgs},
};
use lingarr_types::{
    enums::MediaType,
    webhook::{RadarrWebhookPayload, SonarrWebhookPayload},
};
use std::sync::Arc;

pub struct WebhookJob {
    jobs: Arc<AutomationJobs>,
}
impl WebhookJob {
    pub fn new(jobs: Arc<AutomationJobs>) -> Self {
        Self { jobs }
    }
    /// Test and non-import events succeed without enqueuing, even without media ids.
    /// W2-api should answer Test in the route and use these helpers for all others.
    pub async fn enqueue_radarr(
        queue: &dyn JobQueue,
        payload: &RadarrWebhookPayload,
    ) -> Result<Option<JobId>> {
        if payload.event_type.as_deref() != Some("Download") {
            return Ok(None);
        }
        let movie_id = payload
            .movie
            .as_ref()
            .filter(|m| m.id > 0)
            .ok_or_else(|| {
                LingarrError::InvalidInput("Movie with a positive id is required".into())
            })?
            .id;
        queue
            .enqueue(
                JobKind::Webhook
                    .request()
                    .with_args(&WebhookJobArgs::Radarr { movie_id })?,
            )
            .await
            .map(Some)
    }
    pub async fn enqueue_sonarr(
        queue: &dyn JobQueue,
        payload: &SonarrWebhookPayload,
    ) -> Result<Option<JobId>> {
        if payload.event_type.as_deref() != Some("Download") {
            return Ok(None);
        }
        let series_id = payload
            .series
            .as_ref()
            .filter(|m| m.id > 0)
            .ok_or_else(|| {
                LingarrError::InvalidInput("Series with a positive id is required".into())
            })?
            .id;
        let episodes = payload
            .episodes
            .as_ref()
            .ok_or_else(|| LingarrError::InvalidInput("Episodes are required".into()))?;
        let episode_ids: Vec<_> = episodes
            .iter()
            .filter_map(|episode| {
                if episode.id > 0 {
                    Some(episode.id)
                } else {
                    tracing::warn!(
                        episode_id = episode.id,
                        series_id,
                        "Skipping Sonarr episode with invalid id"
                    );
                    None
                }
            })
            .collect();
        if episode_ids.is_empty() {
            return Err(LingarrError::InvalidInput(
                "At least one episode with a positive id is required".into(),
            ));
        }
        queue
            .enqueue(
                JobKind::Webhook
                    .request()
                    .with_args(&WebhookJobArgs::Sonarr {
                        series_id,
                        episode_ids,
                    })?,
            )
            .await
            .map(Some)
    }
    async fn execute(&self, ctx: &JobContext, args: WebhookJobArgs) -> Result<()> {
        let sync = &self.jobs.requests.inner.deps.media_sync;
        let refresh = async {
            match args {
                WebhookJobArgs::Radarr { movie_id } if movie_id > 0 => {
                    let id = sync.refresh_imported_movie(movie_id).await?;
                    Ok((MediaType::Movie, id.into_iter().collect::<Vec<_>>()))
                }
                WebhookJobArgs::Sonarr {
                    series_id,
                    episode_ids,
                } if series_id > 0
                    && !episode_ids.is_empty()
                    && episode_ids.iter().all(|id| *id > 0) =>
                {
                    let ids = sync
                        .refresh_imported_episodes(series_id, episode_ids)
                        .await?;
                    Ok((MediaType::Episode, ids))
                }
                _ => Err(LingarrError::InvalidInput(
                    "Invalid webhook media ids".into(),
                )),
            }
        };
        let (kind, ids) = tokio::select! {
            biased;
            () = ctx.cancel.cancelled() => return Err(LingarrError::Cancelled),
            result = refresh => result.map_err(|error| match error {
                LingarrError::Http { status, .. } => LingarrError::Http {
                    status,
                    body: "Import refresh failed".into(),
                },
                error => error,
            })?,
        };
        if ids.is_empty() {
            tracing::warn!(?kind, "Webhook media could not be resolved after refresh");
        }
        for id in ids {
            check(&ctx.cancel)?;
            self.jobs.processor.process(id, kind, &ctx.cancel).await?;
        }
        Ok(())
    }
}
impl JobHandler for WebhookJob {
    fn job_type(&self) -> &'static str {
        JobKind::Webhook.name()
    }
    fn run(&self, ctx: JobContext, args: serde_json::Value) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let args = serde_json::from_value(args).map_err(|e| {
                LingarrError::InvalidInput(format!("Invalid WebhookJob arguments: {e}"))
            })?;
            let result = self.execute(&ctx, args).await;
            if let Err(error) = &result {
                tracing::error!(%error, "Webhook processing failed");
            }
            result
        })
    }
}
