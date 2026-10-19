# W2 pipeline report

## Status

Complete. Implemented in `crates/translation` on `rm/w2-pipeline`. The required
`./ci.sh --quick -p lingarr-translation` passes, including PostgreSQL. No push.

## Implemented

- Request creation with movie/episode title formatting, active deduplication, and
  caller-chosen queue ids persisted before enqueue (Q30). Enqueue failures leave
  recoverable Pending rows. Retry, resume, cancel, remove, bulk discovery, active
  summaries/counts, paged/searchable lists and request details are available.
- Cancel accepts only Pending/InProgress (Q28), clears the media hash even for
  Pending work (Q39), and interrupts running file/content calls. Remove cancels
  before deleting and broadcasts the remaining active list (Q27). Content retry
  is rejected with InvalidInput/400 (Q29). Resume preserves persisted lines,
  replaces the job id and clears completion/error fields before enqueue.
- `TranslationJob` implements the core `JobHandler` contract, with a registry
  convenience method. It snapshots pipeline settings once, uses strict boolean
  parsing (Q12), applies format-aware validation, and uses the core service-chain
  parser, including the OpenAI default and removed-provider filtering (decision 9).
- Sequential translation implements the 1000 ms duplicate cache, resumed-cache
  prefill, logical context/translated-context neighbors, karaoke/blank handling,
  separate preserved units, and subtitle-line conversion with 42-character wrapping.
- Batch translation supports chunking, nonpositive/unparsable sizes, resumed-cue
  exclusion, missing-position fallback, formatting removal and line conversion.
  Both modes sort candidates by match tier then chain position and fall back on
  provider errors. Non-exact language pairs are logged once and persisted.
- Per-line persistence and SSE events include service, source/target, times and
  fallback metadata. Request history uses `lingarr_db::request_events::append`.
  Active/progress events cover creation, start, finish, cancellation, resume,
  removal and recovery. JobRunner owns Processing/final job events, so its
  persisted result determines exactly one final state (Q40).
- Post-processing delegates to the subtitle crate: timing correction, translator
  credit/model, SSA style clearing, atomic output writing, language/caption/tag
  naming and embedded-cache-to-media mapping. Resumed cues and generated credit
  are excluded from newly translated source-line/character counts.
- Failure/cancellation paths persist final request state, message/error chain,
  completion time and history, clear media hashes, and return the error. Stale
  runs cannot overwrite a resumed/cancelled request or recreate removed lines.
  Cancellation is checked between units and raced against provider futures.
- Synchronous content translation resolves ARR ids, returns `[]` for active
  duplicates, uses the same fallback chain, supports batch/sequential results,
  and shares a drop-safe cancellation registry with cancel/remove. Content
  statistics count result characters, as specified.
- Statistics use a fixed singleton id and database transactions/locks, avoiding
  lost increments across service instances. `language_pairs_json` remains
  separate from discovered subtitle counts (Q10). Daily UTC rows, inventory
  updates for the future StatisticsJob, and full reset are exposed. Successful
  request completion and translation counters commit in the same transaction.
- Recovery gives every Pending/InProgress file request a fresh persisted job id,
  preserving lines; pathless requests without job ids become Interrupted. Worker
  shutdown preserves resumable request state via `JobContextExt::is_shutdown()`.

## Not implemented

None within this brief's owned scope. HTTP routes/startup wiring belong to W2-api;
media automation, webhooks, inventory scanning and recurring cleanup/statistics
handlers belong to W2-automation. The module layout leaves room for these siblings.

## Spec gaps

- The brief's validation wording and 05 §7.5 retain the original cancellation
  behavior. Resolved Q6 is binding: validation is format-aware and errors produce
  Failed with the actual reason. Tests assert that resolution, including valid ASS.
- Resuming a pathless content request is unspecified. It is rejected with
  InvalidInput/400, matching the rationale for Q29, since persisted text does not
  contain the complete source payload needed to reconstruct the request.
- `ListQuery::default()` in the frozen types crate has `ascending=true`. This
  service honors the supplied direction consistently (Q5), with explicit NULLS
  LAST (Q38). W2-api must supply `ascending=false` when omitted to obtain the
  documented newest-first HTTP default.
- Q37 requires validation when settings are written. W2-api's settings layer must
  reject `remove_language_tag=true` unless exactly one target language is
  configured. The pipeline consumes that setting and implements the specified
  language-less naming; it does not modify the shared settings store contract.

## Requested changes

No changes to frozen crates or workspace dependencies are required. Only allowed
workspace dependencies were used. Outside the owned crate, changes are this
report and the generated dependency list in `Cargo.lock`; no off-limits source,
workspace manifest, documentation or other migration files were edited.

## Tests

- `./ci.sh --quick -p lingarr-translation`: PASS (formatting, all-target Clippy with
  `-D warnings`, tests).
- 39 tests pass. All 38 database-backed tests call `test_databases()` and exercised
  both SQLite and the configured PostgreSQL server on port 55432. The remaining
  test checks validation rules directly without a database.
- The suite ports all 25 cases from `SubtitleTranslationServiceTests.cs`; comments
  identify each C# original and its specification section. Some related originals
  share a table-driven Rust test.
- Added coverage includes title/dedup concurrency, enqueue ordering with a fast
  worker and enqueue failure, lifecycle/status guards, cleanup cascades, recovery,
  normalized regional language comparisons, sorting/pagination/null placement,
  cache boundaries/context, preserve/wrap/batch behavior, tier/chain fallback and
  metadata, validation rules/defaults, resume statistics, naming/embedded output,
  translator credit, event sequence/final state, settings snapshots, mid-file
  cancellation/removal, content dedup/failure/cancellation, statistics concurrency,
  daily windows, Q10 and reset.
- Real `DbJobQueue`/`JobRunner` integration covers a wiremock-backed LocalAI provider
  through HTTP, file output and statistics. A separate delayed HTTP fixture proves
  prompt cancellation during a real provider call on both engines. Shutdown and
  recovery tests prove persisted lines survive and only new lines are counted.
- `git diff --check`: PASS.

## API for W2-automation and W2-api

Construct **one** `TranslationRequestService::new(PipelineDependencies { ... })`
and clone it across callers. Supply the same queue used by JobRunner, application
EventBus, settings store, language catalog, MediaService, provider factory and
MediaSync. `cache_root` must match MediaService's configured root. Independent
request-service instances would not share lifecycle serialization or cancel tokens.

Register `TranslationJob::register(requests.clone(), &registry)`. During startup,
before starting workers/accepting translation traffic, call the queue's
`delete_orphaned_processing().await?`, then `requests.recover().await?`. Recovery
returns the number of requests handled and publishes the final active list.

- `create(FileTranslationRequest) -> Result<i32>` returns the request id, including
  the existing id on dedup. Use it for the HTTP `{jobId: requestId}` response.
  `subtitle_format` is intentionally ignored; the file extension selects the format.
- `retry(id) -> Result<i32>`, `resume(id)`, `cancel(id)` and `remove(id)` take only
  the id. Read it from the frozen `RequestAction`; extra entity fields are ignored
  by that DTO. Missing requests return NotFound. Resume in an unsupported status
  returns NotFound; terminal cancellation and pathless retry/resume return
  InvalidInput. Other normal HTTP errors follow `LingarrError::status_code()`.
- `bulk(BulkTranslationRequest) -> Result<Vec<i32>>` performs explicit Movie/Show
  discovery and returns request ids; the HTTP route can discard them for empty 200.
- `list(ListQuery)`, `get(id)`, `active()` and `active_count()` return the shared
  API DTOs/count. `publish_active()` is available after external cleanup if needed.
- `translate_content(ContentTranslationRequest) -> Result<Vec<ContentLine>>` is
  synchronous, creates its own visible request and token, and returns `[]` on
  active dedup. W2-api maps its errors to the specified 500 `{error}` response.
  Use `cancel(id)` on the same service to stop it.
- `statistics()` returns a `StatisticsService`; it also has `new(db)`. Use `get()`,
  `daily(days)` (HTTP default 30), and `reset()` for statistics routes.
  W2-automation's StatisticsJob can call
  `update_inventory(movies, episodes, subtitles, Counts)` without erasing pairs.
  `record(&TranslationTotals)` is available for other successful translation
  producers; file/content methods already record their own counters.

All these methods are async except construction, registry registration and the
statistics accessor. Job arguments use core `TranslationJobArgs { request_id }`;
consumers must not serialize an entity snapshot or emit duplicate final job states.

## Review fixes

- Added a content-run drop guard immediately after request creation. Dropping the
  caller's future cancels its token and spawns cleanup under the lifecycle gate.
  Cleanup persists Cancelled, completion time and the cancellation message,
  appends history, publishes the active list and emits terminal progress 0. It
  keeps token registration until cleanup finishes and leaves terminal/deleted
  requests alone. Normal completion/error handling disarms the guard.
- Title search now uses `LOWER(title) LIKE LOWER(pattern)` with an explicit
  backslash escape. Backslashes, percent signs and underscores in the search
  string are escaped before adding the substring wildcards; values stay bound.
- Content failures and cancellation (including disconnected callers) preserve the
  media hash per 05 §7.7. Explicit cancellation through `cancel(id)` still clears
  it under Q39. This corrects the earlier Implemented summary's blanket statement
  that all failure/cancellation paths clear media hashes.
- Added sequential/batch mid-provider future-drop tests, checking token
  cancellation, final status/history/message/time, active count/list events,
  progress, registry cleanup, unchanged statistics/hash and a fresh request on an
  identical retry. Search tests cover mixed case, literal `%`, `_`, backslashes,
  combined escapes, apostrophes and no matches. Existing failure and explicit
  cancel tests now assert the respective media-hash rules.
- Validation: `./ci.sh --quick -p lingarr-translation` PASS (formatting, all-target
  Clippy with `-D warnings`, 41 tests). All 40 database-backed tests exercised
  SQLite and PostgreSQL via `test_databases()`, using the CI script's default
  PostgreSQL server on port 55432. `git diff --check` PASS.
