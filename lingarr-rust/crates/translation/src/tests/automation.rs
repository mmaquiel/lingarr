use super::*;
use crate::{
    automation::{LibrarySync, recurring::*, wire_jobs},
    processor::MediaSubtitleProcessor,
    webhooks::WebhookJob,
};
use chrono::Utc;
use lingarr_core::{
    arr::{FakeMediaSyncCall, MediaSync},
    jobs::{JobQueue, WebhookJobArgs},
    settings::{SettingChanged, SettingsStore},
};
use lingarr_db::entities::{
    enums::JobState as DbJobState, jobs, translation_request_events as history,
};
use lingarr_integrations::SyncSummary;
use lingarr_jobs::{DbJobQueue, HandlerRegistry, JobRunner, RunnerConfig};
use lingarr_types::webhook::*;
use sea_orm::{PaginatorTrait, QueryOrder};
use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
struct SyncFake {
    calls: Mutex<Vec<&'static str>>,
    fail: AtomicBool,
}
impl LibrarySync for SyncFake {
    fn movies(&self) -> BoxFuture<'_, Result<SyncSummary>> {
        self.run("movies")
    }
    fn shows(&self) -> BoxFuture<'_, Result<SyncSummary>> {
        self.run("shows")
    }
}
impl SyncFake {
    fn run(&self, kind: &'static str) -> BoxFuture<'_, Result<SyncSummary>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(kind);
            if self.fail.load(Ordering::SeqCst) {
                Err(LingarrError::Internal("sync fixture failed".into()))
            } else {
                Ok(SyncSummary {
                    configured: true,
                    inserted: 3,
                    updated: 2,
                    removed: 1,
                    ..Default::default()
                })
            }
        })
    }
}
fn harness(db: &DatabaseConnection) -> Harness {
    Harness::new(
        db,
        &[
            (settings::SOURCE_LANGUAGES, "[{\"code\":\"en\"}]"),
            (settings::TARGET_LANGUAGES, "[{\"code\":\"ro\"}]"),
            (settings::IGNORE_CAPTIONS, "true"),
            (settings::AUTOMATION_ENABLED, "true"),
            (settings::TRANSLATION_CYCLE, "true"),
            (settings::MAX_TRANSLATIONS_PER_RUN, "1"),
            (settings::MOVIE_AGE_THRESHOLD, "48"),
            (settings::SHOW_AGE_THRESHOLD, "48"),
        ],
        factory(fake()),
    )
}
async fn seed(db: &DatabaseConnection, h: &Harness, name: &str) -> movies::Model {
    let path = h.dir.path().join(name);
    std::fs::create_dir_all(&path).unwrap();
    let count = movies::Entity::find().count(db).await.unwrap() as i32;
    movies::ActiveModel {
        radarr_id: Set(100 + count),
        title: Set(name.into()),
        path: Set(Some(path.to_string_lossy().into())),
        file_name: Set(Some("Movie".into())),
        media_hash: Set(Some("old-hash".into())),
        include_in_translation: Set(true),
        date_added: Set(Some(Utc::now() - chrono::Duration::hours(100))),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}
fn sidecars(row: &movies::Model, names: &[&str]) {
    for name in names {
        std::fs::write(
            Path::new(row.path.as_ref().unwrap()).join(name),
            "1\n00:00:01,000 --> 00:00:02,000\nhello\n",
        )
        .unwrap();
    }
}
async fn process(h: &Harness, row: &movies::Model) -> bool {
    MediaSubtitleProcessor::new(h.service.clone())
        .process(row.id, MediaType::Movie, &CancellationToken::new())
        .await
        .unwrap()
}
async fn hash(db: &DatabaseConnection, id: i32) -> Option<String> {
    movies::Entity::find_by_id(id)
        .one(db)
        .await
        .unwrap()
        .unwrap()
        .media_hash
}
fn registry(h: &Harness, sync: Arc<SyncFake>) -> HandlerRegistry {
    let registry = HandlerRegistry::new();
    wire_jobs(
        h.service.clone(),
        Arc::new(DbJobQueue::new(h.service.inner.deps.db.clone())),
        sync,
        &registry,
    );
    registry
}
// Emulate the runner contract; production JobRunner owns reporting, not handlers (Q40).
async fn run(
    registry: &HandlerRegistry,
    kind: JobKind,
    args: serde_json::Value,
    h: &Harness,
    cancel: CancellationToken,
) -> (Result<()>, Vec<JobState>) {
    let mut rx = h.bus.subscribe();
    let reporter = JobStateReporter::new(h.bus.clone(), kind.name());
    reporter.start();
    let result = registry
        .get(kind.name())
        .unwrap()
        .run(
            JobContext {
                job_id: JobId::new(),
                job_type: kind.name().into(),
                attempt: 1,
                cancel,
                reporter: reporter.clone(),
            },
            args,
        )
        .await;
    reporter.finish_with(&result);
    let states = drain(&mut rx)
        .into_iter()
        .filter_map(|e| {
            if let Event::JobStateUpdated(s) = e {
                Some(s.state)
            } else {
                None
            }
        })
        .collect();
    (result, states)
}
async fn automatic(registry: &HandlerRegistry, h: &Harness) {
    let (result, states) = run(
        registry,
        JobKind::AutomatedTranslation,
        serde_json::Value::Null,
        h,
        CancellationToken::new(),
    )
    .await;
    result.unwrap();
    assert_eq!(states, [JobState::Processing, JobState::Succeeded]);
}
async fn all_requests(db: &DatabaseConnection) -> Vec<requests::Model> {
    requests::Entity::find()
        .order_by_asc(requests::Column::Id)
        .all(db)
        .await
        .unwrap()
}

// 05 §5 steps 1–6: every early exit, including memoized misses.
#[tokio::test]
async fn processor_missing_fields_empty_subtitles_empty_languages_and_no_source() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        for (i, field) in ["path", "name", "empty"].iter().enumerate() {
            let row = seed(&db, &h, &format!("missing{i}")).await;
            let mut changed = row.clone().into_active_model();
            if *field == "path" {
                changed.path = Set(None);
            }
            if *field == "name" {
                changed.file_name = Set(None);
            }
            changed.update(db.db()).await.unwrap();
            assert!(!process(&h, &row).await);
            assert_eq!(hash(&db, row.id).await.as_deref(), Some("old-hash"));
        }
        for (i, sources, targets) in [
            (0, "[]", "[{\"code\":\"ro\"}]"),
            (1, "[{\"code\":\"en\"}]", "[]"),
            (2, "[{\"code\":\"de\"}]", "[{\"code\":\"ro\"}]"),
        ] {
            let row = seed(&db, &h, &format!("languages{i}")).await;
            sidecars(&row, &["Movie.en.srt"]);
            h.settings
                .set(settings::SOURCE_LANGUAGES, sources)
                .await
                .unwrap();
            h.settings
                .set(settings::TARGET_LANGUAGES, targets)
                .await
                .unwrap();
            assert!(!process(&h, &row).await);
            let expected = lingarr_core::hash::media_hash(
                &[Path::new(row.path.as_ref().unwrap())
                    .join("Movie.en.srt")
                    .to_string_lossy()],
                &settings::parse_languages(sources),
                &settings::parse_languages(targets),
                "true",
            );
            assert_eq!(hash(&db, row.id).await, Some(expected));
            assert!(!process(&h, &row).await);
        }
        assert!(h.queue.enqueued().is_empty());
        db.close().await.unwrap();
    }
}
// 05 §5 steps 4,7; Q25. C#: ProcessMedia_AllTargetLanguagesExist_ShouldReturnFalseAndNotCreateRequest.
#[tokio::test]
async fn regional_target_source_aliases_and_unchanged_hash() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        h.settings
            .set(settings::SOURCE_LANGUAGES, "[{\"code\":\"eng\"}]")
            .await
            .unwrap();
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"pt-BR\"}]")
            .await
            .unwrap();
        let row = seed(&db, &h, "regional").await;
        sidecars(&row, &["Movie.en.srt", "Movie.pt-br.srt"]);
        assert!(!process(&h, &row).await);
        let saved = hash(&db, row.id).await;
        assert_ne!(saved.as_deref(), Some("old-hash"));
        // Removing targets from disk changes the path hash and initiates work.
        std::fs::remove_file(Path::new(row.path.as_ref().unwrap()).join("Movie.pt-br.srt"))
            .unwrap();
        assert!(process(&h, &row).await);
        assert!(!process(&h, &row).await);
        assert_eq!(h.queue.enqueued().len(), 1);
        assert_eq!(all_requests(&db).await[0].target_language, "pt-br");
        let row = seed(&db, &h, "regional-source").await;
        sidecars(&row, &["Movie.pt-br.srt"]);
        h.settings
            .set(settings::SOURCE_LANGUAGES, "[{\"code\":\"pt-BR\"}]")
            .await
            .unwrap();
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"ro\"}]")
            .await
            .unwrap();
        assert!(process(&h, &row).await);
        assert_eq!(
            all_requests(&db).await.last().unwrap().source_language,
            "pt-br"
        );
        db.close().await.unwrap();
    }
}
// 05 §3.4, §5 steps 6,8,10; ported C# CaptionHandlingTests originals named below.
#[tokio::test]
async fn caption_selection_and_target_caption_skip() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let cases: &[(&str, &[&str], &str, bool, &str)] = &[
            // ProcessMedia_WithForcedSubtitleOnly_ShouldProcessWhenIgnoreCaptionsTrue
            (
                "forced-existing",
                &["Movie.en.forced.srt", "Movie.ro.srt"],
                "true",
                false,
                "",
            ),
            // ProcessMedia_WithBothForcedAndRegularSubtitles_ShouldPreferRegularWhenIgnoreCaptionsTrue
            (
                "regular",
                &["Movie.en.forced.srt", "Movie.en.srt"],
                "true",
                true,
                "Movie.en.srt",
            ),
            // ProcessMedia_WithHiSubtitleOnly_ShouldProcessWhenIgnoreCaptionsTrue
            ("hi", &["Movie.en.hi.srt"], "true", true, "Movie.en.hi.srt"),
            // ProcessMedia_WithForcedSubtitle_ShouldAlwaysProcessWhenIgnoreCaptionsFalse
            (
                "forced",
                &["Movie.en.forced.srt"],
                "false",
                true,
                "Movie.en.forced.srt",
            ),
            // ProcessMedia_WithSdhSubtitle_ShouldProcessWhenIgnoreCaptionsTrue
            (
                "sdh",
                &["Movie.en.sdh.srt"],
                "true",
                true,
                "Movie.en.sdh.srt",
            ),
            // ProcessMedia_WithCcSubtitle_ShouldProcessWhenIgnoreCaptionsTrue
            ("cc", &["Movie.en.cc.srt"], "true", true, "Movie.en.cc.srt"),
            // ProcessMedia_WithAllCaptionTypes_ShouldPreferNonCaption
            (
                "all",
                &[
                    "Movie.en.forced.srt",
                    "Movie.en.hi.srt",
                    "Movie.en.sdh.srt",
                    "Movie.en.cc.srt",
                    "Movie.en.srt",
                ],
                "true",
                true,
                "Movie.en.srt",
            ),
            (
                "target-caption",
                &["Movie.en.srt", "Movie.ro.forced.srt"],
                "true",
                false,
                "",
            ),
        ];
        for (name, files, ignore, expected, selected) in cases {
            let row = seed(&db, &h, name).await;
            sidecars(&row, files);
            h.settings
                .set(settings::IGNORE_CAPTIONS, ignore)
                .await
                .unwrap();
            // The missing French target proves step 8 skips all targets.
            h.settings
                .set(
                    settings::TARGET_LANGUAGES,
                    if *name == "target-caption" {
                        "[{\"code\":\"ro\"},{\"code\":\"fr\"}]"
                    } else {
                        "[{\"code\":\"ro\"}]"
                    },
                )
                .await
                .unwrap();
            assert_eq!(process(&h, &row).await, *expected, "{name}");
            if *expected {
                assert!(
                    all_requests(&db)
                        .await
                        .last()
                        .unwrap()
                        .subtitle_to_translate
                        .as_ref()
                        .unwrap()
                        .ends_with(selected)
                );
            }
            assert_ne!(hash(&db, row.id).await.as_deref(), Some("old-hash"));
        }
        db.close().await.unwrap();
    }
}
// 05 §3.4, §5; C# SubtitleFormatTests and LanguageHandlingTests originals.
#[tokio::test]
async fn subtitle_formats_first_match_and_hindi() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        for (name, files, source, selected) in [
            // ProcessMedia_WithAssFormat_ShouldProcess
            ("ass", vec!["Movie.en.ass"], "en", "Movie.en.ass"),
            // ProcessMedia_WithSsaFormat_ShouldProcess
            ("ssa", vec!["Movie.en.ssa"], "en", "Movie.en.ssa"),
            // ProcessMedia_WithMultipleFormats_ShouldProcessAll (first match only)
            (
                "multi",
                vec!["Movie.en.ass", "Movie.en.ssa", "Movie.en.srt"],
                "en",
                "Movie.en.srt",
            ),
            // ProcessMedia_WithHindiLanguage_ShouldProcessCorrectly
            ("hindi", vec!["Movie.hi.srt"], "hi", "Movie.hi.srt"),
        ] {
            let row = seed(&db, &h, name).await;
            sidecars(&row, &files);
            h.settings
                .set(
                    settings::SOURCE_LANGUAGES,
                    &format!("[{{\"code\":\"{source}\"}}]"),
                )
                .await
                .unwrap();
            assert!(process(&h, &row).await);
            let requests = all_requests(&db).await;
            let request = requests.last().unwrap();
            assert!(
                request
                    .subtitle_to_translate
                    .as_ref()
                    .unwrap()
                    .ends_with(selected)
            );
            assert_eq!(request.source_language, source);
            assert!(!process(&h, &row).await);
        }
        assert_eq!(h.queue.enqueued().len(), 4);
        db.close().await.unwrap();
    }
}
// 05 §5 step 9, Q25/Q26: ported C# DuplicateTranslationTests originals below.
#[tokio::test]
async fn processor_request_guard_status_media_type_and_partial_targets() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        for (name, status, expected) in [
            // ProcessMedia_WithPendingRequest_ShouldNotCreateDuplicate
            ("pending", DbStatus::Pending, false),
            // ProcessMedia_WithInProgressRequest_ShouldNotCreateDuplicate
            ("progress", DbStatus::InProgress, false),
            // ProcessMedia_WithCompletedRequest_ShouldNotCreateDuplicate
            ("completed", DbStatus::Completed, false),
            // ProcessMedia_WithFailedRequest_ShouldCreateNewRequest
            ("failed", DbStatus::Failed, true),
            // ProcessMedia_WithCancelledRequest_ShouldCreateNewRequest
            ("cancelled", DbStatus::Cancelled, true),
            ("interrupted", DbStatus::Interrupted, true),
        ] {
            let row = seed(&db, &h, name).await;
            sidecars(&row, &["Movie.en.srt"]);
            requests::ActiveModel {
                media_id: Set(Some(row.id)),
                title: Set(name.into()),
                source_language: Set("en".into()),
                target_language: Set("RO".into()),
                media_type: Set(MediaType::Movie.into()),
                status: Set(status),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
            assert_eq!(process(&h, &row).await, expected, "{name}");
        }
        // ProcessMedia_PartialDuplicate_ShouldOnlyCreateMissingLanguages
        let row = seed(&db, &h, "partial").await;
        sidecars(&row, &["Movie.en.srt"]);
        h.settings
            .set(
                settings::TARGET_LANGUAGES,
                "[{\"code\":\"fr\"},{\"code\":\"de\"}]",
            )
            .await
            .unwrap();
        requests::ActiveModel {
            media_id: Set(Some(row.id)),
            title: Set("partial".into()),
            source_language: Set("en".into()),
            target_language: Set("fr".into()),
            media_type: Set(MediaType::Movie.into()),
            status: Set(DbStatus::Pending),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        // An episode with the same integer id cannot suppress the movie's German target.
        requests::ActiveModel {
            media_id: Set(Some(row.id)),
            title: Set("other type".into()),
            source_language: Set("en".into()),
            target_language: Set("de".into()),
            media_type: Set(MediaType::Episode.into()),
            status: Set(DbStatus::Completed),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        assert!(process(&h, &row).await);
        assert_eq!(
            all_requests(&db).await.last().unwrap().target_language,
            "de"
        );
        assert_eq!(h.queue.enqueued().len(), 4);
        db.close().await.unwrap();
    }
}
// 05 §5, Q26/Q39: failed and cancelled requests reset the media hash.
#[tokio::test]
async fn processor_hash_resets_after_failure_and_cancellation() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let row = seed(&db, &h, "reset").await;
        sidecars(&row, &["Movie.en.srt"]);
        assert!(process(&h, &row).await);
        let id = all_requests(&db).await.last().unwrap().id;
        h.service.cancel(id).await.unwrap();
        assert!(hash(&db, row.id).await.as_deref().is_none_or(str::is_empty));
        assert!(process(&h, &row).await);
        let id = all_requests(&db).await.last().unwrap().id;
        std::fs::remove_file(Path::new(row.path.as_ref().unwrap()).join("Movie.en.srt")).unwrap();
        assert!(h.run(id).await.is_err());
        assert!(hash(&db, row.id).await.as_deref().is_none_or(str::is_empty));
        db.close().await.unwrap();
    }
}
// 04 §Automated translation, Q12/Q40: disabled and non-true flags finish once.
#[tokio::test]
async fn automated_disabled_bad_budget_and_cycle_flip() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let row = seed(&db, &h, "disabled").await;
        sidecars(&row, &["Movie.en.srt"]);
        for disabled in ["false", "TRUE", "garbage"] {
            h.settings
                .set(settings::AUTOMATION_ENABLED, disabled)
                .await
                .unwrap();
            automatic(&registry, &h).await;
            assert_eq!(
                h.settings
                    .get(settings::TRANSLATION_CYCLE)
                    .await
                    .unwrap()
                    .as_deref(),
                Some("true")
            );
            assert!(h.queue.enqueued().is_empty());
        }
        h.settings
            .set(settings::AUTOMATION_ENABLED, "true")
            .await
            .unwrap();
        for (budget, expected) in [("oops", "false"), ("0", "true"), ("-1", "false")] {
            h.settings
                .set(settings::MAX_TRANSLATIONS_PER_RUN, budget)
                .await
                .unwrap();
            automatic(&registry, &h).await;
            assert_eq!(
                h.settings
                    .get(settings::TRANSLATION_CYCLE)
                    .await
                    .unwrap()
                    .as_deref(),
                Some(expected)
            );
            assert!(h.queue.enqueued().is_empty());
        }
        db.close().await.unwrap();
    }
}
// 04 §Automated translation; movies/shows share budget; indexes survive handler calls.
#[tokio::test]
async fn automated_budget_alternation_and_rotation_persist() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let mut rows = Vec::new();
        for i in 0..3 {
            let row = seed(&db, &h, &format!("rotation{i}")).await;
            sidecars(&row, &["Movie.en.srt"]);
            rows.push(row);
        }
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[0].media_id, Some(rows[0].id));
        // A new target makes the first item eligible again; rotation must still pick #2.
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"de\"}]")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[1].media_id, Some(rows[1].id));
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"fr\"}]")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[2].media_id, Some(rows[2].id));
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"pt\"}]")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[3].media_id, Some(rows[0].id));
        // Only one movie left included; phase two receives the remaining slot.
        for row in &rows[1..] {
            let mut m = row.clone().into_active_model();
            m.include_in_translation = Set(false);
            m.update(db.db()).await.unwrap();
        }
        let path = h.dir.path().join("episodes");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("Episode.en.srt"), "subtitle").unwrap();
        let e = episode(
            &db,
            Some(path.to_string_lossy().into()),
            Some("Episode".into()),
        )
        .await;
        include_episode(&db, &e, Some(0)).await;
        h.settings
            .set(settings::MAX_TRANSLATIONS_PER_RUN, "2")
            .await
            .unwrap();
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"nl\"}]")
            .await
            .unwrap();
        h.settings
            .set(settings::TRANSLATION_CYCLE, "true")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        let requests = all_requests(&db).await;
        assert_eq!(requests.len(), 6);
        assert_eq!(requests[4].media_type, MediaType::Movie.into());
        assert_eq!(requests[5].media_type, MediaType::Episode.into());
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"es\"}]")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        let requests = all_requests(&db).await;
        assert_eq!(requests[6].media_type, MediaType::Episode.into());
        assert_eq!(requests[7].media_type, MediaType::Movie.into());
        db.close().await.unwrap();
    }
}
async fn include_episode(db: &DatabaseConnection, e: &episodes::Model, threshold: Option<i32>) {
    let mut model = e.clone().into_active_model();
    model.include_in_translation = Set(true);
    model.date_added = Set(Some(Utc::now() - chrono::Duration::hours(100)));
    model.update(db).await.unwrap();
    let season = seasons::Entity::find_by_id(e.season_id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    let show_id = season.show_id;
    let mut season = season.into_active_model();
    season.include_in_translation = Set(true);
    season.update(db).await.unwrap();
    let mut show = shows::Entity::find_by_id(show_id)
        .one(db)
        .await
        .unwrap()
        .unwrap()
        .into_active_model();
    show.include_in_translation = Set(true);
    show.translation_age_threshold = Set(threshold);
    show.update(db).await.unwrap();
}
fn video(path: &Path, name: &str, hours: u64) {
    let path = path.join(format!("{name}.mp4"));
    std::fs::write(&path, "media").unwrap();
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(hours * 3600))
        .unwrap();
}
// 04 §Automated translation, Q11. C#: ProcessMovies_ScansPastInitialWindowWhenEarlyItemsTooNew.
#[tokio::test]
async fn automated_scans_past_fresh_movies_and_uses_video_mtime() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let mut rows = Vec::new();
        for (i, age) in [1, 2, 80].into_iter().enumerate() {
            let row = seed(&db, &h, &format!("age{i}")).await;
            sidecars(&row, &["Movie.en.srt"]);
            video(Path::new(row.path.as_ref().unwrap()), "Movie", age);
            rows.push(row);
        }
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[0].media_id, Some(rows[2].id));
        // Per-movie override allows fresh item; old date_added alone did not.
        let mut row = rows[0].clone().into_active_model();
        row.translation_age_threshold = Set(Some(0));
        row.update(db.db()).await.unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[1].media_id, Some(rows[0].id));
        // No media file falls back to date_added, and missing both dates is skipped.
        let fallback = seed(&db, &h, "fallback").await;
        sidecars(&fallback, &["Movie.en.srt"]);
        let unknown = seed(&db, &h, "unknown").await;
        sidecars(&unknown, &["Movie.en.srt"]);
        let mut unknown = unknown.into_active_model();
        unknown.date_added = Set(None);
        unknown.update(db.db()).await.unwrap();
        h.settings
            .set(settings::MAX_TRANSLATIONS_PER_RUN, "10")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(
            all_requests(&db).await.last().unwrap().media_id,
            Some(fallback.id)
        );
        db.close().await.unwrap();
    }
}
// 04 §Automated translation, Q11: show override and inclusion of every ancestor.
#[tokio::test]
async fn automated_episode_threshold_and_include_guards() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let path = h.dir.path().join("show");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("Episode.en.srt"), "subtitle").unwrap();
        video(&path, "Episode", 1);
        let e = episode(
            &db,
            Some(path.to_string_lossy().into()),
            Some("Episode".into()),
        )
        .await;
        include_episode(&db, &e, None).await;
        automatic(&registry, &h).await;
        assert!(h.queue.enqueued().is_empty());
        include_episode(&db, &e, Some(0)).await;
        // Turn off each include flag independently, then restore.
        let season = seasons::Entity::find_by_id(e.season_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        for level in 0..3 {
            if level == 0 {
                let mut m = e.clone().into_active_model();
                m.include_in_translation = Set(false);
                m.update(db.db()).await.unwrap();
            }
            if level == 1 {
                let mut m = season.clone().into_active_model();
                m.include_in_translation = Set(false);
                m.update(db.db()).await.unwrap();
            }
            if level == 2 {
                let mut m = shows::Entity::find_by_id(season.show_id)
                    .one(db.db())
                    .await
                    .unwrap()
                    .unwrap()
                    .into_active_model();
                m.include_in_translation = Set(false);
                m.update(db.db()).await.unwrap();
            }
            automatic(&registry, &h).await;
            assert!(h.queue.enqueued().is_empty());
            include_episode(&db, &e, Some(0)).await;
        }
        automatic(&registry, &h).await;
        assert_eq!(
            all_requests(&db).await[0].media_type,
            MediaType::Episode.into()
        );
        db.close().await.unwrap();
    }
}
// 04 §Webhook processing; Q35: only Download/import/upgrade is enqueued.
#[tokio::test]
async fn webhook_filters_events_and_preserves_minimal_catalogue_arguments() {
    let queue = FakeJobQueue::new();
    for event in [
        None,
        Some("Test"),
        Some("Grab"),
        Some("Rename"),
        Some("Delete"),
        Some("Health"),
    ] {
        assert!(
            WebhookJob::enqueue_radarr(
                &queue,
                &RadarrWebhookPayload {
                    event_type: event.map(str::to_owned),
                    ..Default::default()
                }
            )
            .await
            .unwrap()
            .is_none()
        );
        assert!(
            WebhookJob::enqueue_sonarr(
                &queue,
                &SonarrWebhookPayload {
                    event_type: event.map(str::to_owned),
                    ..Default::default()
                }
            )
            .await
            .unwrap()
            .is_none()
        );
    }
    assert!(queue.enqueued().is_empty());
    assert!(
        WebhookJob::enqueue_radarr(
            &queue,
            &RadarrWebhookPayload {
                event_type: Some("Download".into()),
                ..Default::default()
            }
        )
        .await
        .is_err()
    );
    assert!(
        WebhookJob::enqueue_sonarr(
            &queue,
            &SonarrWebhookPayload {
                event_type: Some("Download".into()),
                series: Some(SonarrWebhookSeries {
                    id: 1,
                    title: "x".into()
                }),
                episodes: Some(vec![])
            }
        )
        .await
        .is_err()
    );
    let radarr = RadarrWebhookPayload {
        event_type: Some("Download".into()),
        movie: Some(RadarrWebhookMovie {
            id: 123,
            title: "ignored snapshot".into(),
        }),
    };
    WebhookJob::enqueue_radarr(&queue, &radarr)
        .await
        .unwrap()
        .unwrap();
    let sonarr = SonarrWebhookPayload {
        event_type: Some("Download".into()),
        series: Some(SonarrWebhookSeries {
            id: 10,
            title: "ignored".into(),
        }),
        episodes: Some(vec![
            SonarrWebhookEpisode { id: 20 },
            SonarrWebhookEpisode { id: 21 },
        ]),
    };
    WebhookJob::enqueue_sonarr(&queue, &sonarr)
        .await
        .unwrap()
        .unwrap();
    // 02 §Webhooks: skip an invalid episode id while preserving valid episodes.
    let mixed_episodes = SonarrWebhookPayload {
        event_type: Some("Download".into()),
        series: Some(SonarrWebhookSeries {
            id: 11,
            title: "mixed".into(),
        }),
        episodes: Some(vec![
            SonarrWebhookEpisode { id: 5 },
            SonarrWebhookEpisode { id: 0 },
        ]),
    };
    WebhookJob::enqueue_sonarr(&queue, &mixed_episodes)
        .await
        .unwrap()
        .unwrap();
    let no_valid_episodes = SonarrWebhookPayload {
        episodes: Some(vec![SonarrWebhookEpisode { id: 0 }]),
        ..mixed_episodes.clone()
    };
    assert!(
        WebhookJob::enqueue_sonarr(&queue, &no_valid_episodes)
            .await
            .is_err()
    );
    let queued = queue.enqueued();
    assert_eq!(
        queued[0].1.args,
        serde_json::json!({"source":"radarr","movieId":123})
    );
    assert_eq!(
        queued[1].1.args,
        serde_json::json!({"source":"sonarr","seriesId":10,"episodeIds":[20,21]})
    );
    assert_eq!(
        queued[2].1.args,
        serde_json::json!({"source":"sonarr","seriesId":11,"episodeIds":[5]})
    );
    for (_, request) in queued {
        assert_eq!(request.queue, JobKind::Webhook.queue());
        assert_eq!(request.max_attempts, 4);
        assert_eq!(request.lock.unwrap().timeout, Duration::from_secs(120));
    }
}
// Refresh imports even when no local row exists.
#[tokio::test]
async fn webhook_refresh_processes_download_and_unknown_media_finishes() {
    for db in test_databases().await.unwrap() {
        let mut h = harness(&db);
        let m = seed(&db, &h, "webhook").await;
        sidecars(&m, &["Movie.en.srt"]);
        let path = h.dir.path().join("episode");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("Episode.en.srt"), "subtitle").unwrap();
        let e = episode(
            &db,
            Some(path.to_string_lossy().into()),
            Some("Episode".into()),
        )
        .await;
        let sync = Arc::new(
            FakeMediaSync::new()
                .with_movie(900, m.id)
                .with_episode(901, e.id),
        );
        h.service = service_with(&h, h.queue.clone(), sync.clone());
        let registry = registry(&h, Arc::new(SyncFake::default()));
        for args in [
            WebhookJobArgs::Radarr { movie_id: 900 },
            WebhookJobArgs::Sonarr {
                series_id: 1,
                episode_ids: vec![901, 902],
            },
            WebhookJobArgs::Radarr { movie_id: 999 },
        ] {
            let (result, states) = run(
                &registry,
                JobKind::Webhook,
                serde_json::to_value(args).unwrap(),
                &h,
                CancellationToken::new(),
            )
            .await;
            result.unwrap();
            assert_eq!(states, [JobState::Processing, JobState::Succeeded]);
        }
        assert_eq!(
            sync.calls(),
            [
                FakeMediaSyncCall::RefreshMovie(900),
                FakeMediaSyncCall::RefreshEpisodes(1, vec![901, 902]),
                FakeMediaSyncCall::RefreshMovie(999)
            ]
        );
        assert_eq!(all_requests(&db).await.len(), 2);
        let (result, states) = run(
            &registry,
            JobKind::Webhook,
            serde_json::json!({"source":"bad"}),
            &h,
            CancellationToken::new(),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(states, [JobState::Processing, JobState::Failed]);
        db.close().await.unwrap();
    }
}
fn service_with(
    h: &Harness,
    queue: Arc<dyn JobQueue>,
    sync: Arc<dyn MediaSync>,
) -> TranslationRequestService {
    let deps = &h.service.inner.deps;
    TranslationRequestService::new(PipelineDependencies {
        db: deps.db.clone(),
        queue,
        settings: deps.settings.clone(),
        events: deps.events.clone(),
        factory: deps.factory.clone(),
        languages: deps.languages.clone(),
        media: deps.media.clone(),
        media_sync: sync,
        cache_root: deps.cache_root.clone(),
    })
}
// 04 §Execution model retries; Q40: the real runner makes four attempts, one final each.
#[tokio::test]
async fn webhook_runner_retries_three_times_and_reports_each_attempt_once() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        // Known ARR id resolving to a missing local row forces a processor error.
        let sync = Arc::new(FakeMediaSync::new().with_movie(123, 9876));
        let service = service_with(&h, queue.clone(), sync.clone());
        let registry = HandlerRegistry::new();
        wire_jobs(
            service,
            queue.clone(),
            Arc::new(SyncFake::default()),
            &registry,
        );
        let mut rx = h.bus.subscribe();
        let id = queue
            .enqueue(
                JobKind::Webhook
                    .request()
                    .with_args(&WebhookJobArgs::Radarr { movie_id: 123 })
                    .unwrap(),
            )
            .await
            .unwrap();
        let stop = CancellationToken::new();
        let runner = JobRunner::new(db.db().clone(), queue.clone(), registry, h.bus.clone(), 1)
            .with_config(RunnerConfig {
                idle_poll: Duration::from_millis(5),
                scheduler_interval: Duration::from_secs(600),
                retry_base_delay: Duration::from_millis(1),
                ..Default::default()
            })
            .start(stop.clone());
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if queue.job_state(&id).await.unwrap() == Some(JobState::Failed) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        stop.cancel();
        runner.await.unwrap();
        let row = jobs::Entity::find_by_id(id.to_string())
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.attempt, 4);
        assert_eq!(row.max_attempts, 4);
        assert!(row.error.unwrap().contains("9876"));
        assert_eq!(sync.calls().len(), 4);
        let states: Vec<_> = drain(&mut rx)
            .into_iter()
            .filter_map(|e| {
                if let Event::JobStateUpdated(s) = e {
                    Some(s.state)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(states, [JobState::Processing, JobState::Failed].repeat(4));
        db.close().await.unwrap();
    }
}
// 04 §Job catalogue, Q26/Q33: final-status and completion-based retention; cascades.
#[tokio::test]
async fn cleanup_final_rows_cascades_jobs_retention_and_cache_pruning() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let old = Utc::now() - chrono::Duration::days(9);
        let now = Utc::now();
        let mut removed = Vec::new();
        let mut retained = Vec::new();
        for (status, completed, updated, delete) in [
            (DbStatus::Pending, Some(old), old, false),
            (DbStatus::InProgress, Some(old), old, false),
            (DbStatus::Completed, Some(old), now, true),
            (DbStatus::Failed, Some(old), old, true),
            (DbStatus::Cancelled, Some(old), old, true),
            (DbStatus::Interrupted, None, old, true),
            (DbStatus::Completed, Some(now), old, false),
            (DbStatus::Failed, None, now, false),
        ] {
            let row = requests::ActiveModel {
                title: Set("retention".into()),
                source_language: Set("en".into()),
                target_language: Set("ro".into()),
                media_type: Set(MediaType::Movie.into()),
                status: Set(status),
                completed_at: Set(completed),
                created_at: Set(old),
                updated_at: Set(updated),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
            requests::Entity::update_many()
                .col_expr(
                    requests::Column::CreatedAt,
                    sea_orm::sea_query::Expr::value(old),
                )
                .col_expr(
                    requests::Column::UpdatedAt,
                    sea_orm::sea_query::Expr::value(updated),
                )
                .filter(requests::Column::Id.eq(row.id))
                .exec(db.db())
                .await
                .unwrap();
            if delete {
                removed.push(row.id);
            } else {
                retained.push(row.id);
            }
            lines::ActiveModel {
                translation_request_id: Set(row.id),
                position: Set(1),
                source: Set("hello".into()),
                target: Set("salut".into()),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
            lingarr_db::request_events::append(
                db.db(),
                row.id,
                status.into(),
                Some("fixture".into()),
            )
            .await
            .unwrap();
        }
        let mut removed_jobs = Vec::new();
        let mut retained_jobs = Vec::new();
        for (i, state, finish, delete) in [
            (0, DbJobState::Enqueued, Some(old), false),
            (1, DbJobState::Processing, Some(old), false),
            (2, DbJobState::Succeeded, Some(old), true),
            (3, DbJobState::Failed, Some(old), true),
            (4, DbJobState::Cancelled, Some(old), true),
            (5, DbJobState::Succeeded, Some(now), false),
        ] {
            let id = format!("retention{i}");
            jobs::ActiveModel {
                id: Set(id.clone()),
                job_type: Set("fixture".into()),
                queue: Set("system".into()),
                args: Set("null".into()),
                state: Set(state),
                attempt: Set(1),
                max_attempts: Set(1),
                run_at: Set(old),
                finished_at: Set(finish),
                created_at: Set(old),
                updated_at: Set(old),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
            if delete {
                removed_jobs.push(id);
            } else {
                retained_jobs.push(id);
            }
        }
        let source = h.dir.path().join("cache-source");
        std::fs::create_dir_all(&source).unwrap();
        let cache = h
            .dir
            .path()
            .join("cache")
            .join(source.strip_prefix("/").unwrap());
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(source.join("Live.mkv"), "stub").unwrap();
        std::fs::write(cache.join("Live.en.srt"), "live").unwrap();
        std::fs::write(cache.join("Orphan.en.srt"), "orphan").unwrap();
        let (result, states) = run(
            &registry,
            JobKind::Cleanup,
            serde_json::Value::Null,
            &h,
            CancellationToken::new(),
        )
        .await;
        result.unwrap();
        assert_eq!(states, [JobState::Processing, JobState::Succeeded]);
        for id in removed {
            assert!(
                requests::Entity::find_by_id(id)
                    .one(db.db())
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                lines::Entity::find()
                    .filter(lines::Column::TranslationRequestId.eq(id))
                    .count(db.db())
                    .await
                    .unwrap(),
                0
            );
            assert_eq!(
                history::Entity::find()
                    .filter(history::Column::TranslationRequestId.eq(id))
                    .count(db.db())
                    .await
                    .unwrap(),
                0
            );
        }
        for id in retained {
            assert!(
                requests::Entity::find_by_id(id)
                    .one(db.db())
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        for id in removed_jobs {
            assert!(
                jobs::Entity::find_by_id(id)
                    .one(db.db())
                    .await
                    .unwrap()
                    .is_none()
            );
        }
        for id in retained_jobs {
            assert!(
                jobs::Entity::find_by_id(id)
                    .one(db.db())
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        assert!(cache.join("Live.en.srt").exists());
        assert!(!cache.join("Orphan.en.srt").exists());
        db.close().await.unwrap();
    }
}
// 04 §StatisticsJob; Q10/Q40: sidecars only, season prefix skip, replace inventory.
#[tokio::test]
async fn statistics_recompute_and_missing_directory_has_one_failed_final() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let row = seed(&db, &h, "statistics").await;
        sidecars(&row, &["Movie.en.srt", "Movie.ro.ass"]);
        std::fs::write(
            Path::new(row.path.as_ref().unwrap()).join("Movie.mkv"),
            "embedded is not counted",
        )
        .unwrap();
        let path = h.dir.path().join("seasons");
        std::fs::create_dir_all(path.join("nested")).unwrap();
        std::fs::write(path.join("Episode.fr.ssa"), "sidecar").unwrap();
        std::fs::write(path.join("nested/Episode.de.srt"), "sidecar").unwrap();
        let e = episode(
            &db,
            Some(path.to_string_lossy().into()),
            Some("Episode".into()),
        )
        .await;
        let s = seasons::Entity::find_by_id(e.season_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        seasons::ActiveModel {
            season_number: Set(3),
            show_id: Set(s.show_id),
            path: Set(Some(path.join("nested").to_string_lossy().into())),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        h.service
            .statistics()
            .record(&TranslationTotals {
                lines: 2,
                characters: 5,
                media_type: MediaType::Movie,
                service: "openai".into(),
                source: "en".into(),
                target: "ro".into(),
            })
            .await
            .unwrap();
        h.service
            .statistics()
            .update_inventory(999, 999, 999, [("obsolete".into(), 999)].into())
            .await
            .unwrap();
        let (result, states) = run(
            &registry,
            JobKind::Statistics,
            serde_json::Value::Null,
            &h,
            CancellationToken::new(),
        )
        .await;
        result.unwrap();
        assert_eq!(states, [JobState::Processing, JobState::Succeeded]);
        let stats = h.service.statistics().get().await.unwrap();
        assert_eq!(
            (
                stats.total_movies,
                stats.total_episodes,
                stats.total_subtitles
            ),
            (1, 1, 4)
        );
        assert_eq!(
            stats.subtitles_by_language,
            [
                ("en".into(), 1),
                ("ro".into(), 1),
                ("fr".into(), 1),
                ("de".into(), 1)
            ]
            .into()
        );
        assert_eq!(stats.language_pairs["en:ro"], 1);
        assert_eq!(stats.total_files_translated, 1);
        let missing = seed(&db, &h, "missing-dir").await;
        std::fs::remove_dir(missing.path.unwrap()).unwrap();
        let (result, states) = run(
            &registry,
            JobKind::Statistics,
            serde_json::Value::Null,
            &h,
            CancellationToken::new(),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(states, [JobState::Processing, JobState::Failed]);
        let stats = h.service.statistics().get().await.unwrap();
        assert_eq!(stats.total_subtitles, 4);
        assert_eq!(stats.total_movies, 2);
        db.close().await.unwrap();
    }
}
// 04 §Job catalogue; Q40: success, failure and cancellation across every handler.
#[tokio::test]
async fn wiring_sync_summaries_and_all_handler_outcomes() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let sync = Arc::new(SyncFake::default());
        let registry = registry(&h, sync.clone());
        for kind in JobKind::ALL {
            assert!(registry.get(kind.name()).is_some());
        }
        for kind in [JobKind::SyncMovie, JobKind::SyncShow] {
            let (result, states) = run(
                &registry,
                kind,
                serde_json::Value::Null,
                &h,
                CancellationToken::new(),
            )
            .await;
            result.unwrap();
            assert_eq!(states, [JobState::Processing, JobState::Succeeded]);
        }
        sync.fail.store(true, Ordering::SeqCst);
        for kind in [JobKind::SyncMovie, JobKind::SyncShow] {
            let (result, states) = run(
                &registry,
                kind,
                serde_json::Value::Null,
                &h,
                CancellationToken::new(),
            )
            .await;
            assert!(result.is_err());
            assert_eq!(states, [JobState::Processing, JobState::Failed]);
        }
        assert_eq!(
            *sync.calls.lock().unwrap(),
            ["movies", "shows", "movies", "shows"]
        );
        for kind in JobKind::ALL
            .into_iter()
            .filter(|k| *k != JobKind::Translation)
        {
            let token = CancellationToken::new();
            token.cancel();
            let args = if kind == JobKind::Webhook {
                serde_json::to_value(WebhookJobArgs::Radarr { movie_id: 1 }).unwrap()
            } else {
                serde_json::Value::Null
            };
            let (result, states) = run(&registry, kind, args, &h, token).await;
            assert!(result.unwrap_err().is_cancelled());
            assert_eq!(states, [JobState::Processing, JobState::Cancelled]);
        }
        // Cache prune failure propagates instead of leaving Cleanup Processing.
        std::fs::write(h.dir.path().join("cache"), "not a directory").unwrap();
        let (result, states) = run(
            &registry,
            JobKind::Cleanup,
            serde_json::Value::Null,
            &h,
            CancellationToken::new(),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(states, [JobState::Processing, JobState::Failed]);
        db.close().await.unwrap();
    }
}
// 04 §Recurring registrations/Setting reactions, Q13/Q34: persistent UTC and off removal.
#[tokio::test]
async fn recurring_startup_changes_utc_and_automation_on_off() {
    for db in test_databases().await.unwrap() {
        let queue = DbJobQueue::new(db.db().clone());
        let settings = InMemorySettingsStore::new().with(&[
            (settings::MOVIE_SCHEDULE, "1 2 * * *"),
            (settings::SHOW_SCHEDULE, "2 3 * * *"),
            (settings::TRANSLATION_SCHEDULE, "3 4 * * *"),
            (settings::MAX_TRANSLATIONS_PER_RUN, "10"),
            (settings::AUTOMATION_ENABLED, "true"),
        ]);
        assert!(register_recurring(&settings, &queue).await.is_empty());
        let list = queue.list_recurring().await.unwrap();
        assert_eq!(list.len(), 5);
        for job in list {
            assert_eq!(job.time_zone, "UTC");
            let kind = JobKind::from_name(&job.job_type).unwrap();
            assert_eq!(job.queue, kind.queue());
            let expected = match kind {
                JobKind::SyncMovie => "1 2 * * *",
                JobKind::SyncShow => "2 3 * * *",
                JobKind::AutomatedTranslation => "3 4 * * *",
                JobKind::Statistics => "0 0 * * *",
                JobKind::Cleanup => "0 0 * * 0",
                _ => unreachable!(),
            };
            assert_eq!(job.cron, expected);
        }
        let changes = settings
            .set(settings::AUTOMATION_ENABLED, "false")
            .await
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>();
        assert!(
            recurring_settings_changed(&settings, &queue, &changes)
                .await
                .is_empty()
        );
        assert_eq!(queue.list_recurring().await.unwrap().len(), 4);
        settings
            .set(settings::AUTOMATION_ENABLED, "true")
            .await
            .unwrap();
        assert!(register_recurring(&settings, &queue).await.is_empty());
        settings
            .set(settings::AUTOMATION_ENABLED, "false")
            .await
            .unwrap();
        assert!(register_recurring(&settings, &queue).await.is_empty());
        assert_eq!(queue.list_recurring().await.unwrap().len(), 4); // remove stale startup registration
        let fake_queue = FakeJobQueue::new();
        let changes = vec![
            SettingChanged {
                key: settings::MOVIE_SCHEDULE.into(),
                previous: "old".into(),
            },
            SettingChanged {
                key: settings::SHOW_SCHEDULE.into(),
                previous: "old".into(),
            },
        ];
        assert!(
            recurring_settings_changed(&settings, &fake_queue, &changes)
                .await
                .is_empty()
        );
        assert_eq!(fake_queue.list_recurring().await.unwrap().len(), 2);
        assert_eq!(
            fake_queue
                .calls()
                .iter()
                .filter(|c| matches!(c, lingarr_core::jobs::FakeJobCall::AddOrUpdateRecurring(_)))
                .count(),
            2
        );
        let before = fake_queue.calls().len();
        assert!(
            recurring_settings_changed(&settings, &fake_queue, &[])
                .await
                .is_empty()
        );
        assert_eq!(fake_queue.calls().len(), before);
        settings.set(settings::SHOW_SCHEDULE, "").await.unwrap();
        assert!(
            recurring_settings_changed(&settings, &fake_queue, &changes)
                .await
                .is_empty()
        );
        assert_eq!(fake_queue.calls().len(), before + 1); // valid movie remains independent of empty show
        db.close().await.unwrap();
    }
}
// 04 §Startup sequence/Setting reactions: Q13/Q34 registrations fail independently.
#[tokio::test]
async fn recurring_bad_movie_cron_does_not_block_other_jobs_or_setting_groups() {
    for db in test_databases().await.unwrap() {
        let queue = DbJobQueue::new(db.db().clone());
        let settings = InMemorySettingsStore::new().with(&[
            (settings::MOVIE_SCHEDULE, "every day"),
            (settings::SHOW_SCHEDULE, "2 3 * * *"),
            (settings::TRANSLATION_SCHEDULE, "3 4 * * *"),
            (settings::MAX_TRANSLATIONS_PER_RUN, "10"),
            (settings::AUTOMATION_ENABLED, "true"),
        ]);
        let failures = register_recurring(&settings, &queue).await;
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].job, JobKind::SyncMovie.name());
        let recurring = queue.list_recurring().await.unwrap();
        let registered: Vec<_> = recurring.iter().map(|job| job.job_type.as_str()).collect();
        assert!(!registered.contains(&JobKind::SyncMovie.name()));
        for kind in [
            JobKind::SyncShow,
            JobKind::AutomatedTranslation,
            JobKind::Cleanup,
            JobKind::Statistics,
        ] {
            assert!(registered.contains(&kind.name()), "{kind:?}");
        }

        let changes = vec![
            SettingChanged {
                key: settings::MOVIE_SCHEDULE.into(),
                previous: "valid".into(),
            },
            SettingChanged {
                key: settings::SHOW_SCHEDULE.into(),
                previous: "old".into(),
            },
            SettingChanged {
                key: settings::AUTOMATION_ENABLED.into(),
                previous: "false".into(),
            },
        ];
        let failures = recurring_settings_changed(&settings, &queue, &changes).await;
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].job, JobKind::SyncMovie.name());
        let recurring = queue.list_recurring().await.unwrap();
        let registered: Vec<_> = recurring.iter().map(|job| job.job_type.as_str()).collect();
        for kind in [
            JobKind::SyncShow,
            JobKind::AutomatedTranslation,
            JobKind::Cleanup,
            JobKind::Statistics,
        ] {
            assert!(registered.contains(&kind.name()), "{kind:?}");
        }

        settings.set(settings::MOVIE_SCHEDULE, "").await.unwrap();
        assert!(register_recurring(&settings, &queue).await.is_empty());
        let movie = queue
            .list_recurring()
            .await
            .unwrap()
            .into_iter()
            .find(|job| job.job_type == JobKind::SyncMovie.name())
            .unwrap();
        assert_eq!(
            movie.cron,
            settings::default_value(settings::MOVIE_SCHEDULE).unwrap()
        );
        db.close().await.unwrap();
    }
}
// 05 §5 hash resets; 04 §Setting reactions: both inventories, every inclusion flag.
#[tokio::test]
async fn source_language_reaction_resets_movie_and_episode_hashes() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let row = seed(&db, &h, "reset-all").await;
        sidecars(&row, &["Movie.en.srt"]);
        let e = episode(&db, None, None).await;
        let mut model = e.clone().into_active_model();
        model.media_hash = Set(Some("episode-hash".into()));
        model.update(db.db()).await.unwrap();
        MediaSubtitleProcessor::new(h.service.clone())
            .reset_hashes()
            .await
            .unwrap();
        assert!(hash(&db, row.id).await.is_none());
        assert!(
            episodes::Entity::find_by_id(e.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .media_hash
                .is_none()
        );
        assert!(process(&h, &row).await);
        db.close().await.unwrap();
    }
}
// 04 §Automated translation: separate episode rotation survives runs and wraps.
#[tokio::test]
async fn automated_episode_rotation_and_date_added_fallback() {
    for db in test_databases().await.unwrap() {
        let h = harness(&db);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        let path = h.dir.path().join("episodes");
        std::fs::create_dir_all(&path).unwrap();
        for name in ["Episode", "Second"] {
            std::fs::write(path.join(format!("{name}.en.srt")), "sidecar").unwrap();
        }
        let first = episode(
            &db,
            Some(path.to_string_lossy().into()),
            Some("Episode".into()),
        )
        .await;
        include_episode(&db, &first, None).await;
        let second = episodes::ActiveModel {
            sonarr_id: Set(101),
            episode_number: Set(4),
            title: Set("Second".into()),
            path: Set(first.path.clone()),
            file_name: Set(Some("Second".into())),
            season_id: Set(first.season_id),
            include_in_translation: Set(true),
            date_added: Set(Some(Utc::now() - chrono::Duration::hours(100))),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[0].media_id, Some(first.id));
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"fr\"}]")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[1].media_id, Some(second.id));
        h.settings
            .set(settings::TARGET_LANGUAGES, "[{\"code\":\"de\"}]")
            .await
            .unwrap();
        automatic(&registry, &h).await;
        assert_eq!(all_requests(&db).await[2].media_id, Some(first.id));
        db.close().await.unwrap();
    }
}
// A Radarr import also works for a previously absent movie.
#[tokio::test]
async fn webhook_missing_movie_imports_through_integrations() {
    use lingarr_integrations::{ArrMediaSync, IntegrationClient};
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path},
    };
    for db in test_databases().await.unwrap() {
        let mut h = harness(&db);
        let server = MockServer::start().await;
        h.settings
            .set(settings::RADARR_URL, &server.uri())
            .await
            .unwrap();
        h.settings
            .set_encrypted(settings::RADARR_API_KEY, "fixture-key")
            .await
            .unwrap();
        let dir = h.dir.path().join("download");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Movie.en.srt"), "sidecar").unwrap();
        Mock::given(method("GET")).and(path("/api/v3/movie/123")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id":123,"title":"Imported","added":"2020-01-01T00:00:00Z","hasFile":true,"movieFile":{"path":dir.join("Movie.mp4").to_string_lossy()}
        }))).expect(1).mount(&server).await;
        let sync = Arc::new(ArrMediaSync::new(
            db.db().clone(),
            h.settings.clone(),
            IntegrationClient::http_client().unwrap(),
        ));
        h.service = service_with(&h, h.queue.clone(), sync.clone());
        let registry = HandlerRegistry::new();
        wire_jobs(
            h.service.clone(),
            Arc::new(DbJobQueue::new(db.db().clone())),
            sync,
            &registry,
        );
        assert_eq!(movies::Entity::find().count(db.db()).await.unwrap(), 0);
        let (result, states) = run(
            &registry,
            JobKind::Webhook,
            serde_json::to_value(WebhookJobArgs::Radarr { movie_id: 123 }).unwrap(),
            &h,
            CancellationToken::new(),
        )
        .await;
        result.unwrap();
        assert_eq!(states, [JobState::Processing, JobState::Succeeded]);
        assert_eq!(movies::Entity::find().count(db.db()).await.unwrap(), 1);
        assert_eq!(all_requests(&db).await[0].title, "Imported");
        assert_eq!(h.queue.enqueued().len(), 1);
        server.verify().await;
        db.close().await.unwrap();
    }
}
#[tokio::test]
async fn webhook_refreshes_indexed_media_and_queues_embedded_ass() {
    use lingarr_integrations::{ArrMediaSync, IntegrationClient};
    use lingarr_media::{FfmpegError, FfmpegRunner, SubtitleStream};
    use serde_json::json;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

    struct EmbeddedAss;
    impl FfmpegRunner for EmbeddedAss {
        fn probe<'a>(
            &'a self,
            _: &'a Path,
        ) -> BoxFuture<'a, std::result::Result<Vec<SubtitleStream>, FfmpegError>> {
            Box::pin(async {
                Ok(vec![SubtitleStream {
                    index: 1,
                    codec: "ass".into(),
                    language: "eng".into(),
                }])
            })
        }

        fn extract<'a>(
            &'a self,
            _: &'a Path,
            _: u32,
            output: &'a Path,
        ) -> BoxFuture<'a, std::result::Result<(), FfmpegError>> {
            Box::pin(async move { Ok(tokio::fs::write(output, "extracted ASS").await?) })
        }
    }

    for db in test_databases().await.unwrap() {
        let mut h = harness(&db);
        let server = MockServer::start().await;
        for (url, key) in [
            (settings::RADARR_URL, settings::RADARR_API_KEY),
            (settings::SONARR_URL, settings::SONARR_API_KEY),
        ] {
            h.settings.set(url, &server.uri()).await.unwrap();
            h.settings.set_encrypted(key, "fixture-key").await.unwrap();
        }

        let old_movie = seed(&db, &h, "indexed-movie").await;
        let old_episode = episode(&db, Some("old-path".into()), Some("Old".into())).await;
        let season = seasons::Entity::find_by_id(old_episode.season_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        let show = shows::Entity::find_by_id(season.show_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();

        let dir = h.dir.path().join("import");
        std::fs::create_dir(&dir).unwrap();
        for name in [
            "ImportedMovie.mkv",
            "ImportedEpisode.mkv",
            "OtherEpisode.mkv",
        ] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let other_id = old_episode.sonarr_id + 1;
        let movie = json!({
            "id": old_movie.radarr_id, "title": "Imported Movie", "added": "2020-01-01T00:00:00Z",
            "hasFile": true, "movieFile": {"path": dir.join("ImportedMovie.mkv")}
        });
        let series = json!({
            "id": show.sonarr_id, "title": "Imported Series", "path": dir,
            "seasons": [{"seasonNumber": season.season_number}]
        });
        let episodes = json!([
            {"id": old_episode.sonarr_id, "episodeNumber": 1, "title": "Imported Episode",
             "seasonNumber": season.season_number, "hasFile": true},
            {"id": other_id, "episodeNumber": 2, "title": "Other Episode",
             "seasonNumber": season.season_number, "hasFile": true}
        ]);
        for (route, response) in [
            (format!("/api/v3/movie/{}", old_movie.radarr_id), movie),
            (format!("/api/v3/series/{}", show.sonarr_id), series),
            ("/api/v3/episode".into(), episodes),
            (
                format!("/api/v3/episode/{}", old_episode.sonarr_id),
                json!({"episodeFile": {"path": dir.join("ImportedEpisode.mkv")}}),
            ),
            (
                format!("/api/v3/episode/{other_id}"),
                json!({"episodeFile": {"path": dir.join("OtherEpisode.mkv")}}),
            ),
        ] {
            Mock::given(path(route))
                .respond_with(ResponseTemplate::new(200).set_body_json(response))
                .expect(1)
                .mount(&server)
                .await;
        }

        let deps = &mut Arc::get_mut(&mut h.service.inner).unwrap().deps;
        deps.media = Arc::new(MediaService::new(
            deps.languages.clone(),
            Arc::new(EmbeddedAss),
            deps.cache_root.clone(),
        ));
        let sync = Arc::new(ArrMediaSync::new(
            db.db().clone(),
            h.settings.clone(),
            IntegrationClient::http_client().unwrap(),
        ));
        h.service = service_with(&h, h.queue.clone(), sync);
        let registry = registry(&h, Arc::new(SyncFake::default()));
        for args in [
            WebhookJobArgs::Radarr {
                movie_id: old_movie.radarr_id,
            },
            WebhookJobArgs::Sonarr {
                series_id: show.sonarr_id,
                episode_ids: vec![old_episode.sonarr_id],
            },
        ] {
            let (result, _) = run(
                &registry,
                JobKind::Webhook,
                serde_json::to_value(args).unwrap(),
                &h,
                CancellationToken::new(),
            )
            .await;
            result.unwrap();
        }

        let requests = all_requests(&db).await;
        assert_eq!(requests.len(), 2);
        for (media_type, id, filename) in [
            (MediaType::Movie, old_movie.id, "ImportedMovie.en.ass"),
            (MediaType::Episode, old_episode.id, "ImportedEpisode.en.ass"),
        ] {
            assert!(requests.iter().any(|request| {
                request.media_type == media_type.into()
                    && request.media_id == Some(id)
                    && request.source_language == "en"
                    && request.target_language == "ro"
                    && request
                        .subtitle_to_translate
                        .as_deref()
                        .is_some_and(|path| path.ends_with(filename))
            }));
        }
        server.verify().await;
        db.close().await.unwrap();
    }
}

// 04 §Automated translation + 05 §5/§7, Q30/Q40: all wired handlers share one real
// queue and lifecycle gate. A fast failed translation cannot leave a memoized hash.
#[tokio::test]
async fn automation_through_runner_retries_failed_file_then_completes() {
    for db in test_databases().await.unwrap() {
        let mut h = harness(&db);
        let provider = Arc::new(
            FakeTranslationService::new(ProviderId::OpenAi)
                .failing(1)
                .with_prefix("tr:"),
        );
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let deps = &mut Arc::get_mut(&mut h.service.inner).unwrap().deps;
        deps.queue = queue.clone();
        deps.factory = factory(provider.clone());
        let movie = seed(&db, &h, "runner").await;
        sidecars(&movie, &["Movie.en.srt"]);
        let registry = HandlerRegistry::new();
        wire_jobs(
            h.service.clone(),
            queue.clone(),
            Arc::new(SyncFake::default()),
            &registry,
        );
        let mut rx = h.bus.subscribe();
        let mut audit = h.bus.subscribe();
        let stop = CancellationToken::new();
        let runner = JobRunner::new(db.db().clone(), queue.clone(), registry, h.bus.clone(), 2)
            .with_config(RunnerConfig {
                idle_poll: Duration::from_millis(5),
                scheduler_interval: Duration::from_secs(600),
                ..Default::default()
            })
            .start(stop.clone());
        queue
            .enqueue(JobKind::AutomatedTranslation.request())
            .await
            .unwrap();
        until_event(&mut rx, |event| matches!(event, Event::JobStateUpdated(s) if s.job_id == JobKind::Translation.name() && s.state == JobState::Failed)).await;
        assert!(
            hash(&db, movie.id)
                .await
                .as_deref()
                .is_none_or(str::is_empty)
        );
        assert_eq!(all_requests(&db).await[0].status, DbStatus::Failed);
        queue
            .enqueue(JobKind::AutomatedTranslation.request())
            .await
            .unwrap();
        until_event(&mut rx, |event| matches!(event, Event::JobStateUpdated(s) if s.job_id == JobKind::Translation.name() && s.state == JobState::Succeeded)).await;
        stop.cancel();
        runner.await.unwrap();
        let rows = all_requests(&db).await;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].status, DbStatus::Completed);
        assert!(hash(&db, movie.id).await.is_some());
        assert!(Path::new(rows[1].translated_subtitle.as_ref().unwrap()).is_file());
        let events = drain(&mut audit);
        for kind in [JobKind::AutomatedTranslation, JobKind::Translation] {
            let states: Vec<_> = events
                .iter()
                .filter_map(|e| {
                    if let Event::JobStateUpdated(s) = e {
                        (s.job_id == kind.name()).then_some(s.state)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                states
                    .iter()
                    .filter(|s| **s == JobState::Processing)
                    .count(),
                2
            );
            assert_eq!(
                states
                    .iter()
                    .filter(|s| **s != JobState::Processing)
                    .count(),
                2
            );
        }
        assert_eq!(
            h.service
                .statistics()
                .get()
                .await
                .unwrap()
                .total_files_translated,
            1
        );
        db.close().await.unwrap();
    }
}
