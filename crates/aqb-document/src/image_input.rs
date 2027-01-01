use std::sync::atomic::Ordering;
use std::sync::Arc;

use aqb_application::document::{
    DocumentLimits, ParseError, ParseRequest, ParsedDocument, ParsedPage,
};
use aqb_domain::{DocumentPageStatus, ExtractionMethod};
use image::imageops::FilterType;

use crate::ocr::{run_ocr, sanitize_ocr_text};
use crate::runner::CommandRunner;
use crate::{resolve_languages, DocumentEngineOptions};

const NORMALIZED_FILE_NAME: &str = "page-1.png";

pub(crate) async fn parse_image(
    runner: &Arc<dyn CommandRunner>,
    options: &DocumentEngineOptions,
    limits: &DocumentLimits,
    request: ParseRequest,
) -> Result<ParsedDocument, ParseError> {
    if request.cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }
    let metadata = tokio::fs::metadata(&request.source_path)
        .await
        .map_err(|_| ParseError::permanent("图片文件不存在或无法读取"))?;
    if metadata.len() > limits.max_image_bytes {
        return Err(ParseError::permanent(format!(
            "图片文件超过大小上限（{} MiB）",
            limits.max_image_bytes / (1024 * 1024)
        )));
    }

    let source = request.source_path.clone();
    let workspace = request.workspace_dir.clone();
    let max_side = limits.max_image_side;
    let max_pixels = limits.max_image_pixels;
    let normalized_path = workspace.join(NORMALIZED_FILE_NAME);
    let normalized_for_task = normalized_path.clone();
    let (width, height) = tokio::task::spawn_blocking(move || {
        normalize_image(
            &source,
            &workspace,
            &normalized_for_task,
            max_side,
            max_pixels,
        )
    })
    .await
    .map_err(|_| ParseError::permanent("图片处理任务异常中止"))??;

    if request.cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }

    let timeout = std::time::Duration::from_secs(limits.command_timeout_seconds.max(1));
    let language = resolve_languages(&request.config, options, limits);
    let image_file = Some(NORMALIZED_FILE_NAME.to_owned());
    let width = Some(width as i32);
    let height = Some(height as i32);
    match run_ocr(
        runner,
        &options.tesseract_cmd,
        &normalized_path,
        &language,
        timeout,
        request.cancel.clone(),
    )
    .await
    {
        Ok(result) if !result.text.trim().is_empty() => {
            let char_count = result.text.chars().count() as i64;
            Ok(ParsedDocument {
                pages: vec![ParsedPage {
                    page_no: 1,
                    status: DocumentPageStatus::Succeeded,
                    extraction_method: Some(ExtractionMethod::Ocr),
                    text: Some(result.text),
                    ocr_confidence: result.ocr_confidence,
                    image_file,
                    width,
                    height,
                    char_count,
                    error_message: None,
                    warning: None,
                }],
            })
        }
        Ok(_) => Ok(failed_page(
            image_file,
            width,
            height,
            "OCR 未识别出文本".to_owned(),
        )),
        Err(error) => {
            if request.cancel.load(Ordering::SeqCst) {
                return Err(ParseError::retryable("文档解析已取消"));
            }
            let message = sanitize_ocr_text(&error.message, &normalized_path);
            Ok(failed_page(image_file, width, height, message))
        }
    }
}

fn failed_page(
    image_file: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    error_message: String,
) -> ParsedDocument {
    ParsedDocument {
        pages: vec![ParsedPage {
            page_no: 1,
            status: DocumentPageStatus::Failed,
            extraction_method: None,
            text: None,
            ocr_confidence: None,
            image_file,
            width,
            height,
            char_count: 0,
            error_message: Some(error_message),
            warning: None,
        }],
    }
}

fn normalize_image(
    source: &std::path::Path,
    workspace: &std::path::Path,
    destination: &std::path::Path,
    max_side: u32,
    max_pixels: u64,
) -> Result<(u32, u32), ParseError> {
    let reader = image::ImageReader::open(source)
        .map_err(|_| ParseError::permanent("图片文件不存在或无法读取"))?
        .with_guessed_format()
        .map_err(|_| ParseError::permanent("图片格式无法识别"))?;
    let (source_width, source_height) = reader
        .into_dimensions()
        .map_err(|_| ParseError::permanent("图片文件无法解码或格式不受支持"))?;
    let pixels = u64::from(source_width) * u64::from(source_height);
    if pixels > max_pixels {
        return Err(ParseError::permanent(format!(
            "图片像素数量超过上限（{} 像素）",
            max_pixels
        )));
    }

    let decoded =
        image::open(source).map_err(|_| ParseError::permanent("图片文件无法解码或格式不受支持"))?;
    let (width, height) = (source_width, source_height);
    let longest = width.max(height);
    let (target_width, target_height) = if longest > max_side {
        let ratio = f64::from(max_side) / f64::from(longest);
        (
            ((f64::from(width) * ratio).round() as u32).max(1),
            ((f64::from(height) * ratio).round() as u32).max(1),
        )
    } else {
        (width, height)
    };
    let resized = if (target_width, target_height) != (width, height) {
        image::DynamicImage::ImageRgba8(image::imageops::resize(
            &decoded,
            target_width,
            target_height,
            FilterType::Triangle,
        ))
    } else {
        decoded
    };
    let resized = resized.to_rgb8();

    std::fs::create_dir_all(workspace)
        .map_err(|_| ParseError::retryable("无法创建临时工作目录"))?;
    resized
        .save(destination)
        .map_err(|_| ParseError::retryable("无法写入规范化页面图片"))?;
    Ok((target_width, target_height))
}
