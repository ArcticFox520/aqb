use aqb_common::{AppError, ErrorCode};
use aqb_domain::content::ValidationError;
use thiserror::Error;

use crate::ai::AiError;
use crate::content::ContentError;
use crate::repositories::RepositoryError;

#[derive(Debug, Error)]
pub enum GenerationError {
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
    #[error("生成仓库错误: {0}")]
    Repository(RepositoryError),
}

impl From<RepositoryError> for GenerationError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::InvalidData(message) => Self::Validation(message),
            RepositoryError::NotFound(message) => Self::NotFound(message),
            RepositoryError::Conflict(message) => Self::Conflict(message),
            RepositoryError::Backend(message) => Self::Internal(message),
        }
    }
}

impl From<ValidationError> for GenerationError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error.message)
    }
}

impl From<AiError> for GenerationError {
    fn from(error: AiError) -> Self {
        match error {
            AiError::Validation(message) => Self::Validation(message),
            AiError::NotFound(message) => Self::NotFound(message),
            AiError::Conflict(message) => Self::Conflict(message),
            AiError::ModelCapability(message) => Self::ModelCapability(message),
            AiError::Unavailable(message) => Self::Unavailable(message),
            AiError::Internal(message) => Self::Internal(message),
            AiError::Repository(error) => Self::Internal(error.to_string()),
        }
    }
}

impl From<ContentError> for GenerationError {
    fn from(error: ContentError) -> Self {
        match error {
            ContentError::Validation(message) => Self::Validation(message),
            ContentError::NotFound(message) => Self::NotFound(message),
            ContentError::Conflict(message) => Self::Conflict(message),
            ContentError::Unavailable => Self::Unavailable("内容服务不可用".to_owned()),
            ContentError::Repository(error) => Self::Internal(error.to_string()),
            ContentError::Internal(message) => Self::Internal(message),
        }
    }
}

impl From<GenerationError> for AppError {
    fn from(error: GenerationError) -> Self {
        match error {
            GenerationError::Validation(message) => AppError::new(ErrorCode::Validation, message),
            GenerationError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
            GenerationError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
            GenerationError::ModelCapability(message) => {
                AppError::new(ErrorCode::ModelCapability, message)
            }
            GenerationError::Unavailable(message) => AppError::new(ErrorCode::Unavailable, message),
            GenerationError::Internal(message) => AppError::new(ErrorCode::Internal, message),
            GenerationError::Repository(error) => {
                AppError::new(ErrorCode::Internal, error.to_string())
            }
        }
    }
}
