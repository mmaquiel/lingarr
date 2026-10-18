# w1-integrations-fix: address the w1-integrations review

Agent kind: codex      Crate: `crates/integrations`      Branch: `rm/w1-integrations` (already checked out in this worktree; commit on it)

Read `migration/briefs/w1-integrations.md` (the original brief), `migration/reports/w1-integrations.md` (your report) and `migration/reports/w1-integrations.review.md` (the findings). Fix every finding as decided below, keep everything else as is, and keep the style of the existing code.

## Decisions (orchestrator)
1. **Timeouts and HTTP inside the transaction** (should-fix 1): build the client with a 100 s request timeout and a 10 s connect timeout (the original's `HttpClient` default). Fetch everything from Sonarr/Radarr (movies; series, per-season episode lists, episode files) **before** opening the transaction, so the single transaction per full sync (04) covers only DB work. Same for get-or-sync's resync path. Add a test that a slow upstream (wiremock delay, with a short timeout injected for the test) fails the sync without leaving a transaction open and without changing the DB.
2. **Image path traversal** (should-fix 2): after extracting everything from the first case-insensitive `MediaCover`, percent-decode it and reject (`LingarrError::InvalidInput`, so the W2 route can answer 404) any path with a `.` or `..` segment, a `\`, a `?` or `#`, or an encoded `/`. Build the upstream URL by appending the validated segments, not by `Url::parse`/`join` of the raw string. Test `../config/host`, `%2e%2e/`, `..%2f`, `\`, and a normal cover path.
3. **Warnings carry the error** (nit): log the error variant and status in the get-or-sync warnings. Error messages are URL-free already (Q19); keep it that way and keep the test that asserts no URL or API key in logs.
4. **No `expect` on client build** (nit): `new` returns `Result<Self, LingarrError>` (or takes a prebuilt `reqwest::Client`; choose one and document it).

## Off limits
Same as the original brief. Don't edit `crates/types`, `crates/core`, `crates/db`, workspace `Cargo.toml` or `docs/`.

## Done when
- `./ci.sh --quick -p lingarr-integrations` passes, with Postgres exercised (say so in the report).
- Append a `## Review fixes` section to `migration/reports/w1-integrations.md` listing each finding and how it was fixed; commit as `fix(integrations): address w1-integrations review`.
