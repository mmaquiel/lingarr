//! Translation request rows, detail, and id-only actions (02 §Translation requests; Q22).

use crate::enums::{MediaType, TranslationStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequest {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "JobId", skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(alias = "MediaId", skip_serializing_if = "Option::is_none")]
    pub media_id: Option<i32>,
    #[serde(alias = "Title")]
    pub title: String,
    #[serde(alias = "SourceLanguage")]
    pub source_language: String,
    #[serde(alias = "TargetLanguage")]
    pub target_language: String,
    #[serde(alias = "SubtitleToTranslate", skip_serializing_if = "Option::is_none")]
    pub subtitle_to_translate: Option<String>,
    #[serde(alias = "TranslatedSubtitle", skip_serializing_if = "Option::is_none")]
    pub translated_subtitle: Option<String>,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Status")]
    pub status: TranslationStatus,
    #[serde(alias = "CompletedAt", skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(alias = "ErrorMessage", skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(alias = "StackTrace", skip_serializing_if = "Option::is_none")]
    pub stack_trace: Option<String>,
    #[serde(alias = "CreatedAt")]
    pub created_at: DateTime<Utc>,
    #[serde(alias = "UpdatedAt")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequestDetail {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "JobId", skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(alias = "MediaId", skip_serializing_if = "Option::is_none")]
    pub media_id: Option<i32>,
    #[serde(alias = "Title")]
    pub title: String,
    #[serde(alias = "SourceLanguage")]
    pub source_language: String,
    #[serde(alias = "TargetLanguage")]
    pub target_language: String,
    #[serde(alias = "SubtitleToTranslate", skip_serializing_if = "Option::is_none")]
    pub subtitle_to_translate: Option<String>,
    #[serde(alias = "TranslatedSubtitle", skip_serializing_if = "Option::is_none")]
    pub translated_subtitle: Option<String>,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Status")]
    pub status: TranslationStatus,
    #[serde(alias = "CompletedAt", skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(alias = "ErrorMessage", skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(alias = "StackTrace", skip_serializing_if = "Option::is_none")]
    pub stack_trace: Option<String>,
    #[serde(alias = "CreatedAt")]
    pub created_at: DateTime<Utc>,
    #[serde(alias = "UpdatedAt")]
    pub updated_at: DateTime<Utc>,
    #[serde(alias = "Progress")]
    pub progress: i32,
    #[serde(alias = "Events")]
    pub events: Vec<TranslationRequestEvent>,
    #[serde(alias = "Lines")]
    pub lines: Vec<TranslationRequestLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequestEvent {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "Status")]
    pub status: TranslationStatus,
    #[serde(alias = "Message", skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(alias = "CreatedAt")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequestLine {
    #[serde(alias = "Position")]
    pub position: i32,
    #[serde(alias = "Source")]
    pub source: String,
    #[serde(alias = "Target")]
    pub target: String,
    #[serde(alias = "Service", skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(alias = "StartTime", skip_serializing_if = "Option::is_none")]
    pub start_time: Option<i32>,
    #[serde(alias = "EndTime", skip_serializing_if = "Option::is_none")]
    pub end_time: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTranslation {
    #[serde(alias = "MediaId", skip_serializing_if = "Option::is_none")]
    pub media_id: Option<i32>,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Status")]
    pub status: TranslationStatus,
}

/// For cancel/remove/retry/resume. Extra fields in a full request object are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestAction {
    #[serde(alias = "Id")]
    pub id: i32,
}
