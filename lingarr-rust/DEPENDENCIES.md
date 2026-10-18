# Dependencies

Every crate in `Cargo.toml` `[workspace.dependencies]` with its reason. Agents don't add crates: they request them in their report, and the orchestrator decides (docs/specs/10-execution-plan.md §2).

| Crate | Used by | Reason |
|---|---|---|
| tokio | server, jobs, media, translation | async runtime; `process` for ffmpeg, `fs` for subtitle files |
| tokio-util | jobs, translation | `CancellationToken` for job/request cancellation |
| futures | several | `Stream`/`StreamExt` and join helpers |
| axum | server | HTTP server, routing, SSE responses |
| axum-extra | server | signed session cookie (`cookie-signed`), no session store |
| tower-http | server | static files (web build), request tracing, gzip |
| reqwest | providers, integrations, server (version check, image proxy) | HTTP client, rustls only; the `cookies` feature only as a server dev-dependency (test cookie jar) |
| serde, serde_json | all | (de)serialisation; JSON settings values and API payloads |
| sea-orm, sea-orm-migration | db (sea-orm also server, jobs, integrations: entity queries) | ORM over SQLite/Postgres chosen at runtime (09 decision 15); portable migrations (09 decision 12, 10 §2) |
| chrono | db, types, jobs, translation, server, integrations | timestamps; matches SeaORM `with-chrono` |
| uuid | jobs | job ids |
| croner | jobs | 5-field cron parsing for recurring jobs |
| thiserror | libraries | error enums |
| anyhow | server binary only | top-level error handling |
| tracing, tracing-subscriber | all / server | logging; custom layer feeds `/api/logs/stream` |
| aes-gcm | db | encrypted settings (09 decision 5) |
| pbkdf2, sha2, hmac | server, core | password hashes (07 §users), media hash (05 §5) |
| rand | db, server | nonces, API keys, salts |
| base64 | db, server, core | encrypted values, API keys, hash encoding |
| subtle | server | constant-time API key comparison |
| regex | subtitles | markup removal, time lines |
| icu_locale | languages | locale parsing, canonicalisation, fallback chains (09 decision 4) |
| icu_experimental | languages | English display names (pinned exactly: unstable API) |
| leptos, leptos_router | web | UI framework (CSR) and routing (09 decision 13) |
| gloo-net | web | fetch + EventSource |
| web-sys, wasm-bindgen | web | browser APIs (localStorage, base URI, downloads) |
| console_error_panic_hook | web | readable panic messages in the browser console |
| wiremock (dev) | providers, integrations, server | HTTP mocks |
| tempfile (dev) | subtitles, media, db, server | temp dirs/files in tests |
