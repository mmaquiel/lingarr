# Orchestrator handover (Claude Opus → Codex), 2026-10-19

## Current checkpoint: W3-e2e merged, user Gate 2 pending (2026-10-19)
- **All 25 planned tasks are merged** on `rust-migration`; latest task merge `19fee0e` (W3-e2e). Approximate migration completion: 99%; the user gates remain. Final report: `migration/reports/w3-e2e.md`, independent review: `migration/reports/w3-e2e.review.md` (approve, no remaining findings), 25 screenshots.
- No confirmed application defect in the exercised smoke paths. The inherited S1/G4 delay was not reproduced in either follow-up. Controlled closed-stream SSE recovery and state refetch passed; native retry after real transport loss remains a manual-test gap because offline emulation conflicts with the MCP URL allowlist. Other exact limits are in Not tested.
- Fresh takeover full CI PASS and contract replay 94 passed / 84 allowed / 0 pending / 0 failed. Required post-merge full CI **PASS** (fmt, native/WASM clippy, native tests, machete, deny, web release build), log `target/e2e/post-merge-ci.log`. The e2e merge changes only reports/screenshots; differences from the tested image's application revision are test/documentation changes. Final checks: app healthy and all three mocks HTTP 200.
- App remains healthy at **http://127.0.0.1:19877/** with offline mocks. Disposable admin login remains in the inherited worktree's untracked `target/e2e/credentials.json`. Existing app/container/mocks were not restarted. Container startup docs: `docs/container.md`; mock startup details remain in the original handover below.
- Both e2e agents exited. The newly created review pane `w15:p2` was closed. Inherited `w15` / `rm-w3-e2e` worktree is clean and merged, intentionally retained because the cleanup rule forbids closing resources this orchestrator did not create. User sessions w3/w4/w9 were untouched.
- **Next:** user manually smoke-tests the running app (Gate 2); wait for their result. In particular, native SSE retry after real transport loss remains a useful manual check. Gate 3 release/cut-over is a separate user decision. No push, release or cut-over has been performed.

## Earlier Codex takeover checkpoint (historical, before W3-e2e completion)
- The takeover checks found a clean `rust-migration`, healthy `lingarr-e2e` at http://127.0.0.1:19877/, and all three offline mocks answering HTTP 200. Fresh full `./ci.sh` PASS; fresh `./ci.sh --contract` PASS: 94 passed, 84 allowed, 0 pending, 0 failed. Logs: `target/e2e/takeover-ci.log` and `target/e2e/takeover-contract.log` (main checkout).
- Claude committed the partial report and 10 screenshots as `48c8776`: flows 1–5 PASS, flow 6 incomplete; minor findings only. It hit its quota at 11:56. The user chose **Continue with Codex**, then explicitly approved **Exit and stop tasks** in Claude's exit dialog. Automatic continuation was cancelled and Claude exited.
- `w3-e2e` is now **Codex GPT-6.1-Sol (high)** in the same `w15:p1` and worktree/branch. The worktree was merged with `rust-migration` before prompting it. Its new brief is `migration/briefs/w3-e2e-continuation.md`; row 74 of the ledger records the dispatch. Verified working after the prompt.
- Replacement CLI: workspace-write, approval never, network on, no daemon, inline terminal, no web search. Global MCP servers and plugins are disabled for this invocation; only `chrome-devtools` from `migration/e2e-mcp.json` is enabled. `codex mcp list --json` validated this before launch. Exact launch argv is saved untracked in the worktree at `target/e2e/codex-launch.json`. CLI dotted override segments must be unquoted (`mcp_servers.chrome-devtools...`); quoted segments produced a separate invalid server entry. Project trust was supplied as an inline `projects` table.
- Codex initially refused MCP navigation under approval-never. The agent recorded that infrastructure blocker (`8fca87b`) and reconciled inherited findings (`a3cf184`), then stopped. The orchestrator resumed the same session (`01a1539c-cae9-70c0-b980-8e7313273cf3`) with `mcp_servers.chrome-devtools.default_tools_approval_mode="approve"` scoped to the already authorized isolated browser server. Navigation to the app login page then succeeded; browser testing is continuing. No sandbox bypass flags were used.
- Disposable app login is stored untracked, mode 0600, in the worktree at `target/e2e/credentials.json`. Never commit it. The app and mocks were left running without a restart.
- Next: monitor Codex, read the final Broken use cases table, cross-review and fix real defects, then follow Gate 2 / Gate 3 below. No e2e merge or user gate has been claimed.

You are now the **orchestrator** of the Lingarr Rust migration. You coordinate agents; you don't write the features yourself. The user asked for this handover because the Claude quota is almost used up.

## Read first
- `docs/specs/10-execution-plan.md`: the plan, especially §4 (agents, tiers, permissions) and §5 (waves and gates).
- `docs/specs/09-quirks-and-open-decisions.md`: decisions 1–18 and Q1–Q48. Every allowance and behaviour change cites one of these.
- `migration/reports/ledger.md`: one row per dispatch, up to row 73. Append a row for every dispatch and outcome, and commit it as `chore(rust): ledger`.
- `migration/dispatch.sh` (its header documents usage), `migration/briefs/*.md` (brief format), `migration/briefs/review.md`.

## State
- Branch `rust-migration` in `/Users/mmaquiel/Developer/lingarr` (main checkout; the project is `lingarr-rust/`). The tree is clean, the full `./ci.sh` passes, and `./ci.sh --contract` gives 0 failed and 0 pending.
- **About 96% done.** 24 of the 25 planned tasks are merged. Only **W3-e2e** is open.
- **W3-e2e** runs as the Herdr agent `w3-e2e` (Claude Opus, workspace w15, worktree `/Users/mmaquiel/.herdr/worktrees/lingarr/rm-w3-e2e`, branch `rm/w3-e2e`).
  - Brief: `migration/briefs/w3-e2e.md`.
  - It was told to commit `migration/reports/w3-e2e.md` incrementally.
  - It will probably stop when the Claude 5-hour quota runs out. If so, ask the user whether to wait for the reset (then resume it) or to finish it with another agent.
  - A Codex replacement would need the Chrome DevTools MCP configured for Codex in the same sandboxed way: `migration/e2e-mcp.json` (isolated, headless, only `http://127.0.0.1:19877/*`). **Never attach an agent to the user's own Chrome** (their global config uses `--autoConnect`).
- **The e2e environment is running.** It was started by the previous orchestrator's session and may die with it.
  - Offline upstreams: `TMPDIR=$PWD/target/e2e/tmp ./target/debug/e2e_env > target/e2e/env.json`, run from `lingarr-rust/`; the binary is `tests/contract/src/bin/e2e_env.rs`. It prints the mock URLs, keys and media dir.
  - App container `lingarr-e2e`, built from `localhost/lingarr:ci` (`CARGO_BUILD_JOBS=2 ./ci.sh --container`):
    `podman run -d --name lingarr-e2e --userns=keep-id:uid=1000,gid=1000 -p 127.0.0.1:19877:9876 -v $PWD/target/e2e/config:/app/config -v <mediaRoot>/movies:/media/movies -v <mediaRoot>/tv:/media/tv localhost/lingarr:ci`
  - If you restart the mocks, their ports change: rewrite the worktree copy `rm-w3-e2e/lingarr-rust/target/e2e/env.json` (it adds `*InContainer` URLs using `host.containers.internal`) and tell the agent.

## Next steps
1. Watch `w3-e2e`. When its report is final, read its "Broken use cases" table. For each real failure, write a fix brief that cites the 01 id and spec, and dispatch it: light tier by default, Codex and Claude evenly while quotas allow, OpenCode for small things. Then rebuild the image, have the failed flows re-checked, merge, run `./ci.sh` and clean up.
2. **Gate 2 (user):** the app runs locally, the full replay is green, and the user does a manual smoke test. Give them the URL and how to start it (above, or `docs/container.md`).
3. **Gate 3 (user):** release and cut-over decision. Don't decide it yourself.
4. Report the approximate percentage complete to the user at each merge.

## How to work (user rules, all still in force)
- **Herdr**: `herdr agent list/get/read/prompt/send-keys`, `herdr pane …`, `herdr workspace close`, `herdr worktree …`.
  - After prompting an agent, **verify it is actually working**: the first prompt is sometimes lost, so resend it if the agent is still idle. OpenCode sometimes needs an extra `enter`.
  - Check regularly for idle, blocked or stuck agents. A "working" agent whose screen hasn't really changed in 10 minutes, or a reviewer that explores for a long time without writing its report, counts as stuck: nudge it.
  - Exit commands: Claude `/exit`, Codex `/quit`, OpenCode `ctrl+c` twice.
- **Agent prompts and dialogs go to the user.** Never answer an agent's question, approval or model-switch dialog yourself without asking the user.
- **Model tiers:** light by default (GPT-6 Luna, Sonnet 5.5). Heavy (GPT-6.1-Sol, Opus 5.5) only for complex tasks.
  - OpenCode: `TIER=light` → `opencode/deepseek-v4.1-flash-free`; `TIER=medium` → `opencode-go/deepseek-v4.1-flash`.
  - **Before launching an OpenCode agent, check that `migration/opencode-agent.jsonc` allows every shell command its brief tells it to run.** The config is deny-by-default and cached at start; the user has twice reported "Permission denied: shell".
- **Merge pattern**, from the main checkout:
  1. `git merge --no-ff rm/<task>`. On a Cargo.lock conflict, take ours, run `cargo metadata` and commit.
  2. `./ci.sh` (if a test flakes, rerun once, then treat a repeat as real).
  3. Exit the agent, `herdr workspace close <ws>`, and `git worktree remove <path>` (never `--force`; only when the tree is clean and merged).

  Before a fix or review, merge `rust-migration` into the task worktree.
- **Cleanup:** close panes, workspaces and worktrees that you created once their work is merged. Never close ones you didn't create. The user's own OpenCode session runs in w9, and w3/w4 are not migration agents.
- **No git push.** Commit only on `rust-migration` and `rm/*`. Agents never run podman; the orchestrator does, and asks the user before any podman *machine* change.
  - Don't restart the shared OpenCode service: the user's session uses it.
  - Use podman, never docker.
  - No bypass or dangerous flags for agents.
- Never send the user's email address to any service. Before deleting or overwriting, look first. Report outcomes faithfully, with the real test output.
