# w2-pipeline: translation requests, translation job, content translation, statistics

Agent kind: claude      Crate you own: `crates/translation` (package `lingarr-translation`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate): the permission rules are relative to it. Commit on your branch (`rm/w2-pipeline`) with conventional-commit messages. Don't push.

This is the core of Lingarr. W2-automation (media processor, automated translation, webhooks, sync/cleanup/statistics jobs) and W2-api (routes, startup recovery) come after you and call your API, so make it clear, documented and stable. They also live in `crates/translation` (W2-automation) or `crates/server` (W2-api): leave a module layout that W2-automation can add `automation/`, `webhooks/` etc. to.

## Read first
- `docs/specs/05-domain-logic.md` §4, §6, §7 (whole), §11; skim §3.4, §8, §9, §10 (you call those crates)
- `docs/specs/04-background-jobs.md` §Execution model, `TranslationJob` row, the state-reporting paragraph, §Startup sequence step 3 (resume: expose what W2-api needs)
- `docs/specs/03-realtime.md` topic `translation-requests` (`RequestProgress`, `LineTranslated`, `ActiveTranslations`) and `job-progress`
- `docs/specs/02-http-api.md` §Translate, §Translation requests, §Statistics (behaviour your API backs; routes are W2-api's)
- `docs/specs/06-ai-providers.md` (what the services do; you only call them)
- `docs/specs/07-data-model.md` `translation_requests`, `translation_request_lines`, `translation_request_events`, `statistics`, `daily_statistics` (incl. `language_pairs_json`)
- `docs/specs/09-quirks-and-open-decisions.md` decisions 1, 9 and Q6, Q10, Q22, Q26–Q30, Q37–Q39, Q41 (FIX vs PRESERVE as resolved there)
- Merged crates you build on: `crates/core` (`TranslationService`, `BatchTranslationService`, factory, `LanguageCatalog`, `jobs::{JobQueue, JobHandler, JobContext, JobKind, JobRequest::with_id}`, `events::EventBus`, `settings`, `arr::MediaSync`), `crates/providers`, `crates/subtitles`, `crates/media` (`MediaService`, `select_source_subtitle`), `crates/jobs` (`DbJobQueue`, registry), `crates/db` (entities, `request_events::append`)
- Reference: `../Lingarr.Server/Services/Translation/**`, `../Lingarr.Server/Jobs/TranslationJob.cs`, `../Lingarr.Server/Services/{TranslationRequestService,StatisticsService}.cs`, `../Lingarr.Server.Tests/**/Translation*`

## Implement
1. **Request service** (05 §6): create (title rules, dedup, Q30 protocol: persist Pending with the caller-chosen job id, then enqueue with that id), retry (Q29: reject content requests with 400), resume, remove (Q27 as resolved), cancel (05 §7.4, Q28: only Pending/InProgress), bulk (05 §6 Bulk, Q25 normalised comparison), list/get/active count, plus every event and `ActiveTranslations` push the spec lists.
2. **`TranslationJob` handler** (05 §7.1–7.6) registered as a `JobHandler`: settings read once per job (Q12 booleans; note the original's `!= "false"` flags and what 09 decided), validation (§7.5), service chain (decision 9 parse rules), resume pre-fill, individual mode with duplicate cache, context and `ToLines`, batch mode, fallback by tier then chain index, post-processing, output path (§4), statistics (§11, Q10 FIX: `language_pairs_json`), failure and cancellation paths. Cancellation must be observed between units and inside provider calls (`JobContext` token). Exactly one final job state (Q40).
3. **Content translation** (05 §7.7) as a service method with its in-memory cancel token registry (shared with cancel).
4. **Statistics service** (05 §11) incl. the reset used by `POST /api/statistics/reset` and the daily rows used by `/statistics/daily/{days}`.
5. **Recovery helper** for 04 §Startup step 3 (resume every Pending/InProgress request), for W2-api to call.

Dependencies (workspace versions only): `lingarr-core`, `lingarr-types`, `lingarr-db`, `lingarr-subtitles`, `lingarr-media`, `lingarr-providers`, `lingarr-jobs`, `sea-orm`, `tokio`, `tokio-util`, `futures`, `serde`, `serde_json`, `chrono`, `uuid`, `thiserror`, `tracing`; dev: `lingarr-db` (feature `testing`), `lingarr-languages`, `tempfile`, `wiremock`. Ask in the report if something else is unavoidable.

## Tests required (DB tests on every engine via `test_databases()`; providers through the core fakes, plus one wiremock-backed provider end to end)
- Port the relevant C# tests from `../Lingarr.Server.Tests` (name each ported test after its C# original in a comment).
- Create: title rules, dedup returns existing id, Q30 ordering (row written before enqueue, id matches). Retry/resume/remove/cancel incl. Q27, Q28, Q29.
- Job: individual mode (duplicate cache window, context neighbours incl. duplicate-chain skip, preserve line breaks, 42-char wrap), batch mode (chunking, `max_batch_size` ≤0 and unparsable), fallback order by tier then index, validation failure → cancelled, unknown extension → failed, resume reuses lines, statistics only for newly translated lines, output path with tag/remove-language-tag, translator info, event sequence (`RequestProgress`, `LineTranslated`, `ActiveTranslations`, `JobStateUpdated`) and one final state, cancellation mid-file.
- Content translation incl. dedup `[]` and cancel. Statistics incl. Q10 and reset.
- Each test cites its spec (`// 05 §7.2`) or Q id.

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files.
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-translation` passes with Postgres exercised.
- Report `migration/reports/w2-pipeline.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests, and a short "API for W2-automation and W2-api" section), committed.
