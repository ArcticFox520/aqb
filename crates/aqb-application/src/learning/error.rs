use serde_json::Value;
use thiserror::Error;

use crate::repositories::RepositoryError;

#[derive(Debug, Error)]
pub enum LearningError {
    #[error("{message}")]
    Validation {
        message: String,
        data: Option<Value>,
    },
    #[error("{message}")]
    NotFound { message: String },
    #[error("{message}")]
    Conflict {
        message: String,
        data: Option<Value>,
    },
    #[error("{0}")]
    ModelCapability(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Internal(String),
    #[error("学习仓库错误: {0}")]
    Repository(RepositoryError),
}

impl LearningError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation {
            message: message.into(),
            data: None,
        }
    }

    pub fn validation_with_data(message: impl Into<String>, data: Value) -> Self {
        Self::Validation {
            message: message.into(),
            data: Some(data),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound {
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict {
            message: message.into(),
            data: None,
        }
    }

    pub fn conflict_with_data(message: impl Into<String>, data: Value) -> Self {
        Self::Conflict {
            message: message.into(),
            data: Some(data),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    pub fn data(&self) -> Option<&Value> {
        match self {
            Self::Validation { data, .. } | Self::Conflict { data, .. } => data.as_ref(),
            _ => None,
        }
    }

    pub fn is_validation(&self) -> bool {
        matches!(self, Self::Validation { .. })
    }
}

impl From<RepositoryError> for LearningError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::InvalidData(message) => Self::validation(message),
            RepositoryError::NotFound(message) => Self::not_found(message),
            RepositoryError::Conflict(message) => Self::conflict(message),
            RepositoryError::Backend(message) => Self::internal(message),
        }
    }
}
