use crate::{
    DbJobQueue,
    storage::{StoredRequest, later},
};
use chrono::Utc;
use futures::FutureExt;
use lingarr_core::{
    error::{LingarrError, Result},
    events::EventBus,
    jobs::{JobContext, JobHandler, JobId, JobStateReporter},
};
use lingarr_db::entities::{enums::JobState as State, job_locks, jobs};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, DbBackend, EntityTrait, FromQueryResult,
    QueryFilter, Statement, sea_query::Expr,
};
use std::{
    collections::HashMap,
    panic::AssertUnwindSafe,
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::{
    task::{JoinHandle, JoinSet},
    time::{Instant, MissedTickBehavior},
};
use tokio_util::sync::CancellationToken;

/// Handler dispatch by the exact persisted `job_type()` name.
#[derive(Clone, Default)]
pub struct HandlerRegistry(Arc<RwLock<HashMap<String, Arc<dyn JobHandler>>>>);

impl HandlerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or replace the implementation for this type.
    pub fn register(&self, handler: Arc<dyn JobHandler>) {
        self.0
            .write()
            .unwrap()
            .insert(handler.job_type().to_owned(), handler);
    }

    pub fn get(&self, job_type: &str) -> Option<Arc<dyn JobHandler>> {
        self.0.read().unwrap().get(job_type).cloned()
    }
}

/// Timing knobs allow deterministic, fast integration tests. Production defaults
/// follow 04 §Execution model. Polling is always clamped to at most one second.
#[derive(Clone, Debug)]
pub struct RunnerConfig {
    pub idle_poll: Duration,
    pub scheduler_interval: Duration,
    pub heartbeat_interval: Duration,
    pub lock_retry_delay: Duration,
    pub retry_base_delay: Duration,
    pub shutdown_timeout: Duration,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            idle_poll: Duration::from_secs(1),
            scheduler_interval: Duration::from_secs(15),
            heartbeat_interval: Duration::from_secs(30),
            lock_retry_delay: Duration::from_secs(5),
            retry_base_delay: Duration::from_secs(1),
            shutdown_timeout: Duration::from_secs(30),
        }
    }
}

pub struct JobRunner {
    db: DatabaseConnection,
    queue: Arc<DbJobQueue>,
    registry: HandlerRegistry,
    bus: EventBus,
    workers: usize,
    config: RunnerConfig,
}

impl JobRunner {
    pub fn new(
        db: DatabaseConnection,
        queue: Arc<DbJobQueue>,
        registry: HandlerRegistry,
        event_bus: EventBus,
        workers: usize,
    ) -> Self {
        Self {
            db,
            queue,
            registry,
            bus: event_bus,
            workers: workers.max(1),
            config: RunnerConfig::default(),
        }
    }

    pub fn with_config(mut self, config: RunnerConfig) -> Self {
        self.config = config;
        self
    }

    /// Start workers and the scheduler. Cancelling shutdown stops new claims,
    /// signals all running handlers, then waits at most `shutdown_timeout`.
    /// Forced DB finalization has a second timeout of the same length; if the DB
    /// is unavailable, startup orphan recovery must finish that cleanup.
    /// Dropping the returned handle detaches it, as with `tokio::spawn`; cancel
    /// shutdown and await the handle to stop it. Aborting it aborts child tasks.
    pub fn start(self, shutdown: CancellationToken) -> JoinHandle<()> {
        tokio::spawn(async move {
            let runner = Arc::new(self);
            let stop = shutdown.child_token();
            let mut tasks = JoinSet::new();
            for _ in 0..runner.workers {
                let runner = runner.clone();
                let stop = stop.clone();
                tasks.spawn(async move { runner.worker(stop).await });
            }
            let scheduler = runner.clone();
            let scheduler_stop = stop.clone();
            tasks.spawn(async move { scheduler.scheduler(scheduler_stop).await });
            tokio::select! {
                _ = shutdown.cancelled() => {},
                result = tasks.join_next() => { if let Some(Err(error)) = result { tracing::error!(%error, "job runtime task panicked"); } }
            }
            stop.cancel();
            let active: Vec<_> = runner
                .queue
                .running
                .lock()
                .unwrap()
                .iter()
                .map(|(id, token)| {
                    token.cancel();
                    id.clone()
                })
                .collect();
            let drained = tokio::time::timeout(runner.config.shutdown_timeout, async {
                while let Some(result) = tasks.join_next().await {
                    if let Err(error) = result {
                        tracing::error!(%error, "job runtime task failed during shutdown");
                    }
                }
            })
            .await;
            if drained.is_err() {
                tasks.abort_all();
                while tasks.join_next().await.is_some() {}
                // Aborted handler guards already published their final event.
                // Also cover claims committed while shutdown was being signalled,
                // before those workers could register their per-job tokens.
                let cleanup = async {
                    let mut ids = active;
                    ids.extend(
                        jobs::Entity::find()
                            .filter(jobs::Column::State.eq(State::Processing))
                            .all(&runner.db)
                            .await
                            .map_err(LingarrError::database)?
                            .into_iter()
                            .map(|job| job.id),
                    );
                    ids.sort();
                    ids.dedup();
                    for id in ids {
                        runner.force_cancel(&id).await?;
                    }
                    Ok::<_, LingarrError>(())
                };
                match tokio::time::timeout(runner.config.shutdown_timeout, cleanup).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        tracing::error!(%error, "cannot persist aborted job cancellation")
                    }
                    Err(_) => tracing::error!(
                        "job shutdown DB cleanup timed out; startup recovery required"
                    ),
                }
            }
        })
    }

    async fn scheduler(&self, stop: CancellationToken) {
        let mut interval =
            tokio::time::interval(self.config.scheduler_interval.max(Duration::from_millis(1)));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! { biased;
                _ = stop.cancelled() => return,
                _ = interval.tick() => {
                    if let Err(error) = self.queue.schedule_due(Utc::now()).await { tracing::error!(%error, "recurring job scheduler failed"); }
                }
            }
        }
    }

    async fn worker(&self, stop: CancellationToken) {
        let poll = self
            .config
            .idle_poll
            .clamp(Duration::from_millis(1), Duration::from_secs(1));
        loop {
            // Register before checking the DB so enqueue cannot race the idle wait.
            let notified = self.queue.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if stop.is_cancelled() {
                return;
            }
            match self.claim().await {
                Ok(Some(job)) => {
                    if let Err(error) = self.execute(job, stop.child_token()).await {
                        tracing::error!(%error, "job execution persistence failed");
                    }
                    continue;
                }
                Ok(None) => {}
                Err(error) => tracing::error!(%error, "job claim failed"),
            }
            tokio::select! { biased;
                _ = stop.cancelled() => return,
                _ = &mut notified => {},
                _ = tokio::time::sleep(poll) => {},
            }
        }
    }

    pub(crate) async fn claim(&self) -> Result<Option<jobs::Model>> {
        let backend = self.db.get_database_backend();
        let lock = if backend == DbBackend::Postgres {
            " FOR UPDATE SKIP LOCKED"
        } else {
            ""
        };
        let sql = format!(
            "UPDATE jobs SET state = 1, attempt = attempt + 1, started_at = $1, heartbeat_at = $1, updated_at = $1 WHERE id = (SELECT id FROM jobs WHERE state = 0 AND run_at <= $1 ORDER BY CASE queue WHEN 'movies' THEN 0 WHEN 'shows' THEN 1 WHEN 'system' THEN 2 WHEN 'translation' THEN 3 WHEN 'webhook' THEN 4 ELSE 5 END, run_at, id LIMIT 1{lock}) AND state = 0 RETURNING *"
        );
        self.db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                sql,
                [Utc::now().into()],
            ))
            .await
            .map_err(LingarrError::database)?
            .map(|row| jobs::Model::from_query_result(&row, "").map_err(LingarrError::database))
            .transpose()
    }

    async fn acquire_lock(&self, name: &str, owner: &str, timeout: Duration) -> Result<bool> {
        let now = Utc::now();
        let backend = self.db.get_database_backend();
        let result = self.db.query_one_raw(Statement::from_sql_and_values(backend,
            "INSERT INTO job_locks (name, owner, locked_until) VALUES ($1, $2, $3) ON CONFLICT (name) DO UPDATE SET owner = excluded.owner, locked_until = excluded.locked_until WHERE job_locks.locked_until <= $4 RETURNING name",
            [name.into(), owner.into(), later(now, timeout)?.into(), now.into()])).await.map_err(LingarrError::database)?;
        Ok(result.is_some())
    }

    async fn release_lock(&self, owner: &str) -> Result<()> {
        job_locks::Entity::delete_many()
            .filter(job_locks::Column::Owner.eq(owner))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?;
        Ok(())
    }

    async fn force_cancel(&self, id: &str) -> Result<()> {
        let now = Utc::now();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Cancelled))
            .col_expr(jobs::Column::FinishedAt, Expr::value(now))
            .col_expr(jobs::Column::UpdatedAt, Expr::value(now))
            .filter(jobs::Column::Id.eq(id))
            .filter(jobs::Column::State.eq(State::Processing))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?;
        self.release_lock(id).await
    }

    async fn execute(&self, job: jobs::Model, token: CancellationToken) -> Result<()> {
        let stored = StoredRequest::decode(&job.args, &job.job_type);
        let handler = self.registry.get(&job.job_type);
        let retryable = stored.is_ok() && handler.is_some();
        if handler.is_some()
            && let Ok(stored) = &stored
            && let Some((name, timeout)) = &stored.lingarr_job_v1.lock
            && !self.acquire_lock(name, &job.id, *timeout).await?
        {
            let now = Utc::now();
            jobs::Entity::update_many()
                .col_expr(jobs::Column::State, Expr::value(State::Enqueued))
                .col_expr(
                    jobs::Column::RunAt,
                    Expr::value(later(now, self.config.lock_retry_delay)?),
                )
                .col_expr(
                    jobs::Column::Attempt,
                    sea_orm::ExprTrait::sub(Expr::col(jobs::Column::Attempt), 1),
                )
                .col_expr(
                    jobs::Column::StartedAt,
                    Expr::value(Option::<chrono::DateTime<Utc>>::None),
                )
                .col_expr(
                    jobs::Column::HeartbeatAt,
                    Expr::value(Option::<chrono::DateTime<Utc>>::None),
                )
                .col_expr(jobs::Column::UpdatedAt, Expr::value(now))
                .filter(jobs::Column::Id.eq(&job.id))
                .filter(jobs::Column::State.eq(State::Processing))
                .exec(&self.db)
                .await
                .map_err(LingarrError::database)?;
            return Ok(());
        }
        let reporter = JobStateReporter::new(self.bus.clone(), &job.job_type);
        self.queue
            .running
            .lock()
            .unwrap()
            .insert(job.id.clone(), token.clone());
        let guard = RunGuard {
            queue: self.queue.clone(),
            id: job.id.clone(),
            token: token.clone(),
            reporter: reporter.clone(),
        };
        // A cancel may commit between claim and registration. Re-read after
        // registration; any later cancellation sees the token in the shared map.
        let current = jobs::Entity::find_by_id(job.id.clone())
            .one(&self.db)
            .await
            .map_err(LingarrError::database)?;
        if current
            .as_ref()
            .is_none_or(|j| j.state != State::Processing)
        {
            token.cancel();
        }
        reporter.start();
        let context = JobContext {
            job_id: JobId(job.id.clone()),
            job_type: job.job_type.clone(),
            attempt: job.attempt as u32,
            cancel: token.clone(),
            reporter: reporter.clone(),
        };
        let outcome = if token.is_cancelled() {
            Err(LingarrError::Cancelled)
        } else {
            match (stored, handler) {
                (Err(error), _) => Err(error),
                (_, None) => Err(LingarrError::Internal(format!(
                    "no handler registered for job type `{}`",
                    job.job_type
                ))),
                (Ok(stored), Some(handler)) => {
                    let future =
                        AssertUnwindSafe(async { handler.run(context, stored.args).await })
                            .catch_unwind();
                    tokio::pin!(future);
                    let period = self.config.heartbeat_interval.max(Duration::from_millis(1));
                    let mut heartbeat = tokio::time::interval_at(Instant::now() + period, period);
                    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Skip);
                    loop {
                        tokio::select! {
                            result = &mut future => break result.unwrap_or_else(|panic| {
                                let message = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("non-string panic");
                                Err(LingarrError::Internal(format!("job handler panicked: {message}")))
                            }),
                            _ = heartbeat.tick() => {
                                let now = Utc::now();
                                if let Err(error) = jobs::Entity::update_many().col_expr(jobs::Column::HeartbeatAt, Expr::value(now)).col_expr(jobs::Column::UpdatedAt, Expr::value(now)).filter(jobs::Column::Id.eq(&job.id)).filter(jobs::Column::State.eq(State::Processing)).exec(&self.db).await { tracing::error!(%error, job_id = %job.id, "job heartbeat failed"); }
                            }
                        }
                    }
                }
            }
        };
        let result = if token.is_cancelled() {
            Err(LingarrError::Cancelled)
        } else {
            outcome
        };
        let persistence = self.finish(&job, &result, retryable).await;
        // CAS makes DB cancellation win even if it raced the handler's return.
        let cancelled = jobs::Entity::find_by_id(job.id.clone())
            .one(&self.db)
            .await
            .map_err(LingarrError::database)?
            .is_some_and(|j| j.state == State::Cancelled);
        if cancelled {
            reporter.finish_with::<()>(&Err(LingarrError::Cancelled));
        } else {
            reporter.finish_with(&result);
        }
        let release = self.release_lock(&job.id).await;
        drop(guard);
        persistence.and(release)
    }

    async fn finish(&self, job: &jobs::Model, result: &Result<()>, retryable: bool) -> Result<()> {
        let now = Utc::now();
        let retry = retryable
            && result.as_ref().is_err_and(|e| !e.is_cancelled())
            && job.attempt < job.max_attempts;
        let state = if retry {
            State::Enqueued
        } else {
            match result {
                Ok(()) => State::Succeeded,
                Err(e) if e.is_cancelled() => State::Cancelled,
                Err(_) => State::Failed,
            }
        };
        let mut update = jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(state))
            .col_expr(jobs::Column::UpdatedAt, Expr::value(now))
            .col_expr(
                jobs::Column::Error,
                Expr::value(result.as_ref().err().map(ToString::to_string)),
            )
            .col_expr(
                jobs::Column::FinishedAt,
                Expr::value(if retry { None } else { Some(now) }),
            );
        if retry {
            let delay = self.config.retry_base_delay.saturating_mul(
                2u32.saturating_pow((job.attempt.saturating_sub(1) as u32).min(20)),
            );
            update = update.col_expr(jobs::Column::RunAt, Expr::value(later(now, delay)?));
        }
        update
            .filter(jobs::Column::Id.eq(&job.id))
            .filter(jobs::Column::State.eq(State::Processing))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?;
        Ok(())
    }
}

/// Abort safety for event publication and in-process registrations. Normal exits
/// have already finished the reporter, making the fallback a no-op (09 Q40).
struct RunGuard {
    queue: Arc<DbJobQueue>,
    id: String,
    token: CancellationToken,
    reporter: JobStateReporter,
}
impl Drop for RunGuard {
    fn drop(&mut self) {
        self.token.cancel();
        self.reporter
            .finish_with::<()>(&Err(LingarrError::Cancelled));
        self.queue.running.lock().unwrap().remove(&self.id);
    }
}
