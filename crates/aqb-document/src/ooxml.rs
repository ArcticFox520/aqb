use std::io::{Cursor, Read};

use aqb_application::document::{DocumentLimits, ParseError, ParsedPage};
use aqb_domain::{DocumentPageStatus, ExtractionMethod};
use quick_xml::events::BytesText;
use zip::ZipArchive;

const MAX_ENTRY_BYTES: u64 = 100 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 200 * 1024 * 1024;

pub(crate) struct OoxmlPackage<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    remaining: u64,
}

impl<'a> OoxmlPackage<'a> {
    pub(crate) fn open(bytes: &'a [u8], required: &str) -> Result<Self, ParseError> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| ParseError::permanent("Office 文档不是有效的压缩包"))?;
        let mut total = 0_u64;
        let mut found_required = false;
        for index in 0..archive.len() {
            let file = archive
                .by_index(index)
                .map_err(|_| ParseError::permanent("Office 文档压缩包结构损坏"))?;
            let size = file.size();
            if size > MAX_ENTRY_BYTES {
                return Err(ParseError::permanent(
                    "Office 文档单个内部文件解压后超过 100 MiB 上限",
                ));
            }
            total = total.saturating_add(size);
            if total > MAX_TOTAL_BYTES {
                return Err(ParseError::permanent(
                    "Office 文档解压后总大小超过 200 MiB 上限",
                ));
            }
            let name = file
                .name()
                .map_err(|_| ParseError::permanent("Office 文档压缩包结构损坏"))?;
            if name == required {
                found_required = true;
            }
        }
        if !found_required {
            return Err(ParseError::permanent("Office 文档缺少必需的内部结构"));
        }
        Ok(Self {
            archive,
            remaining: MAX_TOTAL_BYTES,
        })
    }

    pub(crate) fn read_xml(&mut self, name: &str) -> Result<Option<String>, ParseError> {
        let mut file = match self.archive.by_name(name) {
            Ok(file) => file,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(_) => return Err(ParseError::permanent("Office 文档内部结构损坏")),
        };
        let limit = MAX_ENTRY_BYTES.min(self.remaining).saturating_add(1);
        let mut bytes = Vec::new();
        file.by_ref()
            .take(limit)
            .read_to_end(&mut bytes)
            .map_err(|_| ParseError::permanent("Office 文档内部文件无法读取"))?;
        if bytes.len() as u64 > MAX_ENTRY_BYTES || bytes.len() as u64 > self.remaining {
            return Err(ParseError::permanent(
                "Office 文档内部文件解压后超过大小上限",
            ));
        }
        self.remaining -= bytes.len() as u64;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| ParseError::permanent("Office 文档内部 XML 不是有效的 UTF-8"))
    }
}

pub(crate) fn xml_error() -> ParseError {
    ParseError::permanent("Office 文档 XML 结构损坏")
}

pub(crate) fn unescape_text(text: &BytesText<'_>) -> Result<String, ParseError> {
    let content = text.xml10_content();
    quick_xml::escape::unescape(content.as_ref())
        .map(|value| value.into_owned())
        .map_err(|_| xml_error())
}

pub(crate) fn check_page_count(pages: usize, limits: &DocumentLimits) -> Result<(), ParseError> {
    if pages > limits.max_pages {
        return Err(ParseError::permanent(format!(
            "文档页数 {pages} 超过上限 {}",
            limits.max_pages
        )));
    }
    Ok(())
}

pub(crate) fn office_page(page_no: i64, text: String, limits: &DocumentLimits) -> ParsedPage {
    let char_count = text.chars().count();
    if char_count > limits.max_page_text_chars {
        return failed_office_page(
            page_no,
            format!("单页文本超过上限 {} 个字符", limits.max_page_text_chars),
        );
    }
    ParsedPage {
        page_no,
        status: DocumentPageStatus::Succeeded,
        extraction_method: Some(ExtractionMethod::Text),
        text: (!text.is_empty()).then_some(text),
        ocr_confidence: None,
        image_file: None,
        width: None,
        height: None,
        char_count: char_count as i64,
        error_message: None,
        warning: None,
    }
}

pub(crate) fn failed_office_page(page_no: i64, message: impl Into<String>) -> ParsedPage {
    ParsedPage {
        page_no,
        status: DocumentPageStatus::Failed,
        extraction_method: None,
        text: None,
        ocr_confidence: None,
        image_file: None,
        width: None,
        height: None,
        char_count: 0,
        error_message: Some(message.into()),
        warning: None,
    }
}
