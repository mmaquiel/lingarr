# f3-db report

Status: done

## Implemented

- 07 §Tables and §Job tables: all 16 SeaORM 2 entities with the documented column names, types, nullability, defaults, integer enum ordinals, relations, cascade foreign keys, and indexes. Kept the optional `translations_by_model_json`; added `language_pairs_json` with default `{}` (Q10).
- UTC `DateTimeUtc` fields and automatic `ActiveModel` insert/update timestamps, including the created-only users table. Bulk query-builder updates must explicitly maintain `updated_at`, as documented beside the shared hook.
- 08 §Environment variables: `connect(DbConfig)` creates SQLite files and parent directories and applies WAL, 120-second busy timeout, NORMAL synchronous mode and foreign keys to every pooled connection. PostgreSQL connections use UTC sessions; a PostgreSQL config rejects other URL schemes. The server owns environment parsing and resolving relative SQLite paths.
- 07 baseline / 09 decision 12: `m0001_baseline`, Rust-owned migration history, all `lingarr_core::settings::DEFAULTS` seeds, idempotent migration entry point, and propagated startup failures. No legacy migration-history import.
- 07 §Behaviours / 09 decision 5: AES-256-GCM `v1:` envelopes, OS-generated 32-byte keys and 12-byte nonces, stable case-preserving key directory, 0600 key creation, and atomic publication of complete key files even during simultaneous initialization. Invalid key-file lengths are errors; failed decryption returns `None` and logs the setting name without logging its value. Empty strings remain empty.
- 07 §Behaviours / Q12, Q23, Q34: `DbSettingsStore` implements the real core trait, rejects unknown writes without creating rows, transacts multi-key writes, returns changes in map order with previous stored values, compares encrypted values in plaintext, and provides raw/decrypted reads and encrypted writes. Its per-key cache has 30-minute sliding and one-hour absolute expiration. Clones share cache and synchronization; writes invalidate only their keys. PostgreSQL row locks and SQLite IMMEDIATE transactions serialize concurrent writes before comparing previous values.
- 07 §translation_request_events: `request_events::append` serializes appends on the parent request, checks latest history by `created_at` then `id`, and skips consecutive duplicate statuses, including concurrent first appends.
- `lingarr_db::testing::test_databases()` (feature `testing`, also enabled for this crate's unit tests): fresh migrated temporary SQLite files and a randomly named PostgreSQL database per call when `LINGARR_TEST_POSTGRES_URL` is set. Guards dereference to `DatabaseConnection` and expose `db()` and async `close()`. Explicit close and Drop remove owned resources; Drop opens a fresh admin connection on its own runtime so cleanup works in current-thread tests. Configured PostgreSQL failures fail tests rather than skipping the engine. No container commands were run.

## Not implemented

None within the brief. The job runner, setting reactions, server environment overrides, HTTP validation/search/pagination, and other domain repositories remain owned by their downstream crates. Callers should share clones of one settings store and use `request_events::append` for status history.

## Spec gaps

- Brief §5/test wording requests an undecryptable settings read of `None`, while the merged `SettingsStore` contract and 07 require an empty value. `Encryptor::decrypt` returns `None`; `SettingsStore::get_decrypted` returns `Some("")` for an existing corrupt value. Missing rows return `None`, and multi-get omits them, following the frozen core interface.
- The brief's generic “unknown keys are errors” applies to writes. Reads follow the core trait's explicit missing-key behavior (`None`/omission), including unknown keys.
- API `lingarr_types::enums::JobState` includes derived Planned/Scheduled states with no storage ordinal. The DB enum stores only the five 07 states, converts losslessly through `lingarr_core::jobs::JobRecordState`, and rejects Planned/Scheduled on conversion from the API enum.
- Statistics retains the original BaseEntity integer `id`, as established by 07's BaseEntity rule and the reference `Statistics.cs`. Singleton ownership and logical user-name length validation belong to consumers; no undocumented unique constraints were introduced.

## Requested changes

None. All direct dependencies use existing workspace versions; `rand` 0.10 and `aes-gcm` 0.11 work together without another direct dependency. `tempfile` remains dev-only. `Cargo.lock` records the newly used dependency graph; workspace manifest and other crates were left unchanged.

## Tests

14 tests, each citing its specification. All database tests iterate `test_databases()` and ran against both SQLite and PostgreSQL using `postgres://lingarr:lingarr@127.0.0.1:55432/lingarr` from `dev/db.compose.yml`.

- Baseline tables, complete seeds, migration rerun preserving customized settings, migration history, statistics defaults, and Q10.
- All specified indexes and absence of legacy/unwanted timestamp columns.
- Show/season/episode/image and request/event/line cascades, movie-image cascade, FK rejection, and survival of unrelated rows.
- Insert/update timestamps, created-only users, nullable UTC datetime round-trip, and PostgreSQL session timezone.
- SQLite pragmas / PostgreSQL timezone across ten simultaneous pooled connections, filename URL metacharacters, and wrong-engine config rejection.
- Unknown setting writes; prevalidated rollback and rollback when a seeded row is missing; change ordering and previous values; cache invalidation and retention of unrelated entries; sliding/absolute expiry; decrypted/multi-get reads; encrypted round-trip, repeated-value deduplication, empty strings, and corrupt ciphertext behavior; Q12 boolean parsing.
- Key-file mode/length/persistence, format length, random nonces, Unicode round-trip, malformed/unsupported/tampered/wrong-key envelopes, and simultaneous first key creation.
- Enum ordinals and domain conversions, including derived job-state rejection.
- Independent databases from concurrent helper calls and explicit PostgreSQL database removal.
- Concurrent settings writers and concurrent request-event deduplication, timestamp tie-breaking, and missing-parent errors.

Validation:

- `LINGARR_TEST_POSTGRES_URL=postgres://lingarr:lingarr@127.0.0.1:55432/lingarr ./ci.sh --quick -p lingarr-db` — PASS (fmt, Clippy with warnings denied, 14 tests, doc tests).
- `cargo clippy -p lingarr-db --features testing --all-targets -- -D warnings` — PASS.
- `cargo machete crates/db` — PASS (no unused dependencies).
- `git diff --check` — PASS.

Ported tests: none named by the brief; tests above were written against 07/08 and the merged core contracts.

## Review fixes

Status: done. All five findings in `f3-db.review.md` are addressed according to `f3-db-fix.md`; no decisions are blocked.

- Froze `m0001_baseline` as explicit table, column, cascade FK, and index definitions, plus a literal settings seed list. The migration has no dependency on live entities or the core catalogue. A drift test compares the frozen seeds with `DEFAULTS` and directs future authors to add an `m000N` migration. Schema introspection compares every column and its nullability for all 16 entities using SQLite `PRAGMA table_info` and PostgreSQL `information_schema.columns`.
- Raw `set`/`set_many` compare stored values directly without decrypting or logging decryption warnings; only `set_encrypted` compares plaintext. Regression coverage includes plaintext secret values, multi-key writes, repeated raw values, distinct envelopes containing the same plaintext, and encrypted plaintext deduplication.
- Replaced the async cache mutex held across DB work with a short synchronous mutex. Cache misses capture a per-key generation, release the lock before querying, and populate only if the generation is unchanged. Successful commits bump generations and invalidate only written keys. Tests cover stale population after invalidation, cached reads during blocked SQLite/PostgreSQL writes, and cached reads while a miss waits for an exhausted connection pool.
- Added `CURRENT_TIMESTAMP` defaults for every `created_at`/`updated_at` column in the frozen baseline and documented bulk inserts beside the bulk-update rule. Introspection verifies every timestamp default. `insert_many` without timestamps succeeds for episodes and created-only users on both engines; timestamp bounds use each database's clock to avoid host/container clock skew.
- Added an injectable hard-link operation and the requested fallback for unsupported/permission errors: exclusively create the final key file, write it, and sync it. Tests force both error kinds and check the 32-byte key, 0600 mode, restart/decryption round-trip, and temporary-file cleanup. The hard-link path retains atomic complete-file publication; the fallback uses exclusive creation without overwriting an existing key.

Validation:

- `./ci.sh --quick -p lingarr-db` — PASS: formatting, Clippy with warnings denied, all 22 tests, and doc tests. Database tests exercised SQLite and PostgreSQL at `postgres://lingarr:lingarr@127.0.0.1:55432/lingarr` (the CI default from `dev/db.compose.yml`).
- `git diff --check` — PASS.

Only `crates/db` and this report were changed. The uncommitted fix brief is excluded from the commit. No dependencies were added.
