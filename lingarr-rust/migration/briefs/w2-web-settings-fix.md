# w2-web-settings-fix: address the w2-web-settings review

Agent kind: claude (light)      Crate: `crates/web`      Branch: `rm/w2-web-settings` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`): the permission rules are relative to it. Read `migration/briefs/w2-web-settings.md`, `migration/reports/w2-web-settings.md` and `migration/reports/w2-web-settings.review.md`. Fix every finding as decided below, keep the style of the existing code and stay within the original brief's file ownership.

## Decisions (orchestrator)
1. **Prompt editor saves per keystroke** (blocking): debounce like the shared `SettingInput` (`SETTING_DEBOUNCE_MS`, flush a valid edit on cleanup), and don't let `SettingUpdate` echoes overwrite the textarea while the user is editing (reuse the shared input logic if it fits). Test.
2. **Array saves race** (should-fix): one in-flight save per setting; edits made meanwhile coalesce into one follow-up save of the latest value (latest wins). Test out-of-order completion and rapid edits.
3. **Mapping reload vs edits** (should-fix): a reconnect reload never discards unsaved edits (skip it while the table is dirty or a save is in flight, and reload after a successful save); load and save share one generation so a stale GET can't overwrite a newer save. Test.
4. **Logs after Clear** (nit): track the newest timestamp seen and drop replayed entries at or before it. Test.
5. **Auto-scroll** (nit): set the log container's `scrollTop` to `scrollHeight`; don't `scroll_into_view`.
6. **Leftover from the web-media merge**: move `translate_file`/`translate_bulk` from `api/media.rs` into `api/translate.rs` and update the callers in `pages/media/common.rs` (allowed for this move only).

## Done when
- `./ci.sh --quick -p lingarr-web` passes.
- Append a `## Review fixes` section to `migration/reports/w2-web-settings.md`; commit as `fix(web): address w2-web-settings review`.
