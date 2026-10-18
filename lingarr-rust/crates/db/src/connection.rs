//! Connection policy from 08 §Environment variables.
use lingarr_core::error::{LingarrError, Result};
use sea_orm::{ConnectOptions, Database, DatabaseConnection};
use std::{path::PathBuf, time::Duration};

/// The server resolves environment variables and relative SQLite paths (08).
#[derive(Clone, Debug)]
pub enum DbConfig {
    Sqlite { path: PathBuf },
    Postgres { url: String },
}

pub async fn connect(config: DbConfig) -> Result<DatabaseConnection> {
    let mut options = match config {
        DbConfig::Sqlite { path } => {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                tokio::fs::create_dir_all(parent).await?;
            }
            // Supply the filename directly, so '?'/'#' in a path are not URL parameters.
            let mut options = ConnectOptions::new("sqlite::memory:");
            options.map_sqlx_sqlite_opts(move |opts| {
                opts.filename(&path)
                    .in_memory(false)
                    .shared_cache(false)
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .pragma("journal_mode", "WAL")
                    .pragma("synchronous", "NORMAL")
                    .busy_timeout(Duration::from_secs(120))
            });
            options
        }
        DbConfig::Postgres { url } => {
            if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
                return Err(LingarrError::InvalidInput(
                    "Postgres configuration requires a postgres:// or postgresql:// URL".into(),
                ));
            }
            let mut options = ConnectOptions::new(url);
            options.map_sqlx_postgres_opts(|opts| opts.options([("timezone", "UTC")]));
            options
        }
    };
    options
        .max_connections(10)
        .min_connections(1)
        .acquire_timeout(Duration::from_secs(120))
        .sqlx_logging(false);
    Database::connect(options)
        .await
        .map_err(LingarrError::database)
}
