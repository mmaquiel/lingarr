# w1-integrations

## Status

Complete on `rm/w1-integrations`. The required `./ci.sh --quick -p lingarr-integrations` passes with SQLite and PostgreSQL exercised. Changes are confined to `crates/integrations`, its generated workspace lockfile dependency entry, and this report.

## Implemented

- `normalize` and `PathMapper::load` / `convert_and_map` implement 05 §1: backslashes, leading whitespace, drive removal, empty input, media-type filtering, ascending stored IDs, and cumulative replace-all substring mappings.
- Typed upstream models and `RadarrClient` / `SonarrClient` implement all endpoints in 05 §2. Settings are read on each request through `SettingsStore`; secrets use `get_decrypted`. Missing URL/key or JSON null returns `Ok(None)` without changing the library. API keys are query-encoded, existing endpoint queries are retained, and base URL path prefixes are supported. Non-2xx responses retain their numeric status and body in `LingarrError::Http`.
- `IntegrationClient::fetch_image(kind, path)` and convenience methods on each client return content type and an on-demand `ImageStream` of byte chunks. The path starts at the first case-insensitive `MediaCover`; existing query parameters are retained. Missing settings return the exact configuration message from 02. Missing content type defaults to `application/octet-stream`. The route can map upstream errors to 404.
- `MovieSync::sync_all` and `ShowSync::sync_all` fetch the source list, process parent items in batches of 100, reconcile removals, and commit exactly one database transaction. SeaORM saves each entity within its batch; batches never commit independently. Failures explicitly roll back. Removal queries also use chunks of 100 to avoid large bind lists. Summaries report configuration state, parent inserts/updates/removals, skipped movies, season/episode upserts, episode cleanup, image reconciliation, and batch counts.
- Movie synchronization handles file-bearing movies, mapped file names/directories, UTC dates, title updates, default include on insert, and preservation of existing include flags, age thresholds and media hashes. A no-file movie is skipped but its upstream ID still protects an existing row from removal. Absent movies and their images are deleted.
- Show synchronization maps show paths, defaults missing dates to now, upserts every listed season, and computes season paths from the first file-bearing episode with the required normalization/directory/leading-slash/mapping order. Seasons without files receive an empty path. Episode file paths/dates are fetched once per file-bearing episode; the first result is reused for the season path. Episode cleanup is scoped to its season and uses all current upstream IDs, including episodes without files. Existing include flags, show thresholds and episode hashes are preserved. Absent shows cascade through seasons, episodes and images.
- Image reconciliation handles query stripping, add/update/delete by cover type, invalid entries, and preservation when the source image list is absent or empty.
- `ArrMediaSync` implements all four `lingarr_core::arr::MediaSync` methods. Existing local IDs bypass HTTP. Missing movies sync individually; missing episodes sync their entire embedded series. A Sonarr 404 during lookup or series synchronization rolls back any partial work, performs a full show resync, and repeats the lookup. Other failures become `None` with a warning.
- Q19 code review: client request URLs and keys are never logged. URL-bearing reqwest errors are replaced by fixed messages and are not retained as error sources, including JSON/body/stream failures. Get-or-sync warnings contain only external IDs and fixed messages, never upstream response bodies. Redirects are disabled so every non-2xx response follows the explicit error contract. Tests additionally verify that malformed URL/JSON errors do not expose URL/key text.
- Only permitted workspace-version dependencies are used. No additional dependency is needed; the stream exposes `Vec<u8>` chunks so it does not require a direct `bytes` dependency.

## Not implemented

None within the brief's scope. Job wrappers and image HTTP routes remain for W2, as assigned. Route-level range handling and HTTP error mapping belong to that image route; this crate provides the requested upstream stream.

## Spec gaps

- “Stored order” has no separate ordering column in `path_mappings`; ascending primary-key order is used.
- 05 §1 requires conversion of every stored upstream path, whereas the C# show implementation stores its raw path. The Rust implementation follows the spec and normalizes/maps the show's path too.
- Duplicate valid image cover types are not specified. The last valid source entry wins, with one row per type; existing duplicate rows are reconciled away.
- No rule removes seasons absent from a still-present series, so those seasons are retained. Episode cleanup applies to each season actually listed by Sonarr, and absent shows still cascade completely.
- The schema has no `file_path` column. The converted full movie/episode file path is used to derive the persisted `path` and `file_name`, as in the reference implementation.
- Malformed dates fail the transaction; RFC 3339 offsets are normalized to UTC, and timezone-free Sonarr file timestamps are interpreted as UTC. Missing/empty show dates default to now.

## Requested changes

None required. No changes to other crates, workspace dependency versions, schema, or specifications are needed.

## Tests

`./ci.sh --quick -p lingarr-integrations` passes formatting, Clippy for all targets with warnings denied, all **14 integration tests**, and doc tests. The final run completed with **14 passed, 0 failed, 0 ignored**.

Eleven database tests iterate over `lingarr_db::testing::test_databases()`: SQLite always runs, and PostgreSQL runs using the URL exported by `ci.sh` from the `dev/db.compose.yml` defaults. Configured Postgres failures are errors rather than skips. The other three tests cover pure normalization, HTTP client protocol/errors, and image streaming. Every test cites its specification.

Coverage includes normalization and ordered/filtering/substrings/cumulative mapping; encrypted keys with reserved characters; API endpoint queries and base URL prefixes; HTTP status/body and null/malformed responses; no HTTP calls when unconfigured; preservation of populated libraries on unconfigured/null full sync; image bytes/content type/fallback/path extraction/errors; movie insertion/update/include/threshold/hash/no-file/removal; image add/update/delete/duplicates/invalid/no-images behavior; show/season/episode paths, UTC dates, missing dates, includes, scoped cleanup and cascades; existing/fetched/unknown/no-file/error get-or-sync; initial-episode and file-fetch 404 full-resync paths, found/missing/failing resync outcomes; 101-parent movie/show batches; and complete rollback of first-batch and child mutations after later failures.

All integration HTTP traffic used wiremock. No real Radarr/Sonarr calls, container commands, or pushes were made.
