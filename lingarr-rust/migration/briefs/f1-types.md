# f1-types: shared API types crate

Agent kind: codex      Crate you own: `crates/types` (package `lingarr-types`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit your work on your current branch (`rm/f1-types`) with conventional-commit messages. Don't push.

## Read first (only these)
- `docs/specs/README.md` §Conventions
- `docs/specs/02-http-api.md` (whole file: every request and response body)
- `docs/specs/03-realtime.md` §Events (SSE event payloads)
- `docs/specs/07-data-model.md` §Tables (enum ordinals and column meanings; the types crate does **not** talk to the DB)
- `docs/specs/09-quirks-and-open-decisions.md` §Decision log and §Resolution of the quirks (rows Q5, Q10, Q22)
- Reference only: `../Lingarr.Server/Models/**`, `../Lingarr.Core/Entities/**`, `../Lingarr.Core/Enum/**`, `../Lingarr.Client/src/ts/**`

## Implement
`lingarr-types` holds every type that crosses the HTTP/SSE boundary. Both the server (native) and the Leptos web app (wasm32) depend on it, so:
- dependencies: only `serde`, `serde_json`, `chrono` (workspace versions, `workspace = true`); no tokio, no I/O, nothing platform-specific;
- must build for `wasm32-unknown-unknown` too (`cargo build -p lingarr-types --target wasm32-unknown-unknown`).

Serialisation rules (README §Conventions): camelCase field names; enums as strings (variant names exactly as in the spec, e.g. `"InProgress"`, `"AliasEquivalent"`); `Option` fields omitted when `None` (`skip_serializing_if`); deserialisation accepts camelCase **and** PascalCase field names where 02 says so (`POST /api/setting/encrypted` accepts `Key`/`Value`), and unknown fields are ignored everywhere (webhook payloads carry many extra fields). Timestamps are `chrono::DateTime<Utc>`, ISO-8601.

Modules (one per area of 02), each with its request and response types:
- `enums`: `TranslationStatus`, `MediaType` (Movie, Show, Season, Episode; also accept the numeric ordinal when deserialising, as 02 §Mapping says), `MatchTier`, `JobState` (Enqueued, Planned, Scheduled, Processing, Succeeded, Failed, Cancelled), `LogLevel`.
- `auth`, `settings` (key/value bodies, the multiple get/set maps), `media` (movie/show/season/episode/image responses, `Subtitle`, include/threshold bodies, include summary), `paging` (`PagedResult<T>`, common list query params), `translate` (file/bulk/line/content bodies, `TranslationJobResponse { jobId }`, `LanguageInfo { code, name, targets }`, `LabelValue`, `ModelsResponse { options, message? }`), `requests` (translation request row, detail incl. events and lines, active translation, the id-only action body per Q22: accept a full object but only `id` is required), `schedule` (`RecurringJobStatus`, `JobStartRequest`), `webhook` (Radarr and Sonarr payloads incl. an optional `eventType`, needed by Q35), `mapping`, `directory`, `statistics` (incl. the new `languagePairs` map, Q10; `DailyStatistic`), `logs` (`LogEntry` as streamed), `templates` (defaults map), `version`, `events` (`RequestProgress`, `LineTranslated`, `ActiveTranslations`, `SettingUpdate`, `JobStateUpdated { jobId, state }`, plus an `Event` enum with the SSE event name for each, and a `Topic` enum for `?topics=`), `error` (`ErrorBody { message }`, `OnboardingRequiredBody`, `AuthRequiredBody`).
- Settings keys are **not** in this crate (they belong to `lingarr-core`).

## Quirks
- Q5 FIX: nothing to do in types (sorting is server logic); just make `ascending` a plain bool.
- Q10 FIX: `Statistics` has `languagePairs` in addition to `subtitlesByLanguage`.
- Q22: action bodies deserialise from a full request object or `{ "id": n }`.

## Interfaces
This crate **is** a frozen interface after Gate 0. Keep it plain data: public structs with public fields, `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]` (+ `Eq`/`Default` where natural). No business logic, no validation beyond what serde does.

## Tests required
- Round-trip tests per module: deserialise a JSON example written from the spec (02/03) and serialise it back; assert camelCase names, string enums, omitted nulls.
- PascalCase acceptance for the encrypted-setting body; numeric `mediaType` acceptance for mappings; unknown fields ignored on webhook payloads.
- Each test cites its spec section in a comment, e.g. `// 02 §Translate POST /file`.

## Off limits
- Don't edit: workspace `Cargo.toml`, `Cargo.lock` is fine to update, other crates, `docs/`, `migration/` (except your report).
- Don't add dependencies beyond `serde`, `serde_json`, `chrono` (via `workspace = true` in `crates/types/Cargo.toml`). If you think you need another, say so in your report.

## Done when
- `cargo fmt --check`, `cargo clippy -p lingarr-types --all-targets -- -D warnings`, `cargo test -p lingarr-types`, and `cargo build -p lingarr-types --target wasm32-unknown-unknown` all pass.
- Report written to `migration/reports/f1-types.md` (format below), committed.

Report format:
```
# f1-types report
Status: done | partial | blocked
Implemented: <modules>
Not implemented / deferred: <items + why>
Spec gaps or contradictions found: <file §, what, what you assumed>
Requested interface/dependency changes: <...>
Tests: <count>
```
