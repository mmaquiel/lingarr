# w2-web-translations-fix: address the w2-web-translations review

Agent kind: codex      Crate: `crates/web`      Branch: `rm/w2-web-translations` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`). Read `migration/briefs/w2-web-translations.md`, `migration/reports/w2-web-translations.md` and `migration/reports/w2-web-translations.review.md`. Fix every finding as decided below, keep the style of the existing code and stay within the original brief's file ownership.

## Decisions (orchestrator)
1. **Continuations after disposal** (blocking): guard every async continuation in the list and detail pages: no signal/`StoredValue` access after the component is disposed (use a disposal flag set in `on_cleanup`, or `try_*` accessors, and drop the result). Test disposal during a pending load and during a pending action.
2. **Route parameter changes** (should-fix): the detail page reacts to `:id` changes: reset state, reload, re-filter events, and ignore responses for a previous id. Test the change from one id to another.
3. **Snapshots vs live events** (should-fix): buffer events that arrive while a load is in flight and apply them on top of the snapshot (for the list: a final status is never replaced by an older non-final one; for the detail: lines are merged by position, final status wins). Test interleaved GET/event completion for both pages.

## Done when
- `./ci.sh --quick -p lingarr-web` passes.
- Append a `## Review fixes` section to `migration/reports/w2-web-translations.md` listing each finding and how it was fixed; commit as `fix(web): address w2-web-translations review`.
