//! 07 §Tables: `translation_requests`.
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "translation_requests")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(column_type = "Text", nullable)]
    pub job_id: Option<String>,
    pub media_id: Option<i32>,
    #[sea_orm(column_type = "Text")]
    pub title: String,
    #[sea_orm(column_type = "Text")]
    pub source_language: String,
    #[sea_orm(column_type = "Text")]
    pub target_language: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub subtitle_to_translate: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub translated_subtitle: Option<String>,
    pub media_type: super::enums::MediaType,
    pub status: super::enums::TranslationStatus,
    pub completed_at: Option<DateTimeUtc>,
    #[sea_orm(column_type = "Text", nullable)]
    pub error_message: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub stack_trace: Option<String>,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(has_many = "super::translation_request_events::Entity")]
    TranslationRequestEvents,
    #[sea_orm(has_many = "super::translation_request_lines::Entity")]
    TranslationRequestLines,
}

impl Related<super::translation_request_events::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::TranslationRequestEvents.def()
    }
}

impl Related<super::translation_request_lines::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::TranslationRequestLines.def()
    }
}

super::timestamp_behavior!(ActiveModel);
