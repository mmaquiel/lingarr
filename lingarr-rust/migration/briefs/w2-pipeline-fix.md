# w2-pipeline-fix: address the w2-pipeline review

Agent kind: codex (heavy)      Crate: `crates/translation`      Branch: `rm/w2-pipeline` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`). Read `migration/briefs/w2-pipeline.md`, `migration/reports/w2-pipeline.md` and `migration/reports/w2-pipeline.review.md`. Fix every finding as decided below and keep the style of the existing code.

## Decisions (orchestrator)
1. **Content run dropped mid-flight** (should-fix 1): when the caller's future is dropped (client disconnect), the run must still end with a final status. Use a drop guard that fires the run's cancel token and, from a spawned task, finalises the row exactly like the cancel endpoint (Cancelled, `completed_at`, message, events, active count). Test by dropping the future mid-run.
2. **Title search** (should-fix 2): case-insensitive on every engine (`LOWER(title) LIKE LOWER(pattern)`) with `%`, `_` and the escape character escaped (`ESCAPE '\'`). Test with mixed case and with `%`/`_` in the query on SQLite and Postgres.
3. **Content path and media hash** (nit): don't clear the media hash on content-translation failure/cancel (05 §7.7); the cancel endpoint's own rule (Q39) stays.

## Done when
- `./ci.sh --quick -p lingarr-translation` passes with Postgres exercised.
- Append a `## Review fixes` section to `migration/reports/w2-pipeline.md`; commit as `fix(translation): address w2-pipeline review`.
