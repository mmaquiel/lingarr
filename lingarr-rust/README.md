# Lingarr

Subtitle translation for your Radarr and Sonarr libraries, using AI providers.

Lingarr keeps track of the movies and shows in Radarr/Sonarr, discovers the subtitles that
sit next to (or inside) their video files, and translates them on demand or on a schedule. A
Leptos web app shows the library, the translation queue and live progress.

This is the **Rust rewrite**. It replaces the .NET/Vue original and is the project root from
Wave 3 on; the specs live in [`docs/specs/`](docs/specs/README.md) (start there) and the
migration plan in [`docs/specs/10-execution-plan.md`](docs/specs/10-execution-plan.md).
**Upgrading from the .NET version:** see [docs/upgrade.md](docs/upgrade.md) — a fresh database
is required.

## Features

- **Radarr/Sonarr integration**: full sync, webhook processing (import/upgrade), images,
  path mapping, per-item include flags and translation age delays.
- **AI translation providers**: OpenAI, Anthropic, Gemini, DeepSeek and any OpenAI-compatible
  endpoint (Ollama, LocalAI, …), with a primary plus fallback chain, per-line and batch modes,
  context prompting, custom request templates and retry policy.
- **Subtitle handling**: SRT and SSA/ASS parse/write, embedded MKV track extraction with
  ffmpeg/ffprobe, output naming, overlap fixing, translator-info cue, validation.
- **Automation**: recurring library sync and translation runs (UTC cron), age thresholds,
  deduplication so unchanged media is not translated twice.
- **Live updates**: one Server-Sent Events stream (`GET /api/events`) for translation
  progress, translated lines, settings and job state.
- **Web UI**: dashboard with statistics, Movies/TV Shows, Translations list/detail with live
  progress, settings pages (integrations, mapping, authentication, services, request templates,
  subtitle, automation, tasks, logs), login/onboarding, themes.
- **Auth**: optional session login (cookie) plus API keys for external tools.
- **Databases**: SQLite (default) and PostgreSQL. MySQL/MariaDB is **not** supported
  (09 decision 15).

## Quick start with the container

A multi-arch (`linux/amd64`, `linux/arm64`) image is built by the [`Containerfile`](Containerfile);
[`docs/container.md`](docs/container.md) has the build arguments (pinned Trunk checksum, version),
the optional compose file and the full volume/user table.

```sh
# Build for the host architecture (see docs/container.md for multi-arch manifests)
podman build --format docker --build-arg VERSION=0.1.0 -t localhost/lingarr:dev .

# Run it; /app/config holds the database and the encryption key file
podman run -d --name lingarr --userns=keep-id --user 1000:1000 \
  -p 9876:9876 \
  -v ./config:/app/config -v /path/to/movies:/movies -v /path/to/tv:/tv \
  localhost/lingarr:dev
```

Then open `http://localhost:9876/`, complete onboarding, and configure Radarr/Sonarr and a
provider under **Settings**. The image health-checks `GET /api/health`; ffmpeg/ffprobe are
included for embedded-subtitle extraction.

## Run from source

Prerequisites: Rust 1.94 (see [`rust-toolchain.toml`](rust-toolchain.toml)), the
`wasm32-unknown-unknown` target, [Trunk](https://trunkrs.dev) and ffmpeg/ffprobe on `PATH`.

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk

# Build the web app (Trunk downloads its own Tailwind/wasm-opt; no npm)
cd crates/web && trunk build --release && cd ../..

# Run the server, serving the built UI
WEB_ROOT="$PWD/crates/web/dist" \
SQLITE_DB_PATH="$PWD/config/local.db" \
ENCRYPTION_KEYS="$PWD/config/keys" \
cargo run -p lingarr-server
```

For UI development, run the server as above and `trunk serve` inside `crates/web`: it serves on
`http://127.0.0.1:8080` and proxies `/api` (including the SSE streams) to the server on `:9876`.
More detail in [`crates/web/README.md`](crates/web/README.md).

## Configuration

All runtime configuration is environment variables (and, for PostgreSQL, connection parts).
The complete table with defaults, the settings overrides and the security mechanics is
[`docs/specs/08-runtime-config.md`](docs/specs/08-runtime-config.md). The most common ones:

| Variable | Default | Purpose |
|---|---|---|
| `LISTEN_ADDR` | `0.0.0.0:9876` | Listen address; `ASPNETCORE_URLS` is accepted as a fallback alias. |
| `WEB_ROOT` | `/app/web` | Built UI assets. |
| `BASE_PATH` | unset | Serve everything under a URL prefix (e.g. `/lingarr`). |
| `DB_CONNECTION` | `sqlite` | `sqlite` or `postgres`/`postgresql` (`mysql` fails at startup). |
| `SQLITE_DB_PATH` | `local.db` | Relative paths resolve under `/app/config`. |
| `DB_HOST DB_PORT DB_DATABASE DB_USERNAME DB_PASSWORD` | host `Lingarr.Postgres`, port `5432`; database/user/password required | PostgreSQL connection. |
| `ENCRYPTION_KEYS` | `/app/config/keys` | Directory with the AES-256-GCM key file; keep it stable or secrets must be re-entered. |
| `SubtitleCache__RootPath` | `/app/subtitle-cache` | Extracted embedded subtitles. |
| `MAX_CONCURRENT_JOBS` | `1` | Job worker count. |
| `VERSION` | `0.0.0-dev` | Version reported by `/api/version`. |
| `RUST_LOG` | `info,sqlx=warn,sea_orm=warn,hyper=warn,reqwest=warn` | Log filter. |

Any of the supported settings can also be provided on first start as `RADARR_URL`,
`OPENAI_API_KEY`, `SERVICE_TYPE`, … (with a `<NAME>_FILE` variant for Docker secrets); the full
list is in 08.

## Databases

- **SQLite** is the default (`DB_CONNECTION=sqlite`, file `SQLITE_DB_PATH`, default `local.db`
  under `/app/config`). No setup needed.
- **PostgreSQL** needs `DB_CONNECTION=postgres`, `DB_DATABASE`, `DB_USERNAME`, `DB_PASSWORD`
  (host/port default to `Lingarr.Postgres:5432`).
- Migrations run automatically at startup; a failure aborts startup. The schema is created by
  the Rust migrator (07); databases from the .NET app are **not** imported (09 decision 12).
- Tests use a throwaway PostgreSQL container: `podman-compose -f dev/db.compose.yml up -d`
  (port 55432).

## Development

Workspace crates (one job each; see [`docs/specs/10-execution-plan.md`](docs/specs/10-execution-plan.md) §3):

| Crate | What |
|---|---|
| `crates/types` | API DTOs, enums, event payloads shared by server and web. |
| `crates/core` | Settings catalogue/typed accessors, errors, traits (translation, jobs, languages, media, events). |
| `crates/db` | SeaORM entities, baseline migration, repositories, encrypted settings cache. |
| `crates/subtitles` | SRT/SSA parse and write, markup, naming, timing, file I/O. |
| `crates/languages` | ICU4X language catalog (validity, normalization, matching, picker). |
| `crates/providers` | The five AI providers, prompts, templates, retry, batch. |
| `crates/integrations` | Radarr/Sonarr clients, path mapping, sync, get-or-sync, images. |
| `crates/media` | Subtitle discovery, ffprobe/ffmpeg extraction, embedded cache. |
| `crates/jobs` | Persistent queue, scheduler, locks, retries, recovery. |
| `crates/translation` | Request service, translation job, processor, automation, webhooks, statistics. |
| `crates/server` | axum binary: config, startup, auth, REST routes, SSE, logs, static web. |
| `crates/web` | Leptos CSR app (Trunk). |
| `tests/contract` | Recorded HTTP fixtures and the replay harness. |

Quality gates (run from the project root):

```sh
./ci.sh                                      # fmt, clippy (native + WASM), tests, machete, deny, Trunk release build
./ci.sh --quick -p lingarr-types             # fmt/clippy/test for the selected package(s)
./ci.sh --contract                           # opt-in contract replay against the real server
./ci.sh --container                          # opt-in podman build + health/SPA smoke test
./ci.sh --keep-going                         # run every step even after a failure
```

The PostgreSQL test database must already be running (`podman-compose -f dev/db.compose.yml up -d`);
`ci.sh` never starts containers. Dependencies are documented in [`DEPENDENCIES.md`](DEPENDENCIES.md).

## License

GPL-3.0-only (see the repository root `LICENSE`).
