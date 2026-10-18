# w2-media report

## Status

Complete. `./ci.sh --quick -p lingarr-media` passes formatting, Clippy with warnings denied, and 21 tests (one optional FFmpeg test ignored by default). The ignored test also passed when run explicitly with the installed ffprobe/ffmpeg binaries. Changes are confined to `crates/media`, this report, and Cargo's generated workspace lockfile. Branch: `rm/w2-media`. No push or containers.

## Implemented

- `MediaService` holds `Arc<dyn LanguageCatalog>`, `Arc<dyn FfmpegRunner>`, the configured cache root, shared probe memo, and per-MKV extraction locks. All public items have spec-linked documentation, enforced with `deny(missing_docs)`. `DEFAULT_CACHE_ROOT` exposes `/app/subtitle-cache`; the application supplies its configured root to `MediaService::new`.
- `scan_sidecars(dir)` uses recursive `tokio::fs` traversal, groups results globally in `.srt`, `.ssa`, `.ass` order, accepts extension casing, reverse-searches filename parts, removes the last caption token before language detection, calls the catalog for normalization, and implements the ambiguous `hi` fallback. Missing directories return an empty list with an informational reindex hint. Results use the existing `lingarr_types::media::Subtitle` shape.
- `FfmpegRunner` is a small object-safe, asynchronous boundary with `probe` and `extract` methods. `ProcessFfmpegRunner` invokes `ffprobe -v error -show_streams -of json <mkv>` and `ffmpeg -i <mkv> -map 0:N -y <output>` directly through `tokio::process`, without a shell. It drains stdout/stderr concurrently, logs stderr on process failures and timeouts, kills/reaps timed-out children, and enables kill-on-drop. The timeout is configurable at construction (two minutes by default).
- `extract_subtitles(mkv, media_file_name)` filters non-subtitle streams in the real probe, then filters unsupported codecs and invalid languages, maps subrip/ASS/SSA to their required extensions, normalizes through the catalog, and takes the first eligible stream per normalized language. A failed first stream still owns that language, matching the reference's first-wins behavior. Outputs mirror the absolute MKV directory under the cache root and retain the requested media base name. Directories are created as needed. Probe failures return an empty list; individual extraction failures allow later languages to continue. Missing binaries return an empty embedded list and warn once per shared service instance.
- Probe memoization has a ten-minute sliding lifetime and uses absolute path plus exact MKV mtime. Hits renew expiration, mtime changes invalidate old streams, failed probes are not memoized, and expired entries are discarded on access. Concurrent calls for the same MKV share its probe/extraction work; distinct MKVs remain independent.
- Q33 FIX: extracted files are reused only when their mtime is at least the MKV's mtime. A newer MKV triggers re-probing and re-extraction. Failed extraction removes partial output so a subsequent call retries. Both the free `prune_cache(root)` function and `MediaService::prune_cache()` remove orphaned supported subtitle files and empty directories, preserve the cache root, and return the number of deleted files. They retain live multi-dot and uppercase-extension MKVs, preserve unrelated files and cache symlinks, and propagate source-access errors instead of treating them as deletion evidence.
- `subtitles_for_media(dir, file_name)` returns embedded tracks first, followed by recursively discovered matching sidecars whose languages are absent from the embedded tracks. As specified, single-media embedded priority also suppresses caption sidecars for an embedded language.
- `subtitles_in_directory(dir)` recursively processes MKVs with at most four concurrent extraction futures and preserves the filesystem traversal order despite out-of-order completion. Embedded tracks precede sidecars. Directory supersession uses the specified case-insensitive base-name prefix and language comparison, and retains caption sidecars, language-less sidecars without that prefix, and subtitles for other media.
- Q25 FIX: `select_source_subtitle(subtitles, source_codes, ignore_captions)` normalizes both discovered and configured languages through the catalog, including aliases and regional/script casing. It selects by discovery order, preserves distinct available-language order, and returns `SelectedSourceSubtitle { subtitle, source_language, available_languages }`. With the exact setting string `"true"`, it prefers a caption-free subtitle of the chosen language and falls back to its first captioned subtitle. Invalid/empty discovered languages remain lower-cased in the availability report but cannot match a source setting.
- Dependencies use workspace versions only: `lingarr-core`, `lingarr-types`, `tokio`, `serde`, `serde_json`, `futures`, `thiserror`, `tracing`; dev-only `tempfile` and `lingarr-languages`.

## Not implemented

No numbered W2-media implementation item remains. HTTP handlers, application configuration loading, pipeline target filtering, and scheduling the prune helper from `CleanupJob` belong to downstream owners; the callable media APIs are implemented here without editing their crates.

## Spec gaps

Implementation choices where the brief did not specify mechanics:

- Directory order means native `read_dir` order with depth-first recursion, retained within each extension group and across MKV results; no alphabetical sort is introduced. Extensions are recognized case-insensitively.
- Recursive scans skip directory symlinks to avoid cycles. File symlinks are followed for discovery/extraction. Pruning does not traverse cache symlinks and recognizes a live symlinked MKV.
- Cache ownership is recovered from the required mirrored `B.lang.ext` naming rule: the final dot-delimited language suffix is removed to identify `B.mkv`. Callers must supply the actual MKV base name as `media_file_name`, as both combined-view methods do. No additional manifest or database schema is required. Pruning counts files, excludes directories, and leaves unsupported/unrecognized files alone. It assumes media mounts are available; it cannot distinguish a missing mount from a deleted directory.
- Relative MKV paths are resolved against the working directory before mirroring into the cache. Dot components are normalized, and media base names containing path separators are rejected.
- Scan/prune filesystem errors other than missing directories propagate as the existing core I/O error. Extraction errors are logged and converted to empty/partial results according to the probe/stream failure rules. Missing-binary warnings are scoped to a service instance, so API/pipeline callers should share one instance.
- No timeout setting was specified in 08; runner construction accepts a duration and defaults to 120 seconds per child. No runtime configuration key was added.

## Requested changes

No additional dependencies or frozen-interface changes are requested.

Integration owners should share one `MediaService`, supply `SubtitleCache:RootPath` (default `DEFAULT_CACHE_ROOT`), call `subtitles_in_directory` for `POST /api/subtitle/all`, call `subtitles_for_media` and `select_source_subtitle` in the pipeline, and call the service's `prune_cache` helper from `CleanupJob`. Pipeline target comparisons must normalize configured targets through `LanguageCatalog::normalize` before comparing against `available_languages` (Q25); those comparisons are outside this crate's ownership.

## Tests

Every test cites 05 §3 and, where applicable, §8/Q25/Q33.

- `./ci.sh --quick -p lingarr-media`: PASS — formatting, all-target Clippy with `-D warnings`, 21 passing tests, one ignored integration test, doc tests.
- `cargo test -p lingarr-media real_ffmpeg_generated_mkv -- --ignored`: PASS — generates a one-second MKV with a tagged SubRip stream using FFmpeg, probes the real stream index/language, extracts it through the production runner, checks content and metadata, and verifies cache reuse. This is the documented command to repeat the optional test; it requires both binaries on PATH and FFmpeg's lavfi/FFV1 support.
- Sidecar table: neutral/ISO/regional/Chinese codes, aliases, case, all caption tokens, Hindi ambiguity, repeated tokens, no language, multi-dot names, and Q14 title-word parsing. Additional tests cover extension grouping, nested recursion, ignored formats, missing directories and I/O errors.
- Fake extraction: all supported codecs, unsupported/invalid/missing tags, normalized duplicate suppression, exact output path and metadata, preexisting cache reuse, equal-mtime reuse, Q33 upgrade refresh, probe memo hit/mtime miss/sliding renewal/expiry, failed probes, missing ffprobe/ffmpeg, stream failure continuation and partial-file cleanup, and simultaneous calls for one MKV.
- Cache pruning: orphan files removed, live multi-dot/uppercase-extension and symlinked MKVs retained, empty directories removed, root retained, missing cache root, unrelated files retained, and cache symlinks left untouched.
- Combined views: single-media filtering/fallback and embedded priority, directory case-insensitive supersession, caption retention, unrelated media and language-less sidecars, no-MKV/missing-directory behavior, nested MKV traversal, delayed out-of-order probes, and the four-MKV concurrency limit.
- Source selection: catalog normalization of both sides (ISO aliases, regional codes, underscores and Chinese aliases), discovery-order precedence over settings order, distinct available-language order, invalid/empty/nonmatching input, exact-string caption preference, and caption-only fallback.
- Real `IcuLanguageCatalog` integration covers sidecar discovery, embedded extraction with the fake runner, bibliographic aliases (`fre`, `chi`), regional casing, Hindi/Q14 behavior, invalid `und`, and Q25 source selection.
- Runner tests cover ffprobe JSON stream filtering/missing optional fields/malformed output, process exit status with captured stderr, missing executable classification, and child timeout.
