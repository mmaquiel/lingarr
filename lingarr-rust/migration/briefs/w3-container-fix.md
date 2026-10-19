# w3-container-fix: address the w3-container review

Agent kind: opencode (light)      Files you own: `Containerfile`, `dev/compose.example.yml`, `docs/container.md`, `migration/reports/w3-container.md`      Branch: `rm/w3-container` (checked out in this worktree; commit on it)

Stay in the project root (don't `cd`), one command per call. Don't run podman. Read `migration/reports/w3-container.review.md` and fix every finding as decided below.

## Decisions (orchestrator)
1. **Rootless uid** (compose:16, container.md:43): drop the hard-coded `user: "1000:1000"`; use `userns_mode: keep-id` in compose, and in the doc's run example `--userns=keep-id` without `--user`. Add one sentence: with rootful podman or docker, pass `--user <uid>:<gid>` of the owner of the config and media folders.
2. **`DB_PASSWORD_FILE`** (compose:41): the server doesn't support it; use `DB_PASSWORD` in the commented Postgres block. Don't touch the server.
3. **Healthcheck port** (Containerfile:167): derive the port from `LISTEN_ADDR`, else from `ASPNETCORE_URLS` (`http://+:8080`, `http://*:8080`, `http://0.0.0.0:8080/` forms; take what follows the last `:` and strip a trailing `/`), else 9876. Keep it POSIX sh with busybox `wget`; update the comment.
4. **Docker wording** (container.md:4): say the commands are for podman; mention that docker users need `docker buildx build --platform …` instead of `--manifest`, without the `--format docker` flag.
5. **Stale report**: fix `migration/reports/w3-container.md` (binary `/app/lingarr`, checksums pinned, orchestrator builds on amd64/arm64 passed) and append `## Review fixes`.

## Done when
- `bash -n ci.sh` passes; `sh -n` on the healthcheck snippet passes (copy it into a scratch file under `target/`).
- Commit as `fix(container): address w3-container review`.
