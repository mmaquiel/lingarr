//! Job-queue contract (04 §Execution model, §Job catalogue; 07 §Job tables; 09 decision 3).
//!
//! `crates/jobs` implements [`JobQueue`] and runs [`JobHandler`]s; the domain crates
//! enqueue through the trait and implement handlers.

use crate::error::{LingarrError, Result};
use crate::events::EventBus;
use chrono::{DateTime, Utc};
use futures::future::BoxFuture;
use lingarr_types::enums::JobState;
use lingarr_types::events::{Event, JobStateUpdated};
use lingarr_types::schedule::RecurringJobStatus;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Id of one job run, stored in `jobs.id` and `translation_requests.job_id` (07 §Job
/// tables; e.g. a UUID chosen by the queue).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub String);

impl JobId {
    /// The id as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for JobId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for JobId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

/// Named queues (04 §Execution model). Declaration order is the claim priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueName {
    /// `movies` (highest priority).
    Movies,
    /// `shows`.
    Shows,
    /// `system`.
    System,
    /// `translation`.
    Translation,
    /// `webhook`.
    Webhook,
    /// `default` (lowest priority).
    Default,
}

impl QueueName {
    /// Every queue in claim-priority order: `movies, shows, system, translation, webhook,
    /// default` (04 §Execution model “Claiming”).
    pub const PRIORITY: [QueueName; 6] = [
        QueueName::Movies,
        QueueName::Shows,
        QueueName::System,
        QueueName::Translation,
        QueueName::Webhook,
        QueueName::Default,
    ];

    /// The name stored in `jobs.queue` (07 §Job tables).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Movies => "movies",
            Self::Shows => "shows",
            Self::System => "system",
            Self::Translation => "translation",
            Self::Webhook => "webhook",
            Self::Default => "default",
        }
    }

    /// Claim priority; 0 is claimed first (04 §Execution model “Claiming”).
    pub const fn priority(self) -> u8 {
        self as u8
    }
}

impl fmt::Display for QueueName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for QueueName {
    type Err = LingarrError;

    fn from_str(s: &str) -> Result<Self> {
        QueueName::PRIORITY
            .into_iter()
            .find(|q| q.as_str() == s)
            .ok_or_else(|| LingarrError::Internal(format!("unknown job queue `{s}`")))
    }
}

/// “Disable concurrent execution” lock of a job type (04 §Execution model “Per-job-type
/// locks”; 07 `job_locks`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockSpec {
    /// Lock name (`job_locks.name`); the job type name for catalogue jobs.
    pub name: String,
    /// How long the lock is held at most before it counts as stale.
    pub timeout: Duration,
}

/// A job to enqueue (04 §Execution model; 07 `jobs`). Build it with [`JobRequest::new`]
/// or [`JobKind::request`] and the `with_*` methods.
#[derive(Debug, Clone, PartialEq)]
pub struct JobRequest {
    /// Handler name, e.g. `TranslationJob` ([`JobHandler::job_type`]).
    pub job_type: String,
    /// Queue to run on.
    pub queue: QueueName,
    /// JSON arguments; ids only (04 §Execution model “Job arguments”).
    pub args: serde_json::Value,
    /// Earliest start; `None` = now.
    pub run_at: Option<DateTime<Utc>>,
    /// Total attempts incl. the first: catalogue “Retries” + 1 (04 §Execution model
    /// “Retries”). At least 1.
    pub max_attempts: u32,
    /// Optional per-type lock.
    pub lock: Option<LockSpec>,
}

impl JobRequest {
    /// A job of `job_type` on `queue` with `null` args, one attempt, no lock, run now.
    pub fn new(job_type: impl Into<String>, queue: QueueName) -> Self {
        Self {
            job_type: job_type.into(),
            queue,
            args: serde_json::Value::Null,
            run_at: None,
            max_attempts: 1,
            lock: None,
        }
    }

    /// Builder: arguments serialised to JSON.
    pub fn with_args<T: Serialize>(mut self, args: &T) -> Result<Self> {
        self.args =
            serde_json::to_value(args).map_err(|e| LingarrError::Internal(e.to_string()))?;
        Ok(self)
    }

    /// Builder: `retries` automatic retries (`max_attempts = retries + 1`).
    pub fn with_retries(mut self, retries: u32) -> Self {
        self.max_attempts = retries.saturating_add(1);
        self
    }

    /// Builder: a lock named `name` held at most `timeout`.
    pub fn with_lock(mut self, name: impl Into<String>, timeout: Duration) -> Self {
        self.lock = Some(LockSpec {
            name: name.into(),
            timeout,
        });
        self
    }

    /// Builder: start no earlier than `run_at`.
    pub fn at(mut self, run_at: DateTime<Utc>) -> Self {
        self.run_at = Some(run_at);
        self
    }
}

/// The job catalogue (04 §Job catalogue): type names, queues, retries and locks in one
/// place so every crate enqueues them the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// `SyncMovieJob`: movies queue, 0 retries, lock 5 min.
    SyncMovie,
    /// `SyncShowJob`: shows queue, 0 retries, lock 5 min.
    SyncShow,
    /// `AutomatedTranslationJob`: translation queue, 0 retries, lock 10 min.
    AutomatedTranslation,
    /// `TranslationJob`: translation queue, 0 retries, no lock; args [`TranslationJobArgs`].
    Translation,
    /// `WebhookJob`: webhook queue, 3 retries, lock 2 min; args [`WebhookJobArgs`].
    Webhook,
    /// `StatisticsJob`: system queue, recurring `0 0 * * *` UTC.
    Statistics,
    /// `CleanupJob`: system queue, recurring `0 0 * * 0` UTC.
    Cleanup,
}

impl JobKind {
    /// Every catalogue job.
    pub const ALL: [JobKind; 7] = [
        JobKind::SyncMovie,
        JobKind::SyncShow,
        JobKind::AutomatedTranslation,
        JobKind::Translation,
        JobKind::Webhook,
        JobKind::Statistics,
        JobKind::Cleanup,
    ];

    /// Type name: `jobs.job_type`, the recurring-job id and the `jobId` of
    /// `JobStateUpdated` (03 §job-progress).
    pub const fn name(self) -> &'static str {
        match self {
            Self::SyncMovie => "SyncMovieJob",
            Self::SyncShow => "SyncShowJob",
            Self::AutomatedTranslation => "AutomatedTranslationJob",
            Self::Translation => "TranslationJob",
            Self::Webhook => "WebhookJob",
            Self::Statistics => "StatisticsJob",
            Self::Cleanup => "CleanupJob",
        }
    }

    /// The catalogue job with type name `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Queue (04 §Job catalogue).
    pub const fn queue(self) -> QueueName {
        match self {
            Self::SyncMovie => QueueName::Movies,
            Self::SyncShow => QueueName::Shows,
            Self::AutomatedTranslation | Self::Translation => QueueName::Translation,
            Self::Webhook => QueueName::Webhook,
            Self::Statistics | Self::Cleanup => QueueName::System,
        }
    }

    /// Automatic retries (04 §Job catalogue).
    pub const fn retries(self) -> u32 {
        match self {
            Self::Webhook => 3,
            _ => 0,
        }
    }

    /// Lock timeout, if the job disables concurrent execution (04 §Job catalogue).
    pub const fn lock_timeout(self) -> Option<Duration> {
        match self {
            Self::SyncMovie | Self::SyncShow => Some(Duration::from_secs(5 * 60)),
            Self::AutomatedTranslation => Some(Duration::from_secs(10 * 60)),
            Self::Webhook => Some(Duration::from_secs(2 * 60)),
            _ => None,
        }
    }

    /// Fixed cron of recurring system jobs (04 §Job catalogue); sync and automation crons
    /// come from settings.
    pub const fn fixed_cron(self) -> Option<&'static str> {
        match self {
            Self::Statistics => Some("0 0 * * *"),
            Self::Cleanup => Some("0 0 * * 0"),
            _ => None,
        }
    }

    /// A request with this job's catalogue queue, retries and lock (lock name = type
    /// name), `null` args, run now.
    pub fn request(self) -> JobRequest {
        let request = JobRequest::new(self.name(), self.queue()).with_retries(self.retries());
        match self.lock_timeout() {
            Some(timeout) => request.with_lock(self.name(), timeout),
            None => request,
        }
    }
}

/// Arguments of `TranslationJob`: only the request id; the job reloads the row (04
/// §Execution model “Job arguments”; 09 Q30).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationJobArgs {
    /// `translation_requests.id`.
    pub request_id: i32,
}

/// Arguments of `WebhookJob`: the minimal Radarr/Sonarr ids (04 §Webhook processing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "source",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WebhookJobArgs {
    /// Radarr `{movie:{id}}`.
    Radarr {
        /// Radarr movie id.
        movie_id: i32,
    },
    /// Sonarr `{series:{id}, episodes:[{id}]}`.
    Sonarr {
        /// Sonarr series id.
        series_id: i32,
        /// Sonarr episode ids.
        episode_ids: Vec<i32>,
    },
}

/// A recurring job registration (04 §Execution model “Recurring jobs”; 07
/// `recurring_jobs`). Crons are 5-field and always UTC (09 Q13).
#[derive(Debug, Clone, PartialEq)]
pub struct RecurringJobSpec {
    /// Recurring id (= job type name for catalogue jobs).
    pub id: String,
    /// 5-field cron expression.
    pub cron: String,
    /// The job enqueued on each due run; its `run_at` is ignored.
    pub job: JobRequest,
}

impl RecurringJobSpec {
    /// A registration of a catalogue job under its own name.
    pub fn for_kind(kind: JobKind, cron: impl Into<String>) -> Self {
        Self {
            id: kind.name().to_owned(),
            cron: cron.into(),
            job: kind.request(),
        }
    }
}

/// A recurring job as listed by the queue (04 §Execution model; 02 §Schedule `GET /jobs`).
#[derive(Debug, Clone, PartialEq)]
pub struct RecurringJobInfo {
    /// Recurring id.
    pub id: String,
    /// 5-field cron.
    pub cron: String,
    /// Queue of the enqueued jobs.
    pub queue: QueueName,
    /// Handler name.
    pub job_type: String,
    /// Always `UTC` (09 Q13).
    pub time_zone: String,
    /// Next due time.
    pub next_run_at: Option<DateTime<Utc>>,
    /// Last time it was enqueued.
    pub last_run_at: Option<DateTime<Utc>>,
    /// Job enqueued last (also by “trigger now”).
    pub last_job_id: Option<JobId>,
    /// State of `last_job_id` (fixes 09 Q32).
    pub last_job_state: Option<JobState>,
    /// When the registration was created.
    pub created_at: Option<DateTime<Utc>>,
    /// A job of this recurring id that is processing right now.
    pub current_job_id: Option<JobId>,
}

impl RecurringJobInfo {
    /// The `GET /api/schedule/jobs` row (02 §Schedule): `currentState` only when
    /// `lastJobId` exists — `Processing` while a run is active, else the last job's state,
    /// else `Planned`.
    pub fn to_status(&self) -> RecurringJobStatus {
        let current_state = self.last_job_id.as_ref().map(|_| {
            if self.current_job_id.is_some() {
                JobState::Processing
            } else {
                self.last_job_state.unwrap_or(JobState::Planned)
            }
        });
        RecurringJobStatus {
            id: self.id.clone(),
            cron: self.cron.clone(),
            queue: self.queue.as_str().to_owned(),
            job_method: self.job_type.clone(),
            next_execution: self.next_run_at,
            last_job_id: self.last_job_id.as_ref().map(|j| j.0.clone()),
            last_job_state: self.last_job_state,
            last_execution: self.last_run_at,
            created_at: self.created_at,
            time_zone_id: Some(self.time_zone.clone()),
            current_state,
            is_currently_running: self.current_job_id.is_some(),
            current_job_id: self.current_job_id.as_ref().map(|j| j.0.clone()),
        }
    }
}

/// Persisted job state with the ordinals of 07 `jobs.state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum JobRecordState {
    /// 0: waiting for `run_at` / a worker.
    Enqueued = 0,
    /// 1: claimed by a worker.
    Processing = 1,
    /// 2: finished successfully.
    Succeeded = 2,
    /// 3: failed after the last attempt.
    Failed = 3,
    /// 4: cancelled.
    Cancelled = 4,
}

impl JobRecordState {
    /// The state for a stored ordinal.
    pub const fn from_i32(value: i32) -> Option<Self> {
        Some(match value {
            0 => Self::Enqueued,
            1 => Self::Processing,
            2 => Self::Succeeded,
            3 => Self::Failed,
            4 => Self::Cancelled,
            _ => return None,
        })
    }

    /// True for `Succeeded`, `Failed`, `Cancelled` (04 §Execution model “Retention”).
    pub const fn is_final(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }

    /// The API state (02 §Schedule): an `Enqueued` job whose `run_at` is in the future is
    /// `Scheduled`.
    pub fn to_api(self, run_at: DateTime<Utc>, now: DateTime<Utc>) -> JobState {
        match self {
            Self::Enqueued if run_at > now => JobState::Scheduled,
            Self::Enqueued => JobState::Enqueued,
            Self::Processing => JobState::Processing,
            Self::Succeeded => JobState::Succeeded,
            Self::Failed => JobState::Failed,
            Self::Cancelled => JobState::Cancelled,
        }
    }
}

/// The persistent job queue (04 §Execution model). Object-safe; shared as
/// `Arc<dyn JobQueue>`.
pub trait JobQueue: Send + Sync {
    /// Stores a job (state `Enqueued`, `run_at` = request's or now) and returns its id.
    fn enqueue(&self, request: JobRequest) -> BoxFuture<'_, Result<JobId>>;

    /// Delayed job, e.g. sync “in 1 minute” (04 §Setting reactions).
    fn enqueue_at(
        &self,
        request: JobRequest,
        run_at: DateTime<Utc>,
    ) -> BoxFuture<'_, Result<JobId>> {
        self.enqueue(request.at(run_at))
    }

    /// Cancels a queued or running job: `Cancelled` state, and a running job's token fires
    /// (04 “Cancellation”). `false` if no such job or it is already final.
    fn cancel<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<bool>>;

    /// Creates or replaces a recurring job and recomputes `next_run_at` (04 “Recurring
    /// jobs”; 04 §Setting reactions).
    fn add_or_update_recurring(&self, spec: RecurringJobSpec) -> BoxFuture<'_, Result<()>>;

    /// Removes a recurring job; `false` if it didn't exist (04 §Setting reactions).
    fn remove_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<bool>>;

    /// Enqueues a recurring job now and records `last_job_id`; `None` if no such
    /// recurring job (04 “Recurring jobs”; 02 §Schedule `POST /job/start`).
    fn trigger_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<JobId>>>;

    /// All recurring jobs, sorted by id (02 §Schedule `GET /jobs`).
    fn list_recurring(&self) -> BoxFuture<'_, Result<Vec<RecurringJobInfo>>>;

    /// The API state of a job; `None` if unknown (04 §Execution model “per-job state
    /// lookup”).
    fn job_state<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<Option<JobState>>>;
}

#[derive(Debug)]
struct ReporterInner {
    bus: EventBus,
    job_type: String,
    started: AtomicBool,
    finished: AtomicBool,
}

/// Publishes `JobStateUpdated` for one job run: `Processing` once at the start and
/// exactly one final state (03 §job-progress; 09 Q40). Cloneable; clones share state.
///
/// The runner calls [`start`](Self::start) before [`JobHandler::run`] and
/// [`finish_with`](Self::finish_with) after it. A handler that needs a different final
/// state than its result implies (e.g. `StatisticsJob` reporting `Failed` but continuing)
/// calls [`finish`](Self::finish) itself; later calls are then no-ops.
#[derive(Debug, Clone)]
pub struct JobStateReporter {
    inner: Arc<ReporterInner>,
}

impl JobStateReporter {
    /// A reporter for a run of `job_type` (the `jobId` of the event).
    pub fn new(bus: EventBus, job_type: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(ReporterInner {
                bus,
                job_type: job_type.into(),
                started: AtomicBool::new(false),
                finished: AtomicBool::new(false),
            }),
        }
    }

    fn publish(&self, state: JobState) {
        self.inner
            .bus
            .publish(Event::JobStateUpdated(JobStateUpdated {
                job_id: self.inner.job_type.clone(),
                state,
            }));
    }

    /// Publishes `Processing` the first time it is called; returns whether it did.
    pub fn start(&self) -> bool {
        let first = !self.inner.started.swap(true, Ordering::SeqCst);
        if first {
            self.publish(JobState::Processing);
        }
        first
    }

    /// Publishes the final `state` (`Succeeded`, `Failed` or `Cancelled`) if no final state
    /// was published yet, preceded by `Processing` if [`start`](Self::start) wasn't called.
    /// Returns whether it published; non-final states are ignored.
    pub fn finish(&self, state: JobState) -> bool {
        if !matches!(
            state,
            JobState::Succeeded | JobState::Failed | JobState::Cancelled
        ) {
            return false;
        }
        if self.inner.finished.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.start();
        self.publish(state);
        true
    }

    /// [`finish`](Self::finish) from a run result: `Ok` → `Succeeded`,
    /// [`LingarrError::Cancelled`] → `Cancelled`, other errors → `Failed`.
    pub fn finish_with<T>(&self, result: &Result<T>) -> bool {
        self.finish(match result {
            Ok(_) => JobState::Succeeded,
            Err(e) if e.is_cancelled() => JobState::Cancelled,
            Err(_) => JobState::Failed,
        })
    }

    /// True once a final state was published.
    pub fn is_finished(&self) -> bool {
        self.inner.finished.load(Ordering::SeqCst)
    }
}

/// What a running job knows about itself (04 §Execution model “Job context”).
#[derive(Debug, Clone)]
pub struct JobContext {
    /// This run's job id (stored as `translation_requests.job_id`).
    pub job_id: JobId,
    /// Handler name.
    pub job_type: String,
    /// 1-based attempt number.
    pub attempt: u32,
    /// Fires when the job is cancelled; check between units and pass into HTTP calls (04
    /// “Cancellation”).
    pub cancel: CancellationToken,
    /// State reporting for this run (09 Q40).
    pub reporter: JobStateReporter,
}

/// A job implementation registered with the runner by its [`job_type`](Self::job_type).
pub trait JobHandler: Send + Sync {
    /// The type name it handles (see [`JobKind::name`]).
    fn job_type(&self) -> &'static str;

    /// Runs once per attempt. `Err(Cancelled)` ends the job as cancelled; other errors
    /// are retried while attempts remain, then fail the job (04 “Retries”).
    fn run(&self, ctx: JobContext, args: serde_json::Value) -> BoxFuture<'_, Result<()>>;
}

/// A call recorded by [`FakeJobQueue`].
#[derive(Debug, Clone, PartialEq)]
pub enum FakeJobCall {
    /// `enqueue`/`enqueue_at` with the assigned id.
    Enqueue(JobId, JobRequest),
    /// `cancel`.
    Cancel(JobId),
    /// `add_or_update_recurring`.
    AddOrUpdateRecurring(RecurringJobSpec),
    /// `remove_recurring`.
    RemoveRecurring(String),
    /// `trigger_recurring`.
    TriggerRecurring(String),
}

#[derive(Debug, Default)]
struct FakeQueueState {
    next_id: u64,
    calls: Vec<FakeJobCall>,
    states: HashMap<JobId, JobState>,
    recurring: BTreeMap<String, (RecurringJobSpec, Option<JobId>)>,
}

/// In-memory [`JobQueue`] that records every call. Ids are `job-1`, `job-2`, …; new jobs
/// are `Enqueued` (or `Scheduled` with a future `run_at`); nothing ever runs.
#[derive(Debug, Default)]
pub struct FakeJobQueue {
    state: Mutex<FakeQueueState>,
}

impl FakeJobQueue {
    /// An empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<FakeJobCall> {
        self.state.lock().unwrap().calls.clone()
    }

    /// The enqueued jobs (incl. triggered recurring ones), in order.
    pub fn enqueued(&self) -> Vec<(JobId, JobRequest)> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                FakeJobCall::Enqueue(id, r) => Some((id, r)),
                _ => None,
            })
            .collect()
    }

    /// Current recurring registrations by id.
    pub fn recurring(&self) -> BTreeMap<String, RecurringJobSpec> {
        self.state
            .lock()
            .unwrap()
            .recurring
            .iter()
            .map(|(k, (s, _))| (k.clone(), s.clone()))
            .collect()
    }

    /// Test hook: force a job's state (e.g. `Processing` so `cancel` hits a running job).
    pub fn set_state(&self, id: &JobId, state: JobState) {
        self.state.lock().unwrap().states.insert(id.clone(), state);
    }

    fn push(state: &mut FakeQueueState, request: JobRequest) -> JobId {
        state.next_id += 1;
        let id = JobId(format!("job-{}", state.next_id));
        let job_state = match request.run_at {
            Some(at) if at > Utc::now() => JobState::Scheduled,
            _ => JobState::Enqueued,
        };
        state.states.insert(id.clone(), job_state);
        state.calls.push(FakeJobCall::Enqueue(id.clone(), request));
        id
    }
}

impl JobQueue for FakeJobQueue {
    fn enqueue(&self, request: JobRequest) -> BoxFuture<'_, Result<JobId>> {
        let id = Self::push(&mut self.state.lock().unwrap(), request);
        Box::pin(async move { Ok(id) })
    }

    fn cancel<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<bool>> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(FakeJobCall::Cancel(id.clone()));
        let cancelled = match state.states.get_mut(id) {
            Some(s @ (JobState::Enqueued | JobState::Scheduled | JobState::Processing)) => {
                *s = JobState::Cancelled;
                true
            }
            _ => false,
        };
        Box::pin(async move { Ok(cancelled) })
    }

    fn add_or_update_recurring(&self, spec: RecurringJobSpec) -> BoxFuture<'_, Result<()>> {
        let mut state = self.state.lock().unwrap();
        state
            .calls
            .push(FakeJobCall::AddOrUpdateRecurring(spec.clone()));
        let last = state.recurring.get(&spec.id).and_then(|(_, l)| l.clone());
        state.recurring.insert(spec.id.clone(), (spec, last));
        Box::pin(async { Ok(()) })
    }

    fn remove_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<bool>> {
        let mut state = self.state.lock().unwrap();
        state
            .calls
            .push(FakeJobCall::RemoveRecurring(id.to_owned()));
        let removed = state.recurring.remove(id).is_some();
        Box::pin(async move { Ok(removed) })
    }

    fn trigger_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<JobId>>> {
        let mut state = self.state.lock().unwrap();
        state
            .calls
            .push(FakeJobCall::TriggerRecurring(id.to_owned()));
        let job = state.recurring.get(id).map(|(spec, _)| spec.job.clone());
        let result = job.map(|mut job| {
            job.run_at = None;
            let job_id = Self::push(&mut state, job);
            if let Some((_, last)) = state.recurring.get_mut(id) {
                *last = Some(job_id.clone());
            }
            job_id
        });
        Box::pin(async move { Ok(result) })
    }

    fn list_recurring(&self) -> BoxFuture<'_, Result<Vec<RecurringJobInfo>>> {
        let state = self.state.lock().unwrap();
        let list = state
            .recurring
            .values()
            .map(|(spec, last)| {
                let last_state = last.as_ref().and_then(|l| state.states.get(l).copied());
                RecurringJobInfo {
                    id: spec.id.clone(),
                    cron: spec.cron.clone(),
                    queue: spec.job.queue,
                    job_type: spec.job.job_type.clone(),
                    time_zone: "UTC".to_owned(),
                    next_run_at: None,
                    last_run_at: None,
                    last_job_id: last.clone(),
                    last_job_state: last_state,
                    created_at: None,
                    current_job_id: last
                        .clone()
                        .filter(|_| last_state == Some(JobState::Processing)),
                }
            })
            .collect();
        Box::pin(async move { Ok(list) })
    }

    fn job_state<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<Option<JobState>>> {
        let s = self.state.lock().unwrap().states.get(id).copied();
        Box::pin(async move { Ok(s) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 04 §Execution model: queue priority order.
    #[test]
    fn queue_priority() {
        let names: Vec<&str> = QueueName::PRIORITY.iter().map(|q| q.as_str()).collect();
        assert_eq!(
            names,
            [
                "movies",
                "shows",
                "system",
                "translation",
                "webhook",
                "default"
            ]
        );
        assert!(QueueName::Movies.priority() < QueueName::Default.priority());
        assert_eq!("webhook".parse::<QueueName>().unwrap(), QueueName::Webhook);
        assert!("x".parse::<QueueName>().is_err());
        assert_eq!(
            serde_json::to_string(&QueueName::System).unwrap(),
            "\"system\""
        );
    }

    // 04 §Job catalogue.
    #[test]
    fn catalogue() {
        let r = JobKind::Webhook.request();
        assert_eq!(r.job_type, "WebhookJob");
        assert_eq!(r.queue, QueueName::Webhook);
        assert_eq!(r.max_attempts, 4);
        assert_eq!(r.lock.unwrap().timeout, Duration::from_secs(120));
        let t = JobKind::Translation.request();
        assert_eq!((t.max_attempts, t.lock), (1, None));
        assert_eq!(
            JobKind::SyncShow.request().lock.unwrap().name,
            "SyncShowJob"
        );
        assert_eq!(JobKind::Cleanup.fixed_cron(), Some("0 0 * * 0"));
        for k in JobKind::ALL {
            assert_eq!(JobKind::from_name(k.name()), Some(k));
        }
    }

    // 04 §Execution model “Job arguments”: ids only.
    #[test]
    fn job_args_json() {
        let r = JobKind::Translation
            .request()
            .with_args(&TranslationJobArgs { request_id: 7 })
            .unwrap();
        assert_eq!(r.args, serde_json::json!({"requestId": 7}));
        let w = WebhookJobArgs::Sonarr {
            series_id: 1,
            episode_ids: vec![2, 3],
        };
        let v = serde_json::to_value(&w).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"source":"sonarr","seriesId":1,"episodeIds":[2,3]})
        );
        assert_eq!(serde_json::from_value::<WebhookJobArgs>(v).unwrap(), w);
    }

    // 07 §Job tables ordinals; 02 §Schedule states.
    #[test]
    fn record_states() {
        let now = Utc::now();
        for i in 0..5 {
            assert_eq!(JobRecordState::from_i32(i).unwrap() as i32, i);
        }
        assert_eq!(JobRecordState::from_i32(5), None);
        assert_eq!(
            JobRecordState::Enqueued.to_api(now + chrono::Duration::minutes(1), now),
            JobState::Scheduled
        );
        assert_eq!(
            JobRecordState::Enqueued.to_api(now, now),
            JobState::Enqueued
        );
        assert!(JobRecordState::Cancelled.is_final());
        assert!(!JobRecordState::Processing.is_final());
    }

    // 09 Q40: Processing once, exactly one final state.
    #[tokio::test]
    async fn reporter_exactly_once() {
        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        let reporter = JobStateReporter::new(bus.clone(), "StatisticsJob");
        let clone = reporter.clone();
        assert!(reporter.start());
        assert!(!reporter.start());
        assert!(clone.finish(JobState::Failed));
        assert!(!reporter.finish_with(&Ok::<(), LingarrError>(())));
        assert!(!reporter.finish(JobState::Succeeded));
        assert!(reporter.is_finished());
        let states: Vec<JobState> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|e| match e {
                Event::JobStateUpdated(u) => {
                    assert_eq!(u.job_id, "StatisticsJob");
                    u.state
                }
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(states, [JobState::Processing, JobState::Failed]);

        // finish without start still sends Processing first; Cancelled from the result
        let r = JobStateReporter::new(bus.clone(), "TranslationJob");
        assert!(!r.finish(JobState::Processing));
        assert!(r.finish_with(&Err::<(), _>(LingarrError::Cancelled)));
        let states: Vec<JobState> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|e| match e {
                Event::JobStateUpdated(u) => u.state,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(states, [JobState::Processing, JobState::Cancelled]);
    }

    // 04 §Execution model, 02 §Schedule: the fake queue records calls and tracks state.
    #[tokio::test]
    async fn fake_queue() {
        let q = FakeJobQueue::new();
        let dq: &dyn JobQueue = &q;
        let a = dq.enqueue(JobKind::Translation.request()).await.unwrap();
        assert_eq!(a.as_str(), "job-1");
        let b = dq
            .enqueue_at(
                JobKind::SyncMovie.request(),
                Utc::now() + chrono::Duration::minutes(1),
            )
            .await
            .unwrap();
        assert_eq!(dq.job_state(&b).await.unwrap(), Some(JobState::Scheduled));
        assert!(dq.cancel(&a).await.unwrap());
        assert!(!dq.cancel(&a).await.unwrap());
        assert!(!dq.cancel(&JobId::from("nope")).await.unwrap());
        assert_eq!(dq.job_state(&a).await.unwrap(), Some(JobState::Cancelled));

        dq.add_or_update_recurring(RecurringJobSpec::for_kind(JobKind::SyncShow, "0 4 * * *"))
            .await
            .unwrap();
        assert_eq!(dq.trigger_recurring("nope").await.unwrap(), None);
        let t = dq.trigger_recurring("SyncShowJob").await.unwrap().unwrap();
        q.set_state(&t, JobState::Processing);
        let list = dq.list_recurring().await.unwrap();
        let status = list[0].to_status();
        assert_eq!(status.last_job_id.as_deref(), Some(t.as_str()));
        assert_eq!(status.current_state, Some(JobState::Processing));
        assert!(status.is_currently_running);
        assert_eq!(status.job_method, "SyncShowJob");
        assert!(dq.remove_recurring("SyncShowJob").await.unwrap());
        assert!(!dq.remove_recurring("SyncShowJob").await.unwrap());
        assert_eq!(q.enqueued().len(), 3);
        assert!(matches!(q.calls()[2], FakeJobCall::Cancel(_)));
    }

    // 02 §Schedule: currentState only with lastJobId; Planned fallback.
    #[test]
    fn recurring_status_states() {
        let info = RecurringJobInfo {
            id: "CleanupJob".into(),
            cron: "0 0 * * 0".into(),
            queue: QueueName::System,
            job_type: "CleanupJob".into(),
            time_zone: "UTC".into(),
            next_run_at: None,
            last_run_at: None,
            last_job_id: None,
            last_job_state: None,
            created_at: None,
            current_job_id: None,
        };
        assert_eq!(info.to_status().current_state, None);
        let with_last = RecurringJobInfo {
            last_job_id: Some("j".into()),
            ..info
        };
        assert_eq!(with_last.to_status().current_state, Some(JobState::Planned));
        assert_eq!(with_last.to_status().time_zone_id.as_deref(), Some("UTC"));
    }
}
