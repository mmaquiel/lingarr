use crate::storage::{StoredRequest, later, next_run, write_transaction};
use chrono::{DateTime, Utc};
use futures::future::BoxFuture;
use lingarr_core::{
    error::{LingarrError, Result},
    jobs::{
        JobFilter, JobId, JobQueue, JobRecordState, JobRequest, JobSummary, RecurringJobInfo,
        RecurringJobSpec,
    },
};
use lingarr_db::entities::{enums::JobState as State, jobs, recurring_jobs};
use lingarr_types::enums::JobState;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
    sea_query::{Expr, OnConflict},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Persistent queue. Clones share running cancellation tokens and worker wakeups.
#[derive(Clone)]
pub struct DbJobQueue {
    pub(crate) db: DatabaseConnection,
    pub(crate) wake: Arc<Notify>,
    pub(crate) running: Arc<Mutex<HashMap<String, CancellationToken>>>,
}

impl DbJobQueue {
    pub fn new(db: DatabaseConnection) -> Self {
        Self {
            db,
            wake: Arc::new(Notify::new()),
            running: Arc::default(),
        }
    }

    pub(crate) async fn insert<C: ConnectionTrait>(
        db: &C,
        request: JobRequest,
        recurring_id: Option<String>,
    ) -> Result<JobId> {
        // Called within the producer transaction, so coalescing remains atomic even
        // when multiple queue instances/processes enqueue concurrently (09 Q34).
        if let Some(key) = &request.unique_key {
            for job in jobs::Entity::find()
                .filter(jobs::Column::State.eq(State::Enqueued))
                .order_by_asc(jobs::Column::Id)
                .all(db)
                .await
                .map_err(LingarrError::database)?
            {
                if StoredRequest::decode(&job.args, &job.job_type)
                    .is_ok_and(|stored| stored.lingarr_job_v1.unique_key.as_ref() == Some(key))
                {
                    return Ok(JobId(job.id));
                }
            }
        }
        let id = request.id.clone().unwrap_or_default();
        if jobs::Entity::find_by_id(id.0.clone())
            .one(db)
            .await
            .map_err(LingarrError::database)?
            .is_some()
        {
            return Err(LingarrError::Conflict(format!("job `{id}` already exists")));
        }
        let now = Utc::now();
        let stored = StoredRequest::from_request(&request);
        if let Some((_, timeout)) = &stored.lingarr_job_v1.lock {
            later(now, *timeout)?;
        }
        jobs::ActiveModel {
            id: Set(id.0.clone()),
            job_type: Set(request.job_type),
            queue: Set(request.queue.to_string()),
            args: Set(stored.encode()?),
            state: Set(State::Enqueued),
            attempt: Set(0),
            max_attempts: Set(stored.lingarr_job_v1.max_attempts as i32),
            run_at: Set(request.run_at.unwrap_or(now)),
            started_at: Set(None),
            finished_at: Set(None),
            heartbeat_at: Set(None),
            error: Set(None),
            recurring_job_id: Set(recurring_id),
            created_at: Set(now),
            updated_at: Set(now),
        }
        .insert(db)
        .await
        .map_err(LingarrError::database)?;
        Ok(id)
    }

    /// Enqueue all registrations due at `now` once, atomically advancing each
    /// registration. Missed occurrences coalesce to one run after a restart.
    pub async fn schedule_due(&self, now: DateTime<Utc>) -> Result<u64> {
        let tx = write_transaction(&self.db).await?;
        let due = recurring_jobs::Entity::find()
            .filter(recurring_jobs::Column::NextRunAt.lte(now))
            .order_by_asc(recurring_jobs::Column::Id)
            .all(&tx)
            .await
            .map_err(LingarrError::database)?;
        let count = due.len() as u64;
        for row in due {
            let next = next_run(&row.cron, now)?;
            self.trigger_row(&tx, &row, now, Some(next)).await?;
        }
        tx.commit().await.map_err(LingarrError::database)?;
        if count > 0 {
            self.wake.notify_waiters();
        }
        Ok(count)
    }

    async fn trigger_row<C: ConnectionTrait>(
        &self,
        db: &C,
        row: &recurring_jobs::Model,
        now: DateTime<Utc>,
        next: Option<DateTime<Utc>>,
    ) -> Result<JobId> {
        let stored = StoredRequest::decode(row.args.as_deref().unwrap_or("null"), &row.job_type)?;
        let mut request = JobRequest::new(&row.job_type, row.queue.parse()?);
        request.id = stored.lingarr_job_v1.id;
        request.args = stored.args;
        request.unique_key = stored.lingarr_job_v1.unique_key;
        request.max_attempts = stored.lingarr_job_v1.max_attempts;
        request.lock = stored
            .lingarr_job_v1
            .lock
            .map(|(name, timeout)| lingarr_core::jobs::LockSpec { name, timeout });
        request.run_at = Some(now);
        let id = Self::insert(db, request, Some(row.id.clone())).await?;
        let mut update: recurring_jobs::ActiveModel = row.clone().into();
        update.last_run_at = Set(Some(now));
        update.last_job_id = Set(Some(id.0.clone()));
        update.updated_at = Set(now);
        if let Some(next) = next {
            update.next_run_at = Set(next);
        }
        update.update(db).await.map_err(LingarrError::database)?;
        Ok(id)
    }

    /// Retention for CleanupJob: final rows with a completion time older than age.
    pub async fn delete_finished_older_than(&self, age: Duration) -> Result<u64> {
        let delta = chrono::Duration::from_std(age)
            .map_err(|e| LingarrError::InvalidInput(e.to_string()))?;
        let cutoff = Utc::now().checked_sub_signed(delta).ok_or_else(|| {
            LingarrError::InvalidInput("retention duration is out of range".into())
        })?;
        Ok(jobs::Entity::delete_many()
            .filter(jobs::Column::State.is_in([State::Succeeded, State::Failed, State::Cancelled]))
            .filter(jobs::Column::FinishedAt.lt(cutoff))
            .exec(&self.db)
            .await
            .map_err(LingarrError::database)?
            .rows_affected)
    }
}

impl JobQueue for DbJobQueue {
    fn enqueue(&self, request: JobRequest) -> BoxFuture<'_, Result<JobId>> {
        Box::pin(async move {
            let tx = write_transaction(&self.db).await?;
            let id = Self::insert(&tx, request, None).await?;
            tx.commit().await.map_err(LingarrError::database)?;
            self.wake.notify_one();
            Ok(id)
        })
    }

    fn cancel<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let now = Utc::now();
            let changed = jobs::Entity::update_many()
                .col_expr(jobs::Column::State, Expr::value(State::Cancelled))
                .col_expr(jobs::Column::FinishedAt, Expr::value(now))
                .col_expr(jobs::Column::UpdatedAt, Expr::value(now))
                .filter(jobs::Column::Id.eq(id.as_str()))
                .filter(jobs::Column::State.is_in([State::Enqueued, State::Processing]))
                .exec(&self.db)
                .await
                .map_err(LingarrError::database)?
                .rows_affected
                > 0;
            if changed && let Some(token) = self.running.lock().unwrap().get(id.as_str()) {
                token.cancel();
            }
            Ok(changed)
        })
    }

    fn add_or_update_recurring(&self, spec: RecurringJobSpec) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let now = Utc::now();
            let next = next_run(&spec.cron, now)?;
            let stored = StoredRequest::from_request(&spec.job);
            if let Some((_, timeout)) = &stored.lingarr_job_v1.lock {
                later(now, *timeout)?;
            }
            let tx = write_transaction(&self.db).await?;
            recurring_jobs::Entity::insert(recurring_jobs::ActiveModel {
                id: Set(spec.id),
                cron: Set(spec.cron),
                queue: Set(spec.job.queue.to_string()),
                job_type: Set(spec.job.job_type),
                args: Set(Some(stored.encode()?)),
                time_zone: Set("UTC".into()),
                next_run_at: Set(next),
                last_run_at: Set(None),
                last_job_id: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .on_conflict(
                OnConflict::column(recurring_jobs::Column::Id)
                    .update_columns([
                        recurring_jobs::Column::Cron,
                        recurring_jobs::Column::Queue,
                        recurring_jobs::Column::JobType,
                        recurring_jobs::Column::Args,
                        recurring_jobs::Column::TimeZone,
                        recurring_jobs::Column::NextRunAt,
                        recurring_jobs::Column::UpdatedAt,
                    ])
                    .to_owned(),
            )
            .exec(&tx)
            .await
            .map_err(LingarrError::database)?;
            tx.commit().await.map_err(LingarrError::database)?;
            Ok(())
        })
    }

    fn remove_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let tx = write_transaction(&self.db).await?;
            let removed = recurring_jobs::Entity::delete_by_id(id)
                .exec(&tx)
                .await
                .map_err(LingarrError::database)?
                .rows_affected
                > 0;
            tx.commit().await.map_err(LingarrError::database)?;
            Ok(removed)
        })
    }

    fn trigger_recurring<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<JobId>>> {
        Box::pin(async move {
            let tx = write_transaction(&self.db).await?;
            let row = recurring_jobs::Entity::find_by_id(id)
                .one(&tx)
                .await
                .map_err(LingarrError::database)?;
            let job = match row {
                Some(row) => Some(self.trigger_row(&tx, &row, Utc::now(), None).await?),
                None => None,
            };
            tx.commit().await.map_err(LingarrError::database)?;
            if job.is_some() {
                self.wake.notify_one();
            }
            Ok(job)
        })
    }

    fn list_recurring(&self) -> BoxFuture<'_, Result<Vec<RecurringJobInfo>>> {
        Box::pin(async move {
            let rows = recurring_jobs::Entity::find()
                .order_by_asc(recurring_jobs::Column::Id)
                .all(&self.db)
                .await
                .map_err(LingarrError::database)?;
            let ids: Vec<_> = rows.iter().filter_map(|r| r.last_job_id.clone()).collect();
            let last: HashMap<_, _> = jobs::Entity::find()
                .filter(jobs::Column::Id.is_in(ids))
                .all(&self.db)
                .await
                .map_err(LingarrError::database)?
                .into_iter()
                .map(|j| (j.id.clone(), j))
                .collect();
            let processing = jobs::Entity::find()
                .filter(jobs::Column::State.eq(State::Processing))
                .order_by_asc(jobs::Column::Id)
                .all(&self.db)
                .await
                .map_err(LingarrError::database)?;
            let now = Utc::now();
            rows.into_iter()
                .map(|r| {
                    let last_state = r
                        .last_job_id
                        .as_ref()
                        .and_then(|id| last.get(id))
                        .map(|j| JobRecordState::from(j.state).to_api(j.run_at, now));
                    let current = processing
                        .iter()
                        .find(|j| {
                            Some(&j.id) == r.last_job_id.as_ref()
                                || j.recurring_job_id.as_ref() == Some(&r.id)
                                || StoredRequest::decode(&j.args, &j.job_type)
                                    .is_ok_and(|s| contains_id(&s.args, &r.id))
                        })
                        .map(|j| JobId(j.id.clone()));
                    Ok(RecurringJobInfo {
                        id: r.id,
                        cron: r.cron,
                        queue: r.queue.parse()?,
                        job_type: r.job_type,
                        time_zone: "UTC".into(),
                        next_run_at: Some(r.next_run_at),
                        last_run_at: r.last_run_at,
                        last_job_id: r.last_job_id.map(JobId),
                        last_job_state: last_state,
                        created_at: Some(r.created_at),
                        current_job_id: current,
                    })
                })
                .collect()
        })
    }

    fn job_state<'a>(&'a self, id: &'a JobId) -> BoxFuture<'a, Result<Option<JobState>>> {
        Box::pin(async move {
            Ok(jobs::Entity::find_by_id(id.0.clone())
                .one(&self.db)
                .await
                .map_err(LingarrError::database)?
                .map(|j| JobRecordState::from(j.state).to_api(j.run_at, Utc::now())))
        })
    }

    fn list_jobs(&self, filter: JobFilter) -> BoxFuture<'_, Result<Vec<JobSummary>>> {
        Box::pin(async move {
            if filter.limit == 0 {
                return Ok(Vec::new());
            }
            let mut query = jobs::Entity::find();
            if !filter.states.is_empty() {
                query = query
                    .filter(jobs::Column::State.is_in(filter.states.into_iter().map(State::from)));
            }
            if let Some(kind) = filter.job_type {
                query = query.filter(jobs::Column::JobType.eq(kind));
            }
            query
                .order_by_asc(jobs::Column::Id)
                .limit(filter.limit as u64)
                .all(&self.db)
                .await
                .map_err(LingarrError::database)?
                .into_iter()
                .map(|j| {
                    Ok(JobSummary {
                        id: JobId(j.id),
                        job_type: j.job_type,
                        queue: j.queue.parse()?,
                        state: j.state.into(),
                        run_at: j.run_at,
                    })
                })
                .collect()
        })
    }

    fn delete_orphaned_processing(&self) -> BoxFuture<'_, Result<u64>> {
        Box::pin(async move {
            let tx = write_transaction(&self.db).await?;
            // Lock owners are job ids. Recovery also releases their persisted locks,
            // so a restart does not stall the replacement jobs until lock expiry.
            let orphans = jobs::Entity::find()
                .filter(jobs::Column::State.eq(State::Processing))
                .all(&tx)
                .await
                .map_err(LingarrError::database)?;
            lingarr_db::entities::job_locks::Entity::delete_many()
                .filter(
                    lingarr_db::entities::job_locks::Column::Owner
                        .is_in(orphans.into_iter().map(|j| j.id)),
                )
                .exec(&tx)
                .await
                .map_err(LingarrError::database)?;
            let count = jobs::Entity::delete_many()
                .filter(jobs::Column::State.eq(State::Processing))
                .exec(&tx)
                .await
                .map_err(LingarrError::database)?
                .rows_affected;
            tx.commit().await.map_err(LingarrError::database)?;
            Ok(count)
        })
    }
}

fn contains_id(value: &serde_json::Value, id: &str) -> bool {
    match value {
        serde_json::Value::String(s) => s == id,
        serde_json::Value::Array(a) => a.iter().any(|v| contains_id(v, id)),
        serde_json::Value::Object(o) => o.values().any(|v| contains_id(v, id)),
        _ => false,
    }
}
