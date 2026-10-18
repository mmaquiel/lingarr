//! Dashboard counters, separated language pairs, and daily counts (02 §Statistics; Q10).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Counts = BTreeMap<String, i64>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statistics {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "TotalLinesTranslated")]
    pub total_lines_translated: i64,
    #[serde(alias = "TotalFilesTranslated")]
    pub total_files_translated: i64,
    #[serde(alias = "TotalCharactersTranslated")]
    pub total_characters_translated: i64,
    #[serde(alias = "TotalMovies")]
    pub total_movies: i32,
    #[serde(alias = "TotalEpisodes")]
    pub total_episodes: i32,
    #[serde(alias = "TotalSubtitles")]
    pub total_subtitles: i32,
    #[serde(alias = "TranslationsByMediaType")]
    pub translations_by_media_type: Counts,
    #[serde(alias = "TranslationsByService")]
    pub translations_by_service: Counts,
    #[serde(alias = "SubtitlesByLanguage")]
    pub subtitles_by_language: Counts,
    #[serde(alias = "LanguagePairs")]
    pub language_pairs: Counts,
    #[serde(alias = "CreatedAt")]
    pub created_at: DateTime<Utc>,
    #[serde(alias = "UpdatedAt")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStatistic {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Date")]
    pub date: DateTime<Utc>,
    #[serde(alias = "TranslationCount")]
    pub translation_count: i32,
}
