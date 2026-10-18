use crate::{SsaDialogue, SsaFormat, SsaWrapStyle, SubtitleDocument, SubtitleItem, remove_markup};
use lingarr_core::error::{LingarrError, Result};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

const STYLE_FORMAT: &str = "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding";
const EVENT_FORMAT: &str =
    "Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text";

// SSA timestamps are decimal fractions, unlike SRT's optional comma fraction.
fn timecode(text: &str) -> Option<i64> {
    let mut parts = text.trim().split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let seconds = parts.next()?;
    if parts.next().is_some() || h < 0 || !(0..60).contains(&m) {
        return None;
    }
    let (s, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    let s: i64 = s.parse().ok()?;
    if !(0..60).contains(&s) || !fraction.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut digits = fraction.bytes();
    let ms = (0..3).fold(0, |v, _| {
        v * 10 + i64::from(digits.next().map_or(0, |c| c - b'0'))
    });
    h.checked_mul(3_600_000)?
        .checked_add(m * 60_000 + s * 1000 + ms)
}

fn dialogue(
    text: &str,
    columns: &HashMap<&str, usize>,
    wrap: SsaWrapStyle,
) -> Option<SubtitleItem> {
    let text_index = *columns.get("Text")?;
    if text_index == 0 {
        return None;
    }
    let find = |count: usize| {
        text.match_indices(',')
            .nth(count.checked_sub(1)?)
            .map(|(i, _)| i)
    };
    let (at, omitted) = match find(text_index) {
        Some(at) => (at, false),
        None => (find(text_index.checked_sub(1)?)?, true),
    };
    let mut fields: Vec<_> = text[..at].split(',').map(str::trim).collect();
    if omitted {
        fields.insert(0, "0");
    }
    if fields.len() < text_index {
        return None;
    }
    let field = |name| fields.get(*columns.get(name)?).copied();
    let start_ms = timecode(field("Start")?)?;
    let end_ms = timecode(field("End")?)?;
    let text = text[at + 1..].trim();
    if text.is_empty() {
        return None;
    }
    let lines: Vec<String> = match wrap {
        SsaWrapStyle::Smart | SsaWrapStyle::EndOfLine | SsaWrapStyle::SmartWideLowerLine => {
            text.split("\\N").map(str::to_owned).collect()
        }
        SsaWrapStyle::None => text
            .split("\\N")
            .flat_map(|s| s.split("\\n"))
            .map(str::to_owned)
            .collect(),
        SsaWrapStyle::Unknown(_) => vec![text.to_owned()],
    };
    Some(SubtitleItem {
        start_ms,
        end_ms,
        plaintext_lines: lines.iter().map(|s| remove_markup(s)).collect(),
        lines,
        ssa_dialogue: Some(SsaDialogue {
            marked: fields[0].to_owned(),
            style: field("Style")?.to_owned(),
            name: field("Name").unwrap_or("NTP").to_owned(),
            margin_l: field("MarginL")?.to_owned(),
            margin_r: field("MarginR")?.to_owned(),
            margin_v: field("MarginV")?.to_owned(),
            effect: field("Effect")?.to_owned(),
        }),
        ..Default::default()
    })
}

fn mark_karaoke(items: &mut [SubtitleItem]) {
    let mut start = 0;
    for end in 1..=items.len() {
        if end < items.len()
            && items[end - 1].ssa_dialogue.as_ref().map(|d| &d.style)
                == items[end].ssa_dialogue.as_ref().map(|d| &d.style)
            && items[end].start_ms.abs_diff(items[end - 1].start_ms) <= 700
        {
            continue;
        }
        let distinct: HashSet<_> = items[start..end]
            .iter()
            .map(|i| i.plaintext_lines.join(" ").trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        if distinct.len() >= 3 {
            for item in &mut items[start..end] {
                item.exclude_from_translation = true;
            }
        }
        start = end;
    }
}

/// Parse SSA or ASS, preserving header sections and per-cue metadata (05 §9.3).
/// Invalid dialogues are skipped; no accepted dialogues is an input error.
pub fn parse_ssa(text: &str) -> Result<SubtitleDocument> {
    let mut format = SsaFormat::default();
    let mut section = "";
    let mut columns = HashMap::new();
    let mut items = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.starts_with('[') {
            section = line;
        }
        match section {
            "[Script Info]" => {
                format.script_info.push(line.to_owned());
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("WrapStyle")
                    && let Ok(value) = value.trim().parse::<i32>()
                {
                    format.wrap_style = value.into();
                }
            }
            "[V4+ Styles]" | "[V4 Styles]" => format.styles.push(line.to_owned()),
            "[Events]" => {
                if line == "[Events]" {
                    format.events_format.push(line.to_owned());
                } else if let Some(names) = line.strip_prefix("Format:") {
                    format.events_format.push(line.to_owned());
                    columns = names
                        .split(',')
                        .map(str::trim)
                        .enumerate()
                        .map(|(i, n)| (n, i))
                        .collect();
                } else if let Some(text) = line.strip_prefix("Dialogue:")
                    && let Some(mut item) = dialogue(text, &columns, format.wrap_style)
                {
                    item.position = i32::try_from(items.len() + 1)
                        .map_err(|_| LingarrError::InvalidInput("Too many SSA cues".into()))?;
                    items.push(item);
                }
            }
            _ => {}
        }
    }
    if items.is_empty() {
        return Err(LingarrError::InvalidInput(
            "No valid subtitles found in SSA format".into(),
        ));
    }
    mark_karaoke(&mut items);
    Ok(SubtitleDocument {
        items,
        ssa_format: Some(format),
    })
}

fn prefix(line: &str, prefix: &str) -> bool {
    line.get(..prefix.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
}

/// Render SSA/ASS with canonical events, retaining raw text when no non-empty
/// translation exists (05 §9.5). Stripping resets style/effect; markup removal
/// itself belongs to translation preprocessing, as in the reference writer.
pub fn render_ssa(document: &SubtitleDocument, strip_formatting: bool) -> String {
    if document.items.is_empty() {
        return String::new();
    }
    let fallback = SsaFormat::default();
    let format = document.ssa_format.as_ref().unwrap_or(&fallback);
    let mut output = String::from("[Script Info]\nTitle: Generated by Lingarr\n");
    if format.script_info.is_empty() {
        output.push_str(
            "ScriptType: v4.00+\nWrapStyle: 0\nScaledBorderAndShadow: yes\nYCbCr Matrix: None\n",
        );
    } else {
        for line in &format.script_info {
            if !line.eq_ignore_ascii_case("[Script Info]") && !prefix(line, "Title:") {
                writeln!(output, "{line}").unwrap();
            }
        }
    }
    if strip_formatting {
        writeln!(output, "[V4+ Styles]\n{STYLE_FORMAT}").unwrap();
        if let Some(default) = format
            .styles
            .iter()
            .find(|l| prefix(l.trim_start(), "Style: Default,"))
        {
            writeln!(output, "{default}").unwrap();
        } else {
            let y = format
                .script_info
                .iter()
                .find(|l| prefix(l.trim_start(), "PlayResY:"))
                .and_then(|l| l.split_once(':'))
                .and_then(|(_, v)| v.trim().parse::<i32>().ok())
                .filter(|y| *y > 0)
                .unwrap_or(288);
            writeln!(output, "Style: Default,Roboto Medium,{},&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1.3,0,2,20,20,23,1", (y / 15).max(16)).unwrap();
        }
    } else {
        for line in &format.styles {
            writeln!(output, "{line}").unwrap();
        }
    }
    writeln!(output, "[Events]\n{EVENT_FORMAT}").unwrap();
    for item in &document.items {
        let fallback = SsaDialogue::default();
        let d = item.ssa_dialogue.as_ref().unwrap_or(&fallback);
        let lines = if item.translated_lines.iter().any(|l| !l.is_empty()) {
            &item.translated_lines
        } else {
            &item.lines
        };
        writeln!(
            output,
            "Dialogue: {},{},{},{},{},{},{},{},{},{}",
            d.marked,
            crate::srt::format_time(item.start_ms, true),
            crate::srt::format_time(item.end_ms, true),
            if strip_formatting {
                "Default"
            } else {
                &d.style
            },
            d.name,
            d.margin_l,
            d.margin_r,
            d.margin_v,
            if strip_formatting { "" } else { &d.effect },
            lines.join("\\N")
        )
        .unwrap();
    }
    output
}
