# 08 – Runtime configuration, security & deployment

Implementation: `crates/server` (`config.rs`, `startup/`, `api/`). Deployment artifact: `Containerfile` (multi-stage, see `docs/container.md`).

## Environment variables

| Variable | Default | Meaning |
|---|---|---|
| `LISTEN_ADDR` | `0.0.0.0:9876` | Listen address (`host:port`). **Decided:** `ASPNETCORE_URLS` is accepted as an alias when `LISTEN_ADDR` is unset and it holds a single `http://<host>:<port>` URL (`+`/`*` → `0.0.0.0`); anything else in it is a startup error. |
| `WEB_ROOT` | `/app/web` | Directory with the built Leptos app (`index.html` + assets). Missing directory → the API still works and non-API routes return 404 (warning logged). |
| `BASE_PATH` | unset | URL prefix (e.g. `/lingarr`): all routes (API incl. the `/api/events` stream, static, SPA) are served below it; injected `<base href="/lingarr/">` in `index.html`. Trailing `/` trimmed. Router-pattern characters, whitespace/control characters and query/fragment delimiters are rejected as a configuration error. |
| `MAX_CONCURRENT_JOBS` | `1` | Worker count of the job runner. |
| `DB_CONNECTION` | `sqlite` | `sqlite`, `postgres`/`postgresql`. `mysql` (supported by the original) is rejected at startup with a clear error (09 decision 15). |
| `DB_HOST DB_PORT DB_DATABASE DB_USERNAME DB_PASSWORD` | Postgres: host `Lingarr.Postgres`, port `5432`; database, username and password have **no default** | Required connection parts for postgres. **Decided:** the original defaulted to `Lingarr / Lingarr / Secret1234`; the Rust app requires them explicitly (no hard-coded secret; installs start from a fresh database anyway, 09 decision 12). Credentials are URL-encoded into the connection string. |
| `SQLITE_DB_PATH` | `local.db` | Relative → `/app/config/<value>`; absolute is used as is. Foreign keys ON. SQLite connections set WAL mode, busy timeout (120 s) and `synchronous=NORMAL`. |
| ~~`DB_HANGFIRE_SQLITE_PATH`~~ | – | **Dropped**: jobs live in the app database (09 decision 3). Ignored if set. |
| `ENCRYPTION_KEYS` | `/app/config/keys` | Directory holding the AES-256-GCM key file (09 decision 5; 07 §Behaviours). Created on first start if missing. Must be stable across restarts, or encrypted settings read as empty and must be re-entered. (The original lower-cased this path; the Rust app does not.) |
| `SubtitleCache__RootPath` (env form of the `SubtitleCache:RootPath` config key) | `/app/subtitle-cache` | Where embedded subtitles are extracted. |
| `VERSION` | `0.0.0-dev` | Version string reported by `GET /api/version` and used in the `Lingarr/<version>` User-Agent; `0.0.0-dev` counts as a development version. The container sets it at build time. |
| `RUST_LOG` | `info,sqlx=warn,sea_orm=warn,hyper=warn,reqwest=warn` | `tracing` filter for console and in-memory logs. |
| Settings overrides | – | See table below; each also accepts `<NAME>_FILE` (Docker secrets). |

### Environment → setting overrides (applied at startup, existing keys only)
`RADARR_URL→radarr_url`, `RADARR_API_KEY→radarr_api_key`, `SONARR_URL`, `SONARR_API_KEY`, `SOURCE_LANGUAGES→source_languages` (JSON), `TARGET_LANGUAGES`, `SERVICE_TYPE→service_type` (normalised to array), `AI_PROMPT→ai_prompt`, `OPENAI_MODEL`, `OPENAI_API_KEY`, `ANTHROPIC_MODEL`, `ANTHROPIC_API_KEY`, `ANTHROPIC_VERSION`, `LOCAL_AI_MODEL`, `LOCAL_AI_API_KEY`, `LOCAL_AI_ENDPOINT`, `GEMINI_MODEL`, `GEMINI_API_KEY`, `DEEPSEEK_MODEL`, `DEEPSEEK_API_KEY`, `AUTH_ENABLED→auth_enabled`. *(Dropped: `LIBRE_TRANSLATE_*`, `DEEPL_API_KEY`, `TELEMETRY_ENABLED`.)* Rule: value = contents of file `<NAME>_FILE` (trimmed of trailing CR/LF; an unreadable file is ignored with a warning and `<NAME>` is used) else `<NAME>`; empty → skipped. **Decided (09 Q23):** values for encrypted keys are **encrypted on write** (the original stored them as plain text and relied on a startup re-encryption step, which is dropped). `SERVICE_TYPE` goes through the same parsing and removed-provider rule as the stored setting (09 decision 9).

## Authentication & security mechanics

- Two credentials are accepted on protected routes: session cookie `Lingarr.Auth` or header `X-Api-Key` (compared with the decrypted stored `api_key`; constant-time compare).
- Passwords: PBKDF2-HMAC-SHA256, 100 000 iterations, 16-byte random salt, 32-byte output, stored `b64(salt):b64(hash)`. Verification failure or malformed hash → invalid. A login for an unknown user runs the same PBKDF2 against a dummy hash.
- API key: 32 random bytes → base64 → `/`→`_`, `+`→`-` → first 43 chars.
- Cookie lifetime 7 days, sliding: a fresh cookie is sent only when more than half of the lifetime has passed (ASP.NET `SlidingExpiration` rule), not on every response. `Secure` is set when the request arrived over HTTPS — detected from the URI scheme or `X-Forwarded-Proto` (the Rust listener itself is HTTP, typically behind a TLS reverse proxy).
- Cookie-authenticated state-changing requests from another origin are rejected (403 `Cross-site request rejected`) based on `Sec-Fetch-Site`/`Origin`; a valid `X-Api-Key` still wins. Detail in 02 §Authorization model.
- Pre-onboarding: every protected route returns 403 `onboardingRequired`; the UI then redirects to onboarding. After onboarding with `auth_enabled=false` everything is open.
- CORS: none configured (same-origin UI). `AllowedHosts=*` (no host filtering).
- Anonymous routes: login, authenticated, users/any, version, health. **Decided (09 Q2):** signup, onboarding and apikey/generate are anonymous only while `onboarding_completed != "true"`; afterwards they follow the normal rule (the original left them anonymous forever).
- The event stream `/api/events` follows the normal rule (the original SignalR hubs had no auth; 09 Q3).
- Every cookie-authenticated request checks that the user still exists; a deleted user’s cookie is rejected with 401 and cleared (09 Q45 FIX).
- Boolean settings are read as `value == "true"` everywhere (09 Q12 FIX).

## Logging

- Console logger with colour/format: message tags `|Green|…|/Green|`, `|Red|`, `|Orange|` embedded by the app for the UI log viewer (the console writer translates them to ANSI colours; the in-memory sink keeps the raw tags and the UI converts them to HTML spans).
- In-memory ring buffer for the log viewer: ≤1000 entries, ≤24 h, in release builds; `GET /api/logs/stream` (02).
- Default filter: `info`, with `sqlx`, `sea_orm`, `hyper` and `reqwest` at `warn`; `RUST_LOG` overrides it. (The original’s `Microsoft.AspNetCore`/`HttpClient`/`EntityFramework`/`Hangfire`/`FluentMigrator` categories no longer exist.)

## Deployment & filesystem assumptions

- Container (multi-arch amd64/arm64): app root `/app`, volume `/app/config` (sqlite DB, encryption key file), media mounted by the user (e.g. `/movies`, `/tv`) at paths that must match what Radarr/Sonarr report after **path mappings** (05 §1). Writable media dirs required (subtitles are written beside the source). The process runs as the fixed non-root user `lingarr` (uid/gid 1000); use `--user`/`--userns=keep-id` to match mounted-file ownership. Details in `docs/container.md`.
- `ffmpeg` and `ffprobe` must be installed in the runtime image (embedded subtitle extraction; 09 decision 7).
- Static data needed at runtime: `index.html` + the Trunk `dist/` assets served from the web root. Language data is compiled into the binary (ICU4X, 09 decision 4); the OpenAI supported-language list is bundled in the provider crate.
- `GET <BASE_PATH>/api/health` (anonymous, not in the original) returns 200 `{"status":"ok"}` once the server is serving; it is meant for container healthchecks.
- The DB must be reachable at startup; migrations run synchronously before serving and a failure aborts startup (users rely on a healthcheck/`depends_on`).
- Build: `trunk` builds the WASM app into `crates/web/dist`; `cargo build` produces the server. Version string from `VERSION` (`0.0.0-dev` ⇒ `isDevelopment=true`). The `Containerfile` installs Trunk and ffmpeg, cross-compiles the server and serves `/app/web`.
- Dev-only tooling in the original (job dashboard at `/hangfire`, Swagger UI) is not required.
