# w1-http-fix: address the w1-http review

Agent kind: claude      Crate: `crates/server`      Branch: `rm/w1-http` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root of this worktree (don't `cd` into a crate): the permission rules are relative to it.

Read `migration/briefs/w1-http.md` (the original brief), `migration/reports/w1-http.md` (implementer's report) and `migration/reports/w1-http.review.md` (the findings). Fix every finding as decided below, keep everything else as is, and keep the style of the existing code.

## Decisions (orchestrator)
1. **Directory listing and symlinks** (should-fix 1): follow symlinks (`tokio::fs::metadata(entry.path())`) so a symlinked directory is listed as a directory; skip entries whose metadata can't be read (dangling links, permission errors) instead of failing the listing. Only a failure to read the requested directory itself gives the 02 error. Test with a symlinked dir and a dangling link (unix-only test).
2. **`SettingUpdate` per key** (should-fix 2): keep the per-key events, but **never publish for encrypted keys** or for `/encrypted` writes. 03 is amended on the base to say exactly that (read the new `SettingUpdate` row). Update the tests.
3. **Empty-group guard** (nit): 04 §Setting reactions runs a group only when all of its keys are non-empty. Apply that to every group, not only Radarr/Sonarr. Test `source_languages=""` (no hash clear) and `movie_schedule=""` (no re-registration, no error).
4. **`formattedSource`** (nit): split targets on `::` (and `.`) and take the last segment. Test.
5. **Username timing** (nit): when the user doesn't exist, verify the password against a fixed dummy hash (same PBKDF2 parameters) before answering, so the response time doesn't reveal which usernames exist.
6. **Cross-site POSTs** (nit): for cookie-authenticated, state-changing requests (any method except GET/HEAD/OPTIONS), reject with 403 `{message:"Cross-site request rejected"}` when `Sec-Fetch-Site` is `cross-site` or `same-site`, or, without that header, when `Origin` is present and doesn't match the request's host. API-key requests and anonymous routes before onboarding are exempt. Test each case. Note it in the report's spec gaps so it gets into 02/08.
7. **DEPENDENCIES.md** (nit): done by the orchestrator on the base (also removed the unused `tokio-stream` workspace entry). Nothing to do.

## Off limits
Same as the original brief: only `crates/server` and the two report files.

## Done when
- `./ci.sh --quick -p lingarr-server` passes with Postgres exercised.
- Append a `## Review fixes` section to `migration/reports/w1-http.md` listing each finding and how it was fixed; commit as `fix(server): address w1-http review`.
