use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::document::{OcrResult, ParseError};
use aqb_common::redact_absolute_paths;

use crate::runner::{CommandError, CommandErrorKind, CommandOutput, CommandRunner};

/// Run Tesseract against an existing image and parse its TSV output.
pub(crate) async fn run_ocr(
    runner: &Arc<dyn CommandRunner>,
    tesseract_program: &str,
    image_path: &Path,
    languages: &str,
    timeout: Duration,
    cancel: Arc<AtomicBool>,
) -> Result<OcrResult, ParseError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }

    let args = vec![
        image_path.to_string_lossy().into_owned(),
        "stdout".to_owned(),
        "-l".to_owned(),
        languages.to_owned(),
        "tsv".to_owned(),
    ];
    let output = runner
        .run(tesseract_program, &args, timeout, cancel.clone())
        .await
        .map_err(|error| ocr_command_error(error, image_path))?;

    if cancel.load(Ordering::SeqCst) {
        return Err(ParseError::retryable("文档解析已取消"));
    }
    if !output.success {
        return Err(ParseError::permanent(sanitize_ocr_text(
            &format!("OCR 识别失败: {}", failure_detail(&output)),
            image_path,
        )));
    }
    Ok(parse_tsv(&output.stdout))
}

fn ocr_command_error(error: CommandError, image_path: &Path) -> ParseError {
    match error.kind {
        CommandErrorKind::NotFound => {
            ParseError::permanent("未找到 Tesseract OCR 引擎，请先安装并配置 Tesseract")
        }
        CommandErrorKind::Cancelled => ParseError::retryable("文档解析已取消"),
        CommandErrorKind::Timeout => ParseError::retryable("OCR 识别超时，请稍后重试"),
        CommandErrorKind::Io => ParseError::retryable(sanitize_ocr_text(
            &format!("OCR 识别失败: {}", error.message),
            image_path,
        )),
    }
}

fn failure_detail(output: &CommandOutput) -> String {
    let stderr = output.stderr.trim();
    if stderr.is_empty() {
        let stdout = output.stdout.trim();
        if stdout.is_empty() {
            "OCR 引擎返回失败状态".to_owned()
        } else {
            truncate(stdout, 300)
        }
    } else {
        truncate(stderr, 300)
    }
}

fn parse_tsv(stdout: &str) -> OcrResult {
    let mut lines: Vec<Vec<String>> = Vec::new();
    let mut current_key: Option<(String, String, String, String)> = None;
    let mut confidence_sum = 0.0_f64;
    let mut confidence_count = 0_u64;

    for row in stdout.lines() {
        let mut columns = row.splitn(12, '\t');
        let level = columns.next().unwrap_or_default();
        if level == "level" {
            continue;
        }
        let page = columns.next().unwrap_or_default().to_owned();
        let block = columns.next().unwrap_or_default().to_owned();
        let paragraph = columns.next().unwrap_or_default().to_owned();
        let line = columns.next().unwrap_or_default().to_owned();
        let _word = columns.next();
        let _left = columns.next();
        let _top = columns.next();
        let _width = columns.next();
        let _height = columns.next();
        let confidence = columns.next().unwrap_or_default();
        let text = columns.next().unwrap_or_default();
        if level != "5" || text.trim().is_empty() {
            continue;
        }

        let key = (page, block, paragraph, line);
        if current_key.as_ref() != Some(&key) {
            lines.push(Vec::new());
            current_key = Some(key);
        }
        if let Some(last) = lines.last_mut() {
            last.push(text.trim().to_owned());
        }
        if let Ok(value) = confidence.trim().parse::<f64>() {
            if value >= 0.0 {
                confidence_sum += value;
                confidence_count += 1;
            }
        }
    }

    let text = lines
        .into_iter()
        .map(|words| words.join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    let ocr_confidence = if confidence_count == 0 {
        None
    } else {
        Some(((confidence_sum / confidence_count as f64) * 100.0).round() / 100.0)
    };
    OcrResult {
        text,
        ocr_confidence,
    }
}

pub(crate) fn sanitize_ocr_text(message: &str, image_path: &Path) -> String {
    let mut sanitized = message.to_owned();
    let path = image_path.to_string_lossy();
    if !path.is_empty() {
        sanitized = sanitized.replace(path.as_ref(), "<图片路径>");
    }
    if let Some(parent) = image_path.parent() {
        let parent = parent.to_string_lossy();
        if !parent.is_empty() {
            sanitized = sanitized.replace(parent.as_ref(), "<临时目录>");
        }
    }
    sanitized = redact_absolute_paths(&sanitized);
    truncate(&sanitized, 500)
}

fn truncate(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[cfg(test)]
mod tests {
    use super::parse_tsv;

    #[test]
    fn parses_words_into_lines_and_averages_confidence() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   5\t1\t1\t1\t1\t1\t0\t0\t1\t1\t80\tHello\n\
                   5\t1\t1\t1\t1\t2\t0\t0\t1\t1\t100\tworld\n\
                   5\t1\t1\t1\t2\t1\t0\t0\t1\t1\t90\tagain\n";
        let result = parse_tsv(tsv);
        assert_eq!(result.text, "Hello world\nagain");
        assert_eq!(result.ocr_confidence, Some(90.0));
    }
}
