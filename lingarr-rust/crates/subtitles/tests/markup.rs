use lingarr_subtitles::remove_markup;

// 05 §9.2. Every SubtitleFormatterServiceTests input/expected output, including
// empty input as Rust's representation of the original null-string case.
#[test]
fn original_formatter_cases() {
    for (input, expected) in [
        ("Hello world", "Hello world"),
        (r"Hello {\b}world{\b0}", "Hello world"),
        ("Hello <b>world</b>", "Hello world"),
        (r"Hello\Nworld\nsecond line", "Hello world second line"),
        (r"Hello\hworld", "Hello world"),
        (r"Hello\tworld", "Hello world"),
        (r"Hello   world\n\n  test", "Hello world test"),
        ("", ""),
        ("", ""), // C# null: no nullable text in the Rust API.
        ("   ", ""),
        (r"{\p1}m 0 0 l 100 100{\p0}", ""),
        (r"Hello {\p1}m 0 0{\p0} world", "Hello world"),
        (r"{\blur5}{\p1}m 0 0{\p0}{\blur0}Text", "Text"),
        ("m 0 0", ""),
        ("m 0 0 l 100 200 l -50 75", ""),
        ("M 0 0 L 100 200", ""),
        ("c 10 20 30 40 50 60", ""),
        ("B 1 2 3 4 5 6", ""),
        ("m 0.5 -10.25 l 100.0 200.5", ""),
        ("m 1e2 2E-3 l 3.5e1 -4.2E+2", ""),
        ("m 9 23 b 8 22 b 4 18 b 6 25 b 8 12", ""),
        ("m 9:00 morning meeting", "m 9:00 morning meeting"),
        ("This is clean dialogue", "This is clean dialogue"),
        (r"{\p1}m 0 0 l 100 100{\p0} Meeting", "Meeting"),
        (
            r"{\p1}m 0 0 0 100{\p0} Title {\p1}m 200 200 200 300{\p0}",
            "Title",
        ),
        (r"{\P1}m 0 0{\P0} text {\p2}m 10 10{\p2} more", "text more"),
        (r"{\p1}m 0 0 text without close", ""),
    ] {
        assert_eq!(remove_markup(input), expected, "{input:?}");
    }
}

// 05 §9.2: regex order, dot-all only for drawing blocks, vector-prefix boundary.
#[test]
fn markup_order_and_vector_boundaries() {
    for (input, expected) in [
        ("a {\\p1}m 0\n0{\\p0} b", "a b"),
        ("a\tb", "a b"),
        (r"m 0 0 ka", ""),
        (r"s +1 -2 trailing", ""),
        (r"m 0 0text", "m 0 0text"),
        (r"m 0", "m 0"),
        (r"m words here", "m words here"),
        (
            r"Hello <i>{\b1}world{\b0}</i>\Nfriend",
            "Hello world friend",
        ),
        ("  a\u{2003}\u{2003}b  ", "a b"),
    ] {
        assert_eq!(remove_markup(input), expected, "{input:?}");
    }
}
