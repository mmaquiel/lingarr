# w2-web-media-fix: address the w2-web-media review

Agent kind: codex      Crate: `crates/web`      Branch: `rm/w2-web-media` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`). Read `migration/briefs/w2-web-media.md`, `migration/reports/w2-web-media.md` and `migration/reports/w2-web-media.review.md`. Fix every finding as decided below, keep the style of the existing code and stay within the original brief's file ownership.

## Decisions (orchestrator)
1. **Stale list responses** (should-fix 1): a request generation per list; discard superseded responses (including their loading/error state changes). Test out-of-order completion.
2. **Reconnect refresh** (should-fix 2): on reconnect also reload the subtitles of an expanded season (and anything else the page shows that came from a separate fetch). Test.
3. **Clipped dropdown** (should-fix 3): render the language menu outside the table's scroll container (e.g. fixed-position at the trigger's bounding rect, closed on scroll/resize/outside click). A shared-component change in `components/table.rs` is not needed for this; if you still need one, keep it minimal and explain it.
4. **Also check** (found by the sibling review of the translations pages): async continuations that touch signals or `StoredValue`s after the component is disposed (navigation during a pending request) panic in Leptos. Guard every continuation in your pages (disposal flag set in `on_cleanup`, or `try_*` accessors) and test disposal during a pending load and a pending action.

## Done when
- `./ci.sh --quick -p lingarr-web` passes.
- Append a `## Review fixes` section to `migration/reports/w2-web-media.md` listing each finding and how it was fixed; commit as `fix(web): address w2-web-media review`.
