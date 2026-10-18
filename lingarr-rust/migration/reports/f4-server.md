# f4-server report

## Status

Complete and wired to the merged f3-db implementation after rebasing onto `rust-migration`. The Cargo.lock conflict was resolved with the base version, then Cargo regenerated the server dependency entries. The executable boots against SQLite, answers health, and shuts down gracefully. No push performed.

## Implemented

- `config`: injected environment lookup; listen address and strict ASPNETCORE alias; trimmed literal base prefix; positive worker count; SQLite path resolution; PostgreSQL connection parts with percent-encoded credentials/database; explicit MySQL rejection naming 09 decision 15; case-preserved encryption directory, subtitle cache, web root and version. Dropped Hangfire path logged at debug.
- `startup/overrides`: complete 08 mapping as data, injected file reader and pure write plan, file precedence/CR-LF trimming, warnings for unreadable files, empty-value skipping, existing-key checks, core provider normalization, and encrypted writes through the real `SettingsStore::set_encrypted` contract.
- `startup`: real `lingarr_db::{DbConfig, connect, migrate, DbSettingsStore, Encryptor}` composition → stored provider normalization → overrides → integration completion checks using decrypted API keys. Migration failures abort with an explicit fatal log. Encryption key loading/creation runs on a blocking worker. Documented `after_serve` no-op with the requested W2 TODO.
- `app`: cheap cloneable state using `Arc`s and core's real `EventBus`/`SettingsStore`; `api_routes()` seam; anonymous JSON health; JSON API 404s for all methods; all route families mounted strictly below BASE_PATH, including the prefix root and trailing slash.
- `web`: tower-http asset serving, startup-cached entry point, base replacement/insertion, `no-cache`, SPA deep-link fallback, explicit and percent-encoded index requests using the patched cache, missing-web-root warning and 404 behavior.
- `main`: console tracing with the required default filters and RUST_LOG override, startup/bind error propagation through anyhow, serving, post-start hook, and graceful SIGINT/SIGTERM shutdown.
- Server dependencies use workspace versions only, including `lingarr-db` and its `testing` dev feature. `sea-orm` names the real connection in application state. Cargo.lock records the newly used server/test dependency graphs. Other crates and specifications were not changed.
- Router tests now use the full real SQLite startup path. Integration coverage verifies migration/defaults, provider normalization, encrypted overrides and integration completion, stable keys and decryption across restart, plus connection/migration failures. Persisted settings startup is also exercised on every engine returned by `lingarr_db::testing::test_databases()`.

## Not implemented

- No outstanding f4 implementation work, database stubs or ignored tests.
- Scheduling and request recovery remain the requested W2 hook. Business routes, authorization and the log-viewer sink are outside this skeleton's scope.

## Spec gaps

- 08 abbreviates the PostgreSQL defaults as `Lingarr.Postgres / 5432 / …` but calls the parts required. Host/port use those explicit defaults; database, username and password must be supplied and nonempty. Legacy hard-coded credentials were not carried over.
- An unreadable `_FILE` is ignored with a warning and the ordinary variable is used, matching the reference startup service. A readable empty file wins and skips the override even when the ordinary variable is nonempty.
- ASPNETCORE_URLS accepts an optional root `/`, but rejects extra paths, multiple URLs, credentials and non-HTTP schemes. Explicit LISTEN_ADDR takes precedence even if the alias is invalid.
- BASE_PATH rejects router pattern characters, whitespace/control characters and query/fragment delimiters so invalid input produces a configuration error instead of a router panic. API isolation uses the `/api` path segment (`/api` and `/api/...`).
- `after_serve` is invoked after binding and spawning the serve task, while the listener is alive, as required by 04 step 3; it is not deferred until process shutdown.

## Requested changes

- All previously requested f3-db integration changes are complete; no decisions are pending.
- Dependency note: added the existing workspace `sea-orm` dependency because `lingarr-db` returns `sea_orm::DatabaseConnection` without re-exporting that type. Naming it is necessary for `AppState`; no workspace manifest or database-crate changes were required.

## Tests

- `./ci.sh --quick -p lingarr-server`: PASS (formatting, Clippy with warnings denied, 20 passing tests, zero ignored). The available-engine test exercises SQLite and PostgreSQL at the CI default `127.0.0.1:55432`, using isolated databases and explicit cleanup.
- Tests cite 01/04/07/08/09 and cover configuration/defaults/invalid inputs, every override mapping, secret encryption, file precedence and failures, normalization/startup ordering, both integration completion rules, health/API isolation, SPA/assets with and without nested prefixes, cache behavior, encoded index paths and missing web assets. Pure settings tests retain core's `InMemorySettingsStore`; router/startup integration tests use real databases.
- `SQLITE_DB_PATH="$PWD/target/dev.db" ENCRYPTION_KEYS="$PWD/target/keys" WEB_ROOT="$PWD/target/none" cargo run -p lingarr-server` plus `curl localhost:9876/api/health`: PASS, HTTP 200 `{"status":"ok"}`. Verified database/key creation and the missing-WEB_ROOT warning. The smoke harness fixes DB_CONNECTION to SQLite and clears inherited listen/base-path overrides to test the brief's defaults.
- SIGTERM and SIGINT executable checks: PASS, each direct binary run returns health 200, logs `Shutdown requested; draining HTTP connections`, closes the listener and exits 0. Restarting against the same database/key also returns health 200. The cargo-run process group was also shut down after its smoke check; no test listener remains running.
- `git diff --check`: PASS.
