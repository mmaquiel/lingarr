use chrono::{DateTime, Utc};
use lingarr_core::{
    error::{LingarrError, Result},
    jobs::{JobId, JobRequest},
};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The baseline schema has no request-policy columns. A versioned envelope keeps
/// policies durable without altering the owned DB schema. Legacy plain args work
/// with the catalogue's defaults (or one attempt and no lock for custom types).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredRequest {
    pub lingarr_job_v1: Policy,
    pub args: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Policy {
    #[serde(default)]
    pub id: Option<JobId>,
    pub unique_key: Option<String>,
    pub max_attempts: u32,
    pub lock: Option<(String, Duration)>,
}

impl StoredRequest {
    pub fn from_request(request: &JobRequest) -> Self {
        Self {
            args: request.args.clone(),
            lingarr_job_v1: Policy {
                id: request.id.clone(),
                unique_key: request.unique_key.clone(),
                max_attempts: request.max_attempts.max(1).min(i32::MAX as u32),
                lock: request.lock.as_ref().map(|l| (l.name.clone(), l.timeout)),
            },
        }
    }

    pub fn decode(raw: &str, job_type: &str) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(raw)
            .map_err(|e| LingarrError::Internal(format!("invalid job arguments: {e}")))?;
        if let Ok(stored) = serde_json::from_value::<Self>(value.clone()) {
            return Ok(stored);
        }
        let mut request = lingarr_core::jobs::JobKind::from_name(job_type)
            .map(|k| k.request())
            .unwrap_or_else(|| JobRequest::new(job_type, lingarr_core::jobs::QueueName::Default));
        request.args = value;
        Ok(Self::from_request(&request))
    }

    pub fn encode(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| LingarrError::Internal(e.to_string()))
    }
}

pub(crate) fn later(now: DateTime<Utc>, delay: Duration) -> Result<DateTime<Utc>> {
    chrono::Duration::from_std(delay)
        .ok()
        .and_then(|d| now.checked_add_signed(d))
        .ok_or_else(|| LingarrError::InvalidInput("job duration is out of range".into()))
}

pub(crate) fn next_run(cron: &str, after: DateTime<Utc>) -> Result<DateTime<Utc>> {
    if cron.split_whitespace().count() != 5 {
        return Err(LingarrError::InvalidInput(
            "job cron must contain five fields (UTC)".into(),
        ));
    }
    let cron = cron
        .parse::<croner::Cron>()
        .map_err(|e| LingarrError::InvalidInput(format!("invalid job cron: {e}")))?;
    cron.find_next_occurrence(&after, false)
        .map_err(|e| LingarrError::InvalidInput(format!("job cron has no next occurrence: {e}")))
}

/// Serialize read/modify/write producer and scheduler operations across independent
/// queue handles. PostgreSQL uses a transaction-scoped advisory lock; SQLite takes
/// its writer reservation *before* reads, avoiding deferred-transaction upgrades.
/// Claims use their own atomic UPDATE and do not take the PostgreSQL advisory lock.
pub(crate) async fn write_transaction(db: &DatabaseConnection) -> Result<DatabaseTransaction> {
    let tx = db.begin().await.map_err(LingarrError::database)?;
    match db.get_database_backend() {
        DbBackend::Postgres => {
            tx.query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT pg_advisory_xact_lock(71047829205574)",
            ))
            .await
            .map_err(LingarrError::database)?;
        }
        _ => {
            tx.execute_unprepared("UPDATE jobs SET state = state WHERE 1 = 0")
                .await
                .map_err(LingarrError::database)?;
        }
    }
    Ok(tx)
}
