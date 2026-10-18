# f3-db: database crate (SeaORM entities, baseline migration, settings store, encryption)

Agent kind: codex      Crate you own: `crates/db` (package `lingarr-db`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/f3-db`) with conventional-commit messages. Don't push.

## Read first
- `docs/specs/07-data-model.md` (whole)
- `docs/specs/08-runtime-config.md` §Environment variables (DB_* and SQLITE_DB_PATH, ENCRYPTION_KEYS)
- `docs/specs/04-background-jobs.md` §Execution model (job tables semantics; you only create the tables, the `jobs` crate implements the queue)
- `docs/specs/09-quirks-and-open-decisions.md` §Decision log (3, 5, 12, 15) and §Resolution of the quirks (Q10, Q12, Q23)
- `docs/specs/10-execution-plan.md` §2 (Database row)
- `crates/core` (merged): `settings` (keys, `DEFAULTS`, `ENCRYPTED_KEYS`, `SettingsStore`), `error`
- Reference only: `../Lingarr.Core/Entities/**`, `../Lingarr.Server/Services/SettingService.cs`, `../Lingarr.Server/Services/EncryptionService.cs` (if present)

## Implement
1. **Connection** `connect(DbConfig) -> Result<DatabaseConnection>` where `DbConfig` is an enum `Sqlite { path }` / `Postgres { url }` built by the server from env (08). SQLite: create the file and parent dir if missing; WAL mode, `busy_timeout` 120 s, `synchronous=NORMAL`, foreign keys ON on every connection. Postgres: all timestamps stored and read as UTC.
2. **Entities** (SeaORM 2, hand-written, `src/entities/`): every table in 07 §Tables with exactly the documented names and types, incl. the new `statistics.language_pairs_json` and the three job tables (07 §Job tables). Relations for the cascades (show → seasons → episodes, show/movie → images, request → events/lines). `created_at`/`updated_at` maintained automatically on insert/update (`ActiveModelBehavior`), only on tables that have them (07). Enums stored as ints use the 07 ordinals and convert to/from the `lingarr_types` enums.
3. **Migration** (`sea-orm-migration`, `src/migration/`): one baseline migration `m0001_baseline` creating the whole 07 schema (tables, FKs with cascade, indexes listed in 07) and inserting every row of `lingarr_core::settings::DEFAULTS`. `migrate(&db)` runs pending migrations; failure is an error (the server aborts startup, 08). It must produce the same logical schema on SQLite and Postgres (MySQL is not supported: 09 decision 15).
4. **Encryption** (09 decision 5, 07 §Behaviours): `Encryptor` with AES-256-GCM; key file `ENCRYPTION_KEYS` dir + `lingarr.key` (32 random bytes), created with mode 0600 if missing; format `v1:` + base64(nonce ‖ ciphertext ‖ tag); empty string stays empty; decrypt failure → `None` + warning naming the key (callers treat it as empty).
5. **Settings store**: `DbSettingsStore` implementing `lingarr_core::settings::SettingsStore`: unknown keys are errors (never created); `set_many` all-or-nothing in one transaction; cache per key (30 min sliding, 1 h absolute) invalidated on write of that key; `get_decrypted`/`set_encrypted` use the `Encryptor`; report changed keys the way `lingarr-core` defines.
6. **Test support** `lingarr_db::testing` (behind a `testing` feature, also used by other crates’ dev-dependencies): `test_databases()` yields a fresh migrated connection per available engine: SQLite always (temp file), Postgres if `LINGARR_TEST_POSTGRES_URL` is set. Each call creates its **own database** (random name) through the admin URL and drops it afterwards, so tests can run in parallel. Test URLs and how to start the containers: `dev/db.compose.yml` (already running; you can’t run podman yourself).

Dependencies for this crate (workspace versions only): `lingarr-core`, `lingarr-types`, `sea-orm`, `sea-orm-migration`, `chrono`, `serde`, `serde_json`, `thiserror`, `tracing`, `tokio`, `aes-gcm`, `rand`, `base64`, `futures`; dev: `tempfile`. Ask in your report if something else is unavoidable (e.g. a different `rand` version needed by `aes-gcm`).

## Quirks
- Q10: `language_pairs_json` column exists and defaults to `{}`.
- Q23: the store offers `set_encrypted`; the server will use it for env overrides (nothing else to do here).

## Tests required (run on every available engine via `test_databases()`)
- Migration creates all tables and seeds every `DEFAULTS` key; running `migrate` twice is a no-op.
- Cascades: deleting a show removes seasons, episodes, images; deleting a request removes its events and lines.
- Timestamps set on insert, `updated_at` changes on update.
- Settings store: unknown key rejected, `set_many` atomic, cache invalidated on write, encrypted round-trip, undecryptable value reads as `None`.
- Encryptor: key file created with 0600, round-trip, tampered ciphertext fails, empty string passthrough.
- Each test cites its spec (`// 07 §Behaviours`).

## Off limits
- Don’t edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, other crates, `docs/`, other `migration/` files.
- Don’t run podman. The test DBs are already up at the URLs in `dev/db.compose.yml`.

## Done when
- `./ci.sh --quick -p lingarr-db` passes with `LINGARR_TEST_POSTGRES_URL` set to the value in `dev/db.compose.yml` (both engines exercised).
- Report `migration/reports/f3-db.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
