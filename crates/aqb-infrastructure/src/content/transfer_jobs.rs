//! Durable job handlers for async question import and export.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use aqb_application::content::{ContentError, ContentService, ExportFormat, ExportQuestions};
use aqb_application::jobs::{JobContext, JobFailure, JobHandler, JobOutcome};
use aqb_application::repositories::RepositoryError;
use aqb_common::now_ms;
use aqb_domain::{Job, JobKind, JobLogLevel};
use async_trait::async_trait;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::paths::DataPaths;
use crate::repositories::{NewExportFileRecord, SqliteExportFileRepository};

use super::transfers::{export_result, resolve_area_path};

#[derive(Clone)]
pub struct QuestionImportHandler {
    content: Arc<ContentService>,
    paths: DataPaths,
}

impl QuestionImportHandler {
    pub fn new(content: Arc<ContentService>, paths: DataPaths) -> Self {
        Self { content, paths }
    }
}

fn payload_string(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn remove_input(path: Option<&Path>) {
    if let Some(path) = path {
        let _ = fs::remove_file(path);
    }
}

fn import_failure(error: ContentError) -> JobFailure {
    match error {
        ContentError::Validation(message) => JobFailure::permanent("invalid_import", message),
        ContentError::NotFound(message) => JobFailure::permanent("bank_not_found", message),
        ContentError::Conflict(message) => JobFailure::permanent("import_conflict", message),
        ContentError::Unavailable => JobFailure::retryable("storage_unavailable", "内容服务不可用"),
        ContentError::Repository(_) | ContentError::Internal(_) => {
            JobFailure::retryable("storage_error", "保存导入结果失败")
        }
    }
}

fn export_failure(error: ContentError) -> JobFailure {
    match error {
        ContentError::Validation(message) => JobFailure::permanent("invalid_export", message),
        ContentError::NotFound(message) => JobFailure::permanent("export_source_missing", message),
        ContentError::Conflict(message) => JobFailure::permanent("export_conflict", message),
        ContentError::Unavailable => JobFailure::retryable("storage_unavailable", "内容服务不可用"),
        ContentError::Repository(_) | ContentError::Internal(_) => {
            JobFailure::retryable("storage_error", "创建导出文件失败")
        }
    }
}

fn repository_failure(_error: RepositoryError) -> JobFailure {
    JobFailure::retryable("storage_error", "保存导出记录失败")
}

#[async_trait]
impl JobHandler for QuestionImportHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        if job.kind != JobKind::QuestionImport {
            return Err(JobFailure::permanent("invalid_job", "任务类型不匹配"));
        }
        let bank_id = payload_string(&job.payload, "bank_id")
            .ok_or_else(|| JobFailure::permanent("invalid_job", "任务缺少题库标识"))?;
        let filename = payload_string(&job.payload, "filename")
            .ok_or_else(|| JobFailure::permanent("invalid_job", "任务缺少导入文件名"))?;
        let relative_path = payload_string(&job.payload, "relative_path")
            .ok_or_else(|| JobFailure::permanent("invalid_job", "任务缺少导入文件"))?;
        let Some(input_path) =
            resolve_area_path(&self.paths, &relative_path, &self.paths.imports_dir())
        else {
            return Err(JobFailure::permanent("invalid_job", "导入文件路径无效"));
        };
        if ctx.is_cancelled() {
            remove_input(Some(&input_path));
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx
            .log(
                JobLogLevel::Info,
                "开始导入题目",
                Some(json!({"filename": filename})),
            )
            .await;
        let _ = ctx.progress(10).await;
        let bytes = match fs::read(&input_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(JobFailure::permanent(
                    "import_file_missing",
                    "导入输入文件缺失",
                ));
            }
            Err(_) => {
                if job.attempt >= job.max_attempts {
                    remove_input(Some(&input_path));
                }
                return Err(JobFailure::retryable(
                    "import_read_failed",
                    "读取导入输入文件失败",
                ));
            }
        };
        let _ = ctx.progress(40).await;
        match self
            .content
            .import_questions_bytes(&bank_id, &filename, &bytes)
            .await
        {
            Ok(report) => {
                remove_input(Some(&input_path));
                let _ = ctx.progress(90).await;
                let result = serde_json::to_value(&report)
                    .map_err(|_| JobFailure::permanent("invalid_result", "导入结果序列化失败"))?;
                let _ = ctx
                    .log(
                        JobLogLevel::Info,
                        &format!(
                            "导入完成：成功 {} 题，失败 {} 行",
                            report.imported, report.failed
                        ),
                        None,
                    )
                    .await;
                if ctx.is_cancelled() {
                    Ok(JobOutcome::cancelled())
                } else if report.failed > 0 {
                    Ok(JobOutcome::partial(Some(result)))
                } else {
                    Ok(JobOutcome::succeeded(Some(result)))
                }
            }
            Err(error) => {
                let failure = import_failure(error);
                if !failure.retryable || job.attempt >= job.max_attempts {
                    remove_input(Some(&input_path));
                }
                Err(failure)
            }
        }
    }
}

#[derive(Clone)]
pub struct QuestionExportHandler {
    content: Arc<ContentService>,
    exports: SqliteExportFileRepository,
    paths: DataPaths,
}

impl QuestionExportHandler {
    pub fn new(
        content: Arc<ContentService>,
        exports: SqliteExportFileRepository,
        paths: DataPaths,
    ) -> Self {
        Self {
            content,
            exports,
            paths,
        }
    }

    async fn existing_result(&self, job_id: &str) -> Result<Option<Value>, JobFailure> {
        let Some(row) = self
            .exports
            .get_by_job_id(job_id)
            .await
            .map_err(repository_failure)?
        else {
            return Ok(None);
        };
        let Some(path) =
            resolve_area_path(&self.paths, &row.relative_path, &self.paths.exports_dir())
        else {
            let _ = self.exports.mark_deleted(&row.id, now_ms()).await;
            return Ok(None);
        };
        if !path.is_file() {
            let _ = self.exports.mark_deleted(&row.id, now_ms()).await;
            return Ok(None);
        }
        Ok(Some(json!({
            "export_id": row.id,
            "filename": row.filename,
            "size_bytes": row.size_bytes,
            "sha256": row.sha256,
        })))
    }
}

#[async_trait]
impl JobHandler for QuestionExportHandler {
    async fn handle(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        if job.kind != JobKind::QuestionExport {
            return Err(JobFailure::permanent("invalid_job", "任务类型不匹配"));
        }
        if ctx.is_cancelled() {
            return Ok(JobOutcome::cancelled());
        }
        if let Some(result) = self.existing_result(&job.id).await? {
            let _ = ctx.progress(100).await;
            return Ok(JobOutcome::succeeded(Some(result)));
        }
        let request: ExportQuestions = serde_json::from_value(job.payload.clone())
            .map_err(|_| JobFailure::permanent("invalid_job", "导出任务参数无效"))?;
        let format: ExportFormat = request.format;
        let _ = ctx.log(JobLogLevel::Info, "开始导出题目", None).await;
        let _ = ctx.progress(20).await;
        let exported = self
            .content
            .export_questions_bytes(request)
            .await
            .map_err(export_failure)?;
        if ctx.is_cancelled() {
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx.progress(60).await;
        let id = Uuid::new_v4().to_string();
        let filename = format!("questions-export-{id}.{}", format.extension());
        let relative_path = format!("data/exports/{filename}");
        let full_path = self.paths.exports_dir().join(&filename);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| JobFailure::retryable("export_write_failed", "创建导出目录失败"))?;
        }
        fs::write(&full_path, &exported.bytes)
            .map_err(|_| JobFailure::retryable("export_write_failed", "写入导出文件失败"))?;
        let size_bytes = exported.bytes.len() as i64;
        let sha256 = hex::encode(Sha256::digest(&exported.bytes));
        let record = NewExportFileRecord {
            id: id.clone(),
            job_id: Some(job.id.clone()),
            filename: filename.clone(),
            relative_path,
            mime_type: exported.mime_type,
            size_bytes,
            sha256: sha256.clone(),
            created_at: now_ms(),
        };
        match self.exports.insert(&record).await {
            Ok(_) => {
                let _ = ctx.progress(95).await;
                let result = export_result(&record);
                let _ = ctx
                    .log(JobLogLevel::Info, &format!("导出完成：{filename}"), None)
                    .await;
                if ctx.is_cancelled() {
                    let _ = self.exports.mark_deleted(&id, now_ms()).await;
                    let _ = fs::remove_file(&full_path);
                    Ok(JobOutcome::cancelled())
                } else {
                    Ok(JobOutcome::succeeded(Some(result)))
                }
            }
            Err(error) => {
                let _ = fs::remove_file(&full_path);
                Err(repository_failure(error))
            }
        }
    }
}

#[allow(dead_code)]
fn _kind_check(kind: JobKind) -> bool {
    matches!(kind, JobKind::QuestionImport | JobKind::QuestionExport)
}
