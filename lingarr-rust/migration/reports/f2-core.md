# f2-core report

## Status
done. `./ci.sh --quick -p lingarr-core` passes (fmt, clippy `-D warnings`, 40 tests). `#![deny(missing_docs)]` enforces a doc comment on every public item; each cites its spec section.

## Implemented
- **`settings`**: a constant for each of the 70 keys in 07 §Settings catalogue, grouped like 07. Also `ENCRYPTED_KEYS` (8), `DEFAULTS` (the seeds from 07, incl. `service_type = ["openai"]` and both long prompts with real newlines) and the helpers `default_value`, `is_known_key`, `is_encrypted_key`.
  - Parsing: `parse_bool` (`== "true"`), `parse_i64_or`, `parse_languages`, `parse_service_types` (decision 9 rules), plus `service_types_json` and `normalize_service_type` for startup/env normalisation (04 §Startup 2a/2b).
  - `ProviderId`: the five wire ids, with `supports_batch`, `accepts_any_language`, `FromStr` (unknown → `InvalidInput`/400) and serde.
  - `SettingsStore` trait (object-safe, `BoxFuture`): `get`, `get_many`, `set`, `set_many` (all-or-nothing; an unknown key gives `UnknownSetting`), `get_decrypted`, `get_many_decrypted`, `set_encrypted`, plus default `get_bool` and `get_i64_or`. `SettingChanged { key, previous }`.
  - Fake: `InMemorySettingsStore`, seeded from `DEFAULTS`. Its "encryption" is a visible `fake-enc:` prefix.
- **`error`**: `LingarrError` (thiserror) with the variants NotFound, InvalidInput, UnknownSetting, Unauthorized, OnboardingRequired, Forbidden, Conflict, ConfigurationMissing, Translation{message, source}, Http{status, body}, Database(source), Io, Cancelled and Internal.
  - `status_code()`: 404 / 400 / 400 / 401 / 403 / 403 / 409 / 400 / 500 / 502 / 500 / 500 / 500 / 500.
  - `Result<T>`, plus the constructors `translation`, `translation_with` and `database`.
- **`events`**: `EventBus` (a cloneable handle over `broadcast::Sender<Event>`, with `publish` and `subscribe`; the default capacity is 1024). `TopicFilter::parse(?topics=)` with `matches(&Event)`, and `topic_from_str`.
- **`languages`**: the `LanguageCatalog` trait (`is_valid`, `normalize`, `english_name`, `best_match → LanguageMatch{code, tier}`, `is_legacy_alias`, `supported_languages`), `LEGACY_ALIASES` and `tier_rank`.
  - `FakeLanguageCatalog`: the 18-code table from the brief. It follows the 05 §8 tier rules (zh-TW vs zh-Hant gives ScriptEquivalent, pt-BR vs pt gives NeutralEquivalent, eng vs en gives AliasEquivalent).
- **`translation`**: `TranslateRequest`, `LanguagePair`, `BatchItem`, and the `TranslationService` trait (`provider`, `model_name`, `translate`, `language_pair`, `models`, `as_batch`).
  - `BatchTranslationService::translate_batch → BTreeMap<i32, String>`.
  - `TranslationServiceFactory` (`create`, plus a default `create_chain`).
  - Fakes: `FakeTranslationService` (echo with a prefix, fail N times, a delay that cancellation interrupts, batch on/off, per-language unsupported, records calls) and `FakeTranslationServiceFactory`.
- **`jobs`**: `JobId`, `QueueName` (declared in priority order, with `PRIORITY` and `priority()`), `LockSpec`, and `JobRequest` with builders.
  - `JobKind`: the 04 catalogue (name, queue, retries, lock timeout, fixed cron, `request()`).
  - Argument types: `TranslationJobArgs {requestId}` and `WebhookJobArgs` (tagged radarr/sonarr).
  - Recurring jobs: `RecurringJobSpec` and `RecurringJobInfo`, whose `to_status()` builds the 02 `RecurringJobStatus` and fixes Q32.
  - `JobRecordState` (the 07 ordinals, plus `to_api` for Scheduled).
  - `JobQueue` trait: enqueue, enqueue_at (default), cancel, add_or_update_recurring, remove_recurring, trigger_recurring, list_recurring, job_state.
  - `JobContext`, the `JobHandler` trait, and `JobStateReporter`.
  - Fake: `FakeJobQueue`, which records calls (`FakeJobCall`) and tracks states.
- **`arr`**: the `MediaSync` trait and `FakeMediaSync`.
- **`hash`**: `media_hash_input` and `media_hash` (05 §5 step 4).

## Design decisions (please confirm at Gate 0)
1. **How setting changes reach listeners:** the store's write methods *return* the keys whose value changed. The caller (the server's settings service) then runs the 04 reactions, fire-and-forget. The changes don't go on the `EventBus`: it carries only the 03 SSE `Event` enum, which has no variant for this.
2. **What counts as "changed":** a key is changed only when the new value differs from the stored one. Encrypted keys are compared in plaintext; the db crate must decrypt to compare, because nonces are random. Effects:
   - Q34 (duplicate reactions) is fixed for unchanged autosaves.
   - Saving identical Radarr/Sonarr settings no longer schedules a sync.
   - `SettingChanged.previous` lets the `service_type` reaction see whether the primary changed (Q9).
3. **Job state reporting (Q40):** `JobStateReporter` lives in `JobContext`. The runner calls `start()` before `run` and `finish_with(&result)` after it. A handler may call `finish(state)` earlier, for example `StatisticsJob` reporting Failed but continuing; the runner's call then does nothing. Every job reports, including `WebhookJob` (Q40 fix).
4. **`max_attempts` means catalogue retries + 1.** `WebhookJob` gets 4, every other job 1.
5. **`MediaSync::get_or_sync_*` returns `Option<i32>`, not `Result`.** As in the brief and 05 §2, errors become `None` and are logged by the implementation.
6. **`?topics=` parsing:** unknown topic names are ignored. If the value names only unknown topics, the client gets no events, only heartbeats. A blank or absent value means all topics.
7. **`ConfigurationMissing` maps to 400 by default.** Routes with a fixed failure status in 02 (`/translate/content`, `/bulk` and `/models` use 500) override it in the server. `Http` (an upstream non-2xx) maps to 502, and `Cancelled` to 500.
8. **Fakes are always compiled** (no feature flag), so other crates can use them from dev-dependencies without editing their `Cargo.toml` features.
9. **Hash sorting is ordinal.** The original used .NET's culture-sensitive `OrderBy`, so hashes can differ from the original's for non-ASCII paths. That doesn't matter because the original databases aren't imported (decision 12). Source and target codes are de-duplicated, because the original used sets.

## Not implemented
- None of the core contracts requested by the briefs remain unimplemented. Q30 now uses a caller-chosen id: persist the request as Pending with that job id before enqueueing. Startup recovery handles a crash before enqueue by creating a fresh job (04 §Startup sequence step 3). The persistent queue, database writes and startup recovery implementation remain owned by their downstream crates.

## Spec gaps
- 07 seeds `subtitle_validation_maxfilesizebytes = 1048576` (1 MiB), while 05 §7.5 gives a 2 MiB *parse fallback*. Implemented: seed 1 MiB, as in 07. The fallback belongs to the validator.
- 06 says `model_name()` is synchronous. Providers initialise lazily from settings, so it is async (`BoxFuture<Result<Option<String>>>`).
- 04/05 don't say whether bare-string `service_type` values are trimmed or matched case-insensitively. Implemented: trimmed, exact match (`OpenAI` is dropped as unknown).

## Requested changes
- **`lingarr-types`:** the orchestrator accepted deriving `PartialOrd, Ord` on `MatchTier` separately (05 §7.6). This fix leaves `crates/types` unchanged and keeps `languages::tier_rank`.
- **Workspace lockfile (orchestrator-owned):** adding the expressly allowed `uuid.workspace = true` to core causes Cargo to resolve `uuid 1.28.0`, `getrandom 0.4.3` and `r-efi 6.0.0` and add core's `uuid` dependency to `Cargo.lock`. CI passed with that generated lockfile. The fix brief permits changes only in `crates/core` and the reports, so the generated lockfile changes were discarded; the orchestrator must regenerate and commit the workspace lockfile when integrating. No workspace manifest or dependency-policy file was changed.

## Tests (40, all passing)
- **settings:**
  - `DEFAULTS` equals the key constants and an independently typed list of the 07 catalogue (70 keys, no duplicates).
  - None of the 11 dropped keys is present.
  - Key seed values, including the real newlines in the context prompt.
  - `parse_bool`, `parse_i64_or`, `parse_languages`.
  - A 20-row `parse_service_types` table covering blank, `[]`, malformed JSON, non-string entries, a bare string, valid arrays, removed ids, unknown ids, and empty after dropping.
  - `normalize_service_type`, `ProviderId`.
  - `InMemorySettingsStore`: unknown key, all-or-nothing `set_many`, change detection, encrypted round-trip, undecryptable value reads as empty.
- **error:** status mapping, and the source chain is kept.
- **events:** fan-out, a lagging subscriber gets `Lagged`, topic filter parsing.
- **languages:** validity and normalisation incl. `ger` and `_`, names, legacy aliases, all four match tiers incl. "lowest wins, stop at Exact", picker list.
- **translation:** fake echo, failures, model, unsupported language, cancellation during a delay, batch on/off and its result map, factory and chain.
- **jobs:** queue priority, catalogue, args JSON, record-state ordinals and Scheduled, reporter sends Processing once and exactly one final state (incl. finish without start and Cancelled), the fake queue (enqueue / enqueue_at / cancel / recurring / trigger / list / status), `to_status` currentState rules.
- **arr:** fake lookups and recorded calls.
- **hash:**
  - The input string is pinned by hand from the 05 formula: `/m/Movie.en.srt|/m/Movie.nl.srt|en|de,fr|false`, which tests sorting and de-duplication.
  - SHA-256 and base64 are pinned with published vectors (FIPS 180-2 "abc" gives `ungWv48B…FAa0=`, and the empty string gives `47DEQpj8…hSuFU=`).
  - Hashing is order-independent.
  - No external tool was available to hash the full media input string independently.

## Review fixes
1. **Finding 1 — Q30, persistence before a job is runnable:** added `JobId::new()` (random UUID v4 via the allowed workspace `uuid` dependency), `JobRequest.id` and `.with_id(id)`. The queue contract and `TranslationJobArgs` document saving Pending and the chosen job id before enqueue, with no status write afterward. The fake respects supplied ids and rejects accidental id reuse instead of overwriting. Regression coverage models a worker updating a persisted request before enqueue returns, a crash after enqueue, and a crash between persistence and enqueue followed by recovery with a fresh id.
2. **Finding 2 — Q34, sync coalescing:** added `JobRequest.unique_key` and `.unique(key)`. Enqueue and delayed enqueue atomically return the existing Enqueued/Scheduled job without modifying its time or arguments; Processing and final jobs do not coalesce. Uniqueness keys apply across queue names/types. `JobKind::request()` sets the type-name key for `SyncMovieJob` and `SyncShowJob`, the syncs scheduled by Radarr/Sonarr setting reactions. The fake serialises lookup and insertion under its queue mutex. Tests cover supplied ids, both enqueue methods, unchanged time/args, all non-coalescing states, independent movie/show keys, unkeyed jobs, custom keys and 16 concurrent autosaves.
3. **Finding 3 — recovery access:** added object-safe `list_jobs(JobFilter) -> Result<Vec<JobSummary>>` and `delete_orphaned_processing() -> Result<u64>` as boxed futures. The filter accepts stored states, an optional exact job type and a limit; results sort by id before limiting, empty states mean all, and zero limit means none. Scheduled jobs match stored Enqueued. The summary exposes id, type, queue, stored state and run time. The fake tracks live records separately from call history, lists, filters and limits them, and deletes every Processing record while preserving other jobs and recurring registrations. Tests exercise ad hoc sync/webhook orphans, all filters, repeated cleanup, state lookup after deletion and history preservation. Recovery must run before workers claim jobs (04 §Startup step 3; one process owns the queue).
4. **Finding 4 — reporter race:** replaced independent atomic flags with a shared `std::sync::Mutex` guarding Idle → Started → Finished and event publication together. Start only publishes from Idle; finish publishes exactly once, including when it precedes start, and later starts are no-ops. Existing finish-without-start behaviour (Processing followed by one final state) is preserved. A 10,000-run concurrent-clone regression races start against two competing finishes and asserts exact event ordering and one winner for every run, without relying on scheduler timing.
5. **Finding 5 — fake factory isolation:** explicitly registered services remain shared for inspection; unregistered providers receive a new default fake on every `create()`. Tests check distinct default instances for all four unregistered providers, that defaults are not cached, and that a registered override shares identity, call history and failure state.

Validation: `./ci.sh --quick -p lingarr-core` passes formatting, Clippy with `-D warnings`, all 40 unit tests and doc tests. All added public items cite their spec sections. No unresolved implementation decision blocks the core fixes; the workspace lockfile follow-up is recorded under Requested changes because it is outside the permitted file scope. The uncommitted fix brief is excluded from the commit.
