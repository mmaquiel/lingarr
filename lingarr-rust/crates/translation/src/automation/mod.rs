//! Job catalogue handlers and shared process-lifetime rotation (04; Q11, Q40).
pub mod recurring;

use crate::{
    TranslationJob, TranslationRequestService, chain::check, processor::MediaSubtitleProcessor,
};
use chrono::{DateTime, Utc};
use futures::future::BoxFuture;
use lingarr_core::{
    LingarrError, Result,
    jobs::{JobContext, JobHandler, JobKind},
    settings,
};
use lingarr_db::entities::{
    enums::TranslationStatus as Status, episodes, movies, seasons, shows,
    translation_requests as requests,
};
use lingarr_integrations::{ArrMediaSync, SyncSummary};
use lingarr_jobs::{DbJobQueue, HandlerRegistry};
use lingarr_types::{enums::MediaType, statistics::Counts};
use sea_orm::{ColumnTrait, Condition, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Full-sync seam retains integration summaries and makes job wrappers fakeable.
/// Production uses ArrMediaSync's transactional MovieSync/ShowSync implementations.
pub trait LibrarySync: Send + Sync {
    fn movies(&self) -> BoxFuture<'_, Result<SyncSummary>>;
    fn shows(&self) -> BoxFuture<'_, Result<SyncSummary>>;
}
impl LibrarySync for ArrMediaSync {
    fn movies(&self) -> BoxFuture<'_, Result<SyncSummary>> {
        Box::pin(self.movies.sync_all())
    }
    fn shows(&self) -> BoxFuture<'_, Result<SyncSummary>> {
        Box::pin(self.shows.sync_all())
    }
}
#[derive(Default)]
struct Rotation {
    movies: usize,
    episodes: usize,
}

/// Keep this instance alive for the process lifetime; handlers share rotation.
/// The supplied queue must be the same instance used by the request service/runner.
pub struct AutomationJobs {
    pub(crate) requests: TranslationRequestService,
    pub(crate) processor: MediaSubtitleProcessor,
    queue: Arc<DbJobQueue>,
    sync: Arc<dyn LibrarySync>,
    rotation: Mutex<Rotation>,
}
impl AutomationJobs {
    pub fn new(
        requests: TranslationRequestService,
        queue: Arc<DbJobQueue>,
        sync: Arc<dyn LibrarySync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            processor: MediaSubtitleProcessor::new(requests.clone()),
            requests,
            queue,
            sync,
            rotation: Mutex::new(Rotation::default()),
        })
    }
    async fn sync(&self, movies: bool, cancel: &CancellationToken) -> Result<()> {
        let result = tokio::select! {
            biased;
            () = cancel.cancelled() => Err(LingarrError::Cancelled),
            result = async { if movies { self.sync.movies().await } else { self.sync.shows().await } } => result,
        };
        match result {
            Ok(summary) => {
                tracing::info!(
                    media = if movies { "movies" } else { "shows" },
                    ?summary,
                    "Media sync completed"
                );
                Ok(())
            }
            Err(error) => {
                tracing::error!(%error, movies, "Media sync failed");
                Err(error)
            }
        }
    }
    async fn automated(&self, cancel: &CancellationToken) -> Result<()> {
        let mut rotation = self.rotation.lock().await;
        check(cancel)?;
        let store = self.requests.inner.deps.settings.as_ref();
        let values = store
            .get_many(&[
                settings::AUTOMATION_ENABLED,
                settings::TRANSLATION_CYCLE,
                settings::MAX_TRANSLATIONS_PER_RUN,
                settings::MOVIE_AGE_THRESHOLD,
                settings::SHOW_AGE_THRESHOLD,
            ])
            .await?;
        let text = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
        if text(settings::AUTOMATION_ENABLED) != "true" {
            tracing::info!("Automatic translation disabled");
            return Ok(());
        }
        let movies_first = text(settings::TRANSLATION_CYCLE) == "true";
        store
            .set(
                settings::TRANSLATION_CYCLE,
                if movies_first { "false" } else { "true" },
            )
            .await?;
        let limit =
            settings::parse_i64_or(text(settings::MAX_TRANSLATIONS_PER_RUN), 0).max(0) as usize;
        let movie_age = settings::parse_i64_or(text(settings::MOVIE_AGE_THRESHOLD), 0);
        let show_age = settings::parse_i64_or(text(settings::SHOW_AGE_THRESHOLD), 0);
        let mut initiated = 0;
        for movie_phase in [movies_first, !movies_first] {
            if initiated >= limit {
                break;
            }
            let candidates = self.candidates(movie_phase, movie_age, show_age).await?;
            let index = if movie_phase {
                &mut rotation.movies
            } else {
                &mut rotation.episodes
            };
            if candidates.is_empty() {
                *index = 0;
                continue;
            }
            if *index >= candidates.len() {
                *index = 0;
            }
            for _ in 0..candidates.len() {
                if initiated >= limit {
                    break;
                }
                check(cancel)?;
                let candidate = &candidates[*index];
                *index = (*index + 1) % candidates.len();
                let result = async {
                    if !should_process(candidate, Utc::now()).await? {
                        return Ok(false);
                    }
                    self.processor
                        .process(candidate.id, candidate.kind, cancel)
                        .await
                }
                .await;
                match result {
                    Ok(true) => initiated += 1,
                    Ok(false) => {}
                    Err(error) if error.is_cancelled() => return Err(error),
                    Err(error) => {
                        tracing::warn!(id = candidate.id, kind = ?candidate.kind, %error, "Skipping automatic translation candidate")
                    }
                }
            }
        }
        tracing::info!(initiated, "Automatic translation cycle completed");
        Ok(())
    }
    async fn candidates(
        &self,
        movie_phase: bool,
        movie_age: i64,
        show_age: i64,
    ) -> Result<Vec<Candidate>> {
        let db = &self.requests.inner.deps.db;
        if movie_phase {
            return Ok(movies::Entity::find()
                .filter(movies::Column::IncludeInTranslation.eq(true))
                .order_by_asc(movies::Column::Id)
                .all(db)
                .await
                .map_err(LingarrError::database)?
                .into_iter()
                .map(|m| Candidate {
                    id: m.id,
                    kind: MediaType::Movie,
                    path: m.path,
                    name: m.file_name,
                    date_added: m.date_added,
                    threshold: m
                        .translation_age_threshold
                        .map(i64::from)
                        .unwrap_or(movie_age),
                })
                .collect());
        }
        let included: HashMap<_, _> = shows::Entity::find()
            .filter(shows::Column::IncludeInTranslation.eq(true))
            .all(db)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .map(|s| {
                (
                    s.id,
                    s.translation_age_threshold
                        .map(i64::from)
                        .unwrap_or(show_age),
                )
            })
            .collect();
        let included_seasons: HashMap<_, _> = seasons::Entity::find()
            .filter(seasons::Column::IncludeInTranslation.eq(true))
            .all(db)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .filter_map(|s| included.get(&s.show_id).map(|age| (s.id, *age)))
            .collect();
        Ok(episodes::Entity::find()
            .filter(episodes::Column::IncludeInTranslation.eq(true))
            .order_by_asc(episodes::Column::Id)
            .all(db)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .filter_map(|e| {
                included_seasons.get(&e.season_id).map(|age| Candidate {
                    id: e.id,
                    kind: MediaType::Episode,
                    path: e.path,
                    name: e.file_name,
                    date_added: e.date_added,
                    threshold: *age,
                })
            })
            .collect())
    }
    async fn cleanup(&self, cancel: &CancellationToken) -> Result<()> {
        check(cancel)?;
        let cutoff = Utc::now() - chrono::Duration::days(7);
        let removed = {
            let _guard = self.requests.inner.gate.lock().await;
            requests::Entity::delete_many()
                .filter(requests::Column::Status.is_in([
                    Status::Completed,
                    Status::Failed,
                    Status::Cancelled,
                    Status::Interrupted,
                ]))
                .filter(
                    Condition::any()
                        .add(requests::Column::CompletedAt.lt(cutoff))
                        .add(
                            Condition::all()
                                .add(requests::Column::CompletedAt.is_null())
                                .add(requests::Column::UpdatedAt.lt(cutoff)),
                        ),
                )
                .exec(&self.requests.inner.deps.db)
                .await
                .map_err(LingarrError::database)?
                .rows_affected
        };
        check(cancel)?;
        let jobs = self
            .queue
            .delete_finished_older_than(Duration::from_secs(7 * 86400))
            .await?;
        check(cancel)?;
        let cache_files = self.requests.inner.deps.media.prune_cache().await?;
        tracing::info!(
            requests = removed,
            jobs,
            cache_files,
            "Weekly cleanup completed"
        );
        Ok(())
    }
    async fn statistics(&self, cancel: &CancellationToken) -> Result<()> {
        let deps = &self.requests.inner.deps;
        let movies = movies::Entity::find()
            .order_by_asc(movies::Column::Id)
            .all(&deps.db)
            .await
            .map_err(LingarrError::database)?;
        let episodes = episodes::Entity::find()
            .count(&deps.db)
            .await
            .map_err(LingarrError::database)?;
        let seasons = seasons::Entity::find()
            .order_by_asc(seasons::Column::Id)
            .all(&deps.db)
            .await
            .map_err(LingarrError::database)?;
        let mut paths = Vec::<String>::new();
        let mut scan_paths: Vec<String> = movies.iter().filter_map(|m| m.path.clone()).collect();
        for season in seasons {
            if let Some(path) = season.path.filter(|s| !s.is_empty()) {
                // Preserve the original case-insensitive string-prefix skipping rule.
                let lower = path.to_lowercase();
                if !paths.iter().any(|p| lower.starts_with(p)) {
                    paths.push(lower);
                    scan_paths.push(path);
                }
            }
        }
        let mut counts = Counts::new();
        let mut total = 0;
        let mut failures = Vec::new();
        for path in scan_paths {
            check(cancel)?;
            let result = async {
                if !tokio::fs::metadata(&path).await?.is_dir() {
                    return Err(LingarrError::InvalidInput(format!(
                        "Not a directory: {path}"
                    )));
                }
                deps.media.scan_sidecars(&path).await
            }
            .await;
            match result {
                Ok(subtitles) => {
                    for subtitle in subtitles {
                        total += 1;
                        *counts.entry(subtitle.language).or_default() += 1;
                    }
                }
                Err(error) => {
                    tracing::warn!(%path, %error, "Subtitle inventory scan failed");
                    failures.push(format!("{path}: {error}"));
                }
            }
        }
        check(cancel)?;
        self.requests
            .statistics()
            .update_inventory(movies.len() as i32, episodes as i32, total, counts)
            .await?;
        if failures.is_empty() {
            Ok(())
        } else {
            Err(LingarrError::Internal(format!(
                "Subtitle inventory scan failed: {}",
                failures.join("; ")
            )))
        }
    }
}

struct Candidate {
    id: i32,
    kind: MediaType,
    path: Option<String>,
    name: Option<String>,
    date_added: Option<DateTime<Utc>>,
    threshold: i64,
}
/// Q11: inspect the media file, never a directory or subtitle's modification time.
async fn should_process(media: &Candidate, now: DateTime<Utc>) -> Result<bool> {
    let Some(path) = &media.path else {
        return Ok(false);
    };
    let mut modified = None;
    if let Some(name) = &media.name {
        match tokio::fs::read_dir(path).await {
            Ok(mut entries) => {
                while let Some(entry) = entries.next_entry().await? {
                    let file = entry.path();
                    let ext = file
                        .extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase();
                    if file.file_stem().is_some_and(|stem| stem == name.as_str())
                        && [
                            "mkv", "mp4", "avi", "m4v", "mov", "wmv", "ts", "m2ts", "webm", "mpg",
                            "mpeg", "iso", "vob",
                        ]
                        .contains(&ext.as_str())
                    {
                        let metadata = entry.metadata().await?;
                        if metadata.is_file() {
                            let time = DateTime::<Utc>::from(metadata.modified()?);
                            modified =
                                Some(modified.map_or(time, |old: DateTime<Utc>| old.max(time)));
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(modified
        .or(media.date_added)
        .is_some_and(|time| (now - time).num_seconds() >= media.threshold.saturating_mul(3600)))
}

// JobRunner alone starts/finishes the reporter AFTER persisting the result (Q40).
// Errors must propagate even for no-retry sync jobs; swallowing would report success.
macro_rules! handler {
    ($name:ident, $kind:ident, $method:ident $(, $arg:expr)?) => {
        pub struct $name { jobs: Arc<AutomationJobs> }
        impl $name { pub fn new(jobs: Arc<AutomationJobs>) -> Self { Self { jobs } } }
        impl JobHandler for $name {
            fn job_type(&self) -> &'static str { JobKind::$kind.name() }
            fn run(&self, ctx: JobContext, _args: serde_json::Value) -> BoxFuture<'_, Result<()>> {
                Box::pin(async move { self.jobs.$method($($arg,)? &ctx.cancel).await })
            }
        }
    };
}
handler!(SyncMovieJob, SyncMovie, sync, true);
handler!(SyncShowJob, SyncShow, sync, false);
handler!(AutomatedTranslationJob, AutomatedTranslation, automated);
handler!(CleanupJob, Cleanup, cleanup);
handler!(StatisticsJob, Statistics, statistics);

/// Register the entire catalogue once. Reuse the returned service for process lifetime.
/// Before workers start: register_recurring, delete_orphaned_processing, requests.recover.
pub fn wire_jobs(
    requests: TranslationRequestService,
    queue: Arc<DbJobQueue>,
    sync: Arc<dyn LibrarySync>,
    registry: &HandlerRegistry,
) -> Arc<AutomationJobs> {
    let jobs = AutomationJobs::new(requests.clone(), queue, sync);
    TranslationJob::register(requests, registry);
    registry.register(Arc::new(SyncMovieJob::new(jobs.clone())));
    registry.register(Arc::new(SyncShowJob::new(jobs.clone())));
    registry.register(Arc::new(AutomatedTranslationJob::new(jobs.clone())));
    registry.register(Arc::new(CleanupJob::new(jobs.clone())));
    registry.register(Arc::new(StatisticsJob::new(jobs.clone())));
    registry.register(Arc::new(crate::webhooks::WebhookJob::new(jobs.clone())));
    jobs
}
