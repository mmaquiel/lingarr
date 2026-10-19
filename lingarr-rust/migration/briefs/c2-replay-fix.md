# c2-replay-fix: address the c2-replay review

Agent kind: codex      Crate: `tests/contract`      Branch: `rm/c2-replay` (checked out in this worktree, updated with `rust-migration`, which now has the w1-cookie server fix; commit on it)

Stay in the project root (don't `cd`). Read `migration/briefs/c2-replay.md`, `migration/reports/c2-replay.md` and `migration/reports/c2-replay.review.md`. Fix every finding as decided below.

## Decisions (orchestrator)
1. **Q45 allowance** (blocking): match 09 Q45 exactly: steps 29 and 30 → 401 `Authentication required` **with** the cookie cleared (`<cleared>`); step 31 likewise per the server's logout path. The server now does this (w1-cookie merged). No optional alternatives.
2. **Extra `SettingUpdate`** (should-fix): allow an extra event only on a step that writes settings (`/api/settings` set routes) with a 2xx response, only for a key that step writes (or a derived key from 04 §Setting reactions: `*_settings_completed`, `use_batch_translation`, `ai_context_prompt_enabled`), at most once per key per step, and only for non-secret keys. Test each rejection.
3. **Settings 400 envelope** (nit): keep the recorded message text: `{"message": <recorded string>}`, like `directory-error`.
4. **`anonymous-signup`** (nit): drop the onboarding-required alternative.

Then rerun `./ci.sh --contract`. With the server fix in, the expected result is **no failures**: only passed, allowed (each citing 09) and pending (W2-api). If anything still fails, list it under Server differences as before.

## Done when
- `./ci.sh --quick -p lingarr-contract` passes and `./ci.sh --contract` result is in the report.
- Append a `## Review fixes` section to `migration/reports/c2-replay.md` and update its summary table; commit as `fix(contract): address c2-replay review`.
