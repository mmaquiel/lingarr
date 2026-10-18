# f2-core: domain core crate (settings keys, errors, shared traits, fakes)

Agent kind: claude      Crate you own: `crates/core` (package `lingarr-core`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/f2-core`) with conventional-commit messages. Don't push.

This crate is the contract every Wave 1 agent builds against, in parallel. Its traits must be complete enough that each crate can be written and tested against fakes without seeing the others. After Gate 0 it is frozen: get the shapes right, keep them small, and document every item with the spec section it serves.

## Read first
- `docs/specs/README.md`, `docs/specs/10-execution-plan.md` §2–§3 (crate map, dependency rules)
- `docs/specs/04-background-jobs.md` (whole), `docs/specs/05-domain-logic.md` §2, §5–§8, `docs/specs/06-ai-providers.md` §Common abstraction, `docs/specs/07-data-model.md` §Settings catalogue and §Behaviours, `docs/specs/08-runtime-config.md` §Environment, `docs/specs/09-quirks-and-open-decisions.md` §Decision log and §Resolution of the quirks
- `crates/types` (already merged; use its enums and payloads, don’t duplicate them)
- Reference only: `../Lingarr.Core/Configuration/SettingKeys.cs`, `../Lingarr.Server/Interfaces/**`

## Implement

1. **`settings`**
   - A constant for every key in 07 §Settings catalogue (no dropped keys), grouped like 07, plus `ENCRYPTED_KEYS`.
   - `DEFAULTS: &[(&str, &str)]`: the seed value of every key, exactly as 07 (incl. `service_type = ["openai"]`, the long default prompts with real newlines). `crates/db` seeds from this.
   - Typed parsing helpers used everywhere: `parse_bool` (`== "true"`, 09 Q12), `parse_i64_or(default)`, `parse_languages` (JSON `[{name,code}]` → codes), `parse_service_types` (09 decision 9 rules: blank/`[]`/malformed → default; bare string → one-element list; removed provider ids dropped with a warning; empty after dropping → default; valid ids are the five in 06), and `ProviderId` (enum of the five providers with their wire ids).
   - `SettingsStore` trait: `get`, `get_many`, `set`, `set_many` (all-or-nothing, error on unknown key), `get_decrypted`, `get_many_decrypted`, `set_encrypted`. Writes report which keys changed so reactions can run (04 §Setting reactions); define a `SettingChanged { key }` notification type and how a listener subscribes (e.g. the store returns changed keys and the caller publishes them on the event bus — pick one and document it).
2. **`error`**: one `LingarrError` (thiserror) covering the cases in 02/05/06: not found, invalid input, unknown setting, unauthorized, forbidden/onboarding-required, conflict, configuration missing (provider not configured, 06), translation failure (with optional source), integration HTTP failure (status + body), database, I/O, cancelled, internal. Plus `pub type Result<T> = std::result::Result<T, LingarrError>`. Map to HTTP status in a method (`status_code() -> u16`) so the server crate stays thin.
3. **`events`**: `EventBus`: a cloneable handle over a `tokio::sync::broadcast` channel of `lingarr_types::events::Event`, with `publish` and `subscribe`, plus topic filtering helpers for `?topics=` (03).
4. **`languages`**: the `LanguageCatalog` trait (05 §8 incl. “Implementation with ICU4X”): `is_valid`, `normalize`, `english_name`, `best_match(requested, candidates) -> Option<LanguageMatch { code, tier }>`, `is_legacy_alias`, `supported_languages() -> Vec<LanguageInfo>`. And `FakeLanguageCatalog` with a small built-in table (`en`, `eng`, `nl`, `de`, `ger`, `deu`, `fr`, `es`, `es-419`, `pt`, `pt-BR`, `zh`, `zh-Hant`, `zh-TW`, `zh-CN`, `it`, `ja`, `hi`), good enough for other crates’ tests.
5. **`translation`**: `TranslationService` and `BatchTranslationService` traits exactly covering 06 §Common abstraction: provider id, `model_name`, `translate(TranslateRequest { text, source, target, context_before, context_after, translated_before }, &CancellationToken)`, `language_pair(src, tgt) -> Option<LanguagePair { source, target, tier }>`, `models() -> ModelsResponse`, `as_batch() -> Option<&dyn BatchTranslationService>`; batch: `translate_batch(&[BatchItem { position, line }], src, tgt, &CancellationToken) -> Map<position, String>`. Must be object-safe (`Arc<dyn TranslationService>`): use boxed futures (`futures::future::BoxFuture`), not `async-trait`. A `TranslationServiceFactory` trait: `create(ProviderId) -> Arc<dyn TranslationService>` (06: one instance per job). Fakes: `FakeTranslationService` (configurable: echo with prefix, fail N times, delay, batch support on/off).
6. **`jobs`**: the job-queue contract from 04 §Execution model and 07 §Job tables: `JobId`, `QueueName` (with the priority order), `JobRequest { job_type, queue, args: serde_json::Value, run_at, max_attempts, lock: Option<LockSpec { name, timeout }> }`, `JobQueue` trait (enqueue, enqueue_at, cancel, recurring add/update/remove/trigger/list, state lookup), `JobContext` (job id, job type, cancellation token, attempt) and `JobHandler` trait (`job_type()`, `run(ctx, args)`), plus `JobStateReporter` (publishes `JobStateUpdated` once at start and exactly once at the end, 09 Q40). Fake: `FakeJobQueue` that records calls.
7. **`arr`**: the traits other crates use from the Radarr/Sonarr integration: `MediaSync` (`get_or_sync_movie(radarr_id) -> Option<i32>`, `get_or_sync_episode(sonarr_id) -> Option<i32>`, `sync_movies`, `sync_shows`, 05 §2) and a fake.
8. **`hash`**: the media hash function from 05 §5 step 4 (pure; SHA-256 + base64). Add `sha2` and `base64` to this crate.

Dependencies for this crate (workspace versions only): `lingarr-types`, `serde`, `serde_json`, `chrono`, `thiserror`, `tracing`, `tokio` (sync), `tokio-util`, `futures`, `sha2`, `base64`. Nothing else.

## Quirks
- Q12: `parse_bool` is `== "true"` for every boolean.
- Q40: `JobStateReporter` guarantees one final state per run.
- Q41 / decision 9: `parse_service_types` rules above.

## Tests required
- `parse_service_types` table test (every rule above), `parse_bool`, `DEFAULTS` covers every key constant and has no dropped key, hash function test vector (compute one by hand from the 05 §5 formula and pin it).
- Each fake exercised by a small test, so other agents can trust it.
- Doc comments on every public item, citing the spec section (`/// 06 §Common abstraction`).

## Off limits
- Don’t edit: workspace `Cargo.toml`, `crates/types`, other crates, `docs/`, other `migration/` files.
- No dependencies beyond the list above.

## Done when
- `./ci.sh --quick -p lingarr-core` passes (if `ci.sh` isn’t merged yet: `cargo fmt --check && cargo clippy -p lingarr-core --all-targets -- -D warnings && cargo test -p lingarr-core`).
- Report `migration/reports/f2-core.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
