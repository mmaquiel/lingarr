# Translated Context + Sequential Translation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the `max_concurrent_requests` concurrency feature (return to strictly sequential translation) and add a new `{translatedBefore}` prompt placeholder fed by an `ai_translated_before` setting, giving AI services the lines already translated before the current one.

**Architecture:** Translation reverts to the sequential, in-order baseline (`SubtitleTranslationService` at commit `4f6033c`). Because lines are then translated in order, at index N every prior subtitle already has `TranslatedLines` populated, so the translated context is read directly from the subtitle list and threaded through `TranslateAsync` → `ApplyContextIfEnabled`, which substitutes `{translatedBefore}` in the context prompt. A new user setting controls how many preceding translated lines to include.

**Tech Stack:** C# / .NET 10 (`Lingarr.Server`, `Lingarr.Core`, `Lingarr.Migrations` with FluentMigrator), xUnit + Moq tests, Vue 3 + TypeScript client (Pinia store).

**Reference spec:** `docs/superpowers/specs/2026-06-13-translated-context-design.md`

**Build / test commands:**
- Server tests: `dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj`
- Migrations tests: `dotnet test Lingarr.Migrations.Tests/Lingarr.Migrations.Tests.csproj`
- Server build: `dotnet build Lingarr.Server/Lingarr.Server.csproj`
- Client typecheck/build: `cd Lingarr.Client && npm run build`

> **Migration note (minor refinement of spec):** The spec mentioned doing both migration changes in one `M0014`. To keep each migration single-purpose (matching the existing convention where each `Mxxxx` seeds/changes one thing), this plan uses **two** migrations: `M0014_RemoveMaxConcurrentRequests` and `M0015_SeedAiTranslatedBefore`.

---

## File Structure

**Part 1 — Remove concurrency (revert to sequential):**
- Modify: `Lingarr.Server/Services/SubtitleTranslationService.cs` — restore sequential implementation.
- Modify: `Lingarr.Server/Jobs/TranslationJob.cs` — stop reading/passing the concurrency setting.
- Modify: `Lingarr.Core/Configuration/SettingKeys.cs` — remove the `MaxConcurrentRequests` const.
- Modify: `Lingarr.Client/src/ts/setting.ts` — remove const + type field.
- Modify: `Lingarr.Client/src/components/features/settings/TranslationSettings.vue` — remove UI control.
- Create: `Lingarr.Migrations/Migrations/M0014_RemoveMaxConcurrentRequests.cs`.
- Modify: `Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs` — remove 3 concurrency tests.

**Part 2 — Translated context backend:**
- Modify: `Lingarr.Core/Configuration/SettingKeys.cs` — add `AiTranslatedBefore` const.
- Modify: `Lingarr.Server/Models/FileSystem/TranslateAbleSubtitleLine.cs` — add `TranslatedLinesBefore`.
- Modify: `Lingarr.Server/Services/Translation/Base/BaseLanguageService.cs` — `ApplyContextIfEnabled` adds `{translatedBefore}`.
- Modify: `Lingarr.Server/Interfaces/Services/Translation/ITranslationService.cs` — add param to `TranslateAsync`.
- Modify: 8 service implementations — add param to `TranslateAsync` (5 AI services pass it on; 3 others ignore).
- Modify: `Lingarr.Server/Services/SubtitleTranslationService.cs` — `translatedBefore` count + `BuildTranslatedContext`.
- Modify: `Lingarr.Server/Jobs/TranslationJob.cs` — read and pass the count.
- Modify: `Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs` — fix mock signatures + new test.

**Part 3 — Settings, UI, migration:**
- Create: `Lingarr.Migrations/Migrations/M0015_SeedAiTranslatedBefore.cs`.
- Modify: `Lingarr.Client/src/ts/setting.ts` — add const + type field.
- Modify: `Lingarr.Client/src/components/features/settings/ContextPrompt.vue` — add number input.
- Modify: `Lingarr.Client/src/components/features/settings/services/AiContextPrompt.vue` — add placeholder.

---

# PART 1 — Remove the `max_concurrent_requests` feature

## Task 1: Restore sequential `SubtitleTranslationService`

**Files:**
- Modify: `Lingarr.Server/Services/SubtitleTranslationService.cs`
- Test: `Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs`

- [ ] **Step 1: Remove the 3 concurrency-specific tests**

Delete these three test methods entirely from `SubtitleTranslationServiceTests.cs` (they test the removed feature and reference the `maxConcurrentRequests:` constructor argument):
- `TranslateSubtitles_ParallelConcurrency_TranslatesAllLines` (around line 403)
- `TranslateSubtitles_ParallelConcurrency_ResultsInSubtitleOrder` (around line 449)
- `TranslateSubtitlesBatch_ParallelConcurrency_TranslatesAllChunks` (around line 611)

- [ ] **Step 2: Replace the whole `SubtitleTranslationService.cs` with the sequential baseline**

Overwrite the file with this exact content (the pre-concurrency `4f6033c` implementation — no `SemaphoreSlim`, no `maxConcurrentRequests`, no `IDisposable`, plain `Dictionary`/`HashSet`):

```csharp
using Lingarr.Core.Entities;
using Lingarr.Core.Enum;
using Lingarr.Server.Exceptions;
using Lingarr.Server.Extensions;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Interfaces.Services.Translation;
using Lingarr.Server.Models;
using Lingarr.Server.Models.Batch;
using Lingarr.Server.Models.FileSystem;
using Lingarr.Server.Services.Subtitle;

namespace Lingarr.Server.Services;

public class SubtitleTranslationService
{
    private const int MaxLineLength = 42;
    private int _lastProgression = -1;
    private readonly IReadOnlyList<TranslationServiceEntry> _services;
    private readonly IProgressService? _progressService;
    private readonly ILogger _logger;
    private readonly Dictionary<int, (string Service, LanguagePair Pair)> _translationByPosition = [];
    private readonly HashSet<string> _loggedSkips = [];
    private readonly HashSet<TranslationCandidate> _loggedFallbacks = [];
    private readonly Dictionary<(string Source, string Target), IReadOnlyList<TranslationCandidate>> _candidatesByPair = [];

    public SubtitleTranslationService(
        IReadOnlyList<TranslationServiceEntry> services,
        ILogger logger,
        IProgressService? progressService = null)
    {
        if (services.Count == 0)
        {
            throw new TranslationException("Subtitle translator could not be initialized, translation services list is empty.");
        }
        _services = services;
        _progressService = progressService;
        _logger = logger;
    }

    private readonly record struct TranslationCandidate(TranslationServiceEntry Entry, LanguagePair Pair, int ChainIndex);

    /// <summary>
    /// Translates a list of subtitle items from the source language to the target language.
    /// </summary>
    /// <param name="subtitles">The list of subtitle items to translate.</param>
    /// <param name="translationRequest">Contains the source and target language specifications.</param>
    /// <param name="stripSubtitleFormatting">Boolean used for indicating that styles need to be stripped from the subtitle</param>
    /// <param name="preserveLineBreaks">When true, multi-line subtitles are translated keeping their line breaks intact</param>
    /// <param name="contextBefore">Amount of context before the subtitle line</param>
    /// <param name="contextAfter">Amount of context after the subtitle line</param>
    /// <param name="cancellationToken">Token to support cancellation of the translation operation.</param>
    public async Task<List<SubtitleItem>> TranslateSubtitles(
        List<SubtitleItem> subtitles,
        TranslationRequest translationRequest,
        bool stripSubtitleFormatting,
        bool preserveLineBreaks,
        int contextBefore,
        int contextAfter,
        CancellationToken cancellationToken)
    {
        if (_progressService == null)
        {
            throw new TranslationException("Subtitle translator could not be initialized, progress service is null.");
        }

        var iteration = 0;
        var totalSubtitles = subtitles.Count;

        // Many fansub .ass files stack multiple Dialogue lines at the same
        // timestamp with identical plaintext (shadow, glow, border, main
        // layers). Translate each unique (Start, End, plaintext) once per
        // file and reuse the result for the rest. SRT/VTT files almost never
        // share timestamps, so this is a no-op there.
        var translationCache = new Dictionary<string, string>();

        for (var index = 0; index < totalSubtitles; index++)
        {
            var subtitle = subtitles[index];

            if (cancellationToken.IsCancellationRequested)
            {
                _lastProgression = -1;
                break;
            }

            if (subtitle.TranslatedLines.Count > 0)
            {
                var existingContentLines = stripSubtitleFormatting ? subtitle.PlaintextLines : subtitle.Lines;
                if (!(preserveLineBreaks && existingContentLines.Count > 1))
                {
                    var sourceLine = string.Join(" ", existingContentLines);
                    if (!string.IsNullOrWhiteSpace(sourceLine))
                    {
                        var cacheKey = $"{subtitle.StartTime}|{subtitle.EndTime}|{sourceLine}";
                        translationCache.TryAdd(cacheKey, string.Join(" ", subtitle.TranslatedLines));
                    }
                }

                iteration++;
                await EmitProgress(translationRequest, iteration, totalSubtitles);
                continue;
            }

            var contextLinesBefore = BuildContext(subtitles, index, contextBefore, stripSubtitleFormatting, true);
            var contextLinesAfter = BuildContext(subtitles, index, contextAfter, stripSubtitleFormatting, false);

            var contentLines = stripSubtitleFormatting ? subtitle.PlaintextLines : subtitle.Lines;
            var subtitleLines = preserveLineBreaks && contentLines.Count > 1
                ? contentLines
                : [string.Join(" ", contentLines)];

            var translatedLines = new List<string>(subtitleLines.Count);
            string? service = null;
            LanguagePair? pair = null;
            foreach (var subtitleLine in subtitleLines)
            {
                if (string.IsNullOrWhiteSpace(subtitleLine))
                {
                    translatedLines.Add(subtitleLine);
                    continue;
                }

                var cacheKey = $"{subtitle.StartTime}|{subtitle.EndTime}|{subtitleLine}";
                if (translationCache.TryGetValue(cacheKey, out var cachedTranslation))
                {
                    translatedLines.Add(cachedTranslation);
                    continue;
                }

                var result = await TranslateSubtitleLine(new TranslateAbleSubtitleLine
                {
                    SubtitleLine = subtitleLine,
                    SourceLanguage = translationRequest.SourceLanguage,
                    TargetLanguage = translationRequest.TargetLanguage,
                    ContextLinesBefore = contextLinesBefore.Count > 0 ? contextLinesBefore : null,
                    ContextLinesAfter = contextLinesAfter.Count > 0 ? contextLinesAfter : null
                }, cancellationToken);
                translationCache[cacheKey] = result.Translation;
                translatedLines.Add(result.Translation);
                service ??= result.Service;
                pair ??= result.Pair;
            }

            subtitle.TranslatedLines = translatedLines.Count > 1
                ? translatedLines
                : ToSubtitleLines(translatedLines[0], contentLines.Count, preserveLineBreaks, stripSubtitleFormatting, subtitle.Position);

            var sourceText = string.Join(" ", contentLines);
            var translatedText = string.Join(" ", subtitle.TranslatedLines);
            if (service != null && pair != null)
            {
                _translationByPosition[subtitle.Position] = (service, pair);
            }

            await _progressService!.EmitLine(
                translationRequest,
                subtitle.Position,
                sourceText,
                translatedText,
                service,
                pair);

            iteration++;
            await EmitProgress(translationRequest, iteration, totalSubtitles);
        }

        _lastProgression = -1;
        return subtitles;
    }

    /// <summary>
    /// Translates a single subtitle line, walking configured services in best-match order and falling back on per-service failure.
    /// </summary>
    /// <returns>The translated line, the service name that produced it, and the language pair used.</returns>
    public async Task<(string Translation, string Service, LanguagePair Pair)> TranslateSubtitleLine(
        TranslateAbleSubtitleLine translateAbleSubtitle,
        CancellationToken cancellationToken)
    {
        var candidates = await GetTranslationCandidates(
            translateAbleSubtitle.SourceLanguage,
            translateAbleSubtitle.TargetLanguage,
            batch: false,
            cancellationToken);

        if (candidates.Count == 0)
        {
            throw new TranslationException(
                $"All configured translation services were skipped, no service supports {translateAbleSubtitle.SourceLanguage}->{translateAbleSubtitle.TargetLanguage}.");
        }

        Exception? lastError = null;
        foreach (var candidate in candidates)
        {
            cancellationToken.ThrowIfCancellationRequested();
            try
            {
                var translated = await candidate.Entry.Service.TranslateAsync(
                    translateAbleSubtitle.SubtitleLine,
                    candidate.Pair.Source,
                    candidate.Pair.Target,
                    translateAbleSubtitle.ContextLinesBefore,
                    translateAbleSubtitle.ContextLinesAfter,
                    cancellationToken);
                LogFallback(candidate, translateAbleSubtitle.SourceLanguage, translateAbleSubtitle.TargetLanguage);
                return (translated, candidate.Entry.Name, candidate.Pair);
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                throw;
            }
            catch (Exception ex)
            {
                lastError = ex;
                _logger.LogWarning(ex, "Translation service {Service} failed.", candidate.Entry.Name);
            }
        }

        throw new TranslationException("All configured translation services failed for subtitle line.", lastError);
    }


    private async Task<IReadOnlyList<TranslationCandidate>> GetTranslationCandidates(
        string sourceLanguage,
        string targetLanguage,
        bool batch,
        CancellationToken cancellationToken)
    {
        if (_candidatesByPair.TryGetValue((sourceLanguage, targetLanguage), out var cached))
        {
            return cached;
        }

        var candidates = new List<TranslationCandidate>(_services.Count);
        for (var index = 0; index < _services.Count; index++)
        {
            var entry = _services[index];
            var pair = await entry.Service.GetLanguagePair(sourceLanguage, targetLanguage, cancellationToken);
            if (pair is null)
            {
                if (_loggedSkips.Add(entry.Name))
                {
                    _logger.LogInformation(
                        "Skipping {Kind}translation service {Service}: no support for {Source}->{Target}.",
                        batch ? "batch " : string.Empty, entry.Name, sourceLanguage, targetLanguage);
                }
                continue;
            }
            candidates.Add(new TranslationCandidate(entry, pair, index));
        }

        var sorted = candidates
            .OrderBy(candidate => candidate.Pair.Tier)
            .ThenBy(candidate => candidate.ChainIndex)
            .ToList();

        _candidatesByPair[(sourceLanguage, targetLanguage)] = sorted;
        return sorted;
    }

    private void LogFallback(TranslationCandidate candidate, string requestedSource, string requestedTarget)
    {
        if (candidate.Pair.Tier == MatchTier.Exact)
        {
            return;
        }
        if (!_loggedFallbacks.Add(candidate))
        {
            return;
        }

        _logger.LogInformation(
            "Translation service {Service} matched {RequestedSource}->{RequestedTarget} as {MatchedSource}->{MatchedTarget} ({Tier}).",
            candidate.Entry.Name,
            requestedSource,
            requestedTarget,
            candidate.Pair.Source,
            candidate.Pair.Target,
            candidate.Pair.Tier);
    }

    /// <summary>
    /// Translates subtitles in batch mode.
    /// </summary>
    public async Task<List<SubtitleItem>> TranslateSubtitlesBatch(
        List<SubtitleItem> subtitles,
        TranslationRequest translationRequest,
        bool stripSubtitleFormatting,
        bool preserveLineBreaks,
        int batchSize = 0,
        CancellationToken cancellationToken = default)
    {
        if (_progressService == null)
        {
            throw new TranslationException("Subtitle translator could not be initialized, progress service is null.");
        }

        if (batchSize <= 0)
        {
            batchSize = subtitles.Count;
        }

        var totalBatches = (int)Math.Ceiling((double)subtitles.Count / batchSize);
        var processedSubtitles = 0;

        for (var batchIndex = 0; batchIndex < totalBatches; batchIndex++)
        {
            if (cancellationToken.IsCancellationRequested)
            {
                _lastProgression = -1;
                break;
            }

            var currentBatch = subtitles
                .Skip(batchIndex * batchSize)
                .Take(batchSize)
                .ToList();

            var newlyTranslated = await ProcessSubtitleBatch(
                currentBatch,
                translationRequest.SourceLanguage,
                translationRequest.TargetLanguage,
                stripSubtitleFormatting,
                preserveLineBreaks,
                cancellationToken);

            if (newlyTranslated.Count > 0)
            {
                var lineData = newlyTranslated.Select(subtitle =>
                {
                    _translationByPosition.TryGetValue(subtitle.Position, out var entry);
                    return new TranslatedLineData
                    {
                        Position = subtitle.Position,
                        Source = string.Join(" ", stripSubtitleFormatting ? subtitle.PlaintextLines : subtitle.Lines),
                        Target = string.Join(" ", subtitle.TranslatedLines),
                        Service = entry.Service,
                        Pair = entry.Pair
                    };
                }).ToList();
                await _progressService!.EmitLines(translationRequest, lineData);
            }

            processedSubtitles += currentBatch.Count;
            await EmitProgress(translationRequest, processedSubtitles, subtitles.Count);
        }

        _lastProgression = -1;
        return subtitles;
    }

    /// <summary>
    /// Translates a batch of subtitles, walking batch-capable services in best-match order
    /// and falling back on per-service failure.
    /// </summary>
    public async Task<List<SubtitleItem>> ProcessSubtitleBatch(
        List<SubtitleItem> currentBatch,
        string sourceLanguage,
        string targetLanguage,
        bool stripSubtitleFormatting,
        bool preserveLineBreaks,
        CancellationToken cancellationToken)
    {
        var toTranslate = currentBatch.Where(subtitle => subtitle.TranslatedLines.Count == 0).ToList();
        if (toTranslate.Count == 0)
        {
            return [];
        }

        if (!_services.Any(service => service.BatchService is not null))
        {
            throw new TranslationException("No batch-capable translation services are configured.");
        }

        var candidates = await GetTranslationCandidates(sourceLanguage, targetLanguage, batch: true, cancellationToken);
        var capableCandidates = candidates.Where(candidate => candidate.Entry.BatchService is not null).ToList();

        if (capableCandidates.Count == 0)
        {
            throw new TranslationException(
                $"All configured batch translation services were skipped, no service supports {sourceLanguage}->{targetLanguage}.");
        }

        Exception? lastError = null;
        foreach (var candidate in capableCandidates)
        {
            cancellationToken.ThrowIfCancellationRequested();
            try
            {
                await RunBatch(
                    candidate,
                    toTranslate,
                    stripSubtitleFormatting,
                    preserveLineBreaks,
                    cancellationToken);
                LogFallback(candidate, sourceLanguage, targetLanguage);
                return toTranslate;
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                throw;
            }
            catch (Exception ex)
            {
                lastError = ex;
                _logger.LogWarning(ex, "Batch translation service {Service} failed.", candidate.Entry.Name);
            }
        }

        throw new TranslationException("All configured batch translation services failed.", lastError);
    }

    private async Task RunBatch(
        TranslationCandidate candidate,
        List<SubtitleItem> toTranslate,
        bool stripSubtitleFormatting,
        bool preserveLineBreaks,
        CancellationToken cancellationToken)
    {
        var lineSeparator = preserveLineBreaks ? "\n" : " ";
        var batchItems = toTranslate.Select(subtitle =>
        {
            var contentLines = stripSubtitleFormatting ? subtitle.PlaintextLines : subtitle.Lines;
            return new BatchSubtitleItem
            {
                Position = subtitle.Position,
                Line = string.Join(lineSeparator, contentLines)
            };
        }).ToList();

        var batchResults = await candidate.Entry.BatchService!.TranslateBatchAsync(
            batchItems,
            candidate.Pair.Source,
            candidate.Pair.Target,
            cancellationToken);

        foreach (var subtitle in toTranslate)
        {
            var contentLines = stripSubtitleFormatting ? subtitle.PlaintextLines : subtitle.Lines;
            if (!batchResults.TryGetValue(subtitle.Position, out var translated))
            {
                _logger.LogWarning("Translation not found for subtitle at position {Position} using original line.", subtitle.Position);
                subtitle.TranslatedLines = contentLines;
                continue;
            }

            if (stripSubtitleFormatting)
            {
                translated = SubtitleFormatterService.RemoveMarkup(translated);
            }

            subtitle.TranslatedLines = ToSubtitleLines(
                translated,
                contentLines.Count,
                preserveLineBreaks,
                stripSubtitleFormatting,
                subtitle.Position);
            _translationByPosition[subtitle.Position] = (candidate.Entry.Name, candidate.Pair);
        }
    }

    /// <summary>
    /// Resolves a raw translated string back into a list of subtitle lines.
    /// </summary>
    private List<string> ToSubtitleLines(
        string translated,
        int originalLineCount,
        bool preserveLineBreaks,
        bool stripSubtitleFormatting,
        int position)
    {
        if (preserveLineBreaks && originalLineCount > 1)
        {
            var splitLines = translated.Split('\n').Select(l => l.TrimEnd('\r')).ToList();
            if (splitLines.Count == originalLineCount)
            {
                return splitLines;
            }

            _logger.LogWarning(
                "Line break count mismatch at position {Position} (expected {Expected}, got {Actual}); collapsing to single line.",
                position, originalLineCount, splitLines.Count);
            return [string.Join(" ", splitLines)];
        }

        return originalLineCount > 1 && stripSubtitleFormatting
            ? translated.SplitIntoLines(MaxLineLength)
            : [translated];
    }

    /// <summary>
    /// Builds a list of subtitle text strings as context around a given subtitle index.
    /// </summary>
    /// <param name="subtitles">The list of subtitle items.</param>
    /// <param name="startIndex">The index around which to build context.</param>
    /// <param name="count">The number of subtitles to include before or after the index.</param>
    /// <param name="stripSubtitleFormatting">Whether to strip formatting from subtitles.</param>
    /// <param name="isBeforeContext">If true, builds context before the index; otherwise, builds after.</param>
    private static List<string> BuildContext(
        List<SubtitleItem> subtitles,
        int startIndex,
        int count,
        bool stripSubtitleFormatting,
        bool isBeforeContext)
    {
        List<string> context = [];

        var start = isBeforeContext
            ? Math.Max(0, startIndex - count)
            : startIndex + 1;

        var end = isBeforeContext
            ? startIndex
            : Math.Min(subtitles.Count, startIndex + 1 + count);

        for (var i = start; i < end; i++)
        {
            var contextSubtitle = subtitles[i];
            context.Add(string.Join(" ",
                stripSubtitleFormatting ? contextSubtitle.PlaintextLines : contextSubtitle.Lines));
        }

        return context.Count > 0 ? context : [];
    }

    /// <summary>
    /// Emits translation progress updates if progress has changed since the last emission.
    /// </summary>
    /// <param name="request">The translation request being processed.</param>
    /// <param name="iteration">The current subtitle index being processed.</param>
    /// <param name="total">The total number of subtitles in the request.</param>
    private async Task EmitProgress(TranslationRequest request, int iteration, int total)
    {
        var progress = (int)Math.Round((double)iteration * 100 / total);

        if (progress != _lastProgression)
        {
            _logger.LogInformation($"Progress: {progress}% (Subtitle {iteration} of {total})");
            await _progressService!.Emit(request, progress);
            _lastProgression = progress;
        }
    }
}
```

- [ ] **Step 3: Build the test project — expect a compile error in `TranslationJob.cs` consumer**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj`
Expected: FAIL — `TranslationJob.cs` still passes a 4th `maxConcurrentRequests` argument to the constructor, which no longer exists. (Fixed in Task 2.) The `SubtitleTranslationService.cs` file itself compiles.

- [ ] **Step 4: Commit**

```bash
git add Lingarr.Server/Services/SubtitleTranslationService.cs Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs
git commit -m "refactor: restore sequential subtitle translation (remove concurrency)"
```

---

## Task 2: Remove concurrency wiring from `TranslationJob`

**Files:**
- Modify: `Lingarr.Server/Jobs/TranslationJob.cs`

- [ ] **Step 1: Remove the setting from the fetch list**

In the `GetSettings([...])` array (around line 92-101), delete the line:

```csharp
                SettingKeys.Translation.MaxConcurrentRequests
```

Make sure the now-last item before the closing `]` (`SettingKeys.Translation.SubtitleTag`) does not have a dangling comma issue — a trailing comma is valid C#, so you may leave the preceding line as-is.

- [ ] **Step 2: Remove the parse block**

Delete this block (around line 125-127):

```csharp
            var maxConcurrentRequests = int.TryParse(settings[SettingKeys.Translation.MaxConcurrentRequests], out var concurrency)
                ? Math.Max(1, concurrency)
                : 1;
```

- [ ] **Step 3: Update the constructor call**

Change (around line 182):

```csharp
            using var translator = new SubtitleTranslationService(services, _logger, _progressService, maxConcurrentRequests);
```

to:

```csharp
            var translator = new SubtitleTranslationService(services, _logger, _progressService);
```

- [ ] **Step 4: Build — expect failure in `SettingKeys` reference still present? No — verify**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj`
Expected: PASS (the const `SettingKeys.Translation.MaxConcurrentRequests` still exists; it is removed in Task 3). If it fails, re-check Steps 1-3.

- [ ] **Step 5: Commit**

```bash
git add Lingarr.Server/Jobs/TranslationJob.cs
git commit -m "refactor: stop reading max_concurrent_requests in TranslationJob"
```

---

## Task 3: Remove the `MaxConcurrentRequests` setting key

**Files:**
- Modify: `Lingarr.Core/Configuration/SettingKeys.cs`

- [ ] **Step 1: Delete the const**

Remove this line (around line 92):

```csharp
        public const string MaxConcurrentRequests = "max_concurrent_requests";
```

- [ ] **Step 2: Build the whole server**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj`
Expected: PASS — no remaining references to `MaxConcurrentRequests` in server code.

- [ ] **Step 3: Run server tests**

Run: `dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj`
Expected: PASS — all remaining tests green (the 3 concurrency tests were removed in Task 1).

- [ ] **Step 4: Commit**

```bash
git add Lingarr.Core/Configuration/SettingKeys.cs
git commit -m "refactor: remove MaxConcurrentRequests setting key"
```

---

## Task 4: Remove the concurrency control from the client

**Files:**
- Modify: `Lingarr.Client/src/ts/setting.ts`
- Modify: `Lingarr.Client/src/components/features/settings/TranslationSettings.vue`

- [ ] **Step 1: Remove the const from `setting.ts`**

Delete the line (around line 55):

```ts
    MAX_CONCURRENT_REQUESTS: 'max_concurrent_requests',
```

- [ ] **Step 2: Remove the type field from `setting.ts`**

Delete the line (around line 121):

```ts
    max_concurrent_requests: string
```

- [ ] **Step 3: Remove the UI block in `TranslationSettings.vue`**

Delete the template block (around line 82-91):

```html
            <div class="flex flex-col space-x-2">
                <span class="font-semibold">Max concurrent requests:</span>
                Number of translation requests sent in parallel. Increase for faster
                translation on services that support concurrent load (e.g. local Ollama).
                Default is 1 (sequential).
            </div>
            <InputComponent
                v-model="maxConcurrentRequests"
                :validation-type="INPUT_VALIDATION_TYPE.NUMBER"
                @update:validation="(val) => (isValid.maxConcurrentRequests = val)" />
```

- [ ] **Step 4: Remove the `isValid` entry in `TranslationSettings.vue`**

In the `reactive({...})` object (around line 107-114), delete the line:

```ts
    maxConcurrentRequests: true
```

and remove the trailing comma from the now-last entry `retryDelayMultiplier: true,` → `retryDelayMultiplier: true`.

- [ ] **Step 5: Remove the computed in `TranslationSettings.vue`**

Delete the whole computed (around line 169-177):

```ts
const maxConcurrentRequests = computed({
    get: (): string => settingsStore.getSetting(SETTINGS.MAX_CONCURRENT_REQUESTS) as string,
    set: (newValue: string): void => {
        const num = parseInt(newValue, 10)
        const valid = isValid.maxConcurrentRequests && !isNaN(num) && num >= 1
        settingsStore.updateSetting(SETTINGS.MAX_CONCURRENT_REQUESTS, newValue, valid)
        if (valid) saveNotification.value?.show()
    }
})
```

- [ ] **Step 6: Typecheck/build the client**

Run: `cd Lingarr.Client && npm run build`
Expected: PASS — no remaining references to `MAX_CONCURRENT_REQUESTS` / `maxConcurrentRequests`.

- [ ] **Step 7: Commit**

```bash
git add Lingarr.Client/src/ts/setting.ts Lingarr.Client/src/components/features/settings/TranslationSettings.vue
git commit -m "refactor: remove max concurrent requests UI control"
```

---

## Task 5: Migration to delete the persisted `max_concurrent_requests` row

**Files:**
- Create: `Lingarr.Migrations/Migrations/M0014_RemoveMaxConcurrentRequests.cs`

- [ ] **Step 1: Create the migration**

Create `Lingarr.Migrations/Migrations/M0014_RemoveMaxConcurrentRequests.cs` with:

```csharp
using FluentMigrator;

namespace Lingarr.Migrations.Migrations;

[Migration(14)]
public class M0014_RemoveMaxConcurrentRequests : Migration
{
    public override void Up()
    {
        if (Schema.Table("settings").Exists())
        {
            Delete.FromTable("settings").Row(new { key = "max_concurrent_requests" });
        }
    }

    public override void Down()
    {
        if (Schema.Table("settings").Exists())
        {
            Insert.IntoTable("settings").Row(new { key = "max_concurrent_requests", value = "1" });
        }
    }
}
```

- [ ] **Step 2: Build the migrations project**

Run: `dotnet build Lingarr.Migrations/Lingarr.Migrations.csproj`
Expected: PASS.

- [ ] **Step 3: Run migrations tests**

Run: `dotnet test Lingarr.Migrations.Tests/Lingarr.Migrations.Tests.csproj`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add Lingarr.Migrations/Migrations/M0014_RemoveMaxConcurrentRequests.cs
git commit -m "feat: add migration removing max_concurrent_requests setting"
```

> **CHECKPOINT (Part 1 complete):** Translation is now strictly sequential, the concurrency setting/UI/row are gone. Server + migrations + client all build and test green.

---

# PART 2 — Add `{translatedBefore}` translated context (backend)

## Task 6: Add the `AiTranslatedBefore` setting key

**Files:**
- Modify: `Lingarr.Core/Configuration/SettingKeys.cs`

- [ ] **Step 1: Add the const**

Immediately after the existing line `public const string AiContextAfter = "ai_context_after";` (around line 77), add:

```csharp
        public const string AiTranslatedBefore = "ai_translated_before";
```

- [ ] **Step 2: Build**

Run: `dotnet build Lingarr.Core/Lingarr.Core.csproj`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Core/Configuration/SettingKeys.cs
git commit -m "feat: add ai_translated_before setting key"
```

---

## Task 7: Add `TranslatedLinesBefore` to the line model

**Files:**
- Modify: `Lingarr.Server/Models/FileSystem/TranslateAbleSubtitleLine.cs`

- [ ] **Step 1: Add the property**

Replace the file content with:

```csharp
namespace Lingarr.Server.Models.FileSystem;

public class TranslateAbleSubtitleLine
{
    public required string SubtitleLine { get; set; }
    public required string SourceLanguage { get; set; }
    public required string TargetLanguage { get; set; }
    public List<string>? ContextLinesBefore { get; set; }
    public List<string>? ContextLinesAfter { get; set; }
    public List<string>? TranslatedLinesBefore { get; set; }
}
```

- [ ] **Step 2: Build**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Server/Models/FileSystem/TranslateAbleSubtitleLine.cs
git commit -m "feat: add TranslatedLinesBefore to TranslateAbleSubtitleLine"
```

---

## Task 8: Thread `translatedLinesBefore` through `ApplyContextIfEnabled`, the interface, and all services

This is a compile-driven change: the interface signature changes, so every implementer must be updated in the same task to keep the build green.

**Files:**
- Modify: `Lingarr.Server/Services/Translation/Base/BaseLanguageService.cs`
- Modify: `Lingarr.Server/Interfaces/Services/Translation/ITranslationService.cs`
- Modify: `Lingarr.Server/Services/Translation/OpenAiService.cs`
- Modify: `Lingarr.Server/Services/Translation/LocalAiService.cs`
- Modify: `Lingarr.Server/Services/Translation/AnthropicService.cs`
- Modify: `Lingarr.Server/Services/Translation/GoogleGeminiService.cs`
- Modify: `Lingarr.Server/Services/Translation/DeepSeekService.cs`
- Modify: `Lingarr.Server/Services/Translation/DeepLService.cs`
- Modify: `Lingarr.Server/Services/Translation/LibreService.cs`
- Modify: `Lingarr.Server/Services/Translation/GTranslatorService.cs`
- Test: `Lingarr.Server.Tests/Services/Translation/GoogleGeminiServiceTests.cs`

- [ ] **Step 1: Write a failing test for `{translatedBefore}` substitution (via GoogleGemini request body)**

Add this test to `GoogleGeminiServiceTests.cs`. It enables the context prompt with a `{translatedBefore}` placeholder and asserts the captured outgoing HTTP request body contains the substituted translated line. Model the HTTP capture on the existing tests in that file (they already mock `HttpMessageHandler`). Add:

```csharp
    [Fact]
    public async Task TranslateAsync_WithContextEnabled_SubstitutesTranslatedBeforePlaceholder()
    {
        // Arrange
        var settings = new Dictionary<string, string>
        {
            { SettingKeys.Translation.Gemini.ApiKey, "test-api-key" },
            { SettingKeys.Translation.Gemini.Model, "gemini-pro" },
            { SettingKeys.Translation.AiPrompt, "Translate this." },
            { SettingKeys.Translation.AiContextPrompt, "PRIOR: {translatedBefore} ::: LINE: {lineToTranslate}" },
            { SettingKeys.Translation.AiContextPromptEnabled, "true" },
            { SettingKeys.Translation.Gemini.RequestTemplate, "" },
            { SettingKeys.Translation.RequestTimeout, "30" },
            { SettingKeys.Translation.MaxRetries, "3" },
            { SettingKeys.Translation.RetryDelay, "1000" },
            { SettingKeys.Translation.RetryDelayMultiplier, "2" },
            { SettingKeys.Translation.LanguageCodeFormat, "false" }
        };
        _settingsMock.Setup(s => s.GetSettings(It.IsAny<IEnumerable<string>>())).ReturnsAsync(settings);

        string capturedBody = string.Empty;
        _httpMessageHandlerMock
            .Protected()
            .Setup<Task<HttpResponseMessage>>(
                "SendAsync",
                ItExpr.IsAny<HttpRequestMessage>(),
                ItExpr.IsAny<CancellationToken>())
            .Returns(async (HttpRequestMessage req, CancellationToken _) =>
            {
                capturedBody = req.Content == null ? string.Empty : await req.Content.ReadAsStringAsync();
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent(
                        "{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hola\"}]}}]}",
                        Encoding.UTF8, "application/json")
                };
            });

        // Act
        await _service.TranslateAsync(
            "hello",
            "en",
            "es",
            contextLinesBefore: null,
            contextLinesAfter: null,
            translatedLinesBefore: new List<string> { "buenas tardes" },
            CancellationToken.None);

        // Assert
        Assert.Contains("buenas tardes", capturedBody);
    }
```

> Note: this test uses `ItExpr` (`Moq.Protected`) and `HttpStatusCode`/`Encoding`, which are already imported in `GoogleGeminiServiceTests.cs`. If the existing Gemini response-parsing shape differs, mirror whatever a passing existing test in this file uses for the success-response JSON body and the HTTP capture mechanism — keep the assertion (`Assert.Contains("buenas tardes", capturedBody)`) intact.

- [ ] **Step 2: Run the test — expect a COMPILE failure**

Run: `dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~TranslateAsync_WithContextEnabled_SubstitutesTranslatedBeforePlaceholder"`
Expected: FAIL to compile — `TranslateAsync` does not yet accept a `translatedLinesBefore` argument.

- [ ] **Step 3: Update `ApplyContextIfEnabled` in `BaseLanguageService.cs`**

Replace the method (around line 48-62) with:

```csharp
    protected string ApplyContextIfEnabled(
        string text,
        List<string>? contextLinesBefore,
        List<string>? contextLinesAfter,
        List<string>? translatedLinesBefore)
    {
        if (_contextPromptEnabled != "true" || string.IsNullOrEmpty(_contextPrompt))
        {
            return text;
        }

        _replacements["contextBefore"] = string.Join("\n", contextLinesBefore ?? []);
        _replacements["lineToTranslate"] = text;
        _replacements["contextAfter"] = string.Join("\n", contextLinesAfter ?? []);
        _replacements["translatedBefore"] = string.Join("\n", translatedLinesBefore ?? []);
        return ReplacePlaceholders(_contextPrompt, _replacements);
    }
```

- [ ] **Step 4: Update the interface `ITranslationService.TranslateAsync`**

In `ITranslationService.cs`, replace the method signature (and add the doc line) so it reads:

```csharp
    /// <param name="contextLinesBefore">List of subtitle lines before the subtitle line</param>
    /// <param name="contextLinesAfter">List of subtitle lines after the subtitle line</param>
    /// <param name="translatedLinesBefore">List of already-translated lines preceding the subtitle line</param>
    /// <param name="cancellationToken">Token to cancel the translation operation</param>
    /// <returns>A task that represents the asynchronous operation. The task result contains the translated text.</returns>
    /// <exception cref="ArgumentException">Thrown when the input parameters are invalid or empty.</exception>
    /// <exception cref="TranslationException">Thrown when an error occurs during the translation process.</exception>
    Task<string> TranslateAsync(
        string text,
        string sourceLanguage,
        string targetLanguage,
        List<string>? contextLinesBefore,
        List<string>? contextLinesAfter,
        List<string>? translatedLinesBefore,
        CancellationToken cancellationToken);
```

(Leave the existing `text` / `sourceLanguage` / `targetLanguage` doc lines above untouched.)

- [ ] **Step 5: Update the 5 AI services that call `ApplyContextIfEnabled`**

For each of `OpenAiService.cs`, `LocalAiService.cs`, `AnthropicService.cs`, `GoogleGeminiService.cs`, `DeepSeekService.cs`:

(a) Add the parameter to the `TranslateAsync` signature — insert `List<string>? translatedLinesBefore,` after the `contextLinesAfter` parameter and before `CancellationToken cancellationToken`. For example, the block becomes:

```csharp
        List<string>? contextLinesBefore,
        List<string>? contextLinesAfter,
        List<string>? translatedLinesBefore,
        CancellationToken cancellationToken)
```

(b) Update the `ApplyContextIfEnabled` call (currently `text = ApplyContextIfEnabled(text, contextLinesBefore, contextLinesAfter);`) to:

```csharp
        text = ApplyContextIfEnabled(text, contextLinesBefore, contextLinesAfter, translatedLinesBefore);
```

- [ ] **Step 6: Update the 3 services that ignore context**

For each of `DeepLService.cs`, `LibreService.cs`, `GTranslatorService.cs`: add the same `List<string>? translatedLinesBefore,` parameter to the `TranslateAsync` signature (after `contextLinesAfter`, before `CancellationToken cancellationToken`). No body change — these services do not use context parameters.

- [ ] **Step 7: Fix the per-line test harness mock in `SubtitleTranslationServiceTests.cs`**

The `CreatePerLineHarness` mock setup for `TranslateAsync` (around line 61-69) must add one more `It.IsAny<List<string>?>()` for the new parameter and one more discard in the lambda. Replace that setup with:

```csharp
        translationServiceMock
            .Setup(t => t.TranslateAsync(
                It.IsAny<string>(),
                It.IsAny<string>(),
                It.IsAny<string>(),
                It.IsAny<List<string>?>(),
                It.IsAny<List<string>?>(),
                It.IsAny<List<string>?>(),
                It.IsAny<CancellationToken>()))
            .ReturnsAsync((string text, string _, string _, List<string>? _, List<string>? _, List<string>? _, CancellationToken _) => translate(text));
```

- [ ] **Step 8: Run the new substitution test — expect PASS**

Run: `dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~TranslateAsync_WithContextEnabled_SubstitutesTranslatedBeforePlaceholder"`
Expected: PASS.

- [ ] **Step 9: Build the full server + run all server tests**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj && dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj`
Expected: PASS — all implementers updated, no other callers of `TranslateAsync` left with the old arity (the only production caller is `SubtitleTranslationService.TranslateSubtitleLine`, updated next task; it currently calls with 6 args and will fail to compile until Task 9). If the build fails ONLY in `SubtitleTranslationService.TranslateSubtitleLine` (missing 7th arg), that is expected and resolved in Task 9 — in that case run just the Gemini filter test in Step 8 to confirm substitution, and proceed.

> Implementation order tip: do Step 9's full build together with Task 9 so the solution compiles end-to-end before running the whole suite.

- [ ] **Step 10: Commit**

```bash
git add Lingarr.Server/Services/Translation Lingarr.Server/Interfaces/Services/Translation/ITranslationService.cs Lingarr.Server.Tests/Services/Translation/GoogleGeminiServiceTests.cs Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs
git commit -m "feat: thread translatedLinesBefore through TranslateAsync and context prompt"
```

---

## Task 9: Build & pass translated context in `SubtitleTranslationService`

**Files:**
- Modify: `Lingarr.Server/Services/SubtitleTranslationService.cs`
- Test: `Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs`

- [ ] **Step 1: Write the failing test**

Add to `SubtitleTranslationServiceTests.cs` (in the `TranslateSubtitles` region). It captures the `translatedLinesBefore` passed for the 3rd subtitle when `translatedBefore: 2`, and asserts it equals the prior two translated lines in chronological order. Use a fresh mock so we can capture the argument:

```csharp
    [Fact]
    public async Task TranslateSubtitles_WithTranslatedBefore_PassesPriorTranslatedLines()
    {
        // Arrange — translate each line to "<text>_t"; capture translatedLinesBefore for the 3rd line ("c")
        var translationServiceMock = new Mock<ITranslationService>();
        translationServiceMock
            .Setup(t => t.GetLanguagePair(
                It.IsAny<string>(), It.IsAny<string>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync((string source, string target, CancellationToken _) =>
                new LanguagePair { Source = source, Target = target, Tier = MatchTier.Exact });

        List<string>? capturedForC = null;
        translationServiceMock
            .Setup(t => t.TranslateAsync(
                It.IsAny<string>(), It.IsAny<string>(), It.IsAny<string>(),
                It.IsAny<List<string>?>(), It.IsAny<List<string>?>(),
                It.IsAny<List<string>?>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync((string text, string _, string _,
                List<string>? _, List<string>? _, List<string>? translatedBefore, CancellationToken _) =>
            {
                if (text == "c")
                {
                    capturedForC = translatedBefore;
                }
                return text + "_t";
            });

        var progressServiceMock = new Mock<IProgressService>();
        progressServiceMock.Setup(p => p.Emit(It.IsAny<TranslationRequest>(), It.IsAny<int>())).Returns(Task.CompletedTask);
        progressServiceMock.Setup(p => p.EmitLine(
            It.IsAny<TranslationRequest>(), It.IsAny<int>(), It.IsAny<string>(),
            It.IsAny<string>(), It.IsAny<string?>(), It.IsAny<LanguagePair?>())).Returns(Task.CompletedTask);

        var service = new SubtitleTranslationService(
            [new TranslationServiceEntry("test", translationServiceMock.Object, null)],
            NullLogger.Instance,
            progressServiceMock.Object);

        var subtitles = new List<SubtitleItem>
        {
            Subtitle(1, "a"), Subtitle(2, "b"), Subtitle(3, "c")
        };

        // Act
        await service.TranslateSubtitles(subtitles, NewRequest(),
            stripSubtitleFormatting: false, preserveLineBreaks: false,
            contextBefore: 0, contextAfter: 0, translatedBefore: 2,
            CancellationToken.None);

        // Assert — "c" sees the two already-translated prior lines, oldest first
        Assert.Equal(["a_t", "b_t"], capturedForC);
    }

    [Fact]
    public async Task TranslateSubtitles_WithTranslatedBeforeZero_PassesNoTranslatedLines()
    {
        // Arrange
        List<string>? capturedForB = null;
        var translationServiceMock = new Mock<ITranslationService>();
        translationServiceMock
            .Setup(t => t.GetLanguagePair(
                It.IsAny<string>(), It.IsAny<string>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync((string source, string target, CancellationToken _) =>
                new LanguagePair { Source = source, Target = target, Tier = MatchTier.Exact });
        translationServiceMock
            .Setup(t => t.TranslateAsync(
                It.IsAny<string>(), It.IsAny<string>(), It.IsAny<string>(),
                It.IsAny<List<string>?>(), It.IsAny<List<string>?>(),
                It.IsAny<List<string>?>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync((string text, string _, string _,
                List<string>? _, List<string>? _, List<string>? translatedBefore, CancellationToken _) =>
            {
                if (text == "b")
                {
                    capturedForB = translatedBefore;
                }
                return text + "_t";
            });

        var progressServiceMock = new Mock<IProgressService>();
        progressServiceMock.Setup(p => p.Emit(It.IsAny<TranslationRequest>(), It.IsAny<int>())).Returns(Task.CompletedTask);
        progressServiceMock.Setup(p => p.EmitLine(
            It.IsAny<TranslationRequest>(), It.IsAny<int>(), It.IsAny<string>(),
            It.IsAny<string>(), It.IsAny<string?>(), It.IsAny<LanguagePair?>())).Returns(Task.CompletedTask);

        var service = new SubtitleTranslationService(
            [new TranslationServiceEntry("test", translationServiceMock.Object, null)],
            NullLogger.Instance,
            progressServiceMock.Object);

        var subtitles = new List<SubtitleItem> { Subtitle(1, "a"), Subtitle(2, "b") };

        // Act
        await service.TranslateSubtitles(subtitles, NewRequest(),
            stripSubtitleFormatting: false, preserveLineBreaks: false,
            contextBefore: 0, contextAfter: 0, translatedBefore: 0,
            CancellationToken.None);

        // Assert — null or empty: no translated context requested
        Assert.True(capturedForB == null || capturedForB.Count == 0);
    }
```

- [ ] **Step 2: Run the tests — expect COMPILE failure**

Run: `dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~TranslateSubtitles_WithTranslatedBefore"`
Expected: FAIL to compile — `TranslateSubtitles` has no `translatedBefore` parameter yet.

- [ ] **Step 3: Add the `translatedBefore` parameter and build the context**

In `SubtitleTranslationService.cs`:

(a) Add the parameter to `TranslateSubtitles` after `contextAfter`:

```csharp
    public async Task<List<SubtitleItem>> TranslateSubtitles(
        List<SubtitleItem> subtitles,
        TranslationRequest translationRequest,
        bool stripSubtitleFormatting,
        bool preserveLineBreaks,
        int contextBefore,
        int contextAfter,
        int translatedBefore,
        CancellationToken cancellationToken)
```

(b) Where the source context is built (just after the `var contextLinesBefore = ...` / `var contextLinesAfter = ...` lines inside the loop), add:

```csharp
            var translatedLinesBefore = BuildTranslatedContext(subtitles, index, translatedBefore, stripSubtitleFormatting);
```

(c) In the `new TranslateAbleSubtitleLine { ... }` initializer, add the new field after `ContextLinesAfter`:

```csharp
                    ContextLinesAfter = contextLinesAfter.Count > 0 ? contextLinesAfter : null,
                    TranslatedLinesBefore = translatedLinesBefore.Count > 0 ? translatedLinesBefore : null
```

(d) Update `TranslateSubtitleLine` to forward the new field to `TranslateAsync`. Change the `TranslateAsync` call (in `TranslateSubtitleLine`) to add `translateAbleSubtitle.TranslatedLinesBefore,` after `translateAbleSubtitle.ContextLinesAfter,`:

```csharp
                var translated = await candidate.Entry.Service.TranslateAsync(
                    translateAbleSubtitle.SubtitleLine,
                    candidate.Pair.Source,
                    candidate.Pair.Target,
                    translateAbleSubtitle.ContextLinesBefore,
                    translateAbleSubtitle.ContextLinesAfter,
                    translateAbleSubtitle.TranslatedLinesBefore,
                    cancellationToken);
```

(e) Add the new helper method next to `BuildContext`:

```csharp
    /// <summary>
    /// Builds the list of already-translated lines immediately preceding a subtitle index,
    /// in chronological order (oldest first). Because translation is sequential and in order,
    /// every prior subtitle already has its <see cref="SubtitleItem.TranslatedLines"/> populated.
    /// </summary>
    /// <param name="subtitles">The list of subtitle items.</param>
    /// <param name="startIndex">The index of the line being translated.</param>
    /// <param name="count">How many preceding translated lines to include.</param>
    /// <param name="stripSubtitleFormatting">Whether plaintext source counterparts are used (kept for signature symmetry).</param>
    private static List<string> BuildTranslatedContext(
        List<SubtitleItem> subtitles,
        int startIndex,
        int count,
        bool stripSubtitleFormatting)
    {
        if (count <= 0)
        {
            return [];
        }

        List<string> translated = [];
        var start = Math.Max(0, startIndex - count);
        for (var i = start; i < startIndex; i++)
        {
            var line = string.Join(" ", subtitles[i].TranslatedLines);
            if (!string.IsNullOrWhiteSpace(line))
            {
                translated.Add(line);
            }
        }

        return translated;
    }
```

> Note: `stripSubtitleFormatting` is accepted for symmetry with `BuildContext` and possible future use; the translated text is taken from `TranslatedLines` directly regardless. If a linter flags the unused parameter, it is acceptable to drop it from this helper and its call site — keep the rest identical.

- [ ] **Step 4: Run the new tests — expect PASS**

Run: `dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj --filter "FullyQualifiedName~TranslateSubtitles_WithTranslatedBefore"`
Expected: PASS (both tests).

- [ ] **Step 5: Build full server + full test suite**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj && dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj`
Expected: FAIL — `TranslationJob.cs` calls `TranslateSubtitles(...)` without the new `translatedBefore` argument (fixed in Task 10). All other tests pass.

- [ ] **Step 6: Commit**

```bash
git add Lingarr.Server/Services/SubtitleTranslationService.cs Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs
git commit -m "feat: build and pass translated context to per-line translation"
```

---

## Task 10: Read `ai_translated_before` in `TranslationJob` and pass it

**Files:**
- Modify: `Lingarr.Server/Jobs/TranslationJob.cs`

- [ ] **Step 1: Add the setting to the fetch list**

In the `GetSettings([...])` array, alongside `SettingKeys.Translation.AiContextBefore` and `SettingKeys.Translation.AiContextAfter` (around line 92-94), add:

```csharp
                SettingKeys.Translation.AiTranslatedBefore,
```

- [ ] **Step 2: Parse the count alongside contextBefore/contextAfter**

Inside the `if (contextPromptEnabled) { ... }` block (around line 113-123), add a `translatedBefore` local. Replace the block with:

```csharp
            var contextBefore = 0;
            var contextAfter = 0;
            var translatedBefore = 0;
            if (contextPromptEnabled)
            {
                contextBefore = int.TryParse(settings[SettingKeys.Translation.AiContextBefore],
                    out var linesBefore)
                    ? linesBefore
                    : 0;
                contextAfter = int.TryParse(settings[SettingKeys.Translation.AiContextAfter],
                    out var linesAfter)
                    ? linesAfter
                    : 0;
                translatedBefore = int.TryParse(settings[SettingKeys.Translation.AiTranslatedBefore],
                    out var linesTranslatedBefore)
                    ? linesTranslatedBefore
                    : 0;
            }
```

- [ ] **Step 3: Pass it to `TranslateSubtitles`**

Update the call (around line 239-247) to include `translatedBefore` after `contextAfter`:

```csharp
                translatedSubtitles = await translator.TranslateSubtitles(
                    subtitles,
                    request,
                    stripSubtitleFormatting,
                    preserveLineBreaks,
                    contextBefore,
                    contextAfter,
                    translatedBefore,
                    cancellationToken
                );
```

- [ ] **Step 4: Build full server + full test suite**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj && dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj`
Expected: PASS — the whole solution compiles and all tests are green.

- [ ] **Step 5: Commit**

```bash
git add Lingarr.Server/Jobs/TranslationJob.cs
git commit -m "feat: read ai_translated_before and pass to TranslateSubtitles"
```

> **CHECKPOINT (Part 2 complete):** Backend builds `{translatedBefore}` from prior translated lines and the full server suite passes.

---

# PART 3 — Settings seed, UI, placeholder

## Task 11: Migration to seed `ai_translated_before`

**Files:**
- Create: `Lingarr.Migrations/Migrations/M0015_SeedAiTranslatedBefore.cs`

- [ ] **Step 1: Create the migration**

Create `Lingarr.Migrations/Migrations/M0015_SeedAiTranslatedBefore.cs`:

```csharp
using FluentMigrator;

namespace Lingarr.Migrations.Migrations;

[Migration(15)]
public class M0015_SeedAiTranslatedBefore : Migration
{
    public override void Up()
    {
        if (Schema.Table("settings").Exists())
        {
            Insert.IntoTable("settings").Row(new { key = "ai_translated_before", value = "2" });
        }
    }

    public override void Down()
    {
        Delete.FromTable("settings").Row(new { key = "ai_translated_before" });
    }
}
```

- [ ] **Step 2: Build + run migrations tests**

Run: `dotnet build Lingarr.Migrations/Lingarr.Migrations.csproj && dotnet test Lingarr.Migrations.Tests/Lingarr.Migrations.Tests.csproj`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Migrations/Migrations/M0015_SeedAiTranslatedBefore.cs
git commit -m "feat: seed ai_translated_before setting with default 2"
```

---

## Task 12: Add the client setting const + type

**Files:**
- Modify: `Lingarr.Client/src/ts/setting.ts`

- [ ] **Step 1: Add the const**

Next to `AI_CONTEXT_BEFORE` / `AI_CONTEXT_AFTER` (around line 43-44), add:

```ts
    AI_TRANSLATED_BEFORE: 'ai_translated_before',
```

- [ ] **Step 2: Add the type field**

Next to the `ai_context_before` / `ai_context_after` type fields (around line 109-110), add:

```ts
    ai_translated_before: string
```

- [ ] **Step 3: Typecheck the client**

Run: `cd Lingarr.Client && npm run build`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add Lingarr.Client/src/ts/setting.ts
git commit -m "feat: add ai_translated_before client setting key + type"
```

---

## Task 13: Add the "Translated lines before" input to `ContextPrompt.vue`

**Files:**
- Modify: `Lingarr.Client/src/components/features/settings/ContextPrompt.vue`

- [ ] **Step 1: Add the input to the template**

Immediately after the `contextAfter` `InputComponent` block (around line 34-40), add:

```html
                    <InputComponent
                        v-if="aiContextPromptEnabled == 'true'"
                        v-model="translatedBefore"
                        :type="INPUT_TYPE.NUMBER"
                        :validation-type="INPUT_VALIDATION_TYPE.NUMBER"
                        label="Translated lines before"
                        @update:validation="(val) => (isValid.translatedBefore = val)" />
```

- [ ] **Step 2: Add the `isValid` entry**

In the `reactive({...})` object (around line 62-65), add `translatedBefore: true`:

```ts
const isValid = reactive({
    contextBefore: true,
    contextAfter: true,
    translatedBefore: true
})
```

- [ ] **Step 3: Add the computed**

After the `contextAfter` computed (around line 89-97), add:

```ts
const translatedBefore = computed({
    get: () => settingsStore.getSetting(SETTINGS.AI_TRANSLATED_BEFORE) as string,
    set: (newValue: string) => {
        settingsStore.updateSetting(
            SETTINGS.AI_TRANSLATED_BEFORE,
            newValue,
            isValid.translatedBefore
        )
        if (isValid.translatedBefore) {
            saveNotification.value?.show()
        }
    }
})
```

- [ ] **Step 4: Typecheck the client**

Run: `cd Lingarr.Client && npm run build`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Lingarr.Client/src/components/features/settings/ContextPrompt.vue
git commit -m "feat: add translated lines before input to context settings"
```

---

## Task 14: Add the `{translatedBefore}` placeholder to `AiContextPrompt.vue`

**Files:**
- Modify: `Lingarr.Client/src/components/features/settings/services/AiContextPrompt.vue`

- [ ] **Step 1: Add the placeholder entry**

In the `:placeholders="[ ... ]"` array, after the `{contextAfter}` entry (around line 36-43), add a new object:

```js
            {
                placeholder: '{translatedBefore}',
                placeholderText: 'insert {translatedBefore}',
                title: 'Translated context',
                description:
                    'Previously translated lines preceding the current line, in the target language',
                required: false
            }
```

(Add a comma after the previous `{contextAfter}` entry's closing brace so the array stays valid.)

- [ ] **Step 2: Typecheck the client**

Run: `cd Lingarr.Client && npm run build`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add Lingarr.Client/src/components/features/settings/services/AiContextPrompt.vue
git commit -m "feat: expose {translatedBefore} placeholder in context prompt editor"
```

> **CHECKPOINT (Part 3 complete):** Setting seeded (default 2), UI input present, placeholder available in the prompt editor.

---

## Final verification

- [ ] **Step 1: Full server build + tests**

Run: `dotnet build Lingarr.Server/Lingarr.Server.csproj && dotnet test Lingarr.Server.Tests/Lingarr.Server.Tests.csproj`
Expected: PASS.

- [ ] **Step 2: Migrations tests**

Run: `dotnet test Lingarr.Migrations.Tests/Lingarr.Migrations.Tests.csproj`
Expected: PASS.

- [ ] **Step 3: Client build**

Run: `cd Lingarr.Client && npm run build`
Expected: PASS.

- [ ] **Step 4: Grep for leftover references**

Run: `grep -rn "max_concurrent_requests\|MaxConcurrentRequests\|maxConcurrentRequests" Lingarr.Server Lingarr.Core Lingarr.Client/src Lingarr.Server.Tests`
Expected: No matches (the only acceptable remaining hits are `M0013_SeedMaxConcurrentRequests.cs` and `M0014_RemoveMaxConcurrentRequests.cs` — historical migrations). `MAX_CONCURRENT_JOBS` in `ServiceCollectionExtensions.cs` is unrelated and must remain.

- [ ] **Step 5: Manual smoke (optional, requires running app)**

In Settings → Translation context prompt: confirm "Translated lines before" input shows when context is enabled, defaults to `2`, and that adding `{translatedBefore}` to the prompt is offered as a placeholder. Run a small translation through an OpenAI-compatible service and confirm the prompt sent includes prior translated lines.

---

## Self-Review Notes (author)

- **Spec coverage:** Part 1 (remove concurrency: service, job, key, client, migration, tests) → Tasks 1-5. Part 2 (`{translatedBefore}` backend: key, model, `ApplyContextIfEnabled`, interface + all 8 services, `SubtitleTranslationService` count + `BuildTranslatedContext`, job) → Tasks 6-10. Part 3 (seed migration, client const/type, `ContextPrompt.vue`, `AiContextPrompt.vue`) → Tasks 11-14. Testing requirements (substitution, capture-with-count, count=0, sequential order preserved via remaining suite) → Tasks 8 & 9.
- **Type consistency:** `translatedLinesBefore` (param) / `TranslatedLinesBefore` (model property) / `translatedBefore` (int count + Vue computed) / `{translatedBefore}` (placeholder) / `ai_translated_before` (setting key) / `AiTranslatedBefore` (C# const) / `AI_TRANSLATED_BEFORE` (TS const) used consistently throughout.
- **Migration numbering:** `M0014` (remove) and `M0015` (seed) follow `M0013`.
