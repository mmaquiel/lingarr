# w1-subtitles: subtitle formats, markup, timing, output naming

Agent kind: codex      Crate you own: `crates/subtitles` (package `lingarr-subtitles`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-subtitles`) with conventional-commit messages. Don't push.

A pure crate: no database, no network. File I/O only for reading/writing subtitle files.

## Read first
- `docs/specs/05-domain-logic.md` §4, §9 (all), §10 (all)
- `docs/specs/09-quirks-and-open-decisions.md` Q7, Q8, Q15 (rows in the quirk table and in §Resolution)
- `crates/core` (merged): `languages::LanguageCatalog` + `FakeLanguageCatalog`, `error`
- `crates/types`: subtitle-related payloads (use them where they describe the same thing; don't duplicate)
- Reference: `../Lingarr.Server/Services/Subtitle/{SrtParser,SrtWriter,SsaParser,SsaWriter,SubtitleFormatterService}.cs`, `../Lingarr.Server/Services/SubtitleService.cs` (`CreateFilePath`, overlap fix, translator info)
- Original tests to port: `../Lingarr.Server.Tests/Services/Subtitle/{SsaWriterTests,SsaParserTests,SubtitleFormatterServiceTests}.cs`, `../Lingarr.Server.Tests/Services/SubtitleService/CreateFilePathTests.cs`, `../Lingarr.Server.Tests/Services/MediaSubtitleProcessor/SubtitleFormatTests.cs`, and the subtitle parts of `../Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs`

## Implement
1. **Model**: `SubtitleItem` (05 §9 item model incl. SSA dialogue meta) and `SubtitleDocument` (items + SSA header data: script info, styles, events format, wrap style) so a parse → write round trip keeps everything 05 §9.5 needs.
2. **`remove_markup`** (05 §9.2), exactly the documented order and regexes.
3. **SRT read** (05 §9.1) with the Q15 change: cues split on blank lines; keep the tolerant behaviour for malformed files (numeric line after a complete cue still starts a new cue when there's no blank line). UTF-8 with BOM detection.
4. **SSA/ASS read** (05 §9.3) incl. old files without Layer, wrap styles and karaoke detection.
5. **SRT write** (05 §9.4) with Q8 renumbering from 1, and **SSA write** (05 §9.5) incl. strip-formatting, fallback style and centisecond truncation. Both write UTF-8 without BOM and **replace** the target atomically (temp file in the same dir + rename, Q7).
6. **Format dispatch**: by extension (`.srt`, `.ssa`, `.ass`; case-insensitive) → parser/writer; unknown → `LingarrError::InvalidInput`.
7. **Timing** (05 §10): `fix_overlapping_subtitles` (integer ms, exactly the algorithm) and `add_translator_info(service_id, model)`.
8. **`create_file_path(original, target_language, tag, cache_root, &dyn LanguageCatalog)`** (05 §4) incl. caption tokens, empty target (remove-language-tag mode) and the cache-root mapping on a path boundary.

Dependencies (workspace versions only): `lingarr-core`, `lingarr-types` (only if you use its payloads), `regex`, `thiserror`, `tracing`; dev: `tempfile`. Ask in the report if something else is unavoidable.

## Quirks
- Q7: writers truncate (atomic replace). Test: overwrite a longer existing file, no stale bytes.
- Q8: SRT cue numbers are 1..n in output, translator-info cue is 1.
- Q15: blank-line separation; cue text `42` stays text.

## Tests required
- Port every case of the original tests listed above (same inputs, same expected outputs, except where a quirk above says FIX; then cite the Q id).
- Round trips for SRT and SSA, BOM input, `- >`/`->` separators, fraction padding, swapped times, ≥60 min/s rejection, karaoke grouping edge (exactly 700 ms; 2 vs 3 distinct texts), overlap fixer on hand-computed cases (interior, first, last), translator info with a first cue before 5 s.
- Each test cites its spec (`// 05 §9.1`, `// Q15`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, other crates, `docs/`, other `migration/` files.
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-subtitles` passes.
- Report `migration/reports/w1-subtitles.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests), committed.
