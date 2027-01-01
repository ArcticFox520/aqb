use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_common::now_ms;
use aqb_domain::{Job, JobKind, JobStatus, NewJob};
use async_trait::async_trait;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use crate::database::Database;

use super::database_error;

#[derive(Clone)]
pub struct SqliteJobRepository {
    database: Database,
}

impl SqliteJobRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct JobRow {
    id: String,
    kind: String,
    status: String,
    priority: i32,
    payload_json: String,
    result_json: Option<String>,
    progress: i32,
    attempt: i32,
    max_attempts: i32,
    retry_of_job_id: Option<String>,
    cancel_requested: i64,
    timeout_seconds: Option<i32>,
    related_entity_type: Option<String>,
    related_entity_id: Option<String>,
    worker_id: Option<String>,
    lease_expires_at: Option<i64>,
    heartbeat_at: Option<i64>,
    error_code: Option<String>,
    error_message: Option<String>,
    created_at: i64,
    updated_at: i64,
    started_at: Option<i64>,
    finished_at: Option<i64>,
}

impl JobRow {
    fn into_domain(self) -> Result<Job, RepositoryError> {
        let kind = JobKind::parse(&self.kind).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown job kind {}", self.kind))
        })?;
        let status = JobStatus::parse(&self.status).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown job status {}", self.status))
        })?;
        let payload = serde_json::from_str(&self.payload_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let result = self
            .result_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(Job {
            id: self.id,
            kind,
            status,
            priority: self.priority,
            payload,
            result,
            progress: self.progress,
            attempt: self.attempt,
            max_attempts: self.max_attempts,
            retry_of_job_id: self.retry_of_job_id,
            cancel_requested: self.cancel_requested != 0,
            timeout_seconds: self.timeout_seconds,
            related_entity_type: self.related_entity_type,
            related_entity_id: self.related_entity_id,
            worker_id: self.worker_id,
            lease_expires_at: self.lease_expires_at,
            heartbeat_at: self.heartbeat_at,
            error_code: self.error_code,
            error_message: self.error_message,
            created_at: self.created_at,
            updated_at: self.updated_at,
            started_at: self.started_at,
            finished_at: self.finished_at,
        })
    }
}

#[async_trait]
impl JobRepository for SqliteJobRepository {
    async fn enqueue(&self, job: &NewJob) -> Result<Job, RepositoryError> {
        if job.max_attempts < 1 {
            return Err(RepositoryError::InvalidData(
                "max_attempts must be at least 1".to_owned(),
            ));
        }
        if job.timeout_seconds.is_some_and(|timeout| timeout <= 0) {
            return Err(RepositoryError::InvalidData(
                "timeout_seconds must be positive".to_owned(),
            ));
        }
        let payload_json = serde_json::to_string(&job.payload)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let now = now_ms();
        let row = sqlx::query_as::<_, JobRow>(
            "INSERT INTO jobs \
             (id, kind, status, priority, payload_json, max_attempts, timeout_seconds, \
              related_entity_type, related_entity_id, created_at, updated_at) \
             VALUES (?, ?, 'pending', ?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(job.kind.as_str())
        .bind(job.priority)
        .bind(payload_json)
        .bind(job.max_attempts)
        .bind(job.timeout_seconds)
        .bind(job.related_entity_type.as_deref())
        .bind(job.related_entity_id.as_deref())
        .bind(now)
        .bind(now)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        row.into_domain()
    }

    async fn get(&self, id: &str) -> Result<Option<Job>, RepositoryError> {
        let row = sqlx::query_as::<_, JobRow>("SELECT * FROM jobs WHERE id = ?")
            .bind(id)
            .fetch_optional(self.database.pool())
            .await
            .map_err(database_error)?;
        row.map(JobRow::into_domain).transpose()
    }

    async fn list_recent(&self, limit: i64) -> Result<Vec<Job>, RepositoryError> {
        let limit = limit.clamp(1, 500);
        let rows = sqlx::query_as::<_, JobRow>(
            "SELECT * FROM jobs ORDER BY created_at DESC, id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(JobRow::into_domain).collect()
    }

    async fn claim_next(
        &self,
        worker_id: &str,
        lease_expires_at: i64,
        now_ms: i64,
    ) -> Result<Option<Job>, RepositoryError> {
        let row = sqlx::query_as::<_, JobRow>(
            "UPDATE jobs \
             SET status = 'running', worker_id = ?, lease_expires_at = ?, heartbeat_at = ?, \
                 started_at = COALESCE(started_at, ?), updated_at = ? \
             WHERE id = ( \
                 SELECT id FROM jobs WHERE status = 'pending' \
                 ORDER BY priority DESC, created_at ASC, id ASC LIMIT 1 \
             ) AND status = 'pending' \
             RETURNING *",
        )
        .bind(worker_id)
        .bind(lease_expires_at)
        .bind(now_ms)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(JobRow::into_domain).transpose()
    }

    async fn complete(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        status: JobStatus,
        result: Option<&Value>,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        if !matches!(status, JobStatus::Succeeded | JobStatus::Partial) {
            return Err(RepositoryError::InvalidData(
                "complete status must be succeeded or partial".to_owned(),
            ));
        }
        let result_json = result
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let updated = sqlx::query(
            "UPDATE jobs \
             SET status = ?, result_json = ?, progress = 100, error_code = NULL, \
                 error_message = NULL, finished_at = ?, updated_at = ?, \
                 lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ? \
               AND cancel_requested = 0",
        )
        .bind(status.as_str())
        .bind(result_json)
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(worker_id)
        .bind(attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn fail(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        error_code: &str,
        error_message: &str,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE jobs \
             SET status = 'failed', error_code = ?, error_message = ?, finished_at = ?, \
                 updated_at = ?, lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ? \
               AND cancel_requested = 0",
        )
        .bind(error_code)
        .bind(error_message)
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(worker_id)
        .bind(attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn heartbeat(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        lease_expires_at: i64,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let updated = sqlx::query(
            "UPDATE jobs \
             SET heartbeat_at = ?, lease_expires_at = ?, updated_at = ? \
             WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ? \
               AND cancel_requested = 0",
        )
        .bind(now_ms)
        .bind(lease_expires_at)
        .bind(now_ms)
        .bind(id)
        .bind(worker_id)
        .bind(attempt)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn reclaim_expired(&self, now_ms: i64) -> Result<Vec<Job>, RepositoryError> {
        let rows = sqlx::query_as::<_, JobRow>(
            "UPDATE jobs \
             SET status = CASE \
                     WHEN cancel_requested = 1 THEN 'cancelled' \
                     WHEN attempt < max_attempts THEN 'pending' \
                     ELSE 'failed' \
                 END, \
                 attempt = CASE \
                     WHEN cancel_requested = 0 AND attempt < max_attempts THEN attempt + 1 \
                     ELSE attempt \
                 END, \
                 worker_id = NULL, lease_expires_at = NULL, heartbeat_at = NULL, \
                 progress = CASE \
                     WHEN cancel_requested = 0 AND attempt < max_attempts THEN 0 \
                     ELSE progress \
                 END, \
                 result_json = CASE \
                     WHEN cancel_requested = 0 AND attempt < max_attempts THEN NULL \
                     ELSE result_json \
                 END, \
                 error_code = CASE \
                     WHEN cancel_requested = 1 THEN 'cancelled' \
                     WHEN attempt >= max_attempts THEN 'lease_expired' \
                     ELSE NULL \
                 END, \
                 error_message = CASE \
                     WHEN cancel_requested = 1 THEN 'job cancelled' \
                     WHEN attempt >= max_attempts THEN 'job lease expired' \
                     ELSE NULL \
                 END, \
                 finished_at = CASE \
                     WHEN cancel_requested = 1 OR attempt >= max_attempts THEN ? \
                     ELSE NULL \
                 END, \
                 updated_at = ? \
             WHERE status = 'running' AND lease_expires_at IS NOT NULL AND lease_expires_at <= ? \
             RETURNING *",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(JobRow::into_domain).collect()
    }

    async fn cancel(&self, id: &str, now_ms: i64) -> Result<Option<Job>, RepositoryError> {
        sqlx::query(
            "UPDATE jobs \
             SET status = 'cancelled', cancel_requested = 1, finished_at = ?, \
                 error_code = 'cancelled', \
                 error_message = 'job cancelled', updated_at = ?, \
                 lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE id = ? AND status IN ('pending', 'running')",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(self.database.pool())
        .await
        .map_err(database_error)?;
        self.get(id).await
    }
}
