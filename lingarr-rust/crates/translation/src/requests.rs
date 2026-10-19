use crate::{StatisticsService, TranslationTotals, chain::check};
use chrono::Utc;
use lingarr_core::{
    LingarrError, Result,
    arr::MediaSync,
    events::EventBus,
    jobs::{JobId, JobKind, JobQueue, TranslationJobArgs},
    languages::LanguageCatalog,
    settings::{self, SettingsStore},
    translation::{LanguagePair, TranslationServiceFactory},
};
use lingarr_db::{
    entities::{
        enums::TranslationStatus as Status, episodes, movies, seasons, shows,
        translation_request_events as history, translation_request_lines as lines,
        translation_requests as requests,
    },
    request_events,
};
use lingarr_media::MediaService;
use lingarr_types::{
    enums::{MatchTier, MediaType},
    events::{Event, LineTranslated, RequestProgress},
    paging::{ListQuery, PagedResult},
    requests::{
        ActiveTranslation, TranslationRequest, TranslationRequestDetail, TranslationRequestEvent,
        TranslationRequestLine,
    },
    translate::{BulkTranslationRequest, FileTranslationRequest},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel, Order,
    PaginatorTrait, QueryFilter, QueryOrder, Set, SqliteTransactionMode, TransactionOptions,
    TransactionTrait,
    sea_query::{BinOper, Expr, Func, NullOrdering},
};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Application-owned handles. Share the queue used by the runner and one service
/// instance (or clones) across API, recovery, automation and job handlers.
pub struct PipelineDependencies {
    /// Migrated application database (SQLite or PostgreSQL).
    pub db: DatabaseConnection,
    /// The queue instance shared with JobRunner, so cancel reaches its workers.
    pub queue: Arc<dyn JobQueue>,
    /// Stored settings; pipeline flags are snapshotted once per translation.
    pub settings: Arc<dyn SettingsStore>,
    /// The bus exposed by the SSE endpoint.
    pub events: EventBus,
    /// Creates fresh provider instances for each request.
    pub factory: Arc<dyn TranslationServiceFactory>,
    /// Catalog shared with discovery and providers.
    pub languages: Arc<dyn LanguageCatalog>,
    /// Subtitle discovery for explicit bulk requests.
    pub media: Arc<MediaService>,
    /// Get-or-sync lookup of external ARR ids for content requests.
    pub media_sync: Arc<dyn MediaSync>,
    /// The same root passed to MediaService; embedded output maps back to media.
    pub cache_root: PathBuf,
}

pub(crate) struct Inner {
    pub deps: PipelineDependencies,
    pub gate: Mutex<()>,
    pub tokens: StdMutex<HashMap<i32, Arc<CancellationToken>>>,
}
/// Request lifecycle, content translation and restart recovery (05 §6–7).
/// Mutations serialize against job completion/removal. Persist-before-enqueue
/// means enqueue failures remain recoverable Pending rows (Q30).
#[derive(Clone)]
pub struct TranslationRequestService {
    pub(crate) inner: Arc<Inner>,
}
impl TranslationRequestService {
    /// Construct once, then clone for handlers, HTTP routes and automation.
    pub fn new(deps: PipelineDependencies) -> Self {
        Self {
            inner: Arc::new(Inner {
                deps,
                gate: Mutex::new(()),
                tokens: StdMutex::new(HashMap::new()),
            }),
        }
    }
    pub(crate) fn register_token(&self, id: i32, token: CancellationToken) -> RunRegistration {
        let token = Arc::new(token);
        self.inner.tokens.lock().unwrap().insert(id, token.clone());
        RunRegistration {
            inner: self.inner.clone(),
            id,
            token,
        }
    }
    /// Statistics facade over the same database.
    pub fn statistics(&self) -> StatisticsService {
        StatisticsService::new(self.inner.deps.db.clone())
    }
    pub(crate) async fn row(&self, id: i32) -> Result<requests::Model> {
        requests::Entity::find_by_id(id)
            .one(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?
            .ok_or_else(|| LingarrError::NotFound(format!("Translation request {id}")))
    }
    async fn title(&self, id: i32, kind: MediaType) -> Result<String> {
        let db = &self.inner.deps.db;
        match kind {
            MediaType::Movie => Ok(movies::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(LingarrError::database)?
                .map_or_else(|| "Unknown Movie".into(), |m| m.title)),
            MediaType::Episode => {
                if let Some(e) = episodes::Entity::find_by_id(id)
                    .one(db)
                    .await
                    .map_err(LingarrError::database)?
                    && let Some(s) = seasons::Entity::find_by_id(e.season_id)
                        .one(db)
                        .await
                        .map_err(LingarrError::database)?
                    && let Some(show) = shows::Entity::find_by_id(s.show_id)
                        .one(db)
                        .await
                        .map_err(LingarrError::database)?
                {
                    return Ok(format!(
                        "{} - S{:02}E{:02} - {}",
                        show.title, s.season_number, e.episode_number, e.title
                    ));
                }
                Ok("Unknown Episode".into())
            }
            _ => Err(LingarrError::InvalidInput("Unsupported media type".into())),
        }
    }
    /// Create a file request, or return the existing active request id.
    /// `subtitle_format` is accepted but dispatch uses the path extension (Q42).
    /// The returned id is the request id used in the HTTP `{jobId}` response.
    /// A queue error leaves the persisted Pending request for startup recovery.
    pub async fn create(&self, input: FileTranslationRequest) -> Result<i32> {
        let _guard = self.inner.gate.lock().await;
        self.create_locked(input).await
    }
    pub(crate) async fn create_locked(&self, input: FileTranslationRequest) -> Result<i32> {
        let title = self.title(input.media_id, input.media_type).await?;
        if let Some(row) = requests::Entity::find()
            .filter(requests::Column::SubtitleToTranslate.eq(&input.subtitle_path))
            .filter(requests::Column::TargetLanguage.eq(&input.target_language))
            .filter(active_filter())
            .order_by_asc(requests::Column::Id)
            .one(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?
        {
            return Ok(row.id);
        }
        let job_id = JobId::new();
        let row = requests::ActiveModel {
            job_id: Set(Some(job_id.to_string())),
            media_id: Set(Some(input.media_id)),
            title: Set(title),
            source_language: Set(input.source_language),
            target_language: Set(input.target_language),
            subtitle_to_translate: Set(Some(input.subtitle_path)),
            media_type: Set(input.media_type.into()),
            status: Set(Status::Pending),
            ..Default::default()
        }
        .insert(&self.inner.deps.db)
        .await
        .map_err(LingarrError::database)?;
        request_events::append(
            &self.inner.deps.db,
            row.id,
            Status::Pending.into(),
            Some("Pending".into()),
        )
        .await?;
        self.publish_active().await?;
        self.progress(&row, 0);
        self.enqueue(row.id, job_id).await?;
        Ok(row.id)
    }
    async fn enqueue(&self, id: i32, job_id: JobId) -> Result<()> {
        let request = JobKind::Translation
            .request()
            .with_id(job_id)
            .with_args(&TranslationJobArgs { request_id: id })?;
        self.inner.deps.queue.enqueue(request).await?;
        Ok(())
    }
    /// Create a new request from an existing file request, subject to active dedup.
    /// Missing row -> NotFound; content request -> InvalidInput (Q29).
    pub async fn retry(&self, id: i32) -> Result<i32> {
        let _guard = self.inner.gate.lock().await;
        let row = self.row(id).await?;
        let path = row.subtitle_to_translate.ok_or_else(|| {
            LingarrError::InvalidInput("Content requests cannot be retried".into())
        })?;
        self.create_locked(FileTranslationRequest {
            media_id: row.media_id.unwrap_or(0),
            subtitle_path: path,
            subtitle_format: String::new(),
            source_language: row.source_language,
            target_language: row.target_language,
            media_type: row.media_type.into(),
        })
        .await
    }
    /// Reuse a Failed/Cancelled/Interrupted file request and its persisted lines.
    /// Invalid status -> NotFound (02); content request -> InvalidInput.
    pub async fn resume(&self, id: i32) -> Result<()> {
        let _guard = self.inner.gate.lock().await;
        let row = self.row(id).await?;
        if !matches!(
            row.status,
            Status::Failed | Status::Cancelled | Status::Interrupted
        ) {
            return Err(LingarrError::NotFound(
                "Request cannot be resumed in its current state".into(),
            ));
        }
        if row.subtitle_to_translate.is_none() {
            return Err(LingarrError::InvalidInput(
                "Content requests cannot be resumed".into(),
            ));
        }
        self.resume_locked(row).await
    }
    async fn resume_locked(&self, row: requests::Model) -> Result<()> {
        if let Some(old) = &row.job_id {
            self.inner
                .deps
                .queue
                .cancel(&JobId::from(old.clone()))
                .await?;
        }
        let id = row.id;
        let job_id = JobId::new();
        let mut model = row.into_active_model();
        model.status = Set(Status::Pending);
        model.job_id = Set(Some(job_id.to_string()));
        model.error_message = Set(None);
        model.stack_trace = Set(None);
        model.completed_at = Set(None);
        let row = model
            .update(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?;
        request_events::append(
            &self.inner.deps.db,
            id,
            Status::Pending.into(),
            Some("Resumed".into()),
        )
        .await?;
        self.publish_active().await?;
        self.progress(&row, 0);
        self.enqueue(id, job_id).await
    }
    /// Call after queue.delete_orphaned_processing(), before workers/API traffic.
    /// File requests receive fresh ids; content requests become Interrupted.
    pub async fn recover(&self) -> Result<usize> {
        let _guard = self.inner.gate.lock().await;
        let rows = requests::Entity::find()
            .filter(active_filter())
            .order_by_asc(requests::Column::Id)
            .all(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?;
        let count = rows.len();
        for row in rows {
            if row.job_id.is_none() {
                self.set_status(
                    row,
                    Status::Interrupted,
                    Some("Translation was interrupted by restart".into()),
                    None,
                )
                .await?;
            } else {
                self.resume_locked(row).await?;
            }
        }
        self.publish_active().await?;
        Ok(count)
    }
    /// Cancel Pending/InProgress work, clear its media hash, and publish status.
    /// Missing row -> NotFound; final status -> InvalidInput (Q28, Q39).
    pub async fn cancel(&self, id: i32) -> Result<()> {
        let _guard = self.inner.gate.lock().await;
        let row = self.row(id).await?;
        if !is_active(row.status) {
            return Err(LingarrError::InvalidInput(
                "Only Pending or InProgress requests can be cancelled".into(),
            ));
        }
        self.cancel_locked(row).await
    }
    async fn cancel_locked(&self, row: requests::Model) -> Result<()> {
        if let Some(token) = self.inner.tokens.lock().unwrap().get(&row.id) {
            token.cancel();
        }
        if let Some(job_id) = &row.job_id {
            self.inner
                .deps
                .queue
                .cancel(&JobId::from(job_id.clone()))
                .await?;
        }
        self.clear_hash(&row).await?;
        self.set_status(
            row,
            Status::Cancelled,
            Some(LingarrError::Cancelled.to_string()),
            None,
        )
        .await?;
        Ok(())
    }
    /// Cancel active work first, then delete the request and its child rows (Q27).
    pub async fn remove(&self, id: i32) -> Result<()> {
        let _guard = self.inner.gate.lock().await;
        let row = self.row(id).await?;
        if is_active(row.status) {
            self.cancel_locked(row).await?;
        }
        requests::Entity::delete_by_id(id)
            .exec(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?;
        self.publish_active().await
    }
    /// Pending/InProgress media summaries in request-id order (03).
    pub async fn active(&self) -> Result<Vec<ActiveTranslation>> {
        Ok(requests::Entity::find()
            .filter(active_filter())
            .order_by_asc(requests::Column::Id)
            .all(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .map(|r| ActiveTranslation {
                media_id: r.media_id,
                media_type: r.media_type.into(),
                status: r.status.into(),
            })
            .collect())
    }
    /// Number of Pending/InProgress requests.
    pub async fn active_count(&self) -> Result<u64> {
        requests::Entity::find()
            .filter(active_filter())
            .count(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)
    }
    /// Broadcast the current active list, e.g. after external cleanup/recovery.
    pub async fn publish_active(&self) -> Result<()> {
        self.inner
            .deps
            .events
            .publish(Event::ActiveTranslations(self.active().await?));
        Ok(())
    }
    pub(crate) fn progress(&self, row: &requests::Model, progress: i32) {
        self.inner
            .deps
            .events
            .publish(Event::RequestProgress(RequestProgress {
                id: row.id,
                job_id: row.job_id.clone(),
                completed_at: row.completed_at,
                error_message: row.error_message.clone(),
                stack_trace: row.stack_trace.clone(),
                status: row.status.into(),
                progress,
            }));
    }
    pub(crate) async fn set_status(
        &self,
        row: requests::Model,
        status: Status,
        message: Option<String>,
        stack: Option<String>,
    ) -> Result<requests::Model> {
        let mut model = row.into_active_model();
        model.status = Set(status);
        model.error_message = Set(message.clone());
        model.stack_trace = Set(stack);
        if !is_active(status) {
            model.completed_at = Set(Some(Utc::now()));
        }
        let row = model
            .update(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?;
        request_events::append(&self.inner.deps.db, row.id, status.into(), message).await?;
        self.publish_active().await?;
        self.progress(&row, if status == Status::Completed { 100 } else { 0 });
        Ok(row)
    }
    pub(crate) async fn clear_hash(&self, row: &requests::Model) -> Result<()> {
        let Some(id) = row.media_id else {
            return Ok(());
        };
        match row.media_type.into() {
            MediaType::Movie => {
                movies::Entity::update_many()
                    .col_expr(
                        movies::Column::MediaHash,
                        sea_orm::sea_query::Expr::value(""),
                    )
                    .col_expr(
                        movies::Column::UpdatedAt,
                        sea_orm::sea_query::Expr::value(Utc::now()),
                    )
                    .filter(movies::Column::Id.eq(id))
                    .exec(&self.inner.deps.db)
                    .await
                    .map_err(LingarrError::database)?;
            }
            MediaType::Episode => {
                episodes::Entity::update_many()
                    .col_expr(
                        episodes::Column::MediaHash,
                        sea_orm::sea_query::Expr::value(""),
                    )
                    .col_expr(
                        episodes::Column::UpdatedAt,
                        sea_orm::sea_query::Expr::value(Utc::now()),
                    )
                    .filter(episodes::Column::Id.eq(id))
                    .exec(&self.inner.deps.db)
                    .await
                    .map_err(LingarrError::database)?;
            }
            _ => {}
        }
        Ok(())
    }
    /// Serialize completion against cancel/remove and atomically commit counters
    /// with Completed. The caller holds gate; cancelled/obsolete runs cannot win.
    pub(crate) async fn complete(
        &self,
        row: requests::Model,
        path: Option<String>,
        totals: TranslationTotals,
    ) -> Result<()> {
        let tx = self
            .inner
            .deps
            .db
            .begin_with_options(TransactionOptions {
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .map_err(LingarrError::database)?;
        StatisticsService::record_in(&tx, &totals).await?;
        let mut model = row.into_active_model();
        model.status = Set(Status::Completed);
        model.completed_at = Set(Some(Utc::now()));
        model.translated_subtitle = Set(path);
        let row = model.update(&tx).await.map_err(LingarrError::database)?;
        tx.commit().await.map_err(LingarrError::database)?;
        request_events::append(&self.inner.deps.db, row.id, Status::Completed.into(), None).await?;
        self.publish_active().await?;
        self.progress(&row, 100);
        Ok(())
    }
    pub(crate) async fn persist_line(
        &self,
        row: &requests::Model,
        item: LineRecord,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let _guard = self.inner.gate.lock().await;
        check(cancel)?;
        let current = self.row(row.id).await?;
        if !is_active(current.status) || current.job_id != row.job_id {
            return Err(LingarrError::Cancelled);
        }
        let fallback = item.pair.as_ref().filter(|p| p.tier != MatchTier::Exact);
        let model = lines::ActiveModel {
            translation_request_id: Set(row.id),
            position: Set(item.position),
            source: Set(item.source),
            target: Set(item.target),
            service: Set(item.service),
            start_time: Set(item.start),
            end_time: Set(item.end),
            matched_source: Set(fallback.map(|p| p.source.clone())),
            matched_target: Set(fallback.map(|p| p.target.clone())),
            tier: Set(fallback.map(|p| p.tier.into())),
            ..Default::default()
        }
        .insert(&self.inner.deps.db)
        .await
        .map_err(LingarrError::database)?;
        self.inner
            .deps
            .events
            .publish(Event::LineTranslated(LineTranslated {
                id: row.id,
                position: model.position,
                source: model.source,
                target: model.target,
                service: model.service,
                start_time: model.start_time,
                end_time: model.end_time,
                matched_source: model.matched_source,
                matched_target: model.matched_target,
                tier: model.tier.map(Into::into),
            }));
        Ok(())
    }
    /// Search titles and page by Title/CreatedAt/CompletedAt (02).
    /// Ascending means ascending for all columns (Q5); nulls always sort last
    /// (Q38). The HTTP route defaults an omitted ascending to true (02, decision 18).
    pub async fn list(&self, query: ListQuery) -> Result<PagedResult<TranslationRequest>> {
        let mut select = requests::Entity::find();
        if let Some(search) = query.search_query.filter(|s| !s.is_empty()) {
            use sea_orm::sea_query::ExprTrait;

            let escaped = search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            select = select.filter(
                Expr::expr(Func::lower(Expr::col(requests::Column::Title))).binary(
                    BinOper::Like,
                    Expr::expr(Func::lower(Expr::value(format!("%{escaped}%"))))
                        .binary(BinOper::Escape, Expr::value("\\")),
                ),
            );
        }
        let column = match query.order_by.as_deref() {
            Some("Title") => requests::Column::Title,
            Some("CompletedAt") => requests::Column::CompletedAt,
            _ => requests::Column::CreatedAt,
        };
        let order = if query.ascending {
            Order::Asc
        } else {
            Order::Desc
        };
        select = select
            .order_by_with_nulls(column, order.clone(), NullOrdering::Last)
            .order_by(requests::Column::Id, order);
        let page_size = query.page_size.max(1);
        let page_number = query.page_number.max(1);
        let pager = select.paginate(&self.inner.deps.db, page_size as u64);
        let total_count = pager.num_items().await.map_err(LingarrError::database)? as i64;
        let items = pager
            .fetch_page((page_number - 1) as u64)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .map(to_api)
            .collect();
        Ok(PagedResult {
            items,
            total_count,
            page_number,
            page_size,
        })
    }
    /// Request detail with chronological history and position-ordered lines.
    /// Progress is 100 for Completed and 0 otherwise (02).
    pub async fn get(&self, id: i32) -> Result<TranslationRequestDetail> {
        let r = to_api(self.row(id).await?);
        let events = history::Entity::find()
            .filter(history::Column::TranslationRequestId.eq(id))
            .order_by_asc(history::Column::CreatedAt)
            .order_by_asc(history::Column::Id)
            .all(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .map(|e| TranslationRequestEvent {
                id: e.id,
                status: e.status.into(),
                message: e.message,
                created_at: e.created_at,
            })
            .collect();
        let lines = lines::Entity::find()
            .filter(lines::Column::TranslationRequestId.eq(id))
            .order_by_asc(lines::Column::Position)
            .order_by_asc(lines::Column::Id)
            .all(&self.inner.deps.db)
            .await
            .map_err(LingarrError::database)?
            .into_iter()
            .map(|l| TranslationRequestLine {
                position: l.position,
                source: l.source,
                target: l.target,
                service: l.service,
                start_time: l.start_time,
                end_time: l.end_time,
            })
            .collect();
        Ok(TranslationRequestDetail {
            id: r.id,
            job_id: r.job_id,
            media_id: r.media_id,
            title: r.title,
            source_language: r.source_language,
            target_language: r.target_language,
            subtitle_to_translate: r.subtitle_to_translate,
            translated_subtitle: r.translated_subtitle,
            media_type: r.media_type,
            status: r.status,
            completed_at: r.completed_at,
            error_message: r.error_message,
            stack_trace: r.stack_trace,
            created_at: r.created_at,
            updated_at: r.updated_at,
            progress: if r.status == lingarr_types::enums::TranslationStatus::Completed {
                100
            } else {
                0
            },
            events,
            lines,
        })
    }
    /// Discover subtitles for explicit Movie/Show selections, ignoring include
    /// flags. Returns created/deduplicated request ids; HTTP returns empty 200.
    /// Source and existing-target comparisons use catalog normalization (Q25).
    pub async fn bulk(&self, input: BulkTranslationRequest) -> Result<Vec<i32>> {
        if !matches!(input.media_type, MediaType::Movie | MediaType::Show) {
            return Err(LingarrError::InvalidInput(
                "Bulk requires Movie or Show".into(),
            ));
        }
        let settings = self
            .inner
            .deps
            .settings
            .get_many(&[settings::SOURCE_LANGUAGES, settings::IGNORE_CAPTIONS])
            .await?;
        let source = settings::parse_languages(
            settings
                .get(settings::SOURCE_LANGUAGES)
                .map(String::as_str)
                .unwrap_or(""),
        );
        let ignore = settings
            .get(settings::IGNORE_CAPTIONS)
            .map(String::as_str)
            .unwrap_or("");
        let mut media = BTreeMap::new();
        for id in input.media_ids {
            match input.media_type {
                MediaType::Movie => {
                    if let Some(row) = movies::Entity::find_by_id(id)
                        .one(&self.inner.deps.db)
                        .await
                        .map_err(LingarrError::database)?
                        && let Some(path) = row.path
                    {
                        media.insert(
                            row.id,
                            (path, row.file_name.unwrap_or_default(), MediaType::Movie),
                        );
                    }
                }
                MediaType::Show => {
                    for season in seasons::Entity::find()
                        .filter(seasons::Column::ShowId.eq(id))
                        .order_by_asc(seasons::Column::Id)
                        .all(&self.inner.deps.db)
                        .await
                        .map_err(LingarrError::database)?
                    {
                        let Some(path) = season.path.filter(|p| !p.is_empty()) else {
                            continue;
                        };
                        for e in episodes::Entity::find()
                            .filter(episodes::Column::SeasonId.eq(season.id))
                            .order_by_asc(episodes::Column::Id)
                            .all(&self.inner.deps.db)
                            .await
                            .map_err(LingarrError::database)?
                        {
                            if e.path.as_ref().is_some_and(|p| !p.is_empty())
                                && e.file_name.as_ref().is_some_and(|p| !p.is_empty())
                            {
                                media.insert(
                                    e.id,
                                    (path.clone(), e.file_name.unwrap(), MediaType::Episode),
                                );
                            }
                        }
                    }
                }
                _ => {
                    return Err(LingarrError::InvalidInput(
                        "Bulk requires Movie or Show".into(),
                    ));
                }
            }
        }
        let mut ids = Vec::new();
        let target = self
            .inner
            .deps
            .languages
            .normalize(&input.target_language)
            .unwrap_or_else(|| input.target_language.to_lowercase());
        for (id, (path, name, kind)) in media {
            let subtitles = self
                .inner
                .deps
                .media
                .subtitles_for_media(&path, &name)
                .await?;
            if let Some(selected) = self
                .inner
                .deps
                .media
                .select_source_subtitle(&subtitles, &source, ignore)
            {
                if selected.available_languages.contains(&target) {
                    continue;
                }
                ids.push(
                    self.create(FileTranslationRequest {
                        media_id: id,
                        subtitle_path: selected.subtitle.path,
                        subtitle_format: selected.subtitle.format,
                        source_language: selected.source_language,
                        target_language: input.target_language.clone(),
                        media_type: kind,
                    })
                    .await?,
                );
            }
        }
        Ok(ids)
    }
}
pub(crate) struct LineRecord {
    pub position: i32,
    pub source: String,
    pub target: String,
    pub service: Option<String>,
    pub pair: Option<LanguagePair>,
    pub start: Option<i32>,
    pub end: Option<i32>,
}
pub(crate) fn is_active(status: Status) -> bool {
    matches!(status, Status::Pending | Status::InProgress)
}
fn active_filter() -> sea_orm::sea_query::SimpleExpr {
    requests::Column::Status.is_in([Status::Pending, Status::InProgress])
}
fn to_api(r: requests::Model) -> TranslationRequest {
    TranslationRequest {
        id: r.id,
        job_id: r.job_id,
        media_id: r.media_id,
        title: r.title,
        source_language: r.source_language,
        target_language: r.target_language,
        subtitle_to_translate: r.subtitle_to_translate,
        translated_subtitle: r.translated_subtitle,
        media_type: r.media_type.into(),
        status: r.status.into(),
        completed_at: r.completed_at,
        error_message: r.error_message,
        stack_trace: r.stack_trace,
        created_at: r.created_at,
        updated_at: r.updated_at,
    }
}

/// Drop-safe removal, including aborted HTTP requests and forced worker shutdown.
/// A finishing old run must never remove a resumed run's cancellation token.
pub(crate) struct RunRegistration {
    inner: Arc<Inner>,
    id: i32,
    token: Arc<CancellationToken>,
}
impl Drop for RunRegistration {
    fn drop(&mut self) {
        let mut tokens = self.inner.tokens.lock().unwrap();
        if tokens
            .get(&self.id)
            .is_some_and(|current| Arc::ptr_eq(current, &self.token))
        {
            tokens.remove(&self.id);
        }
    }
}
