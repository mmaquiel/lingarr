//! Isolated migrated databases for downstream dev-dependencies (`testing` feature).
//! SQLite always runs. Set LINGARR_TEST_POSTGRES_URL to an admin connection URL
//! (dev/db.compose.yml); failure to connect to a configured engine is an error.
use crate::{DbConfig, connect, migrate};
use lingarr_core::error::{LingarrError, Result};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};
use std::{ops::Deref, path::PathBuf};

pub struct TestDatabase {
    db: Option<DatabaseConnection>,
    cleanup: Option<Cleanup>,
}
enum Cleanup {
    Sqlite(PathBuf),
    Postgres { admin_url: String, name: String },
}
impl Deref for TestDatabase {
    type Target = DatabaseConnection;
    fn deref(&self) -> &Self::Target {
        self.db.as_ref().expect("test database already closed")
    }
}
impl TestDatabase {
    pub fn db(&self) -> &DatabaseConnection {
        self
    }
    pub async fn close(mut self) -> Result<()> {
        cleanup(self.db.take(), self.cleanup.take(), true).await
    }
}
async fn cleanup(
    db: Option<DatabaseConnection>,
    cleanup: Option<Cleanup>,
    graceful: bool,
) -> Result<()> {
    if graceful {
        if let Some(db) = db {
            db.close().await.map_err(LingarrError::database)?;
        }
    } else {
        drop(db);
    }
    match cleanup {
        Some(Cleanup::Sqlite(directory)) => tokio::fs::remove_dir_all(directory).await?,
        Some(Cleanup::Postgres { admin_url, name }) => {
            let admin = connect(DbConfig::Postgres { url: admin_url }).await?;
            // name is generated internally from hex digits, never caller input.
            let result = admin
                .execute_unprepared(&format!("DROP DATABASE \"{name}\" WITH (FORCE)"))
                .await;
            admin.close().await.map_err(LingarrError::database)?;
            result.map_err(LingarrError::database)?;
        }
        None => {}
    }
    Ok(())
}
impl Drop for TestDatabase {
    fn drop(&mut self) {
        let db = self.db.take();
        let cleanup_kind = self.cleanup.take();
        if db.is_none() && cleanup_kind.is_none() {
            return;
        }
        // A dedicated runtime also works when Drop runs inside a current-thread
        // test runtime or while unwinding. Join ensures no database is left behind.
        let result = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(LingarrError::Io)?
                .block_on(cleanup(db, cleanup_kind, false))
        })
        .join();
        if !matches!(result, Ok(Ok(()))) {
            tracing::warn!("Test database cleanup failed: {result:?}");
        }
    }
}

pub async fn test_databases() -> Result<Vec<TestDatabase>> {
    let directory =
        std::env::temp_dir().join(format!("lingarr-db-{:032x}", rand::random::<u128>()));
    let mut sqlite = TestDatabase {
        db: None,
        cleanup: Some(Cleanup::Sqlite(directory.clone())),
    };
    sqlite.db = Some(
        connect(DbConfig::Sqlite {
            path: directory.join("nested/test.db"),
        })
        .await?,
    );
    migrate(&sqlite).await?;
    let mut databases = vec![sqlite];
    if let Some(url) = std::env::var_os("LINGARR_TEST_POSTGRES_URL") {
        let url = url
            .into_string()
            .map_err(|_| LingarrError::InvalidInput("Postgres test URL must be UTF-8".into()))?;
        let admin = connect(DbConfig::Postgres { url: url.clone() }).await?;
        let name = format!("lingarr_test_{:032x}", rand::random::<u128>());
        admin
            .execute_unprepared(&format!("CREATE DATABASE \"{name}\""))
            .await
            .map_err(LingarrError::database)?;
        let mut postgres = TestDatabase {
            db: None,
            cleanup: Some(Cleanup::Postgres {
                admin_url: url.clone(),
                name: name.clone(),
            }),
        };
        admin.close().await.map_err(LingarrError::database)?;
        let mut options = ConnectOptions::new(url);
        options
            .max_connections(10)
            .sqlx_logging(false)
            .map_sqlx_postgres_opts(move |opts| {
                opts.database(&name).options([("timezone", "UTC")])
            });
        postgres.db = Some(
            Database::connect(options)
                .await
                .map_err(LingarrError::database)?,
        );
        migrate(&postgres).await?;
        databases.push(postgres);
    }
    Ok(databases)
}
