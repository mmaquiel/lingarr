# W2 API report

## Status

Implemented on `rm/w2-api`; server checks pass with PostgreSQL exercised. Gate 2
is **not satisfied**: the full real-server replay has zero pending steps but
still fails comparisons against recorded .NET behavior. The unresolved items
below require changes to the replay implementation, decisions, or other owners'
crates, all outside this brief's editable scope. No push or container commands.

## Implemented

- Added media, subtitle, translate, translation-request, schedule, webhook, image
  and statistics API modules under the shared authorization boundary. Requests
  use the existing camelCase/PascalCase DTOs and JSON rejection/error envelopes.
- Media lists provide pagination, case-insensitive literal substring searches,
  sort direction, subtitle discovery, images and cycle-free show graphs. Counts
  include matching persisted movies without paths while those rows are omitted
  from items. Inclusion cascades run transactionally; thresholds and inclusion
  summaries handle missing/unsupported media as specified. Posters precede other
  images for compatibility with the recorded API.
- File, bulk and content translation delegate to the single shared request
  service. Bulk/content domain failures use fixed 500 `{error}` responses. Line
  translation uses only the primary provider. Languages use the accepted ICU
  catalog. Models support optional `service`, reject unknown providers, retain
  the fixed exception message and return empty LocalAI options without a message.
- Request list/detail/active/cancel/retry/resume/remove delegate to the pipeline,
  including Q27–Q29 status/cancellation rules. Successful actions preserve the
  original text messages. Omitted sort direction is explicitly false, following
  the pipeline report's newest-first HTTP requirement; PascalCase aliases work.
- Schedule routes expose the queue's recurring status DTO and enqueue/trigger/
  cancel APIs. Webhooks validate payloads, accept Test without IDs or queued work,
  and use the automation Download-only enqueue helpers (Q35). Image routes use
  IntegrationClient, preserve content type, stream ordinary requests, support
  closed/open/suffix single byte ranges and return 404 for invalid/upstream paths.
  Only range requests buffer the image to determine its length.
- AppState constructs one shared settings store, queue, event bus, language
  catalog, media service/cache, provider factory, ARR sync and request service.
  `wire_jobs` registers the translation and automation handlers once. Main no
  longer replaces the queue after constructing AppState.
- `startup::serve` registers recurring jobs, deletes Processing orphans and
  recovers requests before starting workers or accepting HTTP traffic. Worker
  count comes from MAX_CONCURRENT_JOBS. Registration failures remain logged and
  cannot skip recovery. Shutdown cancels workers, closes event/log streams and
  bounds HTTP draining to 35 seconds; the runner retains its bounded shutdown.
  Dropping the serve future also signals worker shutdown.
- Setting reactions call the automation recurring helper once per committed
  change list. Source-language resets use the request service's shared lifecycle
  gate through MediaSubtitleProcessor. Credential completion, delayed coalesced
  sync, settings events and primary/batch reactions remain intact.
- Every real-time event has its existing producer connected to `/api/events`:
  request lifecycle/progress/lines from the request service, settings events from
  settings reactions, and job states from JobRunner. No duplicate job-final
  events are introduced by routes.
- Removed all route and wait dependencies from pending.json. Extended the exact
  existing decision-16 string-error envelope allowance to the two image-settings
  errors. Removed the incorrect movie-count allowance: integrations intentionally
  skips new no-file movies, so that movie is absent from both the DB count and
  the original recording. Removed the statistics allowance from the malformed
  days step, where it otherwise inserts languagePairs into an error response.

## Not implemented

No assigned route or startup implementation remains. The required **zero-failed
contract replay is not achieved**. No changes were made to frozen interfaces,
other service crates, replay Rust code, recorded fixtures, workspace Cargo.toml,
or specifications to conceal those failures.

## Spec gaps

The replay's allowance file selects hard-coded transformations in
`tests/contract/src/replay/policy.rs`; adding a new decision-cited ID alone has no
effect. The following differences therefore cannot be resolved with a working
allowance entry within this brief's permitted files:

- **Generated image IDs:** the integration service inserts cover types in its
  own deterministic order, so posters have different image row IDs than the C#
  recording. The API returns the real IDs and poster-first ordering; it must not
  invent IDs to satisfy the fixture. A replay identity mapping or an integrations
  decision is required (04 steps 6–12/27 and later media reads).
- **Language picker:** 05 step 2 expects 393 entries; the shared catalog returns
  the 164 entries accepted in 09 decision 17. Reconstructing the rejected picker
  in the route would contradict that acceptance.
- **Frozen nullable fields and error envelopes:** 03/02 and decision 16 omit
  nulls and use JSON `{message}` errors. The recording requires explicit null
  SSE fields, empty episode mediaHash strings, ProblemDetails 404 bodies or empty
  404 bodies. The existing binding allowance only handles 400. DailyStatistic's
  frozen DTO omits the original createdAt/updatedAt fields.
- **Pipeline events/history/errors:** the request service emits initial Pending
  and InProgress progress=0 events and Pending/Resumed history messages, persists
  completion timestamps on failures, and exposes native filesystem error text.
  Recorded events/history and C# exception text differ. These are service-owned
  behaviors, not safe to rewrite or suppress in the HTTP layer. Any intentional
  changes beyond decisions 16/Q26/Q30 need an explicit orchestrator decision.
- **UUID job IDs:** resume/retry messages contain the actual queue UUID. Replay
  normalizes only decimal IDs after `new job id`; a UUID becomes `<uuid>` and
  remains different from the recorded embedded `<id>`. The queue implements
  decision 3/Q30; changing queue identity or returning a fake ID is inappropriate.
- **Sort expectations:** 05 step 18 preserves the old inverted CompletedAt
  descending order, despite Q5. Title-sorted requests without an ascending query
  retain the recording's ascending order, whereas the pipeline report explicitly
  requires supplying false for omitted HTTP direction. This also changes later
  list comparisons; the HTTP default needs one unambiguous policy in the spec.
- **Recurring jobs:** the frozen queue exposes named queues and job type methods,
  omits currentState until lastJobId exists, and uses Sunday's cleanup cron. The
  recording expects default queues, `Execute`, Planned even without lastJobId,
  and Monday cleanup. 02/04 and decisions 3/16/Q32 justify the implemented values;
  the current job-state allowance changes only existing currentState strings.
- **Webhook Test and job events:** Q35 requires 200 for Test while 06 step 12
  expects 400. Q40 requires webhook start/final events while the recording has no
  webhook events. There is no implemented replay transformation for these cases.
- **Statistics pairs:** Q10 now preserves all successful translation pairs, so
  en:nl is 8 after the fixture workload rather than the recording's 2 after its
  inventory overwrite. The existing Q10 allowance moves the old map entries
  without correcting the historical lost-count behavior.
- **Media future Send bound:** calling MediaService::subtitles_in_directory from
  an Axum handler fails to compile with `FnOnce is not general enough` in its
  buffered iterator future. The server currently drives that shared service on
  a blocking-pool thread through the current Tokio runtime. No discovery logic
  was copied; the media owner should expose a Send future so the adapter can go.

## Requested changes

- Orchestrator/C2 owner: reconcile the replay against the accepted decisions
  above. Add narrowly scoped transformations for actual frozen DTO shapes,
  UUIDs, Q35/Q40, recurrence metadata, Q10 totals and decision 17. Preserve strict
  event order and payload checks outside the approved alternatives. Update the
  contract unit test that currently asserts pending routes/dependencies exist;
  removing all pending entries necessarily invalidates that old assertion.
- Pipeline/spec owner: resolve the progress/history/native-error and omitted
  sort-direction differences before allowing them; the server must continue
  delegating to the single request service.
- Media owner: make the directory-discovery future Send.
- Retain the additional workspace-version `tokio-util` server dependency: the
  existing JobRunner API requires CancellationToken; it also connects graceful
  shutdown to the listener and streams. No new dependency version is needed.

## Tests

- `./ci.sh --quick -p lingarr-server`: PASS (formatting, all-target Clippy with
  warnings denied, 39 tests). Every new database-backed HTTP scenario iterates
  `test_databases()` and ran against SQLite and PostgreSQL using ci.sh's configured
  PostgreSQL URL. Tests use real listeners/reqwest and wiremock provider/image
  upstreams. The replay additionally uses fake Radarr/Sonarr full-sync endpoints.
- Coverage includes auth on every new method/path (onboarding and normal auth),
  media graphs/search/counts/cascades, validation/error shapes, request lifecycle
  guards/dedup/aliases/order, fixed content/bulk/models failures, primary/explicit
  model selection, schedule operations, Test/non-Download webhooks, image ranges,
  statistics and reset. Existing settings/reactions/SSE/auth tests still pass.
- End-to-end coverage uses the actual LocalAI HTTP provider and persistent queue,
  observes RequestProgress/LineTranslated/ActiveTranslations/JobStateUpdated over
  `/api/events`, checks completed detail and the written subtitle, and exercises
  synchronous content/line translation. Startup tests prove the orphan job is
  gone and the recovered request is Pending before any provider call can occur.
  Two delayed provider calls prove MAX_CONCURRENT_JOBS=2, prompt shutdown,
  preservation of resumable InProgress requests and closure of both live streams.
- Every new test cites its governing section/Q ID. `git diff --check`: PASS.
- `./ci.sh --contract`: FAIL — 96 passed, 38 allowed, **0 pending, 44 failed**.
  Final run completed in a fresh real Rust process. Its summary table:

| Fixture | Passed | Allowed | Pending | Failed |
|---|---:|---:|---:|---:|
| 01-onboarding-auth.json | 37 | 7 | 0 | 0 |
| 02-settings.json | 8 | 12 | 0 | 0 |
| 03-mapping-directory.json | 7 | 4 | 0 | 0 |
| 04-integrations-media.json | 22 | 3 | 0 | 9 |
| 05-translation.json | 9 | 7 | 0 | 27 |
| 06-schedule-webhooks.json | 9 | 2 | 0 | 6 |
| 07-system.json | 4 | 3 | 0 | 2 |
| **Total** | **96** | **38** | **0** | **44** |

Failed steps (zero-based; grouped causes are in Spec gaps):

- `04-integrations-media.json`: 6, 7, 8, 9, 10, 11, 12, 27, 33.
- `05-translation.json`: 2, 4, 6, 8, 9, 10, 12, 13, 14, 18, 21, 22, 23, 24, 25, 26, 27, 29, 31, 32, 33, 34, 35, 37, 38, 40, 42.
- `06-schedule-webhooks.json`: 0, 7, 10, 11, 12, 16.
- `07-system.json`: 2, 3.

## Fix: contract reconciliation

Applies 09 decision 18 and Q46 to the replay (`tests/contract/src/replay/reconcile.rs`
holds the pure transformations; `policy.rs` selects them by allowance id and step;
`allow.json` has one cited entry per transformation). Every transformation edits only
the recorded side (the one exception, decision 3/Q30 job ids, rewrites both sides to
the same `<job-id>` token), uses the actual value as evidence, and has a unit test that
accepts the allowed difference and rejects an unrelated one.

### Changes

- **Image ids** (`image-ids`): mapped by (media, cover type) with a map kept across
  steps, so a recorded id must keep meaning the same actual row and two recorded ids
  cannot share one row.
- **Language picker** (`language-picker`, decision 17): shape `[{code,name,targets:[]}]`,
  unique codes, English-name order, 164 entries.
- **Nulls and envelopes** (`null-fields`, `episode-hash`, `error-envelope`,
  `daily-statistic`): missing field ≡ recorded `null` (responses and SSE payloads),
  missing episode `mediaHash` ≡ `""`, 4xx with a ProblemDetails or empty recording
  compares status only and needs a `{message}` JSON body, `DailyStatistic` drops
  `createdAt`/`updatedAt`.
- **Pipeline** (`pipeline`, Q46): extra initial `Pending`/`InProgress` progress=0
  `RequestProgress` (once per request and status), extra `Pending`/`Resumed` history
  entries, `completedAt` on failed requests, any non-empty error text where the
  recording has C# text. Event order and every other payload field stay strict.
- **Job ids** (`job-ids`, decision 3/Q30): `new job id <id>` and `<uuid>` become
  `<job-id>` on both sides.
- **Sorting** (`request-order`, Q5): the recorded `CreatedAt`/`CompletedAt` order is
  reversed (05 steps 15, 17, 18); the recorded page of step 20 is rebuilt from the last
  complete recorded list. `crates/server/src/api/requests.rs` now defaults `ascending`
  to `true` (02, decision 18); its two tests were adjusted. Media lists already used
  `ListQuery`, whose default is `true`.
- **Recurring jobs** (`recurring-jobs`, Q32), **webhooks** (`webhook-test` Q35,
  `webhook-events` Q40: one extra `Processing` and one final `WebhookJob` state),
  **statistics** (`statistics-pairs`, Q10: pair keys compared, counts follow Rust).
- **Q28 extension**: the existing `completed-cancel` allowance now also covers the later
  list views of the request whose cancel step 28 refuses (05 step 40, 06 step 16), only
  for that request id, only Cancelled → Completed and its cancellation error.
- **Media `Send`**: `MediaService::subtitles_in_directory` now drives its four-wide
  window with `FuturesOrdered` over a named `mkv_group` fn instead of a closure in a
  buffered stream; the compile-time test `directory_discovery_futures_are_send` covers
  it and the other public futures. The server's blocking-thread adapter is gone
  (`api/subtitle.rs` awaits the service directly).
- **Pending**: `pending.json` is empty; the unit test now asserts that and exercises the
  pending machinery with a synthetic route and dependency.
- The replay writes its full report to `target/contract-replay.log` as well as stdout
  (captured test output is truncated when the run is long).

### Judgment calls to confirm

- A `message` on a `Pending`/`Resumed` history entry is accepted under Q46 ("records
  `Pending`/`Resumed` history entries"): the recording has those entries without a
  message, the Rust service stores the status name.
- `crates/translation/src/requests.rs:527` still says the HTTP route supplies
  `ascending=false`; that comment is now stale (not my file).

### Summary table (`./ci.sh --contract`)

| Fixture | Passed | Allowed | Pending | Failed |
|---|---:|---:|---:|---:|
| 01-onboarding-auth.json | 37 | 7 | 0 | 0 |
| 02-settings.json | 8 | 12 | 0 | 0 |
| 03-mapping-directory.json | 7 | 4 | 0 | 0 |
| 04-integrations-media.json | 22 | 12 | 0 | 0 |
| 05-translation.json | 7 | 36 | 0 | 0 |
| 06-schedule-webhooks.json | 9 | 8 | 0 | 0 |
| 07-system.json | 4 | 5 | 0 | 0 |
| **Total** | **94** | **84** | **0** | **0** |

`./ci.sh` (full): PASS (format, native and WASM Clippy, all tests, machete, deny, web build).

## Review fixes

Addressed the six findings from `w2-api.review.md` under 09 decision 18:

- **Initial progress (Q46):** extras require the exact `RequestProgress` field set and
  valid field types; each request/status is accepted once, only before its first
  recorded progress event. Rejections cover late, reversed, duplicate, malformed,
  and unrelated-field events.
- **Image identity:** reverse-map collisions now create an unavoidable comparison
  mismatch. Image identities are learned and checked before the raw response match
  shortcut. Tests cover the `[1,2]` to `[2,2]` collision and a later raw match that
  contradicts a previously learned mapping.
- **Webhook events (Q40):** extra `JobStateUpdated` payloads must contain exactly
  `{jobId,state}`, with one `Processing` and one final state. Missing-final and
  unexpected-field cases are rejected.
- **History entries (Q46):** extra `Pending`/`Resumed` rows must use the history DTO
  keys `id,status,message,createdAt` with the required types. Tests reject missing
  fields, wrong types, and unrelated keys.
- **Job ids (decision 3/Q30):** decimal and UUID queue ids normalize to `<job-id>` in
  response fields and `RequestProgress` SSE `jobId`; invalid strings fail comparison.
  Numeric request ids and job-type names remain intact.

Verification: `./ci.sh --contract` passes with 0 pending and 0 failed (94 passed,
84 allowed); `./ci.sh --quick -p lingarr-contract` passes (73 unit tests).

## Fix: untimed content lines (decision 18)

The orchestrator resolved the one remaining difference (05 step 6): `LineTranslated`
from `/api/translate/content` omits `startTime`/`endTime` where the original sent `0`.

- New allowance `untimed-lines` (09 decision 18; 03), step `05-translation.json` 6 only.
  It applies only to `LineTranslated` events of a step whose request path is
  `/api/translate/content`, only to `startTime`/`endTime`, only a recorded `0` against
  a missing field. Tests: `untimed_content_lines_omit_only_recorded_zero_times` (rejects
  non-zero times, an actual time present, other fields, other events, flag off) and
  `untimed_lines_apply_only_to_the_content_step`.
- The stale comment at `crates/translation/src/requests.rs:527` now says an omitted
  `ascending` defaults to true.
- Nothing remains: the final `./ci.sh --contract` is 94 passed, 84 allowed, 0 pending,
  0 failed (the table above), and `./ci.sh` passes.
