//! Document parsing, OCR and indexing adapters.

mod docx;
mod image_input;
mod ocr;
mod ooxml;
mod pdf;
mod pptx;
pub mod runner;
mod xlsx;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use aqb_application::document::{
    DocumentCapabilities, DocumentLimits, DocumentParser, EngineStatus, OcrRequest, OcrResult,
    ParseConfig, ParseError, ParseRequest, ParsedDocument,
};
use async_trait::async_trait;
use runner::RealCommandRunner;

pub use runner::{CommandError, CommandErrorKind, CommandOutput, CommandRunner};

#[derive(Debug, Clone)]
pub struct DocumentEngineOptions {
    pub poppler_dir: Option<PathBuf>,
    pub tesseract_cmd: String,
    pub default_ocr_languages: String,
}

impl Default for DocumentEngineOptions {
    fn default() -> Self {
        Self {
            poppler_dir: None,
            tesseract_cmd: "tesseract".to_owned(),
            default_ocr_languages: "chi_sim+eng".to_owned(),
        }
    }
}

pub struct ExternalDocumentParser {
    runner: Arc<dyn CommandRunner>,
    options: DocumentEngineOptions,
    limits: DocumentLimits,
}

impl ExternalDocumentParser {
    pub fn new(engine: DocumentEngineOptions, limits: DocumentLimits) -> Self {
        Self::with_runner(Arc::new(RealCommandRunner::new()), engine, limits)
    }

    pub fn with_runner(
        runner: Arc<dyn CommandRunner>,
        engine: DocumentEngineOptions,
        limits: DocumentLimits,
    ) -> Self {
        Self {
            runner,
            options: engine,
            limits,
        }
    }

    fn poppler_program(&self, program: &str) -> String {
        self.options
            .poppler_dir
            .as_ref()
            .map(|dir| dir.join(program).to_string_lossy().into_owned())
            .unwrap_or_else(|| program.to_owned())
    }

    async fn poppler_capability(&self, timeout: Duration) -> EngineStatus {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut version = None;
        for program in ["pdfinfo", "pdftotext", "pdftoppm"] {
            let program_path = self.poppler_program(program);
            match self
                .runner
                .run(&program_path, &["-v".to_owned()], timeout, cancel.clone())
                .await
            {
                Ok(output) if output.success => {
                    if version.is_none() {
                        version = extract_version(&output);
                    }
                }
                Ok(_) => {
                    return EngineStatus {
                        available: false,
                        version,
                        message: Some(format!("Poppler 命令不可用（{program}）")),
                    };
                }
                Err(error) => {
                    let message = match error.kind {
                        CommandErrorKind::NotFound => {
                            "未检测到 Poppler PDF 引擎（pdfinfo/pdftotext/pdftoppm）".to_owned()
                        }
                        CommandErrorKind::Timeout => "Poppler PDF 引擎检测超时".to_owned(),
                        CommandErrorKind::Cancelled => "Poppler PDF 引擎检测已取消".to_owned(),
                        CommandErrorKind::Io => "Poppler PDF 引擎检测失败".to_owned(),
                    };
                    return EngineStatus {
                        available: false,
                        version,
                        message: Some(message),
                    };
                }
            }
        }
        EngineStatus {
            available: true,
            version,
            message: None,
        }
    }

    async fn tesseract_capability(&self, timeout: Duration) -> (EngineStatus, Vec<String>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let version = match self
            .runner
            .run(
                &self.options.tesseract_cmd,
                &["--version".to_owned()],
                timeout,
                cancel.clone(),
            )
            .await
        {
            Ok(output) if output.success => extract_version(&output),
            Ok(_) => {
                return (
                    EngineStatus {
                        available: false,
                        version: None,
                        message: Some("Tesseract OCR 引擎不可用".to_owned()),
                    },
                    Vec::new(),
                );
            }
            Err(error) => {
                let message = match error.kind {
                    CommandErrorKind::NotFound => "未检测到 Tesseract OCR 引擎".to_owned(),
                    CommandErrorKind::Timeout => "Tesseract OCR 引擎检测超时".to_owned(),
                    CommandErrorKind::Cancelled => "Tesseract OCR 引擎检测已取消".to_owned(),
                    CommandErrorKind::Io => "Tesseract OCR 引擎检测失败".to_owned(),
                };
                return (
                    EngineStatus {
                        available: false,
                        version: None,
                        message: Some(message),
                    },
                    Vec::new(),
                );
            }
        };

        let (languages, list_failed) = match self
            .runner
            .run(
                &self.options.tesseract_cmd,
                &["--list-langs".to_owned()],
                timeout,
                cancel,
            )
            .await
        {
            Ok(output) if output.success => (parse_languages(&output.stdout), false),
            _ => (Vec::new(), true),
        };
        let message = if languages.is_empty() {
            Some(if list_failed {
                "未检测到可用的 Tesseract OCR 语言包".to_owned()
            } else {
                "Tesseract OCR 未返回可用语言".to_owned()
            })
        } else {
            None
        };
        (
            EngineStatus {
                available: true,
                version,
                message,
            },
            languages,
        )
    }
}

#[async_trait]
impl DocumentParser for ExternalDocumentParser {
    async fn parse(&self, request: ParseRequest) -> Result<ParsedDocument, ParseError> {
        if request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(ParseError::retryable("文档解析已取消"));
        }
        let extension = Path::new(&request.original_filename)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match extension.as_str() {
            "pdf" => pdf::parse_pdf(&self.runner, &self.options, &self.limits, request).await,
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => {
                image_input::parse_image(&self.runner, &self.options, &self.limits, request).await
            }
            "docx" | "pptx" | "xlsx" => {
                let bytes = tokio::fs::read(&request.source_path)
                    .await
                    .map_err(|_| ParseError::permanent("Office 文档不存在或无法读取"))?;
                match extension.as_str() {
                    "docx" => docx::parse_docx(&bytes, &self.limits, &request.cancel).await,
                    "pptx" => pptx::parse_pptx(&bytes, &self.limits, &request.cancel).await,
                    "xlsx" => xlsx::parse_xlsx(&bytes, &self.limits, &request.cancel).await,
                    _ => unreachable!(),
                }
            }
            _ => Err(ParseError::permanent(format!(
                "暂不支持解析该文件格式（.{extension}）"
            ))),
        }
    }

    async fn ocr(&self, request: OcrRequest) -> Result<OcrResult, ParseError> {
        if request.cancel.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(ParseError::retryable("文档解析已取消"));
        }
        let metadata = tokio::fs::metadata(&request.image_path)
            .await
            .map_err(|_| ParseError::permanent("页面图像不存在或无法读取"))?;
        if metadata.len() == 0 {
            return Err(ParseError::permanent("页面图像为空"));
        }
        let language = resolve_languages(&request.config, &self.options, &self.limits);
        let timeout = Duration::from_secs(self.limits.command_timeout_seconds.max(1));
        ocr::run_ocr(
            &self.runner,
            &self.options.tesseract_cmd,
            &request.image_path,
            &language,
            timeout,
            request.cancel,
        )
        .await
    }

    async fn capabilities(&self) -> DocumentCapabilities {
        let timeout = Duration::from_secs(self.limits.command_timeout_seconds.max(1));
        let poppler = self.poppler_capability(timeout).await;
        let (tesseract, ocr_languages) = self.tesseract_capability(timeout).await;
        DocumentCapabilities {
            poppler,
            tesseract,
            ocr_languages,
            limits: self.limits.clone(),
        }
    }
}

pub(crate) fn resolve_languages(
    config: &ParseConfig,
    options: &DocumentEngineOptions,
    limits: &DocumentLimits,
) -> String {
    config
        .ocr_languages
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let value = options.default_ocr_languages.trim();
            (!value.is_empty()).then_some(value)
        })
        .or_else(|| {
            let value = limits.default_ocr_languages.trim();
            (!value.is_empty()).then_some(value)
        })
        .unwrap_or("eng")
        .to_owned()
}

fn parse_languages(stdout: &str) -> Vec<String> {
    let mut languages = Vec::new();
    for line in stdout.lines() {
        let language = line.trim();
        if language.is_empty()
            || language.contains("List of available languages")
            || language.contains(':')
        {
            continue;
        }
        if !languages.iter().any(|existing| existing == language) {
            languages.push(language.to_owned());
        }
    }
    languages
}

fn extract_version(output: &CommandOutput) -> Option<String> {
    let combined = format!("{}\n{}", output.stdout, output.stderr);
    for token in combined.split_whitespace() {
        let cleaned = token.trim_matches(|character: char| {
            !(character.is_ascii_alphanumeric() || character == '.' || character == '-')
        });
        if cleaned.contains('.')
            && cleaned.chars().next().is_some_and(|c| c.is_ascii_digit())
            && cleaned
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
        {
            return Some(cleaned.to_owned());
        }
    }
    combined
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(120).collect())
}
