# w2-api-fix: reconcile the contract replay with the accepted decisions

Agent kind: claude (light)      Files you own: `tests/contract/**`, `crates/media/src/**` (Send fix only), `crates/server/src/**` (only to remove the blocking-thread adapter and to apply decision 18's `ascending` default)      Branch: `rm/w2-api` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`), one command per call. Read `migration/briefs/w2-api.md`, `migration/reports/w2-api.md` (Spec gaps, Requested changes, failed steps), `docs/specs/09-quirks-and-open-decisions.md` **decision 18 and Q46** (new), and `tests/contract/src/replay/policy.rs` + `tests/contract/allow.json` (how allowances select transformations).

## Decisions (orchestrator)
Every one is decision 18 in 09; cite it (and the listed Q id) in each allowance entry and test.

1. **Image ids**: map image row ids by (media id, cover type) between recording and actual, through every later step that references them; never compare the raw ids.
2. **Language picker** (decision 17): 05 step 2 checks shape (`[{name, code}]`, sorted as 05/02 say) and 164 entries; no set comparison with the recording.
3. **Nulls and envelopes** (decision 16): missing field ≡ recorded `null` (responses and SSE payloads); missing episode `mediaHash` ≡ `""`; for 4xx where the recording has a ProblemDetails or empty body, compare status only, and the actual body must be `{message}` JSON. `DailyStatistic` ignores recorded `createdAt`/`updatedAt`.
4. **Pipeline** (Q46): allow the extra initial `Pending` and `InProgress` progress=0 `RequestProgress` events, extra `Pending`/`Resumed` history entries, `completedAt` on failed requests, and any non-empty error text where the recording has C# exception text. Everything else in event order and payloads stays strict.
5. **Job ids** (decision 3, Q30): decimal or UUID ids after `new job id` (and in job-id fields) normalise to one `<job-id>` token on both sides.
6. **Sorting**: an omitted `ascending` query means `true` on every list endpoint. If the server or the request service defaults it to `false` anywhere, change that (cite 02 and decision 18) and adjust its tests. Q5: for `CreatedAt`/`CompletedAt` the replay reverses the recorded order before comparing.
7. **Recurring jobs** (04, Q32): queue name, method name, `currentState` absent when there is no `lastJobId`, and the cleanup cron `0 0 * * 0` may differ from the recording.
8. **Webhooks**: Test → 200 (Q35); extra webhook `JobStateUpdated` events (Q40).
9. **Statistics** (Q10): pair counts follow the Rust totals; compare keys present, not the recorded lost counts.
10. **Media Send future**: make `MediaService::subtitles_in_directory` (and anything else the server awaits from media) return a `Send` future: the `FnOnce is not general enough` error usually comes from a closure in a buffered stream; replace it with a named fn or an explicit loop. Add a compile-time test (`fn assert_send<T: Send>(_: T)`). Then remove the server's blocking-thread adapter and call it directly.
11. Update the contract unit test that asserts pending routes exist (there are none now) and drop `pending.json` entries that no longer apply.

Each transformation must be narrow (named step(s) or a field path plus condition) and have a unit test that it accepts the allowed difference **and rejects** an unrelated one. Don't add a generic "ignore field" escape.

## Done when
- `./ci.sh --contract` result: **0 pending, 0 failed**. If something still fails and none of the decisions covers it, stop and list it under `## Remaining differences` instead of inventing an allowance.
- `./ci.sh` (full) passes.
- Append a `## Fix: contract reconciliation` section to `migration/reports/w2-api.md` with the new summary table; commit as `fix(api): reconcile the contract replay (decision 18)`.
