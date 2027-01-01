use aqb_application::content::Page;
use aqb_application::jobs::{JobFailureOutcome, JobFilter};
use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_common::now_ms;
use aqb_domain::{Job, JobEvent, JobKind, JobLog, JobLogLevel, JobStatus, NewJob};
use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::{FromRow, Sqlite, Transaction};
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

#[derive(FromRow)]
struct JobLogRow {
    id: String,
    job_id: String,
    level: String,
    message: String,
    details_json: Option<String>,
    created_at: i64,
}

#[derive(FromRow)]
struct JobEventRow {
    id: i64,
    job_id: String,
    event_type: String,
    payload_json: String,
    created_at: i64,
}

impl JobEventRow {
    fn into_domain(self) -> Result<JobEvent, RepositoryError> {
        let payload = serde_json::from_str(&self.payload_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(JobEvent {
            id: self.id,
            job_id: self.job_id,
            event_type: self.event_type,
            payload,
            created_at: self.created_at,
        })
    }
}

/// Append one durable job event inside the caller's transaction.
async fn append_job_event(
    tx: &mut Transaction<'_, Sqlite>,
    job_id: &str,
    event_type: &str,
    payload: &Value,
    now_ms: i64,
) -> Result<(), RepositoryError> {
    let payload_json = serde_json::to_string(payload)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    sqlx::query(
        "INSERT INTO job_events (job_id, event_type, payload_json, created_at) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(job_id)
    .bind(event_type)
    .bind(payload_json)
    .bind(now_ms)
    .execute(&mut **tx)
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn sync_related_terminal_state(
    tx: &mut Transaction<'_, Sqlite>,
    job_id: &str,
    terminal_status: &str,
    error_code: Option<&str>,
    error_message: Option<&str>,
    now_ms: i64,
) -> Result<(), RepositoryError> {
    let row: Option<(String, Option<String>, String)> =
        sqlx::query_as("SELECT kind, related_entity_id, payload_json FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(database_error)?;
    let Some((kind, related_entity_id, payload_json)) = row else {
        return Ok(());
    };
    let Some(related_entity_id) = related_entity_id else {
        return Ok(());
    };
    match kind.as_str() {
        "document_parse" | "ocr" => {
            let (status, fallback_message) = if terminal_status == "cancelled" {
                ("cancelled", "解析已取消")
            } else if kind == "ocr" {
                ("failed", "OCR 识别失败")
            } else {
                ("failed", "解析失败")
            };
            let message = if terminal_status == "cancelled" {
                fallback_message
            } else {
                error_message
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or(fallback_message)
            };
            sqlx::query(
                "UPDATE documents SET status = ?, error_message = ?, parse_finished_at = ?, \
                 updated_at = ? \
                 WHERE id = ? AND latest_job_id = ? AND deleted_at IS NULL \
                   AND status IN ('uploaded', 'queued', 'parsing')",
            )
            .bind(status)
            .bind(message)
            .bind(now_ms)
            .bind(now_ms)
            .bind(&related_entity_id)
            .bind(job_id)
            .execute(&mut **tx)
            .await
            .map_err(database_error)?;
        }
        "image_recognition" => {
            let answer: Option<(String, i64, Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT submission_status, is_latest, recognition_job_id, recognized_text \
                 FROM practice_answers WHERE id = ?",
            )
            .bind(&related_entity_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(database_error)?;
            let Some((submission_status, is_latest, recognition_job_id, recognized_text)) = answer
            else {
                return Ok(());
            };
            if submission_status != "draft"
                || is_latest == 0
                || recognition_job_id.as_deref() != Some(job_id)
            {
                return Ok(());
            }
            sqlx::query(
                "UPDATE answer_attachments SET recognition_status = 'failed', updated_at = ? \
                 WHERE answer_id = ? AND recognition_job_id = ? \
                   AND recognition_status = 'pending' AND deleted_at IS NULL",
            )
            .bind(now_ms)
            .bind(&related_entity_id)
            .bind(job_id)
            .execute(&mut **tx)
            .await
            .map_err(database_error)?;
            let has_text = recognized_text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
            sqlx::query(
                "UPDATE practice_answers SET recognition_status = ?, updated_at = ? \
                 WHERE id = ? AND submission_status = 'draft' AND recognition_job_id = ?",
            )
            .bind(if has_text { "recognized" } else { "failed" })
            .bind(now_ms)
            .bind(&related_entity_id)
            .bind(job_id)
            .execute(&mut **tx)
            .await
            .map_err(database_error)?;
        }
        "text_grading" | "image_grading" => {
            let answer: Option<(String, Option<String>, String)> = sqlx::query_as(
                "SELECT submission_status, grading_job_id, question_id \
                 FROM practice_answers WHERE id = ?",
            )
            .bind(&related_entity_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(database_error)?;
            let Some((submission_status, grading_job_id, question_id)) = answer else {
                return Ok(());
            };
            if submission_status != "submitted" || grading_job_id.as_deref() != Some(job_id) {
                return Ok(());
            }
            let current: Option<(String,)> = sqlx::query_as(
                "SELECT id FROM grading_records WHERE answer_id = ? AND is_current = 1",
            )
            .bind(&related_entity_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(database_error)?;
            if current.is_some() {
                return Ok(());
            }
            let payload: Value = serde_json::from_str(&payload_json)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            let max_score = payload
                .get("max_score")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let (default_code, default_message) = if terminal_status == "cancelled" {
                ("cancelled", "评分任务已取消")
            } else if kind == "image_grading" {
                ("image_grading_failed", "图片评分失败")
            } else {
                ("text_grading_failed", "文本评分失败")
            };
            let code = error_code
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(default_code);
            let message = if terminal_status == "cancelled" {
                default_message
            } else {
                error_message
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or(default_message)
            };
            let attempt_no: Option<(i64,)> = sqlx::query_as(
                "SELECT COALESCE(MAX(attempt_no), 0) + 1 FROM grading_records WHERE answer_id = ?",
            )
            .bind(&related_entity_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(database_error)?;
            let attempt_no = attempt_no.map(|(value,)| value).unwrap_or(1);
            sqlx::query(
                "INSERT INTO grading_records \
                 (id, answer_id, question_id, attempt_no, is_current, method, status, max_score, \
                  failure_code, failure_message, job_id, decision_version, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, 1, 'ai', 'failed', ?, ?, ?, ?, 0, ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&related_entity_id)
            .bind(&question_id)
            .bind(attempt_no)
            .bind(max_score)
            .bind(code)
            .bind(message)
            .bind(job_id)
            .bind(now_ms)
            .bind(now_ms)
            .execute(&mut **tx)
            .await
            .map_err(database_error)?;
            sqlx::query(
                "UPDATE practice_answers SET grading_status = 'failed', updated_at = ? \
                 WHERE id = ? AND grading_job_id = ? \
                   AND grading_status IN ('queued', 'grading')",
            )
            .bind(now_ms)
            .bind(&related_entity_id)
            .bind(job_id)
            .execute(&mut **tx)
            .await
            .map_err(database_error)?;
        }
        "knowledge_extraction" | "question_generation" => {
            let row: Option<(String,)> = sqlx::query_as(
                "SELECT task_type FROM ai_generation_jobs WHERE id = ? AND job_id = ?",
            )
            .bind(&related_entity_id)
            .bind(job_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(database_error)?;
            let Some((task_type,)) = row else {
                return Ok(());
            };
            let (status, default_code, default_message) = if terminal_status == "cancelled" {
                ("cancelled", "cancelled", "job cancelled")
            } else if task_type == "knowledge_extraction" {
                ("failed", "extraction_failed", "知识点提取失败")
            } else {
                ("failed", "generation_failed", "题目生成失败")
            };
            let code = error_code
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(default_code);
            let message = error_message
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(default_message);
            sqlx::query(
                "UPDATE ai_generation_jobs \
                 SET status = ?, error_code = ?, error_message = ?, finished_at = ?, updated_at = ? \
                 WHERE id = ? AND job_id = ? AND status IN ('pending', 'running')",
            )
            .bind(status)
            .bind(code)
            .bind(message)
            .bind(now_ms)
            .bind(now_ms)
            .bind(&related_entity_id)
            .bind(job_id)
            .execute(&mut **tx)
            .await
            .map_err(database_error)?;
        }
        _ => {}
    }
    Ok(())
}

impl JobLogRow {
    fn into_domain(self) -> Result<JobLog, RepositoryError> {
        let level = JobLogLevel::parse(&self.level).ok_or_else(|| {
            RepositoryError::InvalidData(format!("unknown job log level {}", self.level))
        })?;
        let details = self
            .details_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(JobLog {
            id: self.id,
            job_id: self.job_id,
            level,
            message: self.message,
            details,
            created_at: self.created_at,
        })
    }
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        .fetch_one(&mut *tx)
        .await
        .map_err(database_error)?;
        append_job_event(
            &mut tx,
            &row.id,
            "created",
            &json!({
                "kind": &row.kind,
                "status": "pending",
                "priority": row.priority,
            }),
            now,
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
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

    async fn list(&self, filter: &JobFilter) -> Result<Page<Job>, RepositoryError> {
        let page = filter.page.max(1);
        let page_size = filter.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let kind = filter.kind.map(JobKind::as_str);
        let status = filter.status.map(JobStatus::as_str);
        let related_type = filter.related_entity_type.as_deref();
        let related_id = filter.related_entity_id.as_deref();
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM jobs \
             WHERE (? IS NULL OR kind = ?) \
               AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR related_entity_type = ?) \
               AND (? IS NULL OR related_entity_id = ?)",
        )
        .bind(kind)
        .bind(kind)
        .bind(status)
        .bind(status)
        .bind(related_type)
        .bind(related_type)
        .bind(related_id)
        .bind(related_id)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let rows = sqlx::query_as::<_, JobRow>(
            "SELECT * FROM jobs \
             WHERE (? IS NULL OR kind = ?) \
               AND (? IS NULL OR status = ?) \
               AND (? IS NULL OR related_entity_type = ?) \
               AND (? IS NULL OR related_entity_id = ?) \
             ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(kind)
        .bind(kind)
        .bind(status)
        .bind(status)
        .bind(related_type)
        .bind(related_type)
        .bind(related_id)
        .bind(related_id)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(Page {
            items: rows
                .into_iter()
                .map(JobRow::into_domain)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }

    async fn list_logs(
        &self,
        job_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<Page<JobLog>, RepositoryError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM job_logs WHERE job_id = ?")
            .bind(job_id)
            .fetch_one(self.database.pool())
            .await
            .map_err(database_error)?;
        let rows = sqlx::query_as::<_, JobLogRow>(
            "SELECT id, job_id, level, message, details_json, created_at \
             FROM job_logs WHERE job_id = ? \
             ORDER BY created_at ASC, id ASC LIMIT ? OFFSET ?",
        )
        .bind(job_id)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        Ok(Page {
            items: rows
                .into_iter()
                .map(JobLogRow::into_domain)
                .collect::<Result<_, _>>()?,
            total,
            page,
            page_size,
        })
    }

    async fn list_job_events(
        &self,
        job_id: &str,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<JobEvent>, RepositoryError> {
        let limit = limit.clamp(1, 500);
        let rows = sqlx::query_as::<_, JobEventRow>(
            "SELECT id, job_id, event_type, payload_json, created_at \
             FROM job_events WHERE job_id = ? AND id > ? \
             ORDER BY id ASC LIMIT ?",
        )
        .bind(job_id)
        .bind(after_id.max(0))
        .bind(limit)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(JobEventRow::into_domain).collect()
    }

    async fn latest_job_event_id(&self, job_id: &str) -> Result<Option<i64>, RepositoryError> {
        sqlx::query_scalar("SELECT MAX(id) FROM job_events WHERE job_id = ?")
            .bind(job_id)
            .fetch_one(self.database.pool())
            .await
            .map_err(database_error)
    }

    async fn append_log(
        &self,
        job_id: &str,
        level: JobLogLevel,
        message: &str,
        details: Option<&Value>,
        now_ms: i64,
    ) -> Result<JobLog, RepositoryError> {
        let id = Uuid::new_v4().to_string();
        let details_json = details
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        sqlx::query(
            "INSERT INTO job_logs (id, job_id, level, message, details_json, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(job_id)
        .bind(level.as_str())
        .bind(message)
        .bind(details_json)
        .bind(now_ms)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        append_job_event(
            &mut tx,
            job_id,
            "log",
            &json!({
                "level": level.as_str(),
                "message": message,
            }),
            now_ms,
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        Ok(JobLog {
            id,
            job_id: job_id.to_owned(),
            level,
            message: message.to_owned(),
            details: details.cloned(),
            created_at: now_ms,
        })
    }

    async fn update_progress(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        progress: i32,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let progress = progress.clamp(0, 100);
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let updated = sqlx::query(
            "UPDATE jobs SET progress = ?, updated_at = ? \
             WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ?",
        )
        .bind(progress)
        .bind(now_ms)
        .bind(id)
        .bind(worker_id)
        .bind(attempt)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                "progress",
                &json!({
                    "status": "running",
                    "progress": progress,
                }),
                now_ms,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn retry_or_fail(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        retryable: bool,
        error_code: &str,
        error_message: &str,
        now_ms: i64,
    ) -> Result<Option<JobFailureOutcome>, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        if retryable {
            let updated = sqlx::query(
                "UPDATE jobs SET status = 'pending', attempt = attempt + 1, \
                 worker_id = NULL, lease_expires_at = NULL, heartbeat_at = NULL, \
                 progress = 0, result_json = NULL, error_code = NULL, error_message = NULL, \
                 finished_at = NULL, updated_at = ? \
                 WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ? \
                   AND cancel_requested = 0 AND attempt < max_attempts",
            )
            .bind(now_ms)
            .bind(id)
            .bind(worker_id)
            .bind(attempt)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?;
            if updated.rows_affected() == 1 {
                append_job_event(
                    &mut tx,
                    id,
                    "retried",
                    &json!({
                        "status": "pending",
                        "attempt": attempt + 1,
                        "error_code": error_code,
                    }),
                    now_ms,
                )
                .await?;
                tx.commit().await.map_err(database_error)?;
                return Ok(Some(JobFailureOutcome::Retried));
            }
        }
        let failed = sqlx::query(
            "UPDATE jobs SET status = 'failed', error_code = ?, error_message = ?, \
             finished_at = ?, updated_at = ?, lease_expires_at = NULL, heartbeat_at = NULL \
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
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if failed.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                "failed",
                &json!({
                    "status": "failed",
                    "attempt": attempt,
                    "error_code": error_code,
                }),
                now_ms,
            )
            .await?;
            sync_related_terminal_state(
                &mut tx,
                id,
                "failed",
                Some(error_code),
                Some(error_message),
                now_ms,
            )
            .await?;
            tx.commit().await.map_err(database_error)?;
            return Ok(Some(JobFailureOutcome::Failed));
        }
        tx.commit().await.map_err(database_error)?;
        Ok(None)
    }

    async fn finish_cancelled(
        &self,
        id: &str,
        worker_id: &str,
        attempt: i32,
        now_ms: i64,
    ) -> Result<bool, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let updated = sqlx::query(
            "UPDATE jobs SET status = 'cancelled', finished_at = ?, \
             error_code = 'cancelled', error_message = 'job cancelled', updated_at = ?, \
             lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ? \
               AND cancel_requested = 1",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(worker_id)
        .bind(attempt)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                "cancelled",
                &json!({
                    "status": "cancelled",
                    "attempt": attempt,
                    "error_code": "cancelled",
                }),
                now_ms,
            )
            .await?;
            sync_related_terminal_state(
                &mut tx,
                id,
                "cancelled",
                Some("cancelled"),
                Some("job cancelled"),
                now_ms,
            )
            .await?;
            tx.commit().await.map_err(database_error)?;
            return Ok(true);
        }
        tx.commit().await.map_err(database_error)?;
        Ok(false)
    }

    async fn claim_next(
        &self,
        worker_id: &str,
        lease_expires_at: i64,
        now_ms: i64,
    ) -> Result<Option<Job>, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
        let Some(row) = row else {
            tx.commit().await.map_err(database_error)?;
            return Ok(None);
        };
        append_job_event(
            &mut tx,
            &row.id,
            "started",
            &json!({
                "status": "running",
                "attempt": row.attempt,
            }),
            now_ms,
        )
        .await?;
        tx.commit().await.map_err(database_error)?;
        row.into_domain().map(Some)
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let updated = sqlx::query(
            "UPDATE jobs \
             SET status = ?, result_json = ?, progress = 100, error_code = NULL, \
                 error_message = NULL, finished_at = ?, updated_at = ?, \
                 lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE id = ? AND status = 'running' AND worker_id = ? AND attempt = ?",
        )
        .bind(status.as_str())
        .bind(result_json)
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .bind(worker_id)
        .bind(attempt)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                status.as_str(),
                &json!({
                    "status": status.as_str(),
                    "attempt": attempt,
                    "progress": 100,
                }),
                now_ms,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if updated.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                "failed",
                &json!({
                    "status": "failed",
                    "attempt": attempt,
                    "error_code": error_code,
                }),
                now_ms,
            )
            .await?;
            sync_related_terminal_state(
                &mut tx,
                id,
                "failed",
                Some(error_code),
                Some(error_message),
                now_ms,
            )
            .await?;
            tx.commit().await.map_err(database_error)?;
            return Ok(true);
        }
        tx.commit().await.map_err(database_error)?;
        Ok(false)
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
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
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
        .fetch_all(&mut *tx)
        .await
        .map_err(database_error)?;
        let jobs = rows
            .into_iter()
            .map(JobRow::into_domain)
            .collect::<Result<Vec<_>, _>>()?;
        for job in &jobs {
            match job.status {
                JobStatus::Pending => {
                    append_job_event(
                        &mut tx,
                        &job.id,
                        "reclaimed",
                        &json!({
                            "status": "pending",
                            "attempt": job.attempt,
                        }),
                        now_ms,
                    )
                    .await?;
                }
                JobStatus::Failed => {
                    append_job_event(
                        &mut tx,
                        &job.id,
                        "failed",
                        &json!({
                            "status": "failed",
                            "attempt": job.attempt,
                            "error_code": job.error_code.as_deref().unwrap_or("lease_expired"),
                        }),
                        now_ms,
                    )
                    .await?;
                }
                JobStatus::Cancelled => {
                    append_job_event(
                        &mut tx,
                        &job.id,
                        "cancelled",
                        &json!({
                            "status": "cancelled",
                            "attempt": job.attempt,
                            "error_code": "cancelled",
                        }),
                        now_ms,
                    )
                    .await?;
                }
                _ => {}
            }
            if matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
                sync_related_terminal_state(
                    &mut tx,
                    &job.id,
                    job.status.as_str(),
                    job.error_code.as_deref(),
                    job.error_message.as_deref(),
                    now_ms,
                )
                .await?;
            }
        }
        tx.commit().await.map_err(database_error)?;
        Ok(jobs)
    }

    async fn cancel(&self, id: &str, now_ms: i64) -> Result<Option<Job>, RepositoryError> {
        let mut tx = self.database.pool().begin().await.map_err(database_error)?;
        let pending = sqlx::query(
            "UPDATE jobs \
             SET status = 'cancelled', cancel_requested = 1, finished_at = ?, \
                 error_code = 'cancelled', \
                 error_message = 'job cancelled', updated_at = ?, \
                 lease_expires_at = NULL, heartbeat_at = NULL \
             WHERE id = ? AND status = 'pending'",
        )
        .bind(now_ms)
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if pending.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                "cancelled",
                &json!({
                    "status": "cancelled",
                    "error_code": "cancelled",
                }),
                now_ms,
            )
            .await?;
            sync_related_terminal_state(
                &mut tx,
                id,
                "cancelled",
                Some("cancelled"),
                Some("job cancelled"),
                now_ms,
            )
            .await?;
        }
        let running = sqlx::query(
            "UPDATE jobs SET cancel_requested = 1, updated_at = ? \
             WHERE id = ? AND status = 'running' AND cancel_requested = 0",
        )
        .bind(now_ms)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
        if running.rows_affected() == 1 {
            append_job_event(
                &mut tx,
                id,
                "progress",
                &json!({
                    "status": "running",
                    "cancel_requested": true,
                }),
                now_ms,
            )
            .await?;
        }
        tx.commit().await.map_err(database_error)?;
        self.get(id).await
    }
}
