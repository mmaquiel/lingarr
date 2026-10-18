use super::*;
use chrono::{DateTime, Timelike, Utc};
use futures::{
    FutureExt,
    future::{BoxFuture, join_all},
};
use lingarr_core::{
    error::{LingarrError, Result},
    events::EventBus,
    jobs::{
        JobContext, JobFilter, JobHandler, JobId, JobKind, JobQueue, JobRecordState, JobRequest,
        QueueName, RecurringJobSpec,
    },
};
use lingarr_db::{
    entities::{enums::JobState as State, job_locks, jobs, recurring_jobs},
    testing::test_databases,
};
use lingarr_types::{enums::JobState, events::Event};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DbBackend, EntityTrait,
    QueryFilter, Set, Statement, TransactionTrait, sea_query::Expr,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

type Action = dyn Fn(JobContext, serde_json::Value) -> BoxFuture<'static, Result<()>> + Send + Sync;
struct Handler {
    name: &'static str,
    action: Arc<Action>,
}
impl JobHandler for Handler {
    fn job_type(&self) -> &'static str {
        self.name
    }
    fn run(&self, ctx: JobContext, args: serde_json::Value) -> BoxFuture<'_, Result<()>> {
        (self.action)(ctx, args)
    }
}
fn handler(
    name: &'static str,
    action: impl Fn(JobContext, serde_json::Value) -> BoxFuture<'static, Result<()>>
    + Send
    + Sync
    + 'static,
) -> Arc<dyn JobHandler> {
    Arc::new(Handler {
        name,
        action: Arc::new(action),
    })
}
fn config() -> RunnerConfig {
    RunnerConfig {
        idle_poll: Duration::from_millis(5),
        scheduler_interval: Duration::from_millis(10),
        heartbeat_interval: Duration::from_millis(10),
        retry_base_delay: Duration::from_millis(40),
        shutdown_timeout: Duration::from_millis(100),
        persist_retry_delay: Duration::from_millis(1),
        ..RunnerConfig::default()
    }
}
fn runner(
    db: &DatabaseConnection,
    queue: &Arc<DbJobQueue>,
    registry: HandlerRegistry,
    bus: EventBus,
    workers: usize,
) -> JobRunner {
    JobRunner::new(db.clone(), queue.clone(), registry, bus, workers).with_config(config())
}
async fn row(db: &DatabaseConnection, id: &JobId) -> jobs::Model {
    jobs::Entity::find_by_id(id.0.clone())
        .one(db)
        .await
        .unwrap()
        .unwrap()
}
async fn wait_row(
    db: &DatabaseConnection,
    id: &JobId,
    predicate: impl Fn(&jobs::Model) -> bool,
) -> jobs::Model {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let row = row(db, id).await;
            if predicate(&row) {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {id}"))
}
async fn recv<T>(rx: &mut mpsc::UnboundedReceiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap()
}
async fn stop(token: CancellationToken, handle: JoinHandle<()>) {
    token.cancel();
    tokio::time::timeout(Duration::from_secs(3), handle)
        .await
        .unwrap()
        .unwrap();
}
fn request(id: &str) -> JobRequest {
    JobRequest::new("TestJob", QueueName::Default).with_id(id.into())
}
async fn events(
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    count: usize,
) -> Vec<(String, JobState)> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut events = Vec::new();
        while events.len() < count {
            if let Event::JobStateUpdated(e) = rx.recv().await.unwrap() {
                events.push((e.job_id, e.state));
            }
        }
        events
    })
    .await
    .unwrap()
}

// 04 §Execution model, §Setting reactions; 09 Q30/Q34: durable ids and atomic,
// queue-wide pending coalescing even across independent queue handles.
#[tokio::test]
async fn supplied_ids_coalescing_and_queries() {
    for db in test_databases().await.unwrap() {
        let queue = DbJobQueue::new(db.db().clone());
        let at = Utc::now() + chrono::Duration::minutes(1);
        let first = queue
            .enqueue_at(
                request("chosen")
                    .unique("shared")
                    .with_args(&serde_json::json!({"first": true}))
                    .unwrap(),
                at,
            )
            .await
            .unwrap();
        assert_eq!(first.as_str(), "chosen");
        assert_eq!(
            queue.job_state(&first).await.unwrap(),
            Some(JobState::Scheduled)
        );
        let handles: Vec<_> = (0..24)
            .map(|i| {
                let queue = DbJobQueue::new(db.db().clone());
                async move {
                    queue
                        .enqueue(
                            JobRequest::new("DifferentType", QueueName::Movies)
                                .with_id(format!("other-{i}").into())
                                .unique("shared"),
                        )
                        .await
                        .unwrap()
                }
            })
            .collect();
        assert!(join_all(handles).await.iter().all(|id| id == &first));
        let stored = row(&db, &first).await;
        assert!((stored.run_at - at).num_milliseconds().abs() <= 1);
        assert_eq!(
            crate::storage::StoredRequest::decode(&stored.args, &stored.job_type)
                .unwrap()
                .args,
            serde_json::json!({"first": true})
        );
        assert!(matches!(
            queue.enqueue(request("chosen")).await,
            Err(LingarrError::Conflict(_))
        ));
        let other = queue.enqueue(request("a")).await.unwrap();
        let list = queue
            .list_jobs(JobFilter {
                states: vec![JobRecordState::Enqueued],
                job_type: Some("TestJob".into()),
                limit: 1,
            })
            .await
            .unwrap();
        assert_eq!(list[0].id, other);
        assert!(
            queue
                .list_jobs(JobFilter {
                    states: vec![],
                    job_type: None,
                    limit: 0
                })
                .await
                .unwrap()
                .is_empty()
        );
        assert!(queue.cancel(&first).await.unwrap());
        assert!(!queue.cancel(&first).await.unwrap());
        assert!(!queue.cancel(&"missing".into()).await.unwrap());
        assert_eq!(
            queue.job_state(&first).await.unwrap(),
            Some(JobState::Cancelled)
        );
        assert_eq!(queue.job_state(&"missing".into()).await.unwrap(), None);
        let fresh = queue
            .enqueue(request("after-final").unique("shared"))
            .await
            .unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Processing))
            .filter(jobs::Column::Id.eq(fresh.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        assert_eq!(
            queue
                .enqueue(request("after-processing").unique("shared"))
                .await
                .unwrap()
                .as_str(),
            "after-processing"
        );
        // Concurrent producers without an already-existing matching key.
        let ids = join_all((0..24).map(|i| {
            let q = DbJobQueue::new(db.db().clone());
            async move {
                q.enqueue(request(&format!("new-{i}")).unique("brand-new"))
                    .await
                    .unwrap()
            }
        }))
        .await;
        assert!(ids.iter().all(|id| id == &ids[0]));
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Claiming”: priority, run_at, id; future rows are excluded.
#[tokio::test]
async fn claim_order() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let now = Utc::now() - chrono::Duration::minutes(1);
        for q in QueueName::PRIORITY.into_iter().rev() {
            queue
                .enqueue(
                    JobRequest::new("TestJob", q)
                        .with_id(q.to_string().into())
                        .at(now),
                )
                .await
                .unwrap();
        }
        queue
            .enqueue(request("future").at(Utc::now() + chrono::Duration::hours(1)))
            .await
            .unwrap();
        queue.enqueue(request("a").at(now)).await.unwrap();
        queue
            .enqueue(request("z-earlier").at(now - chrono::Duration::seconds(1)))
            .await
            .unwrap();
        let runner = runner(&db, &queue, HandlerRegistry::new(), EventBus::default(), 1);
        let mut actual = Vec::new();
        while let Some(row) = runner.claim().await.unwrap() {
            actual.push(row.id);
        }
        assert_eq!(
            actual,
            [
                "movies",
                "shows",
                "system",
                "translation",
                "webhook",
                "z-earlier",
                "a",
                "default"
            ]
        );
        assert_eq!(
            queue.job_state(&"future".into()).await.unwrap(),
            Some(JobState::Scheduled)
        );
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Claiming”: a locked highest-priority row must not block
// PostgreSQL's other workers; SQLite serializes the atomic writer statement.
#[tokio::test]
async fn postgres_skips_locked_rows() {
    for db in test_databases().await.unwrap() {
        if db.get_database_backend() == DbBackend::Postgres {
            let queue = Arc::new(DbJobQueue::new(db.db().clone()));
            queue.enqueue(request("a")).await.unwrap();
            queue.enqueue(request("b")).await.unwrap();
            let tx = db.begin().await.unwrap();
            tx.query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT * FROM jobs WHERE id = 'a' FOR UPDATE",
            ))
            .await
            .unwrap();
            let runner = runner(&db, &queue, HandlerRegistry::new(), EventBus::default(), 1);
            let claimed = tokio::time::timeout(Duration::from_millis(500), runner.claim())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(claimed.id, "b");
            tx.rollback().await.unwrap();
            assert_eq!(runner.claim().await.unwrap().unwrap().id, "a");
        }
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Claiming”: several workers never execute the same row.
#[tokio::test]
async fn concurrent_workers_run_each_job_once() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let seen = Arc::new(Mutex::new(HashMap::<String, u32>::new()));
        let registry = HandlerRegistry::new();
        let seen_handler = seen.clone();
        registry.register(handler("TestJob", move |ctx, args| {
            assert_eq!(args, serde_json::json!({"payload": 7}));
            *seen_handler
                .lock()
                .unwrap()
                .entry(ctx.job_id.0)
                .or_default() += 1;
            async {
                tokio::task::yield_now().await;
                Ok(())
            }
            .boxed()
        }));
        let ids = join_all((0..48).map(|i| {
            queue.enqueue(
                request(&format!("job-{i:03}"))
                    .with_args(&serde_json::json!({"payload": 7}))
                    .unwrap(),
            )
        }))
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, EventBus::default(), 6).start(shutdown.clone());
        for id in ids {
            assert_eq!(
                wait_row(&db, &id, |r| r.state == State::Succeeded)
                    .await
                    .attempt,
                1
            );
        }
        stop(shutdown, task).await;
        assert_eq!(seen.lock().unwrap().len(), 48);
        assert!(seen.lock().unwrap().values().all(|count| *count == 1));
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Per-job-type locks”: held lock requeues without running
// or consuming attempts; stale takeover; owner-checked release protects a new owner.
#[tokio::test]
async fn held_and_stale_locks() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        job_locks::ActiveModel {
            name: Set("type-lock".into()),
            owner: Set("old-owner".into()),
            locked_until: Set(Utc::now() + chrono::Duration::hours(1)),
        }
        .insert(db.db())
        .await
        .unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Semaphore::new(0));
        let registry = HandlerRegistry::new();
        let gate_handler = gate.clone();
        registry.register(handler("TestJob", move |ctx, _| {
            let gate = gate_handler.clone();
            tx.send(ctx).unwrap();
            async move {
                let _permit = gate.acquire().await.unwrap();
                Ok(())
            }
            .boxed()
        }));
        let id = queue
            .enqueue(request("locked").with_lock("type-lock", Duration::from_secs(60)))
            .await
            .unwrap();
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, bus, 2).start(shutdown.clone());
        let deferred = wait_row(&db, &id, |r| {
            r.state == State::Enqueued && r.run_at > Utc::now()
        })
        .await;
        assert_eq!(deferred.attempt, 0);
        assert!((deferred.run_at - Utc::now()).num_seconds() >= 4);
        assert!(rx.try_recv().is_err());
        assert!(event_rx.try_recv().is_err());
        job_locks::Entity::update_many()
            .col_expr(
                job_locks::Column::LockedUntil,
                Expr::value(Utc::now() - chrono::Duration::seconds(1)),
            )
            .exec(db.db())
            .await
            .unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::RunAt, Expr::value(Utc::now()))
            .filter(jobs::Column::Id.eq(id.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        queue.wake.notify_waiters();
        let context = recv(&mut rx).await;
        assert_eq!(context.attempt, 1);
        let lock = job_locks::Entity::find_by_id("type-lock")
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lock.owner, id.as_str());
        job_locks::Entity::update_many()
            .col_expr(job_locks::Column::Owner, Expr::value("new-owner"))
            .exec(db.db())
            .await
            .unwrap();
        gate.add_permits(1);
        wait_row(&db, &id, |r| r.state == State::Succeeded).await;
        stop(shutdown, task).await;
        assert_eq!(
            job_locks::Entity::find_by_id("type-lock")
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .owner,
            "new-owner"
        );
        assert_eq!(
            events(&mut event_rx, 2)
                .await
                .iter()
                .map(|e| e.1)
                .collect::<Vec<_>>(),
            [JobState::Processing, JobState::Succeeded]
        );
        assert!(event_rx.try_recv().is_err());
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Retries”; 03 §job-progress; 09 Q40: exponential delays,
// retry success/exhaustion, error persistence and one final event per attempt.
#[tokio::test]
async fn retries_and_exhaustion() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send((ctx.job_id.clone(), ctx.attempt, Utc::now()))
                .unwrap();
            async move {
                if ctx.job_id.as_str() == "succeeds" && ctx.attempt == 2 {
                    Ok(())
                } else {
                    Err(LingarrError::Internal("provider unavailable".into()))
                }
            }
            .boxed()
        }));
        let success = queue
            .enqueue(request("succeeds").with_retries(1))
            .await
            .unwrap();
        let fail = queue
            .enqueue(request("fails").with_retries(2))
            .await
            .unwrap();
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, bus, 2).start(shutdown.clone());
        let succeeded = wait_row(&db, &success, |r| r.state == State::Succeeded).await;
        let failed = wait_row(&db, &fail, |r| r.state == State::Failed).await;
        stop(shutdown, task).await;
        assert_eq!(succeeded.attempt, 2);
        assert_eq!(succeeded.error, None);
        assert_eq!(failed.attempt, 3);
        assert_eq!(failed.error.as_deref(), Some("provider unavailable"));
        let mut times: HashMap<String, Vec<(u32, DateTime<Utc>)>> = HashMap::new();
        for _ in 0..5 {
            let (id, attempt, at) = recv(&mut rx).await;
            times.entry(id.0).or_default().push((attempt, at));
        }
        for runs in times.values() {
            for pair in runs.windows(2) {
                assert_eq!(pair[1].0, pair[0].0 + 1);
                assert!(
                    (pair[1].1 - pair[0].1).num_milliseconds() >= 40 * 2_i64.pow(pair[0].0 - 1)
                );
            }
        }
        let ev = events(&mut event_rx, 10).await;
        assert_eq!(ev.iter().filter(|e| e.1 == JobState::Processing).count(), 5);
        assert_eq!(ev.iter().filter(|e| e.1 == JobState::Failed).count(), 4);
        assert_eq!(ev.iter().filter(|e| e.1 == JobState::Succeeded).count(), 1);
        assert!(event_rx.try_recv().is_err());
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Cancellation”, “Restart-survival”: token registration,
// queued cancel and heartbeat; cancellation wins a handler's later Ok result.
#[tokio::test]
async fn cancel_running_and_heartbeat() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (shutdown_tx, mut shutdown_rx) = mpsc::unbounded_channel();
        let registry = HandlerRegistry::new();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send(ctx.clone()).unwrap();
            let shutdown_tx = shutdown_tx.clone();
            async move {
                ctx.cancel.cancelled().await;
                shutdown_tx.send(ctx.is_shutdown()).unwrap();
                Ok(())
            }
            .boxed()
        }));
        let id = queue
            .enqueue(request("running").with_lock("cancel-lock", Duration::from_secs(60)))
            .await
            .unwrap();
        let queued = queue.enqueue(request("queued")).await.unwrap();
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, bus, 1).start(shutdown.clone());
        let ctx = recv(&mut rx).await;
        let original = row(&db, &id).await;
        let heartbeat = wait_row(&db, &id, |r| r.heartbeat_at > original.heartbeat_at).await;
        assert!(heartbeat.heartbeat_at > heartbeat.started_at);
        assert!(queue.cancel(&queued).await.unwrap());
        assert!(queue.cancel(&id).await.unwrap());
        assert!(ctx.cancel.is_cancelled());
        assert!(!recv(&mut shutdown_rx).await, "user cancel is not shutdown");
        assert!(!queue.cancel(&id).await.unwrap());
        let ev = events(&mut event_rx, 2).await;
        assert_eq!(
            ev.iter().map(|e| e.1).collect::<Vec<_>>(),
            [JobState::Processing, JobState::Cancelled]
        );
        stop(shutdown, task).await;
        assert_eq!(row(&db, &id).await.state, State::Cancelled);
        assert!(rx.try_recv().is_err());
        assert!(
            job_locks::Entity::find_by_id("cancel-lock")
                .one(db.db())
                .await
                .unwrap()
                .is_none()
        );
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Recurring jobs”; 02 §Schedule; 09 Q13/Q32: due-once
// transactions, real last-job state, trigger-now, UTC and durable request policies.
#[tokio::test]
async fn recurring_scheduler_and_status() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let spec = RecurringJobSpec {
            id: "recurring".into(),
            cron: "* * * * *".into(),
            job: JobRequest::new("TestJob", QueueName::Default)
                .unique("rec-key")
                .with_retries(3)
                .with_lock("rec-lock", Duration::from_secs(42))
                .with_args(&serde_json::json!({"hello": "world"}))
                .unwrap()
                .at(Utc::now() + chrono::Duration::days(1)),
        };
        queue.add_or_update_recurring(spec.clone()).await.unwrap();
        let before = queue.list_recurring().await.unwrap().remove(0);
        assert_eq!(before.time_zone, "UTC");
        assert_eq!(before.to_status().current_state, None);
        assert_eq!(before.next_run_at.unwrap().second(), 0);
        assert!(before.next_run_at.unwrap() > Utc::now());
        recurring_jobs::Entity::update_many()
            .col_expr(
                recurring_jobs::Column::NextRunAt,
                Expr::value(Utc::now() - chrono::Duration::minutes(5)),
            )
            .exec(db.db())
            .await
            .unwrap();
        let now = Utc::now();
        let independent = DbJobQueue::new(db.db().clone());
        let (a, b) = tokio::join!(queue.schedule_due(now), independent.schedule_due(now));
        assert_eq!(a.unwrap() + b.unwrap(), 1);
        let listed = queue.list_recurring().await.unwrap().remove(0);
        let id = listed.last_job_id.clone().unwrap();
        assert_eq!(listed.last_job_state, Some(JobState::Enqueued));
        assert_eq!(listed.to_status().current_state, Some(JobState::Enqueued));
        assert!(listed.next_run_at.unwrap() > now);
        let scheduled = row(&db, &id).await;
        assert_eq!(scheduled.recurring_job_id.as_deref(), Some("recurring"));
        assert_eq!(scheduled.max_attempts, 4);
        let stored =
            crate::storage::StoredRequest::decode(&scheduled.args, &scheduled.job_type).unwrap();
        assert_eq!(stored.args, serde_json::json!({"hello": "world"}));
        assert_eq!(
            stored.lingarr_job_v1.lock,
            Some(("rec-lock".into(), Duration::from_secs(42)))
        );
        assert_eq!(
            queue.trigger_recurring("recurring").await.unwrap(),
            Some(id.clone())
        ); // pending unique coalesces
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Failed))
            .filter(jobs::Column::Id.eq(id.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        let listed = queue.list_recurring().await.unwrap().remove(0);
        assert_eq!(listed.last_job_state, Some(JobState::Failed));
        assert_eq!(listed.to_status().current_state, Some(JobState::Failed));
        assert!(!listed.to_status().is_currently_running);
        let triggered = queue.trigger_recurring("recurring").await.unwrap().unwrap();
        assert_ne!(triggered, id);
        let current = row(&db, &triggered).await;
        assert_eq!(current.state, State::Enqueued);
        assert!(current.run_at <= Utc::now());
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Processing))
            .filter(jobs::Column::Id.eq(triggered.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        let listed = queue.list_recurring().await.unwrap().remove(0);
        assert_eq!(listed.last_job_state, Some(JobState::Processing));
        assert_eq!(listed.current_job_id, Some(triggered.clone()));
        assert_eq!(listed.to_status().current_state, Some(JobState::Processing));
        let mut update = spec;
        update.cron = "0 3 * * *".into();
        queue.add_or_update_recurring(update).await.unwrap();
        let listed = queue.list_recurring().await.unwrap().remove(0);
        assert_eq!(listed.created_at, before.created_at);
        assert_eq!(listed.last_job_id, Some(triggered));
        assert_eq!(listed.cron, "0 3 * * *");
        assert_eq!(queue.trigger_recurring("missing").await.unwrap(), None);
        assert!(queue.remove_recurring("recurring").await.unwrap());
        assert!(!queue.remove_recurring("recurring").await.unwrap());
        for cron in ["* * * * * *", "not cron", "99 0 * * *"] {
            assert!(matches!(
                queue
                    .add_or_update_recurring(RecurringJobSpec::for_kind(JobKind::Statistics, cron))
                    .await,
                Err(LingarrError::InvalidInput(_))
            ));
        }
        assert!(queue.list_recurring().await.unwrap().is_empty());
        // The core fake preserves a supplied template id. Reusing it conflicts;
        // ordinary recurring registrations leave job.id absent for fresh ids.
        queue
            .add_or_update_recurring(RecurringJobSpec {
                id: "chosen-recurring".into(),
                cron: "0 0 * * *".into(),
                job: request("chosen-trigger-id"),
            })
            .await
            .unwrap();
        assert_eq!(
            queue.trigger_recurring("chosen-recurring").await.unwrap(),
            Some(JobId::from("chosen-trigger-id"))
        );
        assert!(matches!(
            queue.trigger_recurring("chosen-recurring").await,
            Err(LingarrError::Conflict(_))
        ));
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Recurring jobs”: the running scheduler loop (short config)
// dispatches a persisted due registration and does not enqueue it again.
#[tokio::test]
async fn scheduler_loop_dispatches_once() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        queue
            .add_or_update_recurring(RecurringJobSpec {
                id: "due".into(),
                cron: "0 0 * * *".into(),
                job: JobRequest::new("TestJob", QueueName::Default),
            })
            .await
            .unwrap();
        recurring_jobs::Entity::update_many()
            .col_expr(
                recurring_jobs::Column::NextRunAt,
                Expr::value(Utc::now() - chrono::Duration::days(1)),
            )
            .exec(db.db())
            .await
            .unwrap();
        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send(ctx.job_id).unwrap();
            async { Ok(()) }.boxed()
        }));
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, EventBus::default(), 2).start(shutdown.clone());
        let id = recv(&mut rx).await;
        wait_row(&db, &id, |r| r.state == State::Succeeded).await;
        assert_eq!(queue.schedule_due(Utc::now()).await.unwrap(), 0);
        stop(shutdown, task).await;
        assert_eq!(
            queue
                .list_jobs(JobFilter {
                    states: vec![],
                    job_type: None,
                    limit: 100
                })
                .await
                .unwrap()
                .len(),
            1
        );
        let status = queue.list_recurring().await.unwrap().remove(0).to_status();
        assert_eq!(status.current_state, Some(JobState::Succeeded));
        assert_eq!(status.last_job_id, Some(id.0));
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Cancellation”, “Restart-survival”; §Startup sequence step 3:
// persisted queued jobs survive replacement; recovery removes only Processing and
// its locks, keeping delayed jobs and their original handler args/policies.
#[tokio::test]
async fn restart_survival_and_orphan_recovery() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        queue.enqueue(request("orphan")).await.unwrap();
        let first_runner = runner(&db, &queue, HandlerRegistry::new(), EventBus::default(), 1);
        assert_eq!(first_runner.claim().await.unwrap().unwrap().id, "orphan");
        job_locks::ActiveModel {
            name: Set("orphan-lock".into()),
            owner: Set("orphan".into()),
            locked_until: Set(Utc::now() + chrono::Duration::minutes(5)),
        }
        .insert(db.db())
        .await
        .unwrap();
        let survived = queue
            .enqueue(
                request("survivor")
                    .with_lock("orphan-lock", Duration::from_secs(60))
                    .with_args(&123)
                    .unwrap(),
            )
            .await
            .unwrap();
        let delayed = queue
            .enqueue(request("delayed").at(Utc::now() + chrono::Duration::hours(1)))
            .await
            .unwrap();
        drop(first_runner);
        drop(queue);
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        assert_eq!(queue.delete_orphaned_processing().await.unwrap(), 1);
        assert_eq!(queue.delete_orphaned_processing().await.unwrap(), 0);
        assert!(queue.job_state(&"orphan".into()).await.unwrap().is_none());
        assert_eq!(
            queue.job_state(&delayed).await.unwrap(),
            Some(JobState::Scheduled)
        );
        let registry = HandlerRegistry::new();
        registry.register(handler("TestJob", |_, args| {
            assert_eq!(args, serde_json::json!(123));
            async { Ok(()) }.boxed()
        }));
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, EventBus::default(), 1).start(shutdown.clone());
        wait_row(&db, &survived, |r| r.state == State::Succeeded).await;
        stop(shutdown, task).await;
        assert_eq!(
            queue.job_state(&delayed).await.unwrap(),
            Some(JobState::Scheduled)
        );
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Claiming”: delayed jobs wait until run_at, and fresh
// enqueues wake idle workers even when the idle polling fallback is one second.
#[tokio::test]
async fn delayed_jobs_and_enqueue_wakeup() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send((ctx.job_id, Utc::now())).unwrap();
            async { Ok(()) }.boxed()
        }));
        let shutdown = CancellationToken::new();
        let mut timing = config();
        timing.idle_poll = Duration::from_secs(1);
        let task = runner(&db, &queue, registry, EventBus::default(), 1)
            .with_config(timing)
            .start(shutdown.clone());
        // Observe the worker reaching its idle path without a long timing sleep.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let immediate = queue.enqueue(request("immediate")).await.unwrap();
        let (id, _) = tokio::time::timeout(Duration::from_millis(500), recv(&mut rx))
            .await
            .unwrap();
        assert_eq!(id, immediate);
        stop(shutdown, task).await;

        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send((ctx.job_id, Utc::now())).unwrap();
            async { Ok(()) }.boxed()
        }));
        let due = Utc::now() + chrono::Duration::milliseconds(100);
        let delayed = queue.enqueue_at(request("delayed"), due).await.unwrap();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, EventBus::default(), 1).start(shutdown.clone());
        assert_eq!(
            queue.job_state(&delayed).await.unwrap(),
            Some(JobState::Scheduled)
        );
        let (id, started) = recv(&mut rx).await;
        assert_eq!(id, delayed);
        assert!(started >= due);
        wait_row(&db, &delayed, |r| r.state == State::Succeeded).await;
        stop(shutdown, task).await;
        db.close().await.unwrap();
    }
}

// 03 §job-progress; 04 §Execution model; 09 Q40: every catalogue type, unknown
// dispatch, synchronous and asynchronous panics all have a single final event.
#[tokio::test]
async fn final_events_for_every_type_and_panics() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        let mut expected = HashMap::new();
        for kind in JobKind::ALL {
            registry.register(handler(kind.name(), |ctx, _| {
                // A handler may report its own final state; subsequent runner
                // publication must remain a no-op (core reporter contract).
                if ctx.job_type == "StatisticsJob" {
                    ctx.reporter.finish(JobState::Failed);
                }
                async { Ok(()) }.boxed()
            }));
            let id = queue.enqueue(kind.request()).await.unwrap();
            expected.insert(
                kind.name(),
                (
                    id,
                    if kind == JobKind::Statistics {
                        JobState::Failed
                    } else {
                        JobState::Succeeded
                    },
                    State::Succeeded,
                ),
            );
        }
        registry.register(handler("AsyncPanic", |_, _| {
            async { panic!("async explosion") }.boxed()
        }));
        registry.register(handler("SyncPanic", |_, _| panic!("sync explosion")));
        registry.register(handler("CancelledJob", |_, _| {
            async { Err(LingarrError::Cancelled) }.boxed()
        }));
        job_locks::ActiveModel {
            name: Set("unknown-type-lock".into()),
            owner: Set("other-owner".into()),
            locked_until: Set(Utc::now() + chrono::Duration::hours(1)),
        }
        .insert(db.db())
        .await
        .unwrap();
        for (name, state) in [
            ("AsyncPanic", JobState::Failed),
            ("SyncPanic", JobState::Failed),
            ("UnknownJob", JobState::Failed),
            ("CancelledJob", JobState::Cancelled),
        ] {
            let request = if name == "UnknownJob" {
                JobRequest::new(name, QueueName::Default)
                    .with_lock("unknown-type-lock", Duration::from_secs(60))
            } else {
                JobRequest::new(name, QueueName::Default)
            };
            let id = queue
                .enqueue(
                    request.with_retries(if name == "CancelledJob" || name == "UnknownJob" {
                        3
                    } else {
                        0
                    }),
                )
                .await
                .unwrap();
            expected.insert(
                name,
                (
                    id,
                    state,
                    if state == JobState::Cancelled {
                        State::Cancelled
                    } else {
                        State::Failed
                    },
                ),
            );
        }
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, bus, 3).start(shutdown.clone());
        for (name, (id, _, state)) in &expected {
            let r = wait_row(&db, id, |r| r.state == *state).await;
            assert_eq!(r.attempt, 1);
            if *name == "UnknownJob" {
                assert!(
                    r.error
                        .as_ref()
                        .unwrap()
                        .contains("no handler registered for job type `UnknownJob`")
                );
            }
            if name.contains("Panic") {
                assert!(r.error.as_ref().unwrap().contains("explosion"));
            }
        }
        stop(shutdown, task).await;
        let ev = events(&mut rx, expected.len() * 2).await;
        for (name, (_, final_state, _)) in expected {
            assert_eq!(
                ev.iter()
                    .filter(|e| e.0 == name)
                    .map(|e| e.1)
                    .collect::<Vec<_>>(),
                [JobState::Processing, final_state]
            );
        }
        assert!(rx.try_recv().is_err());
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Cancellation”; §Startup sequence step 3: graceful shutdown
// signals the token, stops claims, and bounds waiting for a handler that ignores
// cancellation. The aborted run is an orphan (Processing, no final event), not
// Cancelled, and its lock is released.
#[tokio::test]
async fn bounded_shutdown_for_uncooperative_handler() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send(ctx).unwrap();
            futures::future::pending().boxed()
        }));
        let id = queue
            .enqueue(request("a-running").with_lock("shutdown-lock", Duration::from_secs(60)))
            .await
            .unwrap();
        let pending = queue.enqueue(request("z-pending")).await.unwrap();
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, bus, 1).start(shutdown.clone());
        let ctx = recv(&mut rx).await;
        let start = tokio::time::Instant::now();
        stop(shutdown, task).await;
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(ctx.cancel.is_cancelled());
        let interrupted = row(&db, &id).await;
        assert_eq!(interrupted.state, State::Processing);
        assert_eq!(interrupted.finished_at, None);
        assert_eq!(
            queue.job_state(&pending).await.unwrap(),
            Some(JobState::Enqueued)
        );
        assert!(
            job_locks::Entity::find_by_id("shutdown-lock")
                .one(db.db())
                .await
                .unwrap()
                .is_none()
        );
        assert!(queue.running.lock().unwrap().is_empty());
        assert_eq!(
            events(&mut event_rx, 1).await,
            [("TestJob".into(), JobState::Processing)]
        );
        assert!(event_rx.try_recv().is_err());
        assert_eq!(queue.delete_orphaned_processing().await.unwrap(), 1);
        db.close().await.unwrap();
    }
}

// 04 §Startup sequence step 3; 05 §7 step 12: shutdown fires the context token but
// is distinguishable from a user cancel. A cooperative run that ends is recorded as
// interrupted: Processing, no final event, lock released, so recovery resumes it.
#[tokio::test]
async fn shutdown_interrupts_without_cancelling() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send(()).unwrap();
            let seen_tx = seen_tx.clone();
            async move {
                assert!(!ctx.is_shutdown());
                ctx.cancel.cancelled().await;
                // What TranslationJob does: keep the request status on shutdown.
                seen_tx.send(ctx.is_shutdown()).unwrap();
                Err(LingarrError::Cancelled)
            }
            .boxed()
        }));
        let id = queue
            .enqueue(request("interrupted").with_lock("interrupt-lock", Duration::from_secs(60)))
            .await
            .unwrap();
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let shutdown = CancellationToken::new();
        let mut timing = config();
        timing.shutdown_timeout = Duration::from_secs(3);
        let task = runner(&db, &queue, registry, bus, 1)
            .with_config(timing)
            .start(shutdown.clone());
        recv(&mut rx).await;
        let start = tokio::time::Instant::now();
        stop(shutdown, task).await;
        // Drained cooperatively, well before the forced-abort timeout.
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(recv(&mut seen_rx).await, "handler must see is_shutdown()");
        let stored = row(&db, &id).await;
        assert_eq!(stored.state, State::Processing);
        assert_eq!((stored.finished_at, stored.error), (None, None));
        assert_eq!(stored.attempt, 1);
        assert!(
            job_locks::Entity::find_by_id("interrupt-lock")
                .one(db.db())
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            events(&mut event_rx, 1).await,
            [("TestJob".into(), JobState::Processing)]
        );
        assert!(event_rx.try_recv().is_err());
        assert_eq!(queue.delete_orphaned_processing().await.unwrap(), 1);
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Claiming”, §Startup sequence step 3: a job claimed while
// shutdown is in progress never starts; it goes back to Enqueued unchanged, with
// no handler call, event, consumed attempt or held lock.
#[tokio::test]
async fn claim_racing_shutdown_is_requeued() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        registry.register(handler("TestJob", |_, _| {
            panic!("a job claimed during shutdown must not start")
        }));
        let at = Utc::now() - chrono::Duration::seconds(5);
        for id in ["plain", "locked"] {
            let request = request(id).at(at);
            let request = if id == "locked" {
                request.with_lock("race-lock", Duration::from_secs(60))
            } else {
                request
            };
            queue.enqueue(request).await.unwrap();
        }
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let runner = runner(&db, &queue, registry, bus, 1);
        let stop = CancellationToken::new();
        let interrupt = CancellationToken::new();
        // Claims committed before shutdown, executed after stop fired.
        let first = runner.claim().await.unwrap().unwrap();
        let second = runner.claim().await.unwrap().unwrap();
        stop.cancel();
        interrupt.cancel();
        for job in [first, second] {
            let id = JobId(job.id.clone());
            runner.execute(job, &stop, &interrupt).await;
            let stored = row(&db, &id).await;
            assert_eq!(stored.state, State::Enqueued);
            assert_eq!(stored.attempt, 0);
            assert_eq!((stored.started_at, stored.heartbeat_at), (None, None));
            assert!((stored.run_at - at).num_milliseconds().abs() <= 1);
        }
        assert!(
            job_locks::Entity::find_by_id("race-lock")
                .one(db.db())
                .await
                .unwrap()
                .is_none()
        );
        assert!(event_rx.try_recv().is_err());
        assert!(queue.running.lock().unwrap().is_empty());
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Per-job-type locks”: heartbeats renew the owner's lock, so a
// run longer than the lock timeout keeps it and a second job of the type waits.
#[tokio::test]
async fn heartbeat_renews_long_running_lock() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Semaphore::new(0));
        let gate_handler = gate.clone();
        registry.register(handler("TestJob", move |ctx, _| {
            tx.send(ctx.job_id.clone()).unwrap();
            let gate = gate_handler.clone();
            async move {
                if ctx.job_id.as_str() == "a-long" {
                    let _permit = gate.acquire().await.unwrap();
                }
                Ok(())
            }
            .boxed()
        }));
        // 40 heartbeats per timeout: robust against write contention in parallel tests.
        let timeout = Duration::from_millis(400);
        let long = queue
            .enqueue(request("a-long").with_lock("long-lock", timeout))
            .await
            .unwrap();
        let shutdown = CancellationToken::new();
        let mut timing = config();
        timing.lock_retry_delay = Duration::from_millis(10);
        let task = runner(&db, &queue, registry, EventBus::default(), 2)
            .with_config(timing)
            .start(shutdown.clone());
        assert_eq!(recv(&mut rx).await, long);
        let second = queue
            .enqueue(request("b-second").with_lock("long-lock", timeout))
            .await
            .unwrap();
        // Several lock timeouts pass while the first run holds the lock.
        tokio::time::sleep(timeout * 3).await;
        assert!(rx.try_recv().is_err(), "second run took over a live lock");
        let lock = job_locks::Entity::find_by_id("long-lock")
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lock.owner, long.as_str());
        assert!(lock.locked_until > Utc::now());
        gate.add_permits(1);
        wait_row(&db, &long, |r| r.state == State::Succeeded).await;
        assert_eq!(recv(&mut rx).await, second);
        wait_row(&db, &second, |r| r.state == State::Succeeded).await;
        stop(shutdown, task).await;
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Retries”, “Restart-survival”; 09 Q40: store failures mid-run
// never skip finalisation. Transient failures are retried; an acquire failure
// defers the job; an unstorable final state leaves an orphan without a final event.
// The lock is released on every path.
#[tokio::test]
async fn store_failures_during_execute() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let registry = HandlerRegistry::new();
        registry.register(handler("TestJob", |_, _| async { Ok(()) }.boxed()));
        let bus = EventBus::default();
        let mut event_rx = bus.subscribe();
        let mut timing = config();
        timing.persist_attempts = 3;
        let runner = runner(&db, &queue, registry, bus, 1).with_config(timing);
        let never = CancellationToken::new();
        let lock_of = |id: &str| request(id).with_lock("fault-lock", Duration::from_secs(60));
        let lock_held = || async {
            job_locks::Entity::find_by_id("fault-lock")
                .one(db.db())
                .await
                .unwrap()
                .is_some()
        };
        let set_faults = |faults: &[(&'static str, u32)]| {
            let mut map = queue.faults.lock().unwrap();
            map.clear();
            map.extend(faults.iter().copied());
        };

        // Transient final-write, state-read and release failures are retried.
        let id = queue.enqueue(lock_of("transient")).await.unwrap();
        set_faults(&[("finish", 2), ("state_read", 1), ("release_lock", 2)]);
        runner
            .execute(runner.claim().await.unwrap().unwrap(), &never, &never)
            .await;
        assert_eq!(row(&db, &id).await.state, State::Succeeded);
        assert!(!lock_held().await);
        assert_eq!(
            events(&mut event_rx, 2).await,
            [
                ("TestJob".into(), JobState::Processing),
                ("TestJob".into(), JobState::Succeeded)
            ]
        );

        // A lock acquisition error defers the job like contention.
        let id = queue.enqueue(lock_of("acquire")).await.unwrap();
        set_faults(&[("acquire_lock", 1)]);
        runner
            .execute(runner.claim().await.unwrap().unwrap(), &never, &never)
            .await;
        let deferred = row(&db, &id).await;
        assert_eq!((deferred.state, deferred.attempt), (State::Enqueued, 0));
        assert!(deferred.run_at > Utc::now());
        assert!(!lock_held().await);
        assert!(event_rx.try_recv().is_err());
        queue.cancel(&id).await.unwrap();

        // Exhausted final-write retries leave an orphan: Processing, no final
        // event, lock still released.
        let id = queue.enqueue(lock_of("orphaned")).await.unwrap();
        set_faults(&[("finish", 3)]);
        runner
            .execute(runner.claim().await.unwrap().unwrap(), &never, &never)
            .await;
        assert_eq!(row(&db, &id).await.state, State::Processing);
        assert!(!lock_held().await);
        assert_eq!(
            events(&mut event_rx, 1).await,
            [("TestJob".into(), JobState::Processing)]
        );
        assert!(event_rx.try_recv().is_err());

        // A user cancel that wins the final CAS is reported as Cancelled even when
        // the handler returned Ok, also when the follow-up read needs a retry.
        let id = queue.enqueue(request("cancel-wins")).await.unwrap();
        let job = runner.claim().await.unwrap().unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Cancelled))
            .filter(jobs::Column::Id.eq(id.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        set_faults(&[("state_read", 2)]);
        runner.execute(job, &never, &never).await;
        assert_eq!(row(&db, &id).await.state, State::Cancelled);
        assert_eq!(
            events(&mut event_rx, 2).await,
            [
                ("TestJob".into(), JobState::Processing),
                ("TestJob".into(), JobState::Cancelled)
            ]
        );
        assert!(event_rx.try_recv().is_err());
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Recurring jobs”: one failing registration neither blocks the
// others nor fails on every tick; its occurrence is skipped and next_run_at advances.
#[tokio::test]
async fn scheduler_isolates_failing_registration() {
    for db in test_databases().await.unwrap() {
        let queue = DbJobQueue::new(db.db().clone());
        // The bad template reuses an existing final job id: Conflict on enqueue.
        queue.enqueue(request("taken")).await.unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Succeeded))
            .filter(jobs::Column::Id.eq("taken"))
            .exec(db.db())
            .await
            .unwrap();
        for (id, job) in [
            ("a-good", JobRequest::new("TestJob", QueueName::Default)),
            ("b-bad", request("taken")),
            ("c-good", JobRequest::new("TestJob", QueueName::System)),
        ] {
            queue
                .add_or_update_recurring(RecurringJobSpec {
                    id: id.into(),
                    cron: "0 0 * * *".into(),
                    job,
                })
                .await
                .unwrap();
        }
        recurring_jobs::Entity::update_many()
            .col_expr(
                recurring_jobs::Column::NextRunAt,
                Expr::value(Utc::now() - chrono::Duration::hours(1)),
            )
            .exec(db.db())
            .await
            .unwrap();
        let now = Utc::now();
        assert_eq!(queue.schedule_due(now).await.unwrap(), 2);
        let listed: HashMap<_, _> = queue
            .list_recurring()
            .await
            .unwrap()
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect();
        for id in ["a-good", "c-good"] {
            assert!(listed[id].last_job_id.is_some());
            assert!(listed[id].next_run_at.unwrap() > now);
        }
        assert_eq!(listed["b-bad"].last_job_id, None);
        assert_eq!(listed["b-bad"].last_run_at, None);
        assert!(listed["b-bad"].next_run_at.unwrap() > now);
        // Not due any more, so the next tick does not fail again.
        assert_eq!(queue.schedule_due(Utc::now()).await.unwrap(), 0);
        db.close().await.unwrap();
    }
}

// 04 §Setting reactions; 09 Q34: the LIKE prefilter never hides a candidate, even for
// keys with JSON escapes and LIKE wildcards, nor legacy rows with catalogue keys.
// 02 §Schedule: a Processing job is current only via recurring id or last job id.
#[tokio::test]
async fn coalescing_prefilter_and_current_job() {
    for db in test_databases().await.unwrap() {
        let queue = DbJobQueue::new(db.db().clone());
        for (i, key) in [r#"quote"and\slash"#, "100%_done", "Sync"]
            .into_iter()
            .enumerate()
        {
            let first = queue
                .enqueue(request(&format!("key-{i}")).unique(key))
                .await
                .unwrap();
            assert_eq!(
                queue
                    .enqueue(request(&format!("dup-{i}")).unique(key))
                    .await
                    .unwrap(),
                first
            );
        }
        // Wildcards match more rows; the decode still compares keys exactly.
        assert_eq!(
            queue
                .enqueue(request("other").unique("100X_done"))
                .await
                .unwrap()
                .as_str(),
            "other"
        );
        let legacy = queue
            .enqueue(JobKind::SyncMovie.request().with_id("legacy".into()))
            .await
            .unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::Args, Expr::value("null"))
            .filter(jobs::Column::Id.eq("legacy"))
            .exec(db.db())
            .await
            .unwrap();
        assert_eq!(
            queue.enqueue(JobKind::SyncMovie.request()).await.unwrap(),
            legacy
        );

        queue
            .add_or_update_recurring(RecurringJobSpec::for_kind(JobKind::Cleanup, "0 0 * * 0"))
            .await
            .unwrap();
        let unrelated = queue
            .enqueue(
                request("mentions-cleanup")
                    .with_args(&serde_json::json!({"note": "CleanupJob"}))
                    .unwrap(),
            )
            .await
            .unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::State, Expr::value(State::Processing))
            .filter(jobs::Column::Id.eq(unrelated.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        let info = queue.list_recurring().await.unwrap().remove(0);
        assert_eq!(info.current_job_id, None);
        assert!(!info.to_status().is_currently_running);
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Retention”: completion age, not creation age, controls
// deletion; old unfinished jobs and recently completed jobs remain available.
#[tokio::test]
async fn retention_only_removes_old_finished_jobs() {
    for db in test_databases().await.unwrap() {
        let queue = DbJobQueue::new(db.db().clone());
        let old = Utc::now() - chrono::Duration::days(8);
        for (id, state, finished) in [
            ("success", State::Succeeded, Some(old)),
            ("failure", State::Failed, Some(old)),
            ("cancel", State::Cancelled, Some(old)),
            ("queued", State::Enqueued, None),
            ("processing", State::Processing, None),
            ("recent", State::Succeeded, Some(Utc::now())),
        ] {
            queue.enqueue(request(id)).await.unwrap();
            jobs::Entity::update_many()
                .col_expr(jobs::Column::State, Expr::value(state))
                .col_expr(jobs::Column::CreatedAt, Expr::value(old))
                .col_expr(jobs::Column::FinishedAt, Expr::value(finished))
                .filter(jobs::Column::Id.eq(id))
                .exec(db.db())
                .await
                .unwrap();
        }
        assert_eq!(
            queue
                .delete_finished_older_than(Duration::from_secs(7 * 24 * 3600))
                .await
                .unwrap(),
            3
        );
        assert_eq!(
            queue
                .list_jobs(JobFilter {
                    states: vec![],
                    job_type: None,
                    limit: 100
                })
                .await
                .unwrap()
                .iter()
                .map(|j| j.id.as_str())
                .collect::<Vec<_>>(),
            ["processing", "queued", "recent"]
        );
        db.close().await.unwrap();
    }
}

// 04 §Execution model “Job arguments”, “Restart-survival”: legacy plain JSON
// reaches the handler; a damaged row fails clearly without blocking producers.
#[tokio::test]
async fn legacy_arguments_and_invalid_payloads() {
    for db in test_databases().await.unwrap() {
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let invalid = queue
            .enqueue(request("a-invalid").with_retries(3))
            .await
            .unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::Args, Expr::value("{invalid-json"))
            .filter(jobs::Column::Id.eq(invalid.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        let legacy = queue
            .enqueue(request("b-legacy").unique("new-key"))
            .await
            .unwrap();
        jobs::Entity::update_many()
            .col_expr(jobs::Column::Args, Expr::value(r#"{"requestId":7}"#))
            .filter(jobs::Column::Id.eq(legacy.as_str()))
            .exec(db.db())
            .await
            .unwrap();
        let registry = HandlerRegistry::new();
        registry.register(handler("TestJob", |_, args| {
            assert_eq!(args, serde_json::json!({"requestId": 7}));
            async { Ok(()) }.boxed()
        }));
        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        let shutdown = CancellationToken::new();
        let task = runner(&db, &queue, registry, bus, 1).start(shutdown.clone());
        let failed = wait_row(&db, &invalid, |r| r.state == State::Failed).await;
        assert_eq!(failed.attempt, 1);
        assert!(failed.error.unwrap().contains("invalid job arguments"));
        wait_row(&db, &legacy, |r| r.state == State::Succeeded).await;
        stop(shutdown, task).await;
        assert_eq!(
            events(&mut rx, 4)
                .await
                .iter()
                .map(|e| e.1)
                .collect::<Vec<_>>(),
            [
                JobState::Processing,
                JobState::Failed,
                JobState::Processing,
                JobState::Succeeded
            ]
        );
        assert!(rx.try_recv().is_err());
        db.close().await.unwrap();
    }
}
