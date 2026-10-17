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

    /// <summary>
    /// Max gap (ms) between the end of the last occurrence of a plaintext line and the
    /// start of the next one for them to be treated as the same duplicate-line chain.
    /// Covers back-to-back karaoke sweep-highlight sub-lines (contiguous, near-zero gap)
    /// and stacked shadow/glow/border layers (identical Start/End) without merging
    /// genuinely repeated dialogue that recurs minutes apart in different scenes.
    /// </summary>
    private const int DuplicateChainGapMs = 1000;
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
    /// <param name="translatedBefore">Number of preceding already-translated lines to pass as translated context</param>
    /// <param name="cancellationToken">Token to support cancellation of the translation operation.</param>
    public async Task<List<SubtitleItem>> TranslateSubtitles(
        List<SubtitleItem> subtitles,
        TranslationRequest translationRequest,
        bool stripSubtitleFormatting,
        bool preserveLineBreaks,
        int contextBefore,
        int contextAfter,
        int translatedBefore,
        CancellationToken cancellationToken)
    {
        if (_progressService == null)
        {
            throw new TranslationException("Subtitle translator could not be initialized, progress service is null.");
        }

        var iteration = 0;
        var totalSubtitles = subtitles.Count;

        // Many fansub .ass files stack multiple Dialogue lines with identical
        // plaintext back-to-back: shadow/glow/border/main layers at the same
        // timestamp, and karaoke sweep-highlight effects that split a single
        // lyric line into a chain of sub-lines with staggered, contiguous
        // timestamps. Translate each plaintext line once and reuse the result
        // for later occurrences as long as the gap since the last occurrence
        // stays within DuplicateChainGapMs, so the chain collapses to one
        // translation call without merging genuinely repeated dialogue that
        // recurs far apart in different scenes. SRT/VTT files rarely repeat
        // lines back-to-back, so this is close to a no-op there.
        var translationCache = new Dictionary<string, (string Translation, int LastEndTime)>();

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
                        translationCache[sourceLine] = (string.Join(" ", subtitle.TranslatedLines), subtitle.EndTime);
                    }
                }

                iteration++;
                await EmitProgress(translationRequest, iteration, totalSubtitles);
                continue;
            }

            if (subtitle.ExcludeFromTranslation)
            {
                subtitle.TranslatedLines = stripSubtitleFormatting ? subtitle.PlaintextLines : subtitle.Lines;
                iteration++;
                await EmitProgress(translationRequest, iteration, totalSubtitles);
                continue;
            }

            var contextLinesBefore = BuildContext(subtitles, index, contextBefore, stripSubtitleFormatting, true);
            var contextLinesAfter = BuildContext(subtitles, index, contextAfter, stripSubtitleFormatting, false);
            var translatedLinesBefore = BuildTranslatedContext(subtitles, index, translatedBefore, stripSubtitleFormatting);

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

                if (translationCache.TryGetValue(subtitleLine, out var cached) &&
                    subtitle.StartTime - cached.LastEndTime <= DuplicateChainGapMs)
                {
                    translatedLines.Add(cached.Translation);
                    translationCache[subtitleLine] = (cached.Translation, subtitle.EndTime);
                    continue;
                }

                var result = await TranslateSubtitleLine(new TranslateAbleSubtitleLine
                {
                    SubtitleLine = subtitleLine,
                    SourceLanguage = translationRequest.SourceLanguage,
                    TargetLanguage = translationRequest.TargetLanguage,
                    ContextLinesBefore = contextLinesBefore.Count > 0 ? contextLinesBefore : null,
                    ContextLinesAfter = contextLinesAfter.Count > 0 ? contextLinesAfter : null,
                    TranslatedLinesBefore = translatedLinesBefore.Count > 0 ? translatedLinesBefore : null
                }, cancellationToken);
                translationCache[subtitleLine] = (result.Translation, subtitle.EndTime);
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

            if (!string.IsNullOrWhiteSpace(sourceText))
            {
                await _progressService!.EmitLine(
                    translationRequest,
                    subtitle.Position,
                    sourceText,
                    translatedText,
                    service,
                    pair,
                    subtitle.StartTime,
                    subtitle.EndTime);
            }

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
                    translateAbleSubtitle.TranslatedLinesBefore,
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
                        Pair = entry.Pair,
                        StartTime = subtitle.StartTime,
                        EndTime = subtitle.EndTime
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
    /// Whether two subtitles are the same logical line duplicated across Dialogue entries
    /// (fansub shadow/glow/border layers or karaoke sweep-highlight chains): identical
    /// plaintext with a gap no larger than <see cref="DuplicateChainGapMs"/>. Mirrors the
    /// identity used by the per-file translation cache in <see cref="TranslateSubtitles"/>.
    /// </summary>
    private static bool IsDuplicateChainNeighbor(SubtitleItem a, SubtitleItem b, bool stripSubtitleFormatting)
    {
        var textA = string.Join(" ", stripSubtitleFormatting ? a.PlaintextLines : a.Lines);
        var textB = string.Join(" ", stripSubtitleFormatting ? b.PlaintextLines : b.Lines);
        if (textA != textB)
        {
            return false;
        }

        var gap = Math.Max(a.StartTime, b.StartTime) - Math.Min(a.EndTime, b.EndTime);
        return gap <= DuplicateChainGapMs;
    }

    /// <summary>
    /// Builds a list of subtitle text strings as context around a given subtitle index,
    /// skipping duplicate-chain neighbors of the anchor subtitle (and of each other) so
    /// that a request for N lines of context returns N distinct logical lines rather than
    /// repeats of the same karaoke/shadow-layer duplicate.
    /// </summary>
    /// <param name="subtitles">The list of subtitle items.</param>
    /// <param name="startIndex">The index around which to build context.</param>
    /// <param name="count">The number of distinct subtitles to include before or after the index.</param>
    /// <param name="stripSubtitleFormatting">Whether to strip formatting from subtitles.</param>
    /// <param name="isBeforeContext">If true, builds context before the index; otherwise, builds after.</param>
    private static List<string> BuildContext(
        List<SubtitleItem> subtitles,
        int startIndex,
        int count,
        bool stripSubtitleFormatting,
        bool isBeforeContext)
    {
        if (count <= 0)
        {
            return [];
        }

        List<string> context = [];
        var step = isBeforeContext ? -1 : 1;
        var previous = subtitles[startIndex];

        for (var i = startIndex + step; i >= 0 && i < subtitles.Count && context.Count < count; i += step)
        {
            var candidate = subtitles[i];
            if (IsDuplicateChainNeighbor(candidate, previous, stripSubtitleFormatting))
            {
                previous = candidate;
                continue;
            }

            var line = string.Join(" ", stripSubtitleFormatting ? candidate.PlaintextLines : candidate.Lines);
            if (isBeforeContext)
            {
                context.Insert(0, line);
            }
            else
            {
                context.Add(line);
            }
            previous = candidate;
        }

        return context;
    }

    /// <summary>
    /// Builds the list of already-translated lines immediately preceding a subtitle index,
    /// in chronological order (oldest first), skipping duplicate-chain neighbors so each
    /// slot is a distinct prior line rather than a repeat of the same duplicated entry.
    /// Because translation is sequential and in order, every prior subtitle already has its
    /// <see cref="SubtitleItem.TranslatedLines"/> populated.
    /// </summary>
    /// <param name="subtitles">The list of subtitle items.</param>
    /// <param name="startIndex">The index of the line being translated.</param>
    /// <param name="count">How many distinct preceding translated lines to include.</param>
    /// <param name="stripSubtitleFormatting">Whether to strip formatting from subtitles.</param>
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
        var previous = subtitles[startIndex];
        var slotsVisited = 0;

        for (var i = startIndex - 1; i >= 0 && slotsVisited < count; i--)
        {
            var candidate = subtitles[i];
            if (IsDuplicateChainNeighbor(candidate, previous, stripSubtitleFormatting))
            {
                previous = candidate;
                continue;
            }

            slotsVisited++;
            var line = string.Join(" ", candidate.TranslatedLines);
            if (!string.IsNullOrWhiteSpace(line))
            {
                translated.Insert(0, line);
            }
            previous = candidate;
        }

        return translated;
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
