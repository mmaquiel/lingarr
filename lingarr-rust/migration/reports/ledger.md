# Dispatch ledger

Target: ~75 % Codex across all dispatches (docs/specs/10-execution-plan.md §4).

| # | Task | Role | Kind | Workspace | Outcome |
|---|---|---|---|---|---|
| 1 | f1-types | impl | codex | wC | merged (review: changes-required on case-insensitive names → resolved by 09 Q44) |
| 2 | f5-ci | impl | codex | wD | merged (+ follow-up: MySQL dropped) |
| 3 | f1-types | review | codex | wC | changes-required → spec narrowed (Q44) |
| 4 | f5-ci | review | codex | wD | approve |
| 5 | f2-core | impl | claude | wE | merged after fixes (#8) |
| 6 | c1-contract | impl | claude | wF | running |
| 7 | f2-core | review | codex | wE | changes-required (5 findings: Q30 ids, Q34 coalescing, recovery listing, reporter race, fake factory) |
| 8 | f2-core | fix | codex | wE | done, merged |
| 9 | f3-db | impl | codex | wG | done, in review |
| 10 | f4-server | impl | codex | wH | done (db seam pending f3) |
| 11 | w1-subtitles | impl | codex | wJ | merged |
| 12 | f3-db | review | claude | wG | running |
| 13 | w1-subtitles | review | codex | wJ | approve |
| 14 | w1-languages | impl | codex | wK | running |
| 15 | w1-providers | impl | codex | wM | running |
