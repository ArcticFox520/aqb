//! Async question import/export DTOs and application port.

use aqb_common::AppError;
use aqb_domain::Job;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::content::{ExportQuestions, ImportQuestions, Page};

/// Safe metadata for a persisted export file. Never includes storage paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExportFileView {
    pub id: String,
    pub job_id: Option<String>,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct ExportFileFilter {
    pub include_deleted: bool,
    pub page: i64,
    pub page_size: i64,
}

impl ExportFileFilter {
    pub fn normalized(&self) -> Self {
        Self {
            include_deleted: self.include_deleted,
            page: self.page.max(1),
            page_size: self.page_size.clamp(1, 200),
        }
    }
}

impl Default for ExportFileFilter {
    fn default() -> Self {
        Self {
            include_deleted: false,
            page: 1,
            page_size: 20,
        }
    }
}

/// Raw export bytes for an HTTP/Tauri download.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportDownload {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[async_trait]
pub trait TransferApplication: Send + Sync {
    async fn create_import_job(&self, request: ImportQuestions) -> Result<Job, AppError>;
    async fn create_export_job(&self, request: ExportQuestions) -> Result<Job, AppError>;
    async fn list_exports(
        &self,
        filter: ExportFileFilter,
    ) -> Result<Page<ExportFileView>, AppError>;
    async fn get_export(&self, id: &str) -> Result<Option<ExportFileView>, AppError>;
    async fn delete_export(&self, id: &str) -> Result<bool, AppError>;
    async fn download_export(&self, id: &str) -> Result<ExportDownload, AppError>;
}
