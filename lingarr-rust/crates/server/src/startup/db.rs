//! Database boundary for server composition; persistence policy lives in lingarr-db.

use anyhow::{Context, Result};
use lingarr_core::settings::SettingsStore;
use lingarr_db::{DbSettingsStore, Encryptor};
use std::{path::Path, sync::Arc};

pub use lingarr_db::{DbConfig, connect, migrate};
pub use sea_orm::DatabaseConnection;

pub async fn settings(db: &DatabaseConnection, keys: &Path) -> Result<Arc<dyn SettingsStore>> {
    // Key loading/creation performs synchronous filesystem work.
    let keys = keys.to_owned();
    let encryptor = tokio::task::spawn_blocking(move || Encryptor::new(keys))
        .await
        .context("Encryption key initialization task failed")??;
    Ok(Arc::new(DbSettingsStore::new(db.clone(), encryptor)))
}
