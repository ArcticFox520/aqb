use aqb_domain::{Document, DocumentPage, DocumentPageStatus, DocumentStatus, ExtractionMethod};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::parser::DocumentCapabilities;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, utoipa::ToSchema)]
#[serde(default)]
pub struct CreateDocument {
    pub filename: String,
    pub content_base64: String,
    pub title: Option<String>,
    pub bank_id: Option<String>,
    pub auto_parse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct DocumentFilter {
    pub status: Option<DocumentStatus>,
    pub bank_id: Option<String>,
    pub q: Option<String>,
    pub include_deleted: bool,
    pub page: i64,
    pub page_size: i64,
}

impl Default for DocumentFilter {
    fn default() -> Self {
        Self {
            status: None,
            bank_id: None,
            q: None,
            include_deleted: false,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, utoipa::ToSchema)]
#[serde(default)]
pub struct DocumentParseRequest {
    pub force: bool,
    pub force_ocr: bool,
    pub ocr_languages: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, utoipa::ToSchema)]
#[serde(default)]
pub struct DocumentOcrRequest {
    pub force: bool,
    pub ocr_languages: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NewDocument {
    pub id: String,
    pub bank_id: Option<String>,
    pub title: String,
    pub original_filename: String,
    pub stored_filename: String,
    pub relative_path: String,
    pub file_ext: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub parse_config: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentView {
    pub id: String,
    pub bank_id: Option<String>,
    pub title: String,
    pub original_filename: String,
    pub file_ext: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub status: DocumentStatus,
    pub page_count: i64,
    pub parsed_page_count: i64,
    pub ocr_page_count: i64,
    pub chunk_count: i64,
    pub parse_config: Option<Value>,
    pub error_message: Option<String>,
    pub latest_job_id: Option<String>,
    pub parse_started_at: Option<i64>,
    pub parse_finished_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

impl From<Document> for DocumentView {
    fn from(document: Document) -> Self {
        Self {
            id: document.id,
            bank_id: document.bank_id,
            title: document.title,
            original_filename: document.original_filename,
            file_ext: document.file_ext,
            mime_type: document.mime_type,
            size_bytes: document.size_bytes,
            sha256: document.sha256,
            status: document.status,
            page_count: document.page_count,
            parsed_page_count: document.parsed_page_count,
            ocr_page_count: document.ocr_page_count,
            chunk_count: document.chunk_count,
            parse_config: document.parse_config,
            error_message: document.error_message,
            latest_job_id: document.latest_job_id,
            parse_started_at: document.parse_started_at,
            parse_finished_at: document.parse_finished_at,
            created_at: document.created_at,
            updated_at: document.updated_at,
            deleted_at: document.deleted_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentPageView {
    pub page_no: i64,
    pub status: DocumentPageStatus,
    pub extraction_method: Option<ExtractionMethod>,
    pub ocr_confidence: Option<f64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub char_count: i64,
    pub error_message: Option<String>,
    pub has_image: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<DocumentPage> for DocumentPageView {
    fn from(page: DocumentPage) -> Self {
        Self {
            page_no: page.page_no,
            status: page.status,
            extraction_method: page.extraction_method,
            ocr_confidence: page.ocr_confidence,
            width: page.width,
            height: page.height,
            char_count: page.char_count,
            error_message: page.error_message,
            has_image: page
                .image_relative_path
                .as_deref()
                .is_some_and(|path| !path.is_empty()),
            created_at: page.created_at,
            updated_at: page.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentPageDetail {
    pub page_no: i64,
    pub status: DocumentPageStatus,
    pub extraction_method: Option<ExtractionMethod>,
    pub text: Option<String>,
    pub ocr_confidence: Option<f64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub char_count: i64,
    pub error_message: Option<String>,
    pub image_base64: Option<String>,
    pub image_mime_type: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentJobView {
    pub job_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DocumentChunkWrite {
    pub chunk_index: i64,
    pub page_numbers: Vec<i64>,
    pub content_text: String,
    pub char_start: i64,
    pub char_end: i64,
    pub content_hash: String,
}

pub type DocumentCapabilitiesView = DocumentCapabilities;
