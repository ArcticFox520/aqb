use std::io::Cursor;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::content::ValidationError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentStatus {
    Uploaded,
    Queued,
    Parsing,
    Parsed,
    PartiallyParsed,
    Failed,
    Cancelled,
}

impl DocumentStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Uploaded => "uploaded",
            Self::Queued => "queued",
            Self::Parsing => "parsing",
            Self::Parsed => "parsed",
            Self::PartiallyParsed => "partially_parsed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "uploaded" => Some(Self::Uploaded),
            "queued" => Some(Self::Queued),
            "parsing" => Some(Self::Parsing),
            "parsed" => Some(Self::Parsed),
            "partially_parsed" => Some(Self::PartiallyParsed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentPageStatus {
    Pending,
    Succeeded,
    Failed,
    Skipped,
}

impl DocumentPageStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "skipped" => Some(Self::Skipped),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionMethod {
    Text,
    Ocr,
}

impl ExtractionMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Ocr => "ocr",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "ocr" => Some(Self::Ocr),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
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
    pub status: DocumentStatus,
    pub page_count: i64,
    pub parsed_page_count: i64,
    pub ocr_page_count: i64,
    pub parse_config: Option<Value>,
    pub error_message: Option<String>,
    pub latest_job_id: Option<String>,
    pub parse_started_at: Option<i64>,
    pub parse_finished_at: Option<i64>,
    pub chunk_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentPage {
    pub id: String,
    pub document_id: String,
    pub page_no: i64,
    pub status: DocumentPageStatus,
    pub extraction_method: Option<ExtractionMethod>,
    pub content_text: Option<String>,
    pub ocr_confidence: Option<f64>,
    pub image_relative_path: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub char_count: i64,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentChunk {
    pub id: String,
    pub document_id: String,
    pub chunk_index: i64,
    pub page_numbers: Vec<i64>,
    pub content_text: String,
    pub char_start: i64,
    pub char_end: i64,
    pub content_hash: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UploadKind {
    Pdf,
    Docx,
    Pptx,
    Xlsx,
    Png,
    Jpeg,
    Webp,
    Bmp,
    Tiff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadFormat {
    pub kind: UploadKind,
    pub extension: String,
    pub mime_type: &'static str,
    pub is_image: bool,
}

const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

pub fn validate_original_filename(raw: &str) -> Result<String, ValidationError> {
    let basename = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = basename
        .chars()
        .filter(|character| !character.is_control() && *character != '\0')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err(ValidationError::new("文件名不能为空"));
    }
    if trimmed.chars().count() > 255 {
        return Err(ValidationError::new("文件名不能超过 255 个字符"));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(ValidationError::new("文件名无效"));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_upload_format(
    filename: &str,
    bytes: &[u8],
) -> Result<UploadFormat, ValidationError> {
    let filename = validate_original_filename(filename)?;
    let extension = Path::new(&filename)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| ValidationError::new("文件缺少扩展名"))?;
    if bytes.is_empty() {
        return Err(ValidationError::new("文件内容为空"));
    }
    let (kind, mime_type, is_image) = match extension.as_str() {
        "pdf" => {
            if !bytes.starts_with(b"%PDF-") {
                return Err(ValidationError::new("文件内容与 .pdf 扩展名不匹配"));
            }
            (UploadKind::Pdf, "application/pdf", false)
        }
        "docx" => {
            require_ooxml(bytes, "word/document.xml")?;
            (
                UploadKind::Docx,
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                false,
            )
        }
        "pptx" => {
            require_ooxml(bytes, "ppt/presentation.xml")?;
            (
                UploadKind::Pptx,
                "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                false,
            )
        }
        "xlsx" => {
            require_ooxml(bytes, "xl/workbook.xml")?;
            (
                UploadKind::Xlsx,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                false,
            )
        }
        "png" => {
            if !bytes.starts_with(PNG_MAGIC) {
                return Err(ValidationError::new("文件内容与 .png 扩展名不匹配"));
            }
            (UploadKind::Png, "image/png", true)
        }
        "jpg" | "jpeg" => {
            if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
                return Err(ValidationError::new("文件内容与 JPEG 扩展名不匹配"));
            }
            (UploadKind::Jpeg, "image/jpeg", true)
        }
        "webp" => {
            if !is_webp(bytes) {
                return Err(ValidationError::new("文件内容与 .webp 扩展名不匹配"));
            }
            (UploadKind::Webp, "image/webp", true)
        }
        "bmp" => {
            if !bytes.starts_with(b"BM") {
                return Err(ValidationError::new("文件内容与 .bmp 扩展名不匹配"));
            }
            (UploadKind::Bmp, "image/bmp", true)
        }
        "tiff" => {
            if !(bytes.starts_with(&[b'I', b'I', 0x2a, 0x00])
                || bytes.starts_with(&[b'M', b'M', 0x00, 0x2a]))
            {
                return Err(ValidationError::new("文件内容与 .tiff 扩展名不匹配"));
            }
            (UploadKind::Tiff, "image/tiff", true)
        }
        _ => return Err(ValidationError::new("不支持的文件类型")),
    };
    Ok(UploadFormat {
        kind,
        extension,
        mime_type,
        is_image,
    })
}

fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn require_ooxml(bytes: &[u8], required_entry: &str) -> Result<(), ValidationError> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err(ValidationError::new("文件内容不是有效的 Office 文档"));
    }
    let archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| ValidationError::new("文件内容不是有效的 Office 文档"))?;
    if archive
        .file_names()
        .any(|name| matches!(name, Ok(name) if name.as_ref() == required_entry))
    {
        Ok(())
    } else {
        Err(ValidationError::new("Office 文档缺少必需的内部结构"))
    }
}
