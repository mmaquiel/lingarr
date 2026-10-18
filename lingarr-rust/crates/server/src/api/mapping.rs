//! 02 §Mapping: atomic replace-all.
use super::{ApiJson, Result};
use crate::app::AppState;
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use lingarr_db::entities::path_mappings;
use lingarr_types::mapping::*;
use sea_orm::{ActiveModelTrait, EntityTrait, QueryOrder, Set, TransactionTrait};
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/get", get(list))
        .route("/set", post(replace))
}
async fn list(State(state): State<AppState>) -> Result<Json<MappingsResponse>> {
    Ok(Json(
        path_mappings::Entity::find()
            .order_by_asc(path_mappings::Column::Id)
            .all(state.db.as_ref())
            .await?
            .into_iter()
            .map(|m| PathMapping {
                source_path: m.source_path,
                destination_path: m.destination_path,
                media_type: m.media_type.into(),
            })
            .collect(),
    ))
}
async fn replace(
    State(state): State<AppState>,
    ApiJson(mappings): ApiJson<SetMappingsRequest>,
) -> Result<()> {
    let _guard = state.mappings_lock.lock().await;
    let tx = state.db.begin().await?;
    path_mappings::Entity::delete_many().exec(&tx).await?;
    for mapping in mappings {
        path_mappings::ActiveModel {
            source_path: Set(mapping.source_path),
            destination_path: Set(mapping.destination_path),
            media_type: Set(mapping.media_type.into()),
            ..Default::default()
        }
        .insert(&tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
