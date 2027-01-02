//! Async question import/export service and safe file placement.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use aqb_application::content::{ContentError, ContentService, ExportQuestions, ImportQuestions};
use aqb_application::repositories::JobRepository;
use aqb_application::repositories::RepositoryError;
use aqb_application::transfers::{
    ExportDownload, ExportFileFilter, ExportFileView, TransferApplication,
};
use aqb_common::{now_ms, AppError, ErrorCode};
use aqb_domain::{Job, JobKind, NewJob};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::json;
use uuid::Uuid;

use crate::database::Database;
use crate::paths::DataPaths;
use crate::repositories::{NewExportFileRecord, SqliteExportFileRepository};

#[derive(Clone)]
pub struct TransferService {
    content: Arc<ContentService>,
    jobs: Arc<dyn JobRepository>,
    exports: SqliteExportFileRepository,
    paths: DataPaths,
}

impl TransferService {
    pub fn new(
        content: Arc<ContentService>,
        jobs: Arc<dyn JobRepository>,
        database: Database,
        paths: DataPaths,
    ) -> Self {
        Self {
            content,
            jobs,
            exports: SqliteExportFileRepository::new(database),
            paths,
        }
    }
}

pub(crate) fn resolve_area_path(
    paths: &DataPaths,
    relative_path: &str,
    area: &Path,
) -> Option<PathBuf> {
    let relative = Path::new(relative_path);
    if relative.is_absolute() {
        return None;
    }
    if relative
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    let full = paths.root().join(relative);
    full.starts_with(area).then_some(full)
}

fn content_error(error: ContentError) -> AppError {
    AppError::from(error)
}

fn repository_error(error: RepositoryError) -> AppError {
    match error {
        RepositoryError::InvalidData(message) => AppError::new(ErrorCode::Validation, message),
        RepositoryError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
        RepositoryError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
        RepositoryError::Backend(message) => AppError::new(ErrorCode::Internal, message),
    }
}

#[async_trait::async_trait]
impl TransferApplication for TransferService {
    async fn create_import_job(&self, request: ImportQuestions) -> Result<Job, AppError> {
        let bytes = STANDARD
            .decode(request.content_base64.trim())
            .map_err(|_| AppError::new(ErrorCode::Validation, "导入文件内容不是有效 Base64"))?;
        self.content
            .validate_import_upload(&request.bank_id, &request.filename, &bytes)
            .await
            .map_err(content_error)?;
        let filename = request.filename.trim();
        let extension = Path::new(filename)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| AppError::new(ErrorCode::Validation, "导入文件缺少扩展名"))?;
        let id = Uuid::new_v4().to_string();
        let stored_filename = format!("import-{id}.{extension}");
        let relative_path = format!("data/imports/{stored_filename}");
        let full_path = self.paths.imports_dir().join(&stored_filename);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| AppError::new(ErrorCode::Internal, "创建导入目录失败"))?;
        }
        fs::write(&full_path, &bytes)
            .map_err(|_| AppError::new(ErrorCode::Internal, "写入导入文件失败"))?;
        let mut job = NewJob::new(
            JobKind::QuestionImport,
            json!({
                "bank_id": request.bank_id,
                "filename": filename,
                "relative_path": relative_path,
            }),
        );
        job.related_entity_type = Some("question_bank".to_owned());
        job.related_entity_id = Some(request.bank_id);
        match self.jobs.enqueue(&job).await {
            Ok(job) => Ok(job),
            Err(error) => {
                let _ = fs::remove_file(&full_path);
                Err(repository_error(error))
            }
        }
    }

    async fn create_export_job(&self, request: ExportQuestions) -> Result<Job, AppError> {
        let job = NewJob::new(
            JobKind::QuestionExport,
            json!({
                "format": request.format,
                "filter": request.filter,
            }),
        );
        self.jobs.enqueue(&job).await.map_err(repository_error)
    }

    async fn list_exports(
        &self,
        filter: ExportFileFilter,
    ) -> Result<aqb_application::content::Page<ExportFileView>, AppError> {
        let filter = filter.normalized();
        self.exports
            .list(filter.page, filter.page_size, filter.include_deleted)
            .await
            .map_err(repository_error)
    }

    async fn get_export(&self, id: &str) -> Result<Option<ExportFileView>, AppError> {
        self.exports
            .get_active(id)
            .await
            .map(|row| row.map(|row| row.into_view()))
            .map_err(repository_error)
    }

    async fn delete_export(&self, id: &str) -> Result<bool, AppError> {
        let Some(row) = self
            .exports
            .get_active(id)
            .await
            .map_err(repository_error)?
        else {
            return Ok(false);
        };
        let deleted = self
            .exports
            .mark_deleted(id, now_ms())
            .await
            .map_err(repository_error)?;
        if deleted {
            if let Some(path) =
                resolve_area_path(&self.paths, &row.relative_path, &self.paths.exports_dir())
            {
                let _ = fs::remove_file(path);
            }
        }
        Ok(deleted)
    }

    async fn download_export(&self, id: &str) -> Result<ExportDownload, AppError> {
        let Some(row) = self
            .exports
            .get_active(id)
            .await
            .map_err(repository_error)?
        else {
            return Err(AppError::new(ErrorCode::NotFound, "导出文件不存在"));
        };
        let Some(path) =
            resolve_area_path(&self.paths, &row.relative_path, &self.paths.exports_dir())
        else {
            return Err(AppError::new(ErrorCode::Internal, "导出文件路径无效"));
        };
        match fs::read(&path) {
            Ok(bytes) => Ok(ExportDownload {
                filename: row.filename,
                mime_type: row.mime_type,
                bytes,
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let _ = self.exports.mark_deleted(id, now_ms()).await;
                Err(AppError::new(ErrorCode::NotFound, "导出文件不存在"))
            }
            Err(_) => Err(AppError::new(ErrorCode::Internal, "读取导出文件失败")),
        }
    }
}

/// Shared helper used by export jobs to turn a persisting row into a safe result.
pub(crate) fn export_result(record: &NewExportFileRecord) -> serde_json::Value {
    json!({
        "export_id": record.id,
        "filename": record.filename,
        "size_bytes": record.size_bytes,
        "sha256": record.sha256,
    })
}
