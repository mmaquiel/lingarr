//! Translation input, language, and model-list contracts (02 §Translate).

use crate::enums::MediaType;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTranslationRequest {
    #[serde(alias = "MediaId")]
    pub media_id: i32,
    #[serde(alias = "SubtitlePath")]
    pub subtitle_path: String,
    #[serde(alias = "SubtitleFormat")]
    pub subtitle_format: String,
    #[serde(alias = "SourceLanguage")]
    pub source_language: String,
    #[serde(alias = "TargetLanguage")]
    pub target_language: String,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkTranslationRequest {
    #[serde(alias = "MediaIds")]
    pub media_ids: Vec<i32>,
    #[serde(alias = "TargetLanguage")]
    pub target_language: String,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineTranslationRequest {
    #[serde(alias = "SubtitleLine")]
    pub subtitle_line: String,
    #[serde(alias = "SourceLanguage")]
    pub source_language: String,
    #[serde(alias = "TargetLanguage")]
    pub target_language: String,
    #[serde(alias = "ContextLinesBefore", skip_serializing_if = "Option::is_none")]
    pub context_lines_before: Option<Vec<String>>,
    #[serde(alias = "ContextLinesAfter", skip_serializing_if = "Option::is_none")]
    pub context_lines_after: Option<Vec<String>>,
    #[serde(
        alias = "TranslatedLinesBefore",
        skip_serializing_if = "Option::is_none"
    )]
    pub translated_lines_before: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentLine {
    #[serde(alias = "Position")]
    pub position: i32,
    #[serde(alias = "Line")]
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentTranslationRequest {
    #[serde(alias = "ArrMediaId")]
    pub arr_media_id: i32,
    #[serde(alias = "Title")]
    pub title: String,
    #[serde(alias = "SourceLanguage")]
    pub source_language: String,
    #[serde(alias = "TargetLanguage")]
    pub target_language: String,
    #[serde(alias = "MediaType")]
    pub media_type: MediaType,
    #[serde(alias = "Lines")]
    pub lines: Vec<ContentLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationJobResponse {
    #[serde(alias = "JobId")]
    pub job_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageInfo {
    #[serde(alias = "Code")]
    pub code: String,
    #[serde(alias = "Name")]
    pub name: String,
    #[serde(alias = "Targets")]
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelValue {
    #[serde(alias = "Label")]
    pub label: String,
    #[serde(alias = "Value")]
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsResponse {
    #[serde(alias = "Options")]
    pub options: Vec<LabelValue>,
    #[serde(alias = "Message", skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsQuery {
    #[serde(alias = "Service", skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationErrorBody {
    #[serde(alias = "Error")]
    pub error: String,
}

pub type LineTranslationResponse = String;
pub type ContentTranslationResponse = Vec<ContentLine>;
pub type LanguagesResponse = Vec<LanguageInfo>;
