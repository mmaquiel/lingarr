using System;
using System.IO;
using System.Text;
using Lingarr.Server.Models.FileSystem;
using Lingarr.Server.Services.Subtitle;
using Xunit;

namespace Lingarr.Server.Tests.Services.Subtitle;

public class SsaParserTests
{
    private readonly SsaParser _parser = new();

    private static Stream ToStream(string content) =>
        new MemoryStream(Encoding.UTF8.GetBytes(content));

    private const string MinimalHeader = """
        [Script Info]
        Title: Test
        ScriptType: v4.00+

        [V4+ Styles]
        Format: Name, Fontname, Fontsize
        Style: Default,Arial,20

        [Events]
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
        """;

    // ===== Basic parsing =====

    [Fact]
    public void ParseStream_ParsesDialogueTimingTextAndDialogueFields()
    {
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.50,0:00:03.25,Default,Bob,0,0,0,,Hello world\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        var item = Assert.Single(items);
        Assert.Equal(1500, item.StartTime);
        Assert.Equal(3250, item.EndTime);
        Assert.Equal(["Hello world"], item.Lines);
        Assert.Equal("Hello world", item.PlaintextLines[0]);
        Assert.Equal("Bob", item.SsaDialogue?.Name);
        Assert.Equal("Default", item.SsaDialogue?.Style);
    }

    [Fact]
    public void ParseStream_MultipleDialogueLines_ReturnsAll()
    {
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,First\n" +
                  "Dialogue: 0,0:00:05.00,0:00:08.00,Default,,0,0,0,,Second\n" +
                  "Dialogue: 0,0:00:09.00,0:00:12.00,Default,,0,0,0,,Third\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(3, items.Count);
        Assert.Equal("First", items[0].PlaintextLines[0]);
        Assert.Equal("Second", items[1].PlaintextLines[0]);
        Assert.Equal("Third", items[2].PlaintextLines[0]);
    }

    [Fact]
    public void ParseStream_DialogueWithAssTags_StripsTagsFromPlaintext()
    {
        var ssa = MinimalHeader + "\n" +
                  @"Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,{\b}Bold{\b0} text" + "\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal("Bold text", Assert.Single(items).PlaintextLines[0]);
    }

    [Fact]
    public void ParseStream_TextContainingCommas_NotSplit()
    {
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hello, world, and more\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(["Hello, world, and more"], items[0].Lines);
    }

    // ===== Format / styles capture =====

    [Fact]
    public void ParseStream_CapturesV4PlusStylesSectionAndHeader()
    {
        var ssa = MinimalHeader + "\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hi\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        var styles = items[0].SsaFormat!.Styles;
        Assert.Contains("[V4+ Styles]", styles);
        Assert.Contains("Format: Name, Fontname, Fontsize", styles);
        Assert.Contains("Style: Default,Arial,20", styles);
    }

    [Fact]
    public void ParseStream_CapturesV4StylesSectionAndHeader()
    {
        var ssa = """
            [Script Info]
            Title: Legacy

            [V4 Styles]
            Format: Name, Fontname
            Style: Default,Arial

            [Events]
            Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: Marked=0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hi
            """;

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        var styles = items[0].SsaFormat!.Styles;
        Assert.Contains("[V4 Styles]", styles);
        Assert.Contains("Style: Default,Arial", styles);
    }

    [Fact]
    public void ParseStream_CapturesEventsSectionHeader()
    {
        var ssa = MinimalHeader + "\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hi\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Contains("[Events]", items[0].SsaFormat!.EventsFormat);
        Assert.Contains(items[0].SsaFormat!.EventsFormat, l => l.StartsWith("Format:"));
    }

    // ===== Wrap style =====

    [Fact]
    public void ParseStream_ParsesWrapStyleFromScriptInfo()
    {
        var ssa = """
            [Script Info]
            Title: Test
            WrapStyle: 1

            [V4+ Styles]
            Format: Name
            Style: Default

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Line one\\NLine two
            """;

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(SsaWrapStyle.EndOfLine, items[0].SsaFormat!.WrapStyle);
    }

    [Theory]
    [InlineData(0)] // Smart
    [InlineData(1)] // EndOfLine
    [InlineData(3)] // SmartWideLowerLine
    public void ParseStream_NonNoneWrapStyles_SplitOnBackslashN_Only(int wrapStyleValue)
    {
        var ssa = $$"""
            [Script Info]
            WrapStyle: {{wrapStyleValue}}

            [V4+ Styles]
            Format: Name
            Style: Default

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,A\Nb\nc
            """;

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(["A", "b\\nc"], items[0].Lines);
    }

    [Fact]
    public void ParseStream_NoneWrapStyle_SplitsOnBothBackslashNAndBackslashLowerN()
    {
        var ssa = """
            [Script Info]
            WrapStyle: 2

            [V4+ Styles]
            Format: Name
            Style: Default

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,A\Nb\nc
            """;

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(["A", "b", "c"], items[0].Lines);
    }

    // ===== SVG vector drawing lines =====
    // Pure vector lines are kept in the parsed output with empty PlaintextLines:
    // the downstream translation guard skips empty plaintext while the original
    // Lines (carrying the vector path the renderer needs) survive to the writer.

    [Fact]
    public void ParseStream_BareVectorDrawingLine_KeepsEntryWithEmptyPlaintext()
    {
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,m 0 0 l 0 -403 l 716 -403 l 716 0\n" +
                  "Dialogue: 0,0:00:05.00,0:00:08.00,Default,,0,0,0,,Real dialogue text\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(2, items.Count);
        Assert.Equal(string.Empty, items[0].PlaintextLines[0]);
        Assert.Equal("Real dialogue text", items[1].PlaintextLines[0]);
    }

    [Fact]
    public void ParseStream_DrawingModeVectorLine_KeepsEntryWithEmptyPlaintext()
    {
        var ssa = MinimalHeader + "\n" +
                  @"Dialogue: 6,0:00:00.00,0:00:02.00,Signs,,0,0,0,,{\p1}m 0 0 l 716 0 l 716 403 l 0 403{\p0}" + "\n" +
                  "Dialogue: 0,0:00:05.00,0:00:08.00,Default,,0,0,0,,Actual subtitle\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(2, items.Count);
        Assert.Equal(string.Empty, items[0].PlaintextLines[0]);
        Assert.Equal("Actual subtitle", items[1].PlaintextLines[0]);
    }

    [Fact]
    public void ParseStream_MixedVectorAndText_KeepsText()
    {
        var ssa = MinimalHeader + "\n" +
                  @"Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,{\p1}m 0 0{\p0} Meeting at 9 AM" + "\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal("Meeting at 9 AM", Assert.Single(items).PlaintextLines[0]);
    }

    [Fact]
    public void ParseStream_AllLinesPureVector_KeepsEntryWithEmptyPlaintext()
    {
        var ssa = MinimalHeader + "\n" +
                  @"Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,m 0 0 l 10 10\Nm 20 20 l 30 30" + "\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        var item = Assert.Single(items);
        Assert.Equal(2, item.PlaintextLines.Count);
        Assert.All(item.PlaintextLines, p => Assert.Equal(string.Empty, p));
    }

    // ===== Karaoke syllable-fragment detection =====
    // Some fansub karaoke effects (e.g. [Anitsu]'s Frieren S01E01 OP-E style) position each
    // syllable of a lyric line as its own Dialogue entry - two duplicate layers (fill + outline)
    // per syllable, all sharing the exact same (Style, Start, End), with the per-syllable sweep
    // timing embedded in \t() tags rather than in the outer timestamps. Translating each of
    // these fragments in isolation produces nonsense ("sto" -> "historia", "ry" -> "ria" instead
    // of "story" -> "historia"), and there's no reliable way to reconstruct correct word
    // boundaries from the file alone (verified: neither \pos gaps nor \t() sweep-timing gaps
    // separate word-boundary transitions from mid-word ones - both have exact collisions).
    //
    // Instead, a (Style, Start, End) group containing 3+ *distinct* non-blank text fragments is
    // marked ExcludeFromTranslation: that pattern is specific to per-syllable karaoke (many
    // different short fragments sharing one timestamp) and doesn't occur for ordinary duplicate
    // layers (fill/outline/shadow/glow), which all repeat the *same* single text and are left
    // translatable as before.

    [Fact]
    public void ParseStream_KaraokeSyllableFragmentsSharingSameTiming_AllMarkedExcludedFromTranslation()
    {
        // The same 24 raw Dialogue lines verified against the real file (tmp/frieren_s01e01_en.ass:69-92).
        var ssa = """
            [Script Info]
            Title: Test
            ScriptType: v4.00+

            [V4+ Styles]
            Format: Name, Fontname, Fontsize
            Style: Default,Arial,20

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(638.3203125, 1023.5)\bord0\blur0.75\fad(100, 100)}
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(638.3203125, 1023.5)\bord2.5\blur2\fad(100, 100)}
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(666.3359375, 1023.5)\bord0\blur0.75\fad(100, 100)\t(365, 365, \1c&HF1C472&)\t(365, 1120, \1c&HFFFFFF&)}It's
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(666.3359375, 1023.5)\bord2.5\blur2\fad(100, 100)\t(365, 365, \1c&HF1C472&)\t(365, 1120, \1c&HFFFFFF&)}It's
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(718.6875, 1023.5)\bord0\blur0.75\fad(100, 100)\t(485, 485, \1c&HF1C472&)\t(485, 1240, \1c&HFFFFFF&)}a
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(718.6875, 1023.5)\bord2.5\blur2\fad(100, 100)\t(485, 485, \1c&HF1C472&)\t(485, 1240, \1c&HFFFFFF&)}a
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(771.8203125, 1023.5)\bord0\blur0.75\fad(100, 100)\t(645, 645, \1c&HF1C472&)\t(645, 1400, \1c&HFFFFFF&)}sto
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(771.8203125, 1023.5)\bord2.5\blur2\fad(100, 100)\t(645, 645, \1c&HF1C472&)\t(645, 1400, \1c&HFFFFFF&)}sto
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(822.3359375, 1023.5)\bord0\blur0.75\fad(100, 100)\t(915, 915, \1c&HF1C472&)\t(915, 1670, \1c&HFFFFFF&)}ry
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(822.3359375, 1023.5)\bord2.5\blur2\fad(100, 100)\t(915, 915, \1c&HF1C472&)\t(915, 1670, \1c&HFFFFFF&)}ry
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(910.0078125, 1023.5)\bord0\blur0.75\fad(100, 100)\t(1065, 1065, \1c&HF1C472&)\t(1065, 1820, \1c&HFFFFFF&)}that's
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(910.0078125, 1023.5)\bord2.5\blur2\fad(100, 100)\t(1065, 1065, \1c&HF1C472&)\t(1065, 1820, \1c&HFFFFFF&)}that's
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1013.140625, 1023.5)\bord0\blur0.75\fad(100, 100)\t(1225, 1225, \1c&HF1C472&)\t(1225, 1980, \1c&HFFFFFF&)}like
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1013.140625, 1023.5)\bord2.5\blur2\fad(100, 100)\t(1225, 1225, \1c&HF1C472&)\t(1225, 1980, \1c&HFFFFFF&)}like
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1074.65625, 1023.5)\bord0\blur0.75\fad(100, 100)\t(1495, 1495, \1c&HF1C472&)\t(1495, 2250, \1c&HFFFFFF&)}a
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1074.65625, 1023.5)\bord2.5\blur2\fad(100, 100)\t(1495, 1495, \1c&HF1C472&)\t(1495, 2250, \1c&HFFFFFF&)}a
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1125.4296875, 1023.5)\bord0\blur0.75\fad(100, 100)\t(1735, 1735, \1c&HF1C472&)\t(1735, 2490, \1c&HFFFFFF&)}fai
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1125.4296875, 1023.5)\bord2.5\blur2\fad(100, 100)\t(1735, 1735, \1c&HF1C472&)\t(1735, 2490, \1c&HFFFFFF&)}fai
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1173.5859375, 1023.5)\bord0\blur0.75\fad(100, 100)\t(2085, 2085, \1c&HF1C472&)\t(2085, 2840, \1c&HFFFFFF&)}ry
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1173.5859375, 1023.5)\bord2.5\blur2\fad(100, 100)\t(2085, 2085, \1c&HF1C472&)\t(2085, 2840, \1c&HFFFFFF&)}ry
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1244.7734375, 1023.5)\bord0\blur0.75\fad(100, 100)\t(2295, 2295, \1c&HF1C472&)\t(2295, 3050, \1c&HFFFFFF&)}tale
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1244.7734375, 1023.5)\bord2.5\blur2\fad(100, 100)\t(2295, 2295, \1c&HF1C472&)\t(2295, 3050, \1c&HFFFFFF&)}tale
            Dialogue: 6,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1281.6796875, 1023.5)\bord0\blur0.75\fad(100, 100)}
            Dialogue: 5,0:00:00.54,0:00:03.15,OP-E,,0,0,0,fx,{\an5\pos(1281.6796875, 1023.5)\bord2.5\blur2\fad(100, 100)}
            """;

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(24, items.Count);
        Assert.All(items, i => Assert.True(i.ExcludeFromTranslation));
        Assert.Equal(["It's"], items[2].PlaintextLines);
        Assert.Equal(["sto"], items[6].PlaintextLines);
        Assert.Equal(["ry"], items[8].PlaintextLines);
    }

    [Fact]
    public void ParseStream_StackedDuplicateLayers_NotMarkedExcludedFromTranslation()
    {
        // Ordinary fansub shadow/glow/border duplicate layers: same (Style, Start, End) as each
        // other, but only ONE distinct text value - not a karaoke syllable split.
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.00,0:00:04.00,Default,,0,0,0,,Hello\n" +
                  "Dialogue: 1,0:00:01.00,0:00:04.00,Default,,0,0,0,,Hello\n" +
                  "Dialogue: 2,0:00:01.00,0:00:04.00,Default,,0,0,0,,Hello\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(3, items.Count);
        Assert.All(items, i => Assert.False(i.ExcludeFromTranslation));
    }

    [Fact]
    public void ParseStream_TwoDistinctFragmentsSharingSameTiming_BelowThreshold_NotMarkedExcludedFromTranslation()
    {
        // Below the 3-distinct-fragment threshold: e.g. overlapping dual-speaker dialogue that
        // happens to share a timestamp and style - must not be mistaken for karaoke.
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Run!\n" +
                  "Dialogue: 1,0:00:01.00,0:00:02.00,Default,,0,0,0,,Watch out!\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(2, items.Count);
        Assert.All(items, i => Assert.False(i.ExcludeFromTranslation));
    }

    // ===== Staggered per-syllable karaoke (distinct outer timestamp per syllable) =====
    // Some "Effector"-style karaoke rigs (verified against a real file: The Apothecary Diaries
    // S02E01 ED, style ED1-R) give each syllable its own outer (Start, End) window instead of
    // sharing one per lyric phrase - the per-syllable "hi-light" text layer, plus "lead-in"/
    // "lead-out" glow-echo layers of the same letter, are chained back-to-back by Start time
    // rather than by identical timestamps. The exact-match grouping above never catches this:
    // every fragment forms its own group of one and is translated in isolation.

    [Fact]
    public void ParseStream_StaggeredPerSyllableKaraoke_AllMarkedExcludedFromTranslation()
    {
        // Real syllable timestamps and text from the reference file (ED1-R, "hi-light" layer):
        // na/ze/ki/mi, chained with sub-second gaps between consecutive Start times.
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 10,0:22:16.29,0:22:16.46,ED1-R,hi-light,0,0,0,Effector [fx],{\\an5\\pos(513.45,55)}na\n" +
                  "Dialogue: 10,0:22:16.46,0:22:16.63,ED1-R,hi-light,0,0,0,Effector [fx],{\\an5\\pos(562.35,55)}ze\n" +
                  "Dialogue: 10,0:22:16.63,0:22:16.96,ED1-R,hi-light,0,0,0,Effector [fx],{\\an5\\pos(625.13,55)}ki\n" +
                  "Dialogue: 10,0:22:16.96,0:22:17.13,ED1-R,hi-light,0,0,0,Effector [fx],{\\an5\\pos(686.91,55)}mi\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(4, items.Count);
        Assert.All(items, i => Assert.True(i.ExcludeFromTranslation));
    }

    [Fact]
    public void ParseStream_StaggeredKaraokeWithLongTailLeadOutLayer_StillGroupedByStartProximity()
    {
        // Modeled on the reference file's "lead-out" glow-echo layer: each fragment's own
        // duration is long (a multi-second fade tail via inner \t() timing), but consecutive
        // fragments' Start times are still closely spaced, matching the syllable cadence.
        // Grouping must key off Start proximity, not End proximity, or these long individual
        // durations would break the chain and let each single-letter echo through untranslated.
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 7,0:22:16.46,0:22:21.51,ED1-R,lead-out,0,0,0,Effector [fx],{\\an5\\move(501,55,501,25,4840,5040)}n\n" +
                  "Dialogue: 7,0:22:16.63,0:22:21.68,ED1-R,lead-out,0,0,0,Effector [fx],{\\an5\\move(562,55,562,25,4840,5040)}z\n" +
                  "Dialogue: 7,0:22:16.96,0:22:22.01,ED1-R,lead-out,0,0,0,Effector [fx],{\\an5\\move(625,55,625,25,4840,5040)}k\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(3, items.Count);
        Assert.All(items, i => Assert.True(i.ExcludeFromTranslation));
    }

    [Fact]
    public void ParseStream_SameStyleDialogueLinesWithGapsAboveThreshold_NotMarkedExcludedFromTranslation()
    {
        // Regression guard: genuinely separate consecutive dialogue lines (same style, 3+
        // distinct texts) spaced more than the karaoke gap threshold apart must stay
        // translatable - the broadened Start-proximity grouping must not sweep these in.
        var ssa = MinimalHeader + "\n" +
                  "Dialogue: 0,0:00:01.00,0:00:01.80,Default,,0,0,0,,Run!\n" +
                  "Dialogue: 0,0:00:02.50,0:00:03.30,Default,,0,0,0,,Watch out!\n" +
                  "Dialogue: 0,0:00:04.00,0:00:04.80,Default,,0,0,0,,Behind you!\n";

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal(3, items.Count);
        Assert.All(items, i => Assert.False(i.ExcludeFromTranslation));
    }

    // ===== Layer-omitted fallback (older Aegisub output) =====

    [Fact]
    public void ParseStream_LayerOmittedDialogue_Parses()
    {
        // Older Aegisub/FFmpeg outputs write Dialogue lines without the Layer
        // column. Parser must treat "Text at column N-1" as a fallback so these
        // files don't error with "No valid subtitles".
        var ssa = """
            [Script Info]
            Title: Test

            [V4+ Styles]
            Format: Name, Fontname, Fontsize
            Style: Default,Arial,20

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0:00:01.00,0:00:04.00,Default,,0,0,0,,Hello from legacy Aegisub
            """;

        var items = _parser.ParseStream(ToStream(ssa), Encoding.UTF8);

        Assert.Equal("Hello from legacy Aegisub", Assert.Single(items).PlaintextLines[0]);
    }

    // ===== Error handling =====

    [Fact]
    public void ParseStream_NoDialogueLines_Throws()
    {
        var ex = Assert.Throws<ArgumentException>(() =>
            _parser.ParseStream(ToStream(MinimalHeader + "\n"), Encoding.UTF8));
        Assert.Contains("No valid subtitles", ex.Message);
    }

    [Fact]
    public void ParseStream_NonSeekableStream_Throws()
    {
        var nonSeekable = new NonSeekableStream(Encoding.UTF8.GetBytes(MinimalHeader));
        var ex = Assert.Throws<ArgumentException>(() =>
            _parser.ParseStream(nonSeekable, Encoding.UTF8));
        Assert.Contains("seekable", ex.Message);
    }

    private sealed class NonSeekableStream(byte[] data) : MemoryStream(data)
    {
        public override bool CanSeek => false;
    }
}
