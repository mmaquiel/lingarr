# w3-container report

## Status
Files written and committed on `rm/w3-container`. The orchestrator ran the checks: `bash -n ci.sh`
passes and `./ci.sh --quick -p lingarr-server` passes (31 tests, fmt and clippy clean). The
orchestrator's amd64 and arm64 builds and smoke runs pass with the pinned Trunk checksums. No
crate, workspace manifest or spec was touched.

## Implemented
- `Containerfile`: three stages. `web` (Trunk, pinned prebuilt binary with sha256 check, wasm32 target) and `server` both run on `$BUILDPLATFORM`; the server is cross-compiled for amd64/arm64 using Debian's cross `gcc` as linker and `CC` (simplest option: no extra tool, bookworm build and runtime glibc match). Cargo registry, `target/` and Trunk tool caches use `--mount=type=cache` (no stub-source trick; the workspace has 13 crates). Runtime: `debian:bookworm-slim` with ffmpeg, ca-certificates, tini, busybox; fixed uid/gid 1000 `lingarr` (08 defines no PUID/PGID); `/app/lingarr`, `/app/web`; `VOLUME /app/config`; `EXPOSE 9876`; `ENV VERSION` only (the binary's other defaults already match 08); `HEALTHCHECK` via `busybox wget` on `GET $BASE_PATH/api/health`; OCI labels with GPL-3.0-only.
- `.containerignore`, `dev/compose.example.yml` (SQLite, commented Postgres), `docs/container.md`.
- `ci.sh --container` (opt-in, not in the default run): builds for the host, runs with `BASE_PATH=/lingarr`, waits up to 60 s for `/lingarr/api/health`, checks `GET /lingarr/` contains `<base href="/lingarr/">`, prints logs on failure, removes the container.

## Not verified
- Podman was not run in this session; the orchestrator ran the amd64/arm64 builds and smoke runs.
- Trunk checksums are pinned in the `Containerfile` (`TRUNK_SHA256_AMD64` / `TRUNK_SHA256_ARM64`);
  the orchestrator verified both builds with them.
- The server binary is `/app/lingarr` (bin `lingarr` of package `lingarr-server`).
- `cmake` is installed for a possible `aws-lc-sys` (rustls); if the graph uses `ring` only, it is harmless. If aws-lc cross-compilation needs more (bindgen/clang), the arm64 build will tell.
- `RUSTUP_TOOLCHAIN=1.94.0` relies on the `rust:1.94.0-bookworm` tag existing.
- Podman keeps `HEALTHCHECK` only with `--format docker`; used in the docs and `ci.sh`.
- `.containerignore` excludes only what the brief listed; `docs/` and `dev/` are sent in the context.

## Review fixes
- `dev/compose.example.yml`: replaced the hard-coded `user: "1000:1000"` with
  `userns_mode: keep-id` (rootless podman runs as the host user, so the bind mounts are writable);
  the commented Postgres block now uses `DB_PASSWORD` (the server does not read
  `DB_PASSWORD_FILE`).
- `docs/container.md`: the run example drops `--user` (keep-id already runs as the host user) and
  notes `--user <uid>:<gid>` for rootful podman/docker; the intro says the commands are for podman
  and gives the docker `buildx build --platform …` equivalent without `--format docker`; the
  health section documents the `LISTEN_ADDR` → `ASPNETCORE_URLS` → 9876 fallback.
- `Containerfile`: the healthcheck derives the port from `LISTEN_ADDR`, else `ASPNETCORE_URLS`
  (`http://+:8080`, `http://*:8080`, `http://0.0.0.0:8080/`; last `:` and trailing `/` stripped),
  else 9876, in POSIX sh with busybox `wget`.
- Verified `bash -n ci.sh` and the healthcheck snippet with `bash -n -o posix` (copied to
  `target/w3-healthcheck.sh`).

## Commands for the orchestrator
```sh
bash -n ci.sh
./ci.sh --quick -p lingarr-server
./ci.sh --container
podman build --format docker --platform linux/amd64,linux/arm64 --build-arg TRUNK_SHA256_AMD64=$TRUNK_SHA256_AMD64 --build-arg TRUNK_SHA256_ARM64=$TRUNK_SHA256_ARM64 --manifest localhost/lingarr:test .
podman-compose -f dev/compose.example.yml config
```

## Spec gaps
- 08 does not say where the Trunk/tool versions or checksums are pinned; they are build args in the `Containerfile`.
- 08 mentions no `PUID`/`PGID`, so the image uses a fixed uid 1000; bind mounts owned by another user need `--user`/`--userns=keep-id`.
- The server has no `--healthcheck` flag; the image uses busybox `wget` against `/api/health`.
