/// Convert one translated unit back into subtitle lines (05 §7.2 step 6).
/// The pipeline keeps separately translated units verbatim instead of calling
/// this helper. Markup removal, when requested, happens before this conversion.
pub fn to_subtitle_lines(
    translated: &str,
    original_line_count: usize,
    preserve_line_breaks: bool,
    strip_formatting: bool,
    position: i32,
) -> Vec<String> {
    if preserve_line_breaks && original_line_count > 1 {
        let lines: Vec<_> = translated
            .split('\n')
            .map(|l| l.trim_end_matches('\r').to_owned())
            .collect();
        if lines.len() == original_line_count {
            return lines;
        }
        tracing::warn!(
            position,
            expected = original_line_count,
            actual = lines.len(),
            "Subtitle line break count mismatch; collapsing to one line"
        );
        return vec![lines.join(" ")];
    }
    if original_line_count <= 1 || !strip_formatting {
        return vec![translated.to_owned()];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut length = 0;
    for word in translated.split(' ') {
        // Match .NET String.Length for the original 42-character limit.
        let word_length = word.encode_utf16().count();
        if !line.is_empty() && length + 1 + word_length > 42 {
            lines.push(std::mem::take(&mut line));
            length = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            length += 1;
        }
        line.push_str(word);
        length += word_length;
    }
    lines.push(line);
    lines
}
