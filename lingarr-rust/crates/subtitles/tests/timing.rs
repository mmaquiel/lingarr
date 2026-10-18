use lingarr_subtitles::*;

fn cue(start_ms: i64, end_ms: i64, text: &str) -> SubtitleItem {
    SubtitleItem {
        start_ms,
        end_ms,
        lines: vec![text.into()],
        ..Default::default()
    }
}

fn times(items: &[SubtitleItem]) -> Vec<(i64, i64)> {
    items.iter().map(|i| (i.start_ms, i.end_ms)).collect()
}

// 05 §10.1: interior borrowing, computed by hand. Need=800; prev gives 400,
// next gives 400. The first's final extension is capped by the shifted current.
#[test]
fn interior_borrows_from_both_neighbors() {
    let mut items = vec![
        cue(0, 4000, "prev"),
        cue(4020, 4720, "cur"),
        cue(4700, 8000, "next"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(times(&items), [(0, 3600), (3620, 5080), (5100, 8000)]);
}

// 05 §10.1: no slack -> trim; odd need=1001 -> previous gets floor(1001/2).
#[test]
fn constrained_and_odd_interior_cases() {
    let mut items = vec![
        cue(0, 1500, "prev"),
        cue(1520, 2020, "cur"),
        cue(2000, 3500, "next"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(times(&items), [(0, 1500), (1520, 1980), (2000, 3500)]);
    let mut items = vec![
        cue(0, 3500, "prev"),
        cue(3520, 4019, "cur"),
        cue(4000, 8000, "next"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(times(&items), [(0, 3000), (3020, 4481), (4501, 8000)]);
}

// 05 §10.1: borrow limited slack from one side, use raw (not translated) words.
#[test]
fn limited_slack_and_word_count() {
    let mut items = vec![
        cue(0, 1600, "prev"),
        cue(1620, 2120, "cur"),
        cue(2100, 3700, "next"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(times(&items), [(0, 1500), (1520, 2180), (2200, 3700)]);
    let mut items = vec![
        cue(0, 10_000, "prev"),
        cue(10_020, 10_520, "one two three four"),
        cue(10_500, 20_000, "next"),
    ];
    items[1].translated_lines = vec!["only".into()];
    // optimal=2100, need=1600, 800 from either side.
    fix_overlapping_subtitles(&mut items);
    assert_eq!(times(&items), [(0, 9200), (9220, 11_280), (11_300, 20_000)]);
}

// 05 §10.1: first-cue trim/extension, 20 ms exact boundary, maximum 6000 ms.
#[test]
fn first_cue_boundaries() {
    for (first_end, second_start, expected_end) in [
        (2200, 2000, 1980),
        (500, 3000, 1500),
        (500, 1000, 980),
        (500, 520, 500),
        (1500, 1520, 1500),
    ] {
        let mut items = vec![cue(0, first_end, "one"), cue(second_start, 5000, "two")];
        fix_overlapping_subtitles(&mut items);
        assert_eq!(times(&items), [(0, expected_end), (second_start, 5000)]);
    }
    let mut items = vec![
        cue(0, 100, &"word ".repeat(30)),
        cue(10_000, 12_000, "next"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(items[0].end_ms, 6000);
    let mut items = vec![
        cue(0, 100, "one\ttwo\nthree four"),
        cue(10_000, 12_000, "next"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(items[0].end_ms, 2100);
}

// 05 §10.1: final cue is unchanged once interior/first processing clears overlap;
// a short last cue with no overlap is not extended. Empty/single lists are no-ops.
#[test]
fn last_cue_and_no_overlap() {
    let mut items = vec![
        cue(0, 4000, "prev"),
        cue(4020, 4520, "cur"),
        cue(4500, 5000, "last"),
    ];
    fix_overlapping_subtitles(&mut items);
    assert_eq!(times(&items), [(0, 3500), (3520, 4480), (4500, 5000)]);
    let mut items = vec![
        cue(0, 1500, "first"),
        cue(2000, 2200, "middle"),
        cue(3000, 3100, "last"),
    ];
    let original = items.clone();
    fix_overlapping_subtitles(&mut items);
    assert_eq!(items, original);
    fix_overlapping_subtitles(&mut []);
    let mut one = vec![cue(0, 100, "one")];
    fix_overlapping_subtitles(&mut one);
    assert_eq!(times(&one), [(0, 100)]);
}

// 05 §10.2, Q8: first cue before 5 seconds, 500 ms minimum, model and numbering.
#[test]
fn translator_info_duration_and_text() {
    for (start, duration) in [
        (0, 500),
        (300, 500),
        (1000, 500),
        (3000, 2500),
        (4999, 4499),
        (5000, 5000),
        (10_000, 5000),
    ] {
        let mut d = SubtitleDocument {
            items: vec![cue(start, start + 1000, "source")],
            ..Default::default()
        };
        add_translator_info(&mut d, "openai", Some("gpt-model"));
        let intro = &d.items[0];
        assert_eq!(
            (intro.position, intro.start_ms, intro.end_ms),
            (0, 0, duration)
        );
        assert_eq!(
            intro.lines,
            ["# Translated with Lingarr using Openai - gpt-model translator #"]
        );
        assert_eq!(intro.lines, intro.plaintext_lines);
        assert_eq!(intro.lines, intro.translated_lines);
        assert!(render_srt(&d).starts_with("1\n"));
        assert_eq!(d.items[1].start_ms, start);
    }
    for model in [None, Some("")] {
        let mut d = SubtitleDocument::default();
        add_translator_info(&mut d, "deepl", model);
        assert_eq!(d.items[0].end_ms, 5000);
        assert_eq!(
            d.items[0].lines,
            ["# Translated with Lingarr using Deepl translator #"]
        );
    }
}

// 05 §10.2, §9.5: credit retains the SSA header and styles used by the writer.
#[test]
fn translator_info_preserves_ssa_header() {
    let mut d = parse_ssa(include_str!(
        "fixtures/CapturesV4PlusStylesSectionAndHeader.ass"
    ))
    .unwrap();
    let header = d.ssa_format.clone();
    add_translator_info(&mut d, "ollama", Some("model"));
    assert_eq!(d.ssa_format, header);
    let output = render_ssa(&d, false);
    assert!(output.contains("Style: Default,Arial,20"));
    assert!(output.contains("# Translated with Lingarr using Ollama - model translator #"));
    let round = parse_ssa(&output).unwrap();
    assert_eq!(round.items.len(), 2);
}
