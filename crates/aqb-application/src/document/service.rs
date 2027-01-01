use std::path::Path;
use std::sync::Arc;

use aqb_common::now_ms;
use aqb_domain::content::normalize_optional_text;
use aqb_domain::document::{validate_original_filename, validate_upload_format};
use aqb_domain::{Document, DocumentPage, DocumentPageStatus, JobKind, NewJob};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::content::Page;
use crate::repositories::JobRepository;

use super::dto::{
    CreateDocument, DocumentCapabilitiesView, DocumentChunkWrite, DocumentFilter, DocumentJobView,
    DocumentOcrRequest, DocumentPageDetail, DocumentPageView, DocumentParseRequest, DocumentView,
    NewDocument,
};
use super::error::DocumentError;
use super::parser::{DocumentFileStore, DocumentLimits, DocumentParser, ParseConfig};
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
        }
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
        let parse_config = serde_json::to_value(ParseConfig::default())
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
        let languages = normalize_ocr_languages(request.ocr_languages.as_deref())?;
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
        let languages = normalize_ocr_languages(request.ocr_languages.as_deref())?;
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
