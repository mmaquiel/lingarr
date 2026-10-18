# w1-integrations: Radarr/Sonarr clients, path mapping, media sync, images

Agent kind: codex      Crate you own: `crates/integrations` (package `lingarr-integrations`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-integrations`) with conventional-commit messages. Don't push.

## Read first
- `docs/specs/05-domain-logic.md` §1, §2 (whole)
- `docs/specs/04-background-jobs.md` §Job catalogue rows `SyncMovieJob`, `SyncShowJob` (the sync behaviour; the job wrappers themselves are W2-automation's)
- `docs/specs/02-http-api.md` §Image proxy (you provide the upstream fetch; the route is W2-api's)
- `docs/specs/07-data-model.md` §Tables (movies, shows, seasons, episodes, images, path_mappings)
- `docs/specs/09-quirks-and-open-decisions.md` Q19 and any Q touching sync (search for "sync", "Radarr", "Sonarr")
- `crates/core` (merged): `arr::MediaSync` (+ `FakeMediaSync`), `settings` (`SettingsStore`, keys), `error`
- `crates/db` (merged): entities, `testing::test_databases()`
- Reference: `../Lingarr.Server/Services/Integration/**`, `../Lingarr.Server/Services/Sync/**` (or wherever `MediaSyncService`, `PathConversionService`, `ImageService` live), `../Lingarr.Server.Tests/Services/MediaService*.cs` where relevant

## Implement
1. **Path conversion** (05 §1): `normalize` and `PathMapper` (loads `path_mappings` for a media type in stored order; cumulative substring replace).
2. **Clients** `RadarrClient`, `SonarrClient` over `reqwest`: `GET {url}{path}{?|&}apikey={key}` (Q19: never log the URL), settings read through `SettingsStore` (`get_decrypted` for keys), "not configured" → `Ok(None)`, non-2xx → `LingarrError::Http { status, body }`. Typed models (serde) for exactly the consumed fields in 05 §2, tolerant of extra fields. Plus `fetch_image(kind, media_cover_path) -> Result<(content_type, bytes stream)>` for the image proxy (02 §Image proxy: everything from the first case-insensitive `MediaCover`).
3. **Sync** (05 §2): `MovieSync::sync_all` and `ShowSync::sync_all` with the documented upserts, season path rule, episode deletion per season, image rules, removals, batches of 100, **one DB transaction** per full sync (04). Return a summary (counts) so the job wrapper can log/report.
4. **Get-or-sync**: `ArrMediaSync` implementing `lingarr_core::arr::MediaSync` (movie and episode rules incl. the 404 → full resync path; errors → `None` with a warning).

Dependencies (workspace versions only): `lingarr-core`, `lingarr-types`, `lingarr-db`, `sea-orm`, `reqwest`, `serde`, `serde_json`, `chrono`, `futures`, `tokio`, `thiserror`, `tracing`; dev: `wiremock`, `lingarr-db` (feature `testing`). Ask in the report if something else is unavoidable.

## Tests required (wiremock for Radarr/Sonarr; DB tests on every engine via `test_databases()`)
- Path normalisation (backslashes, drive letter, leading whitespace, empty) and mapping (cumulative, substring, media-type filter, order).
- Movie sync: insert with default include, update keeps include/threshold, `hasFile=false` skipped, removal with images, image add/update/delete/no-images-unchanged.
- Show sync: seasons with and without files (empty path), episode upsert/delete per season, removal cascades.
- Get-or-sync: existing, fetched, `hasFile=false` → None, episode 404 → full resync then found / not found.
- Not configured → no HTTP calls; non-2xx error carries status and body; URL never in logs (assert on captured tracing output or by code review note).
- Each test cites its spec (`// 05 §2`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files.
- Don't run podman. No real Radarr/Sonarr calls.

## Done when
- `./ci.sh --quick -p lingarr-integrations` passes with Postgres exercised.
- Report `migration/reports/w1-integrations.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
