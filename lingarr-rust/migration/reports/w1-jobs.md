# w1-jobs report

## Status

Complete. `./ci.sh --quick -p lingarr-jobs` passes formatting, Clippy on all targets with warnings denied, and 15 tests. Tests exercised SQLite and the existing Postgres service at `127.0.0.1:55432` through `lingarr_db::testing::test_databases()`. No containers were started. Changes are confined to `crates/jobs`, this report, and the generated Cargo.lock dependency resolution.

## Implemented

- `DbJobQueue` implements the entire core `JobQueue` contract: caller-chosen IDs, duplicate-ID conflicts, atomic queue-wide pending uniqueness/coalescing, delayed enqueue, queued/running cancellation, recurring registration/update/removal/trigger/list, actual stored-state lookup, sorted/filtered recovery queries, and orphan deletion. Coalescing preserves existing arguments and run time; Processing and final rows permit a fresh enqueue.
- Workers claim with one compare-and-set `UPDATE ... RETURNING`, ordered by queue priority, run time, then ID. Postgres uses `FOR UPDATE SKIP LOCKED`; SQLite uses its single writer. Handler dispatch is registered by exact type name through the cloneable `HandlerRegistry`.
- Persisted per-type locks support stale takeover and owner-checked release. Contended jobs are deferred five seconds without consuming an attempt or running a handler. Startup orphan deletion also releases locks owned by the deleted jobs.
- Each attempt receives its real ID, type, 1-based attempt, cancellation token, original JSON arguments, and a shared `JobStateReporter`. Tokens are registered with the queue, including a post-registration state check for cancellation races. Heartbeats refresh every 30 seconds. Handler errors retry exponentially while attempts remain; exhaustion stores Failed and the error. Cancellation is never retried. Unknown handlers and malformed arguments fail immediately with diagnostic text. Both synchronous handler invocation panics and asynchronous handler panics are caught.
- The reporter publishes Processing and exactly one final event per attempt, including retries, panics, cancellation, and forced shutdown. Explicit handler final reporting retains the core reporter's first-final-wins behavior.
- The runner includes an immediate first scheduler tick and a 15-second recurring loop. Due registrations are enqueued and advanced transactionally, so concurrent scheduler calls enqueue a due registration only once. Missed occurrences become one catch-up run; the next occurrence is strictly after the scheduler time. Cron parsing uses croner, requires five fields, and always calculates in UTC. Trigger-now updates history without changing the next scheduled occurrence.
- Recurring listings are sorted by ID and batch-resolve actual last-job rows across all queues. Active runs are found by last-job ID, persisted recurring ID, or a recurring ID in the original arguments. `RecurringJobInfo::to_status()` supplies the HTTP contract.
- Idle workers poll at most once per second and receive immediate shared-queue enqueue notifications. `RunnerConfig` exposes short intervals for tests. Graceful shutdown stops new claims, cancels running tokens, and waits a bounded grace period before aborting remaining tasks and attempting bounded DB finalization.
- `delete_finished_older_than(std::time::Duration)` deletes only old Succeeded/Failed/Cancelled rows, for CleanupJob to call with seven days.

## Not implemented

No numbered W1-jobs implementation item remains unimplemented. Domain handlers, startup orchestration, HTTP routes, setting reactions, and CleanupJob's invocation of retention belong to downstream crates. The runner does not automatically delete orphans: startup must perform recovery before workers begin, as required by the core contract.

## Spec gaps

Decisions made without waiting:

- The baseline job schema has no columns for unique keys or lock policy, and recurring registrations also lack retry policy. Altering `crates/db` is off limits. These policies, plus an optional caller ID, are durably stored in a versioned `args` JSON envelope (`lingarr_job_v1` plus the original `args`). Handlers see only the original arguments. Existing plain JSON remains readable, using catalogue policy defaults where available. Malformed pending rows do not block unrelated unique enqueues; claiming such a row fails it clearly.
- Atomic pending coalescing therefore uses a pending-row scan inside a producer transaction instead of a unique index. Postgres serializes producer/scheduler mutations with a transaction-scoped advisory lock; SQLite reserves its writer before reading. This works across independent queue instances. A future schema extension could replace the scan with indexed metadata without changing the public API.
- Normal recurring templates omit `job.id`, yielding fresh UUIDs on every occurrence. An explicitly supplied recurring template ID is preserved, matching `FakeJobQueue`; subsequent triggers conflict if that ID already exists, unless pending uniqueness coalesces first. Only the template's `run_at` is ignored, as specified by core.
- Retry timing is unspecified beyond exponential backoff. The default is 1, 2, 4, ... seconds, with the exponent capped at 20 to bound arithmetic; tests configure a 40 ms base. Invalid payloads and absent handlers are dispatch errors rather than transient handler failures and do not consume additional retries.
- Retention age uses `finished_at`, preserving recently completed jobs even if their creation was long ago. Final rows lacking a completion timestamp are retained.
- Shutdown defaults to 30 seconds for cooperative completion and a second, bounded 30-second DB-finalization budget after forced abortion. If DB finalization cannot complete, the runtime logs the failure and startup orphan recovery handles remaining Processing rows. This follows the single-process queue ownership assumption in core.
- A handler's explicit final reporter state affects events; persisted success/failure follows its returned result, consistent with the core reporter contract. For example, StatisticsJob may publish Failed and return Ok without a second final event.

## Requested changes

No additional dependency, schema change, or decision is required to integrate this crate. All direct dependencies use approved workspace versions; the DB testing feature is dev-only.

Follow-ups requested by the review fixes (not blocking):

- **Schema (`crates/db`)**: add a nullable, indexed `jobs.unique_key` column, and preferably a partial unique index on `(unique_key) WHERE state = 0`. Coalescing then becomes an indexed lookup or an insert conflict, replacing the `LIKE`-prefiltered scan of Enqueued rows (see `DbJobQueue::insert`).
- **Core (`crates/core`)**: give `JobContext` a shutdown signal of its own, for example a `shutdown: CancellationToken` field or an `is_shutdown()` method. Core is off limits here, so `lingarr_jobs::JobContextExt::is_shutdown()` provides the distinction through a Tokio task-local, and it only works inside the handler's own task. Handlers that spawn work need the core field. Until it exists, domain crates that check for shutdown depend on `lingarr-jobs`.

Integration owners should share one `Arc<DbJobQueue>` (or clones of that queue) with producers and `JobRunner` so in-process cancellation and wakeups reach the workers. Register `Arc<dyn JobHandler>` implementations with `HandlerRegistry::register`, run startup recovery, then call `JobRunner::new(db, queue, registry, event_bus, workers).start(shutdown)`. Cancel the shutdown token and await the returned handle to stop the runtime; dropping a Tokio join handle detaches it.

## Tests

Final validation: `./ci.sh --quick -p lingarr-jobs` — PASS; 15 passed, 0 failed, 0 ignored; doc tests pass. Every test cites its spec. Postgres was also exercised by an explicit `LINGARR_TEST_POSTGRES_URL=postgres://lingarr:lingarr@127.0.0.1:55432/lingarr cargo test -p lingarr-jobs -- --test-threads=4` run during implementation.

- Queue contract: chosen IDs, conflicts, unchanged coalesced args/run times, 24 concurrent enqueues from independent queue handles both with and without an existing key, final/Processing exclusions, state lookup, cancel behavior, filtered/sorted/limited lists.
- Claiming: every queue priority, run-time and ID ties, exclusion of future jobs, Postgres skipping an explicitly row-locked first candidate, and 48 jobs processed by six workers exactly once on each engine.
- Locks: held lock deferral, no consumed attempt or event while blocked, stale takeover, and release preserving a replacement owner.
- Retries: failure then success, exhaustion with exact error text, increasing attempt numbers, minimum exponential delays, and event counts for every attempt.
- Cancellation/heartbeats: running token delivery, cancellation winning a handler's later Ok result, queued cancellation without execution, refreshed heartbeat timestamps, lock cleanup, and bounded shutdown of a handler that ignores cancellation.
- Recurrence: concurrent due-once scheduling, next-time advancement, actual scheduler-loop dispatch, trigger-now, persisted args/lock/retry policy, coalescing, real Failed/Processing/Succeeded status, preserved creation/history on updates, removal, five-field cron validation, UTC, and explicitly supplied template IDs.
- Recovery/retention: queued jobs surviving a replacement runner/queue, deletion of Processing orphans and their locks, preservation of delayed rows, and completion-age retention restricted to final states.
- Reporting/arguments: all seven catalogue types, unknown dispatch despite a held type lock and retry allowance, handler-reported finals, synchronous/asynchronous panics, non-retried cancellation, legacy plain arguments, and damaged JSON failure without blocking other enqueues.

## Review fixes

Addresses `migration/reports/w1-jobs.review.md`. `./ci.sh --quick -p lingarr-jobs` passes: formatting, Clippy with warnings denied, and 21 tests (6 of them new) on SQLite and Postgres (ci.sh exports `LINGARR_TEST_POSTGRES_URL`, and `test_databases()` fails if it cannot connect). The suite passed five runs in a row after the lock-renewal test's timing margin was widened. Only `crates/jobs` and this report changed. The sections above describe the original implementation; where they disagree with this section, this section is current: shutdown no longer stores `Cancelled`, and a recurring job is current only by recurring id or last-job id.

1. **Shutdown is not cancellation** (blocking). Each run now has two tokens: the user-cancel token (`ctx.cancel`, registered for `JobQueue::cancel`) and a per-run shutdown token. On shutdown the runner:
   - stops claims and the scheduler first, then interrupts running jobs;
   - on interrupt, fires the shutdown token, then `ctx.cancel`. A user cancel that already fired keeps its meaning.

   An interrupted run is recorded as interrupted. The row stays `Processing` with no `finished_at`/error, no final `JobStateUpdated` is published, and the lock is released, so startup recovery (04 §Startup step 3) deletes it as an orphan and resumes its request. This also holds when the handler returns, panics, or is aborted after `shutdown_timeout`; after an abort the runner only releases the aborted runs' locks. A job claimed after `stop` fired is put back to `Enqueued`, with its attempt, `run_at`, `started_at` and `heartbeat_at` restored. It publishes no event and releases any lock it took. There is a check before lock acquisition and one after token registration. `lingarr_jobs::JobContextExt::is_shutdown()` tells the two cases apart. Its docs state the TranslationJob rule: on shutdown, return `Err(Cancelled)` and keep the request status as is; write `Cancelled` / "Translation was cancelled" only for a user cancel. The aborted-run guard no longer publishes a fallback `Cancelled`.
2. **Lock renewal.** Every heartbeat also sets `job_locks.locked_until = now + timeout` for the run's lock, with an owner check (`name` and `owner`). A lock goes stale only after its owner stops renewing.
3. **DB errors mid-execute.** `execute` has no early `?` and returns `()`:
   - **Lock acquisition error:** the job is deferred like contention, with a defensive owner release.
   - **Post-registration state re-read:** best effort; a failure is logged.
   - **Final state:** decided once and written through a bounded retry loop (`RunnerConfig::persist_attempts` = 5, `persist_retry_delay` = 200 ms doubling, a warning per failure). Requeue and lock-release writes use the same loop.
   - **Compare-and-set result:** the final write reports whether its CAS matched. On a match, the event follows the result, so a retried attempt still reports `Failed`. On a mismatch (a user cancel won), the stored state is read with retries and only that state is published. If the final write still fails, the row stays `Processing` (an orphan for restart) and no final event is published.
   - **Lock release:** always attempted.
4. **Scheduler.** `schedule_due` lists due ids, then gives each registration its own write transaction. The row is re-read as still due under the write lock, so concurrent schedulers still enqueue it once. On failure it logs and advances that row's `next_run_at` in a separate write without enqueueing. A stored cron that no longer parses (only possible by editing the row directly) retries in an hour. It returns the number actually enqueued.
5. **Coalescing scan.** Enqueued rows are prefiltered with `args LIKE '%"unique_key":<json key>%'`. LIKE wildcards in the key only widen the match, and backslashes are mapped to `_`, so the filter is always a superset; the JSON decode stays authoritative. An `OR job_type IN (...)` branch keeps legacy plain-args rows whose catalogue type implies the key. A code comment points to the schema follow-up; the unique-key column is listed under Requested changes.
6. **`current_job_id`.** The args heuristic (`contains_id`) is removed. Only `recurring_job_id` and `last_job_id` mark a recurring job as running.

Test hook: `DbJobQueue::faults` (`#[cfg(test)]`) injects a set number of failures per runner store operation (`acquire_lock`, `release_lock`, `finish`, `requeue`, `heartbeat`, `state_read`). It compiles to a no-op outside tests.

New and updated tests (each cites its spec):
- `shutdown_interrupts_without_cancelling`: a cooperative handler sees `ctx.cancel` and `is_shutdown()` on shutdown. The row stays `Processing` with attempt 1 and no error, the lock is released, only `Processing` is published, and recovery deletes the orphan.
- `claim_racing_shutdown_is_requeued`: rows claimed before `stop` fired, with and without a lock, return to `Enqueued`. Attempt 0, the original `run_at`, no lock, no event, and the handler never runs.
- `bounded_shutdown_for_uncooperative_handler` (updated): after the forced abort the row is `Processing`, not `Cancelled`. No final event, the lock is released, and the row is an orphan.
- `cancel_running_and_heartbeat` (updated): a user cancel reports `is_shutdown() == false`.
- `heartbeat_renews_long_running_lock`: a run holds a 400 ms lock for three timeouts and a second job of the same type does not take it over. It runs after the first finishes.
- `store_failures_during_execute`: transient finish, state-read and release failures still store `Succeeded` with one final event and no lock left. An acquire failure defers the job without events. Exhausted finish retries leave an orphan with no final event and the lock released. A user cancel that wins the CAS is published as `Cancelled` despite a handler `Ok` and a failing read.
- `scheduler_isolates_failing_registration`: a template whose id conflicts sits between two good registrations. The good ones are enqueued (count 2), the bad one's `next_run_at` advances with no last job, and the next tick is a no-op.
- `coalescing_prefilter_and_current_job`: keys containing `"`, `\`, `%` and `_` coalesce; a wildcard look-alike key does not; a legacy plain-args `SyncMovieJob` row coalesces. A `Processing` job whose args mention `CleanupJob` is not reported as CleanupJob's current job.

Decisions taken without waiting:
- **Interrupted run that returns `Ok`:** recorded as interrupted rather than `Succeeded`. Recovery deletes it, and a completed translation is not resumed because its request is already final. This keeps "shutdown never writes a final state" unconditional.
- **`is_shutdown()` mechanism:** an extension trait over a task-local, because `JobContext` lives in core. The core field is requested above.
