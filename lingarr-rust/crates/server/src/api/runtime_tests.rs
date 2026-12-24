//! HTTP boundary tests use real sockets and every configured database engine.
use crate::{
    app::{self, AppState},
    config::Config,
    startup,
};
use lingarr_core::{
    jobs::{JobKind, JobQueue},
    settings::{self},
};
use lingarr_db::{
    DbSettingsStore, Encryptor,
    entities::{episodes, jobs, movies, seasons, shows, translation_requests},
    testing::{TestDatabase, test_databases},
};
use reqwest::{Client, Method};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

struct Server {
    state: AppState,
    url: String,
    client: Client,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
    temp: tempfile::TempDir,
}
impl Server {
    async fn state(db: &TestDatabase) -> (AppState, tempfile::TempDir) {
        let temp = tempfile::tempdir().unwrap();
        let config = Config::from_lookup(|key| match key {
            "ENCRYPTION_KEYS" => Some(temp.path().join("keys").to_string_lossy().into()),
            "WEB_ROOT" => Some(temp.path().join("web").to_string_lossy().into()),
            "SubtitleCache__RootPath" => Some(temp.path().join("cache").to_string_lossy().into()),
            "MAX_CONCURRENT_JOBS" => Some("2".into()),
            _ => None,
        })
        .unwrap();
        let settings = Arc::new(DbSettingsStore::new(
            db.db().clone(),
            Encryptor::new(&config.encryption_keys).unwrap(),
        ));
        let state = AppState::new(config, db.db().clone(), settings)
            .await
            .unwrap();
        state
            .settings
            .set_many(
                &[
                    ("onboarding_completed".into(), "true".into()),
                    ("auth_enabled".into(), "false".into()),
                ]
                .into(),
            )
            .await
            .unwrap();
        (state, temp)
    }
    async fn start(state: AppState, temp: tempfile::TempDir, runtime: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (stop, rx) = oneshot::channel();
        let cloned = state.clone();
        let task = tokio::spawn(async move {
            if runtime {
                startup::serve(cloned, listener, async {
                    let _ = rx.await;
                })
                .await
                .unwrap();
            } else {
                axum::serve(listener, app::router(cloned))
                    .with_graceful_shutdown(async {
                        let _ = rx.await;
                    })
                    .await
                    .unwrap();
            }
        });
        Self {
            state,
            url,
            client: Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap(),
            stop: Some(stop),
            task: Some(task),
            temp,
        }
    }
    async fn request(&self, method: Method, path: &str, body: Value) -> reqwest::Response {
        self.client
            .request(method, format!("{}{path}", self.url))
            .json(&body)
            .send()
            .await
            .unwrap()
    }
    async fn get(&self, path: &str) -> reqwest::Response {
        self.request(Method::GET, path, Value::Null).await
    }
    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        self.request(Method::POST, path, body).await
    }
    async fn close(mut self) {
        self.stop.take().unwrap().send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), self.task.take().unwrap())
            .await
            .unwrap()
            .unwrap();
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(t) = &self.task {
            t.abort();
        }
    }
}
async fn movie(db: &TestDatabase, dir: &std::path::Path) -> i32 {
    movies::ActiveModel {
        radarr_id: Set(17),
        title: Set("Movie %_".into()),
        file_name: Set(Some("Movie".into())),
        path: Set(Some(dir.to_string_lossy().into())),
        ..Default::default()
    }
    .insert(db.db())
    .await
    .unwrap()
    .id
}

// 02 §Authorization: every new method/path checks onboarding, cookie/API-key auth.
#[tokio::test]
async fn all_routes_require_authorization() {
    let routes = [
        ("GET", "/media/movies"),
        ("GET", "/media/shows"),
        ("POST", "/media/include"),
        ("POST", "/media/include/all"),
        ("GET", "/media/include/summary?mediaType=Movie"),
        ("POST", "/media/threshold"),
        ("POST", "/subtitle/all"),
        ("POST", "/translate/file"),
        ("POST", "/translate/bulk"),
        ("POST", "/translate/line"),
        ("POST", "/translate/content"),
        ("GET", "/translate/languages"),
        ("GET", "/translate/models"),
        ("GET", "/translationRequest/requests"),
        ("GET", "/translationRequest/active"),
        ("GET", "/translationRequest/1"),
        ("POST", "/translationRequest/cancel"),
        ("POST", "/translationRequest/retry"),
        ("POST", "/translationRequest/resume"),
        ("POST", "/translationRequest/remove"),
        ("GET", "/schedule/jobs"),
        ("POST", "/schedule/job/start"),
        ("GET", "/schedule/job/automation"),
        ("GET", "/schedule/job/movie"),
        ("GET", "/schedule/job/show"),
        ("POST", "/schedule/job/index/movies"),
        ("POST", "/schedule/job/index/shows"),
        ("DELETE", "/schedule/job/remove/nope"),
        ("POST", "/webhook/radarr"),
        ("POST", "/webhook/sonarr"),
        ("GET", "/image/movie/MediaCover/a"),
        ("GET", "/image/show/MediaCover/a"),
        ("GET", "/statistics"),
        ("GET", "/statistics/daily"),
        ("GET", "/statistics/daily/30"),
        ("POST", "/statistics/reset"),
    ];
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        let s = Server::start(state, temp, false).await;
        for (completed, status, body) in [
            (
                "false",
                403,
                json!({"message":"Onboarding required","onboardingRequired":true}),
            ),
            (
                "true",
                401,
                json!({"message":"Authentication required","authenticated":false}),
            ),
        ] {
            s.state
                .settings
                .set(settings::ONBOARDING_COMPLETED, completed)
                .await
                .unwrap();
            s.state
                .settings
                .set(settings::AUTH_ENABLED, "true")
                .await
                .unwrap();
            for (method, path) in routes {
                let r = s
                    .request(method.parse().unwrap(), &format!("/api{path}"), json!({}))
                    .await;
                assert_eq!(r.status(), status, "{method} {path}");
                assert_eq!(r.json::<Value>().await.unwrap(), body);
            }
        }
        s.state
            .settings
            .set_encrypted(settings::API_KEY, "key")
            .await
            .unwrap();
        assert_eq!(
            s.client
                .get(format!("{}/api/media/movies", s.url))
                .header("X-Api-Key", "key")
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        s.close().await;
        db.close().await.unwrap();
    }
}

// 02 §Media/Subtitle: graph shape, literal search, pagination, cascades and thresholds.
#[tokio::test]
async fn media_queries_and_transactional_inclusion() {
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        let id = movie(&db, temp.path()).await;
        movies::ActiveModel {
            radarr_id: Set(18),
            title: Set("Unavailable".into()),
            path: Set(None),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        std::fs::write(
            temp.path().join("Movie.en.srt"),
            "1\n00:00:00,000 --> 00:00:01,000\nHello\n",
        )
        .unwrap();
        let show = shows::ActiveModel {
            sonarr_id: Set(23),
            title: Set("Show".into()),
            path: Set(temp.path().to_string_lossy().into()),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let season = seasons::ActiveModel {
            show_id: Set(show.id),
            season_number: Set(1),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let ep = episodes::ActiveModel {
            sonarr_id: Set(42),
            episode_number: Set(1),
            title: Set("Episode".into()),
            season_id: Set(season.id),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let s = Server::start(state, temp, false).await;
        let all = s
            .get("/api/media/movies")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(all["totalCount"], 2);
        assert_eq!(all["items"].as_array().unwrap().len(), 1);
        let r = s
            .get("/api/media/movies?searchQuery=%25_&orderBy=Id&ascending=false")
            .await;
        assert_eq!(r.status(), 200);
        let r = r.json::<Value>().await.unwrap();
        assert_eq!(r["totalCount"], 1);
        assert_eq!(r["items"][0]["id"], id);
        assert_eq!(r["items"][0]["subtitles"][0]["format"], ".srt");
        assert_eq!(s.get("/api/media/movies?pageNumber=0").await.status(), 400);
        for (kind, id) in [
            ("Show", show.id),
            ("Season", season.id),
            ("Episode", ep.id),
            ("Movie", id),
        ] {
            let r = s
                .post(
                    "/api/media/include",
                    json!({"mediaType":kind,"id":id,"include":false}),
                )
                .await;
            assert_eq!(r.status(), 200);
            assert_eq!(r.json::<Value>().await.unwrap(), true);
        }
        assert!(
            !episodes::Entity::find_by_id(ep.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .include_in_translation
        );
        assert_eq!(
            s.post(
                "/api/media/include",
                json!({"mediaType":"Movie","id":999,"include":true})
            )
            .await
            .json::<Value>()
            .await
            .unwrap(),
            false
        );
        for kind in ["Movie", "Show"] {
            assert_eq!(
                s.post(
                    "/api/media/include/all",
                    json!({"mediaType":kind,"include":true})
                )
                .await
                .json::<Value>()
                .await
                .unwrap(),
                true
            );
            assert_eq!(
                s.post(
                    "/api/media/threshold",
                    json!({"mediaType":kind,"id":1,"hours":24})
                )
                .await
                .status(),
                200
            );
        }
        assert!(
            episodes::Entity::find_by_id(ep.id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .include_in_translation
        );
        assert_eq!(
            s.get("/api/media/include/summary?mediaType=Episode")
                .await
                .json::<Value>()
                .await
                .unwrap(),
            json!({"included":0,"total":0})
        );
        let r = s
            .get("/api/media/shows")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(r["items"][0]["seasons"][0]["episodes"][0]["id"], ep.id);
        assert!(r["items"][0]["seasons"][0].get("show").is_none());
        assert_eq!(
            s.post("/api/subtitle/all", json!({"path":s.temp.path()}))
                .await
                .json::<Value>()
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            s.post("/api/subtitle/all", json!({"path":"/nonexistent/w2-api"}))
                .await
                .json::<Value>()
                .await
                .unwrap(),
            json!([])
        );
        s.close().await;
        db.close().await.unwrap();
    }
}

// 02 §Webhooks/Image proxy; Q35: no Test/non-Download work, exact validations, ranges.
#[tokio::test]
async fn webhook_validation_and_image_stream_ranges() {
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        let upstream = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v3/MediaCover/1/poster.jpg"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(b"abcdefgh".to_vec())
                    .insert_header("content-type", "image/jpeg"),
            )
            .mount(&upstream)
            .await;
        let s = Server::start(state, temp, false).await;
        let mut expected_jobs = 0;
        for (area, payload) in [
            ("radarr", json!({"movie":{"id":1}})),
            ("sonarr", json!({"series":{"id":1},"episodes":[{"id":2}]})),
        ] {
            let url = format!("/api/webhook/{area}");
            assert_eq!(
                s.post(&url, json!({"eventType":"Download"})).await.status(),
                400
            );

            let ignored = "Webhook ignored. Only Download events trigger processing.";
            for (event, expected) in [
                (Some("Test"), "Test webhook received successfully"),
                (None, ignored),
                (Some("Rename"), ignored),
                (
                    Some("Download"),
                    "Webhook received and queued for processing",
                ),
            ] {
                let mut body = if event == Some("Test") {
                    json!({})
                } else {
                    payload.clone()
                };
                if let Some(event) = event {
                    body["eventType"] = json!(event);
                }
                let response = s.post(&url, body).await;
                assert_eq!(response.status(), 200);
                assert_eq!(
                    response.json::<Value>().await.unwrap(),
                    json!({"message": expected})
                );

                if event == Some("Download") {
                    expected_jobs += 1;
                }
                let jobs = s
                    .state
                    .queue
                    .list_jobs(lingarr_core::jobs::JobFilter {
                        states: vec![],
                        job_type: None,
                        limit: 1000,
                    })
                    .await
                    .unwrap();
                assert_eq!(jobs.len(), expected_jobs, "{area} {event:?}");
            }
        }
        for area in ["movie", "show"] {
            assert_eq!(
                s.get(&format!("/api/image/{area}/invalid")).await.status(),
                404
            );
            assert_eq!(
                s.get(&format!("/api/image/{area}/MediaCover/1/poster.jpg"))
                    .await
                    .status(),
                400
            );
        }
        for (url, key) in [
            (settings::RADARR_URL, settings::RADARR_API_KEY),
            (settings::SONARR_URL, settings::SONARR_API_KEY),
        ] {
            s.state.settings.set(url, &upstream.uri()).await.unwrap();
            s.state.settings.set_encrypted(key, "key").await.unwrap();
        }
        for area in ["movie", "show"] {
            let url = format!("{}/api/image/{area}/api/v3/MediaCover/1/poster.jpg", s.url);
            let r = s.client.get(&url).send().await.unwrap();
            assert_eq!(r.headers()["content-type"], "image/jpeg");
            assert_eq!(r.bytes().await.unwrap().as_ref(), b"abcdefgh");
            for (range, expected) in [("bytes=2-4", "cde"), ("bytes=-2", "gh"), ("bytes=6-", "gh")]
            {
                let r = s
                    .client
                    .get(&url)
                    .header("Range", range)
                    .send()
                    .await
                    .unwrap();
                assert_eq!(r.status(), 206);
                assert_eq!(r.text().await.unwrap(), expected);
            }
            assert_eq!(
                s.client
                    .get(&url)
                    .header("Range", "bytes=99-")
                    .send()
                    .await
                    .unwrap()
                    .status(),
                416
            );
            assert_eq!(
                s.get(&format!("/api/image/{area}/MediaCover/99/missing"))
                    .await
                    .status(),
                404
            );
        }
        s.close().await;
        db.close().await.unwrap();
    }
}

// 02 §Translate/Translation requests/Statistics; Q5,Q22,Q27–29,Q37,Q44.
#[tokio::test]
async fn translation_routes_lifecycle_and_error_shapes() {
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        let id = movie(&db, temp.path()).await;
        let source = temp.path().join("Movie.en.srt");
        std::fs::write(&source, "1\n00:00:00,000 --> 00:00:01,000\nHello\n").unwrap();
        let s = Server::start(state, temp, false).await;
        let body = json!({"mediaId":id,"subtitlePath":source,"subtitleFormat":".ignored","sourceLanguage":"en","targetLanguage":"nl","mediaType":"Movie"});
        let r = s.post("/api/translate/file", body.clone()).await;
        assert_eq!(r.status(), 200);
        let request = r.json::<Value>().await.unwrap()["jobId"].as_i64().unwrap();
        assert_eq!(
            s.post("/api/translate/file", body)
                .await
                .json::<Value>()
                .await
                .unwrap()["jobId"],
            request
        );
        let r = s
            .get(&format!("/api/translationRequest/{request}"))
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(r["progress"], 0);
        assert_eq!(r["events"][0]["status"], "Pending");
        assert_eq!(r["lines"], json!([]));
        assert_eq!(
            s.get("/api/translationRequest/active")
                .await
                .json::<Value>()
                .await
                .unwrap()[0]["status"],
            "Pending"
        );
        assert_eq!(
            s.post("/api/translationRequest/resume", json!({"id":request}))
                .await
                .status(),
            404
        );
        assert_eq!(
            s.post(
                "/api/translationRequest/cancel",
                json!({"Id":request,"title":"ignored"})
            )
            .await
            .status(),
            200
        );
        assert_eq!(
            s.post("/api/translationRequest/cancel", json!({"id":request}))
                .await
                .status(),
            400
        );
        assert_eq!(
            s.post("/api/translationRequest/resume", json!({"id":request}))
                .await
                .status(),
            200
        );
        assert_eq!(
            s.post("/api/translationRequest/cancel", json!({"id":request}))
                .await
                .status(),
            200
        );
        assert_eq!(
            s.post("/api/translationRequest/retry", json!({"id":request}))
                .await
                .status(),
            200
        );
        // 02 and 09 decision 18: an omitted ascending query means true.
        let list = s
            .get("/api/translationRequest/requests")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(list["totalCount"], 2);
        assert_eq!(list["items"][0]["id"], request);
        let asc = s
            .get("/api/translationRequest/requests?OrderBy=CreatedAt&Ascending=true")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(asc["items"], list["items"]);
        let desc = s
            .get("/api/translationRequest/requests?OrderBy=CreatedAt&Ascending=false")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert!(desc["items"][0]["id"].as_i64().unwrap() > request);
        assert_eq!(
            s.post("/api/translationRequest/remove", json!({"id":request}))
                .await
                .status(),
            200
        );
        for action in ["cancel", "retry", "resume", "remove"] {
            let r = s
                .post(
                    &format!("/api/translationRequest/{action}"),
                    json!({"id":9999}),
                )
                .await;
            assert_eq!(r.status(), 404);
            assert!(r.json::<Value>().await.unwrap()["message"].is_string());
        }
        for path in [
            "/api/translationRequest/9999",
            "/api/translationRequest/nope",
            "/api/translate/models?service=deepl",
        ] {
            assert!(s.get(path).await.status().is_client_error());
        }
        assert_eq!(
            s.get("/api/translate/models?service=localai")
                .await
                .json::<Value>()
                .await
                .unwrap(),
            json!({"options":[]})
        );
        assert_eq!(
            s.get("/api/translate/languages")
                .await
                .json::<Value>()
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            164
        );
        assert_eq!(
            s.post(
                "/api/translate/line",
                json!({"subtitleLine":"","sourceLanguage":"en","targetLanguage":"nl"})
            )
            .await
            .text()
            .await
            .unwrap(),
            ""
        );
        // Content always maps domain failures to the fixed 500 {error} contract.
        let r=s.post("/api/translate/content",json!({"arrMediaId":17,"title":"Content","mediaType":"Show","sourceLanguage":"en","targetLanguage":"nl","lines":[{"position":1,"line":"hi"}]})).await;
        assert_eq!(r.status(), 500);
        assert!(r.json::<Value>().await.unwrap()["error"].is_string());
        let r = s
            .post(
                "/api/translate/bulk",
                json!({"mediaIds":[id],"targetLanguage":"nl","mediaType":"Episode"}),
            )
            .await;
        assert_eq!(r.status(), 500);
        assert!(r.json::<Value>().await.unwrap()["error"].is_string());
        assert_eq!(
            s.post(
                "/api/translate/bulk",
                json!({"mediaIds":[],"targetLanguage":"nl","mediaType":"Movie"})
            )
            .await
            .status(),
            200
        );
        for path in [
            "/api/media/include",
            "/api/media/include/all",
            "/api/media/threshold",
            "/api/subtitle/all",
            "/api/translate/file",
            "/api/translate/content",
            "/api/translate/bulk",
            "/api/translate/line",
            "/api/translationRequest/cancel",
            "/api/schedule/job/start",
        ] {
            let r = s.post(path, json!({})).await;
            assert_eq!(r.status(), 400, "{path}");
            assert!(r.json::<Value>().await.unwrap()["message"].is_string());
        }
        for path in [
            "/api/statistics",
            "/api/statistics/daily",
            "/api/statistics/daily/30",
        ] {
            assert_eq!(s.get(path).await.status(), 200);
        }
        assert_eq!(s.get("/api/statistics/daily/nope").await.status(), 400);
        assert_eq!(
            s.post("/api/statistics/reset", Value::Null)
                .await
                .json::<Value>()
                .await
                .unwrap(),
            json!({"message":"Statistics have been reset successfully"})
        );
        let stats = s
            .get("/api/statistics")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(stats["languagePairs"], json!({}));
        assert_eq!(stats["totalFilesTranslated"], 0);
        s.close().await;
        db.close().await.unwrap();
    }
}

// 04 §Startup sequence; 03 §Events; 02 §Translate: real provider HTTP -> SSE -> file.
#[tokio::test]
async fn runtime_recovery_translation_events_and_shutdown() {
    use futures::StreamExt;
    use lingarr_db::entities::enums::{JobState as JobRecordState, TranslationStatus};
    use lingarr_types::translate::FileTranslationRequest;
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        let media_id = movie(&db, temp.path()).await;
        let upstream = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/generate"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"response":"Hallo"}))
                    .set_delay(Duration::from_millis(100)),
            )
            .mount(&upstream)
            .await;
        state
            .settings
            .set_many(
                &[
                    (settings::SERVICE_TYPE.into(), "[\"localai\"]".into()),
                    (
                        settings::LOCAL_AI_ENDPOINT.into(),
                        format!("{}/generate", upstream.uri()),
                    ),
                    (settings::LOCAL_AI_MODEL.into(), "fixture".into()),
                    (settings::ADD_TRANSLATOR_INFO.into(), "false".into()),
                    (settings::USE_SUBTITLE_TAGGING.into(), "false".into()),
                ]
                .into(),
            )
            .await
            .unwrap();
        let source = temp.path().join("Movie.en.srt");
        std::fs::write(&source, "1\n00:00:00,000 --> 00:00:01,000\nHello\n").unwrap();
        let pending = state
            .requests
            .create(FileTranslationRequest {
                media_id,
                subtitle_path: source.to_string_lossy().into(),
                subtitle_format: ".srt".into(),
                source_language: "en".into(),
                target_language: "nl".into(),
                media_type: lingarr_types::enums::MediaType::Movie,
            })
            .await
            .unwrap();
        let old = state.requests.get(pending).await.unwrap().job_id.unwrap();
        jobs::Entity::update_many()
            .col_expr(
                jobs::Column::State,
                sea_orm::sea_query::Expr::value(JobRecordState::Processing),
            )
            .filter(jobs::Column::Id.eq(&old))
            .exec(db.db())
            .await
            .unwrap();
        translation_requests::Entity::update_many()
            .col_expr(
                translation_requests::Column::Status,
                sea_orm::sea_query::Expr::value(TranslationStatus::InProgress),
            )
            .filter(translation_requests::Column::Id.eq(pending))
            .exec(db.db())
            .await
            .unwrap();
        startup::prepare_jobs(&state).await.unwrap();
        assert!(
            jobs::Entity::find_by_id(&old)
                .one(db.db())
                .await
                .unwrap()
                .is_none()
        );
        let recovered = state.requests.get(pending).await.unwrap();
        assert_eq!(
            recovered.status,
            lingarr_types::enums::TranslationStatus::Pending
        );
        assert_ne!(recovered.job_id.as_deref(), Some(old.as_str()));
        // No runner exists yet: recovery cannot claim or execute before this point.
        assert!(upstream.received_requests().await.unwrap().is_empty());
        state.requests.cancel(pending).await.unwrap();
        let s = Server::start(state, temp, true).await;
        let response = s.get("/api/events").await;
        assert_eq!(response.status(), 200);
        let mut stream = response.bytes_stream();
        let _ = stream.next().await.unwrap().unwrap();
        let r=s.post("/api/translate/file",json!({"mediaId":media_id,"subtitlePath":source,"subtitleFormat":".ignored","sourceLanguage":"en","targetLanguage":"nl","mediaType":"Movie"})).await;
        assert_eq!(r.status(), 200);
        let id = r.json::<Value>().await.unwrap()["jobId"].as_i64().unwrap();
        let mut received = String::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(chunk) = stream.next().await {
                received.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
                if received.contains("\"state\":\"Succeeded\"") {
                    break;
                }
            }
        })
        .await
        .unwrap();
        for event in [
            "RequestProgress",
            "LineTranslated",
            "ActiveTranslations",
            "JobStateUpdated",
        ] {
            assert!(received.contains(&format!("event: {event}")), "{received}");
        }
        let detail = s
            .get(&format!("/api/translationRequest/{id}"))
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(detail["status"], "Completed");
        assert_eq!(detail["lines"][0]["target"], "Hallo");
        assert_eq!(detail["progress"], 100);
        let output =
            std::fs::read_to_string(detail["translatedSubtitle"].as_str().unwrap()).unwrap();
        assert!(output.contains("Hallo"));
        let stats = s
            .get("/api/statistics")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(stats["totalFilesTranslated"], 1);
        assert_eq!(stats["languagePairs"]["en:nl"], 1);
        assert_eq!(s.get("/api/translate/line").await.status(), 405);
        let line=s.post("/api/translate/line",json!({"subtitleLine":"Hello","sourceLanguage":"en","targetLanguage":"nl","contextLinesBefore":["before"]})).await;
        assert_eq!(line.status(), 200);
        assert_eq!(line.text().await.unwrap(), "Hallo");
        let content=s.post("/api/translate/content",json!({"arrMediaId":17,"title":"Content","mediaType":"Movie","sourceLanguage":"en","targetLanguage":"nl","lines":[{"position":1,"line":"Hello"}]})).await;
        assert_eq!(content.status(), 200);
        assert_eq!(
            content.json::<Value>().await.unwrap(),
            json!([{"position":1,"line":"Hallo"}])
        );
        let content_id = s
            .get("/api/translationRequest/requests?ascending=false")
            .await
            .json::<Value>()
            .await
            .unwrap()["items"][0]["id"]
            .as_i64()
            .unwrap();
        assert_eq!(
            s.post("/api/translationRequest/retry", json!({"id":content_id}))
                .await
                .status(),
            400
        );
        drop(stream);
        s.close().await;
        db.close().await.unwrap();
    }
}

// 02 §Schedule; 04 §Execution model: list, trigger, one-off enqueue and cancel.
#[tokio::test]
async fn schedule_routes_use_persistent_queue() {
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        startup::prepare_jobs(&state).await.unwrap();
        let s = Server::start(state, temp, false).await;
        let list = s
            .get("/api/schedule/jobs")
            .await
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(list.as_array().unwrap().len(), 4);
        for row in list.as_array().unwrap() {
            assert_eq!(row["timeZoneId"], "UTC");
        }
        assert_eq!(
            s.post("/api/schedule/job/start", json!({"jobName":"NoSuchJob"}))
                .await
                .status(),
            404
        );
        assert_eq!(
            s.post(
                "/api/schedule/job/start",
                json!({"jobName":"StatisticsJob"})
            )
            .await
            .status(),
            200
        );
        for path in ["automation", "movie", "show"] {
            assert_eq!(
                s.get(&format!("/api/schedule/job/{path}")).await.status(),
                200
            );
        }
        for path in ["movies", "shows"] {
            assert_eq!(
                s.post(&format!("/api/schedule/job/index/{path}"), Value::Null)
                    .await
                    .status(),
                200
            );
        }
        let id = s
            .state
            .jobs
            .enqueue(JobKind::Cleanup.request())
            .await
            .unwrap();
        assert_eq!(
            s.request(
                Method::DELETE,
                &format!("/api/schedule/job/remove/{id}"),
                Value::Null
            )
            .await
            .status(),
            200
        );
        assert_eq!(
            s.request(Method::DELETE, "/api/schedule/job/remove/nope", Value::Null)
                .await
                .status(),
            404
        );
        s.close().await;
        db.close().await.unwrap();
    }
}

// 04 §Startup/recovery and worker count; 03 SSE: shutdown cancels in-flight provider
// calls, closes live streams and preserves file requests for next-start recovery.
#[tokio::test]
async fn configured_workers_and_graceful_shutdown_interrupt_running_work() {
    for db in test_databases().await.unwrap() {
        let (state, temp) = Server::state(&db).await;
        let media_id = movie(&db, temp.path()).await;
        let upstream = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/generate"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"response":"late"}))
                    .set_delay(Duration::from_secs(60)),
            )
            .mount(&upstream)
            .await;
        state
            .settings
            .set_many(
                &[
                    (settings::SERVICE_TYPE.into(), "[\"localai\"]".into()),
                    (
                        settings::LOCAL_AI_ENDPOINT.into(),
                        format!("{}/generate", upstream.uri()),
                    ),
                    (settings::LOCAL_AI_MODEL.into(), "fixture".into()),
                ]
                .into(),
            )
            .await
            .unwrap();
        let source = temp.path().join("Movie.en.srt");
        std::fs::write(&source, "1\n00:00:00,000 --> 00:00:01,000\nHello\n").unwrap();
        let s = Server::start(state, temp, true).await;
        let events = s.get("/api/events").await;
        let logs = s.get("/api/logs/stream").await;
        let mut ids = Vec::new();
        for target in ["nl", "fr"] {
            let r=s.post("/api/translate/file",json!({"mediaId":media_id,"subtitlePath":source,"subtitleFormat":".srt","sourceLanguage":"en","targetLanguage":target,"mediaType":"Movie"})).await;
            assert_eq!(r.status(), 200);
            ids.push(r.json::<Value>().await.unwrap()["jobId"].as_i64().unwrap() as i32);
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if upstream.received_requests().await.unwrap().len() == 2 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let requests = s.state.requests.clone();
        s.close().await;
        for id in ids {
            let r = requests.get(id).await.unwrap();
            assert_eq!(
                r.status,
                lingarr_types::enums::TranslationStatus::InProgress
            );
            assert!(r.translated_subtitle.is_none());
        }
        assert!(!events.bytes().await.unwrap().is_empty());
        assert!(logs.bytes().await.is_ok());
        db.close().await.unwrap();
    }
}

// 02 §Translate/models; 09 decisions 9–10: optional service selects the provider;
// an actual provider error is hidden behind the fixed HTTP error message.
#[tokio::test]
async fn model_provider_selection_and_fixed_failure_message() {
    use futures::future::BoxFuture;
    use lingarr_core::{Result, settings::ProviderId, translation::*};
    struct ModelsError(FakeTranslationService);
    impl TranslationService for ModelsError {
        fn provider(&self) -> ProviderId {
            self.0.provider()
        }
        fn model_name(&self) -> BoxFuture<'_, Result<Option<String>>> {
            self.0.model_name()
        }
        fn language_pair(&self, source: &str, target: &str) -> Option<LanguagePair> {
            self.0.language_pair(source, target)
        }
        fn translate<'a>(
            &'a self,
            request: TranslateRequest,
            cancel: &'a tokio_util::sync::CancellationToken,
        ) -> BoxFuture<'a, Result<String>> {
            self.0.translate(request, cancel)
        }
        fn models(&self) -> BoxFuture<'_, Result<lingarr_types::translate::ModelsResponse>> {
            Box::pin(async {
                Err(lingarr_core::LingarrError::Internal(
                    "private provider error".into(),
                ))
            })
        }
    }
    struct Factory;
    impl TranslationServiceFactory for Factory {
        fn create(&self, provider: ProviderId) -> Arc<dyn TranslationService> {
            if provider == ProviderId::DeepSeek {
                Arc::new(ModelsError(FakeTranslationService::new(provider)))
            } else {
                Arc::new(FakeTranslationService::new(provider).with_model(provider.to_string()))
            }
        }
    }
    for db in test_databases().await.unwrap() {
        let (mut state, temp) = Server::state(&db).await;
        state.factory = Arc::new(Factory);
        let s = Server::start(state, temp, false).await;
        for (query, model) in [
            ("", "openai"),
            ("?service=gemini", "gemini"),
            ("?Service=anthropic", "anthropic"),
        ] {
            let r = s.get(&format!("/api/translate/models{query}")).await;
            assert_eq!(r.status(), 200);
            assert_eq!(
                r.json::<Value>().await.unwrap(),
                json!({"options":[{"label":model,"value":model}]})
            );
        }
        let r = s.get("/api/translate/models?service=deepseek").await;
        assert_eq!(r.status(), 500);
        assert_eq!(
            r.json::<Value>().await.unwrap(),
            json!({"message":"Failed to retrieve available models"})
        );
        assert_eq!(
            s.get("/api/translate/models?service=unknown")
                .await
                .status(),
            400
        );
        s.close().await;
        db.close().await.unwrap();
    }
}
