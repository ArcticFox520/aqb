use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use aqb_common::{now_ms, AppError, ErrorCode};
pub use aqb_domain::JobEvent;
use aqb_domain::{Job, JobKind, JobLog, JobLogLevel, JobStatus};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::content::Page;
use crate::repositories::{JobRepository, RepositoryError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobFailureOutcome {
    Retried,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFence {
    pub job_id: String,
    pub worker_id: String,
    pub attempt: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobOutcomeStatus {
    Succeeded,
    Partial,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobOutcome {
    pub status: JobOutcomeStatus,
    pub result: Option<Value>,
}

impl JobOutcome {
    pub fn succeeded(result: Option<Value>) -> Self {
        Self {
            status: JobOutcomeStatus::Succeeded,
            result,
        }
    }

    pub fn partial(result: Option<Value>) -> Self {
        Self {
            status: JobOutcomeStatus::Partial,
            result,
        }
    }

    pub fn cancelled() -> Self {
        Self {
            status: JobOutcomeStatus::Cancelled,
            result: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFailure {
    pub retryable: bool,
    pub code: String,
    pub message: String,
}

impl JobFailure {
    pub fn retryable(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            retryable: true,
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn permanent(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            retryable: false,
            code: code.into(),
            message: message.into(),
        }
    }
}

#[async_trait]
pub trait JobHandler: Send + Sync {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure>;
}

#[derive(Clone)]
pub struct JobContext {
    fence: JobFence,
    repository: Arc<dyn JobRepository>,
    cancel: Arc<AtomicBool>,
}

impl JobContext {
    pub fn new(
        fence: JobFence,
        repository: Arc<dyn JobRepository>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            fence,
            repository,
            cancel,
        }
    }

    pub fn fence(&self) -> JobFence {
        self.fence.clone()
    }

    pub fn job_id(&self) -> &str {
        &self.fence.job_id
    }

    pub fn worker_id(&self) -> &str {
        &self.fence.worker_id
    }

    pub fn attempt(&self) -> i32 {
        self.fence.attempt
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn cancellation_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub async fn progress(&self, percent: i32) -> Result<(), RepositoryError> {
        self.repository
            .update_progress(
                &self.fence.job_id,
                &self.fence.worker_id,
                self.fence.attempt,
                percent,
                now_ms(),
            )
            .await?;
        Ok(())
    }

    pub async fn log(
        &self,
        level: JobLogLevel,
        message: &str,
        details: Option<Value>,
    ) -> Result<(), RepositoryError> {
        self.repository
            .append_log(
                &self.fence.job_id,
                level,
                message,
                details.as_ref(),
                now_ms(),
            )
            .await?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct JobFilter {
    pub kind: Option<JobKind>,
    pub status: Option<JobStatus>,
    pub related_entity_type: Option<String>,
    pub related_entity_id: Option<String>,
    pub page: i64,
    pub page_size: i64,
}

impl Default for JobFilter {
    fn default() -> Self {
        Self {
            kind: None,
            status: None,
            related_entity_type: None,
            related_entity_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct JobView {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub priority: i32,
    pub result: Option<Value>,
    pub progress: i32,
    pub attempt: i32,
    pub max_attempts: i32,
    pub retry_of_job_id: Option<String>,
    pub cancel_requested: bool,
    pub timeout_seconds: Option<i32>,
    pub related_entity_type: Option<String>,
    pub related_entity_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

impl From<Job> for JobView {
    fn from(job: Job) -> Self {
        Self {
            id: job.id,
            kind: job.kind.as_str().to_owned(),
            status: job.status.as_str().to_owned(),
            priority: job.priority,
            result: job.result,
            progress: job.progress,
            attempt: job.attempt,
            max_attempts: job.max_attempts,
            retry_of_job_id: job.retry_of_job_id,
            cancel_requested: job.cancel_requested,
            timeout_seconds: job.timeout_seconds,
            related_entity_type: job.related_entity_type,
            related_entity_id: job.related_entity_id,
            error_code: job.error_code,
            error_message: job.error_message,
            created_at: job.created_at,
            updated_at: job.updated_at,
            started_at: job.started_at,
            finished_at: job.finished_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct JobLogView {
    pub id: String,
    pub job_id: String,
    pub level: JobLogLevel,
    pub message: String,
    pub details: Option<Value>,
    pub created_at: i64,
}

impl From<JobLog> for JobLogView {
    fn from(log: JobLog) -> Self {
        Self {
            id: log.id,
            job_id: log.job_id,
            level: log.level,
            message: log.message,
            details: log.details,
            created_at: log.created_at,
        }
    }
}

#[derive(Debug, Error)]
pub enum JobError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Validation(String),
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

impl From<JobError> for AppError {
    fn from(error: JobError) -> Self {
        match error {
            JobError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
            JobError::Validation(message) => AppError::new(ErrorCode::Validation, message),
            JobError::Repository(error) => match error {
                RepositoryError::InvalidData(message) => {
                    AppError::new(ErrorCode::Validation, message)
                }
                RepositoryError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
                RepositoryError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
                RepositoryError::Backend(message) => AppError::new(ErrorCode::Internal, message),
            },
        }
    }
}

#[derive(Clone)]
pub struct JobService {
    repository: Arc<dyn JobRepository>,
}

impl JobService {
    pub fn new(repository: Arc<dyn JobRepository>) -> Self {
        Self { repository }
    }

    pub async fn list(&self, filter: JobFilter) -> Result<Page<Job>, JobError> {
        let filter = JobFilter {
            page: filter.page.max(1),
            page_size: filter.page_size.clamp(1, 200),
            ..filter
        };
        Ok(self.repository.list(&filter).await?)
    }

    pub async fn get(&self, id: &str) -> Result<Job, JobError> {
        self.repository
            .get(id)
            .await?
            .ok_or_else(|| JobError::NotFound("任务不存在".to_owned()))
    }

    pub async fn logs(
        &self,
        id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<Page<JobLog>, JobError> {
        self.get(id).await?;
        Ok(self
            .repository
            .list_logs(id, page.max(1), page_size.clamp(1, 200))
            .await?)
    }

    pub async fn cancel(&self, id: &str) -> Result<Job, JobError> {
        self.repository
            .cancel(id, now_ms())
            .await?
            .ok_or_else(|| JobError::NotFound("任务不存在".to_owned()))
    }

    /// Return durable events with `id > after_id` in ascending order.
    pub async fn list_events(
        &self,
        id: &str,
        after_id: i64,
        limit: i64,
    ) -> Result<Vec<JobEvent>, JobError> {
        Ok(self
            .repository
            .list_job_events(id, after_id.max(0), limit.clamp(1, 500))
            .await?)
    }

    pub async fn latest_event_id(&self, id: &str) -> Result<Option<i64>, JobError> {
        Ok(self.repository.latest_job_event_id(id).await?)
    }
}
