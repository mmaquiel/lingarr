use lingarr_subtitles::to_subtitle_lines;

// 05 §7.2 step 6: pure formatting assertions from SubtitleTranslationServiceTests
// (individual and batch), with the same model output and source line counts.
#[test]
fn original_translation_line_formatting_cases() {
    assert_eq!(to_subtitle_lines("hola", 1, false, false, 1), ["hola"]);
    assert_eq!(
        to_subtitle_lines("hola mundo", 2, false, false, 1),
        ["hola mundo"]
    );
    assert_eq!(
        to_subtitle_lines("hola\nmundo", 2, true, false, 1),
        ["hola", "mundo"]
    );
    assert_eq!(
        to_subtitle_lines("hola\nmundo\nextra", 2, true, false, 1),
        ["hola mundo extra"]
    );
    let long = "Esta es una traducción bastante larga que sin duda excederá el límite de cuarenta y dos caracteres";
    let lines = to_subtitle_lines(long, 2, false, true, 1);
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|l| l.encode_utf16().count() <= 42));
    assert_eq!(lines.join(" "), long);
}

// 05 §7.2 step 6: CRLF, count mismatch, empty lines, greedy wrapping boundaries.
#[test]
fn formatting_boundaries() {
    assert_eq!(
        to_subtitle_lines("hola\r\nmundo\r", 2, true, true, 1),
        ["hola", "mundo"]
    );
    assert_eq!(to_subtitle_lines("hola\n", 2, true, false, 1), ["hola", ""]);
    assert_eq!(
        to_subtitle_lines("hola\nmundo", 3, true, false, 1),
        ["hola mundo"]
    );
    assert_eq!(to_subtitle_lines("ho\nla", 1, true, false, 1), ["ho\nla"]);
    assert_eq!(to_subtitle_lines("", 1, false, false, 1), [""]);
    assert_eq!(to_subtitle_lines("", 2, false, true, 1), [""]);
    assert_eq!(
        to_subtitle_lines(&format!("{} b", "a".repeat(40)), 2, false, true, 1),
        [format!("{} b", "a".repeat(40))]
    );
    assert_eq!(
        to_subtitle_lines(&format!("{} bb", "a".repeat(40)), 2, false, true, 1),
        ["a".repeat(40), "bb".into()]
    );
    assert_eq!(
        to_subtitle_lines(&"a".repeat(43), 2, false, true, 1),
        ["a".repeat(43)]
    );
}
