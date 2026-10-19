# Container image

Multi-arch (`linux/amd64`, `linux/arm64`) image built from the `Containerfile` at the project
root. The commands below are for podman; with docker, use `docker buildx build --platform …`
instead of `--manifest` and drop the `--format docker` flag.

## Build

Single architecture (the host's):

```sh
podman build --format docker \
  --build-arg TRUNK_SHA256_AMD64=<sha256> --build-arg TRUNK_SHA256_ARM64=<sha256> \
  --build-arg VERSION=0.1.0 -t localhost/lingarr:dev .
```

Both architectures as one manifest list:

```sh
podman build --format docker --platform linux/amd64,linux/arm64 \
  --build-arg TRUNK_SHA256_AMD64=<sha256> --build-arg TRUNK_SHA256_ARM64=<sha256> \
  --manifest localhost/lingarr:dev .
podman manifest push localhost/lingarr:dev docker://<registry>/lingarr:dev   # optional
```

Notes:

- **Both build stages run on the build host** (`--platform=$BUILDPLATFORM`), so no QEMU is used.
  The server is cross-compiled with Debian's cross `gcc` as linker and C compiler (no extra tool
  beyond apt); the build image and the runtime image are both Debian bookworm, so glibc matches.
  The WASM bundle is built once and shared.
- **trunk-checksums**: Trunk is installed from the pinned prebuilt release (`TRUNK_VERSION`)
  and the build fails unless the checksum for the build host's architecture is passed. Take it
  from the release page (`trunk-<triple>.tar.gz`) or compute it with
  `curl -fsSL <asset url> | sha256sum`; set the same two values in your CI.
- `--format docker` is needed for the image `HEALTHCHECK` to be kept by podman.
- Cache mounts (cargo registry, `target/`, Trunk's tool cache) make rebuilds incremental.
- Build args: `VERSION` (reported by the app; default `0.0.0-dev`), `REVISION`, `CREATED`
  (OCI labels), `RUST_VERSION` (must match `rust-toolchain.toml`).

## Run

```sh
podman run -d --name lingarr --userns=keep-id:uid=1000,gid=1000 \
  -p 9876:9876 -e TZ=Europe/Amsterdam \
  -v ./config:/app/config -v /path/to/movies:/movies -v /path/to/tv:/tv \
  localhost/lingarr:dev
```

Or use `dev/compose.example.yml` (`podman-compose -f dev/compose.example.yml up -d`), which also
has an optional PostgreSQL service. Environment variables are listed in
`docs/specs/08-runtime-config.md`.

## Volumes and user

| Path | Use |
|---|---|
| `/app/config` (`VOLUME`) | SQLite database and the encryption key directory (`/app/config/keys`). Keep it across upgrades: without the same keys encrypted settings read as empty. |
| media (e.g. `/movies`, `/tv`) | Mounted by you at the paths Radarr/Sonarr report (or configure path mappings). Must be writable: subtitles are written beside the source files. |
| `/app/subtitle-cache` | Extracted embedded subtitles (optional volume). |

The process runs as the fixed non-root user `lingarr` (uid/gid 1000). There is no
`PUID`/`PGID` support (08 does not define it); use `--userns=keep-id:uid=1000,gid=1000` with rootless podman (4.3+; it maps your user to the
image's uid 1000, plain `keep-id` would not) so the
mounted directories are writable. With rootful podman or docker, pass `--user <uid>:<gid>` of the
owner of the config and media folders.

## Health

`GET <BASE_PATH>/api/health` returns `200 {"status":"ok"}`. The image `HEALTHCHECK` calls it with
`busybox wget` on the port of `LISTEN_ADDR`, else `ASPNETCORE_URLS`, else 9876.

## Upgrading

Back up `/app/config` (database and keys), pull or build the new image and recreate the
container; migrations run at startup. Migrating from the .NET image is covered in the migration
notes (`migration/`, not part of the image).
