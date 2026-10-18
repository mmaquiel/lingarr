# f2-core-fix: address the f2-core review

Agent kind: codex      Crate: `crates/core`      Branch: `rm/f2-core` (already checked out in this worktree; commit on it)

Read `migration/briefs/f2-core.md` (the original brief), `migration/reports/f2-core.md` (implementer's report) and `migration/reports/f2-core.review.md` (the findings). Fix every finding as decided below, keep everything else as is, and keep the style of the existing code (doc comment on every public item citing its spec).

## Decisions (orchestrator)
1. **Q30, job id before the job is runnable** (finding 1): the caller chooses the id. Add `JobId::new()` (random UUID v4; add the workspace `uuid` dependency to `crates/core/Cargo.toml`, this one addition is allowed) and `JobRequest::with_id(JobId)`; `enqueue` must use a supplied id. Document the protocol on `JobQueue::enqueue` and in `TranslationJobArgs`: *persist the translation request with `status = Pending` and `job_id = <id>` first, then enqueue with that id*. A crash between the two leaves a Pending request whose job doesn't exist, which startup recovery (04 §Startup step 3) already handles by enqueueing a fresh job. Update the report's "Not implemented" note about Q30 accordingly.
2. **Q34, coalescing scheduled syncs** (finding 2): add `unique_key: Option<String>` to `JobRequest` (builder `.unique(key)`). Contract: if a job with the same `unique_key` exists in state Enqueued or Scheduled (not Processing), `enqueue`/`enqueue_at` creates nothing and returns the existing id; the run time is not changed. `JobKind::request()` sets it for the sync jobs scheduled by setting reactions (document which). The fake implements the same rule; test it.
3. **Recovery access** (finding 3): add to `JobQueue`: `list_jobs(filter: JobFilter { states: Vec<JobRecordState>, job_type: Option<String>, limit }) -> Vec<JobSummary>` and `delete_orphaned_processing() -> u64` (04 §Startup step 3: delete every job in Processing; a single process owns the queue). Fake covers both.
4. **Reporter race** (finding 4): serialise the transition and the publish under one `std::sync::Mutex` (state enum Idle → Started → Finished; `start` publishes Processing only from Idle, `finish` publishes only once and, if called before `start`, never lets a later `start` publish). Add the concurrent-clone test from the finding (many iterations with threads; it must be deterministic enough not to flake: assert ordering per run, e.g. 10 000 runs).
5. **Fake factory** (finding 5): explicitly registered services stay shared (for inspection); unregistered providers get a fresh `FakeTranslationService` per `create()`. Test instance isolation.

Also apply the implementer's own requested change, which the orchestrator accepted: nothing in `crates/types` for now (the orchestrator adds `Ord` to `MatchTier` separately); keep `tier_rank`.

## Off limits
Same as the original brief: only `crates/core` and the two report files. Don't edit `crates/types`, workspace `Cargo.toml` or `docs/`.

## Done when
- `./ci.sh --quick -p lingarr-core` passes.
- Append a `## Review fixes` section to `migration/reports/f2-core.md` listing each finding and how it was fixed; commit as `fix(core): address f2-core review`.
