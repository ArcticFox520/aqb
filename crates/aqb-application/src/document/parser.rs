use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use aqb_domain::{DocumentPageStatus, ExtractionMethod};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::error::DocumentFileError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ParseConfig {
    #[serde(default)]
    pub force_ocr: bool,
    #[serde(default)]
    pub ocr_languages: Option<String>,
    #[serde(default = "default_chunk_max_chars")]
    pub chunk_max_chars: usize,
}

impl Default for ParseConfig {
    fn default() -> Self {
        Self {
            force_ocr: false,
            ocr_languages: None,
            chunk_max_chars: default_chunk_max_chars(),
        }
    }
}

fn default_chunk_max_chars() -> usize {
    12_000
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentLimits {
    pub max_file_bytes: u64,
    pub max_image_bytes: u64,
    pub max_request_bytes: u64,
    pub max_pages: usize,
    pub max_page_text_chars: usize,
    pub chunk_max_chars: usize,
    pub text_threshold_chars: usize,
    pub max_image_side: u32,
    pub max_image_pixels: u64,
    pub pdf_dpi: u32,
    pub command_timeout_seconds: u64,
    pub default_ocr_languages: String,
}

impl Default for DocumentLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 100 * 1024 * 1024,
            max_image_bytes: 20 * 1024 * 1024,
            max_request_bytes: 200 * 1024 * 1024,
            max_pages: 2_000,
            max_page_text_chars: 2_000_000,
            chunk_max_chars: 12_000,
            text_threshold_chars: 20,
            max_image_side: 4_000,
            max_image_pixels: 40_000_000,
            pdf_dpi: 150,
            command_timeout_seconds: 120,
            default_ocr_languages: "chi_sim+eng".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EngineStatus {
    pub available: bool,
    pub version: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentCapabilities {
    pub poppler: EngineStatus,
    pub tesseract: EngineStatus,
    pub ocr_languages: Vec<String>,
    pub limits: DocumentLimits,
}

#[derive(Debug, Clone)]
pub struct ParseRequest {
    pub document_id: String,
    pub original_filename: String,
    pub source_path: PathBuf,
    pub workspace_dir: PathBuf,
    pub config: ParseConfig,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedPage {
    pub page_no: i64,
    pub status: DocumentPageStatus,
    pub extraction_method: Option<ExtractionMethod>,
    pub text: Option<String>,
    pub ocr_confidence: Option<f64>,
    pub image_file: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub char_count: i64,
    pub error_message: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedDocument {
    pub pages: Vec<ParsedPage>,
}

#[derive(Debug, Clone)]
pub struct OcrRequest {
    pub page_no: i64,
    pub image_path: PathBuf,
    pub config: ParseConfig,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrResult {
    pub text: String,
    pub ocr_confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct ParseError {
    pub message: String,
    pub retryable: bool,
}

impl ParseError {
    pub fn retryable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: true,
        }
    }

    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDocumentFile {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPageImage {
    pub relative_path: String,
    pub mime_type: String,
}

#[async_trait]
pub trait DocumentFileStore: Send + Sync {
    async fn save_document(
        &self,
        original_filename: &str,
        bytes: &[u8],
    ) -> Result<StoredDocumentFile, DocumentFileError>;
    async fn resolve_document_path(
        &self,
        relative_path: &str,
    ) -> Result<PathBuf, DocumentFileError>;
    async fn save_page_image(
        &self,
        bytes: &[u8],
        extension: &str,
    ) -> Result<StoredPageImage, DocumentFileError>;
    async fn read_page_image(&self, relative_path: &str) -> Result<Vec<u8>, DocumentFileError>;
    async fn resolve_page_image_path(
        &self,
        relative_path: &str,
    ) -> Result<PathBuf, DocumentFileError>;
    async fn delete_page_image(&self, relative_path: &str) -> Result<bool, DocumentFileError>;
    async fn delete_document(&self, relative_path: &str) -> Result<bool, DocumentFileError>;
}

#[async_trait]
pub trait DocumentParser: Send + Sync {
    async fn parse(&self, request: ParseRequest) -> Result<ParsedDocument, ParseError>;
    async fn ocr(&self, request: OcrRequest) -> Result<OcrResult, ParseError>;
    async fn capabilities(&self) -> DocumentCapabilities;
}
