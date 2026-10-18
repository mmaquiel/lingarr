use lingarr_core::error::LingarrError;
use lingarr_subtitles::*;

const HEADER: &str = "[Script Info]\nTitle: Test\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";

macro_rules! original {
    ($name:literal) => {
        parse_ssa(include_str!(concat!("fixtures/", $name, ".ass"))).unwrap()
    };
}

// 05 §9.3: original SsaParserTests basic fields, multiple dialogues, markup, commas.
#[test]
fn original_basic_parsing() {
    let d = original!("ParsesDialogueTimingTextAndDialogueFields");
    assert_eq!(d.items.len(), 1);
    let i = &d.items[0];
    assert_eq!((i.start_ms, i.end_ms), (1500, 3250));
    assert_eq!(i.lines, ["Hello world"]);
    assert_eq!(i.plaintext_lines, ["Hello world"]);
    let meta = i.ssa_dialogue.as_ref().unwrap();
    assert_eq!(meta.name, "Bob");
    assert_eq!(meta.style, "Default");
    let d = original!("MultipleDialogueLines_ReturnsAll");
    assert_eq!(
        d.items
            .iter()
            .map(|i| i.plaintext_lines[0].as_str())
            .collect::<Vec<_>>(),
        ["First", "Second", "Third"]
    );
    assert_eq!(
        d.items.iter().map(|i| i.position).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let d = original!("DialogueWithAssTags_StripsTagsFromPlaintext");
    assert_eq!(d.items[0].plaintext_lines, ["Bold text"]);
    let d = original!("TextContainingCommas_NotSplit");
    assert_eq!(d.items[0].lines, ["Hello, world, and more"]);
}

// 05 §9.3: all original header-capture cases, including legacy V4 and WrapStyle.
#[test]
fn original_header_capture() {
    let d = original!("CapturesV4PlusStylesSectionAndHeader");
    let f = d.ssa_format.unwrap();
    for line in [
        "[V4+ Styles]",
        "Format: Name, Fontname, Fontsize",
        "Style: Default,Arial,20",
    ] {
        assert!(f.styles.contains(&line.to_owned()));
    }
    let d = original!("CapturesV4StylesSectionAndHeader");
    let f = d.ssa_format.unwrap();
    assert!(f.styles.contains(&"[V4 Styles]".into()));
    assert!(f.styles.contains(&"Style: Default,Arial".into()));
    assert_eq!(d.items[0].ssa_dialogue.as_ref().unwrap().marked, "Marked=0");
    let d = original!("CapturesEventsSectionHeader");
    let f = d.ssa_format.unwrap();
    assert!(f.events_format.contains(&"[Events]".into()));
    assert!(f.events_format.iter().any(|l| l.starts_with("Format:")));
    let d = original!("ParsesWrapStyleFromScriptInfo");
    assert_eq!(d.ssa_format.unwrap().wrap_style, SsaWrapStyle::EndOfLine);
}

// 05 §9.3: original parameterized wrap tests, with exactly A\Nb\nc as input.
#[test]
fn original_wrap_styles() {
    for wrap in [0, 1, 3] {
        let input = format!(
            "[Script Info]\nWrapStyle: {wrap}\n\n[V4+ Styles]\nFormat: Name\nStyle: Default\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,A\\Nb\\nc"
        );
        let d = parse_ssa(&input).unwrap();
        assert_eq!(d.items[0].lines, ["A", r"b\nc"]);
    }
    let d = original!("NoneWrapStyle_SplitsOnBothBackslashNAndBackslashLowerN");
    assert_eq!(d.items[0].lines, ["A", "b", "c"]);
}

// 05 §9.3: every original vector case keeps raw animation but cleans plaintext.
#[test]
fn original_vector_cases() {
    let d = original!("BareVectorDrawingLine_KeepsEntryWithEmptyPlaintext");
    assert_eq!(d.items.len(), 2);
    assert_eq!(d.items[0].plaintext_lines, [""]);
    assert_eq!(d.items[1].plaintext_lines, ["Real dialogue text"]);
    let d = original!("DrawingModeVectorLine_KeepsEntryWithEmptyPlaintext");
    assert_eq!(d.items.len(), 2);
    assert_eq!(d.items[0].plaintext_lines, [""]);
    assert_eq!(d.items[1].plaintext_lines, ["Actual subtitle"]);
    let d = original!("MixedVectorAndText_KeepsText");
    assert_eq!(d.items.len(), 1);
    assert_eq!(d.items[0].plaintext_lines, ["Meeting at 9 AM"]);
    let d = original!("AllLinesPureVector_KeepsEntryWithEmptyPlaintext");
    assert_eq!(d.items.len(), 1);
    assert_eq!(d.items[0].plaintext_lines, ["", ""]);
}

// 05 §9.3: original 24-line real karaoke fixture (unchanged raw input).
#[test]
fn original_stacked_karaoke() {
    let d = original!("KaraokeSyllableFragmentsSharingSameTiming_AllMarkedExcludedFromTranslation");
    assert_eq!(d.items.len(), 24);
    assert!(d.items.iter().all(|i| i.exclude_from_translation));
    assert_eq!(d.items[2].plaintext_lines, ["It's"]);
    assert_eq!(d.items[6].plaintext_lines, ["sto"]);
    assert_eq!(d.items[8].plaintext_lines, ["ry"]);
}

// 05 §9.3: original duplicate, dual-speaker, staggered, long-tail and gap cases.
#[test]
fn original_karaoke_group_variants() {
    let cases = [
        (
            original!("StackedDuplicateLayers_NotMarkedExcludedFromTranslation"),
            3,
            false,
        ),
        (
            original!(
                "TwoDistinctFragmentsSharingSameTiming_BelowThreshold_NotMarkedExcludedFromTranslation"
            ),
            2,
            false,
        ),
        (
            original!("StaggeredPerSyllableKaraoke_AllMarkedExcludedFromTranslation"),
            4,
            true,
        ),
        (
            original!("StaggeredKaraokeWithLongTailLeadOutLayer_StillGroupedByStartProximity"),
            3,
            true,
        ),
        (
            original!(
                "SameStyleDialogueLinesWithGapsAboveThreshold_NotMarkedExcludedFromTranslation"
            ),
            3,
            false,
        ),
    ];
    for (d, count, excluded) in cases {
        assert_eq!(d.items.len(), count);
        assert!(
            d.items
                .iter()
                .all(|i| i.exclude_from_translation == excluded)
        );
    }
}

// 05 §9.3: legacy omitted Layer and no-dialogue original cases.
#[test]
fn original_legacy_and_error_cases() {
    let d = original!("LayerOmittedDialogue_Parses");
    assert_eq!(d.items.len(), 1);
    assert_eq!(d.items[0].plaintext_lines, ["Hello from legacy Aegisub"]);
    assert_eq!(d.items[0].ssa_dialogue.as_ref().unwrap().marked, "0");
    let error = parse_ssa(&format!("{HEADER}\n")).unwrap_err();
    assert!(matches!(error, LingarrError::InvalidInput(_)));
    assert!(
        error
            .to_string()
            .contains("No valid subtitles found in SSA format")
    );
}

// 05 §9.3: inclusive 700 ms, predecessor (not anchor), style and distinct text.
#[test]
fn karaoke_boundaries() {
    for (gap, styles, texts, expected) in [
        (700, ["A", "A", "A"], ["one", "two", "three"], true),
        (701, ["A", "A", "A"], ["one", "two", "three"], false),
        (700, ["A", "B", "A"], ["one", "two", "three"], false),
        (700, ["A", "A", "A"], ["one", "two", "one"], false),
        (700, ["A", "A", "A"], ["one", "two", r"{\b1}"], false),
    ] {
        let mut input = HEADER.to_owned();
        for index in 0..3 {
            let ms = index * gap;
            input.push_str(&format!(
                "Dialogue: 0,0:00:{:02}.{:03},0:00:05.00,{},,0,0,0,,{}\n",
                ms / 1000,
                ms % 1000,
                styles[index],
                texts[index]
            ));
        }
        let d = parse_ssa(&input).unwrap();
        assert_eq!(d.items.len(), 3);
        assert!(
            d.items
                .iter()
                .all(|i| i.exclude_from_translation == expected)
        );
    }
    // Start times can descend: the grouping rule takes the absolute gap.
    let input = format!(
        "{HEADER}Dialogue: 0,0:00:01.40,0:00:03.00,A,,0,0,0,,a\nDialogue: 0,0:00:00.70,0:00:03.00,A,,0,0,0,,b\nDialogue: 0,0:00:00.00,0:00:03.00,A,,0,0,0,,c"
    );
    assert!(
        parse_ssa(&input)
            .unwrap()
            .items
            .iter()
            .all(|i| i.exclude_from_translation)
    );
}

// 05 §9.3: arbitrary column order, absent Name, decimal fractions, invalid lines.
#[test]
fn column_maps_and_malformed_dialogues() {
    let input = "[Script Info]\nWrapStyle: 42\n[Events]\nFormat: Layer, Style, End, Start, MarginR, MarginV, MarginL, Effect, Text\nDialogue: 7,Alt,1:02:03.1234,0:00:00.5,0020,0030,0010,fx,A\\Nb\\nc,comma\nDialogue: 0,Alt,0:60:00.00,0:00:00.00,0,0,0,,bad\nDialogue: 0,Alt,0:00:02.00,invalid,0,0,0,,bad\nDialogue: 0,Alt,0:00:02.00,0:00:01.00,0,0,0,,\nDialogue: too,short\n";
    let d = parse_ssa(input).unwrap();
    assert_eq!(d.items.len(), 1);
    let item = &d.items[0];
    assert_eq!((item.start_ms, item.end_ms), (500, 3_723_123));
    assert_eq!(item.lines, [r"A\Nb\nc,comma"]);
    assert_eq!(
        item.ssa_dialogue.as_ref().unwrap(),
        &SsaDialogue {
            marked: "7".into(),
            style: "Alt".into(),
            name: "NTP".into(),
            margin_l: "0010".into(),
            margin_r: "0020".into(),
            margin_v: "0030".into(),
            effect: "fx".into(),
        }
    );
    for input in [
        "",
        "[Events]\nDialogue: wrong",
        "[Events]\nFormat: Start, End\nDialogue: wrong",
    ] {
        assert!(parse_ssa(input).is_err());
    }
}

fn item(start_ms: i64, end_ms: i64, raw: &str, translation: &str) -> SubtitleItem {
    SubtitleItem {
        start_ms,
        end_ms,
        lines: vec![raw.into()],
        plaintext_lines: vec![raw.into()],
        translated_lines: vec![translation.into()],
        ..Default::default()
    }
}

// 05 §9.5: all five original SsaWriterTests with the same fields and expectations.
#[test]
fn original_writer_cases() {
    let mut d = SubtitleDocument {
        items: vec![item(1000, 4000, "Hello", "مرحبا")],
        ssa_format: Some(SsaFormat {
            script_info: vec!["[Script Info]".into(), "Title: Test".into()],
            ..Default::default()
        }),
    };
    let output = render_ssa(&d, true);
    assert!(output.contains("[V4+ Styles]"));
    assert!(output.contains("Style: Default,"));
    d.items = vec![item(0, 2000, "Hi", "مرحبا")];
    let f = d.ssa_format.as_mut().unwrap();
    f.script_info = vec!["[Script Info]".into()];
    f.styles = vec![
        "[V4+ Styles]".into(),
        "Style: MyCustom,Arial,20,&H00FFFFFF".into(),
    ];
    assert!(render_ssa(&d, false).contains("Style: MyCustom,Arial,20,&H00FFFFFF"));

    d.items = vec![item(0, 1000, r"{\p1}m 0 0 l 10 10{\p0}", "")];
    d.items[0].plaintext_lines = vec!["".into()];
    d.ssa_format.as_mut().unwrap().styles.clear();
    assert!(render_ssa(&d, false).contains(r"{\p1}m 0 0 l 10 10{\p0}"));

    d.items = vec![item(0, 1000, "Hi", "مرحبا")];
    let f = d.ssa_format.as_mut().unwrap();
    f.script_info = vec!["[Script Info]".into(), "PlayResY: 720".into()];
    let source_default = "Style: Default,Open Sans,55,&H00EEEEEE,&H00FFFFFF,&H002A2A2A,&HB4000000,-1,0,0,0,100,100,0,0,1,3.25,0,2,90,90,30,1";
    f.styles = vec![
        "[V4+ Styles]".into(),
        source_default.into(),
        "Style: Alt,Open Sans,40,&H00FFFFFF".into(),
    ];
    let output = render_ssa(&d, true);
    assert!(output.contains(source_default));
    assert!(!output.contains("Roboto Medium"));
    d.ssa_format.as_mut().unwrap().styles = vec![
        "[V4+ Styles]".into(),
        "Style: Alt,Arial,30,&H00FFFFFF".into(),
    ];
    assert!(render_ssa(&d, true).contains("Style: Default,Roboto Medium,48,"));
}

// 05 §9.5: exact defaults, truncation (not rounding), canonical join, no mutation.
#[test]
fn writer_defaults_strip_and_centiseconds() {
    let mut d = SubtitleDocument {
        items: vec![item(1999, 3_723_987, "raw", "hola")],
        ..Default::default()
    };
    d.items[0].translated_lines.push("mundo".into());
    let output = render_ssa(&d, false);
    assert!(output.starts_with("[Script Info]\nTitle: Generated by Lingarr\nScriptType: v4.00+\nWrapStyle: 0\nScaledBorderAndShadow: yes\nYCbCr Matrix: None\n"));
    assert!(output.ends_with(
        "Dialogue: Marked=0,0:00:01.99,1:02:03.98,Default,NTP,0000,0000,0000,!Effect,hola\\Nmundo\n"
    ));
    d.items[0].ssa_dialogue = Some(SsaDialogue {
        style: "Alt".into(),
        effect: "fx".into(),
        ..Default::default()
    });
    let original = d.clone();
    let output = render_ssa(&d, true);
    assert!(output.contains("Style: Default,Roboto Medium,19,"));
    assert!(output.ends_with(
        "Dialogue: Marked=0,0:00:01.99,1:02:03.98,Default,NTP,0000,0000,0000,,hola\\Nmundo\n"
    ));
    assert_eq!(d, original);
    assert!(render_ssa(&SubtitleDocument::default(), true).is_empty());
    for (resolution, size) in [
        ("1080", 72),
        ("100", 16),
        ("0", 19),
        ("-1", 19),
        ("invalid", 19),
    ] {
        d.ssa_format = Some(SsaFormat {
            script_info: vec![format!("PlayResY: {resolution}")],
            ..Default::default()
        });
        assert!(render_ssa(&d, true).contains(&format!("Roboto Medium,{size},")));
    }
}

// 05 §9.3–5: round trip retains meaningful header lines, dialogue meta and text;
// title/events canonicalization is explicitly required by the writer spec.
#[test]
fn ssa_round_trip() {
    let input = "[Script Info]\nTitle: Source\nScriptType: v4.00+\nPlayResY: 720\nWrapStyle: 2\n; comment\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 3,0:00:01.50,0:00:03.25,Default,Bob,0010,0020,0030,fx,{\\b1}Hello\\Nworld, again\n";
    let d = parse_ssa(input).unwrap();
    let rendered = render_ssa(&d, false);
    let round = parse_ssa(&rendered).unwrap();
    assert_eq!(d.items, round.items);
    let a = d.ssa_format.unwrap();
    let b = round.ssa_format.unwrap();
    assert_eq!(a.styles, b.styles);
    assert_eq!(a.wrap_style, b.wrap_style);
    assert_eq!(
        a.script_info
            .iter()
            .filter(|l| !l.starts_with("Title:"))
            .collect::<Vec<_>>(),
        b.script_info
            .iter()
            .filter(|l| !l.starts_with("Title:"))
            .collect::<Vec<_>>()
    );
    assert_eq!(rendered.matches("Title:").count(), 1);
    assert!(rendered.contains("Title: Generated by Lingarr"));
    assert!(
        b.events_format
            .iter()
            .any(|l| l.starts_with("Format: Marked,"))
    );
}
