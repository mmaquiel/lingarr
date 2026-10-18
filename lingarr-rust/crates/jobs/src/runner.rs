use crate::{
    DbJobQueue,
    storage::{StoredRequest, later},
};
use chrono::{DateTime, Utc};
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
    collections::{HashMap, HashSet},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio::{
    task::{JoinHandle, JoinSet},
    time::{Instant, MissedTickBehavior},
};
use tokio_util::sync::CancellationToken;

tokio::task_local! {
    /// The running job's id and its shutdown signal, visible to its handler future.
    static RUN: (String, CancellationToken);
}

/// Tells runtime shutdown apart from user cancellation (04 §Startup sequence step 3).
///
/// Both fire `ctx.cancel`. On shutdown the runner records the run as interrupted: the
/// row stays `Processing` with no final `JobStateUpdated`, and startup recovery treats
/// it as an orphan. A handler whose token fired should therefore check
/// [`is_shutdown`](Self::is_shutdown) before persisting a cancelled outcome of its
/// own, and simply return `Err(Cancelled)` on shutdown. `TranslationJob` in particular must keep the request status as
/// is on shutdown (Pending/InProgress, so recovery resumes it) and only write
/// `Cancelled` / "Translation was cancelled" (05 §7 step 12) for a user cancel.
///
/// The answer is available inside the handler's own task (the future returned by
/// [`JobHandler::run`]); tasks the handler spawns see `false`.
pub trait JobContextExt {
    /// True once the runtime is shutting down this run (as opposed to a user cancel).
    fn is_shutdown(&self) -> bool;
}

impl JobContextExt for JobContext {
    fn is_shutdown(&self) -> bool {
        RUN.try_with(|(id, shutdown)| id == self.job_id.as_str() && shutdown.is_cancelled())
            .unwrap_or(false)
    }
}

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
    /// Refreshes `jobs.heartbeat_at` and renews the run's per-type lock.
    pub heartbeat_interval: Duration,
    pub lock_retry_delay: Duration,
    pub retry_base_delay: Duration,
    pub shutdown_timeout: Duration,
    /// Tries for each bookkeeping write (final state, requeue, lock release).
    pub persist_attempts: u32,
    /// First delay between those tries; doubles after each failure.
    pub persist_retry_delay: Duration,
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
            persist_attempts: 5,
            persist_retry_delay: Duration::from_millis(200),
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
    /// Ids of the runs this runner is executing (lock owners).
    active: Mutex<HashSet<String>>,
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
            active: Mutex::default(),
        }
    }

    pub fn with_config(mut self, config: RunnerConfig) -> Self {
        self.config = config;
        self
    }

    /// Start workers and the scheduler. Cancelling shutdown first stops claims and
    /// the scheduler, then interrupts running handlers (their `ctx.cancel` fires and
    /// [`JobContextExt::is_shutdown`] is true) and waits at most `shutdown_timeout`.
    /// Interrupted runs stay `Processing` without a final event, so startup recovery
    /// handles them (04 §Startup sequence step 3); jobs claimed but not yet started go
    /// back to `Enqueued`. Handlers still running after the timeout are aborted and
    /// their locks released within a second `shutdown_timeout`.
    /// Dropping the returned handle detaches it, as with `tokio::spawn`; cancel
    /// shutdown and await the handle to stop it. Aborting it aborts child tasks.
    pub fn start(self, shutdown: CancellationToken) -> JoinHandle<()> {
        tokio::spawn(async move {
            let runner = Arc::new(self);
            let stop = shutdown.child_token();
            let interrupt = CancellationToken::new();
            let mut tasks = JoinSet::new();
            for _ in 0..runner.workers {
                let runner = runner.clone();
                let stop = stop.clone();
                let interrupt = interrupt.clone();
                tasks.spawn(async move { runner.worker(stop, interrupt).await });
            }
            let scheduler = runner.clone();
            let scheduler_stop = stop.clone();
            tasks.spawn(async move { scheduler.scheduler(scheduler_stop).await });
            tokio::select! {
                _ = shutdown.cancelled() => {},
                result = tasks.join_next() => { if let Err(error) = result.unwrap_or(Ok(())) { tracing::error!(%error, "job runtime task panicked"); } }
            }
            // Stop claiming before interrupting, so a claim racing shutdown is put back
            // rather than started.
            stop.cancel();
            interrupt.cancel();
            let drained = tokio::time::timeout(runner.config.shutdown_timeout, async {
                while let Some(result) = tasks.join_next().await {
                    if let Err(error) = result {
                        tracing::error!(%error, "job runtime task failed during shutdown");
                    }
                }
            })
            .await;
            if drained.is_err() {
                let active: Vec<_> = runner.active.lock().unwrap().iter().cloned().collect();
                tasks.abort_all();
                while tasks.join_next().await.is_some() {}
                // Aborted runs stay Processing: orphans for startup recovery.
                let cleanup = async {
                    for id in &active {
                        runner.release_lock(id).await?;
                    }
                    Ok::<_, LingarrError>(())
                };
                match tokio::time::timeout(runner.config.shutdown_timeout, cleanup).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        tracing::error!(%error, "cannot release aborted job locks")
                    }
                    Err(_) => tracing::error!(
                        "job shutdown lock cleanup timed out; startup recovery required"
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

    async fn worker(&self, stop: CancellationToken, interrupt: CancellationToken) {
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
                    self.execute(job, &stop, &interrupt).await;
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
        self.queue.fault("acquire_lock")?;
        let now = Utc::now();
        let backend = self.db.get_database_backend();
        let result = self.db.query_one_raw(Statement::from_sql_and_values(backend,
            "INSERT INTO job_locks (name, owner, locked_until) VALUES ($1, $2, $3) ON CONFLICT (name) DO UPDATE SET owner = excluded.owner, locked_until = excluded.locked_until WHERE job_locks.locked_until <= $4 RETURNING name",
            [name.into(), owner.into(), later(now, timeout)?.into(), now.into()])).await.map_err(LingarrError::database)?;
        Ok(result.is_some())
    }

    async fn release_lock(&self, owner: &str) -> Result<()> {
        self.queue.fault("release_lock")?;
        job_locks::Entity::delete_many()
            .filter(job_locks::Column::Owner.eq(owner))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?;
        Ok(())
    }

    async fn heartbeat(&self, id: &str, lock: Option<&(String, Duration)>) -> Result<()> {
        self.queue.fault("heartbeat")?;
        let now = Utc::now();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::HeartbeatAt, Expr::value(now))
            .col_expr(jobs::Column::UpdatedAt, Expr::value(now))
            .filter(jobs::Column::Id.eq(id))
            .filter(jobs::Column::State.eq(State::Processing))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?;
        // A lock is stale only once its owner stops renewing it (04 “Per-job-type
        // locks”), so a run longer than the timeout keeps it. Owner-checked.
        if let Some((name, timeout)) = lock {
            job_locks::Entity::update_many()
                .col_expr(
                    job_locks::Column::LockedUntil,
                    Expr::value(later(now, *timeout)?),
                )
                .filter(job_locks::Column::Name.eq(name))
                .filter(job_locks::Column::Owner.eq(id))
                .exec(&self.db)
                .await
                .map_err(LingarrError::database)?;
        }
        Ok(())
    }

    async fn stored_state(&self, id: &str) -> Result<Option<State>> {
        self.queue.fault("state_read")?;
        Ok(jobs::Entity::find_by_id(id)
            .one(&self.db)
            .await
            .map_err(LingarrError::database)?
            .map(|j| j.state))
    }

    /// Put a claimed run back without consuming an attempt (lock contention or a
    /// claim that raced shutdown); `delay` postpones it, `None` keeps its `run_at`.
    async fn write_requeue(&self, job: &jobs::Model, delay: Option<Duration>) -> Result<()> {
        self.queue.fault("requeue")?;
        let now = Utc::now();
        let mut update = jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Enqueued))
            .col_expr(
                jobs::Column::Attempt,
                sea_orm::ExprTrait::sub(Expr::col(jobs::Column::Attempt), 1),
            )
            .col_expr(
                jobs::Column::StartedAt,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(
                jobs::Column::HeartbeatAt,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(jobs::Column::UpdatedAt, Expr::value(now));
        if let Some(delay) = delay {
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

    /// Compare-and-set the run's final row; false when it is no longer Processing
    /// (a user cancellation or recovery won).
    async fn write_final(
        &self,
        job: &jobs::Model,
        state: State,
        error: Option<&str>,
        run_at: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        self.queue.fault("finish")?;
        let now = Utc::now();
        let mut update = jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(state))
            .col_expr(jobs::Column::UpdatedAt, Expr::value(now))
            .col_expr(jobs::Column::Error, Expr::value(error.map(str::to_owned)))
            .col_expr(
                jobs::Column::FinishedAt,
                Expr::value(run_at.is_none().then_some(now)),
            );
        if let Some(run_at) = run_at {
            update = update.col_expr(jobs::Column::RunAt, Expr::value(run_at));
        }
        Ok(update
            .filter(jobs::Column::Id.eq(&job.id))
            .filter(jobs::Column::State.eq(State::Processing))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?
            .rows_affected
            > 0)
    }

    /// Bounded retries with doubling delay for bookkeeping writes. `None` after the
    /// last failure; the row then stays as it was (Processing rows are orphans for
    /// startup recovery).
    async fn persist<T, F, Fut>(&self, what: &str, id: &str, mut op: F) -> Option<T>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let attempts = self.config.persist_attempts.max(1);
        let mut delay = self.config.persist_retry_delay;
        for attempt in 1..=attempts {
            match op().await {
                Ok(value) => return Some(value),
                Err(error) if attempt < attempts => {
                    tracing::warn!(%error, job_id = id, attempt, "{what} failed; retrying");
                    tokio::time::sleep(delay).await;
                    delay = delay.saturating_mul(2);
                }
                Err(error) => {
                    tracing::error!(%error, job_id = id, attempt, "{what} failed; giving up")
                }
            }
        }
        None
    }

    async fn requeue(&self, job: &jobs::Model, delay: Option<Duration>) {
        self.persist("job requeue", &job.id, || self.write_requeue(job, delay))
            .await;
    }

    async fn release(&self, id: &str) {
        self.persist("job lock release", id, || self.release_lock(id))
            .await;
    }

    /// Run one claimed job to its single, persisted outcome. Every path ends with
    /// the row requeued, finalised, or deliberately left Processing (shutdown or
    /// exhausted DB retries), the lock released, and at most one final event that
    /// matches the stored state.
    pub(crate) async fn execute(
        &self,
        job: jobs::Model,
        stop: &CancellationToken,
        interrupt: &CancellationToken,
    ) {
        if stop.is_cancelled() {
            return self.requeue(&job, None).await;
        }
        let stored = StoredRequest::decode(&job.args, &job.job_type);
        let handler = self.registry.get(&job.job_type);
        let retryable = stored.is_ok() && handler.is_some();
        let lock = match (&stored, &handler) {
            (Ok(stored), Some(_)) => stored.lingarr_job_v1.lock.clone(),
            _ => None,
        };
        if let Some((name, timeout)) = &lock {
            match self.acquire_lock(name, &job.id, *timeout).await {
                Ok(true) => {}
                Ok(false) => {
                    return self.requeue(&job, Some(self.config.lock_retry_delay)).await;
                }
                Err(error) => {
                    tracing::error!(%error, job_id = %job.id, "job lock acquisition failed; deferring");
                    // The insert may have committed even though its reply was lost.
                    self.release(&job.id).await;
                    return self.requeue(&job, Some(self.config.lock_retry_delay)).await;
                }
            }
        }
        let token = CancellationToken::new();
        let shutdown = CancellationToken::new();
        self.queue
            .running
            .lock()
            .unwrap()
            .insert(job.id.clone(), token.clone());
        self.active.lock().unwrap().insert(job.id.clone());
        let _guard = RunGuard {
            runner: self,
            id: job.id.clone(),
            token: token.clone(),
        };
        if stop.is_cancelled() {
            self.requeue(&job, None).await;
            return self.release(&job.id).await;
        }
        // A cancel may commit between claim and registration. Re-read after
        // registration; any later cancellation sees the token in the shared map. On a
        // read failure the final compare-and-set still detects the cancellation.
        match self.stored_state(&job.id).await {
            Ok(Some(State::Processing)) => {}
            Ok(_) => token.cancel(),
            Err(error) => {
                tracing::warn!(%error, job_id = %job.id, "cannot re-read claimed job state")
            }
        }
        let reporter = JobStateReporter::new(self.bus.clone(), &job.job_type);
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
                    let run = Run {
                        job: &job,
                        lock: lock.as_ref(),
                        token: &token,
                        shutdown: &shutdown,
                    };
                    self.run_handler(run, handler, context, stored.args, interrupt)
                        .await
                }
            }
        };
        if shutdown.is_cancelled() {
            tracing::info!(job_id = %job.id, "job interrupted by shutdown; left Processing for startup recovery");
        } else {
            let result = if token.is_cancelled() {
                Err(LingarrError::Cancelled)
            } else {
                outcome
            };
            self.finish(&job, &result, retryable, &reporter).await;
        }
        self.release(&job.id).await;
    }

    async fn run_handler(
        &self,
        run: Run<'_>,
        handler: Arc<dyn JobHandler>,
        context: JobContext,
        args: serde_json::Value,
        interrupt: &CancellationToken,
    ) -> Result<()> {
        let scope = (run.job.id.clone(), run.shutdown.clone());
        let future =
            AssertUnwindSafe(RUN.scope(scope, async move { handler.run(context, args).await }))
                .catch_unwind();
        tokio::pin!(future);
        let period = self.config.heartbeat_interval.max(Duration::from_millis(1));
        let mut heartbeat = tokio::time::interval_at(Instant::now() + period, period);
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut interrupted = false;
        loop {
            tokio::select! {
                result = &mut future => break result.unwrap_or_else(|panic| {
                    let message = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("non-string panic");
                    Err(LingarrError::Internal(format!("job handler panicked: {message}")))
                }),
                _ = interrupt.cancelled(), if !interrupted => {
                    interrupted = true;
                    // A user cancellation that already fired keeps its meaning.
                    if !run.token.is_cancelled() {
                        run.shutdown.cancel();
                        run.token.cancel();
                    }
                }
                _ = heartbeat.tick() => {
                    if let Err(error) = self.heartbeat(&run.job.id, run.lock).await { tracing::error!(%error, job_id = %run.job.id, "job heartbeat failed"); }
                }
            }
        }
    }

    /// Decide the final state once, persist it with retries, then publish only what
    /// was actually stored.
    async fn finish(
        &self,
        job: &jobs::Model,
        result: &Result<()>,
        retryable: bool,
        reporter: &JobStateReporter,
    ) {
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
        let run_at = retry.then(|| {
            let delay = self.config.retry_base_delay.saturating_mul(
                2u32.saturating_pow((job.attempt.saturating_sub(1) as u32).min(20)),
            );
            // The exponent cap keeps the delay far inside chrono's range.
            later(now, delay).unwrap_or(now)
        });
        let error = result.as_ref().err().map(ToString::to_string);
        let stored = self
            .persist("job finalisation", &job.id, || {
                self.write_final(job, state, error.as_deref(), run_at)
            })
            .await;
        match stored {
            // A retry publishes this attempt's Failed; the next attempt reports anew.
            Some(true) => {
                reporter.finish_with(result);
            }
            // Cancellation (or recovery) changed the row first: report what it stored.
            Some(false) => {
                if let Some(Some(state)) = self
                    .persist("job state read", &job.id, || self.stored_state(&job.id))
                    .await
                {
                    reporter.finish(state.into());
                }
            }
            // Still Processing: an orphan for startup recovery, so no final event.
            None => {}
        }
    }
}

struct Run<'a> {
    job: &'a jobs::Model,
    lock: Option<&'a (String, Duration)>,
    token: &'a CancellationToken,
    shutdown: &'a CancellationToken,
}

/// Drops in-process registrations on every exit, including aborts. It publishes
/// nothing: an aborted run stays Processing for startup recovery.
struct RunGuard<'a> {
    runner: &'a JobRunner,
    id: String,
    token: CancellationToken,
}
impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.token.cancel();
        self.runner.queue.running.lock().unwrap().remove(&self.id);
        self.runner.active.lock().unwrap().remove(&self.id);
    }
}
