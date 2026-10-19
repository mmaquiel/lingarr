use crate::{
    TranslationRequestService, TranslationTotals,
    chain::{Chain, check},
    job::percentage,
    options::Options,
    requests::{LineRecord, RunRegistration, is_active},
};
use lingarr_core::{LingarrError, Result, settings, translation::TranslateRequest};
use lingarr_db::{
    entities::{enums::TranslationStatus as Status, translation_requests as requests},
    request_events,
};
use lingarr_subtitles::{SubtitleDocument, SubtitleItem};
use lingarr_types::{
    enums::MediaType,
    translate::{ContentLine, ContentTranslationRequest},
};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use tokio_util::sync::CancellationToken;

/// A disconnected caller must not leave a visible, deduplicated active request.
/// Keep registration alive until the asynchronous terminal write has finished.
struct ContentRunGuard {
    service: TranslationRequestService,
    id: i32,
    cancel: CancellationToken,
    registration: Option<RunRegistration>,
}
impl Drop for ContentRunGuard {
    fn drop(&mut self) {
        let Some(registration) = self.registration.take() else {
            return;
        };
        self.cancel.cancel();
        let service = self.service.clone();
        let id = self.id;
        tokio::spawn(async move {
            let _registration = registration;
            let _guard = service.inner.gate.lock().await;
            let result: Result<()> = async {
                if let Some(row) = requests::Entity::find_by_id(id)
                    .one(&service.inner.deps.db)
                    .await
                    .map_err(LingarrError::database)?
                    && is_active(row.status)
                {
                    service
                        .set_status(
                            row,
                            Status::Cancelled,
                            Some(LingarrError::Cancelled.to_string()),
                            None,
                        )
                        .await?;
                }
                Ok(())
            }
            .await;
            if let Err(error) = result {
                tracing::error!(request_id = id, %error, "Failed to cancel disconnected content request");
            }
        });
    }
}

impl TranslationRequestService {
    /// Synchronous content translation (05 §7.7). Duplicate active requests return
    /// an empty array. Use `cancel(id)` on this same service to interrupt the call.
    /// Dropping the future cancels the run and asynchronously persists Cancelled.
    /// Errors are persisted and returned; the HTTP layer maps them to 500 `{error}`.
    pub async fn translate_content(
        &self,
        input: ContentTranslationRequest,
    ) -> Result<Vec<ContentLine>> {
        let media_id = match input.media_type {
            MediaType::Movie => self
                .inner
                .deps
                .media_sync
                .get_or_sync_movie(input.arr_media_id)
                .await
                .unwrap_or(0),
            MediaType::Episode => self
                .inner
                .deps
                .media_sync
                .get_or_sync_episode(input.arr_media_id)
                .await
                .unwrap_or(0),
            _ => {
                return Err(LingarrError::InvalidInput(
                    "Content translation requires Movie or Episode".into(),
                ));
            }
        };
        let cancel = CancellationToken::new();
        let (row, mut run_guard) = {
            let _guard = self.inner.gate.lock().await;
            let duplicate = requests::Entity::find()
                .filter(requests::Column::MediaId.eq(media_id))
                .filter(requests::Column::MediaType.eq(
                    lingarr_db::entities::enums::MediaType::from(input.media_type),
                ))
                .filter(requests::Column::Title.eq(&input.title))
                .filter(requests::Column::SourceLanguage.eq(&input.source_language))
                .filter(requests::Column::TargetLanguage.eq(&input.target_language))
                .filter(requests::Column::Status.is_in([Status::Pending, Status::InProgress]))
                .one(&self.inner.deps.db)
                .await
                .map_err(LingarrError::database)?;
            if duplicate.is_some() {
                return Ok(Vec::new());
            }
            let row = requests::ActiveModel {
                media_id: Set(Some(media_id)),
                title: Set(input.title.clone()),
                source_language: Set(input.source_language.clone()),
                target_language: Set(input.target_language.clone()),
                media_type: Set(input.media_type.into()),
                status: Set(Status::InProgress),
                ..Default::default()
            }
            .insert(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?;
            let run_guard = ContentRunGuard {
                service: self.clone(),
                id: row.id,
                cancel: cancel.clone(),
                registration: Some(self.register_token(row.id, cancel.clone())),
            };
            request_events::append(&self.inner.deps.db, row.id, Status::InProgress.into(), None)
                .await?;
            self.publish_active().await?;
            self.progress(&row, 0);
            (row, run_guard)
        };
        let result = self.content_run(&row, input, &cancel).await;
        if let Err(error) = &result {
            let _guard = self.inner.gate.lock().await;
            if let Ok(current) = self.row(row.id).await
                && is_active(current.status)
            {
                self.set_status(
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
        run_guard.registration.take();
        result
    }
    async fn content_run(
        &self,
        row: &requests::Model,
        input: ContentTranslationRequest,
        cancel: &CancellationToken,
    ) -> Result<Vec<ContentLine>> {
        check(cancel)?;
        let options = Options::read(self.inner.deps.settings.as_ref()).await?;
        let chain = Chain::new(
            self.inner.deps.factory.as_ref(),
            options.text(settings::SERVICE_TYPE),
            &row.source_language,
            &row.target_language,
        )?;
        let result = if options.flag(settings::USE_BATCH_TRANSLATION)
            && chain.has_batch()
            && input.lines.len() > 1
        {
            let mut doc = SubtitleDocument {
                items: input
                    .lines
                    .into_iter()
                    .map(|l| SubtitleItem {
                        position: l.position,
                        lines: vec![l.line.clone()],
                        plaintext_lines: vec![l.line],
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            self.translate_batch(row, &mut doc, &options, &chain, cancel, false)
                .await?;
            doc.items
                .into_iter()
                .map(|i| ContentLine {
                    position: i.position,
                    line: i.translated_lines.join(" "),
                })
                .collect::<Vec<_>>()
        } else {
            let mut result = Vec::new();
            let mut last_progress = -1;
            let count = input.lines.len();
            for (index, line) in input.lines.into_iter().enumerate() {
                check(cancel)?;
                let (text, service, pair) = if line.line.trim().is_empty() {
                    (String::new(), None, None)
                } else {
                    let (text, svc, pair) = chain
                        .line(
                            TranslateRequest::new(
                                &line.line,
                                &row.source_language,
                                &row.target_language,
                            ),
                            cancel,
                        )
                        .await?;
                    (text, Some(svc), Some(pair))
                };
                self.persist_line(
                    row,
                    LineRecord {
                        position: line.position,
                        source: line.line,
                        target: text.clone(),
                        service,
                        pair,
                        start: None,
                        end: None,
                    },
                    cancel,
                )
                .await?;
                result.push(ContentLine {
                    position: line.position,
                    line: text,
                });
                let percent = percentage(index + 1, count);
                if percent != last_progress {
                    self.progress(row, percent);
                    last_progress = percent;
                }
            }
            result
        };
        let _guard = self.inner.gate.lock().await;
        check(cancel)?;
        let current = self.row(row.id).await?;
        if !is_active(current.status) {
            return Err(LingarrError::Cancelled);
        }
        let totals = TranslationTotals {
            lines: result.len() as i64,
            characters: result
                .iter()
                .map(|l| l.line.encode_utf16().count() as i64)
                .sum(),
            media_type: row.media_type.into(),
            service: chain.primary().to_string(),
            source: row.source_language.clone(),
            target: row.target_language.clone(),
        };
        self.complete(current, None, totals).await?;
        Ok(result)
    }
}
