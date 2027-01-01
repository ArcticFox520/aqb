use aqb_common::{AppError, ErrorCode};
use aqb_domain::content::ValidationError;
use thiserror::Error;

use crate::repositories::RepositoryError;

/// Content use-case errors before they are mapped to the stable application
/// error envelope.
#[derive(Debug, Error)]
pub enum ContentError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("内容服务不可用")]
    Unavailable,
    #[error("内容仓库错误: {0}")]
    Repository(RepositoryError),
    #[error("{0}")]
    Internal(String),
}

impl From<RepositoryError> for ContentError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::InvalidData(message) => Self::Validation(message),
            RepositoryError::NotFound(message) => Self::NotFound(message),
            RepositoryError::Conflict(message) => Self::Conflict(message),
            RepositoryError::Backend(message) => Self::Internal(message),
        }
    }
}

impl From<ValidationError> for ContentError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error.message)
    }
}

impl From<ContentError> for AppError {
    fn from(error: ContentError) -> Self {
        match error {
            ContentError::Validation(message) => AppError::new(ErrorCode::Validation, message),
            ContentError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
            ContentError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
            ContentError::Unavailable => AppError::new(ErrorCode::Unavailable, "内容服务不可用"),
            ContentError::Repository(error) => {
                AppError::new(ErrorCode::Internal, error.to_string())
            }
            ContentError::Internal(message) => AppError::new(ErrorCode::Internal, message),
        }
    }
}
