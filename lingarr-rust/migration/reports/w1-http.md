# W1 HTTP report

## Status

Complete on `rm/w1-http`. No push performed.

## Implemented

- Added one API module per area under `crates/server/src/api`: auth, settings, mapping, directory, version, request templates, events and logs. The shared API boundary enforces authorization for REST and both streams beneath `BASE_PATH`.
- Added JSON domain-error responses using the domain status codes, plus JSON body/query/path rejection responses. Unknown settings return 400 with `Setting not found`.
- Implemented the authorization check order, conditional onboarding anonymity (Q2), literal boolean handling (Q12), constant-time comparison of decrypted, nonempty API keys, and persistent signed `Lingarr.Auth` cookies. Session signing material is domain-separated SHA-512 of the persisted encryption key. Cookies are HttpOnly, SameSite=Lax, scoped to the base path, Secure for HTTPS (including `X-Forwarded-Proto: https`), and renewed for seven days. Expiry is checked server-side; deleted users cannot continue using a cookie. Handler cookie changes take precedence over sliding renewal.
- Implemented every auth route, validation messages, user listing/edit/deletion, last-user protection, `lastLoginAt`, API-key generation and encrypted storage. Signup and edited passwords use the same PBKDF2-HMAC-SHA256 format (100,000 iterations, random 16-byte salt, 32-byte result); expensive password work runs on blocking workers.
- Implemented settings through `DbSettingsStore`, atomic multiple writes, encrypted reads/writes, cache invalidation, normalized provider settings, and Q37 validation against the complete proposed setting state. Writes and their asynchronous reactions are serialized to protect validation and reaction ordering across concurrent autosaves.
- Implemented each changed-key reaction: integration completion persistence/events, delayed coalesced syncs, recurring automation registration/removal, both sync cron registrations in UTC, movie/episode hash clearing, Q9 primary-provider changes and batch/context interaction. Independent reaction failures are logged without preventing other reaction groups. Unchanged writes produce no reaction or event.
- Published changed settings and derived settings on the existing event bus; secret values are redacted to an empty string.
- Implemented atomic mapping replacement, sorted immediate directory listing with specified error statuses, a 24-hour cached latest-version request with fallback and numeric comparison, and defaults taken directly from `lingarr_providers::templates::default_templates()`.
- Implemented SSE named events with inner JSON payloads, topic filtering, `retry: 5000`, 20-second ping comments (configurable in tests), and connection closure on receiver lag.
- Added the tracing log layer and a buffer bounded to 1,000 entries/24 hours. Log streaming atomically snapshots the last 100 and subscribes to new entries without a gap, preserving raw colour tags and the prescribed fields/exception suffix. Console output translates colour tags to ANSI.
- Wired `Arc<dyn JobQueue>` into `AppState` and real `lingarr_jobs::DbJobQueue` construction in `main`; tests use `FakeJobQueue`.
- Fixed the f4 carry-over: decoded dot segments are normalized before selecting the cached, base-injected index, including literal `/./index.html` and `/%2e/index.html` requests.

## Not implemented

None within this brief. The existing W2 startup recovery hook remains outside this task. Directory-root restrictions remain deferred under the existing Q21 decision.

## Spec gaps

- Rust's orphan rules prohibit implementing Axum's foreign `IntoResponse` trait directly for the foreign `lingarr_core::error::LingarrError` in this crate. A local `ApiError` wrapper implements the required conversion without changing the frozen core crate.
- 03 documents integration-completion `SettingUpdate` events, while this brief additionally requires an event for every changed key. The brief is followed. (Superseded by the review fixes: 03 now says every changed non-secret key, and encrypted keys publish nothing.)
- HTTPS detection accepts the URI scheme or `X-Forwarded-Proto`, supporting the existing HTTP listener behind a TLS reverse proxy.
- **Cross-site request check (for 02 §Authorization model / 08 §Authentication & security mechanics):** cookie-authenticated requests with a state-changing method (anything but GET/HEAD/OPTIONS) get 403 `{message:"Cross-site request rejected"}` when `Sec-Fetch-Site` is `cross-site` or `same-site`, or, when that header is absent, when `Origin` is present and its host[:port] matches neither `Host` nor `X-Forwarded-Host` (`Origin: null` is a mismatch). The check sits after the cookie lookup in the order of checks; a cross-site request that also carries a valid `X-Api-Key` is allowed. Anonymous routes (including the pre-onboarding ones) and API-key requests are exempt. `X-Forwarded-Host` is accepted for the same reverse-proxy reason as `X-Forwarded-Proto`; neither header can be set by a cross-site form.

## Requested changes

- Additional required dependencies beyond the brief's enumerated list are `lingarr-types` and `serde`. Both use existing workspace versions: wire contracts come from `lingarr-types`; generic JSON/query/path extractors need `serde::de::DeserializeOwned`. Please retain these direct dependencies; no new workspace version is needed. The existing dependency documentation already covers serde for all crates.
- Update dependency documentation to include server use of chrono, wiremock and tempfile, and to describe SSE unfolding through `futures::stream` rather than `tokio-stream::BroadcastStream`. The user-authorized `lingarr-jobs` and `lingarr-providers` dependencies use their workspace versions. The reqwest `cookies` feature is enabled only as a server dev-dependency to exercise a real client cookie jar.
- No frozen wire types, core interfaces, database code, workspace manifest or specifications were changed.

## Tests

`./ci.sh --quick -p lingarr-server` passes formatting, Clippy for all targets with warnings denied, and all 26 server tests. The script exports the Postgres URL from `dev/db.compose.yml`; every new API scenario uses `test_databases()` and ran against both SQLite and Postgres.

Coverage includes:

- The authorization matrix, anonymous routes, post-onboarding Q2 restrictions, API keys, tampered/expired cookies, sliding cookies, HTTPS cookie attributes, and cookie acceptance by a reconstructed server state.
- All auth routes, validation messages and PascalCase aliases, failed signup via injected database failure, last-user refusal, duplicates on user edit, missing users, password editing followed by login, and last-login persistence.
- Settings get/multiple get, single/multiple writes, atomic unknown-key rejection, encrypted round trips and redacted events, no-op writes, Q37 validation, every setting reaction, delayed sync coalescing, UTC recurrence, hash clearing, and Q9 behavior.
- SSE named framing, topic filtering, default topics, retry, heartbeat, authorization and deterministic closure after subscriber lag.
- Log replay of exactly the last 100, live delivery, raw colour tags, exception messages, entry shape and both retention limits.
- Mapping replace-all and enum inputs, temporary-directory listing and 404 messages, provider defaults, version User-Agent/cache/new-version comparison/development versions/failure fallback.
- Actual unnormalized HTTP request targets for the cached-index regression (raw TCP is used because reqwest normalizes dot segments before transmission).

Each new test cites its governing specification. `git diff --check` also passes.

## Review fixes

Fixes for `migration/reports/w1-http.review.md`, following the decisions in `migration/briefs/w1-http-fix.md`. `./ci.sh --quick -p lingarr-server` passes (fmt, Clippy, 28 tests) with the Postgres URL exported by `ci.sh`.

- **[should-fix] Directory listing and symlinks** (`api/directory.rs`): entries are classified with `tokio::fs::metadata(entry.path())`, which follows symlinks, so a symlinked directory is listed. Entries whose metadata can't be read (dangling links, permission errors) are skipped. Only failing to open or read the requested directory itself gives the 02 404/403. Test: a unix-only symlink to a directory is listed and a dangling link is skipped (`mappings_directory_templates_version`).
- **[should-fix] `SettingUpdate` per key** (`api/settings.rs`): per-key events stay, including derived writes. Encrypted keys (`is_encrypted_key`) and every key written through `/encrypted` publish nothing, which matches the amended 03 row. The old `""` redaction is removed. Tests: an `/encrypted` write produces no event; no event is published for an encrypted key, even `radarr_api_key` written through `multiple/set`; the derived `ai_context_prompt_enabled:"false"` and `radarr_settings_completed:"true"` events are published.
- **[nit] Empty-group guard** (`api/settings.rs`): a new `complete()` helper reads the group's keys from the DB, decrypting the encrypted ones. A group runs only when all of its keys are non-empty. This applies to Radarr/Sonarr, automation, `source_languages`, schedules and `service_type`. For `use_batch_translation`, the existing `== "true"` check already implies non-empty. Tests: `source_languages=""` leaves `media_hash` set; `movie_schedule=""` leaves both recurring crons unchanged, and no reaction error occurs.
- **[nit] `formattedSource`** (`logs.rs`): `formatted_source()` splits on `:` and `.` and keeps the last segment (`lingarr_server::api::settings` → `settings`). Unit test `formatted_source_takes_last_segment`.
- **[nit] Username timing** (`api/auth.rs`): when the user is missing, login verifies against `DUMMY_HASH`, a well-formed 16-byte-salt / 32-byte-hash constant. This runs the same 100 000-iteration PBKDF2 before the 401. Test `dummy_hash_runs_pbkdf2` checks the format, so `verify` can't return early, and checks that it never matches.
- **[nit] Cross-site POSTs** (`api/auth.rs`): implemented as decided; details are under Spec gaps. Tests in `authorization_and_all_auth_routes`: `Sec-Fetch-Site` cross-site/same-site → 403 with the message; foreign `Origin` and `Origin: null` → 403; same-origin, `none`, matching `Origin`, `Origin` matching `X-Forwarded-Host`, and no headers → 200; `Sec-Fetch-Site: cross-site` beats a matching `Origin`; cross-site GET → 200; cross-site logout → 403 and the session survives; a cross-site API-key POST → 200; the cross-site pre-onboarding anonymous `apikey/generate` → 200.
- **[nit] DEPENDENCIES.md**: done by the orchestrator on the base; nothing changed here.
