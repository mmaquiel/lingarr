# w3-container report

## Status
Files written, **not committed and not checked**: the session ran in "don't ask" mode and every Bash call was denied, so I could not run `bash -n ci.sh`, `./ci.sh --quick -p lingarr-server`, or `git commit`. The orchestrator needs to run those (below) and commit on `rm/w3-container`. No crate, workspace manifest or spec was touched.

## Implemented
- `Containerfile`: three stages. `web` (Trunk, pinned prebuilt binary with sha256 check, wasm32 target) and `server` both run on `$BUILDPLATFORM`; the server is cross-compiled for amd64/arm64 using Debian's cross `gcc` as linker and `CC` (simplest option: no extra tool, bookworm build and runtime glibc match). Cargo registry, `target/` and Trunk tool caches use `--mount=type=cache` (no stub-source trick; the workspace has 13 crates). Runtime: `debian:bookworm-slim` with ffmpeg, ca-certificates, tini, busybox; fixed uid/gid 1000 `lingarr` (08 defines no PUID/PGID); `/app/lingarr-server`, `/app/web`; `VOLUME /app/config`; `EXPOSE 9876`; `ENV VERSION` only (the binary's other defaults already match 08); `HEALTHCHECK` via `busybox wget` on `GET $BASE_PATH/api/health`; OCI labels with GPL-3.0-only.
- `.containerignore`, `dev/compose.example.yml` (SQLite, commented Postgres), `docs/container.md`.
- `ci.sh --container` (opt-in, not in the default run): builds for the host, runs with `BASE_PATH=/lingarr`, waits up to 60 s for `/lingarr/api/health`, checks `GET /lingarr/` contains `<base href="/lingarr/">`, prints logs on failure, removes the container.

## Not verified
- Nothing was run: no podman, no `bash -n`, no cargo.
- **Trunk checksums are not filled in.** I can't download releases or compute hashes, and I won't invent them. The build fails closed until `TRUNK_SHA256_AMD64` / `TRUNK_SHA256_ARM64` build args are given (`ci.sh --container` forwards them from the environment). `TRUNK_VERSION=0.21.14` is from memory; check the release exists and matches Tailwind 4.1.13 support.
- Assumed the server binary is named `lingarr-server` (bin of package `lingarr-server`).
- `cmake` is installed for a possible `aws-lc-sys` (rustls); if the graph uses `ring` only, it is harmless. If aws-lc cross-compilation needs more (bindgen/clang), the arm64 build will tell.
- `RUSTUP_TOOLCHAIN=1.94.0` relies on the `rust:1.94.0-bookworm` tag existing.
- Podman keeps `HEALTHCHECK` only with `--format docker`; used in the docs and `ci.sh`.
- `.containerignore` excludes only what the brief listed; `docs/` and `dev/` are sent in the context.

## Commands for the orchestrator
```sh
bash -n ci.sh
./ci.sh --quick -p lingarr-server
curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-gnu.tar.gz | shasum -a 256
curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-aarch64-unknown-linux-gnu.tar.gz | shasum -a 256
export TRUNK_SHA256_AMD64=<hash> TRUNK_SHA256_ARM64=<hash>
./ci.sh --container
podman build --format docker --platform linux/amd64,linux/arm64 --build-arg TRUNK_SHA256_AMD64=$TRUNK_SHA256_AMD64 --build-arg TRUNK_SHA256_ARM64=$TRUNK_SHA256_ARM64 --manifest localhost/lingarr:test .
podman-compose -f dev/compose.example.yml config
git add -A && git commit -m "feat(container): Containerfile, compose example, ci --container"
```

## Spec gaps
- 08 does not say where the Trunk/tool versions or checksums are pinned; they are build args in the `Containerfile`.
- 08 mentions no `PUID`/`PGID`, so the image uses a fixed uid 1000; bind mounts owned by another user need `--user`/`--userns=keep-id`.
- The healthcheck ignores the `ASPNETCORE_URLS` alias (only `LISTEN_ADDR` port); no `--healthcheck` flag exists in the server.
