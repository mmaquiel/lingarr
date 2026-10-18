use crate::{SubtitleDocument, SubtitleItem, remove_markup};
use regex::Regex;
use std::{fmt::Write, sync::LazyLock};

static TIMECODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]+):([0-9]+):([0-9]+)(?:[,.]([0-9]+))?").unwrap());
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-->|- >|->").unwrap());

pub(crate) fn timecode(text: &str) -> Option<i64> {
    let captures = TIMECODE.captures(text.trim())?;
    let hours: i64 = captures[1].parse().ok()?;
    let minutes: i64 = captures[2].parse().ok()?;
    let seconds: i64 = captures[3].parse().ok()?;
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    let mut fraction = captures.get(4).map_or("", |m| m.as_str()).chars();
    let millis = (0..3).fold(0, |v, _| {
        v * 10 + i64::from(fraction.next().and_then(|c| c.to_digit(10)).unwrap_or(0))
    });
    hours
        .checked_mul(3_600_000)?
        .checked_add(minutes * 60_000 + seconds * 1000 + millis)
}

fn times(line: &str) -> Option<(i64, i64)> {
    let parts: Vec<_> = SEPARATOR.split(line).collect();
    if parts.len() != 2 {
        return None;
    }
    let start = timecode(parts[0])?;
    let end = timecode(parts[1])?;
    Some((start.min(end), start.max(end)))
}

fn block(lines: &[&str]) -> Option<SubtitleItem> {
    if lines.len() < 3 {
        return None;
    }
    let position = lines[0].parse().ok()?;
    let (start_ms, end_ms) = times(lines[1])?;
    Some(SubtitleItem {
        position,
        start_ms,
        end_ms,
        lines: lines[2..].iter().map(|s| (*s).to_owned()).collect(),
        plaintext_lines: lines[2..].iter().map(|s| remove_markup(s)).collect(),
        ..Default::default()
    })
}

/// Tolerant SRT parsing (05 §9.1, Q15). Blank lines delimit cues. In files
/// missing those blanks, a numeric line followed by a time line starts a cue
/// after a complete cue; other numeric lines remain text. Invalid blocks skip.
pub fn parse_srt(text: &str) -> SubtitleDocument {
    let lines: Vec<_> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .collect();
    let mut items = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let missing_blank = current.len() >= 3
            && current[0].parse::<i32>().is_ok()
            && times(current[1]).is_some()
            && line.parse::<i32>().is_ok()
            && lines
                .get(index + 1)
                .is_some_and(|next| times(next).is_some());
        if line.is_empty() || missing_blank {
            if let Some(item) = block(&current) {
                items.push(item);
            }
            current.clear();
        }
        if !line.is_empty() {
            current.push(*line);
        }
    }
    if let Some(item) = block(&current) {
        items.push(item);
    }
    SubtitleDocument {
        items,
        ssa_format: None,
    }
}

pub(crate) fn format_time(ms: i64, ssa: bool) -> String {
    let sign = if ms < 0 { "-" } else { "" };
    let ms = ms.unsigned_abs();
    let hours = ms / 3_600_000;
    let minutes = ms / 60_000 % 60;
    let seconds = ms / 1000 % 60;
    if ssa {
        format!(
            "{sign}{hours}:{minutes:02}:{seconds:02}.{:02}",
            ms % 1000 / 10
        )
    } else {
        format!(
            "{sign}{hours:02}:{minutes:02}:{seconds:02},{:03}",
            ms % 1000
        )
    }
}

/// Render translated lines, numbering cues from 1 (05 §9.4, Q8). As in the
/// source writer, an untranslated SRT cue has no output text: callers doing a
/// source round trip must populate `translated_lines` from `lines` explicitly.
pub fn render_srt(document: &SubtitleDocument) -> String {
    let mut output = String::new();
    for (index, item) in document.items.iter().enumerate() {
        writeln!(output, "{}", index + 1).unwrap();
        writeln!(
            output,
            "{} --> {}",
            format_time(item.start_ms, false),
            format_time(item.end_ms, false)
        )
        .unwrap();
        for line in &item.translated_lines {
            writeln!(output, "{line}").unwrap();
        }
        output.push('\n');
    }
    output
}
