# f3-db-fix: address the f3-db review

Agent kind: codex      Crate: `crates/db`      Branch: `rm/f3-db` (checked out in this worktree; commit on it)

Read `migration/briefs/f3-db.md`, `migration/reports/f3-db.md` and `migration/reports/f3-db.review.md`. Fix every finding as decided below; keep everything else and the existing style.

## Decisions (orchestrator)
1. **Frozen baseline** (blocking): rewrite `m0001_baseline` with explicit `Table::create()` / `Index::create()` / FK definitions (no `create_table_from_entity`) and a **literal** seed list inside the migration (no reference to `lingarr_core::settings::DEFAULTS`). Add tests: (a) the m0001 seed list equals `DEFAULTS` (drift fails the test, with a message telling the author to add an `m000N` migration); (b) the migrated schema matches the entities (for every entity, every column exists with the expected nullability, on SQLite and Postgres; inspect via `PRAGMA table_info` / `information_schema`).
2. **Change detection**: `set`/`set_many` compare raw stored values; only `set_encrypted` compares decrypted plaintext. No decrypt (and no warning) on the raw path.
3. **Cache locking**: never hold the cache lock across DB I/O. Serve hits under a short sync lock (`std::sync::Mutex` or `RwLock`); on a miss, read the DB without the lock and insert only if the key's generation counter hasn't changed since the read started; writes bump the generation and invalidate after commit. Add a test where a write is blocked mid-transaction and a cached read still returns promptly.
4. **Timestamps on bulk inserts**: add DB defaults `CURRENT_TIMESTAMP` for `created_at`/`updated_at` in the frozen baseline, and document next to the bulk-update note that bulk inserts get DB defaults while bulk updates must set `updated_at`. Test `insert_many` without timestamps succeeds on both engines.
5. **Key file on filesystems without hard links**: if `hard_link` fails with an unsupported/permission error, fall back to `OpenOptions::create_new` on the final path (write, sync). Test the fallback path through an injectable function or a cfg(test) switch.

## Off limits
Only `crates/db` and the f3-db report. Don't edit `crates/types`, `crates/core`, workspace `Cargo.toml`, `docs/`.

## Done when
- `./ci.sh --quick -p lingarr-db` passes with Postgres exercised.
- Append `## Review fixes` to `migration/reports/f3-db.md`; commit as `fix(db): address f3-db review`.
