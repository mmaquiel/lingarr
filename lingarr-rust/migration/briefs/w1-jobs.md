# w1-jobs: in-DB job queue, workers, scheduler, locks, retries

Agent kind: codex      Crate you own: `crates/jobs` (package `lingarr-jobs`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-jobs`) with conventional-commit messages. Don't push.

This crate implements the runtime behind the `lingarr_core::jobs` contract. It knows nothing about what jobs do: handlers are registered by other crates (Wave 2).

## Read first
- `docs/specs/04-background-jobs.md` §Execution model, §Job catalogue (queues, retries, locks, crons; behaviours are not yours), the state-reporting paragraph, §Startup sequence step 3 (orphan cleanup)
- `docs/specs/07-data-model.md` §Job tables
- `docs/specs/03-realtime.md` §Topic `job-progress` (`JobStateUpdated`)
- `docs/specs/02-http-api.md` §Schedule (what `list_recurring`/`RecurringJobStatus` must provide)
- `docs/specs/09-quirks-and-open-decisions.md` decision 3, Q13, Q30, Q32, Q34, Q40
- `crates/core` (merged): `jobs` (whole module: `JobQueue`, `JobRequest` incl. `id`/`unique_key`, `JobKind`, `JobHandler`, `JobContext`, `JobStateReporter`, `JobFilter`, `JobSummary`, `RecurringJobSpec`/`Info`, `JobRecordState`, `FakeJobQueue` as the behavioural reference), `events::EventBus`, `error`
- `crates/db` (merged): `entities::{jobs, recurring_jobs, job_locks}`, `testing::test_databases()`

## Implement
1. **`DbJobQueue`** implementing `lingarr_core::jobs::JobQueue` over SeaORM: enqueue / enqueue_at (caller-supplied id honoured; `unique_key` coalescing atomic per the core docs), cancel (queued → Cancelled; running → also fire its token), recurring add/update/remove/trigger/list (`list_recurring` joins `last_job_id`'s real state, Q32), `job_state`, `list_jobs`, `delete_orphaned_processing`.
2. **Runner** `JobRunner::new(db, queue, registry, event_bus, workers: usize)` with `start(shutdown: CancellationToken) -> JoinHandle`:
   - workers claim per 04 §Claiming (priority order, `run_at`, `id`; compare-and-set on `state`; `FOR UPDATE SKIP LOCKED` on Postgres; SQLite single writer + CAS);
   - per-type locks in `job_locks` with timeout and stale takeover; a job whose lock is held is re-queued `now + 5 s`;
   - `JobContext` with a per-job `CancellationToken` (registered so `cancel` can fire it) and a `JobStateReporter` wired to the `EventBus` (`start()` before `run`, `finish_with(&result)` after; exactly one final state, Q40);
   - retries with exponential `run_at` while `attempt < max_attempts`, else `Failed` with the error text;
   - heartbeat every 30 s while running;
   - idle polling (≤1 s) plus an in-process wake-up on enqueue so a fresh job starts immediately;
   - graceful shutdown: stop claiming, cancel running tokens, wait for workers with a bounded timeout.
3. **Scheduler** loop (every 15 s): enqueue due recurring jobs once, advance `next_run_at` with `croner` (5-field, UTC for every job, Q13), record `last_run_at`/`last_job_id`.
4. **Retention** helper `delete_finished_older_than(Duration)` for `CleanupJob` to call (04: 7 days).
5. **`HandlerRegistry`**: register `Arc<dyn JobHandler>` by `job_type()`; unknown job type at claim time → `Failed` with a clear error.

Dependencies (workspace versions only): `lingarr-core`, `lingarr-types`, `lingarr-db`, `sea-orm`, `tokio`, `tokio-util`, `futures`, `chrono`, `croner`, `uuid`, `serde`, `serde_json`, `thiserror`, `tracing`; dev: `lingarr-db` with feature `testing`, `tempfile`. Ask in the report if something else is unavoidable.

## Quirks
- Q13: all recurring jobs in UTC.
- Q30: honour caller ids (the request row is written before enqueue).
- Q32: real last-job state.
- Q34: `unique_key` coalescing.
- Q40: one final state per run, for every job type.

## Tests required (on every engine via `test_databases()`; use short intervals through config, not sleeps of seconds where avoidable)
- Claim order by priority/run_at/id; two workers never run the same job (concurrency test with several workers on Postgres and SQLite).
- Lock held → re-queued, not run; stale lock taken over.
- Retry then success; retry exhaustion → Failed with error text.
- Cancel queued; cancel running fires the token and ends Cancelled.
- Delayed job doesn't run before `run_at`; coalescing returns the existing id.
- Scheduler enqueues a due recurring job once and advances `next_run_at`; trigger-now; list_recurring with real state.
- Restart survival: enqueue, drop runner, new runner runs it; orphaned Processing deleted.
- Events: exactly `Processing` then one final state per run, including handler panics (catch the panic → Failed).
- Each test cites its spec (`// 04 §Execution model`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files.
- Don't run podman. Postgres is up at the URL in `dev/db.compose.yml`.

## Done when
- `./ci.sh --quick -p lingarr-jobs` passes with Postgres exercised.
- Report `migration/reports/w1-jobs.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
