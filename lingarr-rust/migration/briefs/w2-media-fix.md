# w2-media-fix: address the w2-media review

Agent kind: codex      Crate: `crates/media`      Branch: `rm/w2-media` (already checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`). Read `migration/briefs/w2-media.md`, `migration/reports/w2-media.md` and `migration/reports/w2-media.review.md`. Fix every finding as decided below and keep the style of the existing code.

## Decisions (orchestrator)
1. **Timeouts** (should-fix 1): separate limits. Probe: 60 s. Extraction: 1 h (a stall guard for a hung process, not a size limit). Both are fields on the runner with these defaults, so tests can shorten them. Keep deleting the partial file on failure. Test that an extraction outliving the probe limit still succeeds (fake runner or a short configured limit).
2. **Prune and unreadable entries** (should-fix 2): skip an entry whose metadata can't be read (dangling `.mkv` symlink, permission error) with a debug log; treat a dangling symlinked MKV as gone (so its cached tracks are pruned). Never abort the whole prune for one entry. Test with a dangling symlink (unix-only).
3. **Scan path is a file** (nit): return an empty list, like a missing directory (the original's `Directory.Exists`). Test.

The integrations test failure in the review's CI line is fixed on the base (timing margins), nothing to do.

## Off limits
Same as the original brief: only `crates/media` and the two report files.

## Done when
- `./ci.sh --quick -p lingarr-media` passes.
- Append a `## Review fixes` section to `migration/reports/w2-media.md` listing each finding and how it was fixed; commit as `fix(media): address w2-media review`.
