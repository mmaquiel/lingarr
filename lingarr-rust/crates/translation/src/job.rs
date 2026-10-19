use crate::{
    TranslationRequestService, TranslationTotals,
    chain::{Chain, check},
    options::Options,
    requests::{LineRecord, is_active},
};
use futures::future::BoxFuture;
use lingarr_core::{
    LingarrError, Result,
    jobs::{JobContext, JobHandler, JobKind, TranslationJobArgs},
    settings,
    translation::{BatchItem, TranslateRequest},
};
use lingarr_db::entities::{
    enums::TranslationStatus as Status, translation_request_lines as lines,
    translation_requests as requests,
};
use lingarr_jobs::{HandlerRegistry, JobContextExt};
use lingarr_subtitles::{
    SubtitleDocument, SubtitleItem, add_translator_info, create_file_path,
    fix_overlapping_subtitles, read_subtitles, remove_markup, to_subtitle_lines, write_subtitles,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

/// File translation handler (05 §7). Share its request service with API callers.
/// The JobRunner owns Processing/final job events through JobContext::reporter;
/// the handler returns the outcome so publication follows queue persistence.
pub struct TranslationJob {
    service: TranslationRequestService,
}
impl TranslationJob {
    pub fn new(service: TranslationRequestService) -> Self {
        Self { service }
    }
    /// Convenience registration; other automation handlers can use the same registry.
    pub fn register(service: TranslationRequestService, registry: &HandlerRegistry) {
        registry.register(Arc::new(Self::new(service)));
    }
    async fn execute(&self, ctx: &JobContext, args: TranslationJobArgs) -> Result<()> {
        let service = &self.service;
        let (row, _registration) = {
            let _guard = service.inner.gate.lock().await;
            check(&ctx.cancel)?;
            let row = service.row(args.request_id).await?;
            if row.job_id.as_deref() != Some(ctx.job_id.as_str()) || !is_active(row.status) {
                return Err(LingarrError::Cancelled);
            }
            let registration = service.register_token(row.id, ctx.cancel.clone());
            let row = service
                .set_status(row, Status::InProgress, None, None)
                .await?;
            (row, registration)
        };
        let result = self.translate_file(&row, &ctx.cancel).await;
        if !ctx.is_shutdown()
            && let Err(error) = &result
        {
            let _guard = service.inner.gate.lock().await;
            // Cancel/remove/resume may have won while an HTTP request was pending.
            if let Ok(current) = service.row(row.id).await
                && current.job_id == row.job_id
                && is_active(current.status)
            {
                service.clear_hash(&current).await?;
                service
                    .set_status(
                        current,
                        if error.is_cancelled() {
                            Status::Cancelled
                        } else {
                            Status::Failed
                        },
                        Some(error.to_string()),
                        (!error.is_cancelled()).then(|| format!("{error:?}")),
                    )
                    .await?;
            }
        }
        result
    }
    async fn translate_file(
        &self,
        row: &requests::Model,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let service = &self.service;
        let options = Options::read(service.inner.deps.settings.as_ref()).await?;
        let path = row.subtitle_to_translate.as_deref().ok_or_else(|| {
            LingarrError::InvalidInput("File request has no subtitle path".into())
        })?;
        check(cancel)?;
        let mut document = read_subtitles(path)?;
        if options.flag(settings::SUBTITLE_VALIDATION_ENABLED) {
            validate(path, &document, &options)?;
        }
        let chain = Chain::new(
            service.inner.deps.factory.as_ref(),
            options.text(settings::SERVICE_TYPE),
            &row.source_language,
            &row.target_language,
        )?;
        let persisted = lines::Entity::find()
            .filter(lines::Column::TranslationRequestId.eq(row.id))
            .order_by_asc(lines::Column::Id)
            .all(&service.inner.deps.db)
            .await
            .map_err(LingarrError::database)?;
        let persisted: HashMap<_, _> = persisted
            .into_iter()
            .map(|l| (l.position, l.target))
            .collect();
        let mut resumed = HashSet::new();
        for (index, item) in document.items.iter_mut().enumerate() {
            if let Some(target) = persisted.get(&item.position) {
                item.translated_lines = vec![target.clone()];
                resumed.insert(index);
            }
        }
        if options.flag(settings::USE_BATCH_TRANSLATION) && chain.has_batch() {
            service
                .translate_batch(row, &mut document, &options, &chain, cancel, true)
                .await?;
        } else {
            service
                .translate_individual(row, &mut document, &options, &chain, cancel)
                .await?;
        }
        check(cancel)?;
        let totals = TranslationTotals {
            lines: document
                .items
                .iter()
                .enumerate()
                .filter(|(i, _)| !resumed.contains(i))
                .map(|(_, s)| s.lines.len() as i64)
                .sum(),
            characters: document
                .items
                .iter()
                .enumerate()
                .filter(|(i, _)| !resumed.contains(i))
                .flat_map(|(_, s)| &s.lines)
                .map(|s| s.encode_utf16().count() as i64)
                .sum(),
            media_type: row.media_type.into(),
            service: chain.primary().to_string(),
            source: row.source_language.clone(),
            target: row.target_language.clone(),
        };
        if options.flag(settings::FIX_OVERLAPPING_SUBTITLES) {
            fix_overlapping_subtitles(&mut document.items);
        }
        if options.flag(settings::ADD_TRANSLATOR_INFO) {
            let model = tokio::select! { biased; ()=cancel.cancelled()=>return Err(LingarrError::Cancelled), result=chain.services[0].model_name()=>result? };
            add_translator_info(
                &mut document,
                &chain.primary().to_string(),
                model.as_deref(),
            );
        }
        if options.flag(settings::STRIP_SUBTITLE_FORMATTING)
            && let Some(format) = &mut document.ssa_format
        {
            format.styles.clear();
        }
        let output = create_file_path(
            path,
            if options.flag(settings::REMOVE_LANGUAGE_TAG) {
                ""
            } else {
                &row.target_language
            },
            if options.flag(settings::USE_SUBTITLE_TAGGING) {
                options.text(settings::SUBTITLE_TAG)
            } else {
                ""
            },
            &service.inner.deps.cache_root,
            service.inner.deps.languages.as_ref(),
        );
        let _guard = service.inner.gate.lock().await;
        check(cancel)?;
        let current = service.row(row.id).await?;
        if !is_active(current.status) || current.job_id != row.job_id {
            return Err(LingarrError::Cancelled);
        }
        write_subtitles(
            &output,
            &document,
            options.flag(settings::STRIP_SUBTITLE_FORMATTING),
        )?;
        service
            .complete(current, Some(output.to_string_lossy().into_owned()), totals)
            .await
    }
}
impl JobHandler for TranslationJob {
    fn job_type(&self) -> &'static str {
        JobKind::Translation.name()
    }
    fn run(&self, ctx: JobContext, args: serde_json::Value) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            match serde_json::from_value::<TranslationJobArgs>(args) {
                Ok(args) => self.execute(&ctx, args).await,
                Err(e) => Err(LingarrError::InvalidInput(format!(
                    "Invalid TranslationJob arguments: {e}"
                ))),
            }
        })
    }
}
impl TranslationRequestService {
    pub(crate) async fn translate_individual(
        &self,
        row: &requests::Model,
        doc: &mut SubtitleDocument,
        options: &Options,
        chain: &Chain,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let strip = options.flag(settings::STRIP_SUBTITLE_FORMATTING);
        let preserve = options.flag(settings::PRESERVE_LINE_BREAKS);
        let mut cache: HashMap<String, (String, i64)> = HashMap::new();
        let mut last_progress = -1;
        for index in 0..doc.items.len() {
            check(cancel)?;
            let item = &doc.items[index];
            let content = content_lines(item, strip).to_vec();
            let source = content.join(" ");
            if !item.translated_lines.is_empty() {
                if !(source.trim().is_empty() || preserve && content.len() > 1) {
                    cache.insert(source, (item.translated_lines.join(" "), item.end_ms));
                }
            } else if item.exclude_from_translation {
                doc.items[index].translated_lines = content;
            } else {
                let before = context(
                    &doc.items,
                    index,
                    options.context(settings::AI_CONTEXT_BEFORE),
                    strip,
                    true,
                    false,
                );
                let after = context(
                    &doc.items,
                    index,
                    options.context(settings::AI_CONTEXT_AFTER),
                    strip,
                    false,
                    false,
                );
                let translated = context(
                    &doc.items,
                    index,
                    options.context(settings::AI_TRANSLATED_BEFORE),
                    strip,
                    true,
                    true,
                );
                let units = if preserve && content.len() > 1 {
                    content.clone()
                } else {
                    vec![source.clone()]
                };
                let mut output = Vec::new();
                let mut used = None;
                let start = item.start_ms;
                let end = item.end_ms;
                for unit in units {
                    check(cancel)?;
                    if unit.trim().is_empty() {
                        output.push(unit);
                        continue;
                    }
                    if let Some((text, last_end)) = cache.get(&unit)
                        && start - *last_end <= 1000
                    {
                        let text = text.clone();
                        cache.insert(unit, (text.clone(), end));
                        output.push(text);
                        continue;
                    }
                    let (text, svc, pair) = chain
                        .line(
                            TranslateRequest {
                                text: unit.clone(),
                                source: row.source_language.clone(),
                                target: row.target_language.clone(),
                                context_before: before.clone(),
                                context_after: after.clone(),
                                translated_before: translated.clone(),
                            },
                            cancel,
                        )
                        .await?;
                    cache.insert(unit, (text.clone(), end));
                    output.push(text);
                    if used.is_none() {
                        used = Some((svc, pair));
                    }
                }
                let item = &mut doc.items[index];
                item.translated_lines = if output.len() > 1 {
                    output
                } else {
                    to_subtitle_lines(
                        output.first().map(String::as_str).unwrap_or(""),
                        content.len(),
                        preserve,
                        strip,
                        item.position,
                    )
                };
                if !source.trim().is_empty() {
                    self.persist_line(
                        row,
                        LineRecord {
                            position: item.position,
                            source,
                            target: item.translated_lines.join(" "),
                            service: used.as_ref().map(|(s, _)| s.clone()),
                            pair: used.map(|(_, p)| p),
                            start: time(item.start_ms),
                            end: time(item.end_ms),
                        },
                        cancel,
                    )
                    .await?;
                }
            }
            let percent = percentage(index + 1, doc.items.len());
            if percent != last_progress {
                self.progress(row, percent);
                last_progress = percent;
            }
        }
        Ok(())
    }
    pub(crate) async fn translate_batch(
        &self,
        row: &requests::Model,
        doc: &mut SubtitleDocument,
        options: &Options,
        chain: &Chain,
        cancel: &CancellationToken,
        times: bool,
    ) -> Result<()> {
        let strip = options.flag(settings::STRIP_SUBTITLE_FORMATTING);
        let preserve = options.flag(settings::PRESERVE_LINE_BREAKS);
        let total = doc.items.len();
        let size = options.batch_size(total);
        let mut last_progress = -1;
        for (index, chunk) in doc.items.chunks_mut(size).enumerate() {
            check(cancel)?;
            let input: Vec<_> = chunk
                .iter()
                .filter(|i| i.translated_lines.is_empty())
                .map(|i| BatchItem {
                    position: i.position,
                    line: content_lines(i, strip).join(if preserve { "\n" } else { " " }),
                })
                .collect();
            if !input.is_empty() {
                let (result, service, pair) = chain.batch(&input, cancel).await?;
                for item in chunk.iter_mut().filter(|i| i.translated_lines.is_empty()) {
                    check(cancel)?;
                    if let Some(text) = result.get(&item.position) {
                        // Preserve genuine line breaks while removing inline markup.
                        let text = if strip {
                            text.split('\n')
                                .map(remove_markup)
                                .collect::<Vec<_>>()
                                .join("\n")
                        } else {
                            text.clone()
                        };
                        item.translated_lines = to_subtitle_lines(
                            &text,
                            item.lines.len(),
                            preserve,
                            strip,
                            item.position,
                        );
                    } else {
                        tracing::warn!(
                            position = item.position,
                            "Missing batch translation; keeping original lines"
                        );
                        item.translated_lines = content_lines(item, strip).to_vec();
                    }
                    self.persist_line(
                        row,
                        LineRecord {
                            position: item.position,
                            source: content_lines(item, strip).join(" "),
                            target: item.translated_lines.join(" "),
                            service: Some(service.clone()),
                            pair: Some(pair.clone()),
                            start: if times { time(item.start_ms) } else { None },
                            end: if times { time(item.end_ms) } else { None },
                        },
                        cancel,
                    )
                    .await?;
                }
            }
            let percent = percentage(((index + 1) * size).min(total), total);
            if percent != last_progress {
                self.progress(row, percent);
                last_progress = percent;
            }
        }
        Ok(())
    }
}
fn time(ms: i64) -> Option<i32> {
    i32::try_from(ms).ok()
}
pub(crate) fn percentage(done: usize, total: usize) -> i32 {
    if total == 0 {
        100
    } else {
        ((done as f64 * 100.0) / (total as f64)).round_ties_even() as i32
    }
}
fn content_lines(item: &SubtitleItem, strip: bool) -> &[String] {
    if strip {
        &item.plaintext_lines
    } else {
        &item.lines
    }
}
fn duplicate(a: &SubtitleItem, b: &SubtitleItem, strip: bool) -> bool {
    content_lines(a, strip).join(" ") == content_lines(b, strip).join(" ")
        && a.start_ms.max(b.start_ms) - a.end_ms.min(b.end_ms) <= 1000
}
/// Walk logical neighbors; duplicates don't consume a slot (05 §7.2 step 5).
fn context(
    items: &[SubtitleItem],
    index: usize,
    count: usize,
    strip: bool,
    before: bool,
    translated: bool,
) -> Vec<String> {
    let mut result = Vec::new();
    let mut slots = 0;
    let mut previous = index;
    let mut cursor = index as isize + if before { -1 } else { 1 };
    while cursor >= 0 && (cursor as usize) < items.len() && slots < count {
        let next = cursor as usize;
        if !duplicate(&items[previous], &items[next], strip) {
            slots += 1;
            let text = if translated {
                items[next].translated_lines.join(" ")
            } else {
                content_lines(&items[next], strip).join(" ")
            };
            if !translated || !text.trim().is_empty() {
                result.push(text);
            }
        }
        previous = next;
        cursor += if before { -1 } else { 1 };
    }
    if before {
        result.reverse();
    }
    result
}
/// Format-aware validation. Resolved Q6 overrides the old Cancelled behavior.
fn validate(path: &str, doc: &SubtitleDocument, options: &Options) -> Result<()> {
    let fail =
        |reason: &str| LingarrError::InvalidInput(format!("Subtitle validation failed: {reason}"));
    if std::fs::metadata(path)?.len() as i64
        > options.number(
            settings::SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES,
            2 * 1024 * 1024,
        )
    {
        return Err(fail("file exceeds maximum size"));
    }
    if doc.items.len() < 2 {
        return Err(fail("at least two cues are required"));
    }
    let mut previous_end = 0;
    for (index, item) in doc.items.iter().enumerate() {
        let text = content_lines(item, options.flag(settings::STRIP_SUBTITLE_FORMATTING)).join(" ");
        if text.trim().is_empty() {
            return Err(fail("empty cue"));
        }
        if (text.trim().encode_utf16().count() as i64)
            < options.number(settings::SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH, 2)
        {
            return Err(fail("cue is too short"));
        }
        if text.encode_utf16().count() as i64
            > options.number(settings::SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH, 500)
        {
            return Err(fail("cue is too long"));
        }
        if item.position != index as i32 + 1 {
            return Err(fail("cue positions must be sequential"));
        }
        if item.start_ms >= item.end_ms {
            return Err(fail("cue starts at or after its end"));
        }
        let duration = item.end_ms - item.start_ms;
        if duration < options.number(settings::SUBTITLE_VALIDATION_MIN_DURATION_MS, 500)
            || duration
                > options
                    .number(settings::SUBTITLE_VALIDATION_MAX_DURATION_SECS, 10)
                    .saturating_mul(1000)
        {
            return Err(fail("cue duration outside allowed range"));
        }
        if index > 0 && item.start_ms < previous_end {
            return Err(fail("overlapping cues"));
        }
        if text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r')
        {
            return Err(fail("control character in cue"));
        }
        previous_end = item.end_ms;
    }
    Ok(())
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    use lingarr_core::settings::{InMemorySettingsStore, SettingsMap};

    // 05 §7.5, Q6: every validation rule and numeric fallback, independent of
    // parser normalization. These are pure document tests and do not use a DB.
    #[tokio::test]
    async fn validation_rules_and_unparsable_defaults() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_str().unwrap();
        let options = Options::read(&InMemorySettingsStore::new().with(&[
            (settings::SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES, "invalid"),
            (settings::SUBTITLE_VALIDATION_MAX_SUBTITLE_LENGTH, "invalid"),
            (settings::SUBTITLE_VALIDATION_MIN_SUBTITLE_LENGTH, "invalid"),
            (settings::SUBTITLE_VALIDATION_MIN_DURATION_MS, "invalid"),
            (settings::SUBTITLE_VALIDATION_MAX_DURATION_SECS, "invalid"),
            (settings::STRIP_SUBTITLE_FORMATTING, "false"),
        ]))
        .await
        .unwrap();
        let valid = SubtitleDocument {
            items: vec![
                SubtitleItem {
                    position: 1,
                    start_ms: 1000,
                    end_ms: 2000,
                    lines: vec!["hello".into()],
                    ..Default::default()
                },
                SubtitleItem {
                    position: 2,
                    start_ms: 3000,
                    end_ms: 4000,
                    lines: vec!["world".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(validate(path, &valid, &options).is_ok());
        for (reason, mut document) in [
            ("empty cue", valid.clone()),
            ("too short", valid.clone()),
            ("too long", valid.clone()),
            ("sequential", valid.clone()),
            ("at or after", valid.clone()),
            ("duration", valid.clone()),
            ("overlapping", valid.clone()),
            ("control character", valid.clone()),
        ] {
            match reason {
                "empty cue" => document.items[0].lines = vec![" ".into()],
                "too short" => document.items[0].lines = vec!["a".into()],
                "too long" => document.items[0].lines = vec!["a".repeat(501)],
                "sequential" => document.items[0].position = 4,
                "at or after" => document.items[0].end_ms = 1000,
                "duration" => document.items[0].end_ms = 1100,
                "overlapping" => document.items[1].start_ms = 1999,
                "control character" => document.items[0].lines = vec!["hello\u{0001}".into()],
                _ => unreachable!(),
            }
            assert!(
                validate(path, &document, &options)
                    .unwrap_err()
                    .to_string()
                    .contains(reason)
            );
        }
        let mut oversized = valid.clone();
        oversized.items[0].end_ms = 12000;
        assert!(
            validate(path, &oversized, &options)
                .unwrap_err()
                .to_string()
                .contains("duration")
        );
        std::fs::write(file.path(), "oversized").unwrap();
        let tiny = Options(SettingsMap::from([(
            settings::SUBTITLE_VALIDATION_MAX_FILE_SIZE_BYTES.into(),
            "1".into(),
        )]));
        assert!(
            validate(path, &valid, &tiny)
                .unwrap_err()
                .to_string()
                .contains("file exceeds")
        );
        assert!(validate("/nonexistent/lingarr-validation", &valid, &options).is_err());
    }
}
