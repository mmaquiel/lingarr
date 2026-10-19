# W2 automation report

## Status

Complete on `rm/w2-automation`. The required
`./ci.sh --quick -p lingarr-translation` passes, including PostgreSQL. No push.

## Implemented

- `MediaSubtitleProcessor` implements all ten steps of 05 §5 using the core media
  hash and the shared `MediaService`. It reloads rows, normalizes regional codes
  and aliases for comparisons (Q25), preserves caption preference/whole-media
  caption skips, and guards Pending/InProgress/Completed requests by media type,
  id and normalized target. Failed/Cancelled/Interrupted requests allow retries.
- Processor guards, request creation and hash persistence share the request
  service's lifecycle gate. Concurrent automation/webhooks cannot duplicate work,
  and a fast worker cannot have its failure/cancellation hash reset overwritten.
  Enqueue errors clear the hash and retain recoverable Pending requests. Existing
  active path deduplication does not count as initiated work.
- `reset_hashes()` atomically invalidates movie and episode hashes for source
  language setting reactions. File failure and running/Pending cancellation
  resets continue through the pipeline's existing API (Q39).
- All six automation handlers are registered alongside `TranslationJob` through
  one `wire_jobs` call. Catalogue `JobKind` requests provide the required queues,
  retries and locks. Sync handlers wrap the integrations' transactional full
  syncs, log their `SyncSummary`, and propagate errors to persist Failed.
- Automated translation uses strict boolean settings, flips the cycle at run
  start, shares the remaining budget across movie/show phases, and retains
  separate circular movie/episode indexes for the registry's lifetime. It scans
  past skipped/failed candidates, checks all episode inclusion ancestors, honors
  movie/show threshold overrides, and uses actual video mtime before date_added
  (Q11). Multiple targets count as one initiated media item, per the spec.
- Webhook enqueue helpers accept only Download events, validate ids, and persist
  only core `WebhookJobArgs`. Test and other events enqueue nothing (Q35).
  The handler uses get-or-sync for each external id, skips unresolved media,
  processes resolved movies/episodes, and propagates failures for three retries.
- Cleanup deletes only final requests by completed_at, falling back to updated_at
  (Q26), preserving active/recently completed rows and relying on DB cascades for
  lines/history. It calls `delete_finished_older_than(7 days)` and MediaService's
  orphan-cache prune (Q33), logging removal counts.
- Statistics recomputes movie/episode counts and recursively discovered sidecars,
  preserving the original season-path prefix skipping rule. It replaces language
  inventory without erasing translation pairs (Q10). Missing directories are
  logged and scanning continues; partial inventory is committed and the run
  returns Failed once (Q40).
- Startup and changed-setting registration share one recurring policy, with UTC
  enforced by the queue (Q13). Disabled automation removes stale persistent
  registration. Reaction groups run once per change list and retain the existing
  non-empty group guards (Q34).
- Handlers return their outcome; JobRunner persists it and alone owns Processing
  and final events. Disabled/empty runs succeed, errors fail, cancellation is
  propagated, and no handler emits a competing final state (Q40).

## Not implemented

None within this brief's scope. Server route/startup integration is W2-api's work;
`crates/server` was intentionally not edited.

## Spec gaps

- Core `WebhookJobArgs` deliberately contains no event type. Event filtering
  therefore belongs before enqueue, in the exposed payload helpers. Raw handler
  arguments must already have passed that boundary; W2-api should not enqueue
  arbitrary webhook payloads directly.
- The database stores media basenames without video extensions. Q11 resolves
  matching video files in the media directory, excluding subtitle sidecars. If
  several matching video containers exist, their newest mtime is used; without
  a video file, date_added is the fallback. This avoids fresh subtitle files
  postponing an otherwise eligible movie/episode.
- The original sync jobs swallowed exceptions after publishing Failed. These
  wrappers return errors instead, so JobRunner persists Failed and emits the
  single correct final state. Catalogue sync retries remain zero.
- Startup removes disabled automation registrations rather than preserving the
  original stale-registration bug, consistent with “only while enabled”.

## Requested changes

No frozen-crate, workspace-manifest or additional dependency changes are needed.
The only added dependency is the permitted workspace `lingarr-integrations`;
Cargo.lock records that dependency edge.

Minimal pipeline integration: `create_locked` changed from private to
`pub(crate)` so the processor can keep duplicate checks, creation and hash
persistence under the existing gate without acquiring it recursively. Its
implementation and public request API are unchanged. The crate root exposes the
new modules/wiring and the existing test module includes the new test file.

W2-api should replace the two recurring-registration blocks in
`crates/server/src/api/settings.rs` with one call to
`automation::recurring::recurring_settings_changed(settings, queue, changes)`.
Keep its credential completion/delayed sync, event publication, service/batch
reactions and settings-write serialization. Those already implement Q9/Q34;
`JobKind::request()` already coalesces delayed syncs. Its source-language reset
block may delegate to `MediaSubtitleProcessor::reset_hashes()` to share the
lifecycle gate. No server code was changed here.

## Tests

- `./ci.sh --quick -p lingarr-translation`: PASS, including selected-package
  formatting, all-target Clippy with `-D warnings`, and 63 tests.
- All 61 database-backed tests use `test_databases()` and exercised both SQLite
  and PostgreSQL (the CI script's PostgreSQL connection on port 55432). Two tests
  are independent of a database: pipeline validation and webhook filtering.
- Added 22 tests. Table-driven ports identify all 19 relevant C# originals in
  comments: all caption, language, format and duplicate processor cases, plus
  `ProcessMovies_ScansPastInitialWindowWhenEarlyItemsTooNew`.
- Coverage includes every processor step, exact core hash persistence, unchanged
  hashes, regional/alias comparison, all request statuses, type isolation,
  partial targets and hash resets; disabled
  automation, bad/zero budgets, cycle alternation, budget sharing, persistent
  movie/episode rotation, file mtime/date fallback and threshold/include guards.
- Fake syncs/providers cover wrapper and processor behavior. A real ArrMediaSync
  with a mock HTTP server proves a webhook imports a previously absent movie.
  A real DbJobQueue/JobRunner test proves four webhook attempts and one final
  state per attempt. Another uses two workers for the complete automation/file
  translation path: first provider failure clears the hash; the next automation
  run creates a new request, writes output and records statistics successfully.
- Cleanup checks active protection, old/recent completion and updated-at fallback,
  child cascades, final job retention and live/orphan cache files. Statistics
  tests cover sidecars, nested season skipping, pair preservation and partial
  failure. Recurring tests use the real queue to check UTC/on/off/stale removal,
  and the fake to check change-list deduplication and non-empty guards.
- `git diff --check`: PASS.

## API for W2-api

Construct one `TranslationRequestService` as described in W2-pipeline's report.
Share its `Arc<DbJobQueue>` with JobRunner. Construct one `Arc<ArrMediaSync>`;
use a clone as `PipelineDependencies.media_sync` and another for full-sync wiring:

```rust
let automation = lingarr_translation::wire_jobs(
    requests.clone(), queue.clone(), arr_sync.clone(), &registry,
);
```

The registry owns shared automation state; do not recreate it for individual runs.
`LibrarySync` is the fakeable full-sync summary seam implemented by ArrMediaSync.
Individual handler types are under `lingarr_translation::automation`, with
`WebhookJob` under `lingarr_translation::webhooks`.

Before starting workers/accepting translation traffic:

1. `automation::recurring::register_recurring(settings.as_ref(), queue.as_ref()).await`
   logs each registration failure and returns a `Vec<RecurringFailure>` summary;
   it does not return an error that can stop startup recovery.
2. `queue.delete_orphaned_processing().await?`
3. `requests.recover().await?`
4. Start JobRunner using this queue, registry and the application's EventBus.

On actual settings changes, call `recurring_settings_changed` once with the
committed `SettingChanged` list. It handles only recurring groups; the server
keeps its other reactions. `MediaSubtitleProcessor::new(requests.clone())`
provides `process(local_id, MediaType::Movie|Episode, &cancel)` and `reset_hashes()`.

Webhook routes should answer Test with HTTP 200 immediately, then use
`WebhookJob::enqueue_radarr(queue, &RadarrWebhookPayload)` or
`enqueue_sonarr(queue, &SonarrWebhookPayload)`. These return `Option<JobId>`:
None means ignored event; Some means a Download job was queued. Validation
errors are InvalidInput/400. Preserve the route's specified success message.
Use `JobKind::request()` for all other on-demand catalogue enqueue operations.
Do not publish extra job-state events from routes or handlers.

## Review fixes

- Recurring reconciliation now attempts every job independently, logs failures
  with job name and reason, and returns a failure summary. Startup uses defaults
  for missing or empty stored cron values. Setting reactions isolate movie,
  show and automation registrations; a bad movie cron does not block the show
  or automation registration. Added database-backed regression coverage.
- Replaced unwraps on seeded default and fixed cron constants with `expect`
  messages.
- Removed the language-less output-file guard because 05 §5 does not specify it;
  dropped its dedicated processor test and the related Q37 spec-gap claim.
- Sonarr enqueue now logs and skips invalid episode ids individually, returning
  400 only when series validation fails or no valid episode id remains. Added
  coverage for `[{id:5},{id:0}]`.
