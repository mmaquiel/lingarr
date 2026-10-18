# w1-subtitles report

## Status

Complete for W1-subtitles (05 §4, §9–10). `./ci.sh --quick -p lingarr-subtitles` passes formatting, Clippy with `-D warnings`, and 36 tests. No unresolved decision blocks this crate. Changes are confined to `crates/subtitles`, this report, and Cargo's generated workspace lockfile. No containers were run.

## Implemented

- `SubtitleItem`: position, integer millisecond start/end (`i64`), raw/plaintext/translated line lists, karaoke exclusion, and optional SSA dialogue metadata. `SubtitleDocument` owns the shared optional `SsaFormat`: verbatim script info, styles, event format, and wrap style. Header data is not duplicated per cue. Existing `lingarr-types` subtitle payloads describe discovery/API records rather than parsed cues, so none were duplicated or added as a direct dependency.
- `remove_markup`: the specified drawing-block/tag/escape/whitespace/vector-prefix operations in order. Regexes are compiled once. Rust regex has no lookahead; the vector predicate consumes the final whitespace/end instead, with equivalent matching behavior.
- `parse_srt`: BOM handling, blank-line boundaries (Q15), numeric text preservation, recovery of cues lacking blank separators, all three time separators, fraction padding/truncation, swapped endpoints, minute/second validation, and safe skipping of malformed blocks.
- `parse_ssa`: script/style/event sections, column maps, legacy V4/Marked metadata and omitted-Layer fallback, comma-containing text, every wrap mode (including unknown values), decimal timestamps, invalid-dialogue skipping, and the required hard error when no dialogues survive. Karaoke detection uses immediate predecessors, equal styles, inclusive absolute 700 ms gaps, and at least three distinct nonblank plaintext values.
- `render_srt`: translated lines, sequential numbering from 1 (Q8), integer millisecond formatting. `render_ssa`: generated title, retained script/style data, canonical event format and line joins, source Default style or resolution-scaled fallback, stripped style/effect, raw-text fallback, and truncated centiseconds. Rendering does not mutate source metadata.
- `SubtitleFormat::from_path`, `parse_bytes`, `read_subtitles`, `write_subtitles`: `.srt`/`.ssa`/`.ass`, case-insensitive dispatch; unknown extensions return `LingarrError::InvalidInput`. File reads use UTF-8 with optional UTF-8 BOM; writes use UTF-8 without BOM. Writers exclusively create a temporary file in the target directory, write/sync/close it, then rename over the target (Q7). Failed writes/renames clean up the temporary; concurrent writes publish complete versions. Empty SSA documents leave targets untouched, as specified; empty SRT documents replace targets with empty files.
- `fix_overlapping_subtitles`: exact sequential integer-ms algorithm, raw-word optimal durations, floor division when borrowing, first/last rules, and tracing counts. `add_translator_info`: capitalization, optional model, the 500 ms minimum / 5 s default, position 0 internally (renumbered on SRT output), and preserved document header.
- `create_file_path`: reverse-search removal of one caption and one language, catalog normalization, lower-cased target/caption/tag, empty-target mode, original extension, and case-insensitive cache-root mapping on a directory boundary (including equality and trailing separators).
- `to_subtitle_lines`: pure formatting helper from the referenced translation tests (05 §7.2 step 6): CRLF handling, preserved line counts, mismatch collapse, and greedy 42-character wrapping. It follows the reference's UTF-16 character counting and preserves long individual words.
- Dependencies use workspace versions only: `lingarr-core`, `regex`, `tracing`; dev-only `tempfile`. Cargo.lock records their resolution; no workspace manifest or dependency-policy edits were needed.

## Not implemented

No numbered W1 implementation item remains unimplemented. Network translation, provider selection, duplicate-translation caching, context windows, persistence/progress, and media request selection are downstream pipeline/media responsibilities (10 §W2-pipeline and §W2-media), not implementations in this pure crate. Their end-to-end assertions from the referenced test files cannot execute here without implementing or editing the off-limits crates; the subtitle assertions and remaining integration coverage are mapped below.

## Spec gaps

Decisions made without waiting:

- Q15 cannot distinguish arbitrary numeric text from a missing-separator cue number by the number alone. Recovery requires a complete current cue and a numeric line immediately followed by a valid time line. A final numeric text line such as `42`, including a cue containing only `42`, remains text.
- The brief asks for a document-level header while 05's source model attaches the same header to every item. The Rust document owns it once; prepending translator information leaves it intact automatically. Consumers should pass the document to SSA rendering rather than copying header data onto cues.
- Source parsers take readable/seekable .NET streams. Rust exposes in-memory text/bytes and file paths; there is no stream object or runtime seekability check. The original nonseekable-stream exception test is therefore inapplicable to this API. Invalid bytes and filesystem errors have direct coverage instead.
- SRT rendering intentionally uses translated lines only, as specified in 05 §9.4. For a source-only SRT round trip, callers explicitly copy `lines` to `translated_lines`; SSA instead has the specified automatic raw-line fallback. SSA round trips canonicalize title/events and use centisecond precision, as required.
- The metadata fallback is the reference's literal `Marked=0`; a parsed ASS Layer and a repaired omitted Layer retain `0`. SSA formatting stripping resets style/effect and selects a Default style; it does not remove inline tags again in the writer. The pipeline must remove markup before rendering, matching the reference and 05 §7.
- With first-cue starts below 1000 ms, translator information's specified 500 ms minimum can overlap that cue. The implementation preserves this formula. Likewise, timing correction preserves the source algorithm's order and can produce negative cue times in severely malformed input; it does not add undocumented clamps or sorting.

## Requested changes

No additional dependency or W1 design change is requested. Integration owners should use `SubtitleDocument` and complete the following cross-crate test assertions when those crates are implemented:

- W2-media / pipeline: the original `SubtitleFormatTests` request assertions (`en` → `ro`, correct subtitle path/format, first source selected when all three formats coexist). This crate tests real parsing/writing for each format and the exact `test.movie.en.*` filename forms; it does not create translation requests.
- W2-pipeline: the call counts, per-unit preservation, blank/excluded pass-through and progress, duplicate reuse/gaps, distinct context windows, translated-before context, missing batch-position fallback, and provider match/fallback assertions in `SubtitleTranslationServiceTests`. Its pure output-formatting cases are ported here; source karaoke exclusion and raw animation fallback are independently tested here. Provider/network/persistence behavior is deliberately left to its owning crate.

## Tests

`./ci.sh --quick -p lingarr-subtitles`: PASS (formatting, Clippy all targets with warnings denied, 36 tests, doc tests). Every Rust test cites its spec/Q id.

- All original formatter inputs/expected results are covered in a table, including drawing mode, multi-path/nested/mixed tags, negative/decimal/scientific vector coordinates, command boundaries and unclosed drawing tags. The C# null case maps to an empty Rust string.
- All five original SSA writer cases use the same raw/translated/style inputs and expected style/vector results. Additional cases cover complete header defaults, font-size defaults/minimum/invalid resolution, metadata defaults, style/effect reset without input mutation, canonical line joining, empty output and centisecond truncation.
- Original SSA parser data cases are ported using 20 fixtures copied from the original inputs, plus the parameterized wrap cases. They cover timing/text/metadata, multiple cues, tags/commas, V4/V4+ styles, events/WrapStyle capture, all vector cases, the real 24-line karaoke sample, stacked duplicate layers, two distinct fragments, staggered and long-tail groups, ordinary spaced dialogue, omitted Layer, and no-dialogue failure. The original stream-capability guard is replaced by the API decision above. Added cases exercise missing Name/reordered columns, malformed dialogues, unknown wrap values, descending start times, exact 700/701 ms boundaries and two-vs-three distinct texts.
- SRT tests cover numeric-only and trailing numeric text (Q15), blank and missing-blank boundaries, BOM/CRLF/trimming/markup, `-->` / `- >` / `->`, optional/padded/truncated fractions, swapped times, minute/second rejection, overflow/bad blocks, translated-line semantics, >24-hour times, round trips, and cue renumbering (Q8).
- All four original CreateFilePath cases retain the exact paths and expected output. Additional naming tables cover every caption token, normalized ISO/regional codes, unknown/empty targets, tag casing, reverse-search removal, extension preservation, mixed-case cache prefixes, root equality, trailing slashes, and sibling paths sharing the cache prefix.
- Timing tests use hand-calculated outputs for both-neighbor borrowing, constrained and odd division cases, limited slack, raw word counts, first/last cues, exact buffer boundaries, maximum/minimum optimal durations, no overlap and empty/single inputs. Translator-info tests cover early starts, the 500 ms floor, exactly 5 s, optional model, SRT numbering and SSA header preservation.
- File tests verify actual dispatch and UTF-8/no-BOM output for all extensions and casing variants, input BOM/errors, unknown-extension and filesystem errors, overwrite of much longer files without stale bytes (Q7), concurrent atomic replacement, failed-publication cleanup and empty-document semantics.
- Translation-formatting cases retain the original Spanish outputs, source line counts, preserved newlines, mismatch collapse, and long-translation wrapping; boundary cases cover CRLF, empty/trailing lines, exact widths and long words.
