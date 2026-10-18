# w1-web-shell-fix: address the post-merge w1-web-shell review

Agent kind: claude      Crate: `crates/web`      Branch: `rm/w1-web-shell` (checked out in this worktree, already updated with `rust-migration`; commit on it)

The original work is merged; these fixes are merged on top. Read `migration/briefs/w1-web-shell.md`, `migration/reports/w1-web-shell.md` and `migration/reports/w1-web-shell.review.md`. Fix every finding as decided below and keep the style of the existing code.

The review's CI failures are already fixed on the base (the `paste` advisory exception in `deny.toml`; `ci.sh` now runs trunk without `NO_COLOR`). Nothing to do for them.

## Decisions (orchestrator)
1. **Debounce after cleanup** (blocking): cancel the pending timeout in `on_cleanup`. Flush a pending edit that passes validation on cleanup (navigating away must not lose a valid edit; 01 G7 autosave); drop an invalid one. No signal access after disposal (`try_get_untracked` or capture plain values). Test it.
2. **Reload on every open** (finding 2): run the reload handlers on every `open`, including the first (03 §Reconnect). Test the initial-open case.
3. **Retry timer** (finding 3): keep the retry timer handle and cancel it in `disconnect()`; also guard with a connection generation counter so a stale timer can't close a newer connection. Test logout during a pending retry.
4. **Use-case tests** (finding 4): add spec-citing tests for A2, A3, A4, A6, G1, G3, G4 and the A1 completion-call order. Don't add a browser harness (browser e2e is W3-e2e). Instead, factor the flow logic behind a small API-client trait (or the existing client with an injectable transport) so the orchestration is testable natively, and test the order of calls and the outcomes against a fake. Keep the refactor minimal.

## Off limits
Only `crates/web` and the two report files. Don't edit `crates/types`, workspace `Cargo.toml`, `docs/` or other `migration/` files.

## Done when
- `./ci.sh --quick -p lingarr-web` passes, and `cd crates/web && trunk build --release` passes.
- Append a `## Review fixes` section to `migration/reports/w1-web-shell.md` listing each finding and how it was fixed; commit as `fix(web): address w1-web-shell review`.
