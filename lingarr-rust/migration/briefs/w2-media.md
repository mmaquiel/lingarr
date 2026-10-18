# w2-media: subtitle discovery, embedded MKV extraction, combined views, source selection

Agent kind: codex      Crate you own: `crates/media` (package `lingarr-media`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Stay there (don't `cd` into a crate). Commit on your branch (`rm/w2-media`) with conventional-commit messages. Don't push.

## Read first
- `docs/specs/05-domain-logic.md` §3 (whole), §8 (what "valid" and "normalized" mean; you call the catalog, you don't reimplement it)
- `docs/specs/02-http-api.md` §Subtitle (`Subtitle` shape; `POST /subtitle/all`)
- `docs/specs/04-background-jobs.md` `CleanupJob` row (you provide the prune helper it calls)
- `docs/specs/08-runtime-config.md` (the subtitle cache root; default `/app/subtitle-cache`)
- `docs/specs/09-quirks-and-open-decisions.md` Q25, Q33
- `crates/core` (`LanguageCatalog` + `FakeLanguageCatalog`, `error`), `crates/types` (`Subtitle`), `crates/languages` (the real catalog, for an integration test), `crates/subtitles` (nothing to reuse unless it fits)
- Reference: `../Lingarr.Server/Services/Subtitle/**` (`SubtitleService`, the extraction service, `SelectSourceSubtitle`), `../Lingarr.Server.Tests/**/Subtitle*`

## Implement
1. **Sidecar scan** (05 §3.1) over `tokio::fs`, recursive, extension order `.srt`, `.ssa`, `.ass`, the reversed-parts parsing, caption tokens, the `hi` special case, missing dir → empty with an info log.
2. **Embedded extraction** (05 §3.2) by shelling out to `ffprobe -show_streams -of json` and `ffmpeg -i <mkv> -map 0:<N> -y <out>` (09 decision 7) through a small `FfmpegRunner` trait, so tests can use a fake; the real runner uses `tokio::process` with a timeout and logs stderr on failure. Probe memo: 10 min sliding, keyed by path + mtime. Missing binaries → warn once, empty list.
3. **Q33 FIX**: re-extract when the MKV's mtime is newer than the cached file; `prune_cache(root, ...)` deletes cached files whose MKV no longer exists (and empty dirs) and returns a count, for `CleanupJob` to call.
4. **Combined views** (05 §3.3): single media (`dir`, `fileName`) and directory listing (≤4 MKVs in parallel, directory order preserved, superseded-sidecar rule).
5. **Source selection** (05 §3.4) with the **Q25 FIX** decided in 09 (read its Suggested/Resolution entry and follow it exactly).
6. A `MediaService` (or similarly named) struct holding the catalog, the runner and the cache root, with doc comments citing 05 §3 on every public item: this is the API W2-pipeline and W2-api will call.

Dependencies (workspace versions only): `lingarr-core`, `lingarr-types`, `tokio`, `serde`, `serde_json`, `futures`, `thiserror`, `tracing`, `chrono`; dev: `tempfile`, `lingarr-languages`. Ask in the report if something else is unavoidable.

## Tests required
- Sidecar parsing table (language/caption/`hi`/no language/multi-dot names/case), extension order, recursion, missing dir.
- Extraction with the fake runner: codec filter, invalid/duplicate language skipped, output path rule, existing file reused, Q33 re-extract when newer, stream failure doesn't abort others, probe failure → empty, memo hit/miss on mtime change.
- Prune: orphaned cache files removed, live ones kept.
- Combined views: embedded priority, superseded rule (caption sidecars kept), parallel listing keeps order.
- Source selection incl. Q25 and `ignoreCaptions`.
- One test with the real `lingarr-languages` catalog. If `ffprobe`/`ffmpeg` are on PATH, one `#[ignore]`d test that extracts from a generated MKV (document how to run it).
- Each test cites its spec (`// 05 §3.1`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, `crates/db`, other crates, `docs/`, other `migration/` files.
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-media` passes.
- Report `migration/reports/w2-media.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
