use lingarr_subtitles::*;

// 05 §9.1, Q15: blanks separate cues; numeric text is not a cue number.
#[test]
fn blank_lines_numeric_text_and_missing_separators() {
    let input = "\u{feff} 7 \r\n 00:00:01,500 --> 00:00:03,250 \r\n <i>Hello</i> \r\n 42 \r\n\r\n8\r\n00:00:05,000 --> 00:00:08,000\r\n99\r\n9\r\n00:00:09,000 --> 00:00:12,000\r\nBye\r\n";
    let d = parse_srt(input);
    assert_eq!(d.items.len(), 3);
    assert_eq!(d.items[0].position, 7);
    assert_eq!((d.items[0].start_ms, d.items[0].end_ms), (1500, 3250));
    assert_eq!(d.items[0].lines, ["<i>Hello</i>", "42"]);
    assert_eq!(d.items[0].plaintext_lines, ["Hello", "42"]);
    assert_eq!(d.items[1].lines, ["99"]);
    assert_eq!(d.items[2].position, 9);
    assert_eq!(d.items[2].lines, ["Bye"]);
    for text in ["42", "42\n43", "hello\n42", "0", "-1"] {
        assert_eq!(
            parse_srt(&format!("1\n0:0:0 --> 0:0:1\n{text}\n")).items[0].lines,
            text.lines().collect::<Vec<_>>()
        );
    }
}

// 05 §9.1: supported separators, fraction padding/truncation and swapped times.
#[test]
fn timecode_variants() {
    for separator in ["-->", "- >", "->"] {
        for (start, expected) in [
            ("0:0:1", 1000),
            ("0:0:1,5", 1500),
            ("0:0:1.05", 1050),
            ("0:0:1,005", 1005),
            ("0:0:1.12345", 1123),
            ("12:34:56,789", 45_296_789),
        ] {
            let d = parse_srt(&format!("1\n{start} {separator} 99:0:0\ntext"));
            assert_eq!(d.items.len(), 1, "{start} {separator}");
            assert_eq!(d.items[0].start_ms, expected);
        }
        let d = parse_srt(&format!("1\n0:0:5 {separator} 0:0:1\ntext"));
        assert_eq!((d.items[0].start_ms, d.items[0].end_ms), (1000, 5000));
    }
}

// 05 §9.1: reject bad blocks, tolerate them alongside valid blocks, never panic.
#[test]
fn malformed_srt() {
    for input in [
        "",
        "   \n\n",
        "1",
        "1\n0:0:1 --> 0:0:2",
        "not a cue\n0:0:1 --> 0:0:2\nhello",
    ] {
        assert!(parse_srt(input).items.is_empty(), "{input}");
    }
    for time in [
        "0:60:0",
        "0:0:60",
        "0:99:99",
        "999999999999999999999999:0:0",
        "invalid",
    ] {
        assert!(
            parse_srt(&format!("1\n{time} --> 1:0:0\ntext"))
                .items
                .is_empty(),
            "{time}"
        );
    }
    for time_line in ["0:0:1 --> 0:0:2 --> 0:0:3", "0:0:1 - 0:0:2"] {
        assert!(parse_srt(&format!("1\n{time_line}\ntext")).items.is_empty());
    }
    let d = parse_srt(
        "broken\n\n1\n0:0:1 --> 0:0:2\nGood\n\n2\ninvalid\nBad\n\n3\n0:0:3 --> 0:0:4\nAlso good",
    );
    assert_eq!(
        d.items.iter().map(|i| i.position).collect::<Vec<_>>(),
        [1, 3]
    );
}

// 05 §9.1, §9.4, Q8: explicit translation, sequential numbers and UTF-8 text.
#[test]
fn srt_round_trip_and_renumbering() {
    let mut d = parse_srt(
        "9\n00:00:01,123 --> 00:00:03,456\n<i>مرحبا</i>\n42\n\n100\n25:01:02,003 --> 25:01:04,005\nworld\n",
    );
    for item in &mut d.items {
        item.translated_lines = item.lines.clone();
    }
    let output = render_srt(&d);
    assert!(output.starts_with("1\n00:00:01,123 --> 00:00:03,456\n<i>مرحبا</i>\n42\n\n2\n"));
    assert!(output.ends_with("25:01:02,003 --> 25:01:04,005\nworld\n\n"));
    let round = parse_srt(&output);
    for (index, (before, after)) in d.items.iter().zip(&round.items).enumerate() {
        assert_eq!(after.position, (index + 1) as i32);
        assert_eq!(
            (before.start_ms, before.end_ms),
            (after.start_ms, after.end_ms)
        );
        assert_eq!(before.lines, after.lines);
        assert_eq!(before.plaintext_lines, after.plaintext_lines);
    }
}

// 05 §9.4: SRT uses translated lines only, including intentional empty ones.
#[test]
fn srt_translated_lines_only() {
    let mut d = parse_srt("3\n0:0:1 --> 0:0:2\nraw");
    assert_eq!(render_srt(&d), "1\n00:00:01,000 --> 00:00:02,000\n\n");
    d.items[0].translated_lines = vec!["hola".into(), "".into(), "mundo".into()];
    assert_eq!(
        render_srt(&d),
        "1\n00:00:01,000 --> 00:00:02,000\nhola\n\nmundo\n\n"
    );
}
