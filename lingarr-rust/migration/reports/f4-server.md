# f4-server report

## Status

Implemented the server skeleton with the brief's permitted database-unavailable adapter. `crates/db/src/lib.rs` is still an empty scaffold on this base; the executable deliberately exits with status 1 and `database layer not available` before binding. No push performed.

## Implemented

- `config`: injected environment lookup; listen address and strict ASPNETCORE alias; trimmed literal base prefix; positive worker count; SQLite path resolution; PostgreSQL connection parts with percent-encoded credentials/database; explicit MySQL rejection naming 09 decision 15; case-preserved encryption directory, subtitle cache, web root and version. Dropped Hangfire path logged at debug.
- `startup/overrides`: complete 08 mapping as data, injected file reader and pure write plan, file precedence/CR-LF trimming, warnings for unreadable files, empty-value skipping, existing-key checks, core provider normalization, and encrypted writes through the real `SettingsStore::set_encrypted` contract.
- `startup`: connection → migration (explicit fatal log on failure) → settings-store initialization → stored provider normalization → overrides → integration completion checks using decrypted API keys. Documented `after_serve` no-op with the requested W2 TODO.
- `app`: cheap cloneable state using `Arc`s and core's real `EventBus`/`SettingsStore`; `api_routes()` seam; anonymous JSON health; JSON API 404s for all methods; all route families mounted strictly below BASE_PATH, including the prefix root and trailing slash.
- `web`: tower-http asset serving, startup-cached entry point, base replacement/insertion, `no-cache`, SPA deep-link fallback, explicit and percent-encoded index requests using the patched cache, missing-web-root warning and 404 behavior.
- `main`: console tracing with the required default filters and RUST_LOG override, startup/bind error propagation through anyhow, serving, post-start hook, and graceful SIGINT/SIGTERM shutdown.
- Server dependencies use workspace versions only. Cargo.lock records the newly used server/test dependency graphs. Other crates and specifications were not changed.

## Not implemented

- Real database connections, migrations/default seeding and `Encryptor`/`DbSettingsStore` construction: waiting for f3-db, isolated in `src/startup/db.rs`. Production never falls back to an in-memory database. The real SQLite startup test is present with `#[ignore = "needs lingarr-db"]`.
- Successful executable health smoke test and live signal-drain verification require the real database adapter. Router tests exercise a real ephemeral TCP listener and graceful shutdown independently.
- Scheduling and request recovery remain the requested W2 hook. Business routes, authorization and the log-viewer sink are outside this skeleton's scope.

## Spec gaps

- 08 abbreviates the PostgreSQL defaults as `Lingarr.Postgres / 5432 / …` but calls the parts required. Host/port use those explicit defaults; database, username and password must be supplied and nonempty. Legacy hard-coded credentials were not carried over.
- An unreadable `_FILE` is ignored with a warning and the ordinary variable is used, matching the reference startup service. A readable empty file wins and skips the override even when the ordinary variable is nonempty.
- ASPNETCORE_URLS accepts an optional root `/`, but rejects extra paths, multiple URLs, credentials and non-HTTP schemes. Explicit LISTEN_ADDR takes precedence even if the alias is invalid.
- BASE_PATH rejects router pattern characters, whitespace/control characters and query/fragment delimiters so invalid input produces a configuration error instead of a router panic. API isolation uses the `/api` path segment (`/api` and `/api/...`).
- `after_serve` is invoked after binding and spawning the serve task, while the listener is alive, as required by 04 step 3; it is not deferred until process shutdown.

## Requested changes

- Once f3-db merges, replace the private adapter with `lingarr_db::{DbConfig, connect, migrate, DbSettingsStore, Encryptor}`, add the already-approved `lingarr-db.workspace = true` dependency, enable the SQLite integration test and remove the temporary unavailable-database assertion. Confirm constructors/path types against the merged API, then run the executable health/signal smoke checks.
- No additional dependencies or decisions requested.

## Tests

- `./ci.sh --quick -p lingarr-server`: PASS (formatting, Clippy with warnings denied, 17 passing tests, one explicitly ignored SQLite integration test).
- Tests cite 01/04/07/08/09 and cover configuration/defaults/invalid inputs, every override mapping, secret encryption, file precedence and failures, normalization/startup ordering, both integration completion rules, health/API isolation, SPA/assets with and without nested prefixes, cache behavior, encoded index paths and missing web assets. Settings tests use `lingarr_core::settings::InMemorySettingsStore`.
- `SQLITE_DB_PATH="$PWD/target/dev.db" ENCRYPTION_KEYS="$PWD/target/keys" WEB_ROOT="$PWD/target/none" cargo run -p lingarr-server`: expected status 1; clear `Database connection failed; startup aborted: database layer not available` log. Health boot cannot run until f3-db is wired.
- `git diff --check`: PASS.
