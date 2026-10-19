# w2-api-fix2: address the w2-api review (replay strictness)

Agent kind: codex (light)      Files you own: `tests/contract/**` only      Branch: `rm/w2-api` (checked out in this worktree; commit on it)

Stay in the project root (don't `cd`), one command per call. Read `migration/reports/w2-api.review.md`, `migration/briefs/w2-api-fix.md` and 09 decision 18 / Q46.

## Decisions (orchestrator)
Fix all six findings exactly as the review proposes; each fix gets the negative tests the review lists (the review's failure scenario must now fail).
1. Initial progress (blocking): accept the extra `Pending`/`InProgress` progress=0 events only before the request's first recorded progress event, at most once per request and status, with exactly the `RequestProgress` payload keys of 03.
2. Image id collision (blocking): a mapping conflict is a comparison failure, never a fallback to the recorded id.
3. Raw-match shortcut: learn and validate image identities before any shortcut.
4. Webhook events: require the `{jobId, state}` shape and exactly one `Processing` plus one final state per webhook job in the step.
5. History entries: an extra `Pending`/`Resumed` entry must have exactly the history DTO keys (02) with the right types.
6. Job-id fields: normalise decimal/UUID queue ids to `<job-id>` in the job-id response and SSE field paths on both sides; anything else in those fields fails. Keep job-type names and numeric translation-request ids untouched.

## Done when
- `./ci.sh --contract`: 0 pending, 0 failed (if a real server difference surfaces, stop and list it under `## Remaining differences`; don't widen an allowance).
- `./ci.sh --quick -p lingarr-contract` passes.
- Append `## Review fixes` to `migration/reports/w2-api.md`; commit as `fix(contract): address w2-api review`.
