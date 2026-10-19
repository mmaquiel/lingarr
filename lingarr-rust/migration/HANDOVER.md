# Orchestrator handover (Claude Opus → Codex), 2026-10-19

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
