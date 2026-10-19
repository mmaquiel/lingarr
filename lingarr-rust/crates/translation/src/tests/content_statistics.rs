use super::*;
use lingarr_types::statistics::Counts;

async fn content_movie(db: &DatabaseConnection) -> movies::Model {
    movies::ActiveModel {
        id: Set(7),
        radarr_id: Set(123),
        title: Set("Content movie".into()),
        media_hash: Set(Some("old-hash".into())),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

// 05 §7.7: sequential/batch content results, line/progress events and result lengths.
#[tokio::test]
async fn content_translates_and_records_result_statistics() {
    for db in test_databases().await.unwrap() {
        for batch in [false, true] {
            let svc = fake();
            let h = Harness::new(
                &db,
                &[
                    (
                        settings::USE_BATCH_TRANSLATION,
                        if batch { "true" } else { "false" },
                    ),
                    (settings::MAX_BATCH_SIZE, "1"),
                ],
                factory(svc.clone()),
            );
            let mut rx = h.bus.subscribe();
            let result = h
                .service
                .translate_content(content(&["hello", "world"]))
                .await
                .unwrap();
            assert_eq!(
                result,
                vec![
                    ContentLine {
                        position: 1,
                        line: "tr:hello".into()
                    },
                    ContentLine {
                        position: 2,
                        line: "tr:world".into()
                    }
                ]
            );
            assert_eq!(svc.calls().len(), if batch { 0 } else { 2 });
            assert_eq!(svc.batch_calls().len(), if batch { 2 } else { 0 });
            let events = drain(&mut rx);
            let id = events
                .iter()
                .find_map(|e| {
                    if let Event::LineTranslated(l) = e {
                        Some(l.id)
                    } else {
                        None
                    }
                })
                .unwrap();
            let row = h.service.get(id).await.unwrap();
            assert_eq!(row.status, TranslationStatus::Completed);
            assert_eq!(row.media_id, Some(7));
            assert!(row.job_id.is_none());
            assert!(row.subtitle_to_translate.is_none());
            assert!(h.queue.enqueued().is_empty());
            assert!(h.service.inner.tokens.lock().unwrap().is_empty());
            assert_eq!(events.iter().filter(|e|matches!(e,Event::LineTranslated(l) if l.start_time.is_none() && l.end_time.is_none())).count(),2);
            assert!(events.iter().any(|e|matches!(e,Event::RequestProgress(p) if p.status==TranslationStatus::Completed && p.progress==100)));
            assert_eq!(
                row.events.iter().map(|e| e.status).collect::<Vec<_>>(),
                vec![TranslationStatus::InProgress, TranslationStatus::Completed]
            );
            let stats = h.service.statistics().get().await.unwrap();
            assert_eq!(stats.total_lines_translated, if batch { 4 } else { 2 });
            assert_eq!(
                stats.total_characters_translated,
                if batch { 32 } else { 16 }
            );
        }
        db.close().await.unwrap();
    }
}
// 05 §7.7: active content dedup returns []; Q28 cancellation is terminal.
#[tokio::test]
async fn content_dedup_and_cancel_interrupts_inside_provider() {
    for db in test_databases().await.unwrap() {
        let m = content_movie(&db).await;
        let svc = Arc::new(
            FakeTranslationService::new(ProviderId::OpenAi).with_delay(Duration::from_secs(30)),
        );
        let h = Harness::new(&db, &[], factory(svc));
        let mut rx = h.bus.subscribe();
        let service = h.service.clone();
        let task = tokio::spawn(async move {
            service
                .translate_content(content(&["hello", "world"]))
                .await
        });
        let event = until_event(
            &mut rx,
            |e| matches!(e,Event::RequestProgress(p) if p.status==TranslationStatus::InProgress),
        )
        .await;
        let Event::RequestProgress(progress) = event else {
            unreachable!()
        };
        assert!(
            h.service
                .translate_content(content(&["hello", "world"]))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(h.service.active_count().await.unwrap(), 1);
        h.service.cancel(progress.id).await.unwrap();
        // Q39: the explicit cancel endpoint still clears content media hashes.
        assert_eq!(
            movies::Entity::find_by_id(m.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .media_hash
                .as_deref(),
            Some("")
        );
        assert!(
            tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .unwrap()
                .unwrap()
                .unwrap_err()
                .is_cancelled()
        );
        assert_eq!(
            h.service.get(progress.id).await.unwrap().status,
            TranslationStatus::Cancelled
        );
        assert_eq!(
            h.service
                .cancel(progress.id)
                .await
                .unwrap_err()
                .status_code(),
            400
        );
        assert!(h.service.inner.tokens.lock().unwrap().is_empty());
        assert_eq!(
            h.service
                .statistics()
                .get()
                .await
                .unwrap()
                .total_files_translated,
            0
        );
        db.close().await.unwrap();
    }
}
// 05 §7.7, 03 RequestProgress/ActiveTranslations: dropping an HTTP future while
// inside either provider mode cancels and finalises the request without Q39's
// endpoint-only media hash reset. A subsequent identical call must not dedup.
#[tokio::test]
async fn dropped_content_future_finalises_and_allows_retry() {
    for db in test_databases().await.unwrap() {
        let m = content_movie(&db).await;
        for batch in [false, true] {
            let svc = Arc::new(
                FakeTranslationService::new(ProviderId::OpenAi).with_delay(Duration::from_secs(30)),
            );
            let h = Harness::new(
                &db,
                &[(
                    settings::USE_BATCH_TRANSLATION,
                    if batch { "true" } else { "false" },
                )],
                factory(svc.clone()),
            );
            let mut rx = h.bus.subscribe();
            let mut previous_id = None;
            for attempt in 1..=2 {
                let service = h.service.clone();
                let task = tokio::spawn(async move {
                    service
                        .translate_content(content(&["hello", "world"]))
                        .await
                });
                let event = until_event(&mut rx, |e| {
                    matches!(e, Event::RequestProgress(p) if p.status == TranslationStatus::InProgress)
                }).await;
                let Event::RequestProgress(progress) = event else {
                    unreachable!()
                };
                assert_ne!(Some(progress.id), previous_id);
                previous_id = Some(progress.id);
                tokio::time::timeout(Duration::from_secs(5), async {
                    while (if batch {
                        svc.batch_calls().len()
                    } else {
                        svc.calls().len()
                    }) < attempt
                    {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .unwrap();
                let token = h.service.inner.tokens.lock().unwrap()[&progress.id].clone();
                task.abort();
                assert!(task.await.unwrap_err().is_cancelled());
                assert!(token.is_cancelled());
                let mut events = Vec::new();
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        let event = rx.recv().await.unwrap();
                        let done = matches!(&event, Event::RequestProgress(p) if p.id == progress.id && p.status == TranslationStatus::Cancelled);
                        events.push(event);
                        if done {
                            break;
                        }
                    }
                }).await.unwrap();
                // Terminal progress is sent after the active list and status history.
                let row = h.service.get(progress.id).await.unwrap();
                assert_eq!(row.status, TranslationStatus::Cancelled);
                assert!(row.completed_at.is_some());
                assert_eq!(
                    row.error_message.as_deref(),
                    Some(LingarrError::Cancelled.to_string().as_str())
                );
                assert!(row.stack_trace.is_none());
                assert!(row.lines.is_empty());
                assert_eq!(
                    row.events.iter().map(|e| e.status).collect::<Vec<_>>(),
                    vec![TranslationStatus::InProgress, TranslationStatus::Cancelled]
                );
                assert_eq!(row.events.last().unwrap().message, row.error_message);
                assert_eq!(h.service.active_count().await.unwrap(), 0);
                assert!(h.service.active().await.unwrap().is_empty());
                assert!(h.service.inner.tokens.lock().unwrap().is_empty());
                events.extend(drain(&mut rx));
                assert!(
                    matches!(events.first(), Some(Event::ActiveTranslations(v)) if v.is_empty())
                );
                assert_eq!(
                    events
                        .iter()
                        .filter(|e| matches!(e, Event::RequestProgress(p) if p.id == progress.id))
                        .count(),
                    1
                );
                assert!(
                    matches!(events.last(), Some(Event::RequestProgress(p)) if p.progress == 0 && p.completed_at == row.completed_at && p.error_message == row.error_message)
                );
                assert_eq!(
                    movies::Entity::find_by_id(m.id)
                        .one(db.db())
                        .await
                        .unwrap()
                        .unwrap()
                        .media_hash,
                    m.media_hash
                );
            }
            assert_eq!(
                h.service
                    .statistics()
                    .get()
                    .await
                    .unwrap()
                    .total_files_translated,
                0
            );
        }
        db.close().await.unwrap();
    }
}
// 05 §7.7: blank individual lines yield empty results, failures persist, unknown ARR
// ids resolve to 0. Q29 rejects retry for these pathless requests.
#[tokio::test]
async fn content_blanks_empty_unknown_media_and_failures() {
    for db in test_databases().await.unwrap() {
        let svc = fake();
        let h = Harness::new(&db, &[], factory(svc.clone()));
        let mut input = content(&["   ", "hello"]);
        input.arr_media_id = 999;
        let result = h.service.translate_content(input).await.unwrap();
        assert_eq!(result[0].line, "");
        assert_eq!(svc.calls().len(), 1);
        let rows = requests::Entity::find().all(db.db()).await.unwrap();
        assert_eq!(rows[0].media_id, Some(0));
        assert_eq!(
            h.service.retry(rows[0].id).await.unwrap_err().status_code(),
            400
        );
        assert!(
            h.service
                .translate_content(content(&[]))
                .await
                .unwrap()
                .is_empty()
        );
        let failing = Arc::new(FakeTranslationService::new(ProviderId::OpenAi).failing(1));
        let m = content_movie(&db).await;
        let h = Harness::new(&db, &[], factory(failing));
        assert!(
            h.service
                .translate_content(content(&["failure"]))
                .await
                .is_err()
        );
        let failed = requests::Entity::find()
            .filter(requests::Column::Status.eq(DbStatus::Failed))
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert!(failed.error_message.is_some());
        assert!(failed.stack_trace.unwrap().contains("fake failure"));
        assert!(h.service.inner.tokens.lock().unwrap().is_empty());
        assert_eq!(
            movies::Entity::find_by_id(m.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .media_hash,
            m.media_hash
        );
        db.close().await.unwrap();
    }
}
// 05 §11, Q10: inventory/pairs remain separate, daily UTC windows and full reset.
#[tokio::test]
async fn statistics_separates_pairs_daily_and_reset() {
    for db in test_databases().await.unwrap() {
        let service = StatisticsService::new(db.db().clone());
        let initial = service.get().await.unwrap();
        assert_eq!(initial.total_files_translated, 0);
        let totals = TranslationTotals {
            lines: 2,
            characters: 12,
            media_type: MediaType::Movie,
            service: "openai".into(),
            source: "en".into(),
            target: "nl".into(),
        };
        service.record(&totals).await.unwrap();
        service.record(&totals).await.unwrap();
        service
            .update_inventory(5, 7, 9, Counts::from([("nl".into(), 9)]))
            .await
            .unwrap();
        let stats = service.get().await.unwrap();
        assert_eq!(stats.total_lines_translated, 4);
        assert_eq!(stats.total_characters_translated, 24);
        assert_eq!(stats.total_files_translated, 2);
        assert_eq!(stats.translations_by_media_type["Movie"], 2);
        assert_eq!(stats.translations_by_service["openai"], 2);
        assert_eq!(stats.language_pairs["en:nl"], 2);
        assert_eq!(
            stats.subtitles_by_language,
            Counts::from([("nl".into(), 9)])
        );
        assert_eq!(
            (
                stats.total_movies,
                stats.total_episodes,
                stats.total_subtitles
            ),
            (5, 7, 9)
        );
        let today = chrono::Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        for age in [1, 2, 30] {
            lingarr_db::entities::daily_statistics::ActiveModel {
                date: Set(today - chrono::Duration::days(age)),
                translation_count: Set(3),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
        }
        let daily = service.daily(2).await.unwrap();
        assert_eq!(daily.len(), 2);
        assert_eq!(daily[0].date, today - chrono::Duration::days(1));
        assert_eq!(daily[1].date, today);
        assert_eq!(daily[1].translation_count, 2);
        assert!(service.daily(0).await.unwrap().is_empty());
        service.reset().await.unwrap();
        let stats = service.get().await.unwrap();
        assert_eq!(stats.total_files_translated, 0);
        assert_eq!(stats.total_lines_translated, 0);
        assert_eq!(stats.total_characters_translated, 0);
        assert_eq!(
            (
                stats.total_movies,
                stats.total_episodes,
                stats.total_subtitles
            ),
            (0, 0, 0)
        );
        assert!(stats.language_pairs.is_empty());
        assert!(stats.subtitles_by_language.is_empty());
        assert!(stats.translations_by_media_type.is_empty());
        assert!(stats.translations_by_service.is_empty());
        assert!(service.daily(100).await.unwrap().is_empty());
        db.close().await.unwrap();
    }
}
// 05 §11: concurrent services must neither create two singleton/daily rows nor
// lose increments. Locks are in the database rather than per service instance.
#[tokio::test]
async fn statistics_concurrent_first_reads_and_updates() {
    for db in test_databases().await.unwrap() {
        let a = StatisticsService::new(db.db().clone());
        let b = StatisticsService::new(db.db().clone());
        let (a, b) = tokio::join!(a.get(), b.get());
        assert_eq!(a.unwrap().id, b.unwrap().id);
        let mut tasks = Vec::new();
        for _ in 0..6 {
            let s = StatisticsService::new(db.db().clone());
            tasks.push(tokio::spawn(async move {
                s.record(&TranslationTotals {
                    lines: 1,
                    characters: 5,
                    media_type: MediaType::Episode,
                    service: "localai".into(),
                    source: "en".into(),
                    target: "nl".into(),
                })
                .await
                .unwrap()
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        let s = StatisticsService::new(db.db().clone());
        assert_eq!(s.get().await.unwrap().total_files_translated, 6);
        assert_eq!(s.daily(1).await.unwrap().len(), 1);
        assert_eq!(s.daily(1).await.unwrap()[0].translation_count, 6);
        db.close().await.unwrap();
    }
}
