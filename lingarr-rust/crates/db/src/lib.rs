//! Database persistence for SQLite and PostgreSQL (07, 08).
pub mod connection;
pub mod encryption;
pub mod entities;
pub mod migration;
pub mod request_events;
pub mod settings;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use connection::{DbConfig, connect};
pub use encryption::Encryptor;
pub use settings::DbSettingsStore;

use lingarr_core::error::{LingarrError, Result};
use sea_orm::DatabaseConnection;
use sea_orm_migration::MigratorTrait;

/// Run every pending Rust migration; startup must abort on failure (08).
pub async fn migrate(db: &DatabaseConnection) -> Result<()> {
    migration::Migrator::up(db, None)
        .await
        .map_err(LingarrError::database)
}

#[cfg(test)]
mod tests;
