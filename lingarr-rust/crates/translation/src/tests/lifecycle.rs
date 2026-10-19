use super::*;
use lingarr_core::jobs::{
    JobFilter, JobQueue, JobRequest, JobSummary, RecurringJobInfo, RecurringJobSpec,
};
use lingarr_types::{paging::ListQuery, translate::BulkTranslationRequest};

// 05 §6: titles, dedup and concurrent callers sharing the service.
#[tokio::test]
async fn create_titles_and_dedup() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        let m = movie(&db, "Movie title", None, None).await;
        let e = episode(&db, None, None).await;
        for (kind, id, title) in [
            (MediaType::Movie, m.id, "Movie title"),
            (MediaType::Episode, e.id, "Show - S02E03 - Episode"),
            (MediaType::Movie, 999, "Unknown Movie"),
            (MediaType::Episode, 999, "Unknown Episode"),
        ] {
            let mut input = file(h.dir.path().join(format!("{kind:?}{id}.srt")));
            input.media_type = kind;
            input.media_id = id;
            let (a, b) = tokio::join!(
                h.service.create(input.clone()),
                h.service.create(input.clone())
            );
            let a = a.unwrap();
            assert_eq!(a, b.unwrap());
            assert_eq!(h.service.get(a).await.unwrap().title, title);
        }
        let mut bad = file("/bad.srt".into());
        bad.media_type = MediaType::Show;
        assert_eq!(h.service.create(bad).await.unwrap_err().status_code(), 400);
        assert_eq!(h.service.active_count().await.unwrap(), 4);
        assert_eq!(h.queue.enqueued().len(), 4);
        db.close().await.unwrap();
    }
}

struct CheckingQueue {
    db: DatabaseConnection,
    fake: FakeJobQueue,
    fail: bool,
}
impl JobQueue for CheckingQueue {
    fn enqueue(&self, request: JobRequest) -> BoxFuture<'_, Result<JobId>> {
        Box::pin(async move {
            assert_eq!(request.queue, lingarr_core::jobs::QueueName::Translation);
            assert_eq!(request.args.as_object().unwrap().len(), 1);
            let id = request.args["requestId"].as_i64().unwrap() as i32;
            let row = requests::Entity::find_by_id(id)
                .one(&self.db)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(row.status, DbStatus::Pending);
            assert_eq!(
                row.job_id.as_deref(),
                request.id.as_ref().map(JobId::as_str)
            );
            if self.fail {
                return Err(LingarrError::Internal("enqueue unavailable".into()));
            }
            // Simulate a worker that starts before enqueue returns. There must be
            // no later Pending write by create/resume (Q30).
            let mut row = row.into_active_model();
            row.status = Set(DbStatus::InProgress);
            row.update(&self.db).await.unwrap();
            self.fake.enqueue(request).await
        })
    }
    fn cancel<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<bool>> {
        self.fake.cancel(id)
    }
    fn add_or_update_recurring(&self, spec: RecurringJobSpec) -> BoxFuture<'_, Result<()>> {
        self.fake.add_or_update_recurring(spec)
    }
    fn remove_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<bool>> {
        self.fake.remove_recurring(id)
    }
    fn trigger_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<JobId>>> {
        self.fake.trigger_recurring(id)
    }
    fn list_recurring(&self) -> BoxFuture<'_, Result<Vec<RecurringJobInfo>>> {
        self.fake.list_recurring()
    }
    fn job_state<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<Option<JobState>>> {
        self.fake.job_state(id)
    }
    fn list_jobs(&self, filter: JobFilter) -> BoxFuture<'_, Result<Vec<JobSummary>>> {
        self.fake.list_jobs(filter)
    }
    fn delete_orphaned_processing(&self) -> BoxFuture<'_, Result<u64>> {
        self.fake.delete_orphaned_processing()
    }
}
// Q30: persistence precedes enqueue and a fast worker's status is not overwritten.
#[tokio::test]
async fn persist_before_enqueue_and_recover_enqueue_failure() {
    for db in test_databases().await.unwrap() {
        for fail in [false, true] {
            let mut h = Harness::new(&db, &[], factory(fake()));
            let inner = Arc::get_mut(&mut h.service.inner).unwrap();
            inner.deps.queue = Arc::new(CheckingQueue {
                db: db.db().clone(),
                fake: FakeJobQueue::new(),
                fail,
            });
            let input = file(h.dir.path().join(format!("ordering-{fail}.srt")));
            let result = h.service.create(input.clone()).await;
            let row = requests::Entity::find()
                .filter(requests::Column::SubtitleToTranslate.eq(&input.subtitle_path))
                .one(db.db())
                .await
                .unwrap()
                .unwrap();
            if fail {
                assert!(result.is_err());
                assert_eq!(row.status, DbStatus::Pending);
                assert!(row.job_id.is_some());
            } else {
                assert_eq!(row.status, DbStatus::InProgress);
                assert_eq!(result.unwrap(), row.id);
                let mut model = row.clone().into_active_model();
                model.status = Set(DbStatus::Failed);
                model.update(db.db()).await.unwrap();
                let old = row.job_id;
                h.service.resume(row.id).await.unwrap();
                let resumed = h.service.row(row.id).await.unwrap();
                assert_eq!(resumed.status, DbStatus::InProgress);
                assert_ne!(resumed.job_id, old);
            }
        }
        db.close().await.unwrap();
    }
}
// Q27–Q29, Q39; 05 §6 and §7.4.
#[tokio::test]
async fn retry_resume_cancel_remove_lifecycle() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        let mut rx = h.bus.subscribe();
        let m = movie(&db, "Cancel", None, None).await;
        let mut input = file("/cancel.en.srt".into());
        input.media_id = m.id;
        let id = h.service.create(input).await.unwrap();
        let old = h.service.row(id).await.unwrap();
        assert_eq!(h.service.retry(id).await.unwrap(), id); // active dedup
        h.service.cancel(id).await.unwrap();
        let cancelled = h.service.get(id).await.unwrap();
        assert_eq!(cancelled.status, TranslationStatus::Cancelled);
        assert!(cancelled.completed_at.is_some());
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
        assert_eq!(h.service.cancel(id).await.unwrap_err().status_code(), 400);
        assert!(h.queue.calls().iter().any(|c|matches!(c,lingarr_core::jobs::FakeJobCall::Cancel(j) if Some(j.as_str())==old.job_id.as_deref())));
        let retried = h.service.retry(id).await.unwrap();
        assert_ne!(retried, id);
        h.service.remove(retried).await.unwrap();
        assert_eq!(h.service.get(retried).await.unwrap_err().status_code(), 404);
        h.service.resume(id).await.unwrap();
        let resumed = h.service.get(id).await.unwrap();
        assert_eq!(resumed.status, TranslationStatus::Pending);
        assert!(resumed.completed_at.is_none());
        assert!(resumed.error_message.is_none());
        assert_ne!(resumed.job_id, old.job_id);
        assert_eq!(
            resumed.events.last().unwrap().message.as_deref(),
            Some("Resumed")
        );
        assert_eq!(h.service.resume(id).await.unwrap_err().status_code(), 404);
        h.service.remove(id).await.unwrap();
        assert_eq!(h.service.active_count().await.unwrap(), 0);
        assert!(matches!(drain(&mut rx).last(),Some(Event::ActiveTranslations(v)) if v.is_empty()));
        assert!(
            lingarr_db::entities::translation_request_events::Entity::find()
                .filter(
                    lingarr_db::entities::translation_request_events::Column::TranslationRequestId
                        .eq(id)
                )
                .all(db.db())
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(h.service.remove(id).await.unwrap_err().status_code(), 404);
        db.close().await.unwrap();
    }
}
// 04 §Startup step 3; Q30: fresh file jobs, Interrupted synchronous requests.
#[tokio::test]
async fn recovery_resumes_all_active_files_and_interrupts_content() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        let id = h
            .service
            .create(file("/recover.en.srt".into()))
            .await
            .unwrap();
        let mut active = h.service.row(id).await.unwrap().into_active_model();
        active.status = Set(DbStatus::InProgress);
        active.error_message = Set(Some("old".into()));
        active.stack_trace = Set(Some("stack".into()));
        active.update(db.db()).await.unwrap();
        let orphan = h
            .service
            .create(file("/pending.en.srt".into()))
            .await
            .unwrap();
        let content = requests::ActiveModel {
            title: Set("sync".into()),
            source_language: Set("en".into()),
            target_language: Set("nl".into()),
            status: Set(DbStatus::InProgress),
            media_type: Set(MediaType::Movie.into()),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let mut rx = h.bus.subscribe();
        assert_eq!(h.service.recover().await.unwrap(), 3);
        assert_eq!(
            h.service.get(content.id).await.unwrap().status,
            TranslationStatus::Interrupted
        );
        for id in [id, orphan] {
            let row = h.service.get(id).await.unwrap();
            assert_eq!(row.status, TranslationStatus::Pending);
            assert!(row.error_message.is_none());
            assert!(row.stack_trace.is_none());
        }
        assert!(matches!(drain(&mut rx).last(),Some(Event::ActiveTranslations(v)) if v.len()==2));
        assert_eq!(
            h.service.retry(content.id).await.unwrap_err().status_code(),
            400
        );
        assert_eq!(
            h.service
                .resume(content.id)
                .await
                .unwrap_err()
                .status_code(),
            400
        );
        db.close().await.unwrap();
    }
}
// 02 §Translation requests; Q5 FIX, Q38: pagination, dates and explicit nulls last.
#[tokio::test]
async fn list_sort_search_and_detail() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        let mut ids = Vec::new();
        for (index, title) in ["Alpha", "Beta", "Gamma"].into_iter().enumerate() {
            let id = h
                .service
                .create(file(PathBuf::from(format!("/{title}.srt"))))
                .await
                .unwrap();
            let mut row = h.service.row(id).await.unwrap().into_active_model();
            row.title = Set(title.into());
            row.created_at = Set(chrono::Utc::now() - chrono::Duration::days(3 - index as i64));
            if index < 2 {
                row.completed_at = Set(Some(
                    chrono::Utc::now() - chrono::Duration::days(2 - index as i64),
                ));
            }
            row.update(db.db()).await.unwrap();
            ids.push(id);
        }
        let mut query = ListQuery {
            order_by: Some("CreatedAt".into()),
            ascending: true,
            ..Default::default()
        };
        assert_eq!(
            h.service
                .list(query.clone())
                .await
                .unwrap()
                .items
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            ids
        );
        query.order_by = Some("CompletedAt".into());
        query.ascending = false;
        assert_eq!(
            h.service
                .list(query.clone())
                .await
                .unwrap()
                .items
                .iter()
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            vec![ids[1], ids[0], ids[2]]
        );
        query.order_by = Some("Title".into());
        query.ascending = true;
        query.page_size = 1;
        query.page_number = 2;
        let page = h.service.list(query.clone()).await.unwrap();
        assert_eq!(page.total_count, 3);
        assert_eq!(page.items[0].title, "Beta");
        query.search_query = Some("bEtA".into());
        query.page_number = 1;
        assert_eq!(h.service.list(query).await.unwrap().total_count, 1);
        assert_eq!(h.service.get(ids[0]).await.unwrap().progress, 0);
        db.close().await.unwrap();
    }
}
// 02 §Translation requests: case-insensitive substring search treats LIKE
// metacharacters (including the escape character) literally on every engine.
#[tokio::test]
async fn list_title_search_escapes_wildcards() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        let titles = [
            "Beta 100% Done",
            "Beta 1000 Done",
            "Beta_one",
            "BetaXone",
            r"Beta\path",
            "Betapath",
            r"Beta\%_ End",
            "Beta plain End",
            "Beta's End",
        ];
        for title in titles {
            requests::ActiveModel {
                title: Set(title.into()),
                source_language: Set("en".into()),
                target_language: Set("nl".into()),
                media_type: Set(MediaType::Movie.into()),
                status: Set(DbStatus::Completed),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .unwrap();
        }
        for (search, expected) in [
            ("bEtA", titles.to_vec()),
            ("100%", vec![titles[0]]),
            ("a_o", vec![titles[2]]),
            (r"a\P", vec![titles[4]]),
            (r"\%_", vec![titles[6]]),
            ("'s", vec![titles[8]]),
            ("%", vec![titles[0], titles[6]]),
            ("_", vec![titles[2], titles[6]]),
            (r"\", vec![titles[4], titles[6]]),
            ("missing", vec![]),
        ] {
            let page = h
                .service
                .list(ListQuery {
                    search_query: Some(search.into()),
                    ascending: true,
                    page_size: 100,
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(page.total_count, expected.len() as i64, "{search}");
            assert_eq!(
                page.items
                    .iter()
                    .map(|r| r.title.as_str())
                    .collect::<Vec<_>>(),
                expected,
                "{search}"
            );
        }
        db.close().await.unwrap();
    }
}
// 05 §6 Bulk; Q25: normalized regional source/target and explicit include flags ignored.
#[tokio::test]
async fn bulk_normalizes_languages_and_uses_season_directory() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(
            &db,
            &[
                (settings::SOURCE_LANGUAGES, "[{\"code\":\"pt-BR\"}]"),
                (settings::IGNORE_CAPTIONS, "true"),
            ],
            factory(fake()),
        );
        let path = h.dir.path().to_string_lossy().into_owned();
        std::fs::write(h.dir.path().join("Film.pt-br.srt"), "sidecar").unwrap();
        let m = movie(&db, "Film", Some(path.clone()), Some("Film".into())).await;
        let e = episode(&db, Some(path), Some("Film".into())).await;
        let s = seasons::Entity::find_by_id(e.season_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        for kind in [MediaType::Movie, MediaType::Show] {
            let ids = vec![if kind == MediaType::Movie {
                m.id
            } else {
                s.show_id
            }];
            let existing = h
                .service
                .bulk(BulkTranslationRequest {
                    media_ids: ids.clone(),
                    target_language: "PT-BR".into(),
                    media_type: kind,
                })
                .await
                .unwrap();
            assert!(existing.is_empty());
            let created = h
                .service
                .bulk(BulkTranslationRequest {
                    media_ids: ids,
                    target_language: "en".into(),
                    media_type: kind,
                })
                .await
                .unwrap();
            assert_eq!(created.len(), 1);
            // Same subtitle+target dedups across media types per 05 §6.
            assert_eq!(
                h.service.row(created[0]).await.unwrap().source_language,
                "pt-br"
            );
        }
        assert_eq!(h.service.active_count().await.unwrap(), 1);
        db.close().await.unwrap();
    }
}

// Q28: every final status is immutable through cancel, with no queue calls.
#[tokio::test]
async fn cancel_rejects_all_terminal_statuses() {
    for db in test_databases().await.unwrap() {
        let h = Harness::new(&db, &[], factory(fake()));
        for status in [
            DbStatus::Completed,
            DbStatus::Failed,
            DbStatus::Cancelled,
            DbStatus::Interrupted,
        ] {
            let id = h
                .service
                .create(file(h.dir.path().join(format!("{status:?}.srt"))))
                .await
                .unwrap();
            let mut row = h.service.row(id).await.unwrap().into_active_model();
            row.status = Set(status);
            row.completed_at = Set(Some(chrono::Utc::now()));
            row.update(db.db()).await.unwrap();
            let before = h.queue.calls();
            let detail = h.service.get(id).await.unwrap();
            assert_eq!(h.service.cancel(id).await.unwrap_err().status_code(), 400);
            assert_eq!(h.service.get(id).await.unwrap(), detail);
            assert_eq!(h.queue.calls(), before);
        }
        db.close().await.unwrap();
    }
}
