use super::{DbConfig, DbSettingsStore, Encryptor, connect, entities, migrate, migration, testing};
use chrono::{TimeZone, Utc};
use entities::enums::{MediaType, TranslationStatus};
use entities::*;
use lingarr_core::{
    error::LingarrError,
    settings::{DEFAULTS, SettingsMap, SettingsStore},
};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ConnectionTrait, DbBackend, EntityTrait, IntoActiveModel,
    ModelTrait, PaginatorTrait, Set,
};
use sea_orm_migration::{MigratorTrait, SchemaManager};

async fn movie(db: &sea_orm::DatabaseConnection) -> movies::Model {
    movies::ActiveModel {
        radarr_id: Set(12),
        title: Set("Movie".into()),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}
async fn show(db: &sea_orm::DatabaseConnection) -> shows::Model {
    shows::ActiveModel {
        sonarr_id: Set(23),
        title: Set("Show".into()),
        path: Set("/shows".into()),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}
async fn request(db: &sea_orm::DatabaseConnection) -> translation_requests::Model {
    translation_requests::ActiveModel {
        title: Set("Translate".into()),
        source_language: Set("en".into()),
        target_language: Set("sv".into()),
        media_type: Set(MediaType::Movie),
        status: Set(TranslationStatus::Pending),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

// 07 §Tables, §Settings catalogue; 09 decisions 3, 12; Q10: complete baseline and seeds.
#[tokio::test]
async fn baseline_and_defaults_are_idempotent() {
    for db in testing::test_databases().await.unwrap() {
        let manager = SchemaManager::new(db.db());
        for table in [
            "settings",
            "movies",
            "shows",
            "seasons",
            "episodes",
            "images",
            "path_mappings",
            "translation_requests",
            "translation_request_events",
            "translation_request_lines",
            "statistics",
            "daily_statistics",
            "users",
            "jobs",
            "recurring_jobs",
            "job_locks",
        ] {
            assert!(manager.has_table(table).await.unwrap(), "missing {table}");
        }
        assert_eq!(
            settings::Entity::find().count(db.db()).await.unwrap(),
            DEFAULTS.len() as u64
        );
        for &(key, value) in DEFAULTS {
            assert_eq!(
                settings::Entity::find_by_id(key)
                    .one(db.db())
                    .await
                    .unwrap()
                    .unwrap()
                    .value,
                value
            );
        }
        let store = DbSettingsStore::new(
            db.db().clone(),
            Encryptor::new(tempfile::tempdir().unwrap().path()).unwrap(),
        );
        store.set("theme", "dark").await.unwrap();
        migrate(&db).await.unwrap();
        assert_eq!(store.get("theme").await.unwrap().as_deref(), Some("dark"));
        assert_eq!(
            migration::Migrator::get_applied_migrations(db.db())
                .await
                .unwrap()
                .len(),
            1
        );
        let stats = <statistics::ActiveModel as Default>::default()
            .insert(db.db())
            .await
            .unwrap();
        assert_eq!(stats.language_pairs_json, "{}");
        assert_eq!(stats.translations_by_service_json, "{}");
        assert_eq!(stats.total_lines_translated, 0);
        assert_eq!(stats.total_episodes, 0);
        db.close().await.unwrap();
    }
}

// 07 §Behaviours: cascading media hierarchy, images, request events and lines.
#[tokio::test]
async fn foreign_keys_and_cascades() {
    for db in testing::test_databases().await.unwrap() {
        let parent = show(&db).await;
        let season = seasons::ActiveModel {
            show_id: Set(parent.id),
            season_number: Set(1),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        episodes::ActiveModel {
            season_id: Set(season.id),
            sonarr_id: Set(4),
            episode_number: Set(1),
            title: Set("episode".into()),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        images::ActiveModel {
            r#type: Set("poster".into()),
            path: Set("/image".into()),
            show_id: Set(Some(parent.id)),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        let other = show(&db).await;
        parent.delete(db.db()).await.unwrap();
        assert_eq!(shows::Entity::find().count(db.db()).await.unwrap(), 1);
        assert!(
            shows::Entity::find_by_id(other.id)
                .one(db.db())
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(seasons::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(episodes::Entity::find().count(db.db()).await.unwrap(), 0);
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        let m = movie(&db).await;
        images::ActiveModel {
            r#type: Set("poster".into()),
            path: Set("/movie".into()),
            movie_id: Set(Some(m.id)),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        m.delete(db.db()).await.unwrap();
        assert_eq!(images::Entity::find().count(db.db()).await.unwrap(), 0);
        let r = request(&db).await;
        translation_request_events::ActiveModel {
            translation_request_id: Set(r.id),
            status: Set(TranslationStatus::Pending),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        translation_request_lines::ActiveModel {
            translation_request_id: Set(r.id),
            position: Set(1),
            source: Set("hello".into()),
            target: Set("hej".into()),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        r.delete(db.db()).await.unwrap();
        assert_eq!(
            translation_request_events::Entity::find()
                .count(db.db())
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            translation_request_lines::Entity::find()
                .count(db.db())
                .await
                .unwrap(),
            0
        );
        assert!(
            seasons::ActiveModel {
                show_id: Set(-1),
                season_number: Set(1),
                ..Default::default()
            }
            .insert(db.db())
            .await
            .is_err()
        );
    }
}

// 07 §Tables: insert/save timestamps and UTC round-trip, including users (no updated_at).
#[tokio::test]
async fn timestamps_and_utc() {
    for db in testing::test_databases().await.unwrap() {
        let before = Utc::now();
        let m = movie(&db).await;
        assert!(m.include_in_translation);
        assert!(m.created_at >= before);
        assert_eq!(m.created_at, m.updated_at);
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        let mut changed = m.clone().into_active_model();
        changed.title = Set("changed".into());
        let changed = changed.update(db.db()).await.unwrap();
        assert_eq!(changed.created_at, m.created_at);
        assert!(changed.updated_at > m.updated_at);
        let at = chrono::FixedOffset::east_opt(7200)
            .unwrap()
            .with_ymd_and_hms(2025, 3, 1, 12, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let mut active = changed.into_active_model();
        active.date_added = Set(Some(at));
        let persisted = active.save(db.db()).await.unwrap();
        let reloaded = movies::Entity::find_by_id(persisted.id.unwrap())
            .one(db.db())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            reloaded.date_added,
            Some(Utc.with_ymd_and_hms(2025, 3, 1, 10, 0, 0).unwrap())
        );
        let user = users::ActiveModel {
            username: Set("admin".into()),
            password_hash: Set("hash".into()),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        assert!(user.created_at >= before);
        let created = user.created_at;
        let mut user = user.into_active_model();
        user.last_login_at = Set(Some(at));
        assert_eq!(user.update(db.db()).await.unwrap().created_at, created);
        if db.get_database_backend() == DbBackend::Postgres {
            let row = db
                .query_one_raw(sea_orm::Statement::from_string(
                    DbBackend::Postgres,
                    "SHOW TIME ZONE",
                ))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(row.try_get::<String>("", "TimeZone").unwrap(), "UTC");
        }
    }
}

// 07 §Behaviours; core SettingChanged contract; Q12, Q23, Q34.
#[tokio::test]
async fn settings_transactions_cache_and_encryption() {
    for db in testing::test_databases().await.unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let encryptor = Encryptor::new(dir.path()).unwrap();
        let store = DbSettingsStore::new(db.db().clone(), encryptor.clone());
        let clone = store.clone();
        assert_eq!(
            store.get("theme").await.unwrap().as_deref(),
            Some("lingarr")
        );
        assert!(matches!(
            store.set("missing", "bad").await,
            Err(LingarrError::UnknownSetting(_))
        ));
        assert!(store.get("missing").await.unwrap().is_none());
        assert!(store.set_encrypted("missing", "bad").await.is_err());
        let values = [
            ("theme".into(), "changed".into()),
            ("zz_missing".into(), "bad".into()),
        ]
        .into();
        assert!(store.set_many(&values).await.is_err());
        assert_eq!(
            settings::Entity::find_by_id("theme")
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .value,
            "lingarr"
        );
        let change = store.set("theme", "dark").await.unwrap().unwrap();
        assert_eq!(change.previous, "lingarr");
        assert_eq!(clone.get("theme").await.unwrap().as_deref(), Some("dark"));
        assert!(store.set("theme", "dark").await.unwrap().is_none());
        let values: SettingsMap = [
            ("theme".into(), "light".into()),
            ("locale".into(), "sv".into()),
        ]
        .into();
        assert_eq!(
            store
                .set_many(&values)
                .await
                .unwrap()
                .iter()
                .map(|c| c.key.as_str())
                .collect::<Vec<_>>(),
            ["locale", "theme"]
        );
        assert_eq!(
            store
                .get_many(&["theme", "locale", "missing"])
                .await
                .unwrap(),
            values
        );
        // A missing seeded row forces rollback after the earlier key's update.
        settings::Entity::delete_by_id("theme")
            .exec(db.db())
            .await
            .unwrap();
        let values = [
            ("locale".into(), "xx".into()),
            ("theme".into(), "new".into()),
        ]
        .into();
        assert!(store.set_many(&values).await.is_err());
        assert_eq!(
            settings::Entity::find_by_id("locale")
                .one(db.db())
                .await
                .unwrap()
                .unwrap()
                .value,
            "sv"
        );
        assert_eq!(store.get("locale").await.unwrap().as_deref(), Some("sv"));
        assert!(
            store
                .set_encrypted("api_key", "sëcret")
                .await
                .unwrap()
                .is_some()
        );
        let cipher = store.get("api_key").await.unwrap().unwrap();
        assert!(cipher.starts_with("v1:"));
        assert_eq!(
            store.get_decrypted("api_key").await.unwrap().as_deref(),
            Some("sëcret")
        );
        assert!(
            store
                .set_encrypted("api_key", "sëcret")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            store
                .get_many_decrypted(&["api_key", "missing"])
                .await
                .unwrap()
                .get("api_key")
                .unwrap(),
            "sëcret"
        );
        let change = store
            .set_encrypted("api_key", "new")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            encryptor.decrypt("api_key", &change.previous).as_deref(),
            Some("sëcret")
        );
        store.set("api_key", "broken cipher").await.unwrap();
        assert!(encryptor.decrypt("api_key", "broken cipher").is_none());
        assert_eq!(
            store.get_decrypted("api_key").await.unwrap().as_deref(),
            Some("")
        );
        store.set_encrypted("api_key", "").await.unwrap();
        assert_eq!(store.get("api_key").await.unwrap().as_deref(), Some(""));
        store.set("auth_enabled", "TRUE").await.unwrap();
        assert!(!store.get_bool("auth_enabled").await.unwrap());
    }
}

// 07 §Behaviours: per-key invalidation leaves unrelated cached values intact.
#[tokio::test]
async fn unrelated_cache_entries_survive_writes() {
    for db in testing::test_databases().await.unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let store = DbSettingsStore::new(db.db().clone(), Encryptor::new(dir.path()).unwrap());
        assert_eq!(store.get("locale").await.unwrap().as_deref(), Some("en"));
        let mut locale = settings::Entity::find_by_id("locale")
            .one(db.db())
            .await
            .unwrap()
            .unwrap()
            .into_active_model();
        locale.value = Set("sv".into());
        locale.update(db.db()).await.unwrap();
        store.set("theme", "dark").await.unwrap();
        assert_eq!(store.get("locale").await.unwrap().as_deref(), Some("en"));
        store.set("locale", "sv").await.unwrap();
        assert_eq!(store.get("locale").await.unwrap().as_deref(), Some("sv"));
    }
}

// 07 §Behaviours; 09 decision 5: mode, stable key, fresh nonce, format and authentication.
#[test]
fn encryptor_file_and_envelopes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Keys");
    let encryptor = Encryptor::new(&path).unwrap();
    let key = path.join("lingarr.key");
    assert_eq!(std::fs::read(&key).unwrap().len(), 32);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&key).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let value = encryptor.encrypt("secret 🦀").unwrap();
    assert_ne!(value, encryptor.encrypt("secret 🦀").unwrap());
    assert_eq!(
        Encryptor::new(&path)
            .unwrap()
            .decrypt("api_key", &value)
            .as_deref(),
        Some("secret 🦀")
    );
    assert_eq!(encryptor.encrypt("").unwrap(), "");
    assert_eq!(encryptor.decrypt("api_key", "").as_deref(), Some(""));
    for invalid in ["plaintext", "v2:abc", "v1:??", "v1:AAAA"] {
        assert!(encryptor.decrypt("api_key", invalid).is_none());
    }
    use base64::{Engine, prelude::BASE64_STANDARD};
    let mut bytes = BASE64_STANDARD
        .decode(value.strip_prefix("v1:").unwrap())
        .unwrap();
    assert_eq!(bytes.len(), 12 + "secret 🦀".len() + 16);
    bytes[12] ^= 1;
    assert!(
        encryptor
            .decrypt("api_key", &format!("v1:{}", BASE64_STANDARD.encode(bytes)))
            .is_none()
    );
    let wrong = tempfile::tempdir().unwrap();
    assert!(
        Encryptor::new(wrong.path())
            .unwrap()
            .decrypt("api_key", &value)
            .is_none()
    );
    std::fs::write(key, [0; 31]).unwrap();
    assert!(Encryptor::new(path).is_err());
}

// 07 §Behaviours: racing first starts all load the same complete key.
#[test]
fn simultaneous_key_creation() {
    let dir = tempfile::tempdir().unwrap();
    let encryptors = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..16)
            .map(|_| scope.spawn(|| Encryptor::new(dir.path()).unwrap()))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let value = encryptors[0].encrypt("secret").unwrap();
    for encryptor in encryptors {
        assert_eq!(
            encryptor.decrypt("api_key", &value).as_deref(),
            Some("secret")
        );
    }
}

// 07 §Tables: integers map to domain enums; derived API job states cannot be persisted.
#[test]
fn enum_ordinals() {
    for (i, v) in [
        MediaType::Movie,
        MediaType::Show,
        MediaType::Season,
        MediaType::Episode,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(v.to_value(), i as i32);
        let wire: lingarr_types::enums::MediaType = v.into();
        assert_eq!(wire as i32, i as i32);
        assert_eq!(MediaType::from(wire), v);
    }
    for (i, v) in [
        TranslationStatus::Pending,
        TranslationStatus::InProgress,
        TranslationStatus::Completed,
        TranslationStatus::Failed,
        TranslationStatus::Cancelled,
        TranslationStatus::Interrupted,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(v.to_value(), i as i32);
        assert_eq!(
            TranslationStatus::from(lingarr_types::enums::TranslationStatus::from(v)),
            v
        );
    }
    for (i, v) in [
        enums::MatchTier::Exact,
        enums::MatchTier::AliasEquivalent,
        enums::MatchTier::ScriptEquivalent,
        enums::MatchTier::NeutralEquivalent,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(v.to_value(), i as i32);
        assert_eq!(
            enums::MatchTier::from(lingarr_types::enums::MatchTier::from(v)),
            v
        );
    }
    for (i, v) in [
        enums::JobState::Enqueued,
        enums::JobState::Processing,
        enums::JobState::Succeeded,
        enums::JobState::Failed,
        enums::JobState::Cancelled,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(v.to_value(), i as i32);
        assert_eq!(
            enums::JobState::try_from(lingarr_types::enums::JobState::from(v)).unwrap(),
            v
        );
        assert_eq!(
            enums::JobState::from(lingarr_core::jobs::JobRecordState::from(v)),
            v
        );
    }
    assert!(enums::JobState::try_from(lingarr_types::enums::JobState::Scheduled).is_err());
    assert!(enums::JobState::try_from(lingarr_types::enums::JobState::Planned).is_err());
}

// 07 §Tables; testing contract: parallel calls own different databases and clean up.
#[tokio::test]
async fn isolated_databases() {
    let (a, b) = tokio::join!(testing::test_databases(), testing::test_databases());
    let a = a.unwrap();
    let b = b.unwrap();
    assert_eq!(a.len(), b.len());
    for (a, b) in a.into_iter().zip(b) {
        movie(&a).await;
        assert_eq!(movies::Entity::find().count(b.db()).await.unwrap(), 0);
        if a.get_database_backend() == DbBackend::Postgres {
            let sql = sea_orm::Statement::from_string(
                DbBackend::Postgres,
                "SELECT current_database() AS name",
            );
            let name: String = a
                .query_one_raw(sql)
                .await
                .unwrap()
                .unwrap()
                .try_get("", "name")
                .unwrap();
            let url = std::env::var("LINGARR_TEST_POSTGRES_URL").unwrap();
            let admin = connect(DbConfig::Postgres { url }).await.unwrap();
            a.close().await.unwrap();
            let query = sea_orm::Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT datname FROM pg_database WHERE datname = $1",
                [name.into()],
            );
            assert!(admin.query_one_raw(query).await.unwrap().is_none());
            admin.close().await.unwrap();
        } else {
            a.close().await.unwrap();
        }
        b.close().await.unwrap();
    }
}

// 08 §Environment variables: every pooled connection gets the SQLite pragmas or UTC.
#[tokio::test]
async fn connection_policy_on_entire_pool() {
    use sea_orm::TransactionTrait;
    for db in testing::test_databases().await.unwrap() {
        let transactions = futures::future::join_all((0..10).map(|_| db.begin())).await;
        for tx in transactions {
            let tx = tx.unwrap();
            let backend = db.get_database_backend();
            if backend == DbBackend::Sqlite {
                for (pragma, expected) in [
                    ("foreign_keys", 1_i64),
                    ("busy_timeout", 120_000),
                    ("synchronous", 1),
                ] {
                    let sql = sea_orm::Statement::from_string(backend, format!("PRAGMA {pragma}"));
                    let row = tx.query_one_raw(sql).await.unwrap().unwrap();
                    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), expected);
                }
                let row = tx
                    .query_one_raw(sea_orm::Statement::from_string(
                        backend,
                        "PRAGMA journal_mode",
                    ))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(row.try_get::<String>("", "journal_mode").unwrap(), "wal");
            } else {
                let row = tx
                    .query_one_raw(sea_orm::Statement::from_string(backend, "SHOW TIME ZONE"))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(row.try_get::<String>("", "TimeZone").unwrap(), "UTC");
            }
            tx.rollback().await.unwrap();
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/a?#.db");
    let db = connect(DbConfig::Sqlite { path: path.clone() })
        .await
        .unwrap();
    assert!(path.exists());
    db.close().await.unwrap();
    assert!(
        connect(DbConfig::Postgres {
            url: "sqlite::memory:".into()
        })
        .await
        .is_err()
    );
}

// 07 §translation_request_events: append-only, no consecutive duplicate statuses,
// order by created_at then id; parallel appends must also deduplicate the first event.
#[tokio::test]
async fn request_event_history() {
    use crate::request_events::append;
    use lingarr_types::enums::TranslationStatus as Status;
    use sea_orm::{ColumnTrait, QueryFilter, QueryOrder};
    for db in testing::test_databases().await.unwrap() {
        let request = request(&db).await;
        let results = futures::future::join_all(
            (0..16).map(|_| append(&db, request.id, Status::Pending, None)),
        )
        .await;
        assert_eq!(
            results
                .into_iter()
                .map(Result::unwrap)
                .filter(Option::is_some)
                .count(),
            1
        );
        assert!(
            append(&db, request.id, Status::InProgress, Some("started".into()))
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            append(&db, request.id, Status::InProgress, None)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            append(&db, request.id, Status::Pending, None)
                .await
                .unwrap()
                .is_some()
        );
        // Force a timestamp tie: id is the required tiebreaker.
        translation_request_events::Entity::update_many()
            .col_expr(
                translation_request_events::Column::CreatedAt,
                sea_orm::sea_query::Expr::value(request.created_at),
            )
            .filter(translation_request_events::Column::TranslationRequestId.eq(request.id))
            .exec(db.db())
            .await
            .unwrap();
        assert!(
            append(&db, request.id, Status::Pending, None)
                .await
                .unwrap()
                .is_none()
        );
        let history = translation_request_events::Entity::find()
            .order_by_asc(translation_request_events::Column::Id)
            .all(db.db())
            .await
            .unwrap();
        assert_eq!(
            history.iter().map(|e| e.status).collect::<Vec<_>>(),
            [
                TranslationStatus::Pending,
                TranslationStatus::InProgress,
                TranslationStatus::Pending
            ]
        );
        assert_eq!(history[1].message.as_deref(), Some("started"));
        assert!(matches!(
            append(&db, -1, Status::Failed, None).await,
            Err(LingarrError::NotFound(_))
        ));
    }
}

// 07 §Behaviours; Q34: independent stores racing the same write report one change.
#[tokio::test]
async fn concurrent_settings_writes_compare_committed_values() {
    for db in testing::test_databases().await.unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let encryptor = Encryptor::new(dir.path()).unwrap();
        let a = DbSettingsStore::new(db.db().clone(), encryptor.clone());
        let b = DbSettingsStore::new(db.db().clone(), encryptor);
        let (a, b) = tokio::join!(
            a.set_encrypted("api_key", "secret"),
            b.set_encrypted("api_key", "secret")
        );
        assert_eq!(
            usize::from(a.unwrap().is_some()) + usize::from(b.unwrap().is_some()),
            1
        );
    }
}

// 07 §Tables: every listed FK/queue index exists; no legacy columns or user updated_at.
#[tokio::test]
async fn schema_indexes_and_column_contract() {
    for db in testing::test_databases().await.unwrap() {
        let manager = SchemaManager::new(db.db());
        for (table, index) in [
            ("seasons", "idx_seasons_show_id"),
            ("episodes", "idx_episodes_season_id"),
            ("images", "idx_images_show_id"),
            ("images", "idx_images_movie_id"),
            (
                "translation_request_events",
                "idx_translation_request_events_translation_request_id",
            ),
            (
                "translation_request_lines",
                "idx_translation_request_lines_translation_request_id",
            ),
            ("jobs", "idx_jobs_state_queue_run_at"),
        ] {
            assert!(
                manager.has_index(table, index).await.unwrap(),
                "missing {index}"
            );
        }
        for (table, column) in [
            ("movies", "exclude_from_translation"),
            ("users", "updated_at"),
            ("settings", "created_at"),
            ("images", "created_at"),
            ("job_locks", "created_at"),
        ] {
            assert!(
                !manager.has_column(table, column).await.unwrap(),
                "unexpected {table}.{column}"
            );
        }
        assert!(
            manager
                .has_column("statistics", "language_pairs_json")
                .await
                .unwrap()
        );
    }
}

// 07 version 1; 09 decision 12: catalogue drift requires a numbered migration.
#[test]
fn frozen_seed_catalogue_matches_defaults() {
    assert_eq!(
        migration::m0001_baseline::SEEDS,
        DEFAULTS,
        "Settings catalogue drift: add an m000N migration for the change; keep m0001 frozen and update this test to compare the cumulative seeds"
    );
}

async fn assert_entity_columns<E: EntityTrait>(db: &sea_orm::DatabaseConnection, entity: E) {
    use sea_orm::{ColumnTrait, Iden, Iterable, Statement};
    use std::collections::BTreeMap;
    let table = entity.table_name();
    let backend = db.get_database_backend();
    let statement = if backend == DbBackend::Sqlite {
        Statement::from_string(backend, format!("PRAGMA table_info(\"{table}\")"))
    } else {
        Statement::from_sql_and_values(
            backend,
            "SELECT column_name, is_nullable, column_default FROM information_schema.columns WHERE table_schema = current_schema() AND table_name = $1",
            [table.into()],
        )
    };
    let mut actual = BTreeMap::new();
    for row in db.query_all_raw(statement).await.unwrap() {
        let (name, nullable, default) = if backend == DbBackend::Sqlite {
            (
                row.try_get::<String>("", "name").unwrap(),
                row.try_get::<i32>("", "notnull").unwrap() == 0,
                row.try_get::<Option<String>>("", "dflt_value").unwrap(),
            )
        } else {
            (
                row.try_get::<String>("", "column_name").unwrap(),
                row.try_get::<String>("", "is_nullable").unwrap() == "YES",
                row.try_get::<Option<String>>("", "column_default").unwrap(),
            )
        };
        if matches!(name.as_str(), "created_at" | "updated_at") {
            assert_eq!(
                default.as_deref(),
                Some("CURRENT_TIMESTAMP"),
                "{table}.{name} default"
            );
        }
        actual.insert(name, nullable);
    }
    let expected = E::Column::iter()
        .map(|column| (column.to_string(), column.def().is_null()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        actual, expected,
        "{backend:?} {table}: column/nullability drift requires an m000N migration"
    );
}

// 07 §Tables: inspect both engines, comparing every entity column and nullability.
#[tokio::test]
async fn migrated_columns_match_all_entities() {
    for db in testing::test_databases().await.unwrap() {
        assert_entity_columns(db.db(), settings::Entity).await;
        assert_entity_columns(db.db(), movies::Entity).await;
        assert_entity_columns(db.db(), shows::Entity).await;
        assert_entity_columns(db.db(), seasons::Entity).await;
        assert_entity_columns(db.db(), episodes::Entity).await;
        assert_entity_columns(db.db(), images::Entity).await;
        assert_entity_columns(db.db(), path_mappings::Entity).await;
        assert_entity_columns(db.db(), translation_requests::Entity).await;
        assert_entity_columns(db.db(), translation_request_events::Entity).await;
        assert_entity_columns(db.db(), translation_request_lines::Entity).await;
        assert_entity_columns(db.db(), statistics::Entity).await;
        assert_entity_columns(db.db(), daily_statistics::Entity).await;
        assert_entity_columns(db.db(), users::Entity).await;
        assert_entity_columns(db.db(), jobs::Entity).await;
        assert_entity_columns(db.db(), recurring_jobs::Entity).await;
        assert_entity_columns(db.db(), job_locks::Entity).await;
    }
}

// 07 §Behaviours: raw writes compare stored bytes, including secret keys and envelopes.
#[tokio::test]
async fn raw_secret_writes_report_changes() {
    for db in testing::test_databases().await.unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let encryptor = Encryptor::new(dir.path()).unwrap();
        let store = DbSettingsStore::new(db.db().clone(), encryptor.clone());
        assert_eq!(
            store
                .set("radarr_api_key", "abc")
                .await
                .unwrap()
                .unwrap()
                .previous,
            ""
        );
        assert!(store.set("radarr_api_key", "abc").await.unwrap().is_none());
        assert_eq!(
            store
                .set("radarr_api_key", "legacy")
                .await
                .unwrap()
                .unwrap()
                .previous,
            "abc"
        );
        let values = [
            ("radarr_api_key".into(), "".into()),
            ("sonarr_api_key".into(), "plain".into()),
        ]
        .into();
        let changes = store.set_many(&values).await.unwrap();
        assert_eq!(
            changes
                .iter()
                .map(|c| (c.key.as_str(), c.previous.as_str()))
                .collect::<Vec<_>>(),
            [("radarr_api_key", "legacy"), ("sonarr_api_key", "")]
        );
        assert!(store.set_many(&values).await.unwrap().is_empty());
        let a = encryptor.encrypt("same").unwrap();
        let b = encryptor.encrypt("same").unwrap();
        store.set("api_key", &a).await.unwrap();
        assert_eq!(store.set("api_key", &b).await.unwrap().unwrap().previous, a);
        // The encrypted API alone deduplicates equal plaintext with distinct nonces.
        assert!(
            store
                .set_encrypted("api_key", "same")
                .await
                .unwrap()
                .is_none()
        );
    }
}

// 07 §Behaviours; 04 execution model: cached reads stay cheap during blocked writes.
#[tokio::test]
async fn cached_reads_do_not_wait_for_blocked_writes() {
    use sea_orm::{QuerySelect, SqliteTransactionMode, TransactionOptions, TransactionTrait};
    use std::time::Duration;
    for db in testing::test_databases().await.unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let store = DbSettingsStore::new(db.db().clone(), Encryptor::new(dir.path()).unwrap());
        assert_eq!(
            store.get("theme").await.unwrap().as_deref(),
            Some("lingarr")
        );
        assert_eq!(store.get("locale").await.unwrap().as_deref(), Some("en"));
        let blocker = db
            .begin_with_options(TransactionOptions {
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .unwrap();
        if db.get_database_backend() == DbBackend::Postgres {
            settings::Entity::find_by_id("theme")
                .lock_exclusive()
                .one(&blocker)
                .await
                .unwrap()
                .unwrap();
        }
        let write = store.set("theme", "dark");
        tokio::pin!(write);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut write)
                .await
                .is_err()
        );
        for (key, expected) in [("theme", "lingarr"), ("locale", "en")] {
            assert_eq!(
                tokio::time::timeout(Duration::from_millis(250), store.get(key))
                    .await
                    .expect("cached read waited behind a blocked write")
                    .unwrap()
                    .as_deref(),
                Some(expected)
            );
        }
        blocker.rollback().await.unwrap();
        assert!(write.await.unwrap().is_some());
        assert_eq!(store.get("theme").await.unwrap().as_deref(), Some("dark"));
        assert_eq!(store.get("locale").await.unwrap().as_deref(), Some("en"));
    }
}

// 07 §Behaviours: a cache miss waiting for a DB connection cannot block cache hits.
#[tokio::test]
async fn cached_reads_do_not_wait_for_cache_misses() {
    use sea_orm::TransactionTrait;
    use std::time::Duration;
    for db in testing::test_databases().await.unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let store = DbSettingsStore::new(db.db().clone(), Encryptor::new(dir.path()).unwrap());
        store.get("theme").await.unwrap();
        let transactions = futures::future::join_all((0..10).map(|_| db.begin())).await;
        let miss = store.get("locale");
        tokio::pin!(miss);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut miss)
                .await
                .is_err()
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_millis(250), store.get("theme"))
                .await
                .expect("cached read waited behind a cache miss")
                .unwrap()
                .as_deref(),
            Some("lingarr")
        );
        for transaction in transactions {
            transaction.unwrap().rollback().await.unwrap();
        }
        assert_eq!(miss.await.unwrap().as_deref(), Some("en"));
    }
}

// 07 §Behaviours: bulk inserts bypass hooks and receive database timestamps.
#[tokio::test]
async fn bulk_inserts_receive_default_timestamps() {
    async fn database_now(db: &sea_orm::DatabaseConnection) -> chrono::DateTime<Utc> {
        db.query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT CURRENT_TIMESTAMP AS now",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "now")
        .unwrap()
    }
    for db in testing::test_databases().await.unwrap() {
        // Compare clocks within each engine: the Postgres container can differ from the host.
        let before = database_now(db.db()).await;
        let parent = show(&db).await;
        let season = seasons::ActiveModel {
            show_id: Set(parent.id),
            season_number: Set(1),
            ..Default::default()
        }
        .insert(db.db())
        .await
        .unwrap();
        episodes::Entity::insert_many((1..=2).map(|n| episodes::ActiveModel {
            sonarr_id: Set(n),
            episode_number: Set(n),
            title: Set(format!("Episode {n}")),
            season_id: Set(season.id),
            ..Default::default()
        }))
        .exec(db.db())
        .await
        .unwrap();
        users::Entity::insert_many((1..=2).map(|n| users::ActiveModel {
            username: Set(format!("User {n}")),
            password_hash: Set("hash".into()),
            ..Default::default()
        }))
        .exec(db.db())
        .await
        .unwrap();
        let after = database_now(db.db()).await;
        let episodes = episodes::Entity::find().all(db.db()).await.unwrap();
        assert_eq!(episodes.len(), 2);
        for episode in episodes {
            assert!(
                (before..=after).contains(&episode.created_at),
                "{:?}: episode timestamp {} outside {before}..={after}",
                db.get_database_backend(),
                episode.created_at
            );
            assert_eq!(episode.created_at, episode.updated_at);
        }
        let users = users::Entity::find().all(db.db()).await.unwrap();
        assert_eq!(users.len(), 2);
        for user in users {
            assert!(
                (before..=after).contains(&user.created_at),
                "{:?}: user timestamp {} outside {before}..={after}",
                db.get_database_backend(),
                user.created_at
            );
        }
    }
}
