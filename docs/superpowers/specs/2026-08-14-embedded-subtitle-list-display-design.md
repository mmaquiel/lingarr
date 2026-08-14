# Embedded Subtitle List Display Design

**Date:** 2026-08-14
**Status:** Approved

## Summary

The Movies and TV Shows list views' "Subtitle" column currently only shows subtitles found on disk as sidecar files (`.srt`/`.ass`/`.ssa`) via `SubtitleService.GetAllSubtitles`. The embedded-MKV-extraction pipeline built in [[2026-06-01-mkv-subtitle-extraction-design]] already exists (`MkvSubtitleExtractor` + `SubtitleService.GetSubtitles(path, fileName)`), but it is only wired into the background auto-translation job — never into the list-view endpoints. This means embedded subtitle tracks never appear as pills today.

This change wires the existing extraction pipeline into the two list-view endpoints so embedded MKV subtitle tracks show up as pills alongside sidecar-file subtitles, and visually distinguishes embedded pills from sidecar-file pills with a different badge color.

## Decisions

1. **Extraction timing:** list views trigger the same real ffmpeg extraction pipeline used by the background translation job (not a cheaper probe-only path). The first time a page of movies (or an expanded show season) contains not-yet-cached MKVs, that request pays the one-time ffmpeg extraction cost; results are cached to disk (`SubtitleCache:RootPath`) so subsequent loads only pay the cheap ffprobe stream-discovery cost. This keeps every subtitle pill immediately backed by a real, translatable file — no separate on-demand-extraction path needs to be added to the translate flow.
2. **No persistence:** embedded-subtitle detection stays ephemeral/derived, consistent with today's model. No new DB table or migration.
3. **Visual distinction:** embedded pills use a different badge color so users can tell at a glance that a subtitle came from inside the MKV rather than being a standalone file. `tertiary` was considered but rejected — it's already used as a background surface (`EpisodeTable.vue`'s container, `MoviePage.vue`'s header bar), so a `bg-tertiary` pill would nearly disappear against those surfaces. `accent` is the one token every theme preset (`style.css`) treats as a bold, distinct color, and it's already the default pill's border color, so a solid `bg-accent text-accent-content` fill for embedded pills is clearly different from the default subtle `bg-secondary` pill while staying theme-consistent.

## Architecture

```
MediaService.GetMovies(...)                          SeasonTable.vue (season expand)
  └─ SubtitleService.GetSubtitles(movie.Path)           └─ POST /api/subtitle/all
       ├─ scan path for *.mkv (AllDirectories)                └─ SubtitleController.GetAllSubtitles(path)
       ├─ for each mkv: MkvSubtitleExtractor                       └─ SubtitleService.GetSubtitles(path)   ← NEW call target
       │     .ExtractSubtitles(mkvPath, mediaFileName)                   (was: GetAllSubtitles(path))
       │     → Subtitles { ..., IsEmbedded = true }
       ├─ GetAllSubtitles(path)  → filesystem sidecars
       └─ merge: embedded wins on (FileName, Language) collision
```

Both call sites move from the filesystem-only `GetAllSubtitles(path)` to a new directory-level `GetSubtitles(path)` overload that layers embedded-MKV extraction on top of the existing filesystem scan.

## Components

### Modified Files

**`Lingarr.Server/Models/FileSystem/Subtitles.cs`**

Add a field marking origin:
```csharp
public bool IsEmbedded { get; set; } = false;
```

**`Lingarr.Server/Services/MkvSubtitleExtractor.cs`**

`ExtractSubtitles` sets `IsEmbedded = true` on every `Subtitles` it returns (all other producers leave the default `false`).

**`Lingarr.Server/Interfaces/Services/ISubtitleService.cs`**

Add a new overload alongside the existing per-file `GetSubtitles(string path, string fileName)`:
```csharp
/// <summary>
/// Collects subtitles for every media file in a directory, merging embedded MKV tracks
/// (extracted via <see cref="IMkvSubtitleExtractor"/>) with filesystem sidecar files.
/// Embedded tracks take priority over a filesystem file for the same media file + language.
/// </summary>
/// <param name="path">The directory to scan (movie folder or show season folder).</param>
/// <returns>Merged list of <see cref="Subtitles"/>, embedded entries flagged via IsEmbedded.</returns>
Task<List<Subtitles>> GetSubtitles(string path);
```

**`Lingarr.Server/Services/SubtitleService.cs`**

New `GetSubtitles(string path)`:
1. If `path` doesn't exist, return `[]` (mirrors `GetAllSubtitles`'s existing guard).
2. `Directory.GetFiles(path, "*.mkv", SearchOption.AllDirectories)` to find every MKV in the directory tree (a movie folder has one; a show season folder has one per episode).
3. For each MKV file, call `_mkvSubtitleExtractor.ExtractSubtitles(mkvFile, Path.GetFileNameWithoutExtension(mkvFile))` and collect results into `embeddedSubtitles`.
4. Call `GetAllSubtitles(path)` once → `fsSubtitles`.
5. Build a `HashSet<(string FileName, string Language)>` from `embeddedSubtitles` and filter `fsSubtitles` to entries not in that set (sidecar `FileName` for a plain match — e.g. `Movie.en.srt` → `Movie.en` — is constructed identically to the embedded `{mediaFileName}.{normalizedLang}` format, so an exact match reliably indicates the same track; caption-suffixed sidecars like `Movie.en.forced.srt` naturally don't collide and remain in the results).
6. Return `embeddedSubtitles.Concat(remainingFsSubtitles).ToList()`.

This reuses `MkvSubtitleExtractor` and `GetAllSubtitles` as-is; the existing per-file `GetSubtitles(path, fileName)` (used by `MediaSubtitleProcessor`) is untouched.

**`Lingarr.Server/Services/MediaService.cs` — `GetMovies`**

Line 84: replace
```csharp
var subtitles = await _subtitleService.GetAllSubtitles(movie.Path);
```
with
```csharp
var subtitles = await _subtitleService.GetSubtitles(movie.Path);
```

**`Lingarr.Server/Controllers/SubtitleController.cs` — `GetAllSubtitles` action (`POST /api/subtitle/all`)**

Replace the call to `_subtitleService.GetAllSubtitles(subtitlePath.Path)` with `_subtitleService.GetSubtitles(subtitlePath.Path)`. This is the endpoint `SeasonTable.vue` calls on season expand, so TV show episodes pick up embedded subtitles the same way movies do. (The action/route name stays as-is — only its internal implementation changes.)

**`Lingarr.Client/src/ts/subtitle.ts`**

Add the new field to `ISubtitle`:
```ts
export interface ISubtitle {
    path: string
    language: string
    fileName: string
    format: string
    caption: string
    isEmbedded: boolean
}
```

**`Lingarr.Client/src/pages/MoviePage.vue`**

The `BadgeComponent` wrapping each subtitle pill (around line 90) gets a conditional `classes` prop:
```html
<BadgeComponent
    :classes="
        subtitle.isEmbedded
            ? 'cursor-pointer text-accent-content border-accent bg-accent'
            : undefined
    ">
```
Passing `undefined` lets `BadgeComponent`'s existing default (`cursor-pointer text-primary-content border-accent bg-secondary`) apply unchanged for sidecar-file subtitles.

**`Lingarr.Client/src/components/features/show/EpisodeTable.vue`**

Same conditional `classes` treatment on its `BadgeComponent` usage (lines ~23-38), reusing the identical class string for consistency between the two list views.

### Unmodified

- `MkvSubtitleExtractor`, `FfmpegWrapper`, `LanguageCodeService`, `SubtitleCache` configuration — no changes.
- `SubtitleService.GetSubtitles(path, fileName)` (per-file overload) and its only caller `MediaSubtitleProcessor` — no changes.
- `ContextMenu.vue` / `translateStore.translateSubtitle` — no changes; embedded pills carry a real cache-file `Path` by the time they reach the UI, so the existing translate-click flow works unmodified.

## Data Flow

```
GetSubtitles(path)                                   [NEW - directory-level]
  │
  ├─ 1. Directory.Exists(path)? no → return []
  │
  ├─ 2. Find all *.mkv under path (recursive)
  │
  ├─ 3. For each mkv file:
  │       └─ MkvSubtitleExtractor.ExtractSubtitles(mkvFile, mediaFileName)
  │             → List<Subtitles> (IsEmbedded = true), accumulated
  │
  ├─ 4. GetAllSubtitles(path) → fsSubtitles (IsEmbedded = false, unchanged existing logic)
  │
  └─ 5. Merge: embeddedSubtitles + fsSubtitles.Where(not matching an embedded (FileName, Language))
```

## Error Handling

| Scenario | Behaviour |
|---|---|
| `path` does not exist | Return `[]` (existing `GetAllSubtitles` guard reused for the fs half; mkv scan is simply skipped by the same early return) |
| No `.mkv` files in directory | `embeddedSubtitles` stays empty; behaviour is identical to today's `GetAllSubtitles`-only result |
| MKV probe/extraction fails for one file | `MkvSubtitleExtractor.ExtractSubtitles` already catches and logs, returning `[]` for that file; other MKVs and filesystem subtitles are unaffected (existing behaviour, unchanged) |
| Same directory scanned repeatedly (e.g. every page load / season re-expand) | Ffmpeg extraction is skipped on cache hit (existing `File.Exists` check in `MkvSubtitleExtractor`); ffprobe still runs each time to discover streams |

## Testing

- **`Lingarr.Server.Tests/Services/SubtitleService/`** — new test file (e.g. `DirectoryEmbeddedSubtitleTests.cs`):
  - directory with one MKV + no sidecars → returns embedded subtitles, all `IsEmbedded = true`
  - directory with one MKV whose embedded language collides with an identically-named sidecar file → embedded wins, sidecar excluded
  - directory with one MKV + a caption-suffixed sidecar in the same language (e.g. `Movie.en.forced.srt`) → both appear (no false-positive dedup)
  - directory with multiple MKVs (season folder) → each MKV's embedded tracks attributed to the correct episode via `FileName`
  - directory with no MKVs → identical output to `GetAllSubtitles`
  - non-existent directory → returns `[]`
  - `IMkvSubtitleExtractor` mocked via existing DI pattern, consistent with other `SubtitleService` tests

- **Frontend:** manual verification (per project convention of testing UI changes in-browser) — confirm embedded pills render with the alternate badge color on both the Movies list and an expanded TV show season, and that clicking an embedded-only pill still successfully kicks off a translation job.

## Prerequisites

None beyond what [[2026-06-01-mkv-subtitle-extraction-design]] already introduced (ffmpeg/ffprobe in the container, `FFMpegCore` package) — this change only adds new call sites for the existing pipeline.

## Known Limitations

Surfaced by the final whole-branch review after implementation; accepted as out of scope for this change rather than fixed, per an explicit decision at review time.

- **Movies can show extras/featurettes' embedded tracks as pills on the main movie row.** `MediaService.GetMovies` uses the directory-level `GetSubtitles(path)` overload, which recursively scans the entire movie folder for `.mkv` files — including any `Extras/`, `Featurettes/`, or `Behind The Scenes/` subfolder. Filesystem sidecar scanning already swept these subfolders before this change (pre-existing `GetAllSubtitles` behavior), but extras rarely ship sidecar files while routinely shipping embedded tracks, so this change measurably increases how often an extra's subtitle track appears as a stray pill on the movie's row. A fix exists (scope the scan to the movie's own file via the pre-existing per-file `GetSubtitles(path, fileName)` overload, matching how the TV Shows episode table already filters per-episode) but was deferred — it would also tighten filesystem sidecar matching for movies beyond this change's intended scope.
