use crate::{chain::Chain, options::Options, *};
use futures::future::BoxFuture;
use lingarr_core::{
    LingarrError, Result,
    arr::FakeMediaSync,
    events::EventBus,
    jobs::{
        FakeJobQueue, JobContext, JobHandler, JobId, JobKind, JobStateReporter, TranslationJobArgs,
    },
    languages::LanguageCatalog,
    settings::{self, InMemorySettingsStore, ProviderId},
    translation::{
        BatchItem, BatchTranslationService, FakeTranslationService, LanguagePair, TranslateRequest,
        TranslationService, TranslationServiceFactory,
    },
};
use lingarr_db::{
    entities::{
        enums::TranslationStatus as DbStatus, episodes, movies, seasons, shows,
        translation_request_lines as lines, translation_requests as requests,
    },
    testing::test_databases,
};
use lingarr_languages::IcuLanguageCatalog;
use lingarr_media::{MediaService, ProcessFfmpegRunner};
use lingarr_subtitles::{SubtitleDocument, SubtitleItem};
use lingarr_types::{
    enums::{JobState, MatchTier, MediaType, TranslationStatus},
    events::Event,
    translate::{ContentLine, ContentTranslationRequest, FileTranslationRequest, ModelsResponse},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel, QueryFilter,
    Set,
};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

mod automation;
mod content_statistics;
mod lifecycle;
mod pipeline;
mod runtime;

#[derive(Default)]
struct Factory(HashMap<ProviderId, Arc<dyn TranslationService>>);
impl Factory {
    fn with(mut self, svc: Arc<dyn TranslationService>) -> Self {
        self.0.insert(svc.provider(), svc);
        self
    }
}
impl TranslationServiceFactory for Factory {
    fn create(&self, id: ProviderId) -> Arc<dyn TranslationService> {
        self.0
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Arc::new(FakeTranslationService::new(id).with_prefix("tr:")))
    }
}
struct Harness {
    service: TranslationRequestService,
    queue: Arc<FakeJobQueue>,
    settings: Arc<InMemorySettingsStore>,
    bus: EventBus,
    dir: TempDir,
}
impl Harness {
    fn new(
        db: &DatabaseConnection,
        settings: &[(&str, &str)],
        factory: Arc<dyn TranslationServiceFactory>,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bus = EventBus::default();
        let queue = Arc::new(FakeJobQueue::new());
        let settings = Arc::new(
            InMemorySettingsStore::new()
                .with(&[
                    (settings::SERVICE_TYPE, "[\"openai\"]"),
                    (settings::STRIP_SUBTITLE_FORMATTING, "false"),
                    (settings::PRESERVE_LINE_BREAKS, "false"),
                    (settings::FIX_OVERLAPPING_SUBTITLES, "false"),
                    (settings::ADD_TRANSLATOR_INFO, "false"),
                    (settings::SUBTITLE_VALIDATION_ENABLED, "false"),
                    (settings::USE_BATCH_TRANSLATION, "false"),
                    (settings::AI_CONTEXT_PROMPT_ENABLED, "false"),
                    (settings::REMOVE_LANGUAGE_TAG, "false"),
                    (settings::USE_SUBTITLE_TAGGING, "false"),
                ])
                .with(settings),
        );
        let languages: Arc<dyn LanguageCatalog> = Arc::new(IcuLanguageCatalog);
        let media = Arc::new(MediaService::new(
            languages.clone(),
            Arc::new(ProcessFfmpegRunner::default()),
            dir.path().join("cache"),
        ));
        let service = TranslationRequestService::new(PipelineDependencies {
            db: db.clone(),
            queue: queue.clone(),
            settings: settings.clone(),
            events: bus.clone(),
            factory,
            languages,
            media,
            media_sync: Arc::new(FakeMediaSync::new().with_movie(123, 7).with_episode(321, 8)),
            cache_root: dir.path().join("cache"),
        });
        Self {
            service,
            queue,
            settings,
            bus,
            dir,
        }
    }
    async fn create(&self, doc: &SubtitleDocument) -> i32 {
        let path = self
            .dir
            .path()
            .join(format!("Movie{}.en.srt", self.queue.enqueued().len()));
        let mut source = doc.clone();
        for i in &mut source.items {
            i.translated_lines = i.lines.clone();
        }
        lingarr_subtitles::write_subtitles(&path, &source, false).unwrap();
        self.service.create(file(path)).await.unwrap()
    }
    async fn run(&self, id: i32) -> Result<()> {
        let row = self.service.row(id).await?;
        let context = JobContext {
            job_id: JobId::from(row.job_id.unwrap()),
            job_type: JobKind::Translation.name().into(),
            attempt: 1,
            cancel: CancellationToken::new(),
            reporter: JobStateReporter::new(self.bus.clone(), JobKind::Translation.name()),
        };
        let reporter = context.reporter.clone();
        reporter.start();
        let result = TranslationJob::new(self.service.clone())
            .run(
                context,
                serde_json::to_value(TranslationJobArgs { request_id: id }).unwrap(),
            )
            .await;
        reporter.finish_with(&result);
        result
    }
    async fn individual(&self, doc: &mut SubtitleDocument) -> i32 {
        let id = self.create(doc).await;
        let row = self.service.row(id).await.unwrap();
        let options = Options::read(self.settings.as_ref()).await.unwrap();
        let chain = Chain::new(
            self.service.inner.deps.factory.as_ref(),
            options.text(settings::SERVICE_TYPE),
            "en",
            "nl",
        )
        .unwrap();
        self.service
            .translate_individual(&row, doc, &options, &chain, &CancellationToken::new())
            .await
            .unwrap();
        id
    }
    async fn batch(&self, doc: &mut SubtitleDocument) -> i32 {
        let id = self.create(doc).await;
        let row = self.service.row(id).await.unwrap();
        let options = Options::read(self.settings.as_ref()).await.unwrap();
        let chain = Chain::new(
            self.service.inner.deps.factory.as_ref(),
            options.text(settings::SERVICE_TYPE),
            "en",
            "nl",
        )
        .unwrap();
        self.service
            .translate_batch(&row, doc, &options, &chain, &CancellationToken::new(), true)
            .await
            .unwrap();
        id
    }
}
fn fake() -> Arc<FakeTranslationService> {
    Arc::new(FakeTranslationService::new(ProviderId::OpenAi).with_prefix("tr:"))
}
fn factory(svc: Arc<dyn TranslationService>) -> Arc<dyn TranslationServiceFactory> {
    Arc::new(Factory::default().with(svc))
}
fn file(path: PathBuf) -> FileTranslationRequest {
    FileTranslationRequest {
        media_id: 0,
        subtitle_path: path.to_string_lossy().into_owned(),
        subtitle_format: "ignored".into(),
        source_language: "en".into(),
        target_language: "nl".into(),
        media_type: MediaType::Movie,
    }
}
fn cue(position: i32, start: i64, end: i64, text: &[&str]) -> SubtitleItem {
    SubtitleItem {
        position,
        start_ms: start,
        end_ms: end,
        lines: text.iter().map(|s| (*s).into()).collect(),
        plaintext_lines: text
            .iter()
            .map(|s| lingarr_subtitles::remove_markup(s))
            .collect(),
        ..Default::default()
    }
}
fn doc(items: Vec<SubtitleItem>) -> SubtitleDocument {
    SubtitleDocument {
        items,
        ..Default::default()
    }
}
fn content(text: &[&str]) -> ContentTranslationRequest {
    ContentTranslationRequest {
        arr_media_id: 123,
        title: "Content".into(),
        source_language: "en".into(),
        target_language: "nl".into(),
        media_type: MediaType::Movie,
        lines: text
            .iter()
            .enumerate()
            .map(|(i, s)| ContentLine {
                position: i as i32 + 1,
                line: (*s).into(),
            })
            .collect(),
    }
}
fn drain(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<Event> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    events
}
async fn until_event(
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    predicate: impl Fn(&Event) -> bool,
) -> Event {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = rx.recv().await.unwrap();
            if predicate(&event) {
                return event;
            }
        }
    })
    .await
    .expect("expected event before timeout")
}
async fn movie(
    db: &DatabaseConnection,
    title: &str,
    path: Option<String>,
    name: Option<String>,
) -> movies::Model {
    movies::ActiveModel {
        radarr_id: Set(123),
        title: Set(title.into()),
        path: Set(path),
        file_name: Set(name),
        include_in_translation: Set(false),
        media_hash: Set(Some("old-hash".into())),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}
async fn episode(
    db: &DatabaseConnection,
    path: Option<String>,
    name: Option<String>,
) -> episodes::Model {
    let show = shows::ActiveModel {
        sonarr_id: Set(5),
        title: Set("Show".into()),
        path: Set("/shows".into()),
        include_in_translation: Set(false),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap();
    let season = seasons::ActiveModel {
        season_number: Set(2),
        show_id: Set(show.id),
        path: Set(path.clone()),
        include_in_translation: Set(false),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap();
    episodes::ActiveModel {
        sonarr_id: Set(9),
        episode_number: Set(3),
        title: Set("Episode".into()),
        season_id: Set(season.id),
        path: Set(path),
        file_name: Set(name),
        include_in_translation: Set(false),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

/// Core fake drives calls/failures/cancellation; this wrapper lets tests vary
/// response shape and match tier, which the core fake intentionally fixes.
struct ResponseService {
    fake: Arc<FakeTranslationService>,
    pair: Option<LanguagePair>,
    response: Option<String>,
    missing: bool,
}
impl TranslationService for ResponseService {
    fn provider(&self) -> ProviderId {
        self.fake.provider()
    }
    fn model_name(&self) -> BoxFuture<'_, Result<Option<String>>> {
        self.fake.model_name()
    }
    fn language_pair(&self, _: &str, _: &str) -> Option<LanguagePair> {
        self.pair.clone()
    }
    fn models(&self) -> BoxFuture<'_, Result<ModelsResponse>> {
        self.fake.models()
    }
    fn translate<'a>(
        &'a self,
        req: TranslateRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let text = self.fake.translate(req, cancel).await?;
            Ok(self.response.clone().unwrap_or(text))
        })
    }
    fn as_batch(&self) -> Option<&dyn BatchTranslationService> {
        Some(self)
    }
}
impl BatchTranslationService for ResponseService {
    fn translate_batch<'a>(
        &'a self,
        items: &'a [BatchItem],
        source: &'a str,
        target: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<std::collections::BTreeMap<i32, String>>> {
        Box::pin(async move {
            let mut result = self
                .fake
                .translate_batch(items, source, target, cancel)
                .await?;
            for text in result.values_mut() {
                if let Some(response) = &self.response {
                    *text = response.clone();
                }
            }
            if self.missing {
                result.clear();
            }
            Ok(result)
        })
    }
}
fn response(
    svc: Arc<FakeTranslationService>,
    text: Option<&str>,
    tier: MatchTier,
) -> Arc<ResponseService> {
    Arc::new(ResponseService {
        fake: svc,
        pair: Some(LanguagePair {
            source: "en".into(),
            target: "nl".into(),
            tier,
        }),
        response: text.map(str::to_owned),
        missing: false,
    })
}
