# w1-cookie: sliding cookie renewal at half lifetime (C2 replay finding)

Agent kind: codex      Crate: `crates/server`      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there. Commit on your branch (`rm/w1-cookie`). Don't push.

The C2 replay (`migration/reports/c2-replay.md` on branch `rm/c2-replay`; read it with `git show rm/c2-replay:lingarr-rust/migration/reports/c2-replay.md`) found that the server sends `Set-Cookie` on every cookie-authenticated response. The specs now say (02 intro "Cookie", 08 §Authentication & security mechanics): renew only when more than half of the 7-day lifetime has passed, like ASP.NET's `SlidingExpiration`. Sign-in still always sets the cookie; logout still clears it.

Also confirm 09 Q45 (new: a cookie whose user no longer exists → 401 and the cookie is cleared) is what the server does; adjust if the cookie isn't cleared on that 401.

## Implement
- Change the renewal rule in the auth layer (`crates/server/src/api/auth.rs` or wherever the sliding renewal lives), keeping the expiry inside the signed value.
- Tests: no `Set-Cookie` on a protected request with a fresh cookie; renewed when issued more than 3.5 days ago (inject the clock or build the cookie with an old issue time); Q45 (deleted user → 401, cookie cleared). Cite `// 02 Cookie`, `// 09 Q45`.

## Off limits
Only `crates/server`. Don't edit other crates, `docs/`, `migration/` (except your report), workspace `Cargo.toml`.

## Done when
- `./ci.sh --quick -p lingarr-server` passes.
- Report `migration/reports/w1-cookie.md` (short: Status / Changes / Tests), committed.
