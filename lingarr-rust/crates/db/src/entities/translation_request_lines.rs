//! 07 §Tables: `translation_request_lines`.
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "translation_request_lines")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub translation_request_id: i32,
    pub position: i32,
    #[sea_orm(column_type = "Text")]
    pub source: String,
    #[sea_orm(column_type = "Text")]
    pub target: String,
    #[sea_orm(column_type = "String(StringLen::N(50))", nullable)]
    pub service: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(50))", nullable)]
    pub matched_source: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(50))", nullable)]
    pub matched_target: Option<String>,
    pub tier: Option<super::enums::MatchTier>,
    pub start_time: Option<i32>,
    pub end_time: Option<i32>,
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
