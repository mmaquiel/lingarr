//! Cycle-free media responses and inclusion contracts (02 §Media and §Subtitle).

use crate::enums::MediaType;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageResponse {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(rename = "type", alias = "Type")]
    pub image_type: String,
    #[serde(alias = "Path")]
    pub path: String,
    #[serde(alias = "ShowId", skip_serializing_if = "Option::is_none")]
    pub show_id: Option<i32>,
    #[serde(alias = "MovieId", skip_serializing_if = "Option::is_none")]
    pub movie_id: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    #[serde(alias = "Path")]
    pub path: String,
    #[serde(alias = "FileName")]
    pub file_name: String,
    #[serde(alias = "Language")]
    pub language: String,
    #[serde(alias = "Caption")]
    pub caption: String,
    #[serde(alias = "Format")]
    pub format: String,
    #[serde(alias = "IsEmbedded")]
    pub is_embedded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovieResponse {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "RadarrId")]
    pub radarr_id: i32,
    #[serde(alias = "Title")]
    pub title: String,
    #[serde(alias = "FileName", skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(alias = "Path")]
    pub path: String,
    #[serde(alias = "DateAdded", skip_serializing_if = "Option::is_none")]
    pub date_added: Option<DateTime<Utc>>,
    #[serde(alias = "Images")]
    pub images: Vec<ImageResponse>,
    #[serde(alias = "Subtitles")]
    pub subtitles: Vec<Subtitle>,
    #[serde(alias = "IncludeInTranslation")]
    pub include_in_translation: bool,
    #[serde(
        alias = "TranslationAgeThreshold",
        skip_serializing_if = "Option::is_none"
    )]
    pub translation_age_threshold: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowResponse {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "SonarrId")]
    pub sonarr_id: i32,
    #[serde(alias = "Title")]
    pub title: String,
    #[serde(alias = "Path")]
    pub path: String,
    #[serde(alias = "DateAdded", skip_serializing_if = "Option::is_none")]
    pub date_added: Option<DateTime<Utc>>,
    #[serde(alias = "Images")]
    pub images: Vec<ImageResponse>,
    #[serde(alias = "Seasons")]
    pub seasons: Vec<SeasonResponse>,
    #[serde(alias = "IncludeInTranslation")]
    pub include_in_translation: bool,
    #[serde(
        alias = "TranslationAgeThreshold",
        skip_serializing_if = "Option::is_none"
    )]
    pub translation_age_threshold: Option<i32>,
    #[serde(alias = "CreatedAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(alias = "UpdatedAt", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonResponse {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "SeasonNumber")]
    pub season_number: i32,
    #[serde(alias = "Path", skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(alias = "IncludeInTranslation")]
    pub include_in_translation: bool,
    #[serde(alias = "Episodes")]
    pub episodes: Vec<EpisodeResponse>,
    #[serde(alias = "ShowId", skip_serializing_if = "Option::is_none")]
    pub show_id: Option<i32>,
    #[serde(alias = "CreatedAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(alias = "UpdatedAt", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeResponse {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "SonarrId")]
    pub sonarr_id: i32,
    #[serde(alias = "EpisodeNumber")]
    pub episode_number: i32,
    #[serde(alias = "Title")]
    pub title: String,
    #[serde(alias = "FileName", skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(alias = "Path", skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(alias = "IncludeInTranslation")]
    pub include_in_translation: bool,
    #[serde(alias = "DateAdded", skip_serializing_if = "Option::is_none")]
    pub date_added: Option<DateTime<Utc>>,
    #[serde(alias = "MediaHash", skip_serializing_if = "Option::is_none")]
    pub media_hash: Option<String>,
    #[serde(alias = "SeasonId", skip_serializing_if = "Option::is_none")]
    pub season_id: Option<i32>,
    #[serde(alias = "CreatedAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(alias = "UpdatedAt", skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludeRequest {
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Include")]
    pub include: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludeAllRequest {
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Include")]
    pub include: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludeSummaryQuery {
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludeSummary {
    #[serde(alias = "Included")]
    pub included: i32,
    #[serde(alias = "Total")]
    pub total: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThresholdRequest {
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Hours")]
    pub hours: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleRequest {
    #[serde(alias = "Path")]
    pub path: String,
}
