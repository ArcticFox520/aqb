use aqb_common::{AppError, ErrorCode};
use aqb_domain::content::ValidationError;
use thiserror::Error;

use crate::repositories::RepositoryError;

#[derive(Debug, Error)]
pub enum AiError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    ModelCapability(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Internal(String),
    #[error("AI 仓库错误: {0}")]
    Repository(RepositoryError),
}

impl From<RepositoryError> for AiError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::InvalidData(message) => Self::Validation(message),
            RepositoryError::NotFound(message) => Self::NotFound(message),
            RepositoryError::Conflict(message) => Self::Conflict(message),
            RepositoryError::Backend(message) => Self::Internal(message),
        }
    }
}

impl From<ValidationError> for AiError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error.message)
    }
}

impl From<AiError> for AppError {
    fn from(error: AiError) -> Self {
        match error {
            AiError::Validation(message) => AppError::new(ErrorCode::Validation, message),
            AiError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
            AiError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
            AiError::ModelCapability(message) => AppError::new(ErrorCode::ModelCapability, message),
            AiError::Unavailable(message) => AppError::new(ErrorCode::Unavailable, message),
            AiError::Internal(message) => AppError::new(ErrorCode::Internal, message),
            AiError::Repository(error) => AppError::new(ErrorCode::Internal, error.to_string()),
        }
    }
}
