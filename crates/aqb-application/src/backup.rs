//! Public backup/restore DTOs shared by HTTP, Tauri and the Web client.

use aqb_common::AppError;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::content::Page;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BackupView {
    pub id: String,
    pub filename: String,
    pub backup_type: String,
    pub status: String,
    pub format_version: i32,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub includes_uploads: bool,
    pub includes_documents: bool,
    pub included_areas: Vec<String>,
    pub excluded_areas: Vec<String>,
    pub note: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub last_restored_at: Option<i64>,
    pub restore_count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct BackupFilter {
    pub backup_type: Option<String>,
    pub status: Option<String>,
    pub include_deleted: bool,
    pub page: i64,
    pub page_size: i64,
}

impl Default for BackupFilter {
    fn default() -> Self {
        Self {
            backup_type: None,
            status: None,
            include_deleted: false,
            page: 1,
            page_size: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, utoipa::ToSchema)]
pub struct RestoreStatus {
    pub phase: String,
    pub backup_id: Option<String>,
    pub pre_restore_backup_id: Option<String>,
    pub restart_required: bool,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackupArchive {
    pub filename: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, utoipa::ToSchema)]
pub struct RestorePrepareResult {
    pub backup_id: String,
    pub pre_restore_backup_id: Option<String>,
    pub restart_required: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, utoipa::ToSchema)]
pub struct CreateBackupRequest {
    pub include_uploads: Option<bool>,
    pub include_documents: Option<bool>,
    pub include_pages: Option<bool>,
    pub include_answers: Option<bool>,
    pub include_config: Option<bool>,
    pub note: Option<String>,
}

/// Application port for backup management consumed by HTTP/Tauri adapters.
#[async_trait]
pub trait BackupApplication: Send + Sync {
    async fn list_backups(&self, filter: BackupFilter) -> Result<Page<BackupView>, AppError>;
    async fn get_backup(&self, id: &str) -> Result<Option<BackupView>, AppError>;
    async fn create_backup(&self, request: CreateBackupRequest) -> Result<BackupView, AppError>;
    async fn delete_backup(&self, id: &str) -> Result<bool, AppError>;
    async fn restore_prepare(&self, backup_id: &str) -> Result<RestorePrepareResult, AppError>;
    async fn restore_status(&self) -> Result<RestoreStatus, AppError>;
    async fn download_backup(&self, id: &str) -> Result<BackupArchive, AppError>;
}
