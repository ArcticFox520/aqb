use std::sync::Arc;

use aqb_common::{now_ms, AppError, ErrorCode};
use aqb_domain::{Job, JobKind, JobLog, JobStatus};
use thiserror::Error;

use crate::content::Page;
use crate::repositories::{JobRepository, RepositoryError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobFailureOutcome {
    Retried,
    Failed,
}

#[derive(Debug, Clone)]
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
}
