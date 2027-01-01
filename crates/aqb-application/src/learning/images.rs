//! Ports for answer image files, processing and local OCR.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use async_trait::async_trait;
use thiserror::Error;

use super::dto::{CompressOptions, CropRect};

#[derive(Debug, Clone, PartialEq)]
pub struct ImageInfo {
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessedImage {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessImageSpec {
    pub rotation_degrees: i64,
    pub crop: Option<CropRect>,
    pub compress: Option<CompressOptions>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiImageData {
    pub media_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrText {
    pub text: String,
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredAnswerFile {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct MediaError {
    pub message: String,
    pub retryable: bool,
}

impl MediaError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
        }
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
        }
    }

    pub fn too_large(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: true,
        }
    }
}

#[async_trait]
pub trait AnswerFileStore: Send + Sync {
    async fn save_original(
        &self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<StoredAnswerFile, MediaError>;
    async fn save_processed(&self, bytes: &[u8]) -> Result<StoredAnswerFile, MediaError>;
    async fn read(&self, relative_path: &str) -> Result<Vec<u8>, MediaError>;
    async fn resolve_path(&self, relative_path: &str) -> Result<PathBuf, MediaError>;
    async fn delete(&self, relative_path: &str) -> Result<bool, MediaError>;
}

#[async_trait]
pub trait AnswerImageProcessor: Send + Sync {
    async fn validate(&self, bytes: Vec<u8>) -> Result<ImageInfo, MediaError>;
    async fn process(
        &self,
        bytes: Vec<u8>,
        spec: &ProcessImageSpec,
    ) -> Result<ProcessedImage, MediaError>;
    async fn prepare_ai_image(&self, bytes: Vec<u8>) -> Result<AiImageData, MediaError>;
}

#[async_trait]
pub trait ImageOcr: Send + Sync {
    async fn available(&self) -> bool;
    async fn recognize(&self, path: &Path, cancel: Arc<AtomicBool>) -> Result<OcrText, MediaError>;
}
