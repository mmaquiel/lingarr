# Dispatch ledger

Target: about even Codex/Claude when quotas allow (user decision 2026-10-19; docs/specs/10-execution-plan.md §4). Dispatch tally through row 75: Codex 40, Claude 27, OpenCode 7, plus one mixed Codex→Claude stopped dispatch (row 26). Quota fallbacks are recorded per row.

| # | Task | Role | Kind (tier) | Workspace | Outcome |
|---|---|---|---|---|---|
| 1 | f1-types | impl | codex | wC | merged (review: changes-required on case-insensitive names → resolved by 09 Q44) |
| 2 | f5-ci | impl | codex | wD | merged (+ follow-up: MySQL dropped) |
| 3 | f1-types | review | codex | wC | changes-required → spec narrowed (Q44) |
| 4 | f5-ci | review | codex | wD | approve |
| 5 | f2-core | impl | claude | wE | merged after fixes (#8) |
| 6 | c1-contract | impl | claude | wF | merged after fixes |
| 7 | f2-core | review | codex | wE | changes-required (5 findings: Q30 ids, Q34 coalescing, recovery listing, reporter race, fake factory) |
| 8 | f2-core | fix | codex | wE | done, merged |
| 9 | f3-db | impl | codex | wG | merged after fixes |
| 10 | f4-server | impl | codex | wH | merged (review nit carried into w1-http) |
| 11 | w1-subtitles | impl | codex | wJ | merged |
| 12 | f3-db | review | claude | wG | changes-required (frozen baseline, change detection, cache lock, bulk timestamps, hard links) |
| 13 | w1-subtitles | review | codex | wJ | approve |
| 14 | w1-languages | impl | codex | wK | done; review waits for Codex quota |
| 15 | w1-providers | impl | codex | wM | merged after fixes |
| 16 | f3-db | fix | codex | wG | done |
| 17 | w1-providers | review | claude | wM | changes-required (Gemini token cap, Anthropic schema descriptions, 3 nits) |
| 18 | w1-jobs | impl | codex | wN | merged after fixes |
| 19 | f4-server | review | claude | wH | changes-required → Postgres defaults kept strict (08), nits carried over (Claude instead of Codex: Codex quota low) |
| 20 | c1-contract | review | claude | wF | changes-required (signup cascade, allow-list gaps, auth-disabled, dead hub) |
| 21 | w1-providers | fix | claude | wM | done |
| 22 | c1-contract | fix | claude | wF | done, merged |
| 23 | w1-web-shell | impl | claude | wP | merged; Codex review pending (quota) |
| 24 | w1-jobs | review | claude | wN | changes-required (shutdown vs cancel, lock renewal, DB errors, scheduler tx, 2 nits) |
| 25 | w1-jobs | fix | claude | wN | done, merged |
| 26 | w1-http | impl | codex→claude | wQ | stopped before any change (Codex 3 % left, then Claude 5h at 82 %); worktree kept, restart after quota reset |
| 27 | w1-http | impl | codex | wQ | done |
| 28 | w1-integrations | impl | codex | wR | done |
| 29 | w1-languages | review | claude | wK | changes-required (2 should-fix) |
| 30 | w1-web-shell | review | codex | wP | changes-required (1 blocking, 3 should-fix) |
| 31 | w1-languages | fix | codex | wK | done (+ XK correction), merged |
| 32 | w1-web-shell | fix | claude | wP | done, merged (60 tests; found A2 error-message bug) |
| 33 | w1-integrations | review | claude | wR | changes-required (2 should-fix: timeouts/HTTP in tx, image path traversal; 2 nits) |
| 34 | w1-http | review | claude | wQ | changes-required (symlinked dirs; no SettingUpdate for secrets; 5 nits) |
| 35 | w1-integrations | fix | codex | wR | done, merged (one unreproduced test failure under load in the first full CI run; 6 reruns green, watch) |
| 36 | w1-http | fix | claude | wQ | done, merged (Wave 1 complete) |
| 37 | w2-media | impl | codex | wS | done |
| 38 | w2-web-media | impl | claude | wT | done (planned Codex; swapped for the even split) |
| 39 | w2-web-translations | impl | claude | wV | done (planned Codex; swapped for the even split) |
| 40 | c2-replay | impl | codex | wW | done: 27 pass, 3 allowed, 96 pending (W2), 52 fail (cookie renewal; deleted-user cookie → Q45) |
| 41 | w2-media | review | claude | wS | changes-required (extraction timeout, prune on dangling symlink, 1 nit) |
| 42 | w2-media | fix | codex | wS | done, merged |
| 43 | w2-web-translations | review | codex | wV | changes-required (1 blocking, 2 should-fix) |
| 44 | w2-pipeline | impl | codex | wX | done (planned Claude; Claude 5h quota at 64 %) |
| 45 | w2-web-media | review | codex | wT | changes-required (3 should-fix) |
| 46 | w2-web-settings | impl | codex | wY | done (planned Claude; Claude quota reserved for orchestration) |
| 47 | c2-replay | impl (follow-up) | codex | wW | done: 27 pass, 6 allowed, 96 pending, 49 fail (all renewal) |
| 48 | w1-cookie | impl | codex | wZ | done, merged |
| 49 | w2-web-translations | fix | codex | wV | done, merged |
| 50 | w2-web-media | fix | codex | wT | done, merged |
| — | (pause) | — | codex | — | Codex 5h limit hit at ~02:05; 6 Codex agents paused mid-task (c2-replay, w1-cookie, w2-web-media-fix, w2-web-translations-fix, w2-web-settings, w2-pipeline); resume after 06:14 |
| 51 | c2-replay | review | claude | wW | changes-required (Q45 allowance inverted; extra SettingUpdate too broad; 2 nits) |
| 52 | c2-replay | fix | codex | wW | done, merged; replay then found 3 message-text differences, fixed by the orchestrator |
| 53 | w2-pipeline | review | claude | wX | changes-required (content run dropped mid-flight, engine-dependent search, 1 nit) |
| 54 | w2-web-settings | review | claude | wY | changes-required (1 blocking: per-keystroke saves; 2 should-fix; 2 nits) |
| 55 | w2-pipeline | fix | codex (heavy) | wX | done, merged |
| 56 | w2-web-settings | fix | claude (light: Sonnet 5.5) | wY | done, merged (all web pages done) |
| 57 | w2-automation | impl | codex (heavy) | w0 | done |
| 58 | w3-container | impl | claude (light: Sonnet 5.5) | w11 | files written; Bash denied, so the orchestrator committed, pinned trunk checksums, fixed binary name; podman VM raised to 6 GB (user OK) |
| 59 | w2-automation | review | claude (heavy: Opus 5.5) | w0 | changes-required (1 blocking: recurring registration aborts on first failure; 1 should-fix; 3 nits) |
| 60 | w3-container | review | opencode (light: deepseek-v4.1-flash-free) | w11 | changes-required (4 should-fix, 2 nits; nudged to write after slow exploration). Restarted earlier: the first run made ~25 public GET requests via the code-execution tool (config allowed unlisted tools); config now deny-by-default + --standalone, verified |
| 61 | w2-automation | fix | codex (light: GPT-6 Luna) | w0 | done, merged |
| 62 | w2-api | impl | codex (heavy: GPT-6.1-Sol) | w12 | done: routes + startup; replay 0 pending, 44 failed |
| 63 | w2-api | fix | claude (light: Sonnet 5.5) | w12 | done: replay 94 pass / 84 allowed / 0 pending / 0 failed (follow-up for untimed content lines, decision 18 extended) |
| 64 | w3-docs | impl | opencode (medium: deepseek-v4.1-flash, Go) | w13 | aborted: OpenCode Go API key expired (user must renew) |
| 65 | w3-docs | impl | opencode (light: deepseek-v4.1-flash-free) | w13 | stopped at 30% context before any edit, to move back to Go |
| 66 | w3-docs | impl | opencode (medium: deepseek-v4.1-flash, Go) | w13 | aborted: key-expired error again (in --standalone mode) |
| 67 | w3-docs | impl | opencode (light: deepseek-v4.1-flash-free) | w13 | running, one spec per commit |
| 68 | w3-docs | impl | opencode (medium: deepseek-v4.1-flash, Go) | w13 | done (user re-logged in); orchestrator spot-checked upgrade note, decided Q47/Q48, merged |
| 69 | w3-container | fix | opencode (light: deepseek-v4.1-flash-free) | w11 | done; orchestrator corrected keep-id to keep-id:uid=1000,gid=1000 (tested), merged, CI pass |
| 70 | w2-api | review | codex (heavy: GPT-6.1-Sol) | w12 | changes-required (2 blocking, 4 should-fix; all in replay strictness) |
| 71 | w2-api | fix | codex (light: GPT-6 Luna) | w12 | done; merged (replay 0 failed/0 pending; one full-CI flake in integrations log capture, passed on rerun → w3-todo-sweep) |
| 72 | w3-todo-sweep | impl | codex (light: GPT-6 Luna) | w14 | done: Q18/Q21 kept (deferred), web notes updated, log capture made deterministic (20/20 under load); orchestrator-reviewed, merged, CI pass |
| 73 | w3-e2e | impl | claude (heavy: Opus 5.5) | w15 | partial: report + 10 screenshots committed (48c8776); flows 1–5 PASS, flow 6 incomplete, minor findings only. Claude quota reached at 11:56 Stockholm; user chose Codex replacement. Automatic resume cancelled; user approved Exit and stop tasks. Takeover checks: clean rust-migration, e2e container healthy, all three mocks HTTP 200, full CI PASS |
| 74 | w3-e2e | impl (continuation) | codex (heavy: GPT-6.1-Sol) | w15 | done, merged as 19fee0e: final report 8e361db, caption clarification 33624fd, 25 screenshots total. Remaining groups passed; no confirmed app failure, inherited S1/G4 delay not reproduced. Controlled SSE recovery passed; native transport-loss retry remains untested. Tool setup/stall corrections preserved in handover and report commits; no application edits. Agent exited. Takeover replay PASS: 94 passed / 84 allowed / 0 pending / 0 failed; post-merge full CI PASS. All 25 tasks merged; user Gate 2 pending |
| 75 | w3-e2e | review | codex (light: GPT-6 Luna) | w15 (w15:p2) | approve (69ed4dd), merged; one screenshot-caption nit fixed (33624fd), no remaining findings. Same-kind because Claude quota exhausted. Agent exited and newly created reviewer pane closed; inherited workspace/worktree retained per cleanup rule |
