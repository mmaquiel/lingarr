//! 07 §Tables: `statistics`.
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "statistics")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(default_value = 0)]
    pub total_lines_translated: i64,
    #[sea_orm(default_value = 0)]
    pub total_files_translated: i64,
    #[sea_orm(default_value = 0)]
    pub total_characters_translated: i64,
    #[sea_orm(default_value = 0)]
    pub total_movies: i32,
    #[sea_orm(default_value = 0)]
    pub total_episodes: i32,
    #[sea_orm(default_value = 0)]
    pub total_subtitles: i32,
    #[sea_orm(default_value = "{}", column_type = "Text")]
    pub translations_by_media_type_json: String,
    #[sea_orm(default_value = "{}", column_type = "Text")]
    pub translations_by_service_json: String,
    #[sea_orm(default_value = "{}", column_type = "Text")]
    pub subtitles_by_language_json: String,
    #[sea_orm(default_value = "{}", column_type = "Text")]
    pub translations_by_model_json: String,
    #[sea_orm(default_value = "{}", column_type = "Text")]
    pub language_pairs_json: String,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

super::timestamp_behavior!(ActiveModel);
