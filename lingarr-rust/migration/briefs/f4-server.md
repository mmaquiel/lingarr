# f4-server: server skeleton (config, startup, health, static SPA serving)

Agent kind: codex      Crate you own: `crates/server` (package `lingarr-server`, binary `lingarr`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/f4-server`) with conventional-commit messages. Don't push.

This is the skeleton the Wave 1 `http` task and the Wave 2 `api` task build on. Keep the structure obvious: `config` (env), `startup` (sequence), `app` (router + state), `web` (static files). No business routes yet besides health.

## Read first
- `docs/specs/08-runtime-config.md` (whole)
- `docs/specs/04-background-jobs.md` §Startup sequence
- `docs/specs/02-http-api.md` intro and §Authorization model (only to leave the right seams; auth is the `http` task)
- `docs/specs/01-frontend-use-cases.md` intro (SPA served under `BASE_PATH`, `index.html` fallback)
- `docs/specs/09-quirks-and-open-decisions.md` §Decision log (3, 5, 9, 15) and Q23
- `crates/core` (merged): `settings` (keys, `parse_service_types`, `SettingsStore`), `error`, `events`
- `crates/db`: being written in parallel by f3-db. Its API is `lingarr_db::{DbConfig, connect, migrate, DbSettingsStore, Encryptor}` (see `migration/briefs/f3-db.md` §Implement 1, 4, 5)
- Reference only: `../Lingarr.Server/Program.cs`, `../Lingarr.Server/Extensions/**`, `../Lingarr.Server/Services/StartupService.cs`

## Implement
1. **Config** (`src/config.rs`): `Config::from_env()` reading every variable in 08 §Environment variables: `LISTEN_ADDR` (with the `ASPNETCORE_URLS` alias rule), `BASE_PATH` (trailing `/` trimmed; empty → none; must start with `/`), `MAX_CONCURRENT_JOBS` (≥1), `DB_CONNECTION` + `DB_*` + `SQLITE_DB_PATH` (relative → `/app/config/<value>`) → a database config (`mysql` → a clear startup error naming 09 decision 15), `ENCRYPTION_KEYS`, `SubtitleCache__RootPath`, `WEB_ROOT`, `VERSION` (default `0.0.0-dev`). Make it testable: parse from an injected `Fn(&str) -> Option<String>` lookup, not `std::env` directly. `DB_HANGFIRE_SQLITE_PATH` is ignored with a debug log.
2. **Env setting overrides** (`src/startup/overrides.rs`): the 08 §Environment → setting overrides table as data; the `<NAME>_FILE` rule (file wins; trailing CR/LF trimmed; unreadable → ignored with a warning); empty → skipped; `SERVICE_TYPE` normalised with `parse_service_types`; encrypted keys written with `set_encrypted` (Q23); only existing keys updated. Pure function producing the list of writes + a function applying them to a `SettingsStore`.
3. **Startup sequence** (`src/startup/mod.rs`), 04 §Startup sequence steps 1–2: connect, migrate (failure aborts with a non-zero exit and a clear log line), normalise `service_type`, apply overrides, set `radarr_settings_completed`/`sonarr_settings_completed` when url and key are both non-empty. Step 3 (schedule initialisation and request recovery) is a documented no-op hook `after_serve(&AppState)` with a `// TODO(W2-api): 04 §Startup sequence step 3` comment.
4. **App state and router** (`src/app.rs`): `AppState` (config, db connection, settings store, event bus; `Clone`, cheap) and `fn router(state) -> axum::Router` with everything nested under `BASE_PATH` when set. Routes now: `GET /api/health` → 200 `{"status":"ok"}` (anonymous, 08 §Deployment); any other `/api/*` → 404 JSON `{"message":"Not found"}`. Leave a clear place (`api_routes()`) where later tasks add routes and the auth layer.
5. **Static SPA** (`src/web.rs`): serve `WEB_ROOT` assets; any non-`/api` GET that doesn't match a file → `index.html` (01 intro). `index.html` is served with its `<base href="…">` replaced by `<base href="{BASE_PATH}/">` (inserted right after `<head>` if the file has none, 01 intro) (read once at startup, kept in memory; `Cache-Control: no-cache` on it). Missing `WEB_ROOT` → warning at startup, non-API routes 404. Requests outside `BASE_PATH` → 404.
6. **Main**: tracing-subscriber console logging with the 08 §Logging default levels (Information; `sqlx`, `sea_orm`, `hyper`, `reqwest`: warn; overridable with `RUST_LOG`), config, startup, bind, serve with graceful shutdown on SIGINT/SIGTERM, then `after_serve`. Errors at the top level use `anyhow`.

If `lingarr_db` isn't merged on your base yet, write the startup code against the API in the f3-db brief behind a small private adapter module (`src/startup/db.rs`) and keep it compiling with a `todo!()`-free stub that returns an error "database layer not available"; say so in your report. The orchestrator will ask you to rebase and wire it once f3-db merges. Don't edit `crates/db`.

Dependencies for this crate (workspace versions only): `lingarr-core`, `lingarr-types`, `lingarr-db`, `tokio`, `axum`, `tower-http`, `serde`, `serde_json`, `tracing`, `tracing-subscriber`, `anyhow`, `thiserror`; dev: `tempfile`, `reqwest` (test the router through a real listener bound to port 0; `tower` is not a workspace dependency). Ask in your report if something else is unavoidable.

## Quirks
- Q23: env overrides for encrypted keys are encrypted on write.
- 08: the original lower-cased `ENCRYPTION_KEYS`; don't.
- Decision 9: `SERVICE_TYPE` follows the removed-provider rule.

## Tests required
- Config: every variable, defaults, `ASPNETCORE_URLS` alias (valid/invalid), `BASE_PATH` trimming, `SQLITE_DB_PATH` relative/absolute, `DB_CONNECTION=mysql` error.
- Overrides: `_FILE` wins, CR/LF trimming, unreadable file ignored, empty skipped, unknown key never created, encrypted keys go through `set_encrypted` (use a fake/in-memory `SettingsStore` in the test module if core doesn't ship one).
- Startup on SQLite (temp file): migrate + defaults + `*_settings_completed` rule (once db is wired; otherwise mark the test `#[ignore = "needs lingarr-db"]`).
- Router: health 200 with and without `BASE_PATH`; unknown `/api/x` 404 JSON; SPA fallback serves `index.html` with the injected base href; asset served as is; path outside `BASE_PATH` 404; missing `WEB_ROOT`.
- Each test cites its spec (`// 08 §Environment variables`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files.
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-server` passes.
- `cargo run -p lingarr-server` with `SQLITE_DB_PATH=$PWD/target/dev.db ENCRYPTION_KEYS=$PWD/target/keys WEB_ROOT=$PWD/target/none` boots and answers `curl localhost:9876/api/health` (once db is wired).
- Report `migration/reports/f4-server.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
