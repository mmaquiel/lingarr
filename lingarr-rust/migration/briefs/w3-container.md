# w3-container: Containerfile, multi-arch image, compose example

Agent kind: claude (light)      Files you own: `Containerfile`, `.containerignore`, `dev/compose.example.yml`, `docs/container.md` (new), `ci.sh` (one opt-in step only)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd`): the permission rules are relative to it. Commit on your branch (`rm/w3-container`) with conventional-commit messages. Don't push. **You can't run podman**: write the files, check what you can without it, and list the exact commands for the orchestrator to run in the report. The orchestrator builds and runs the image and sends you the output if something fails.

## Read first
- `docs/specs/08-runtime-config.md` (whole: env vars, defaults, paths, the container section at the end)
- `docs/specs/10-execution-plan.md` §5 Wave 3 (W3-container row)
- `rust-toolchain.toml`, `Cargo.toml`, `crates/web/Trunk.toml`, `crates/web/index.html`, `ci.sh` `build_web`, `crates/server/src/{config.rs,main.rs}`
- Reference only: the original `../Dockerfile` if present and `../docker-compose.dev.yml` (volumes, ports, env names users already know)

## Implement
1. **`Containerfile`**, multi-stage:
   - build stage on an official `rust` image matching `rust-toolchain.toml` (1.94), with the `wasm32-unknown-unknown` target and a pinned `trunk` (prebuilt release binary for the build platform, checksum-verified, not `cargo install`); dependency caching layer (build the dependency graph before copying sources, e.g. with a stub-source trick or `cargo fetch` + cache mounts `--mount=type=cache`); `trunk build --release` for the web, `cargo build --release -p lingarr-server` for the binary.
   - multi-arch: `FROM --platform=$BUILDPLATFORM` for the build stage and cross-compile the server for `$TARGETPLATFORM` (amd64/arm64) with the right linker (e.g. `gcc-aarch64-linux-gnu` or `cargo-zigbuild`; choose the simplest one that works, explain it). The WASM output is platform-independent.
   - runtime stage: slim Debian (bookworm-slim or trixie-slim) with `ffmpeg` (provides `ffprobe`), `ca-certificates`, `tini`; non-root user with configurable `PUID`/`PGID` only if 08 asks for it (otherwise a fixed non-root uid and a note); `/app/web` (SPA), the binary at `/app/lingarr-server`; `VOLUME /app/config`; `EXPOSE 9876`; `ENV` defaults from 08 only where the binary's defaults differ; `HEALTHCHECK` against `GET /api/health` (08) with `curl`-less probing (busybox `wget`, or a tiny `--healthcheck` flag only if the server already has one; don't edit the server).
   - OCI labels (`org.opencontainers.image.*`, license GPL-3.0-only).
2. **`.containerignore`**: exclude `target/`, `crates/web/dist/`, `migration/`, `tests/contract/fixtures/` (not needed for the build) and VCS files.
3. **`dev/compose.example.yml`**: podman-compose example with SQLite (default) and an optional Postgres service (commented), the config volume, media mounts, `TZ`, and the env names from 08.
4. **`docs/container.md`**: build (single-arch and `podman build --platform linux/amd64,linux/arm64 --manifest …`), run, volumes, upgrade note pointer.
5. **`ci.sh --container`**: opt-in step that runs `podman build` for the host platform and a smoke run (start, wait for `/api/health`, `GET /` returns the SPA with the injected base href, stop). Not part of the default run. You won't be able to run it; the orchestrator will.

## Off limits
- Don't edit: crates, workspace `Cargo.toml`, `docs/specs/`, other `migration/` files.
- Don't run podman or docker.

## Done when
- `./ci.sh --quick -p lingarr-server` still passes (nothing in crates changed), `bash -n ci.sh` passes.
- Report `migration/reports/w3-container.md` (Status / Implemented / Not verified / Commands for the orchestrator / Spec gaps), committed.
