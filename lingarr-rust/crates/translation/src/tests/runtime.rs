use super::*;
use lingarr_core::jobs::JobQueue;
use lingarr_jobs::{DbJobQueue, HandlerRegistry, JobRunner, RunnerConfig};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

// 05 §7.1–2, §4, §10.2, §11; Q8, Q30, Q40: latest persisted position wins,
// resume cache skips provider calls and counters, event order and translator credit.
#[tokio::test]
async fn job_resume_output_statistics_and_event_sequence() {
    for db in test_databases().await.unwrap() {
        let svc = Arc::new(
            FakeTranslationService::new(ProviderId::OpenAi)
                .with_prefix("tr:")
                .with_model("fake-model"),
        );
        let h = Harness::new(
            &db,
            &[
                (settings::ADD_TRANSLATOR_INFO, "true"),
                (settings::USE_SUBTITLE_TAGGING, "true"),
                (settings::SUBTITLE_TAG, "LiNgArR"),
            ],
            factory(svc.clone()),
        );
        let source = h.dir.path().join("Movie.en.sdh.srt");
        let mut d = doc(vec![
            cue(1, 1000, 2000, &["hello"]),
            cue(2, 2500, 3000, &["hello"]),
            cue(3, 5000, 6000, &["world"]),
        ]);
        for item in &mut d.items {
            item.translated_lines = item.lines.clone();
        }
        lingarr_subtitles::write_subtitles(&source, &d, false).unwrap();
        let mut rx = h.bus.subscribe();
        let id = h.service.create(file(source)).await.unwrap();
        for target in ["old", "cached"] {
            lines::ActiveModel {
                translation_request_id: Set(id),
                position: Set(1),
                source: Set("hello".into()),
                target: Set(target.into()),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
        }
        let mut row = h.service.row(id).await.unwrap().into_active_model();
        row.status = Set(DbStatus::Failed);
        row.update(db.db()).await.unwrap();
        h.service.resume(id).await.unwrap();
        h.run(id).await.unwrap();
        let row = h.service.get(id).await.unwrap();
        assert_eq!(row.status, TranslationStatus::Completed);
        assert_eq!(row.progress, 100);
        assert!(row.completed_at.is_some());
        let output = h.dir.path().join("Movie.nl.sdh.lingarr.srt");
        assert_eq!(row.translated_subtitle.as_deref(), output.to_str());
        let output = lingarr_subtitles::read_subtitles(output).unwrap();
        assert_eq!(output.items.len(), 4);
        assert_eq!(
            output.items[0].lines,
            vec!["# Translated with Lingarr using Openai - fake-model translator #"]
        );
        assert_eq!(output.items[0].position, 1);
        assert_eq!(output.items[1].lines, vec!["cached"]);
        assert_eq!(output.items[2].lines, vec!["cached"]);
        assert_eq!(output.items[3].lines, vec!["tr:world"]);
        assert_eq!(svc.calls().len(), 1);
        assert_eq!(svc.calls()[0].text, "world");
        let stats = h.service.statistics().get().await.unwrap();
        assert_eq!(stats.total_lines_translated, 2);
        assert_eq!(stats.total_characters_translated, 10);
        assert_eq!(stats.total_files_translated, 1);
        assert_eq!(stats.language_pairs["en:nl"], 1);
        let events = drain(&mut rx);
        let states: Vec<_> = events
            .iter()
            .filter_map(|e| {
                if let Event::JobStateUpdated(s) = e {
                    Some(s.state)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(states, vec![JobState::Processing, JobState::Succeeded]);
        let positions: Vec<_> = events
            .iter()
            .filter_map(|e| {
                if let Event::LineTranslated(l) = e {
                    Some(l.position)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(positions, vec![2, 3]);
        assert!(
            matches!(events.last(),Some(Event::JobStateUpdated(s)) if s.state==JobState::Succeeded)
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e,Event::ActiveTranslations(a) if a.is_empty()))
        );
        assert_eq!(
            row.events.iter().map(|e| e.status).collect::<Vec<_>>(),
            vec![
                TranslationStatus::Pending,
                TranslationStatus::InProgress,
                TranslationStatus::Completed
            ]
        );
        db.close().await.unwrap();
    }
}
// 05 §4, Q12, Q37: remove-language-tag is a single-target setting.
#[tokio::test]
async fn output_remove_language_tag_and_strict_booleans() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(
            &db,
            &[
                (settings::REMOVE_LANGUAGE_TAG, "true"),
                (settings::TARGET_LANGUAGES, "[{\"code\":\"nl\"}]"),
            ],
            factory(fake()),
        );
        let id = h.create(&doc(vec![cue(1, 1000, 2000, &["hello"])])).await;
        h.run(id).await.unwrap();
        assert!(
            h.service
                .get(id)
                .await
                .unwrap()
                .translated_subtitle
                .unwrap()
                .ends_with("Movie0.srt")
        );
        let h = Harness::new(
            &db,
            &[
                (settings::REMOVE_LANGUAGE_TAG, "TRUE"),
                (settings::SUBTITLE_VALIDATION_ENABLED, "invalid"),
            ],
            factory(fake()),
        );
        let id = h.create(&doc(vec![cue(1, 1000, 2000, &["hello"])])).await;
        h.run(id).await.unwrap();
        assert!(
            h.service
                .get(id)
                .await
                .unwrap()
                .translated_subtitle
                .unwrap()
                .ends_with("Movie0.nl.srt")
        );
        db.close().await.unwrap();
    }
}
// 05 §7.5, resolved Q6: format-aware validation failures are Failed with the reason.
#[tokio::test]
async fn validation_and_unknown_extension_fail_with_one_final_state() {
    for db in test_databases().await.unwrap() {
        let svc = fake();
        let h = Harness::new(
            &db,
            &[(settings::SUBTITLE_VALIDATION_ENABLED, "true")],
            factory(svc.clone()),
        );
        let id = h.create(&doc(vec![cue(1, 1000, 2000, &["hello"])])).await;
        let mut rx = h.bus.subscribe();
        assert!(
            h.run(id)
                .await
                .unwrap_err()
                .to_string()
                .contains("at least two cues")
        );
        let row = h.service.get(id).await.unwrap();
        assert_eq!(row.status, TranslationStatus::Failed);
        assert!(
            row.error_message
                .unwrap()
                .contains("Subtitle validation failed")
        );
        assert!(svc.calls().is_empty());
        assert_eq!(
            drain(&mut rx)
                .iter()
                .filter(|e| matches!(e,Event::JobStateUpdated(s) if s.state==JobState::Failed))
                .count(),
            1
        );
        let id = h
            .service
            .create(file(h.dir.path().join("unknown.vtt")))
            .await
            .unwrap();
        let mut rx = h.bus.subscribe();
        assert!(
            h.run(id)
                .await
                .unwrap_err()
                .to_string()
                .contains("Unsupported subtitle format")
        );
        assert_eq!(
            h.service.get(id).await.unwrap().status,
            TranslationStatus::Failed
        );
        assert_eq!(
            drain(&mut rx)
                .iter()
                .filter(|e| matches!(e,Event::JobStateUpdated(s) if s.state==JobState::Failed))
                .count(),
            1
        );
        let path = h.dir.path().join("Movie.en.ass");
        let mut source = doc(vec![
            cue(1, 1000, 2000, &["hello"]),
            cue(2, 3000, 4000, &["world"]),
        ]);
        source.ssa_format = Some(Default::default());
        for item in &mut source.items {
            item.translated_lines = item.lines.clone();
        }
        lingarr_subtitles::write_subtitles(&path, &source, false).unwrap();
        let id = h.service.create(file(path)).await.unwrap();
        h.run(id).await.unwrap();
        assert_eq!(
            h.service.get(id).await.unwrap().status,
            TranslationStatus::Completed
        );
        db.close().await.unwrap();
    }
}
// 05 §7.4, Q27–Q28: running cancellation interrupts a provider call; remove cannot
// leave an orphan writer that recreates lines or overwrites a final status.
#[tokio::test]
async fn cancellation_and_removal_mid_file() {
    for db in test_databases().await.unwrap() {
        for remove in [false, true] {
            let svc = Arc::new(
                FakeTranslationService::new(ProviderId::OpenAi)
                    .with_delay(Duration::from_millis(50)),
            );
            let h = Harness::new(&db, &[], factory(svc.clone()));
            let mut rx = h.bus.subscribe();
            let id = h
                .create(&doc(vec![
                    cue(1, 1000, 2000, &["first"]),
                    cue(2, 3000, 4000, &["second"]),
                    cue(3, 5000, 6000, &["third"]),
                ]))
                .await;
            let row = h.service.row(id).await.unwrap();
            let token = CancellationToken::new();
            let ctx = JobContext {
                job_id: JobId::from(row.job_id.unwrap()),
                job_type: JobKind::Translation.name().into(),
                attempt: 1,
                cancel: token,
                reporter: JobStateReporter::new(h.bus.clone(), JobKind::Translation.name()),
            };
            let job = TranslationJob::new(h.service.clone());
            let task = tokio::spawn(async move {
                let reporter = ctx.reporter.clone();
                reporter.start();
                let result = job
                    .run(
                        ctx,
                        serde_json::to_value(TranslationJobArgs { request_id: id }).unwrap(),
                    )
                    .await;
                reporter.finish_with(&result);
                result
            });
            until_event(
                &mut rx,
                |e| matches!(e,Event::LineTranslated(l) if l.position==1),
            )
            .await;
            if remove {
                h.service.remove(id).await.unwrap();
            } else {
                h.service.cancel(id).await.unwrap();
            }
            assert!(
                tokio::time::timeout(Duration::from_secs(1), task)
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap_err()
                    .is_cancelled()
            );
            let events = drain(&mut rx);
            assert_eq!(
                events
                    .iter()
                    .filter(
                        |e| matches!(e,Event::JobStateUpdated(s) if s.state==JobState::Cancelled)
                    )
                    .count(),
                1
            );
            assert_eq!(
                h.service
                    .statistics()
                    .get()
                    .await
                    .unwrap()
                    .total_files_translated,
                0
            );
            if remove {
                assert!(h.service.get(id).await.is_err());
                assert!(
                    lines::Entity::find()
                        .filter(lines::Column::TranslationRequestId.eq(id))
                        .all(db.db())
                        .await
                        .unwrap()
                        .is_empty()
                );
            } else {
                let row = h.service.get(id).await.unwrap();
                assert_eq!(row.status, TranslationStatus::Cancelled);
                assert_eq!(row.lines.len(), 1);
                assert_eq!(
                    row.events.last().unwrap().status,
                    TranslationStatus::Cancelled
                );
            }
        }
        db.close().await.unwrap();
    }
}
// 04 §Execution model + 05 §7: real queue/registry and wiremock LocalAI provider
// exercise HTTP, persistence, output, counters and Q40 runner/handler reporting.
#[tokio::test]
async fn wiremock_provider_end_to_end_through_persistent_runner() {
    let server = MockServer::start().await;
    let databases = test_databases().await.unwrap();
    Mock::given(method("POST"))
        .and(path("/generate"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"response":"Hallo"})),
        )
        .expect(databases.len() as u64)
        .mount(&server)
        .await;
    for db in databases {
        let mut h = Harness::new(
            &db,
            &[
                (settings::SERVICE_TYPE, "[\"localai\"]"),
                (
                    settings::LOCAL_AI_ENDPOINT,
                    &format!("{}/generate", server.uri()),
                ),
                (settings::LOCAL_AI_MODEL, "fixture"),
                (settings::MAX_RETRIES, "1"),
            ],
            Arc::new(Factory::default()),
        );
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        let inner = Arc::get_mut(&mut h.service.inner).unwrap();
        inner.deps.queue = queue.clone();
        inner.deps.factory = Arc::new(lingarr_providers::ProviderFactory::new(
            h.settings.clone(),
            inner.deps.languages.clone(),
        ));
        let registry = HandlerRegistry::new();
        TranslationJob::register(h.service.clone(), &registry);
        let shutdown = CancellationToken::new();
        let mut rx = h.bus.subscribe();
        let runner = JobRunner::new(db.db().clone(), queue.clone(), registry, h.bus.clone(), 1)
            .with_config(RunnerConfig {
                idle_poll: Duration::from_millis(5),
                scheduler_interval: Duration::from_secs(30),
                ..Default::default()
            })
            .start(shutdown.clone());
        let id = h.create(&doc(vec![cue(1, 1000, 2000, &["hello"])])).await;
        until_event(
            &mut rx,
            |e| matches!(e,Event::JobStateUpdated(s) if s.state==JobState::Succeeded),
        )
        .await;
        let row = h.service.get(id).await.unwrap();
        assert_eq!(row.status, TranslationStatus::Completed);
        assert_eq!(row.lines[0].target, "Hallo");
        assert_eq!(
            queue
                .job_state(&JobId::from(row.job_id.unwrap()))
                .await
                .unwrap(),
            Some(JobState::Succeeded)
        );
        assert_eq!(
            lingarr_subtitles::read_subtitles(row.translated_subtitle.unwrap())
                .unwrap()
                .items[0]
                .lines,
            vec!["Hallo"]
        );
        assert_eq!(
            h.service
                .statistics()
                .get()
                .await
                .unwrap()
                .total_files_translated,
            1
        );
        assert!(
            !drain(&mut rx)
                .iter()
                .any(|e| matches!(e, Event::JobStateUpdated(_)))
        );
        shutdown.cancel();
        runner.await.unwrap();
        db.close().await.unwrap();
    }
    server.verify().await;
}
// 04 §Startup step 3: shutdown interrupts without writing Cancelled, and persisted
// lines survive recovery. The actual runner provides JobContextExt::is_shutdown.
#[tokio::test]
async fn shutdown_leaves_resumable_request() {
    for db in test_databases().await.unwrap() {
        let svc = Arc::new(
            FakeTranslationService::new(ProviderId::OpenAi).with_delay(Duration::from_millis(80)),
        );
        let mut h = Harness::new(&db, &[], factory(svc.clone()));
        let queue = Arc::new(DbJobQueue::new(db.db().clone()));
        Arc::get_mut(&mut h.service.inner).unwrap().deps.queue = queue.clone();
        let registry = HandlerRegistry::new();
        TranslationJob::register(h.service.clone(), &registry);
        let shutdown = CancellationToken::new();
        let mut rx = h.bus.subscribe();
        let runner = JobRunner::new(db.db().clone(), queue.clone(), registry, h.bus.clone(), 1)
            .with_config(RunnerConfig {
                idle_poll: Duration::from_millis(5),
                scheduler_interval: Duration::from_secs(30),
                ..Default::default()
            })
            .start(shutdown.clone());
        let id = h
            .create(&doc(vec![
                cue(1, 1000, 2000, &["first"]),
                cue(2, 3000, 4000, &["second"]),
            ]))
            .await;
        until_event(
            &mut rx,
            |e| matches!(e,Event::LineTranslated(l) if l.position==1),
        )
        .await;
        shutdown.cancel();
        runner.await.unwrap();
        let row = h.service.get(id).await.unwrap();
        assert_eq!(row.status, TranslationStatus::InProgress);
        assert_eq!(row.lines.len(), 1);
        assert!(
            !drain(&mut rx)
                .iter()
                .any(|e| matches!(e,Event::JobStateUpdated(s) if s.state!=JobState::Processing))
        );
        assert_eq!(queue.delete_orphaned_processing().await.unwrap(), 1);
        assert_eq!(h.service.recover().await.unwrap(), 1);
        assert_eq!(
            h.service.get(id).await.unwrap().status,
            TranslationStatus::Pending
        );
        h.run(id).await.unwrap();
        let row = h.service.get(id).await.unwrap();
        assert_eq!(row.status, TranslationStatus::Completed);
        assert_eq!(row.lines.len(), 2);
        assert_eq!(
            h.service
                .statistics()
                .get()
                .await
                .unwrap()
                .total_lines_translated,
            1
        );
        db.close().await.unwrap();
    }
}

// 05 §4: embedded source paths map back through the configured cache boundary.
#[tokio::test]
async fn job_maps_embedded_cache_output_to_media_directory() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        let media_dir = h.dir.path().join("media");
        std::fs::create_dir_all(&media_dir).unwrap();
        let cache = h
            .service
            .inner
            .deps
            .cache_root
            .join(media_dir.strip_prefix("/").unwrap());
        std::fs::create_dir_all(&cache).unwrap();
        let path = cache.join("Movie.eng.srt");
        let mut source = doc(vec![cue(1, 1000, 2000, &["hello"])]);
        source.items[0].translated_lines = source.items[0].lines.clone();
        lingarr_subtitles::write_subtitles(&path, &source, false).unwrap();
        let id = h.service.create(file(path)).await.unwrap();
        h.run(id).await.unwrap();
        let output = media_dir.join("Movie.nl.srt");
        assert_eq!(
            h.service
                .get(id)
                .await
                .unwrap()
                .translated_subtitle
                .as_deref(),
            output.to_str()
        );
        assert!(output.exists());
        db.close().await.unwrap();
    }
}
// 05 §7.1: settings remain frozen while a file is translated. Context and
// preserve flags written after the first cue affect the next job only.
#[tokio::test]
async fn job_settings_snapshot_and_default_service_parsing() {
    use lingarr_core::settings::SettingsStore;
    for db in test_databases().await.unwrap() {
        let svc = Arc::new(
            FakeTranslationService::new(ProviderId::OpenAi).with_delay(Duration::from_millis(40)),
        );
        let h = Harness::new(
            &db,
            &[(settings::SERVICE_TYPE, "[\"removed-provider\"]")],
            factory(svc.clone()),
        );
        let mut rx = h.bus.subscribe();
        let id = h
            .create(&doc(vec![
                cue(1, 1000, 2000, &["first"]),
                cue(2, 3000, 4000, &["second", "line"]),
                cue(3, 5000, 6000, &["third", "line"]),
            ]))
            .await;
        let service = h.service.clone();
        let bus = h.bus.clone();
        let row = h.service.row(id).await.unwrap();
        let ctx = JobContext {
            job_id: JobId::from(row.job_id.unwrap()),
            job_type: JobKind::Translation.name().into(),
            attempt: 1,
            cancel: CancellationToken::new(),
            reporter: JobStateReporter::new(bus, JobKind::Translation.name()),
        };
        let task = tokio::spawn(async move {
            TranslationJob::new(service)
                .run(
                    ctx,
                    serde_json::to_value(TranslationJobArgs { request_id: id }).unwrap(),
                )
                .await
        });
        until_event(
            &mut rx,
            |e| matches!(e,Event::LineTranslated(l) if l.position==1),
        )
        .await;
        h.settings
            .set(settings::PRESERVE_LINE_BREAKS, "true")
            .await
            .unwrap();
        h.settings
            .set(settings::AI_CONTEXT_PROMPT_ENABLED, "true")
            .await
            .unwrap();
        task.await.unwrap().unwrap();
        assert_eq!(
            svc.calls()
                .iter()
                .map(|r| r.text.clone())
                .collect::<Vec<_>>(),
            vec!["first", "second line", "third line"]
        );
        assert!(
            svc.calls()
                .iter()
                .all(|r| r.context_before.is_empty() && r.context_after.is_empty())
        );
        db.close().await.unwrap();
    }
}
// 05 §7.4 and 06 §Retry policy: cancellation drops an in-flight real HTTP call.
#[tokio::test]
async fn wiremock_http_cancellation_is_prompt() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/generate"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"response":"late"}))
                .set_delay(Duration::from_secs(30)),
        )
        .mount(&server)
        .await;
    for db in test_databases().await.unwrap() {
        let mut h = Harness::new(
            &db,
            &[
                (settings::SERVICE_TYPE, "[\"localai\"]"),
                (
                    settings::LOCAL_AI_ENDPOINT,
                    &format!("{}/generate", server.uri()),
                ),
                (settings::LOCAL_AI_MODEL, "fixture"),
            ],
            Arc::new(Factory::default()),
        );
        let inner = Arc::get_mut(&mut h.service.inner).unwrap();
        inner.deps.factory = Arc::new(lingarr_providers::ProviderFactory::new(
            h.settings.clone(),
            inner.deps.languages.clone(),
        ));
        let previous = server.received_requests().await.unwrap().len();
        let mut rx = h.bus.subscribe();
        let service = h.service.clone();
        let task =
            tokio::spawn(async move { service.translate_content(content(&["hello"])).await });
        let event = until_event(
            &mut rx,
            |e| matches!(e,Event::RequestProgress(p) if p.status==TranslationStatus::InProgress),
        )
        .await;
        let Event::RequestProgress(progress) = event else {
            unreachable!()
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if server.received_requests().await.unwrap().len() > previous {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        h.service.cancel(progress.id).await.unwrap();
        let error = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert!(error.is_cancelled(), "unexpected error: {error:?}");
        assert_eq!(
            h.service.get(progress.id).await.unwrap().status,
            TranslationStatus::Cancelled
        );
        assert!(h.service.inner.tokens.lock().unwrap().is_empty());
        db.close().await.unwrap();
    }
}
