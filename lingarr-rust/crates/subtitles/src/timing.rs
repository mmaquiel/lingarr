use crate::{SubtitleDocument, SubtitleItem};

fn optimal(item: &SubtitleItem) -> i64 {
    let words: usize = item
        .lines
        .iter()
        .map(|l| l.split_whitespace().count())
        .sum();
    // 1000 / 2.5 = 400 exactly: retain integer arithmetic (05 §10.1).
    (i64::try_from(words)
        .unwrap_or(i64::MAX)
        .saturating_mul(400)
        .saturating_add(500))
    .clamp(1500, 6000)
}

/// Apply the content-aware timing algorithm in place, in source order (05 §10.1).
/// As in the source, an interior cue is adjusted only when it overlaps its next
/// neighbour; this is intentionally not a general duration normalizer.
pub fn fix_overlapping_subtitles(items: &mut [SubtitleItem]) {
    let mut fixes = 0;
    for index in 1..items.len().saturating_sub(1) {
        let (before, rest) = items.split_at_mut(index);
        let prev = &mut before[index - 1];
        let (current, after) = rest.split_first_mut().unwrap();
        let next = &mut after[0];
        if current.end_ms + 20 <= next.start_ms {
            continue;
        }
        let overlap = current.end_ms + 20 - next.start_ms;
        let needed_optimal = (optimal(current) - (current.end_ms - current.start_ms)).max(0);
        let need = overlap.max(needed_optimal);
        let available_prev = (prev.end_ms - prev.start_ms - optimal(prev)).max(0);
        let available_next = (next.end_ms - next.start_ms - optimal(next)).max(0);
        let from_prev = (need / 2).min(available_prev);
        let from_next = (need - from_prev).min(available_next);
        prev.end_ms -= from_prev;
        current.start_ms -= from_prev;
        next.start_ms += from_next;
        let remaining = need - from_prev - from_next;
        if overlap > 0 {
            current.end_ms = next.start_ms - 20;
        } else if remaining == 0 && needed_optimal > 0 {
            current.end_ms = current.start_ms + optimal(current);
        }
        if remaining > 0 {
            tracing::debug!(
                position = current.position,
                remaining,
                "Subtitle cannot reach optimal duration"
            );
        }
        fixes += 1;
    }
    if items.len() >= 2 {
        let (first, rest) = items.split_first_mut().unwrap();
        let second = &rest[0];
        if first.end_ms + 20 > second.start_ms {
            first.end_ms = second.start_ms - 20;
            fixes += 1;
        } else {
            let needed = (optimal(first) - (first.end_ms - first.start_ms)).max(0);
            let extension = needed.min((second.start_ms - 20 - first.end_ms).max(0));
            if extension > 0 {
                first.end_ms += extension;
                fixes += 1;
            }
        }
        let (last, before) = items.split_last_mut().unwrap();
        if before[before.len() - 1].end_ms + 20 > last.start_ms {
            last.start_ms = before[before.len() - 1].end_ms + 20;
            if last.end_ms - last.start_ms < 1500 {
                last.end_ms = last.start_ms + 1500;
            }
            fixes += 1;
        }
    }
    tracing::debug!(fixes, "Fixed subtitle timings");
}

/// Prepend the translator credit, leaving the document's SSA header intact
/// (05 §10.2). Its position is 0 internally; SRT rendering renumbers it (Q8).
pub fn add_translator_info(document: &mut SubtitleDocument, service_id: &str, model: Option<&str>) {
    let mut chars = service_id.chars();
    let service = chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    });
    let model = model
        .filter(|m| !m.is_empty())
        .map_or_else(String::new, |m| format!(" - {m}"));
    let text = format!("# Translated with Lingarr using {service}{model} translator #");
    let end_ms = document
        .items
        .first()
        .filter(|i| i.start_ms < 5000)
        .map_or(5000, |i| (i.start_ms - 500).max(500));
    document.items.insert(
        0,
        SubtitleItem {
            start_ms: 0,
            end_ms,
            lines: vec![text.clone()],
            plaintext_lines: vec![text.clone()],
            translated_lines: vec![text],
            ..Default::default()
        },
    );
}
