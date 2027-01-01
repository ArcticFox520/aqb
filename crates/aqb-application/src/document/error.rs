use aqb_common::{AppError, ErrorCode};
use aqb_domain::content::ValidationError;
use thiserror::Error;

use crate::repositories::RepositoryError;

#[derive(Debug, Error)]
pub enum DocumentFileError {
    #[error("文件不存在: {0}")]
    NotFound(String),
    #[error("文件路径无效: {0}")]
    InvalidPath(String),
    #[error("文件系统错误: {0}")]
    Io(String),
}

#[derive(Debug, Error)]
pub enum DocumentError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    FileTooLarge(String),
    #[error("{0}")]
    UnsupportedMedia(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Internal(String),
    #[error("文档仓库错误: {0}")]
    Repository(RepositoryError),
}

impl From<RepositoryError> for DocumentError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::InvalidData(message) => Self::Validation(message),
            RepositoryError::NotFound(message) => Self::NotFound(message),
            RepositoryError::Conflict(message) => Self::Conflict(message),
            RepositoryError::Backend(message) => Self::Internal(message),
        }
    }
}

impl From<ValidationError> for DocumentError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error.message)
    }
}

impl From<DocumentError> for AppError {
    fn from(error: DocumentError) -> Self {
        match error {
            DocumentError::Validation(message) => AppError::new(ErrorCode::Validation, message),
            DocumentError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
            DocumentError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
            DocumentError::FileTooLarge(message) => AppError::new(ErrorCode::FileTooLarge, message),
            DocumentError::UnsupportedMedia(message) => {
                AppError::new(ErrorCode::UnsupportedMedia, message)
            }
            DocumentError::Unavailable(message) => AppError::new(ErrorCode::Unavailable, message),
            DocumentError::Internal(message) => AppError::new(ErrorCode::Internal, message),
            DocumentError::Repository(error) => {
                AppError::new(ErrorCode::Internal, error.to_string())
            }
        }
    }
}
