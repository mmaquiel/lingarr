# w1-http: auth, settings, first API routes, SSE broadcaster, log stream

Agent kind: codex      Crate you own: `crates/server` (package `lingarr-server`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-http`) with conventional-commit messages. Don't push.

The server skeleton (f4-server) is merged: config, startup, `AppState`, `api_routes()`, static SPA. Build on it, keep its structure, and add one module per API area under `src/api/` so W2-api can add the remaining areas the same way.

## Read first
- `docs/specs/02-http-api.md`: intro, §Authorization model, §Auth, §Settings, §Mapping, §Directory, §Events, §Logs, §Request templates, §Version
- `docs/specs/03-realtime.md` (whole)
- `docs/specs/04-background-jobs.md` §Setting reactions
- `docs/specs/08-runtime-config.md` §Authentication & security mechanics, §Logging
- `docs/specs/09-quirks-and-open-decisions.md` Q1, Q2, Q3, Q9, Q12, Q13, Q23, Q34, Q37, Q44
- `crates/types` (all request/response payloads; don't define new wire types locally — ask in the report if one is missing), `crates/core` (`settings`, `events::{EventBus, TopicFilter}`, `jobs::{JobQueue, JobKind}`, `error::LingarrError::status_code`), `crates/db` (entities `users`, `path_mappings`, `movies`, `episodes`; `DbSettingsStore`, `Encryptor`)
- `migration/reports/f4-server.md` (what's there)
- Reference: `../Lingarr.Server/Controllers/{Auth,Setting,Mapping,Directory,Version,RequestTemplate,Logs}Controller.cs`, `../Lingarr.Server/Services/{Auth*,Setting*,Version*}`, the auth middleware/handlers

## Implement
1. **Error responses**: `IntoResponse` for `LingarrError` → status from `status_code()` + JSON `{message}` (02 intro).
2. **Auth layer** (02 §Authorization model, order of checks exactly): anonymous routes; onboarding 403 `{message:"Onboarding required", onboardingRequired:true}`; `auth_enabled=="false"` → allow (Q12); session cookie `Lingarr.Auth` (signed with `axum-extra` cookie-signed; key derived from/stored next to the encryption key so sessions survive restarts; HttpOnly, SameSite=Lax, Secure when the request is https, 7-day sliding) or `X-Api-Key` (constant-time compare with `subtle` against the decrypted `api_key`, non-empty); else 401 `{message:"Authentication required", authenticated:false}`. Q2: signup/onboarding/apikey-generate anonymous only before onboarding completes.
3. **Auth routes** (02 §Auth), passwords per 08 (PBKDF2-HMAC-SHA256, 100 000 iterations, 16-byte salt, `b64(salt):b64(hash)`; Q1: user edit uses the same format), API key generation per 08.
4. **Settings routes** (02 §Settings) through `DbSettingsStore`, incl. Q37 validation, then the **setting reactions** (04 §Setting reactions) for each *changed* key, fire-and-forget with errors logged: Radarr/Sonarr completed + `SettingUpdate` event + delayed sync via `JobKind` requests (coalesced, Q34); automation recurring (re)register/remove (UTC, Q13); `source_languages` → clear `media_hash` on all movies and episodes; schedules → re-register both syncs; `service_type` per Q9 decision; `use_batch_translation` → context prompt off. Every changed key also publishes `SettingUpdate {key, value}` (03; encrypted keys: publish without the value or as the spec says — check 03 and follow it).
5. **Mapping, directory, version, request templates** (02). Version: `reqwest` call to the latest-version URL with 24 h cache and fallback; request-template defaults come from `lingarr-providers` once it's merged — until then define the six default strings in `src/api/templates.rs` copied from 06 with a `// TODO(W1-providers): use lingarr_providers templates` marker.
6. **SSE `/api/events`** (03): auth as REST, `?topics=` via `TopicFilter`, framing `event:`/`data:`, `retry: 5000`, `: ping` every 20 s, lagging subscriber → close the stream.
7. **Log stream** (08 §Logging, 02 §Logs): a `tracing` layer feeding an in-memory ring buffer (≤1000 entries, ≤24 h) with the colour tags kept raw; `GET /api/logs/stream` emits the last 100 then new ones (push from the buffer, not 2 s polling, is fine if the observable output is the same).
8. Wire the job queue into `AppState` as `Arc<dyn JobQueue>` (W1-jobs is written in parallel: use `lingarr_core::jobs::FakeJobQueue` in tests, and in `main` construct it behind a small factory function with `// TODO(W1-jobs): DbJobQueue` if `lingarr-jobs` isn't merged on your base).

Dependencies (workspace versions only): what the server already uses, plus `axum-extra`, `subtle`, `pbkdf2`, `sha2`, `hmac`, `rand`, `base64`, `tokio-stream`, `futures`, `reqwest`, `chrono`, `sea-orm`, `lingarr-db`; dev: `lingarr-db` (feature `testing`), `wiremock`, `tempfile`. Ask in the report if something else is unavoidable.

9. **Carry-over from the f4-server review** (`migration/reports/f4-server.review.md`, nit 2): normalise the request path (drop `.` segments, decode `%2e`) before the cached-index check in `src/web.rs`, so `/./index.html` also gets the injected base href and `no-cache`. Add a test.

## Tests required (real listener on port 0 + `reqwest` with a cookie jar; DB on every engine via `test_databases()`)
- Authorization matrix: anonymous/onboarding/disabled/cookie/API key/none for a protected route, the anonymous routes, Q2 after onboarding.
- Every auth route incl. validation messages, last-user delete refusal, Q1 (edit password then log in).
- Settings: get/multiple/set/multiple set atomic/encrypted round trip/unknown key 400/Q37; each reaction (with `FakeJobQueue`); `SettingUpdate` events published.
- SSE: framing, topics filter, heartbeat (configurable interval in tests), auth required.
- Logs stream: last 100 then new entries, entry shape.
- Mapping replace-all, directory listing (temp dir; 404 message), version (wiremock upstream; dev version; fallback on failure), templates defaults.
- Each test cites its spec (`// 02 §Auth`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files.
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-server` passes with Postgres exercised.
- Report `migration/reports/w1-http.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
