//! Append-only status history (07 §translation_request_events).
use crate::entities::{
    enums::TranslationStatus, translation_request_events as events, translation_requests,
};
use lingarr_core::error::{LingarrError, Result};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DbBackend, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};

/// Append a status unless the latest event (created_at, id) already has that
/// status. Locking the request serializes appends even when no event exists yet.
/// Returns None for a consecutive duplicate. Other event writes should use this
/// entry point so concurrent workers preserve the history invariant.
pub async fn append(
    db: &DatabaseConnection,
    request_id: i32,
    status: lingarr_types::enums::TranslationStatus,
    message: Option<String>,
) -> Result<Option<events::Model>> {
    let tx = db
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .map_err(LingarrError::database)?;
    let mut parent = translation_requests::Entity::find_by_id(request_id);
    if db.get_database_backend() == DbBackend::Postgres {
        parent = parent.lock_exclusive();
    }
    parent
        .one(&tx)
        .await
        .map_err(LingarrError::database)?
        .ok_or_else(|| LingarrError::NotFound(format!("Translation request {request_id}")))?;
    let status = TranslationStatus::from(status);
    let latest = events::Entity::find()
        .filter(events::Column::TranslationRequestId.eq(request_id))
        .order_by_desc(events::Column::CreatedAt)
        .order_by_desc(events::Column::Id)
        .one(&tx)
        .await
        .map_err(LingarrError::database)?;
    let event = if latest.is_some_and(|event| event.status == status) {
        None
    } else {
        Some(
            events::ActiveModel {
                translation_request_id: Set(request_id),
                status: Set(status),
                message: Set(message),
                ..Default::default()
            }
            .insert(&tx)
            .await
            .map_err(LingarrError::database)?,
        )
    };
    tx.commit().await.map_err(LingarrError::database)?;
    Ok(event)
}
