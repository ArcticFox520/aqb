use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use aqb_common::{now_ms, redact_absolute_paths};
use aqb_domain::content::normalize_optional_text;
use aqb_domain::document::{validate_original_filename, validate_upload_format};
use aqb_domain::{
    Document, DocumentPage, DocumentPageStatus, DocumentStatus, ExtractionMethod, Job, JobKind,
    JobLogLevel, NewJob,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::content::Page;
use crate::jobs::{JobContext, JobFailure, JobOutcome};
use crate::repositories::{JobRepository, RepositoryError, SettingsRepository};

use super::dto::{
    CreateDocument, DocumentCapabilitiesView, DocumentChunkWrite, DocumentFilter, DocumentJobView,
    DocumentOcrRequest, DocumentPageDetail, DocumentPageView, DocumentParseRequest, DocumentView,
    NewDocument,
};
use super::error::DocumentError;
use super::parser::{
    DocumentFileStore, DocumentLimits, DocumentParser, OcrRequest, ParseConfig, ParseRequest,
    ParsedPage,
};
use super::repository::DocumentRepository;

const DEFAULT_MAX_ATTEMPTS: i32 = 3;
const MAX_OCR_LANGUAGE_TOKENS: usize = 16;
const MAX_OCR_LANGUAGE_LENGTH: usize = 200;

#[derive(Clone)]
pub struct DocumentService {
    repository: Arc<dyn DocumentRepository>,
    files: Arc<dyn DocumentFileStore>,
    parser: Arc<dyn DocumentParser>,
    #[allow(dead_code)]
    jobs: Arc<dyn JobRepository>,
    limits: DocumentLimits,
    settings: Option<Arc<dyn SettingsRepository>>,
}

impl DocumentService {
    pub fn new(
        repository: Arc<dyn DocumentRepository>,
        files: Arc<dyn DocumentFileStore>,
        parser: Arc<dyn DocumentParser>,
        jobs: Arc<dyn JobRepository>,
        limits: DocumentLimits,
    ) -> Self {
        Self {
            repository,
            files,
            parser,
            jobs,
            limits,
            settings: None,
        }
    }

    pub fn with_settings(mut self, settings: Arc<dyn SettingsRepository>) -> Self {
        self.settings = Some(settings);
        self
    }

    async fn effective_ocr_languages(
        &self,
        requested: Option<&str>,
    ) -> Result<Option<String>, DocumentError> {
        if requested.is_some() {
            return normalize_ocr_languages(requested);
        }
        if let Some(settings) = self.settings.as_ref() {
            if let Some(setting) = settings.get("document.ocr_languages").await? {
                if let Some(raw) = setting.value.as_str() {
                    if !raw.trim().is_empty() {
                        return normalize_ocr_languages(Some(raw));
                    }
                }
            }
        }
        Ok(None)
    }

    pub async fn create_document(
        &self,
        request: CreateDocument,
    ) -> Result<DocumentView, DocumentError> {
        let filename = validate_original_filename(&request.filename)?;
        let extension = upload_extension(&filename)
            .ok_or_else(|| DocumentError::UnsupportedMedia("文件缺少扩展名".to_owned()))?;
        if !is_supported_extension(&extension) {
            return Err(DocumentError::UnsupportedMedia(
                "不支持的文件类型".to_owned(),
            ));
        }
        let is_image = is_image_extension(&extension);
        let max_bytes = if is_image {
            self.limits.max_image_bytes.min(self.limits.max_file_bytes)
        } else {
            self.limits.max_file_bytes
        };

        if request.content_base64.len() as u64 > self.limits.max_request_bytes {
            return Err(DocumentError::FileTooLarge(
                "上传内容超过请求体大小上限".to_owned(),
            ));
        }
        let estimated = (request.content_base64.len() as u64).saturating_mul(3) / 4;
        if estimated > max_bytes.saturating_add(2) {
            return Err(DocumentError::FileTooLarge(upload_size_message(
                is_image, max_bytes,
            )));
        }
        let bytes = STANDARD
            .decode(&request.content_base64)
            .map_err(|_| DocumentError::Validation("文件内容不是有效的 Base64".to_owned()))?;
        if bytes.len() as u64 > max_bytes {
            return Err(DocumentError::FileTooLarge(upload_size_message(
                is_image, max_bytes,
            )));
        }
        let format = validate_upload_format(&filename, &bytes)?;

        let title = normalize_optional_text(request.title.as_deref(), "资料标题", 200)?
            .unwrap_or_else(|| filename.clone());
        let bank_id = normalize_optional_text(request.bank_id.as_deref(), "题库 ID", 200)?;
        if let Some(bank_id) = bank_id.as_deref() {
            if !self.repository.bank_exists(bank_id).await? {
                return Err(DocumentError::NotFound("题库不存在".to_owned()));
            }
        }

        let stored = self
            .files
            .save_document(&filename, &bytes)
            .await
            .map_err(|_| DocumentError::Internal("保存资料文件失败".to_owned()))?;
        let id = Uuid::new_v4().to_string();
        let parse_config = serde_json::to_value(ParseConfig {
            ocr_languages: self.effective_ocr_languages(None).await?,
            ..ParseConfig::default()
        })
        .map_err(|_| DocumentError::Internal("解析配置无法序列化".to_owned()))?;
        let document = NewDocument {
            id: id.clone(),
            bank_id,
            title,
            original_filename: filename,
            stored_filename: stored.relative_path.clone(),
            relative_path: stored.relative_path.clone(),
            file_ext: format.extension,
            mime_type: format.mime_type.to_owned(),
            size_bytes: stored.size_bytes as i64,
            sha256: stored.sha256,
            parse_config: Some(parse_config),
        };
        let auto_job = if request.auto_parse {
            Some(self.new_job(JobKind::DocumentParse, &id))
        } else {
            None
        };
        let created = match self
            .repository
            .create_document(&document, auto_job.as_ref(), now_ms())
            .await
        {
            Ok(created) => created,
            Err(error) => {
                let _ = self.files.delete_document(&document.relative_path).await;
                return Err(error.into());
            }
        };
        Ok(DocumentView::from(created))
    }

    pub async fn list_documents(
        &self,
        filter: DocumentFilter,
    ) -> Result<Page<DocumentView>, DocumentError> {
        let page = self.repository.list_documents(&filter).await?;
        Ok(Page {
            items: page.items.into_iter().map(DocumentView::from).collect(),
            total: page.total,
            page: page.page,
            page_size: page.page_size,
        })
    }

    pub async fn get_document(&self, id: &str) -> Result<DocumentView, DocumentError> {
        self.require_document(id).await.map(DocumentView::from)
    }

    pub async fn delete_document(&self, id: &str) -> Result<(), DocumentError> {
        if self.repository.delete_document(id, now_ms()).await? {
            Ok(())
        } else {
            Err(DocumentError::NotFound("资料不存在".to_owned()))
        }
    }

    pub async fn list_pages(
        &self,
        document_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<Page<DocumentPageView>, DocumentError> {
        let _ = self.require_document(document_id).await?;
        let pages = self
            .repository
            .list_pages(document_id, page, page_size)
            .await?;
        Ok(Page {
            items: pages
                .items
                .into_iter()
                .map(DocumentPageView::from)
                .collect(),
            total: pages.total,
            page: pages.page,
            page_size: pages.page_size,
        })
    }

    pub async fn get_page(
        &self,
        document_id: &str,
        page_no: i64,
    ) -> Result<DocumentPageDetail, DocumentError> {
        let _ = self.require_document(document_id).await?;
        let page = self
            .repository
            .get_page(document_id, page_no)
            .await?
            .ok_or_else(|| DocumentError::NotFound("页面不存在".to_owned()))?;
        let (image_base64, image_mime_type) = match page.image_relative_path.as_deref() {
            Some(relative_path) if !relative_path.is_empty() => {
                match self.files.read_page_image(relative_path).await {
                    Ok(bytes) => (
                        Some(STANDARD.encode(bytes)),
                        Some(image_mime_type(relative_path).to_owned()),
                    ),
                    Err(_) => (None, None),
                }
            }
            _ => (None, None),
        };
        Ok(DocumentPageDetail {
            page_no: page.page_no,
            status: page.status,
            extraction_method: page.extraction_method,
            text: page.content_text,
            ocr_confidence: page.ocr_confidence,
            width: page.width,
            height: page.height,
            char_count: page.char_count,
            error_message: page.error_message,
            image_base64,
            image_mime_type,
            created_at: page.created_at,
            updated_at: page.updated_at,
        })
    }

    pub async fn capabilities(&self) -> DocumentCapabilitiesView {
        self.parser.capabilities().await
    }

    pub async fn trigger_parse(
        &self,
        document_id: &str,
        request: DocumentParseRequest,
    ) -> Result<DocumentJobView, DocumentError> {
        let _ = self.require_document(document_id).await?;
        self.validate_limits()?;
        let languages = self
            .effective_ocr_languages(request.ocr_languages.as_deref())
            .await?;
        let config = serde_json::to_value(ParseConfig {
            force_ocr: request.force_ocr,
            ocr_languages: languages,
            chunk_max_chars: self.limits.chunk_max_chars,
        })
        .map_err(|_| DocumentError::Internal("解析配置无法序列化".to_owned()))?;
        self.start_job(document_id, JobKind::DocumentParse, &config, request.force)
            .await
    }

    pub async fn trigger_ocr(
        &self,
        document_id: &str,
        request: DocumentOcrRequest,
    ) -> Result<DocumentJobView, DocumentError> {
        let _ = self.require_document(document_id).await?;
        self.validate_limits()?;
        let languages = self
            .effective_ocr_languages(request.ocr_languages.as_deref())
            .await?;
        let pages = self.repository.list_all_pages(document_id).await?;
        if !pages.iter().any(|page| {
            page.image_relative_path
                .as_deref()
                .is_some_and(|path| !path.is_empty())
        }) {
            return Err(DocumentError::Conflict(
                "资料没有可用的页面图像，无法执行 OCR".to_owned(),
            ));
        }
        let config = serde_json::to_value(ParseConfig {
            force_ocr: false,
            ocr_languages: languages,
            chunk_max_chars: self.limits.chunk_max_chars,
        })
        .map_err(|_| DocumentError::Internal("解析配置无法序列化".to_owned()))?;
        self.start_job(document_id, JobKind::Ocr, &config, request.force)
            .await
    }

    async fn start_job(
        &self,
        document_id: &str,
        kind: JobKind,
        config: &Value,
        force: bool,
    ) -> Result<DocumentJobView, DocumentError> {
        let job = self.new_job(kind, document_id);
        let created = self
            .repository
            .start_document_job(document_id, &job, config, force, now_ms())
            .await?;
        Ok(DocumentJobView {
            job_id: created.job_id,
        })
    }

    fn new_job(&self, kind: JobKind, document_id: &str) -> NewJob {
        let mut job = NewJob::new(kind, json!({"document_id": document_id}));
        job.related_entity_type = Some("document".to_owned());
        job.related_entity_id = Some(document_id.to_owned());
        job.max_attempts = DEFAULT_MAX_ATTEMPTS;
        job.timeout_seconds = Some(self.job_timeout_seconds(kind));
        job
    }

    fn job_timeout_seconds(&self, kind: JobKind) -> i32 {
        let base = self.limits.command_timeout_seconds.clamp(1, 3_600) as i64;
        let multiplier = match kind {
            JobKind::DocumentParse => 10,
            _ => 5,
        };
        base.saturating_mul(multiplier).clamp(300, 7_200) as i32
    }

    async fn require_document(&self, id: &str) -> Result<Document, DocumentError> {
        self.repository
            .get_document(id, false)
            .await?
            .ok_or_else(|| DocumentError::NotFound("资料不存在".to_owned()))
    }

    fn validate_limits(&self) -> Result<(), DocumentError> {
        if self.limits.max_pages == 0 {
            return Err(DocumentError::Validation("最大页数必须大于 0".to_owned()));
        }
        if self.limits.max_page_text_chars == 0 {
            return Err(DocumentError::Validation(
                "单页文本上限必须大于 0".to_owned(),
            ));
        }
        if self.limits.chunk_max_chars == 0 {
            return Err(DocumentError::Validation("分块长度必须大于 0".to_owned()));
        }
        if self.limits.command_timeout_seconds == 0 {
            return Err(DocumentError::Validation(
                "外部命令超时必须大于 0".to_owned(),
            ));
        }
        Ok(())
    }
}

impl DocumentService {
    pub async fn run_parse(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        if job.kind != JobKind::DocumentParse {
            return Err(JobFailure::permanent("invalid_job", "任务类型不匹配"));
        }
        let document_id = job_document_id(job)?;
        let workspace = create_workspace()?;
        let result = self
            .run_parse_inner(job, ctx, &document_id, &workspace)
            .await;
        let _ = tokio::fs::remove_dir_all(&workspace).await;
        result
    }

    async fn run_parse_inner(
        &self,
        job: &Job,
        ctx: &JobContext,
        document_id: &str,
        workspace: &Path,
    ) -> Result<JobOutcome, JobFailure> {
        let Some(document) = self
            .repository
            .get_document(document_id, true)
            .await
            .map_err(storage_failure)?
        else {
            return Err(JobFailure::permanent("document_not_found", "资料不存在"));
        };
        if document.deleted_at.is_some()
            || document.latest_job_id.as_deref() != Some(job.id.as_str())
        {
            return Ok(JobOutcome::cancelled());
        }
        let fence = ctx.fence();
        if ctx.is_cancelled() {
            let _ = self
                .repository
                .mark_document_cancelled(&fence, document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let config = match parse_job_config(&document) {
            Ok(config) => config,
            Err(message) => {
                let _ = self
                    .repository
                    .mark_document_failed(&fence, document_id, &message, now_ms())
                    .await;
                return Err(JobFailure::permanent("invalid_config", message));
            }
        };
        let marked = self
            .repository
            .mark_document_parsing(&fence, document_id, now_ms())
            .await
            .map_err(storage_failure)?;
        if !marked {
            let _ = self
                .repository
                .mark_document_cancelled(&fence, document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx
            .log(
                JobLogLevel::Info,
                "开始解析资料",
                Some(json!({"document_id": document_id})),
            )
            .await;
        let _ = ctx.progress(10).await;

        let source_path = match self
            .files
            .resolve_document_path(&document.relative_path)
            .await
        {
            Ok(path) => path,
            Err(_) => {
                let message = "资料文件不存在或无法访问";
                let _ = self
                    .repository
                    .mark_document_failed(&fence, document_id, message, now_ms())
                    .await;
                let _ = ctx.log(JobLogLevel::Error, message, None).await;
                return Err(JobFailure::permanent("source_missing", message));
            }
        };
        let old_pages = self
            .repository
            .list_all_pages(document_id)
            .await
            .map_err(storage_failure)?;
        let request = ParseRequest {
            document_id: document_id.to_owned(),
            original_filename: document.original_filename.clone(),
            source_path,
            workspace_dir: workspace.to_path_buf(),
            config: config.clone(),
            cancel: ctx.cancellation_flag(),
        };
        let parsed = match self.parser.parse(request).await {
            Ok(parsed) => parsed,
            Err(error) => {
                let safe_message = redact_absolute_paths(&error.message);
                if ctx.is_cancelled() || error.message.contains("取消") {
                    let _ = self
                        .repository
                        .mark_document_cancelled(&fence, document_id, now_ms())
                        .await;
                    let _ = ctx.log(JobLogLevel::Warning, "解析已取消", None).await;
                    return Ok(JobOutcome::cancelled());
                }
                let preserve = old_pages
                    .iter()
                    .any(|page| page.status == DocumentPageStatus::Succeeded);
                let message = with_preservation(&safe_message, preserve);
                let _ = self
                    .repository
                    .mark_document_failed(&fence, document_id, &message, now_ms())
                    .await;
                let _ = ctx
                    .log(
                        JobLogLevel::Error,
                        &format!("解析失败: {safe_message}"),
                        Some(json!({"retryable": error.retryable})),
                    )
                    .await;
                return Err(if error.retryable {
                    JobFailure::retryable("parse_failed", safe_message)
                } else {
                    JobFailure::permanent("parse_failed", safe_message)
                });
            }
        };
        if ctx.is_cancelled() {
            let _ = self
                .repository
                .mark_document_cancelled(&fence, document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx.progress(60).await;

        let now = now_ms();
        let mut parsed_pages = parsed.pages;
        for page in &mut parsed_pages {
            if let Some(message) = page.error_message.take() {
                page.error_message = Some(redact_absolute_paths(&message));
            }
            if let Some(warning) = page.warning.take() {
                page.warning = Some(redact_absolute_paths(&warning));
            }
        }
        parsed_pages.sort_by_key(|page| page.page_no);
        let parsed_total = parsed_pages.len() as i64;
        let new_succeeded = parsed_pages
            .iter()
            .filter(|page| page.status == DocumentPageStatus::Succeeded)
            .count() as i64;
        let new_failed = parsed_total - new_succeeded;
        let new_ocr_pages = parsed_pages
            .iter()
            .filter(|page| {
                page.status == DocumentPageStatus::Succeeded
                    && page.extraction_method == Some(ExtractionMethod::Ocr)
            })
            .count() as i64;
        let old_map: BTreeMap<i64, DocumentPage> = old_pages
            .iter()
            .cloned()
            .map(|page| (page.page_no, page))
            .collect();
        let preserve_old = old_pages
            .iter()
            .any(|page| page.status == DocumentPageStatus::Succeeded);
        let mut final_pages = Vec::with_capacity(parsed_pages.len());
        let mut warnings: Vec<String> = Vec::new();
        let mut new_images: Vec<String> = Vec::new();

        if parsed_pages.is_empty() {
            final_pages = old_pages.clone();
        } else {
            for page in &parsed_pages {
                if ctx.is_cancelled() {
                    self.delete_page_images(&new_images).await;
                    let _ = self
                        .repository
                        .mark_document_cancelled(&fence, document_id, now_ms())
                        .await;
                    return Ok(JobOutcome::cancelled());
                }
                let page_no = page.page_no;
                if let Some(warning) = page.warning.as_deref() {
                    warnings.push(format!("第 {page_no} 页: {warning}"));
                }
                let old = old_map.get(&page_no);
                let preserve = page.status != DocumentPageStatus::Succeeded
                    && old.is_some_and(|old| old.status == DocumentPageStatus::Succeeded);
                if preserve {
                    let old = old.expect("checked above").clone();
                    warnings.push(match page.error_message.as_deref() {
                        Some(error) => {
                            format!("第 {page_no} 页解析失败（{error}），已保留上次成功内容")
                        }
                        None => format!("第 {page_no} 页解析失败，已保留上次成功内容"),
                    });
                    final_pages.push(old);
                    continue;
                }
                let mut image_relative_path = None;
                if let Some(image_file) = page.image_file.as_deref() {
                    if let Some(name) = safe_page_file_name(image_file) {
                        match tokio::fs::read(workspace.join(name)).await {
                            Ok(bytes) => {
                                let extension = Path::new(name)
                                    .extension()
                                    .and_then(|value| value.to_str())
                                    .unwrap_or("png");
                                match self.files.save_page_image(&bytes, extension).await {
                                    Ok(stored) => {
                                        new_images.push(stored.relative_path.clone());
                                        image_relative_path = Some(stored.relative_path);
                                    }
                                    Err(_) => {
                                        self.delete_page_images(&new_images).await;
                                        if ctx.is_cancelled() {
                                            let _ = self
                                                .repository
                                                .mark_document_cancelled(
                                                    &fence,
                                                    document_id,
                                                    now_ms(),
                                                )
                                                .await;
                                            return Ok(JobOutcome::cancelled());
                                        }
                                        let message =
                                            with_preservation("保存页面图像失败", preserve_old);
                                        let _ = self
                                            .repository
                                            .mark_document_failed(
                                                &fence,
                                                document_id,
                                                &message,
                                                now_ms(),
                                            )
                                            .await;
                                        let _ = ctx.log(JobLogLevel::Error, &message, None).await;
                                        return Err(JobFailure::retryable(
                                            "image_save_failed",
                                            "保存页面图像失败",
                                        ));
                                    }
                                }
                            }
                            Err(_) => {
                                warnings.push(format!("第 {page_no} 页图像读取失败，已忽略页图"))
                            }
                        }
                    } else {
                        warnings.push(format!("第 {page_no} 页图像文件名无效，已忽略页图"));
                    }
                }
                final_pages.push(page_from_parsed(
                    document_id,
                    page,
                    image_relative_path,
                    now,
                ));
            }
        }
        if ctx.is_cancelled() {
            self.delete_page_images(&new_images).await;
            let _ = self
                .repository
                .mark_document_cancelled(&fence, document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        final_pages.sort_by_key(|page| page.page_no);

        let kept_images: BTreeSet<String> = final_pages
            .iter()
            .filter_map(|page| page.image_relative_path.as_deref())
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect();
        let mut obsolete = BTreeSet::new();
        for old in &old_pages {
            if let Some(path) = old
                .image_relative_path
                .as_deref()
                .filter(|path| !path.is_empty())
            {
                if !kept_images.contains(path) {
                    obsolete.insert(path.to_owned());
                }
            }
        }
        let obsolete: Vec<String> = obsolete.into_iter().collect();

        let chunks = build_page_chunks(&final_pages, config.chunk_max_chars.max(1));
        let page_count = final_pages.len() as i64;
        let parsed_page_count = final_pages
            .iter()
            .filter(|page| page.status == DocumentPageStatus::Succeeded)
            .count() as i64;
        let ocr_page_count = final_pages
            .iter()
            .filter(|page| {
                page.status == DocumentPageStatus::Succeeded
                    && page.extraction_method == Some(ExtractionMethod::Ocr)
            })
            .count() as i64;
        let final_all_succeeded = final_pages
            .iter()
            .all(|page| page.status == DocumentPageStatus::Succeeded);
        let status = if parsed_total == 0 {
            DocumentStatus::Failed
        } else if new_failed > 0 {
            if new_succeeded > 0 {
                DocumentStatus::PartiallyParsed
            } else {
                DocumentStatus::Failed
            }
        } else if final_all_succeeded {
            DocumentStatus::Parsed
        } else {
            DocumentStatus::PartiallyParsed
        };
        let error_message = match status {
            DocumentStatus::Parsed => None,
            DocumentStatus::PartiallyParsed => Some("部分页面解析失败".to_owned()),
            DocumentStatus::Failed => Some(
                if final_pages
                    .iter()
                    .any(|page| page.status == DocumentPageStatus::Succeeded)
                {
                    "解析失败，已保留上次成功页面".to_owned()
                } else {
                    "解析失败".to_owned()
                },
            ),
            _ => None,
        };
        let result = document_job_result(
            document_id,
            parsed_total,
            new_succeeded,
            new_failed,
            new_ocr_pages,
            &warnings,
        );

        match self
            .repository
            .commit_document_pages(
                &fence,
                document_id,
                &final_pages,
                &chunks,
                status,
                error_message.as_deref(),
                page_count,
                parsed_page_count,
                ocr_page_count,
                now_ms(),
            )
            .await
        {
            Ok(Some(_)) => {
                self.delete_page_images(&obsolete).await;
                self.log_warnings(ctx, &warnings).await;
                let _ = ctx
                    .log(JobLogLevel::Info, "解析完成", Some(result.clone()))
                    .await;
                if status == DocumentStatus::Failed {
                    let _ = ctx
                        .log(JobLogLevel::Error, "未解析出任何成功页面", None)
                        .await;
                    Err(JobFailure::permanent(
                        "parse_failed",
                        "未解析出任何成功页面",
                    ))
                } else if status == DocumentStatus::PartiallyParsed {
                    Ok(JobOutcome::partial(Some(result)))
                } else {
                    Ok(JobOutcome::succeeded(Some(result)))
                }
            }
            Ok(None) => {
                self.delete_page_images(&new_images).await;
                let _ = self
                    .repository
                    .mark_document_cancelled(&fence, document_id, now_ms())
                    .await;
                Ok(JobOutcome::cancelled())
            }
            Err(_) => {
                self.delete_page_images(&new_images).await;
                let _ = self
                    .repository
                    .mark_document_failed(&fence, document_id, "保存解析结果失败", now_ms())
                    .await;
                Err(JobFailure::retryable("commit_failed", "保存解析结果失败"))
            }
        }
    }

    pub async fn run_ocr(&self, job: &Job, ctx: &JobContext) -> Result<JobOutcome, JobFailure> {
        if job.kind != JobKind::Ocr {
            return Err(JobFailure::permanent("invalid_job", "任务类型不匹配"));
        }
        let document_id = job_document_id(job)?;
        let Some(document) = self
            .repository
            .get_document(&document_id, true)
            .await
            .map_err(storage_failure)?
        else {
            return Err(JobFailure::permanent("document_not_found", "资料不存在"));
        };
        if document.deleted_at.is_some()
            || document.latest_job_id.as_deref() != Some(job.id.as_str())
        {
            return Ok(JobOutcome::cancelled());
        }
        let fence = ctx.fence();
        if ctx.is_cancelled() {
            let _ = self
                .repository
                .mark_document_cancelled(&fence, &document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let config = match parse_job_config(&document) {
            Ok(config) => config,
            Err(message) => {
                let _ = self
                    .repository
                    .mark_document_failed(&fence, &document_id, &message, now_ms())
                    .await;
                return Err(JobFailure::permanent("invalid_config", message));
            }
        };
        let marked = self
            .repository
            .mark_document_parsing(&fence, &document_id, now_ms())
            .await
            .map_err(storage_failure)?;
        if !marked {
            let _ = self
                .repository
                .mark_document_cancelled(&fence, &document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let _ = ctx
            .log(
                JobLogLevel::Info,
                "开始 OCR",
                Some(json!({"document_id": document_id})),
            )
            .await;
        let _ = ctx.progress(10).await;
        let mut final_pages = self
            .repository
            .list_all_pages(&document_id)
            .await
            .map_err(storage_failure)?;
        let image_indices: Vec<usize> = final_pages
            .iter()
            .enumerate()
            .filter(|(_, page)| {
                page.image_relative_path
                    .as_deref()
                    .is_some_and(|path| !path.is_empty())
            })
            .map(|(index, _)| index)
            .collect();
        if image_indices.is_empty() {
            let message = "资料没有可用的页面图像，无法执行 OCR";
            let _ = self
                .repository
                .mark_document_failed(&fence, &document_id, message, now_ms())
                .await;
            let _ = ctx.log(JobLogLevel::Error, message, None).await;
            return Err(JobFailure::permanent("ocr_no_images", message));
        }
        let attempted = image_indices.len() as i64;
        let mut new_succeeded = 0_i64;
        let mut new_failed = 0_i64;
        let mut new_ocr_pages = 0_i64;
        let mut retryable_any = false;
        let mut warnings = Vec::new();
        for (position, index) in image_indices.iter().enumerate() {
            if ctx.is_cancelled() {
                let _ = self
                    .repository
                    .mark_document_cancelled(&fence, &document_id, now_ms())
                    .await;
                return Ok(JobOutcome::cancelled());
            }
            let page_no = final_pages[*index].page_no;
            let relative_path = final_pages[*index]
                .image_relative_path
                .clone()
                .unwrap_or_default();
            let image_path = match self.files.resolve_page_image_path(&relative_path).await {
                Ok(path) => path,
                Err(_) => {
                    new_failed += 1;
                    warnings.push(format!("第 {page_no} 页 OCR 识别失败：页面图像不存在"));
                    continue;
                }
            };
            let request = OcrRequest {
                page_no,
                image_path,
                config: config.clone(),
                cancel: ctx.cancellation_flag(),
            };
            match self.parser.ocr(request).await {
                Ok(result) if !result.text.trim().is_empty() => {
                    let text = result.text;
                    let char_count = text.chars().count() as i64;
                    let page = &mut final_pages[*index];
                    page.status = DocumentPageStatus::Succeeded;
                    page.extraction_method = Some(ExtractionMethod::Ocr);
                    page.ocr_confidence = normalize_confidence(result.ocr_confidence);
                    page.content_text = Some(text);
                    page.char_count = char_count;
                    page.error_message = None;
                    page.updated_at = now_ms();
                    new_succeeded += 1;
                    new_ocr_pages += 1;
                }
                Ok(_) => {
                    new_failed += 1;
                    warnings.push(format!("第 {page_no} 页 OCR 未识别出文本"));
                }
                Err(error) => {
                    if ctx.is_cancelled() {
                        let _ = self
                            .repository
                            .mark_document_cancelled(&fence, &document_id, now_ms())
                            .await;
                        return Ok(JobOutcome::cancelled());
                    }
                    retryable_any |= error.retryable;
                    new_failed += 1;
                    warnings.push(format!(
                        "第 {page_no} 页 OCR 识别失败：{}",
                        redact_absolute_paths(&error.message)
                    ));
                }
            }
            let _ = ctx
                .progress(10 + ((position as i64 + 1) * 80 / attempted) as i32)
                .await;
        }
        if ctx.is_cancelled() {
            let _ = self
                .repository
                .mark_document_cancelled(&fence, &document_id, now_ms())
                .await;
            return Ok(JobOutcome::cancelled());
        }
        let chunks = build_page_chunks(&final_pages, config.chunk_max_chars.max(1));
        let page_count = final_pages.len() as i64;
        let parsed_page_count = final_pages
            .iter()
            .filter(|page| page.status == DocumentPageStatus::Succeeded)
            .count() as i64;
        let ocr_page_count = final_pages
            .iter()
            .filter(|page| {
                page.status == DocumentPageStatus::Succeeded
                    && page.extraction_method == Some(ExtractionMethod::Ocr)
            })
            .count() as i64;
        let final_all_succeeded = final_pages
            .iter()
            .all(|page| page.status == DocumentPageStatus::Succeeded);
        let status = if new_failed > 0 {
            if new_succeeded > 0 {
                DocumentStatus::PartiallyParsed
            } else {
                DocumentStatus::Failed
            }
        } else if final_all_succeeded {
            DocumentStatus::Parsed
        } else {
            DocumentStatus::PartiallyParsed
        };
        let error_message = match status {
            DocumentStatus::Parsed => None,
            DocumentStatus::PartiallyParsed => Some(if new_failed > 0 {
                "部分页面 OCR 识别失败".to_owned()
            } else {
                "部分页面尚未成功解析".to_owned()
            }),
            DocumentStatus::Failed => Some(
                if final_pages
                    .iter()
                    .any(|page| page.status == DocumentPageStatus::Succeeded)
                {
                    "OCR 识别失败，已保留上次成功页面".to_owned()
                } else {
                    "OCR 识别失败".to_owned()
                },
            ),
            _ => None,
        };
        let result = document_job_result(
            &document_id,
            attempted,
            new_succeeded,
            new_failed,
            new_ocr_pages,
            &warnings,
        );
        match self
            .repository
            .commit_document_pages(
                &fence,
                &document_id,
                &final_pages,
                &chunks,
                status,
                error_message.as_deref(),
                page_count,
                parsed_page_count,
                ocr_page_count,
                now_ms(),
            )
            .await
        {
            Ok(Some(_)) => {
                self.log_warnings(ctx, &warnings).await;
                let _ = ctx
                    .log(JobLogLevel::Info, "OCR 完成", Some(result.clone()))
                    .await;
                if new_failed > 0 && new_succeeded == 0 {
                    if retryable_any {
                        Err(JobFailure::retryable("ocr_failed", "OCR 识别失败"))
                    } else {
                        Err(JobFailure::permanent("ocr_failed", "OCR 识别失败"))
                    }
                } else if status == DocumentStatus::Parsed {
                    Ok(JobOutcome::succeeded(Some(result)))
                } else {
                    Ok(JobOutcome::partial(Some(result)))
                }
            }
            Ok(None) => {
                let _ = self
                    .repository
                    .mark_document_cancelled(&fence, &document_id, now_ms())
                    .await;
                Ok(JobOutcome::cancelled())
            }
            Err(_) => {
                let _ = self
                    .repository
                    .mark_document_failed(&fence, &document_id, "保存 OCR 结果失败", now_ms())
                    .await;
                Err(JobFailure::retryable("commit_failed", "保存 OCR 结果失败"))
            }
        }
    }

    async fn delete_page_images(&self, paths: &[String]) {
        for path in paths {
            let _ = self.files.delete_page_image(path).await;
        }
    }

    async fn log_warnings(&self, ctx: &JobContext, warnings: &[String]) {
        for warning in warnings.iter().take(50) {
            let _ = ctx
                .log(JobLogLevel::Warning, &redact_absolute_paths(warning), None)
                .await;
        }
        if warnings.len() > 50 {
            let _ = ctx
                .log(
                    JobLogLevel::Warning,
                    &format!("其余 {} 条警告已省略", warnings.len() - 50),
                    None,
                )
                .await;
        }
    }
}

fn create_workspace() -> Result<PathBuf, JobFailure> {
    let workspace =
        std::env::temp_dir().join(format!("aqb-next-parse-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&workspace)
        .map_err(|_| JobFailure::retryable("workspace_failed", "无法创建解析临时目录"))?;
    Ok(workspace)
}

fn job_document_id(job: &Job) -> Result<String, JobFailure> {
    job.payload
        .get("document_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| JobFailure::permanent("invalid_payload", "任务缺少资料标识"))
}

fn parse_job_config(document: &Document) -> Result<ParseConfig, String> {
    match document.parse_config.as_ref() {
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| "解析配置无效".to_owned()),
        None => Ok(ParseConfig::default()),
    }
}

fn storage_failure(_error: RepositoryError) -> JobFailure {
    JobFailure::retryable("storage_error", "存储访问失败，请稍后重试")
}

fn with_preservation(message: &str, preserve: bool) -> String {
    if preserve {
        format!("{message}；已保留上次成功页面")
    } else {
        message.to_owned()
    }
}

fn safe_page_file_name(name: &str) -> Option<&str> {
    if name.trim().is_empty() {
        return None;
    }
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Some(name),
        _ => None,
    }
}

fn page_from_parsed(
    document_id: &str,
    page: &ParsedPage,
    image_relative_path: Option<String>,
    now: i64,
) -> DocumentPage {
    DocumentPage {
        id: Uuid::new_v4().to_string(),
        document_id: document_id.to_owned(),
        page_no: page.page_no,
        status: page.status,
        extraction_method: page.extraction_method,
        content_text: page.text.clone(),
        ocr_confidence: normalize_confidence(page.ocr_confidence),
        image_relative_path,
        width: page.width,
        height: page.height,
        char_count: page.char_count,
        error_message: page.error_message.clone(),
        created_at: now,
        updated_at: now,
    }
}

fn normalize_confidence(value: Option<f64>) -> Option<f64> {
    value.map(|confidence| (confidence / 100.0).clamp(0.0, 1.0))
}

fn document_job_result(
    document_id: &str,
    pages_total: i64,
    succeeded: i64,
    failed: i64,
    ocr_pages: i64,
    warnings: &[String],
) -> Value {
    json!({
        "document_id": document_id,
        "pages_total": pages_total,
        "succeeded": succeeded,
        "failed": failed,
        "ocr_pages": ocr_pages,
        "warnings": warnings,
    })
}

pub fn build_page_chunks(pages: &[DocumentPage], max_chars: usize) -> Vec<DocumentChunkWrite> {
    let max_chars = max_chars.max(1);
    let mut chunks = Vec::new();
    for page in pages {
        if page.status != DocumentPageStatus::Succeeded {
            continue;
        }
        let Some(text) = page.content_text.as_deref() else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let characters: Vec<char> = text.chars().collect();
        let mut start = 0;
        while start < characters.len() {
            let end = (start + max_chars).min(characters.len());
            let content: String = characters[start..end].iter().collect();
            chunks.push(DocumentChunkWrite {
                chunk_index: chunks.len() as i64,
                page_numbers: vec![page.page_no],
                content_text: content.clone(),
                char_start: start as i64,
                char_end: end as i64,
                content_hash: hex::encode(Sha256::digest(content.as_bytes())),
            });
            start = end;
        }
    }
    chunks
}

fn upload_extension(filename: &str) -> Option<String> {
    Path::new(filename)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
}

fn is_supported_extension(extension: &str) -> bool {
    matches!(
        extension,
        "pdf" | "docx" | "pptx" | "xlsx" | "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff"
    )
}

fn is_image_extension(extension: &str) -> bool {
    matches!(
        extension,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff"
    )
}

fn upload_size_message(is_image: bool, max_bytes: u64) -> String {
    let limit = if is_image {
        "图片大小上限"
    } else {
        "文件大小上限"
    };
    format!("{limit}（{} MiB）", max_bytes / (1024 * 1024))
}

fn normalize_ocr_languages(raw: Option<&str>) -> Result<Option<String>, DocumentError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DocumentError::Validation("OCR 语言不能为空".to_owned()));
    }
    if trimmed.chars().count() > MAX_OCR_LANGUAGE_LENGTH {
        return Err(DocumentError::Validation("OCR 语言配置过长".to_owned()));
    }
    let parts: Vec<&str> = trimmed.split('+').collect();
    if parts.len() > MAX_OCR_LANGUAGE_TOKENS {
        return Err(DocumentError::Validation("OCR 语言数量超过上限".to_owned()));
    }
    for part in &parts {
        if part.is_empty()
            || part.len() > 64
            || !part.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '_' || character == '-'
            })
        {
            return Err(DocumentError::Validation("OCR 语言格式无效".to_owned()));
        }
    }
    Ok(Some(parts.join("+")))
}

fn image_mime_type(relative_path: &str) -> &'static str {
    match upload_extension(relative_path).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tif") | Some("tiff") => "image/tiff",
        _ => "application/octet-stream",
    }
}
