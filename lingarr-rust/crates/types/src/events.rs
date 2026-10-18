//! SSE payloads, event names, and topic names (03 §Events).

use crate::enums::{JobState, MatchTier, TranslationStatus};
use crate::requests::ActiveTranslation;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestProgress {
    #[serde(alias = "Id")]
    pub id: i32,
    #[serde(alias = "JobId", skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(alias = "CompletedAt", skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(alias = "ErrorMessage", skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(alias = "StackTrace", skip_serializing_if = "Option::is_none")]
    pub stack_trace: Option<String>,
    #[serde(alias = "Status")]
    pub status: TranslationStatus,
    #[serde(alias = "Progress")]
    pub progress: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineTranslated {
    #[serde(alias = "Id")]
    pub id: i32,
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
    #[serde(alias = "MatchedSource", skip_serializing_if = "Option::is_none")]
    pub matched_source: Option<String>,
    #[serde(alias = "MatchedTarget", skip_serializing_if = "Option::is_none")]
    pub matched_target: Option<String>,
    #[serde(alias = "Tier", skip_serializing_if = "Option::is_none")]
    pub tier: Option<MatchTier>,
}

pub type ActiveTranslations = Vec<ActiveTranslation>;
pub type SettingUpdate = crate::settings::SettingRequest;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStateUpdated {
    #[serde(alias = "JobId")]
    pub job_id: String,
    #[serde(alias = "State")]
    pub state: JobState,
}

/// Topic names used in the comma-separated `?topics=` query parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topic {
    TranslationRequests,
    SettingUpdates,
    JobProgress,
}

impl Topic {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TranslationRequests => "translation-requests",
            Self::SettingUpdates => "setting-updates",
            Self::JobProgress => "job-progress",
        }
    }
}

/// Typed event collection. Its externally tagged serde representation is an
/// in-memory envelope, not SSE framing: write `event_name()` to the SSE `event:`
/// field and serialize the inner payload alone into `data:`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    RequestProgress(RequestProgress),
    LineTranslated(LineTranslated),
    ActiveTranslations(ActiveTranslations),
    SettingUpdate(SettingUpdate),
    JobStateUpdated(JobStateUpdated),
}

impl Event {
    pub const fn event_name(&self) -> &'static str {
        match self {
            Self::RequestProgress(_) => "RequestProgress",
            Self::LineTranslated(_) => "LineTranslated",
            Self::ActiveTranslations(_) => "ActiveTranslations",
            Self::SettingUpdate(_) => "SettingUpdate",
            Self::JobStateUpdated(_) => "JobStateUpdated",
        }
    }

    pub const fn topic(&self) -> Topic {
        match self {
            Self::RequestProgress(_) | Self::LineTranslated(_) | Self::ActiveTranslations(_) => {
                Topic::TranslationRequests
            }
            Self::SettingUpdate(_) => Topic::SettingUpdates,
            Self::JobStateUpdated(_) => Topic::JobProgress,
        }
    }
}
