# w2-automation: media processor, automated translation, webhooks, sync/cleanup/statistics jobs

Agent kind: codex      Crate you own: `crates/translation` (new modules only: `automation/`, `processor.rs`, `webhooks.rs`, `jobs/` or similar; don't rewrite W2-pipeline's modules)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate). Commit on your branch (`rm/w2-automation`) with conventional-commit messages. Don't push.

W2-pipeline is merged: read its report's "API for W2-automation and W2-api" section first and use that API (`TranslationRequestService`, `StatisticsService`, `TranslationJob::register`). If you need a change in its modules, keep it minimal and explain it in the report.

## Read first
- `migration/reports/w2-pipeline.md` (whole), `crates/translation/src/**`
- `docs/specs/04-background-jobs.md` §Job catalogue (every row except `TranslationJob`), state-reporting paragraph, §Automated translation, §Webhook processing, recurring registrations, §Startup sequence (what you expose for W2-api)
- `docs/specs/05-domain-logic.md` §5 (whole), §2 (sync behaviour lives in `lingarr-integrations`; you wrap it in jobs), §3.4
- `docs/specs/02-http-api.md` §Webhooks (payloads; the routes are W2-api's)
- `docs/specs/09-quirks-and-open-decisions.md` decision 3, Q9, Q11, Q13, Q25, Q26, Q33, Q34, Q35, Q40 (FIX vs PRESERVE as resolved)
- Merged crates: `crates/core` (`jobs::{JobHandler, JobKind, JobRequest, RecurringJobSpec}`, `settings`, `events`), `crates/jobs` (`DbJobQueue`, `HandlerRegistry`, `delete_finished_older_than`), `crates/integrations` (`MovieSync`, `ShowSync`, `ArrMediaSync`, summaries), `crates/media` (`MediaService`, `prune_cache`), `crates/db` entities
- Reference: `../Lingarr.Server/Jobs/**`, `../Lingarr.Server/Services/{MediaSubtitleProcessor,AutomatedTranslation*,Webhook*}*`, `../Lingarr.Server.Tests/**` for these services

## Implement
1. **Media subtitle processor** (05 §5) incl. the media hash, Q25 FIX (normalised comparison in step 7), Q26-aware step 9, and the hash resets.
2. **Job handlers** registered through the jobs `HandlerRegistry`, each with the queue, retries and lock from the 04 catalogue: `SyncMovieJob`, `SyncShowJob` (wrapping the integrations syncs; one transaction per full sync is already inside them), `AutomatedTranslationJob` (04 §Automated translation, rotating in-memory indexes, cycle alternation, Q11 FIX: file mtime then `date_added`), `WebhookJob` (04 §Webhook processing; Q35 FIX: only Download/import/upgrade, Test answered by the route), `StatisticsJob`, `CleanupJob` (Q26 FIX: only final-status rows; also `delete_finished_older_than(7 days)` for job rows and the media cache prune, Q33). **Every job reports exactly one final state (Q40)**, including the ones the original left at Processing.
3. **Recurring registration** helper for startup and setting reactions: registers SyncMovie/SyncShow (from settings), AutomatedTranslation (only while `automation_enabled=="true"`), Cleanup, Statistics, all in UTC (Q13). Check what W1-http's setting reactions already do (`crates/server/src/api/settings.rs`) and make this the single place both call, without editing the server (say in the report what W2-api should switch to).
4. A `wire_jobs(...)` (or similar) function that registers every handler (including `TranslationJob::register`) so W2-api's startup has one call.

Dependencies (workspace versions only): what `lingarr-translation` already has, plus `lingarr-integrations` (use the media hash from `lingarr-core`, which already implements 05 §5 step 4). Ask in the report if something else is unavoidable.

## Tests required (DB tests on every engine via `test_databases()`; fakes for media sync and providers)
- Port the relevant C# tests (name each after its original in a comment).
- Processor: each numbered step of 05 §5 incl. hash unchanged → no work, Q25 regional target, ignore-captions skip, step 9 guard.
- Automated job: disabled, cycle flip, budget split, rotation persistence across runs, age threshold (Q11) per movie and per show override, one final state.
- Webhook job: Download processed, other event types ignored (Q35), retries, missing media → get-or-sync path.
- Cleanup (Q26, Q33, job retention), statistics recompute, sync job wrappers report state and log summaries.
- Recurring registration incl. automation on/off and UTC.
- Each test cites its spec (`// 04 §Automated translation`) or Q id.

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates (incl. `crates/server`), `docs/`, other `migration/` files.
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-translation` passes with Postgres exercised.
- Report `migration/reports/w2-automation.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests, and an "API for W2-api" section), committed.
