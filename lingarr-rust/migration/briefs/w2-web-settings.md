# w2-web-settings: Settings pages (integrations, services, request templates, subtitle, automation, mapping, tasks, logs)

Agent kind: codex      Crate you own: `crates/web` (only the files listed below)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate). Commit on your branch (`rm/w2-web-settings`) with conventional-commit messages. Don't push.

The app shell is merged (W1-web-shell), and its Authentication settings page is done. Follow `crates/web/README.md` and the "How Wave 2 adds a page" section of `migration/reports/w1-web-shell.md` (including its "Review fixes": the API transport layer and testable flow functions). The shared autosaving inputs (`SettingInput`/`SettingToggle`/`SettingSelect`, 01 G7/G8) already exist: use them.

## Read first
- `docs/specs/01-frontend-use-cases.md` §Global behaviour, §Settings (S1–S8)
- `docs/specs/02-http-api.md` §Settings, §Translate (`/languages`, `/models?service=`), §Request templates, §Mapping, §Directory, §Schedule, §Logs, §Webhooks (URLs only)
- `docs/specs/03-realtime.md` (`SettingUpdate`, `JobStateUpdated`), `docs/specs/08-runtime-config.md` §Logging (log entry shape, colour tags)
- `docs/specs/06-ai-providers.md` (which services are AI providers, which support batch, their settings keys)
- `docs/specs/09-quirks-and-open-decisions.md` decisions 9, 10 (per-service model listing: pass `?service=<id>` from each panel), 11 (Mapping sidebar entry after Integrations), 13, and Q36 (FIX: webhook URLs include `BASE_PATH` and the card says `X-Api-Key` is required when auth is on), Q37 (show the server's 400 reason)
- `crates/types` (every payload), `crates/core/src/settings` (key names), `crates/web/src/{api,components,events.rs,state}`
- Reference: `../Lingarr.Client/src/pages/Settings*`, `../Lingarr.Client/src/components/features/settings/**`, `../Lingarr.Client/src/store/{settings,schedule,mapping,directory,logs}*`
- Contract fixtures `tests/contract/fixtures/02-settings.json`, `03-mapping-directory.json`, `06-schedule-webhooks.json`, `07-system.json`: real bodies for fakes.

## Implement
S1–S8 exactly as 01 says, with the FIXes from 09: decision 10 (models per service), decision 11 (sidebar "Mapping" entry after Integrations; the sidebar lives in `components/layout/settings_layout.rs`, a minimal edit there is allowed), Q36 (webhook card), Q37 (show the 400 reason). Logs page (S8) opens its own `EventSource` on `api/logs/stream` (the one allowed second stream), with the 5 s reconnect, level filter, export (`Blob`/`Url`/`HtmlAnchorElement`: add these `web-sys` features in `crates/web/Cargo.toml`), auto-scroll, clear and colour-tag highlighting.

Files you own: `pages/settings/*` except `authentication.rs`, `api/{schedule,mapping,directory,logs,templates}.rs`, a new `api/translate.rs` (move `translate_file`/`translate_bulk` there from `api/media.rs` if that file already has them on your base, and update the callers), new components under `components/settings/`, the sidebar entry in `settings_layout.rs`, and the `web-sys` features in `crates/web/Cargo.toml`. Keep any other shared-file change minimal and explain it in the report. Don't touch the other W2 web tasks' files (`pages/dashboard.rs`, `pages/media/*`, `pages/translations/*`, `api/{media,statistics,translations}.rs` except the move above).

## Tests required
Through the fake transport: one test per use-case id (S1–S8, S2a, S2b) checking the calls made and the resulting state, plus the pure helpers (service list ordering/duplicates/remove-disabled, prompt placeholder validation, cron/number validators, breadcrumb navigation, log colour-tag parsing, level filter, webhook URL with base path). Each test cites its id (`// 01 S6`) or Q/decision id.

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, other crates, `docs/`, other `migration/` files.
- Don't run podman, don't start the server.

## Done when
- `./ci.sh --quick -p lingarr-web` passes, and `./ci.sh` (full; includes the web release build) passes or fails only for reasons outside your files (say which).
- Report `migration/reports/w2-web-settings.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
