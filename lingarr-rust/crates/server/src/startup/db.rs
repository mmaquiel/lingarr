//! Temporary boundary until f3-db lands. Only this module needs to change when
//! `lingarr_db::{DbConfig, connect, migrate, DbSettingsStore, Encryptor}` is available.
//! Never silently substitute an in-memory database in production.

use anyhow::{Result, bail};
use lingarr_core::settings::SettingsStore;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub enum DbConfig {
    Sqlite { path: PathBuf },
    Postgres { url: String },
}

/// Placeholder for the cloneable connection returned by `lingarr_db::connect`.
/// The private field prevents accidentally constructing a production connection.
#[derive(Clone)]
pub struct DatabaseConnection {
    _unavailable: (),
}

impl DatabaseConnection {
    #[cfg(test)]
    pub(crate) fn for_test() -> Self {
        Self { _unavailable: () }
    }
}

pub async fn connect(_config: DbConfig) -> Result<DatabaseConnection> {
    bail!("database layer not available")
}

pub async fn migrate(_db: &DatabaseConnection) -> Result<()> {
    bail!("database layer not available")
}

/// Will load `Encryptor` from `keys` and construct `DbSettingsStore` from it and db.
pub async fn settings(_db: &DatabaseConnection, _keys: &Path) -> Result<Arc<dyn SettingsStore>> {
    bail!("database layer not available")
}
