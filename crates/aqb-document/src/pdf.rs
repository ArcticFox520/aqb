use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::document::{
    DocumentLimits, ParseError, ParseRequest, ParsedDocument, ParsedPage,
};
use aqb_common::redact_absolute_paths;
use aqb_domain::{DocumentPageStatus, ExtractionMethod};

use crate::ocr::{run_ocr, sanitize_ocr_text};
use crate::runner::{CommandError, CommandErrorKind, CommandOutput, CommandRunner};
use crate::{resolve_languages, DocumentEngineOptions};

pub(crate) async fn parse_pdf(
    runner: &Arc<dyn CommandRunner>,
    options: &DocumentEngineOptions,
    limits: &DocumentLimits,
    request: ParseRequest,
) -> Result<ParsedDocument, ParseError> {
    if request.cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }

    let timeout = Duration::from_secs(limits.command_timeout_seconds.max(1));
    let source = request.source_path.clone();
    let workspace = request.workspace_dir.clone();

    let info_args = vec![source.to_string_lossy().into_owned()];
    let info = run_poppler(
        runner,
        options,
        "pdfinfo",
        &info_args,
        timeout,
        request.cancel.clone(),
    )
    .await?;
    if !info.success {
        return Err(ParseError::permanent(pdf_failure_message(
            "PDF 文件无法读取或已损坏",
            &info,
            &source,
            &workspace,
        )));
    }
    let pages_count = parse_pdf_pages(&info.stdout)
        .ok_or_else(|| ParseError::permanent("PDF 文件缺少有效页数信息，可能已损坏"))?;
    if parse_pdf_encrypted(&info.stdout) {
        return Err(ParseError::permanent("PDF 已加密，无法解析"));
    }
    if pages_count == 0 {
        return Err(ParseError::permanent("PDF 没有可解析的页面"));
    }
    if pages_count > i64::try_from(limits.max_pages).unwrap_or(i64::MAX) {
        return Err(ParseError::permanent(format!(
            "PDF 页数 {pages_count} 超过上限 {}",
            limits.max_pages
        )));
    }

    check_cancelled(&request.cancel)?;
    let text_args = vec![
        "-layout".to_owned(),
        source.to_string_lossy().into_owned(),
        "-".to_owned(),
    ];
    let text_output = run_poppler(
        runner,
        options,
        "pdftotext",
        &text_args,
        timeout,
        request.cancel.clone(),
    )
    .await?;
    if !text_output.success {
        return Err(ParseError::permanent(pdf_failure_message(
            "PDF 文本提取失败",
            &text_output,
            &source,
            &workspace,
        )));
    }

    let raw_pages = split_pdf_text(&text_output.stdout, pages_count);
    let mut page_texts = Vec::with_capacity(raw_pages.len());
    for raw in raw_pages {
        let text = raw.trim().to_owned();
        if text.chars().count() > limits.max_page_text_chars {
            return Err(ParseError::permanent(format!(
                "单页文本超过上限 {} 个字符",
                limits.max_page_text_chars
            )));
        }
        page_texts.push(text);
    }

    check_cancelled(&request.cancel)?;
    let images = render_pdf_images(
        runner,
        options,
        limits,
        &source,
        &workspace,
        pages_count,
        timeout,
        request.cancel.clone(),
    )
    .await;

    let language = resolve_languages(&request.config, options, limits);
    let mut pages = Vec::with_capacity(pages_count as usize);
    for index in 0..pages_count as usize {
        check_cancelled(&request.cancel)?;
        let page_no = index as i64 + 1;
        let text = page_texts.get(index).cloned().unwrap_or_default();
        let image = images.get(index).cloned().flatten();
        let text_chars = non_whitespace_count(&text);
        let needs_ocr = request.config.force_ocr || text_chars < limits.text_threshold_chars;
        let mut warning: Option<String> = None;

        let (status, method, final_text, confidence, error_message) = if needs_ocr {
            if let Some(image) = image.as_ref() {
                match run_ocr(
                    runner,
                    &options.tesseract_cmd,
                    &image.path,
                    &language,
                    timeout,
                    request.cancel.clone(),
                )
                .await
                {
                    Ok(result) => {
                        if result.text.trim().is_empty() {
                            if text.is_empty() {
                                (
                                    DocumentPageStatus::Failed,
                                    None,
                                    None,
                                    None,
                                    Some("OCR 未识别出文本".to_owned()),
                                )
                            } else {
                                warning = Some("OCR 未识别出文本，已保留 PDF 提取文本".to_owned());
                                (
                                    DocumentPageStatus::Succeeded,
                                    Some(ExtractionMethod::Text),
                                    Some(text.clone()),
                                    None,
                                    None,
                                )
                            }
                        } else {
                            (
                                DocumentPageStatus::Succeeded,
                                Some(ExtractionMethod::Ocr),
                                Some(result.text),
                                result.ocr_confidence,
                                None,
                            )
                        }
                    }
                    Err(error) => {
                        check_cancelled(&request.cancel)?;
                        let message = sanitize_ocr_text(&error.message, &image.path);
                        if text.is_empty() {
                            (DocumentPageStatus::Failed, None, None, None, Some(message))
                        } else {
                            warning = Some(format!("OCR 识别失败，已保留 PDF 提取文本: {message}"));
                            (
                                DocumentPageStatus::Succeeded,
                                Some(ExtractionMethod::Text),
                                Some(text.clone()),
                                None,
                                None,
                            )
                        }
                    }
                }
            } else {
                if text.is_empty() {
                    (
                        DocumentPageStatus::Failed,
                        None,
                        None,
                        None,
                        Some("页面图像不可用，无法执行 OCR".to_owned()),
                    )
                } else {
                    warning = Some("页面图像不可用，已保留 PDF 提取文本".to_owned());
                    (
                        DocumentPageStatus::Succeeded,
                        Some(ExtractionMethod::Text),
                        Some(text.clone()),
                        None,
                        None,
                    )
                }
            }
        } else {
            if image.is_none() {
                warning = Some("页面图像渲染失败，已保留 PDF 提取文本".to_owned());
            }
            (
                DocumentPageStatus::Succeeded,
                Some(ExtractionMethod::Text),
                Some(text.clone()),
                None,
                None,
            )
        };

        let char_count = final_text
            .as_ref()
            .map(|value| value.chars().count() as i64)
            .unwrap_or(0);
        pages.push(ParsedPage {
            page_no,
            status,
            extraction_method: method,
            text: final_text,
            ocr_confidence: confidence,
            image_file: image.as_ref().map(|image| image.file_name.clone()),
            width: image.as_ref().and_then(|image| image.width),
            height: image.as_ref().and_then(|image| image.height),
            char_count,
            error_message,
            warning,
        });
    }

    Ok(ParsedDocument { pages })
}

#[derive(Debug, Clone)]
struct PageImage {
    path: PathBuf,
    file_name: String,
    width: Option<i32>,
    height: Option<i32>,
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), ParseError> {
    if cancel.load(Ordering::SeqCst) {
        Err(ParseError::retryable("文档解析已取消"))
    } else {
        Ok(())
    }
}

async fn run_poppler(
    runner: &Arc<dyn CommandRunner>,
    options: &DocumentEngineOptions,
    program: &str,
    args: &[String],
    timeout: Duration,
    cancel: Arc<AtomicBool>,
) -> Result<CommandOutput, ParseError> {
    let program_path = options
        .poppler_dir
        .as_ref()
        .map(|dir| dir.join(program).to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_owned());
    runner
        .run(&program_path, args, timeout, cancel)
        .await
        .map_err(|error| poppler_command_error(program, error))
}

fn poppler_command_error(program: &str, error: CommandError) -> ParseError {
    match error.kind {
        CommandErrorKind::NotFound => ParseError::permanent(format!(
            "未找到 Poppler PDF 引擎（{program}），请先安装 Poppler"
        )),
        CommandErrorKind::Cancelled => ParseError::retryable("文档解析已取消"),
        CommandErrorKind::Timeout => ParseError::retryable("PDF 解析命令执行超时"),
        CommandErrorKind::Io => ParseError::retryable(format!("PDF 解析命令执行失败（{program}）")),
    }
}

#[allow(clippy::too_many_arguments)]
async fn render_pdf_images(
    runner: &Arc<dyn CommandRunner>,
    options: &DocumentEngineOptions,
    limits: &DocumentLimits,
    source: &Path,
    workspace: &Path,
    pages_count: i64,
    timeout: Duration,
    cancel: Arc<AtomicBool>,
) -> Vec<Option<PageImage>> {
    let mut images = vec![None; pages_count as usize];
    if check_cancelled(&cancel).is_err() {
        return images;
    }

    let prefix = workspace.join("page");
    let args = vec![
        "-png".to_owned(),
        "-r".to_owned(),
        limits.pdf_dpi.to_string(),
        "-scale-to".to_owned(),
        limits.max_image_side.to_string(),
        source.to_string_lossy().into_owned(),
        prefix.to_string_lossy().into_owned(),
    ];
    let output = match run_poppler(runner, options, "pdftoppm", &args, timeout, cancel).await {
        Ok(output) if output.success => output,
        _ => return images,
    };
    let _ = output;

    let files = rendered_page_files(workspace);
    for (index, slot) in images.iter_mut().enumerate() {
        let page_no = index as i64 + 1;
        if let Some(file_name) = files.get(&page_no) {
            let path = workspace.join(file_name);
            let dimensions = image::image_dimensions(&path).ok();
            *slot = Some(PageImage {
                path,
                file_name: file_name.clone(),
                width: dimensions.map(|(width, _)| width as i32),
                height: dimensions.map(|(_, height)| height as i32),
            });
        }
    }
    images
}

fn rendered_page_files(workspace: &Path) -> std::collections::BTreeMap<i64, String> {
    let mut files = std::collections::BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(workspace) else {
        return files;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = file_name.strip_suffix(".png") else {
            continue;
        };
        let Some(number) = stem.strip_prefix("page-") else {
            continue;
        };
        let Ok(page_no) = number.parse::<i64>() else {
            continue;
        };
        if page_no > 0 {
            files.entry(page_no).or_insert(file_name);
        }
    }
    files
}

fn failure_detail(output: &CommandOutput) -> String {
    let stderr = output.stderr.trim();
    if stderr.is_empty() {
        output.stdout.trim().chars().take(300).collect()
    } else {
        stderr.chars().take(300).collect()
    }
}

fn pdf_failure_message(
    prefix: &str,
    output: &CommandOutput,
    source: &Path,
    workspace: &Path,
) -> String {
    let mut message = if failure_detail(output).is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}: {}", failure_detail(output))
    };
    if let Some(source) = source.to_str() {
        message = message.replace(source, "<文件路径>");
    }
    if let Some(workspace) = workspace.to_str() {
        message = message.replace(workspace, "<临时目录>");
    }
    message = redact_absolute_paths(&message);
    message.chars().take(500).collect()
}

fn parse_pdf_pages(stdout: &str) -> Option<i64> {
    stdout.lines().find_map(|line| {
        let value = line.trim().strip_prefix("Pages:")?.trim();
        value.parse::<i64>().ok()
    })
}

fn parse_pdf_encrypted(stdout: &str) -> bool {
    stdout.lines().any(|line| {
        let value = line.trim().strip_prefix("Encrypted:").map(str::trim);
        matches!(value, Some("yes") | Some("Yes") | Some("YES"))
    })
}

fn split_pdf_text(stdout: &str, pages_count: i64) -> Vec<String> {
    let mut pages: Vec<String> = stdout.split('\u{000c}').map(str::to_owned).collect();
    if pages.len() < pages_count as usize {
        pages.resize(pages_count as usize, String::new());
    } else {
        pages.truncate(pages_count as usize);
    }
    pages
}

fn non_whitespace_count(text: &str) -> usize {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .count()
}
