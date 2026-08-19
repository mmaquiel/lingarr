using System.Text;
using System.Text.RegularExpressions;
using Lingarr.Server.Interfaces.Services.Subtitle;
using Lingarr.Server.Models.FileSystem;

namespace Lingarr.Server.Services.Subtitle;

public class SsaParser : ISubtitleParser
{
    private const string SCRIPT_INFO_SECTION = "[Script Info]";
    private const string V4_PLUS_STYLES_SECTION = "[V4+ Styles]";
    private const string V4_STYLES_SECTION = "[V4 Styles]";
    private const string EVENTS_SECTION = "[Events]";
    private const string DIALOGUE_PREFIX = "Dialogue:";
    private const string WRAP_STYLE_PREFIX = "WrapStyle:";

    // Per-syllable karaoke typesetting effects position each syllable of a lyric line as its
    // own Dialogue entry - either sharing one outer (Style, Start, End) window per lyric phrase
    // (per-syllable timing embedded in inner \t() offsets), or staggered with each syllable's
    // own outer window chained back-to-back by Start time ("Effector"-style rigs: a "hi-light"
    // text layer plus "lead-in"/"lead-out" glow-echo layers, verified against a real file). A
    // group with at least this many distinct non-blank text fragments is treated as such an
    // effect and excluded from translation, since fragments carry no reliable word-boundary
    // signal and translating them in isolation produces nonsense.
    private const int KaraokeFragmentDistinctTextThreshold = 3;

    // Max gap (ms) between consecutive fragments' Start times for a staggered-timing run to be
    // treated as one continuous karaoke chain. Chosen from real inter-syllable/inter-word gaps
    // (observed ~130-540ms) with margin, while staying well under the gap between genuinely
    // separate dialogue lines in properly-timed subtitles. Keyed on Start-to-Start proximity
    // (not End proximity) since some layers (e.g. a "lead-out" glow tail) have long individual
    // durations but are still chained close together by when each syllable's highlight passes.
    private const int KaraokeStartGapThresholdMs = 700;

    public List<SubtitleItem> ParseStream(Stream ssaStream, Encoding encoding)
    {
        if (!ssaStream.CanRead || !ssaStream.CanSeek)
        {
            throw new ArgumentException("Subtitle must be seekable and readable");
        }

        // seek the beginning of the stream
        ssaStream.Position = 0;
        using var reader = new StreamReader(ssaStream, encoding, true);

        var items = new List<SubtitleItem>();
        var currentSection = string.Empty;
        var ssaFormat = new SsaFormat();
        Dictionary<string, int>? columnIndexes = null;

        string? line;
        while ((line = reader.ReadLine()) != null)
        {
            if (line.StartsWith("["))
            {
                currentSection = line;
            }

            switch (currentSection)
            {
                case SCRIPT_INFO_SECTION:
                    ssaFormat.ScriptInfo.Add(line);
                    if (line.StartsWith(WRAP_STYLE_PREFIX, StringComparison.OrdinalIgnoreCase))
                    {
                        var wrapStyleValue = line.Substring(WRAP_STYLE_PREFIX.Length).Trim();
                        if (int.TryParse(wrapStyleValue, out int wrapStyleInt))
                        {
                            ssaFormat.WrapStyle = (SsaWrapStyle)wrapStyleInt;
                        }
                    }
                    break;
                case V4_PLUS_STYLES_SECTION:
                case V4_STYLES_SECTION:
                    ssaFormat.Styles.Add(line);
                    break;
                case EVENTS_SECTION:
                    if (line == EVENTS_SECTION)
                    {
                        ssaFormat.EventsFormat.Add(line);
                    }
                    else if (line.StartsWith("Format:"))
                    {
                        ssaFormat.EventsFormat.Add(line);
                        var columns = line.Substring(7).Split(',')
                            .Select(c => c.Trim())
                            .ToList();
                        columnIndexes = new Dictionary<string, int>();
                        for (var index = 0; index < columns.Count; index++)
                        {
                            columnIndexes[columns[index]] = index;
                        }
                    }
                    else if (line.StartsWith(DIALOGUE_PREFIX) && columnIndexes != null)
                    {
                        var dialogue = ParseDialogueLine(line, columnIndexes, ssaFormat);
                        if (dialogue != null)
                        {
                            dialogue.SsaFormat = ssaFormat;
                            dialogue.Position = items.Count + 1;
                            items.Add(dialogue);
                        }
                    }
                    break;
            }
        }

        if (!items.Any())
        {
            throw new ArgumentException("No valid subtitles found in SSA format");
        }

        MarkKaraokeFragmentGroups(items);

        return items;
    }

    /// <summary>
    /// Finds maximal runs of consecutive same-style items that are either stacked at an
    /// identical (Start, End) or chained by Start-time proximity, and marks a run as karaoke
    /// syllable fragments - excluded from translation - when it contains at least
    /// <see cref="KaraokeFragmentDistinctTextThreshold"/> distinct non-blank text values.
    /// Each item is compared against its immediate predecessor (not a fixed run anchor) so a
    /// long staggered chain isn't cut short by cumulative drift from the first fragment.
    /// </summary>
    private static void MarkKaraokeFragmentGroups(List<SubtitleItem> items)
    {
        var groupStart = 0;
        for (var index = 1; index <= items.Count; index++)
        {
            var sameGroup = index < items.Count && IsSameGroup(items[index - 1], items[index]);
            if (sameGroup)
            {
                continue;
            }

            MarkGroupIfKaraokeFragments(items, groupStart, index);
            groupStart = index;
        }
    }

    private static bool IsSameGroup(SubtitleItem a, SubtitleItem b)
    {
        if (a.SsaDialogue?.Style != b.SsaDialogue?.Style)
        {
            return false;
        }

        return Math.Abs(b.StartTime - a.StartTime) <= KaraokeStartGapThresholdMs;
    }

    private static void MarkGroupIfKaraokeFragments(List<SubtitleItem> items, int start, int endExclusive)
    {
        var distinctTexts = new HashSet<string>();
        for (var index = start; index < endExclusive; index++)
        {
            var text = string.Join(" ", items[index].PlaintextLines).Trim();
            if (!string.IsNullOrEmpty(text))
            {
                distinctTexts.Add(text);
            }
        }

        if (distinctTexts.Count < KaraokeFragmentDistinctTextThreshold)
        {
            return;
        }

        for (var index = start; index < endExclusive; index++)
        {
            items[index].ExcludeFromTranslation = true;
        }
    }

    private static List<string> SplitTextByWrapStyle(string text, SsaWrapStyle wrapStyle)
    {
        return wrapStyle switch
        {
            // Smart and end-of-line wrapping only recognize \N as line breaks
            SsaWrapStyle.Smart or SsaWrapStyle.SmartWideLowerLine or SsaWrapStyle.EndOfLine =>
                text.Split(["\\N"], StringSplitOptions.None).ToList(),

            // No-wrap mode recognizes both \N and \n as line breaks
            SsaWrapStyle.None =>
                Regex.Split(text, @"\\N|\\n").ToList(),

            _ => [text]
        };
    }

    private SubtitleItem? ParseDialogueLine(string line, Dictionary<string, int> columnIndexes, SsaFormat ssaFormat)
    {
        // Older Aegisub outputs omit the Layer field, so try one column less as fallback.
        var textFieldStart = FindTextFieldStart(line, columnIndexes["Text"]);
        var layerOmitted = false;
        if (textFieldStart == -1 && columnIndexes["Text"] > 0)
        {
            textFieldStart = FindTextFieldStart(line, columnIndexes["Text"] - 1);
            layerOmitted = textFieldStart != -1;
        }

        if (textFieldStart == -1 || textFieldStart >= line.Length)
        {
            return null;
        }

        // Extract the parts before the Text field
        var dialoguePrefix = line.Substring(DIALOGUE_PREFIX.Length, textFieldStart - DIALOGUE_PREFIX.Length - 1);
        var dialogueParts = dialoguePrefix.Split(',');
        if (layerOmitted)
        {
            // Prepend a default Layer value so downstream column indexes line up
            dialogueParts = new[] { "0" }.Concat(dialogueParts).ToArray();
        }

        if (dialogueParts.Length < columnIndexes["Text"])
        {
            return null;
        }

        // Extract basic timing information
        var startIndex = columnIndexes["Start"];
        var endIndex = columnIndexes["End"];

        var startTime = ParseSsaTimecode(dialogueParts[startIndex].Trim());
        var endTime = ParseSsaTimecode(dialogueParts[endIndex].Trim());

        // Extract the text part directly without splitting
        var text = line.Substring(textFieldStart).Trim();

        if (startTime < 0 || endTime < 0 || string.IsNullOrEmpty(text))
        {
            return null;
        }

        var textLines = SplitTextByWrapStyle(text, ssaFormat.WrapStyle);
        var plaintextLines = textLines.Select(SubtitleFormatterService.RemoveMarkup).ToList();

        // Create SsaDialogue info
        var ssaDialogue = new SsaDialogue
        {
            Marked = dialogueParts[0].Trim(),
            Style = dialogueParts[columnIndexes["Style"]].Trim(),
            MarginL = dialogueParts[columnIndexes["MarginL"]].Trim(),
            MarginR = dialogueParts[columnIndexes["MarginR"]].Trim(),
            MarginV = dialogueParts[columnIndexes["MarginV"]].Trim(),
            Effect = dialogueParts[columnIndexes["Effect"]].Trim()
        };
        

        if (columnIndexes.ContainsKey("Name")) {
            ssaDialogue.Name = dialogueParts[columnIndexes["Name"]].Trim();
        }

        return new SubtitleItem
        {
            StartTime = startTime,
            EndTime = endTime,
            Lines = textLines,
            PlaintextLines = plaintextLines,
            SsaDialogue = ssaDialogue,
            SsaFormat = ssaFormat
        };
    }

    private static int FindTextFieldStart(string line, int textColumnIndex)
    {
        var commaCount = 0;
        for (var index = DIALOGUE_PREFIX.Length; index < line.Length; index++)
        {
            if (line[index] != ',') continue;
            commaCount++;
            if (commaCount == textColumnIndex) return index + 1;
        }
        return -1;
    }

    private static int ParseSsaTimecode(string timestamp)
    {
        if (TimeSpan.TryParse(timestamp, out var timeSpan))
        {
            return (int)timeSpan.TotalMilliseconds;
        }

        return -1;
    }
}