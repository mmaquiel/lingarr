use futures::StreamExt;
use lingarr_core::{
    arr::MediaSync,
    error::LingarrError,
    settings::{self, InMemorySettingsStore, SettingsStore},
};
use lingarr_db::{
    entities::{
        enums::MediaType as DbMediaType, episodes, images, movies, path_mappings, seasons, shows,
    },
    testing::test_databases,
};
use lingarr_integrations::{
    ArrMediaSync, IntegrationClient, IntegrationKind, MovieSync, PathMapper, RadarrClient,
    ShowSync, SonarrClient, models::RadarrMovie, normalize,
};
use lingarr_types::enums::MediaType;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseBackend, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter, QueryOrder, Set, TransactionTrait,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param, query_param_is_missing},
};

fn http() -> reqwest::Client {
    IntegrationClient::http_client().unwrap()
}

fn store(server: &MockServer) -> Arc<InMemorySettingsStore> {
    Arc::new(InMemorySettingsStore::new().with(&[
        (settings::RADARR_URL, &server.uri()),
        (settings::RADARR_API_KEY, "key& +?"),
        (settings::SONARR_URL, &server.uri()),
        (settings::SONARR_API_KEY, "key& +?"),
    ]))
}
async fn serve(server: &MockServer, endpoint: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(endpoint))
        .and(query_param("apikey", "key& +?"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}
fn movie(id: i32) -> Value {
    json!({"id":id,"title":format!("Movie {id}"),"path":"ignored","rootFolderPath":"ignored",
        "added":"2025-01-02T03:04:05+02:00", "hasFile":true,
        "movieFile":{"path":format!(" C:\\movies\\Movie {id}\\file.part.mkv")},
        "images":[{"coverType":"poster","url":"/MediaCover/poster.jpg?cache=1"}], "unused":true})
}
fn show(id: i32) -> Value {
    json!({"id":id,"title":format!("Show {id}"),"path":" C:\\shows\\series", "added":null,
        "seasonFolder":true,"seasons":[{"seasonNumber":1},{"seasonNumber":2}],
        "images":[{"coverType":"poster","url":"/MediaCover/show.jpg?a=1"}]})
}
fn episode(id: i32, season: i32, has_file: bool) -> Value {
    json!({"id":id,"title":format!("Episode {id}"),"seasonNumber":season,"episodeNumber":id,"hasFile":has_file})
}
async fn season_episodes(server: &MockServer, series: i32, season: i32, body: Value) {
    Mock::given(method("GET"))
        .and(path("/api/v3/episode"))
        .and(query_param("seriesId", series.to_string()))
        .and(query_param("seasonNumber", season.to_string()))
        .and(query_param("includeImages", "true"))
        .and(query_param("apikey", "key& +?"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}
async fn episode_file(server: &MockServer, id: i32, file_path: &str) {
    Mock::given(path(format!("/api/v3/episode/{id}")))
        .and(query_param_is_missing("includeImages"))
        .and(query_param("apikey", "key& +?"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"episodeFile":{
            "path":file_path,"dateAdded":"2025-01-02T03:04:05"}})),
        )
        .mount(server)
        .await;
}
async fn mapping(db: &sea_orm::DatabaseConnection, kind: DbMediaType, source: &str, dest: &str) {
    path_mappings::ActiveModel {
        source_path: Set(source.into()),
        destination_path: Set(dest.into()),
        media_type: Set(kind),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap();
}

// 05 §1: replacements, whitespace before drive stripping, and empty input.
#[test]
fn normalization() {
    for (input, expected) in [
        ("", ""),
        (" ", ""),
        (" C:\\a\\b", "/a/b"),
        ("\tD:/a", "/a"),
        ("  /a  ", "/a  "),
        ("x", "x"),
        ("é:/a", "/a"),
    ] {
        assert_eq!(normalize(input), expected);
    }
}

// 05 §1: stored order is id order, substring replacements affect all matches cumulatively.
#[tokio::test]
async fn mapping_order_and_media_filter() {
    for db in test_databases().await.unwrap() {
        mapping(&db, DbMediaType::Movie, "data", "stage").await;
        mapping(&db, DbMediaType::Show, "stage", "wrong").await;
        mapping(&db, DbMediaType::Movie, "stage", "final").await;
        mapping(&db, DbMediaType::Episode, "final", "wrong").await;
        let mapper = PathMapper::load(db.db(), MediaType::Movie).await.unwrap();
        assert_eq!(
            mapper.convert_and_map(" C:\\metadata\\data"),
            "/metafinal/final"
        );
        assert_eq!(mapper.convert_and_map(""), "");
        assert_eq!(
            PathMapper::load(db.db(), MediaType::Show)
                .await
                .unwrap()
                .convert_and_map("/stage/data"),
            "/wrong/data"
        );
        db.close().await.unwrap();
    }
}

// 05 §2 and Q19: decrypted query key (including reserved characters), consumed fields,
// null response, existing query preservation, and status/body errors.
#[tokio::test]
async fn clients_protocol_and_errors() {
    let server = MockServer::start().await;
    let settings = store(&server);
    settings
        .set(settings::RADARR_URL, &format!("{}/prefix/", server.uri()))
        .await
        .unwrap();
    serve(&server, "/prefix/api/v3/movie/7", movie(7)).await;
    let client = RadarrClient::new(settings.clone(), http());
    let response = client.get_movie(7).await.unwrap().unwrap();
    assert_eq!(response.id, 7);
    assert_eq!(response.root_folder_path.as_deref(), Some("ignored"));
    serve(&server, "/prefix/api/v3/movie/8", Value::Null).await;
    assert!(client.get_movie(8).await.unwrap().is_none());
    Mock::given(path("/prefix/api/v3/movie/9"))
        .respond_with(ResponseTemplate::new(503).set_body_string("upstream unavailable"))
        .mount(&server)
        .await;
    let err = client.get_movie(9).await.unwrap_err();
    assert!(
        matches!(err, LingarrError::Http {status:503, ref body} if body == "upstream unavailable")
    );
    season_episodes(&server, 3, 4, json!([episode(9, 4, true)])).await;
    let sonarr = SonarrClient::new(settings.clone(), http());
    assert_eq!(sonarr.get_episodes(3, 4).await.unwrap().unwrap()[0].id, 9);
    Mock::given(path("/api/v3/episode/9"))
        .and(query_param("includeImages", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(episode(9, 4, true)))
        .mount(&server)
        .await;
    assert_eq!(
        sonarr.get_episode(9).await.unwrap().unwrap().season_number,
        4
    );
    episode_file(&server, 9, "/show/season/ep.mkv").await;
    assert_eq!(
        sonarr
            .get_episode_path(9)
            .await
            .unwrap()
            .unwrap()
            .episode_file
            .path
            .as_deref(),
        Some("/show/season/ep.mkv")
    );
    settings
        .set(settings::RADARR_URL, "invalid secret-url")
        .await
        .unwrap();
    let err = client.get_movie(7).await.unwrap_err();
    assert!(!format!("{err:?}").contains("secret-url"));
    assert!(!format!("{err:?}").contains("key&"));
    settings
        .set(settings::RADARR_URL, &server.uri())
        .await
        .unwrap();
    Mock::given(path("/api/v3/movie/10"))
        .respond_with(ResponseTemplate::new(200).set_body_string("bad JSON"))
        .mount(&server)
        .await;
    assert!(
        !client
            .get_movie(10)
            .await
            .unwrap_err()
            .to_string()
            .contains("http")
    );
}

// 05 §2, 02 §Image proxy: missing URL or decrypted key produces no HTTP calls;
// an image fetch instead gives the route's exact configuration error.
#[tokio::test]
async fn not_configured_is_noop() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        for missing in [
            settings::RADARR_URL,
            settings::RADARR_API_KEY,
            settings::SONARR_URL,
            settings::SONARR_API_KEY,
        ] {
            let settings = store(&server);
            if missing.ends_with("api_key") {
                settings.set_encrypted(missing, "").await.unwrap();
            } else {
                settings.set(missing, "").await.unwrap();
            }
            if missing.starts_with("radarr") {
                assert!(
                    RadarrClient::new(settings.clone(), http())
                        .get_movies()
                        .await
                        .unwrap()
                        .is_none()
                );
                assert!(
                    !MovieSync::new(db.db().clone(), settings.clone(), http())
                        .sync_all()
                        .await
                        .unwrap()
                        .configured
                );
            } else {
                assert!(
                    SonarrClient::new(settings.clone(), http())
                        .get_shows()
                        .await
                        .unwrap()
                        .is_none()
                );
                assert!(
                    !ShowSync::new(db.db().clone(), settings.clone(), http())
                        .sync_all()
                        .await
                        .unwrap()
                        .configured
                );
            }
            let kind = if missing.starts_with("radarr") {
                IntegrationKind::Movie
            } else {
                IntegrationKind::Show
            };
            let err = IntegrationClient::new(settings, http())
                .fetch_image(kind, "MediaCover/a")
                .await
                .err()
                .unwrap();
            assert!(matches!(err, LingarrError::ConfigurationMissing(_)));
        }
        assert!(server.received_requests().await.unwrap().is_empty());
        db.close().await.unwrap();
    }
}

// 02 §Image proxy, Q19: first case-insensitive MediaCover, validated segments,
// content type/bytes, fallback content type and upstream failure.
#[tokio::test]
async fn streaming_images() {
    let server = MockServer::start().await;
    let client = IntegrationClient::new(store(&server), http());
    Mock::given(path("/api/v3/mEdIaCoVeR/a/MediaCover/b.jpg"))
        .and(query_param_is_missing("v"))
        .and(query_param("apikey", "key& +?"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/jpeg")
                .set_body_bytes(vec![0, 1, 2, 255]),
        )
        .mount(&server)
        .await;
    let (content_type, mut stream) = client
        .fetch_image(
            IntegrationKind::Movie,
            "prefix/mEdIaCoVeR/a/MediaCover/b.jpg",
        )
        .await
        .unwrap();
    assert_eq!(content_type, "image/jpeg");
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend(chunk.unwrap());
    }
    assert_eq!(bytes, [0, 1, 2, 255]);
    Mock::given(path("/api/v3/MediaCover/default"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    assert_eq!(
        client
            .fetch_image(IntegrationKind::Show, "MediaCover/default")
            .await
            .unwrap()
            .0,
        "application/octet-stream"
    );
    Mock::given(path("/api/v3/MediaCover/missing"))
        .respond_with(ResponseTemplate::new(404).set_body_string("missing"))
        .mount(&server)
        .await;
    assert!(matches!(
        client
            .fetch_image(IntegrationKind::Show, "MediaCover/missing")
            .await,
        Err(LingarrError::Http { status: 404, .. })
    ));
    assert!(matches!(
        client
            .fetch_image(IntegrationKind::Show, "no component")
            .await,
        Err(LingarrError::InvalidInput(_))
    ));
}

// 05 §2: insertion, default include, UTC dates, preserve user flags/threshold/hash,
// skip hasFile=false, image updates/deletions and no-images preservation, cascaded removal.
#[tokio::test]
async fn movie_sync_lifecycle() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let settings = store(&server);
        settings
            .set(settings::RADARR_DEFAULT_INCLUDE, "false")
            .await
            .unwrap();
        mapping(&db, DbMediaType::Movie, "/movies", "/local").await;
        let sync = MovieSync::new(db.db().clone(), settings.clone(), http());
        let mut no_file = movie(2);
        no_file["hasFile"] = json!(false);
        no_file["movieFile"] = Value::Null;
        serve(
            &server,
            "/api/v3/movie/",
            json!([movie(1), no_file, movie(3)]),
        )
        .await;
        let count = sync.sync_all().await.unwrap();
        assert_eq!(
            (
                count.inserted,
                count.skipped,
                count.images_inserted,
                count.batches
            ),
            (2, 1, 2, 1)
        );
        let row = movies::Entity::find()
            .filter(movies::Column::RadarrId.eq(1))
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert!(!row.include_in_translation);
        assert_eq!(row.path.as_deref(), Some("/local/Movie 1"));
        assert_eq!(row.file_name.as_deref(), Some("file.part"));
        assert_eq!(
            row.date_added.unwrap().to_rfc3339(),
            "2025-01-02T01:04:05+00:00"
        );
        let original_id = row.id;
        let created = row.created_at;
        let mut custom = row.into_active_model();
        custom.translation_age_threshold = Set(Some(72));
        custom.media_hash = Set(Some("keep".into()));
        custom.update(db.db()).await.unwrap();
        settings
            .set(settings::RADARR_DEFAULT_INCLUDE, "true")
            .await
            .unwrap();
        let mut updated = movie(1);
        updated["title"] = json!("Updated");
        updated["images"] = json!([
            {"coverType":"poster","url":"new.jpg?cache=2"}, {"coverType":"fanart","url":"art.jpg?x=1"},
            {"coverType":null,"url":"invalid"}, {"coverType":"","url":"invalid"}, {"coverType":"invalid"}]);
        server.reset().await;
        serve(
            &server,
            "/api/v3/movie/",
            json!([updated.clone(), movie(4)]),
        )
        .await;
        let count = sync.sync_all().await.unwrap();
        assert_eq!(
            (
                count.inserted,
                count.updated,
                count.removed,
                count.images_inserted,
                count.images_updated
            ),
            (1, 1, 1, 2, 1)
        );
        let row = movies::Entity::find_by_id(original_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.title, "Updated");
        assert_eq!(row.created_at, created);
        assert!(row.updated_at >= row.created_at);
        assert!(!row.include_in_translation);
        assert_eq!(row.translation_age_threshold, Some(72));
        assert_eq!(row.media_hash.as_deref(), Some("keep"));
        assert!(
            movies::Entity::find()
                .filter(movies::Column::RadarrId.eq(4))
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .include_in_translation
        );
        assert_eq!(
            images::Entity::find()
                .filter(images::Column::MovieId.eq(original_id))
                .count(db.db())
                .await
                .unwrap(),
            2
        );
        // Removing a type, with duplicate input types, still leaves one row per type.
        updated["images"] =
            json!([{"coverType":"fanart","url":"a.jpg"},{"coverType":"fanart","url":"b.jpg?x=1"}]);
        server.reset().await;
        serve(&server, "/api/v3/movie/", json!([updated.clone()])).await;
        let count = sync.sync_all().await.unwrap();
        assert_eq!(count.images_removed, 1);
        let remaining = images::Entity::find().all(db.db()).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].path, "b.jpg");
        for images_value in [json!([]), Value::Null] {
            updated["images"] = images_value;
            server.reset().await;
            serve(&server, "/api/v3/movie/", json!([updated.clone()])).await;
            sync.sync_all().await.unwrap();
            assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 1);
        }
        // A known movie now lacking a file is skipped, but not considered absent.
        updated["hasFile"] = json!(false);
        updated["title"] = json!("Must not change");
        server.reset().await;
        serve(&server, "/api/v3/movie/", json!([updated])).await;
        sync.sync_all().await.unwrap();
        assert_eq!(
            movies::Entity::find_by_id(original_id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .title,
            "Updated"
        );
        server.reset().await;
        serve(&server, "/api/v3/movie/", json!([])).await;
        assert_eq!(sync.sync_all().await.unwrap().removed, 1);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        db.close().await.unwrap();
    }
}

// 05 §2: every season, first file determines season path before mapping, episode
// upsert/cleanup scoped to season, preserve include flags/threshold, parent removal cascades.
#[tokio::test]
async fn show_sync_lifecycle() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let settings = store(&server);
        settings
            .set(settings::SONARR_DEFAULT_INCLUDE, "false")
            .await
            .unwrap();
        mapping(&db, DbMediaType::Show, "/shows", "/local").await;
        mapping(&db, DbMediaType::Show, "/relative", "/mapped").await;
        let sync = ShowSync::new(db.db().clone(), settings.clone(), http());
        let before = chrono::Utc::now();
        serve(&server, "/api/v3/series/", json!([show(1)])).await;
        season_episodes(
            &server,
            1,
            1,
            json!([
                episode(10, 1, false),
                episode(11, 1, true),
                episode(12, 1, true)
            ]),
        )
        .await;
        season_episodes(&server, 1, 2, json!([episode(20, 2, false)])).await;
        episode_file(&server, 11, " C:\\shows\\series\\Season 1\\ep11.mkv").await;
        episode_file(&server, 12, " C:\\shows\\series\\Season 1\\ep12.mkv").await;
        let counts = sync.sync_all().await.unwrap();
        assert_eq!(
            (counts.inserted, counts.seasons, counts.episodes),
            (1, 2, 2)
        );
        let row = shows::Entity::find().one(db.db()).await.unwrap().unwrap();
        assert!(!row.include_in_translation);
        assert_eq!(row.path, "/local/series");
        assert!(row.date_added.unwrap() >= before);
        let show_id = row.id;
        let mut custom = row.into_active_model();
        custom.translation_age_threshold = Set(Some(48));
        custom.update(db.db()).await.unwrap();
        let all_seasons = seasons::Entity::find()
            .order_by_asc(seasons::Column::SeasonNumber)
            .all(db.db())
            .await
            .unwrap();
        assert_eq!(all_seasons.len(), 2);
        assert_eq!(
            all_seasons[0].path.as_deref(),
            Some("/local/series/Season 1")
        );
        assert_eq!(all_seasons[1].path.as_deref(), Some(""));
        assert!(all_seasons.iter().all(|s| !s.include_in_translation));
        let first_id = all_seasons[0].id;
        let ep = episodes::Entity::find()
            .filter(episodes::Column::SonarrId.eq(11))
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        let ep_id = ep.id;
        assert!(!ep.include_in_translation);
        assert_eq!(ep.file_name.as_deref(), Some("ep11"));
        assert_eq!(
            ep.date_added.unwrap().to_rfc3339(),
            "2025-01-02T03:04:05+00:00"
        );
        let mut ep = ep.into_active_model();
        ep.media_hash = Set(Some("keep".into()));
        ep.update(db.db()).await.unwrap();
        settings
            .set(settings::SONARR_DEFAULT_INCLUDE, "true")
            .await
            .unwrap();
        let mut updated = show(1);
        updated["title"] = json!("Changed");
        updated["added"] = json!("2025-02-03T04:00:00-02:00");
        updated["images"] = json!([{"coverType":"fanart","url":"new.jpg?v=2"}]);
        server.reset().await;
        serve(&server, "/api/v3/series/", json!([updated.clone()])).await;
        let mut changed_ep = episode(11, 1, true);
        changed_ep["title"] = json!("Changed ep");
        changed_ep["episodeNumber"] = json!(2);
        season_episodes(&server, 1, 1, json!([changed_ep, episode(13, 1, true)])).await;
        season_episodes(&server, 1, 2, json!([episode(21, 2, true)])).await;
        episode_file(&server, 11, "relative/season/renamed.mkv").await;
        episode_file(&server, 13, "relative/season/new.mkv").await;
        episode_file(&server, 21, " C:\\shows\\series\\Season 2\\ep21.mkv").await;
        let counts = sync.sync_all().await.unwrap();
        assert_eq!(
            (
                counts.updated,
                counts.episodes,
                counts.episodes_removed,
                counts.images_removed
            ),
            (1, 3, 1, 1)
        );
        let row = shows::Entity::find_by_id(show_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.title, "Changed");
        assert!(!row.include_in_translation);
        assert_eq!(row.translation_age_threshold, Some(48));
        assert_eq!(
            row.date_added.unwrap().to_rfc3339(),
            "2025-02-03T06:00:00+00:00"
        );
        let season = seasons::Entity::find_by_id(first_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(season.path.as_deref(), Some("/mapped/season"));
        assert!(!season.include_in_translation);
        let ep = episodes::Entity::find_by_id(ep_id)
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ep.title, "Changed ep");
        assert_eq!(ep.episode_number, 2);
        assert!(!ep.include_in_translation);
        // Episode mapping doesn't add the leading slash that the season rule adds.
        assert_eq!(ep.path.as_deref(), Some("relative/season"));
        assert_eq!(ep.file_name.as_deref(), Some("renamed"));
        assert_eq!(ep.media_hash.as_deref(), Some("keep"));
        assert!(
            episodes::Entity::find()
                .filter(episodes::Column::SonarrId.eq(13))
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .include_in_translation
        );
        assert!(
            episodes::Entity::find()
                .filter(episodes::Column::SonarrId.eq(21))
                .one(db.db())
                .await
                .unwrap()
                .is_some()
        );
        let image = images::Entity::find().one(db.db()).await.unwrap().unwrap();
        assert_eq!(image.r#type, "fanart");
        assert_eq!(image.path, "new.jpg");
        // IDs in the list protect rows even when they no longer have a file.
        server.reset().await;
        updated["images"] = json!([]);
        serve(&server, "/api/v3/series/", json!([updated])).await;
        season_episodes(&server, 1, 1, json!([episode(11, 1, false)])).await;
        season_episodes(&server, 1, 2, json!([episode(21, 2, false)])).await;
        assert_eq!(sync.sync_all().await.unwrap().episodes_removed, 1);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 2);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 1);
        server.reset().await;
        serve(&server, "/api/v3/series/", json!([])).await;
        assert_eq!(sync.sync_all().await.unwrap().removed, 1);
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(seasons::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        db.close().await.unwrap();
    }
}

// 05 §2: fetched then existing movie has no second request; unknown, no file,
// HTTP errors and invalid dates map to None and don't remove unrelated rows.
#[tokio::test]
async fn movie_get_or_sync() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let sync = ArrMediaSync::new(db.db().clone(), store(&server), http());
        serve(&server, "/api/v3/movie/1", movie(1)).await;
        let id = sync.get_or_sync_movie(1).await.unwrap();
        server.reset().await;
        assert_eq!(sync.get_or_sync_movie(1).await, Some(id));
        assert!(server.received_requests().await.unwrap().is_empty());
        let mut missing_file = movie(2);
        missing_file["hasFile"] = json!(false);
        serve(&server, "/api/v3/movie/2", missing_file).await;
        assert_eq!(sync.get_or_sync_movie(2).await, None);
        serve(&server, "/api/v3/movie/3", Value::Null).await;
        assert_eq!(sync.get_or_sync_movie(3).await, None);
        Mock::given(path("/api/v3/movie/4"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        assert_eq!(sync.get_or_sync_movie(4).await, None);
        Mock::given(path("/api/v3/movie/5"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        assert_eq!(sync.get_or_sync_movie(5).await, None);
        let mut invalid = movie(6);
        invalid["added"] = json!("invalid");
        serve(&server, "/api/v3/movie/6", invalid).await;
        assert_eq!(sync.get_or_sync_movie(6).await, None);
        assert_eq!(movies::Entity::find().count(db.db()).await.unwrap(), 1);
        db.close().await.unwrap();
    }
}

// 05 §2: fetched episode synchronizes all seasons in its embedded series,
// existing episode bypasses HTTP, hasFile=false/unknown/no-series/errors return None.
#[tokio::test]
async fn episode_get_or_sync() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let sync = ArrMediaSync::new(db.db().clone(), store(&server), http());
        let mut fetched = episode(11, 1, true);
        fetched["series"] = show(1);
        Mock::given(path("/api/v3/episode/11"))
            .and(query_param("includeImages", "true"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fetched))
            .mount(&server)
            .await;
        season_episodes(&server, 1, 1, json!([episode(11, 1, true)])).await;
        season_episodes(&server, 1, 2, json!([episode(21, 2, true)])).await;
        episode_file(&server, 11, "/shows/Season 1/ep.mkv").await;
        episode_file(&server, 21, "/shows/Season 2/ep.mkv").await;
        let id = sync.get_or_sync_episode(11).await.unwrap();
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 2);
        server.reset().await;
        assert_eq!(sync.get_or_sync_episode(11).await, Some(id));
        assert!(server.received_requests().await.unwrap().is_empty());
        let mut fetched = episode(12, 1, false);
        fetched["series"] = show(1);
        Mock::given(path("/api/v3/episode/12"))
            .and(query_param("includeImages", "true"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fetched))
            .mount(&server)
            .await;
        season_episodes(
            &server,
            1,
            1,
            json!([episode(11, 1, false), episode(12, 1, false)]),
        )
        .await;
        season_episodes(&server, 1, 2, json!([episode(21, 2, false)])).await;
        assert_eq!(sync.get_or_sync_episode(12).await, None);
        for (external, body) in [(13, Value::Null), (14, episode(14, 1, true))] {
            Mock::given(path(format!("/api/v3/episode/{external}")))
                .and(query_param("includeImages", "true"))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(&server)
                .await;
            assert_eq!(sync.get_or_sync_episode(external).await, None);
        }
        Mock::given(path("/api/v3/episode/15"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        assert_eq!(sync.get_or_sync_episode(15).await, None);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 2);
        db.close().await.unwrap();
    }
}

// 05 §2: a 404 from the initial episode lookup resyncs every series, then looks up
// again. A resync may find the requested episode, leave it absent, or fail safely.
#[tokio::test]
async fn episode_404_full_resync() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let sync = ArrMediaSync::new(db.db().clone(), store(&server), http());
        for id in [11, 99] {
            Mock::given(path(format!("/api/v3/episode/{id}")))
                .and(query_param("includeImages", "true"))
                .respond_with(ResponseTemplate::new(404))
                .mount(&server)
                .await;
        }
        serve(&server, "/api/v3/series/", json!([show(1), show(2)])).await;
        for series in [1, 2] {
            season_episodes(
                &server,
                series,
                1,
                json!([episode(series * 10 + 1, 1, true)]),
            )
            .await;
            season_episodes(&server, series, 2, json!([])).await;
            episode_file(&server, series * 10 + 1, "/shows/season/ep.mkv").await;
        }
        assert!(sync.get_or_sync_episode(11).await.is_some());
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 2);
        assert_eq!(sync.get_or_sync_episode(99).await, None);
        server.reset().await;
        Mock::given(path("/api/v3/episode/100"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        Mock::given(path("/api/v3/series/"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        assert_eq!(sync.get_or_sync_episode(100).await, None);
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 2);
        db.close().await.unwrap();
    }
}

// 04 SyncMovieJob / 05 §2: >100 rows cross the batch boundary. A failure in the
// second batch rolls back first-batch inserts, updates/images, and preserves old rows.
#[tokio::test]
async fn movie_batches_and_atomicity() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let settings = store(&server);
        let sync = MovieSync::new(db.db().clone(), settings, http());
        let original: RadarrMovie = serde_json::from_value(movie(1)).unwrap();
        let original_id = sync.sync_movie(&original).await.unwrap().unwrap();
        let mut source: Vec<_> = (1..=101).map(movie).collect();
        source[0]["title"] = json!("Changed");
        source[0]["images"] = json!([{"coverType":"fanart","url":"changed.jpg"}]);
        source[100]["added"] = json!("invalid");
        serve(&server, "/api/v3/movie/", json!(source)).await;
        assert!(sync.sync_all().await.is_err());
        assert_eq!(movies::Entity::find().count(db.db()).await.unwrap(), 1);
        assert_eq!(
            movies::Entity::find_by_id(original_id)
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .title,
            "Movie 1"
        );
        assert_eq!(
            images::Entity::find()
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .r#type,
            "poster"
        );
        source[100] = movie(101);
        server.reset().await;
        serve(&server, "/api/v3/movie/", json!(source)).await;
        let count = sync.sync_all().await.unwrap();
        assert_eq!((count.inserted, count.updated, count.batches), (100, 1, 2));
        assert_eq!(movies::Entity::find().count(db.db()).await.unwrap(), 101);
        server.reset().await;
        serve(&server, "/api/v3/movie/", json!([])).await;
        assert_eq!(sync.sync_all().await.unwrap().removed, 101);
        db.close().await.unwrap();
    }
}

// 04 SyncShowJob / 05 §2: HTTP failure while fetching the 101st show leaves all
// parents, seasons, images and episodes unchanged; successful retry/removal cascade.
#[tokio::test]
async fn show_batches_and_atomicity() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let sync = ShowSync::new(db.db().clone(), store(&server), http());
        let mut source: Vec<_> = (1..=101)
            .map(|id| {
                let mut s = show(id);
                s["seasons"] = json!([]);
                s
            })
            .collect();
        source[100] = show(101);
        serve(&server, "/api/v3/series/", json!(source)).await;
        season_episodes(&server, 101, 1, json!([episode(1011, 1, true)])).await;
        episode_file(&server, 1011, "/shows/season/ep.mkv").await;
        Mock::given(path("/api/v3/episode"))
            .and(query_param("seriesId", "101"))
            .and(query_param("seasonNumber", "2"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        assert!(sync.sync_all().await.is_err());
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(seasons::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        let mut invalid = show(102);
        invalid["added"] = json!("invalid");
        invalid["seasons"] = json!([]);
        let mut failing_source = source.clone();
        failing_source.push(invalid);
        // Fail inside the DB phase after the first batch and show 101's children.
        server.reset().await;
        serve(&server, "/api/v3/series/", json!(failing_source)).await;
        season_episodes(&server, 101, 1, json!([episode(1011, 1, true)])).await;
        episode_file(&server, 1011, "/shows/season/ep.mkv").await;
        season_episodes(&server, 101, 2, json!([])).await;
        assert!(matches!(
            sync.sync_all().await,
            Err(LingarrError::InvalidInput(_))
        ));
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(seasons::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        server.reset().await;
        serve(&server, "/api/v3/series/", json!(source)).await;
        season_episodes(&server, 101, 1, json!([episode(1011, 1, true)])).await;
        episode_file(&server, 1011, "/shows/season/ep.mkv").await;
        season_episodes(&server, 101, 2, json!([])).await;
        let count = sync.sync_all().await.unwrap();
        assert_eq!(
            (count.inserted, count.batches, count.seasons, count.episodes),
            (101, 2, 2, 1)
        );
        server.reset().await;
        serve(&server, "/api/v3/series/", json!([])).await;
        assert_eq!(sync.sync_all().await.unwrap().removed, 101);
        assert_eq!(seasons::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        db.close().await.unwrap();
    }
}

// 05 §2: a 404 during whole-series synchronization also enters the full-resync
// path. The failed fetch makes no database changes before that retry.
#[tokio::test]
async fn episode_file_404_resync() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let sync = ArrMediaSync::new(db.db().clone(), store(&server), http());
        let mut fetched = episode(11, 1, true);
        fetched["series"] = show(1);
        Mock::given(path("/api/v3/episode/11"))
            .and(query_param("includeImages", "true"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fetched))
            .mount(&server)
            .await;
        season_episodes(&server, 1, 1, json!([episode(12, 1, true)])).await;
        Mock::given(path("/api/v3/episode/12"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        serve(&server, "/api/v3/series/", json!([show(2)])).await;
        season_episodes(&server, 2, 1, json!([episode(11, 1, true)])).await;
        season_episodes(&server, 2, 2, json!([])).await;
        episode_file(&server, 11, "/shows/season/ep.mkv").await;
        assert!(sync.get_or_sync_episode(11).await.is_some());
        let rows = shows::Entity::find().all(db.db()).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sonarr_id, 2);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 1);
        db.close().await.unwrap();
    }
}

// 04 SyncMovieJob/SyncShowJob and 05 §2: absent configuration and JSON null
// preserve the complete existing library, including when called through core::arr.
#[tokio::test]
async fn noop_preserves_library() {
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let settings = store(&server);
        let sync = ArrMediaSync::new(db.db().clone(), settings.clone(), http());
        sync.movies
            .sync_movie(&serde_json::from_value(movie(1)).unwrap())
            .await
            .unwrap();
        let mut source = show(1);
        source["seasons"] = json!([]);
        sync.shows
            .sync_show(&serde_json::from_value(source).unwrap())
            .await
            .unwrap();
        settings.set(settings::RADARR_URL, "").await.unwrap();
        settings
            .set_encrypted(settings::SONARR_API_KEY, "")
            .await
            .unwrap();
        sync.sync_movies().await.unwrap();
        sync.sync_shows().await.unwrap();
        assert_eq!(sync.get_or_sync_movie(99).await, None);
        assert_eq!(sync.get_or_sync_episode(99).await, None);
        assert!(server.received_requests().await.unwrap().is_empty());
        settings
            .set(settings::RADARR_URL, &server.uri())
            .await
            .unwrap();
        settings
            .set_encrypted(settings::SONARR_API_KEY, "key& +?")
            .await
            .unwrap();
        serve(&server, "/api/v3/movie/", Value::Null).await;
        serve(&server, "/api/v3/series/", Value::Null).await;
        sync.sync_movies().await.unwrap();
        sync.sync_shows().await.unwrap();
        assert_eq!(movies::Entity::find().count(db.db()).await.unwrap(), 1);
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 1);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 2);
        db.close().await.unwrap();
    }
}

// 02 §Image proxy: decode before validating; no rejected input reaches upstream.
#[tokio::test]
async fn image_paths_cannot_escape_media_cover() {
    let server = MockServer::start().await;
    let settings = store(&server);
    settings
        .set(settings::RADARR_URL, &format!("{}/prefix/", server.uri()))
        .await
        .unwrap();
    let client = IntegrationClient::new(settings, http());
    for path in [
        "MediaCover/../config/host",
        "MediaCover/%2e%2e/config/host",
        "MediaCover/..%2fconfig/host",
        "MediaCover/..%2Fconfig/host",
        "MediaCover/./cover.jpg",
        "MediaCover/%2E/cover.jpg",
        r"MediaCover/..\config/host",
        "MediaCover/%5cconfig/host",
        "MediaCover/cover.jpg?apikey=other",
        "MediaCover/cover.jpg#fragment",
        "MediaCover/cover.jpg%3Fquery",
        "MediaCover/cover.jpg%23fragment",
    ] {
        for kind in [IntegrationKind::Movie, IntegrationKind::Show] {
            assert!(
                matches!(
                    client.fetch_image(kind, path).await,
                    Err(LingarrError::InvalidInput(_))
                ),
                "{path}"
            );
        }
    }
    assert!(server.received_requests().await.unwrap().is_empty());
    Mock::given(path("/prefix/api/v3/mEdIaCoVeR/12/poster%20art.jpg"))
        .and(query_param("apikey", "key& +?"))
        .respond_with(ResponseTemplate::new(200).set_body_string("cover"))
        .expect(1)
        .mount(&server)
        .await;
    let (_, mut stream) = client
        .fetch_image(
            IntegrationKind::Movie,
            "ignored/mEdIaCoVeR/12/poster%20art.jpg",
        )
        .await
        .unwrap();
    assert_eq!(stream.next().await.unwrap().unwrap(), b"cover");
}

// 04 / 05 §2: timeouts on parent lists, season lists and files leave the full
// library untouched. With nine pool slots reserved, a concurrent writer proves
// the sync holds no transaction even while HTTP is pending (also on full resync).
#[tokio::test]
async fn slow_upstream_never_holds_a_transaction() {
    let databases = test_databases().await.unwrap();
    if std::env::var_os("LINGARR_TEST_POSTGRES_URL").is_some() {
        assert!(
            databases
                .iter()
                .any(|db| db.get_database_backend() == DatabaseBackend::Postgres)
        );
    }
    for db in databases {
        eprintln!(
            "Timeout/transaction regression exercising {:?}",
            db.get_database_backend()
        );
        let server = MockServer::start().await;
        let settings = store(&server);
        let seed = ArrMediaSync::new(db.db().clone(), settings.clone(), http());
        seed.movies
            .sync_movie(&serde_json::from_value(movie(1)).unwrap())
            .await
            .unwrap();
        season_episodes(&server, 1, 1, json!([episode(11, 1, true)])).await;
        season_episodes(&server, 1, 2, json!([])).await;
        episode_file(&server, 11, "/shows/season/original.mkv").await;
        seed.shows
            .sync_show(&serde_json::from_value(show(1)).unwrap())
            .await
            .unwrap();
        let old_movies = movies::Entity::find().all(db.db()).await.unwrap();
        let old_shows = shows::Entity::find().all(db.db()).await.unwrap();
        let old_seasons = seasons::Entity::find().all(db.db()).await.unwrap();
        let old_episodes = episodes::Entity::find().all(db.db()).await.unwrap();
        let old_images = images::Entity::find()
            .order_by_asc(images::Column::Id)
            .all(db.db())
            .await
            .unwrap();
        let mut reserved = Vec::new();
        for _ in 0..9 {
            reserved.push(db.begin().await.unwrap());
        }
        for scenario in ["movies", "series", "season", "file", "single", "resync"] {
            server.reset().await;
            let mut changed = show(1);
            changed["title"] = json!("Should never be saved");
            let endpoint = match scenario {
                "movies" => "/api/v3/movie/",
                "series" => "/api/v3/series/",
                "season" => "/api/v3/episode",
                _ => "/api/v3/episode/11",
            };
            if scenario != "series" {
                serve(&server, "/api/v3/series/", json!([changed.clone()])).await;
            }
            if scenario != "season" {
                season_episodes(&server, 1, 1, json!([episode(11, 1, true)])).await;
            }
            season_episodes(&server, 1, 2, json!([])).await;
            if scenario == "single" {
                let mut fetched = episode(99, 1, true);
                fetched["series"] = changed;
                Mock::given(path("/api/v3/episode/99"))
                    .respond_with(ResponseTemplate::new(200).set_body_json(fetched))
                    .mount(&server)
                    .await;
            } else if scenario == "resync" {
                Mock::given(path("/api/v3/episode/99"))
                    .respond_with(ResponseTemplate::new(404))
                    .mount(&server)
                    .await;
            }
            let reached = Arc::new(tokio::sync::Notify::new());
            let notify = reached.clone();
            Mock::given(path(endpoint))
                .respond_with(move |_: &wiremock::Request| {
                    notify.notify_one();
                    ResponseTemplate::new(200)
                        .set_delay(Duration::from_secs(6))
                        .set_body_json(json!([]))
                })
                .mount(&server)
                .await;
            let transport = reqwest::Client::builder()
                .timeout(Duration::from_millis(2500))
                .connect_timeout(Duration::from_millis(200))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap();
            let sync = ArrMediaSync::new(db.db().clone(), settings.clone(), transport);
            let task = tokio::spawn(async move {
                match scenario {
                    "movies" => sync.sync_movies().await,
                    "single" | "resync" => {
                        assert_eq!(sync.get_or_sync_episode(99).await, None);
                        Ok(())
                    }
                    _ => sync.sync_shows().await,
                }
            });
            tokio::time::timeout(Duration::from_secs(2), reached.notified())
                .await
                .unwrap();
            assert!(
                !task.is_finished(),
                "{scenario}: request should still be pending"
            );
            let probe = async {
                let tx = db.begin().await.unwrap();
                let mut row = old_shows[0].clone().into_active_model();
                row.title = Set("Concurrent write".into());
                row.update(&tx).await.unwrap();
                tx.rollback().await.unwrap();
            };
            // Generous margins: the probe only has to finish before the 2.5 s HTTP timeout,
            // and the full workspace test run can be slow.
            tokio::time::timeout(Duration::from_millis(1500), probe)
                .await
                .expect("pending HTTP must leave a pool slot and permit writes");
            assert!(
                !task.is_finished(),
                "probe must finish before the HTTP timeout"
            );
            let result = tokio::time::timeout(Duration::from_secs(5), task)
                .await
                .unwrap()
                .unwrap();
            if scenario != "single" && scenario != "resync" {
                assert!(
                    matches!(result, Err(LingarrError::Internal(_))),
                    "{scenario}"
                );
            }
            // These reads also prove the last connection is released after failure.
            tokio::time::timeout(Duration::from_secs(1), async {
                assert_eq!(
                    movies::Entity::find().all(db.db()).await.unwrap(),
                    old_movies
                );
                assert_eq!(shows::Entity::find().all(db.db()).await.unwrap(), old_shows);
                assert_eq!(
                    seasons::Entity::find().all(db.db()).await.unwrap(),
                    old_seasons
                );
                assert_eq!(
                    episodes::Entity::find().all(db.db()).await.unwrap(),
                    old_episodes
                );
                assert_eq!(
                    images::Entity::find()
                        .order_by_asc(images::Column::Id)
                        .all(db.db())
                        .await
                        .unwrap(),
                    old_images
                );
            })
            .await
            .expect("timeout must not leave a transaction open");
        }
        for tx in reserved {
            tx.rollback().await.unwrap();
        }
        db.close().await.unwrap();
    }
}

#[derive(Clone, Default)]
struct WarningCapture(Arc<Mutex<String>>);

tokio::task_local! {
    static ACTIVE_WARNING_CAPTURE: WarningCapture;
}

struct WarningSubscriber;

fn install_warning_subscriber() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        tracing::subscriber::set_global_default(WarningSubscriber)
            .expect("warning capture subscriber is the only global subscriber in this test binary");
    });
}

impl tracing::Subscriber for WarningSubscriber {
    fn register_callsite(
        &self,
        metadata: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        if metadata.target().starts_with("lingarr_integrations")
            && *metadata.level() == tracing::Level::WARN
        {
            // The active task-local capture changes at runtime, so this callsite
            // must be checked for each event instead of being cached as never.
            tracing::subscriber::Interest::sometimes()
        } else {
            tracing::subscriber::Interest::never()
        }
    }

    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("lingarr_integrations")
            && *metadata.level() == tracing::Level::WARN
            && ACTIVE_WARNING_CAPTURE.try_with(|_| ()).is_ok()
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let Ok(capture) = ACTIVE_WARNING_CAPTURE.try_with(Clone::clone) else {
            return;
        };
        struct Fields(String);
        impl tracing::field::Visit for Fields {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write;
                write!(&mut self.0, "{}={value:?} ", field.name()).unwrap();
            }
        }
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        capture.0.lock().unwrap().push_str(&fields.0);
    }
}

// 05 §2 / Q19: warnings retain error variants/statuses, never URLs, keys, bodies
// or database/source messages that might contain them.
#[tokio::test]
async fn get_or_sync_warnings_are_diagnostic_and_secret_free() {
    install_warning_subscriber();
    for db in test_databases().await.unwrap() {
        let server = MockServer::start().await;
        let settings = store(&server);
        let sync = ArrMediaSync::new(db.db().clone(), settings.clone(), http());
        let capture = WarningCapture::default();
        ACTIVE_WARNING_CAPTURE
            .scope(capture.clone(), async {
                Mock::given(path("/api/v3/movie/1"))
                    .respond_with(
                        ResponseTemplate::new(401)
                            .set_body_string(format!("{}?apikey=key& +?", server.uri())),
                    )
                    .mount(&server)
                    .await;
                assert_eq!(sync.get_or_sync_movie(1).await, None);
                Mock::given(path("/api/v3/episode/1"))
                    .respond_with(
                        ResponseTemplate::new(503)
                            .set_body_string(format!("{}?apikey=key& +?", server.uri())),
                    )
                    .mount(&server)
                    .await;
                assert_eq!(sync.get_or_sync_episode(1).await, None);
                Mock::given(path("/api/v3/episode/2"))
                    .respond_with(ResponseTemplate::new(404))
                    .mount(&server)
                    .await;
                serve(&server, "/api/v3/series/", json!([])).await;
                assert_eq!(sync.get_or_sync_episode(2).await, None);
                settings
                    .set(settings::RADARR_URL, "invalid secret-url")
                    .await
                    .unwrap();
                assert_eq!(sync.get_or_sync_movie(2).await, None);
            })
            .await;
        let logs = capture.0.lock().unwrap().clone();
        assert!(logs.contains("Movie get-or-sync failed"));
        assert!(logs.contains("Episode get-or-sync failed"));
        assert!(logs.contains("error=\"Http\""));
        assert!(logs.contains("error=\"InvalidInput\""));
        for status in [401, 503, 404, 400] {
            assert!(logs.contains(&format!("status={status}")), "{logs}");
        }
        for secret in [
            server.uri().as_str(),
            "http://",
            "apikey",
            "key&",
            "secret-url",
        ] {
            assert!(!logs.contains(secret), "secret in captured logs");
        }
        db.close().await.unwrap();
    }
}
