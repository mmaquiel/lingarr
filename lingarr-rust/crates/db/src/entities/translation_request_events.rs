//! 07 §Tables: `translation_request_events`.
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "translation_request_events")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub translation_request_id: i32,
    pub status: super::enums::TranslationStatus,
    #[sea_orm(column_type = "Text", nullable)]
    pub message: Option<String>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::translation_requests::Entity",
        from = "Column::TranslationRequestId",
        to = "super::translation_requests::Column::Id",
        on_update = "Cascade",
        on_delete = "Cascade"
    )]
    TranslationRequests,
}

impl Related<super::translation_requests::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::TranslationRequests.def()
    }
}

super::timestamp_behavior!(ActiveModel);
