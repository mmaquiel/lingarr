# 05 – Domain logic

## 1. Path conversion & mapping

Applied to every path received from Radarr/Sonarr before it is stored.

1. `Normalize`: replace `\` with `/`; trim leading whitespace; if the 2nd char is `:` drop the first two chars (strip Windows drive letter).
2. `Map`: load `path_mappings` rows whose `media_type` equals the item kind (`Movie` for movies, `Show` for shows/seasons/episodes), in stored order. For each row, if the path **contains** `source_path`, replace **all** occurrences with `destination_path` (rows apply cumulatively, substring semantics—not prefix).
3. Empty input returns empty.

## 2. Media sync (Radarr / Sonarr)

HTTP to integrations: `GET {url}{apiPath}{"?" or "&"}apikey={decrypted key}`, JSON body. If url or key missing → treated as “not configured” (returns nothing / null). Non-2xx → error carrying status+body. Endpoints used:

| Purpose | Endpoint |
|---|---|
| all movies | `/api/v3/movie/` |
| one movie | `/api/v3/movie/{id}` |
| all series | `/api/v3/series/` |
| episodes of a season | `/api/v3/episode?seriesId={s}&seasonNumber={n}&includeImages=true` |
| one episode (also returns embedded `series`) | `/api/v3/episode/{id}?includeImages=true` |
| episode file path/date | `/api/v3/episode/{id}` → `episodeFile.{path,dateAdded}` |

Fields consumed — Radarr movie: `id,title,path,rootFolderPath,added,hasFile,movieFile.path,images[{coverType,url}]`. Sonarr series: `id,title,path,added,seasonFolder,rootFolderPath,seasons[{seasonNumber}],images`. Episode: `id,episodeNumber,title,seasonNumber,hasFile,series`.

**Movie upsert** (by `radarr_id`; skipped entirely if `hasFile=false`): `file_path = ConvertAndMap(movieFile.path, Movie)`; `file_name` = file name without extension; `path` = directory of the file; `date_added` = parsed `added` as UTC; title updated on every sync. New rows get `include_in_translation = radarr_default_include=="true"`. Existing rows keep their include flag and age threshold.

**Show upsert** (by `sonarr_id`): title, path, `date_added` = `added` (or now if missing); new → include = `sonarr_default_include`. For **every** season listed on the series: upsert season by (show, season_number) with `path` computed as: take the first episode of that season that has a file, fetch its file path, `Normalize`, take the directory, ensure it starts with `/`, then `ConvertAndMap(…, Show)`; empty string if no episode has a file. For each episode with `hasFile`: fetch file path/date, upsert by `sonarr_id` inside the season (episode_number, title, `file_name` without extension, `path` = directory, `date_added` UTC); new → include default. Episodes of that season whose Sonarr id is not in the *current list of that season* are deleted.

**Images** (movie & show): list of `{coverType,url}`; store one row per `type` with `path = url without query string`; existing type → path updated; types no longer present → deleted; entries missing type or url ignored; if the source has no images nothing is changed.

**Removal**: after a full movie sync, movies whose Radarr id is absent are deleted (with images). After a full show sync, absent shows are deleted (with seasons, episodes, images).

**Get-or-sync by external id** (used by webhooks and `/translate/content`):
- Movie: lookup by `radarr_id`; if absent, fetch `movie/{id}`; if unknown or `hasFile=false` → return 0; else upsert and return its id (errors, incl. 404, → 0).
- Episode: lookup by `sonarr_id`; if absent fetch episode (+embedded series); missing → 0; sync the **whole series** (`SyncShow`) and return the matching episode id or 0. On a 404 from Sonarr: fetch all series, sync them all (full resync), look the episode up again, else 0.

## 3. Subtitle discovery

Supported subtitle extensions: `.srt`, `.ssa`, `.ass`. Caption tokens (case-insensitive): `sdh, cc, forced, hi`.

### 3.1 Sidecar scan `GetAllSubtitles(dir)`
If `dir` doesn’t exist → empty (log hint to reindex). Recursively list files per extension in the order `.srt`, `.ssa`, `.ass`. For each file take the name without extension, split on `.`, **reverse** the parts, then:
1. `caption` = first part (from the end) equal to a caption token → lower-cased, removed from the parts.
2. `language` = first remaining part (from the end) that is a valid language code (see §8) → its **normalized** form (lower-cased culture name, e.g. `en`, `pt-br`, `zh-tw`); removed.
3. Special case: no language found but caption was `hi` → language `hi` (Hindi), caption cleared.
4. Otherwise language = `""`.
Record `{path, fileName (name w/o ext), language, caption, format (".srt" etc), isEmbedded:false}`.

### 3.2 Embedded MKV tracks `ExtractSubtitles(mkvPath, mediaFileName)`
Requires `ffprobe`/`ffmpeg` binaries on PATH. Cache root = config `SubtitleCache:RootPath` (default `/app/subtitle-cache`). Steps:
1. Probe subtitle streams (index, codec name, `language` tag). Memoize probe results for 10 min sliding keyed by `path + file mtime`.
2. For each stream in order: skip if codec not in `{subrip→.srt, ass→.ass, ssa→.ssa}`; skip if language tag not a valid code or cannot be normalized; skip if that normalized language was already taken (first wins).
3. Output path = `{cacheRoot}/{directory of mkv without leading '/'}/{mediaFileName}.{lang}{ext}`. If the file doesn’t exist: create directories and run `ffmpeg -i <mkv> -map 0:<streamIndex> -y <out>`; failure → warn and skip that stream.
4. Return `{path:out, fileName:"{mediaFileName}.{lang}", language, caption:"", format:ext, isEmbedded:true}`.
Whole-probe failure → empty list (warn). Stream-level failures never abort other streams.
**Cache lifetime:** an extracted file is never refreshed or deleted. When the MKV is replaced (upgrade), the probe memo is refreshed (its key includes the mtime) but the extraction is skipped because the output file already exists, so the **old track is reused**, and the cache directory only ever grows (09 Q33). A Rust port should re-extract when the MKV is newer than the cached file and prune entries whose MKV no longer exists.

### 3.3 Combined views
- `GetSubtitles(dir, fileName)` (single media): if `{dir}/{fileName}.mkv` exists, embedded = extract it; sidecars = scan(dir) filtered to `fileName == name` or `name.StartsWith(fileName + ".")`; result = embedded + sidecars whose language is **not** among embedded languages (case-insensitive). Embedded take priority.
- `GetSubtitles(dir)` (directory listing for UI): if dir missing → empty; extract every `*.mkv` found recursively (≤4 in parallel, directory order preserved); result = all embedded + sidecars that are **not superseded**. A sidecar is superseded when it has no caption **and** some mkv base name `B` has embedded tracks with `sidecar.fileName` starting with `B + "."` (case-insens.) and the same language.

### 3.4 Source subtitle selection `SelectSourceSubtitle(subtitles, sourceCodes, ignoreCaptions)`
`available` = set of lower-cased languages across the list (insertion order). `sourceLanguage` = first element of `available` that is in `sourceCodes` (else none). The membership test is **case-sensitive**, and `sourceCodes` come from the settings in picker casing (`pt-BR`, `zh-Hant`…), so a regional source language never matches the lower-cased discovered `pt-br` (09 Q25). Only all-lower-case codes such as `en` work. The subtitle = first with that language; when `ignoreCaptions=="true"` prefer the first one without a caption, falling back to the first. Returns `{subtitle, sourceLanguage, availableLanguages}` or none.

## 4. Output file naming `CreateFilePath(originalPath, targetLanguage, tag)`

1. Split the original file name (no ext) on `.`; reverse; remove one caption token (first match from the end, remembered lower-cased); remove one part that is a valid language code (first match from the end).
2. `target` = normalized lower-cased language code if `targetLanguage` is a valid code, else `targetLanguage` lower-cased as given; omitted if empty (setting `remove_language_tag`). With the tag removed, **every target language writes to the same file** (e.g. `Movie.srt`), and that file has no language, so discovery never sees the target as existing (09 Q37).
3. New parts = remaining base parts + `[target]` + `[caption]` + `[tag lower-cased if non-empty]`; join with `.`; add the original extension.
4. Directory = original directory, **except** when it lies inside the subtitle cache root (embedded source): map it back to the real media directory by taking the path relative to the cache root and prefixing `/`. Prefix test is case-insensitive and must be on a path boundary (`/app/subtitle-cache-x` is not inside `/app/subtitle-cache`).

Example: `/m/Movie.eng.srt` + `nl` → `/m/Movie.nl.srt`; with caption `Movie.en.sdh.srt` + `nl`, tag `lingarr` → `Movie.nl.sdh.lingarr.srt`. Output always has the **same extension/format as the source**.

## 5. Media subtitle processor (decides what to auto-translate for one movie/episode)

Used by the automated job and webhooks. Input: media row (path, file name, media_hash), type. Returns true iff at least one translation request was created.

1. If `path` or `file_name` is null → warn, false.
2. `subtitles = GetSubtitles(path, fileName)`; empty → false (no hash change).
3. `sourceLanguages`, `targetLanguages` = sets of `code` from the JSON settings; `ignoreCaptions` setting.
4. `hash = Base64(SHA256( join("|", sorted subtitle paths) + "|" + join(",", sorted source codes) + "|" + join(",", sorted target codes) + "|" + ignoreCaptions ))`. If media already has the same non-empty `media_hash` → false (nothing changed since last time).
5. If either language set is empty → warn, store hash, false.
6. Select the source subtitle (§3.4). None → warn, store hash, false.
7. `toTranslate = targets − selected.availableLanguages` (exact, **case-sensitive** string set difference: a target `pt-BR` is never seen as covered by an existing `pt-br` subtitle, unlike the bulk path, which lower-cases the target — 09 Q25).
8. If `ignoreCaptions=="true"` and any existing subtitle has a language in targets **and** a caption → log and skip: store hash, false.
9. Remove targets that already have a request for the same `media_id`+`media_type` in status Pending, InProgress or Completed. If none left → store hash, false.
10. For each remaining target create a request (§6) with the selected subtitle’s path/format and source language; store hash; true.
`media_hash` is also reset to `""` when a running job fails or is cancelled (so the next pass retries), and for all media when `source_languages` changes. Cancelling a request that is still **Pending** deletes its job before it runs, so the hash is **not** reset and automation does not retry that media until something else changes the hash (09 Q39).
Step 9’s guard depends on Completed request rows, which `CleanupJob` deletes after 7 days (09 Q26). Once a request is deleted, any media whose target is not recognised as existing (case mismatch in step 7, or output written without a language tag) is translated again on the next hash change.

## 6. Creating translation requests

`CreateRequest(mediaId, subtitlePath, subtitleFormat, source, target, mediaType)`:
1. Title: Movie → movie title (“Unknown Movie” if missing); Episode → `"{Show} - S{season:00}E{episode:00} - {Episode title}"` (“Unknown Episode” if missing); other types → error.
2. Dedup (only when `subtitle_to_translate` is non-null): if a Pending/InProgress request already exists with the same `subtitle_to_translate` and `target_language`, log and **return its id** (no new job).
3. Insert request (status Pending, new copy without job id), log event `Pending`, enqueue `TranslationJob` on queue `translation`, store the job id on the row **and set status Pending again**, push `ActiveTranslations`. Returns the request id. Race in the original: the job is enqueued before that last write, so a fast worker can set InProgress and then be overwritten back to Pending (09 Q30). In Rust, persist the job id/status in the same transaction that enqueues the job, or before the job can start.

`Retry` = same flow from an existing row’s data (new row; subject to dedup). Retrying a `/translate/content` request (no subtitle path) skips dedup and queues a job that always fails (09 Q29) — reject it with 400. `Resume` = reuse the same row (status→Pending, clear error/stack/completedAt, event “Resumed”, enqueue new job, store job id). `Remove` = delete row only: a queued/running job is **not** cancelled (it then fails with “not found” when it next updates the row) and no `ActiveTranslations` is pushed (09 Q27). In Rust, cancel the job first. `Cancel` = §7.4.

**Bulk (`/translate/bulk`)**: `sourceCodes` = codes of `source_languages`; `ignoreCaptions` setting.
- Movies: for each requested id found with non-null path: process via (7).
- Shows: for each requested show → each season with a non-empty path → each episode with non-empty file name **and** path: process via (7). (Include flags are ignored for explicit user requests.)
- (7) for one media: `GetSubtitles(path,fileName)` → select source (§3.4) → skip if none → skip if `availableLanguages` already contains `target.ToLower()` → `CreateRequest`. (Movies pass the movie dir/file name; episodes pass the season path + episode file name.)

## 7. Translation job (per request)

### 7.1 Flow
1. Mark job `Processing`; set request InProgress with the job id; event `InProgress`; push `ActiveTranslations`.
2. Read settings (see 07 catalogue): `service_type`(array), fix_overlapping, strip_formatting, preserve_line_breaks, add_translator_info, validation block, ai_context_* , batch flags, remove_language_tag, use_subtitle_tagging, subtitle_tag. Original: `validateSubtitles = value != "false"`; `removeLanguageTag = value != "false"` (**anything but the literal "false" is on**); other flags are `== "true"`. **Decided (09 Q12):** `== "true"` for all of them. Context counts are only read when `ai_context_prompt_enabled=="true"`, else 0.
3. **Validation** (if enabled) on the source file; failure → treated as *cancellation* (see quirks) with message “Translation was cancelled”. Rules in §7.5.
4. Build service chain from `service_type` (unknown names skipped with warning; empty chain → fail `No usable translation services configured`). Primary = chain[0] (used for stats, translator-info, model name).
5. Read/parse source subtitles (§9). Unknown extension → fail.
6. **Resume**: load all persisted `translation_request_lines` for this request id; per position take the row with highest id; pre-fill those subtitles’ `translated_lines=[target]`.
7. Translate (§7.2 individual or §7.3 batch).
8. Post-process in order: `fix_overlapping` (§10) → `add_translator_info` (§10.2) → if strip-formatting and the first item has SSA format data, clear its style list.
9. Statistics from *newly translated* items only (skip resumed ones): lines = Σ source `Lines.Count`, chars = Σ length of source lines; see §11.
10. Output path = `CreateFilePath(source path, removeLanguageTag ? "" : request.target, useSubtitleTagging ? subtitle_tag : "")`; write file (§9); store `translated_subtitle`; status Completed, `completed_at`, event, push active count, emit progress 100, job state `Succeeded`.
11. **Failure** (any other exception): clear the media hash, status Failed, `error_message` = message, `stack_trace` = full error text, event Failed(message), job state `Failed`, push active count, emit progress 0, **rethrow** (job shows as failed).
12. **Cancellation**: status Cancelled, `completed_at`, `error_message="Translation was cancelled"`, event, clear media hash, push active, progress 0, job state `Cancelled`.

### 7.2 Individual (line-by-line) mode — sequential, in order
Per subtitle at index `i` (progress after each: `round(done*100/total)`, emitted only when changed):
1. Already has translation (resumed): if not (preserve_line_breaks and >1 line), register `joined(source) → (translation, endTime)` in the duplicate cache; count progress; continue.
2. `exclude_from_translation` (karaoke fragments, §9.3): `translated = source` (plain lines if strip else raw lines); continue.
3. `contentLines` = plaintext lines if strip_formatting else raw lines. Units = each line separately if `preserve_line_breaks && lines>1`, else a single unit = lines joined with a space.
4. For each unit: blank → pass through; **duplicate cache hit** (same unit text AND `thisStart − cachedEnd ≤ 1000 ms`) → reuse and extend cached end; otherwise translate via the chain (§7.6) with context and store in cache. Collect the first non-null service/language-pair used.
5. Context lists (only when context enabled): `before`/`after` = up to N *distinct logical* neighbouring lines (raw or plain per strip setting, joined with a space); a neighbour that is a “duplicate-chain neighbour” (same text as the previously walked line and `max(starts) − min(ends) ≤ 1000 ms`) is skipped without consuming a slot. `translatedBefore` = last K already-translated lines before this one, oldest first, same skipping, empty translations omitted.
6. Result lines: if several units were translated → keep them as the line list. Else `ToLines(text, originalLineCount, preserve, strip, position)`:
   - preserve and originalLineCount>1 → split on `\n` (trim `\r`); if count equals original use them, else log and collapse to one joined line;
   - not preserve but originalLineCount>1 and strip → word-wrap into lines of max **42** chars (greedy by spaces);
   - otherwise one line (so multi-line cues become one line unless preserve is on).
7. If source text non-blank: persist a `translation_request_lines` row and push `LineTranslated` (position, source (joined), target (joined), service, start, end, fallback pair info).

### 7.3 Batch mode
Used iff `use_batch_translation=="true"` AND at least one chain service supports batch. `batchSize` = `max_batch_size` (≤0 ⇒ whole file in one batch; unparsable ⇒ 10000). For each chunk in order (stop if cancelled): items without a translation yet; candidates = batch-capable services supporting the pair, ordered by (match tier, chain index), tried in order with fallback to the next on any error; request `[{position,line}]` where `line` = unit lines joined with `\n` (preserve) or space; result map position→text. Missing position → keep original lines (warn). If strip → remove markup from the translation. Convert via `ToLines`. Record service/pair per position. Persist+push lines for the chunk (with times), then progress `processed/total`. Context prompt is not used. Karaoke exclusion and duplicate-chain cache are **not** applied in batch mode. If no batch-capable candidate supports the pair → error.

### 7.4 Cancel
`POST /cancel`: **no status check** (the API can turn Completed/Failed rows into Cancelled — 09 Q28; Rust should accept only Pending/InProgress). If the row has a job id, delete/cancel that job (the running job must observe cancellation promptly: between units and inside HTTP calls); else (synchronous content request) signal its in-memory cancellation token. Then set Cancelled + `completed_at` + message, event, push active count, emit progress 0.

### 7.5 Subtitle validation (only for the `.srt` parser; applies to the source file)
Options from settings with fallbacks if unparsable: max file size 2 MiB, max length 500, min length 2, min duration 500 ms, max duration 10 s. Fail (log reason) when: file missing/unreadable; size > max; parsed cue count < 2; for each cue in order: no non-blank content (using plaintext if strip else raw lines); trimmed joined text shorter than min; `position != expected` (expected starts at 1, +1 each); `start >= end`; joined text longer than max; duration `< minMs` or `> maxSecs*1000`; start < previous end (overlap); any control char other than `\n`/`\r`. (Because the SRT parser is used for every format, `.ass/.ssa` files always fail when validation is enabled – quirk.)

### 7.6 Per-unit translation with service fallback
`candidates(src, tgt)` is computed once per job and pair: for every chain service ask for a language pair (§8); drop services returning none (log once per service); sort by (tier ascending: Exact < AliasEquivalent < ScriptEquivalent < NeutralEquivalent) then by chain position. Try in order; on any exception other than cancellation log a warning and try the next. If none support the pair → error `All configured translation services were skipped…`; if all fail → `All configured translation services failed for subtitle line.` (with last error). A non-exact tier is logged once and persisted on the line row as `matched_source/matched_target/tier`.

### 7.7 Synchronous content translation (`POST /api/translate/content`)
Creates a request row (status InProgress, **no job id**, no subtitle path) with media id from get-or-sync (§2) — 0 if unknown; skipped (returns `[]`) if an identical (media id, type, title, src, tgt) Pending/InProgress request exists. Registers a cancel token under the request id. Batch condition as §7.3 (and `lines>1`); batch size default 10000 on parse failure; otherwise translates each non-blank line sequentially via the **chain** (no context), pushing line + progress events per line. Result `[{position, line}]` (batch: translated lines joined by space). On completion: statistics from lines (chars = result line lengths), status Completed, event, progress 100. Cancel → status Cancelled (+rethrow); error → Failed with message and stack (+rethrow → HTTP 500 `{error}`).

## 8. Language codes

Valid code = case-insensitive match against the set of: culture names (`en`, `en-US`, `zh-Hant-TW`, `pt-BR`, …), 2-letter ISO 639-1 codes and 3-letter ISO 639-2/3 codes (names win over ISO aliases on conflict). Plus legacy aliases `zh-TW→zh-Hant-TW, zh-CN→zh-Hans-CN, zh-HK→zh-Hant-HK, zh-SG→zh-Hans-SG, zh-MO→zh-Hant-MO`.

- **Normalized code** = the culture’s name lower-cased (`eng`→`en`, `pt-BR`→`pt-br`, `deu`→`de`); legacy Chinese aliases keep the alias lower-cased (`zh-tw`).
- **English name** (used for `{sourceLanguage}`/`{targetLanguage}` prompt placeholders when `language_code_format=="false"`): the culture’s English display name (e.g. `English`, `Portuguese (Brazil)`), falling back to the raw code if unknown.
- **Picker list** (`GET /api/translate/languages`): all *neutral* cultures plus the specific allow-list `zh-CN zh-TW zh-HK zh-SG zh-MO pt-BR pt-PT pt-AO pt-MZ es-ES es-MX es-419 es-AR es-CL es-CO es-PE es-VE fr-FR fr-CA fr-BE fr-CH fr-LU de-DE de-AT de-CH de-LU de-LI en-US en-GB en-AU en-CA en-NZ en-IE en-IN en-ZA en-SG nl-NL nl-BE it-IT it-CH ar-EG ar-SA ar-MA ar-AE ar-LB ar-IQ ar-DZ ar-TN ru-RU ru-BY ru-KZ ru-UA` plus the legacy Chinese aliases; de-duplicated by code (case-insens.), sorted by English name (ordinal); `targets` always `[]`. The Rust port gets this data from ICU4X (see “Implementation with ICU4X” below).
- **Best match** `GetBestMatch(requested, candidates)`: requested must be valid. For each valid candidate compute the tier: `Exact` if strings equal ignoring case; `AliasEquivalent` if they are the same culture (e.g. `eng` vs `en`); otherwise if one culture is an *ancestor* (via parent chain) of the other: `ScriptEquivalent` if the ancestor’s name contains `-` (e.g. `zh-Hant`), else `NeutralEquivalent`; else no match. Keep the lowest tier; stop at Exact.
- **Language pair for a service**: services with “accepts any language” (Anthropic, Gemini, DeepSeek, LocalAI) return `{source, target, Exact}` as requested if both are valid codes, else none. OpenAI uses its supported-language list (`Statics/ai_languages.json`: `[{code,name}]`, each language targets every other): for each listed language, best-match source against `[language.code]` and target against the other codes; tier = the worse of the two; choose the lowest overall tier, stop at Exact. The pair’s `source/target` are the *service-side* codes that get substituted into prompts/requests.

### Implementation with ICU4X (09 decision 4)

The rules above describe the original, which used .NET culture data (ICU/CLDR via the container’s libicu). The Rust port uses **ICU4X** with CLDR data:

- **Parsing and canonicalisation:** parse a code as a BCP-47 locale, then canonicalise it with CLDR alias data. That maps overlong and alias codes to their canonical form (`eng`→`en`, `deu`→`de`) and also the ISO 639-2/B codes (`ger`→`de`, `fre`→`fr`; 09 Q43). Codes containing `_` are accepted as `-`.
- **Valid code:** the canonical locale’s language subtag has an English display name in the CLDR data, and any script or region subtag also has one. Everything else (incl. `und`, private-use and unknown codes) is invalid. The legacy Chinese aliases (`zh-TW`, `zh-CN`, `zh-HK`, `zh-SG`, `zh-MO`) remain valid and keep their alias as the normalised code (as in the original).
- **Normalised code:** the canonical tag, lower-cased (`pt-BR`→`pt-br`). Subtags implied by CLDR “likely subtags” are **not** added (`zh-TW` stays `zh-tw`, not `zh-hant-tw`).
- **English name:** CLDR English locale display name in the *standard* style, with script and region in parentheses (target format “Portuguese (Brazil)”, “Chinese (Traditional, Taiwan)”). Falls back to the raw code.
- **Parent chain:** CLDR locale fallback (`icu_locale` fallbacker), which follows CLDR `parentLocales` (e.g. `zh-Hant-TW` → `zh-Hant` → `zh`, `es-AR` → `es-419` → `es`). Expanding legacy aliases with likely subtags is allowed **for matching only**, so `zh-TW` and `zh-Hant-TW` still count as the same culture (`AliasEquivalent`).
- **Picker list:** every language that has CLDR locale data at *modern* or *moderate* coverage (the language only, no region), plus the allow-list of specific variants above, plus the legacy aliases; de-duplicated and sorted by English name.
- **Data:** start with ICU4X’s compiled (bundled) data. If the release binary grows by more than ~5 MB because of it, generate English-only data with the `icu4x-datagen` tool, commit the output, and drop the compiled-data feature. The `web` crate never links ICU4X: it gets the list from `GET /api/translate/languages`.
- **Parity with the original is not required.** The W1-languages task produces a **parity report**: for every code accepted by the original (a one-off dump from the .NET app, generated by the orchestrator and used only for this report), list the differences in validity, normalised code, English name and parent chain. The user reviews the report. Ported tests from `LanguageCodeServiceTests.cs` are kept; any expectation that changes is updated with a reference to the report line that justifies it.

## 9. Subtitle formats (read/write)

Item model: `position, startMs, endMs, lines[] (raw), plaintextLines[], translatedLines[], excludeFromTranslation, ssaDialogue?, ssaFormat?`. All files are read as UTF-8 (BOM detected) and written UTF-8 without BOM.

### 9.1 SRT read
Process non-empty trimmed lines only (blank lines are discarded). A new block starts when a line is numeric and the current block’s first line is numeric. A block is valid if it has ≥2 lines, the first is numeric (→ position), the second is a time line, and it yields ≥1 text line. Time line: split on `-->`, `- >` or `->` into exactly two parts; each matches `h:m:s` with optional `,` or `.` fraction (padded/truncated to 3 digits); minutes/seconds ≥60 → invalid; if end<start they are swapped. Text lines trimmed; `plaintext = RemoveMarkup(line)`. Any error → empty list.

### 9.2 `RemoveMarkup(text)`
Blank → `""`. Then in order: remove `\pN … \pM` drawing blocks (regex `\\[pP][0-9].*?\\[pP][0-9]`, dot-all, ignore-case); remove `{…}` and `<…>` (non-greedy); replace `\N \n \h \t` and tab with a space; collapse runs of ≥2 whitespace to one space; trim; if the result starts with a vector-drawing prefix (`^[mlcbsnMLCBSN](\s+([mlcbsnMLCBSN]|number)){2,}(?=\s|$)`) return `""`.

### 9.3 SSA/ASS read
Line-oriented. A line starting `[` sets the current section; in `[Script Info]` every line (incl. the header) is stored in `scriptInfo` and `WrapStyle:` sets the wrap style (0 Smart, 1 EndOfLine, 2 None, 3 SmartWideLowerLine); `[V4+ Styles]`/`[V4 Styles]` lines stored in `styles` verbatim; in `[Events]` the header and the `Format:` line are stored in `eventsFormat` and the Format column names → indexes are remembered. `Dialogue:` lines: locate the Text field by skipping `indexOf(Text)` commas (if that fails try one column fewer = old files without Layer, then prepend `"0"`); fields before text split on `,`; need at least `Text` index fields. `Start`/`End` parsed as `H:MM:SS.cc` (fraction is a decimal fraction of a second); invalid or empty text → skip. Text split into lines by wrap style (`\N` for Smart/EndOfLine/SmartWide; `\N` or `\n` for None; other value = unsplit). `plaintext = RemoveMarkup`. Dialogue meta saved: Layer/Marked (field 0), Style, Name (if column present), MarginL/R/V, Effect. Position = 1-based order of accepted dialogues. No dialogues → hard error “No valid subtitles found in SSA format”.
**Karaoke detection**: walk items; consecutive items form a group while the Style is equal and `|start_next − start_prev| ≤ 700 ms`. A group with ≥3 *distinct* non-empty plaintext texts is flagged `excludeFromTranslation` for every member.

### 9.4 SRT write
For each item: `{position}`, `HH:MM:SS,mmm --> HH:MM:SS,mmm`, each translated line, blank line. Original: position is the item’s own position (the injected translator-info item has position 0). **Decided (09 Q8):** renumber sequentially from 1 when writing. Opened for write **without truncating** an existing file (quirk, same for the SSA writer — truncate when porting).

### 9.5 SSA write
`[Script Info]`, `Title: Generated by Lingarr`, then the source script-info lines minus the header and any `Title:` line (if none: `ScriptType: v4.00+`, `WrapStyle: 0`, `ScaledBorderAndShadow: yes`, `YCbCr Matrix: None`). Styles: if strip-formatting → `[V4+ Styles]` + the standard 23-column `Format:` line + the source’s `Style: Default,…` line, or fallback `Style: Default,Roboto Medium,{size},&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1.3,0,2,20,20,23,1` with `size = max(16, PlayResY/15)` (PlayResY from script info, default 288); else the stored style lines verbatim (if any). Then `[Events]`, `Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text`, then per item `Dialogue: {Marked},{H:MM:SS.cc},{H:MM:SS.cc},{Style},{Name},{MarginL},{MarginR},{MarginV},{Effect},{text}` (centiseconds truncated, not rounded; defaults `Marked=0,Default,NTP,0000,0000,0000,!Effect` when no dialogue meta). `text` = translated lines (if any non-empty) else raw lines, joined by `\N`. Under strip-formatting Style is forced to `Default` and Effect to empty. Nothing is written for an empty list. Like the SRT writer, the file is opened **without truncation** (09 Q7).

## 10. Timing post-processing

### 10.1 Fix overlapping (`fix_overlapping_subtitles`)
Constants: buffer 20 ms, base min 1500 ms, max 6000 ms, 2.5 words/s. `optimal(words) = clamp(floor(words*1000/2.5) + 500, 1500, 6000)`; words counted over the item’s raw `lines` split on whitespace. For each interior item `cur` (index 1..n-2) with neighbours `prev`,`next`: if `cur.end + 20 > next.start`: `overlap = cur.end+20-next.start`, `needOptimal = max(0, optimal(cur) − curDuration)`, `need = max(overlap, needOptimal)`; `availPrev = max(0, prevDur − optimal(prev))`, `availNext = max(0, nextDur − optimal(next))`; take `fromPrev = min(need/2, availPrev)` (end of prev and start of cur both move **earlier** by it), `fromNext = min(need − fromPrev, availNext)` (next.start moves later); `remaining = need − fromPrev − fromNext`; if remaining>0 and overlap>0 → `cur.end = next.start − 20`; elif remaining>0 → leave; else if overlap>0 → `cur.end = next.start − 20`, elif needOptimal>0 → `cur.end = cur.start + optimal`. After the loop, first item: if overlaps second → `end = second.start − 20`; else if shorter than optimal and room → extend by `min(needed, second.start − 20 − first.end)`. Last item: if `secondLast.end + 20 > last.start` → `last.start = secondLast.end + 20`, and if its duration <1500 → `end = start + 1500`. (Operates on ints in ms; logs counts.)

### 10.2 Translator info (`add_translator_info`)
Insert at index 0 a cue `start=0`, text `# Translated with Lingarr using {Service}[ - {model}] translator #` (Service = capitalised service id; model appended if the primary service has one), duration 5 s, or if the first cue starts earlier than 5 s: `max(0.5 s, firstStart − 0.5 s)`; copies the SSA header data of the first cue.

## 11. Statistics updates

Singleton `statistics` row (created on first need) and a `daily_statistics` row for today (UTC midnight; lookup is “first row with date ≥ today”, created if absent). On each completed translation: `total_lines_translated += lines`, `total_characters_translated += chars`, `total_files_translated += 1`, `translations_by_media_type[mediaType] += 1`, `translations_by_service[primaryServiceId] += 1`, `language_pairs["{src}:{tgt}"] += 1` (the original wrote this into `subtitles_by_language`; separated per 09 Q10), daily `translation_count += 1`. Reset zeroes everything and deletes all daily rows. (`translations_by_model` and telemetry snapshots are dropped from scope.)
