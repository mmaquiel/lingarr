# w3-e2e continuation: finish the browser smoke report

Agent kind: codex (heavy: GPT-6.1-Sol). Branch: `rm/w3-e2e`, reusing the existing worktree after Claude exhausted its quota. User approved the replacement on 2026-10-19.

Read `migration/briefs/w3-e2e.md`, the existing `migration/reports/w3-e2e.md`, and its referenced specs. Preserve the existing report and screenshots; distinguish inherited evidence from your own checks. Own only that report and its screenshot directory. Do not edit application code or dependencies. No podman, push, external browsing, or other browser tools.

## Environment and browser
- The app and offline mocks remain running as described in the original brief. `target/e2e/env.json` has the upstream URLs. Disposable test login is in `target/e2e/credentials.json` (untracked; never commit it).
- Use only the configured `chrome-devtools` MCP. It launches isolated headless Chrome restricted to `http://127.0.0.1:19877/*`, with telemetry and file navigation disabled. Never use autoConnect, the user's browser, or change that restriction.
- Start a new page at the app URL and log in. Onboarding is already completed. Keep browser tab count low to avoid exhausting HTTP/1.1 connections with SSE.
- Codex does not negotiate the worktree as an MCP filesystem root. Capture screenshots to the server-supported `os.tmpdir()` (normally `TMPDIR`), then copy your captured PNGs into the owned report screenshot directory. Do not enable unrestricted paths. Browser navigation and filesystem restrictions stay in place.

## Finish
1. Complete flow 6: theme (G6), Mapping with directory picker (S6), Subtitle (S4), Automation settings (S5), Authentication/user management/API-key card (A4–A6), request templates (S3), logs filter/export/clear (S8), dashboard reset (D2). Restore settings altered for testing where practical; retain access with the admin account.
2. Cover the report's remaining reachable cases: Resume (T2), bulk translate (M9), include/exclude (M2–M3), age delay (M5), and SSE reconnect (G3). Pagination beyond the fixture size can remain explicitly untested. X1/X2 remain outside browser scope and are covered by contract replay.
3. Re-check inherited findings. Separate reproduced defects with a violated spec from cosmetic observations or accepted behaviour. Do not assume absent `currentState` in the API forbids a UI fallback label; assess 01 S7 and 02 separately. Attempt to reproduce S1/G4 delayed integration status and inspect network/SSE evidence. Do not invent a root cause.
4. Inspect console/network errors. Save screenshots under the existing report directory with new names. Commit report progress after each group, then mark it final with a precise Broken use cases table and Not tested list.

Do not run a full build for a report-only task; the orchestrator runs CI. Commit as `test(e2e): complete browser smoke report`. On completion, report the commit, verified failures, and gaps, then stop. Questions/approval dialogs go to the user through the orchestrator.
