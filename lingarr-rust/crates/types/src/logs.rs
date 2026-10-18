//! Log entries sent as SSE data (02 §Logs).

use crate::enums::LogLevel;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    #[serde(alias = "LogLevel")]
    pub log_level: LogLevel,
    #[serde(alias = "Message")]
    pub message: String,
    #[serde(alias = "Timestamp")]
    pub timestamp: DateTime<Utc>,
    #[serde(alias = "Category")]
    pub category: String,
    #[serde(alias = "FormattedTime")]
    pub formatted_time: String,
    #[serde(alias = "FormattedDate")]
    pub formatted_date: String,
    #[serde(alias = "FormattedSource")]
    pub formatted_source: String,
}
