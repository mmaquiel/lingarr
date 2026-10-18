//! Recurring job status and start bodies (02 §Schedule).

use crate::enums::JobState;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringJobStatus {
    #[serde(alias = "Id")]
    pub id: String,
    #[serde(alias = "Cron")]
    pub cron: String,
    #[serde(alias = "Queue")]
    pub queue: String,
    #[serde(alias = "JobMethod")]
    pub job_method: String,
    #[serde(alias = "NextExecution", skip_serializing_if = "Option::is_none")]
    pub next_execution: Option<DateTime<Utc>>,
    #[serde(alias = "LastJobId", skip_serializing_if = "Option::is_none")]
    pub last_job_id: Option<String>,
    #[serde(alias = "LastJobState", skip_serializing_if = "Option::is_none")]
    pub last_job_state: Option<JobState>,
    #[serde(alias = "LastExecution", skip_serializing_if = "Option::is_none")]
    pub last_execution: Option<DateTime<Utc>>,
    #[serde(alias = "CreatedAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(alias = "TimeZoneId", skip_serializing_if = "Option::is_none")]
    pub time_zone_id: Option<String>,
    #[serde(alias = "CurrentState", skip_serializing_if = "Option::is_none")]
    pub current_state: Option<JobState>,
    #[serde(alias = "IsCurrentlyRunning")]
    pub is_currently_running: bool,
    #[serde(alias = "CurrentJobId", skip_serializing_if = "Option::is_none")]
    pub current_job_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStartRequest {
    #[serde(alias = "JobName")]
    pub job_name: String,
}
