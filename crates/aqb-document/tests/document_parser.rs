use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aqb_application::document::{
    DocumentLimits, DocumentParser, OcrRequest, ParseConfig, ParseRequest,
};
use aqb_document::{
    CommandError, CommandOutput, CommandRunner, DocumentEngineOptions, ExternalDocumentParser,
};
use aqb_domain::{DocumentPageStatus, ExtractionMethod};
use async_trait::async_trait;
use image::{ImageBuffer, Rgb};
use tempfile::tempdir;

type Responder = Box<dyn Fn(&str, &[String]) -> Result<CommandOutput, CommandError> + Send + Sync>;

struct FakeRunner {
    calls: Arc<AtomicUsize>,
    responder: Responder,
}

impl FakeRunner {
    fn new(
        calls: Arc<AtomicUsize>,
        responder: impl Fn(&str, &[String]) -> Result<CommandOutput, CommandError>
            + Send
            + Sync
            + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            calls,
            responder: Box::new(responder),
        })
    }
}

#[async_trait]
impl CommandRunner for FakeRunner {
    async fn run(
        &self,
        program: &str,
        args: &[String],
        _timeout: Duration,
        _cancel: Arc<AtomicBool>,
    ) -> Result<CommandOutput, CommandError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        (self.responder)(program, args)
    }
}

fn base(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

fn ok(stdout: impl Into<String>) -> Result<CommandOutput, CommandError> {
    Ok(CommandOutput {
        success: true,
        stdout: stdout.into(),
        stderr: String::new(),
    })
}

fn failed(stderr: impl Into<String>) -> Result<CommandOutput, CommandError> {
    Ok(CommandOutput {
        success: false,
        stdout: String::new(),
        stderr: stderr.into(),
    })
}

fn tesseract_tsv(words: &[(&str, f64)]) -> String {
    let mut output = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n".to_owned();
    for (index, (word, confidence)) in words.iter().enumerate() {
        output.push_str(&format!(
            "5\t1\t1\t1\t1\t{}\t0\t0\t1\t1\t{}\t{}\n",
            index + 1,
            confidence,
            word
        ));
    }
    output
}

fn write_png(path: &Path, width: u32, height: u32) {
    ImageBuffer::from_pixel(width, height, Rgb([255u8, 255, 255]))
        .save(path)
        .expect("write png");
}

fn request(source: &Path, filename: &str, workspace: &Path, force_ocr: bool) -> ParseRequest {
    ParseRequest {
        document_id: "doc-1".to_owned(),
        original_filename: filename.to_owned(),
        source_path: source.to_path_buf(),
        workspace_dir: workspace.to_path_buf(),
        config: ParseConfig {
            force_ocr,
            ocr_languages: None,
            chunk_max_chars: 12_000,
        },
        cancel: Arc::new(AtomicBool::new(false)),
    }
}

fn parser(runner: Arc<FakeRunner>, limits: DocumentLimits) -> ExternalDocumentParser {
    ExternalDocumentParser::with_runner(runner, DocumentEngineOptions::default(), limits)
}

fn pdf_writer(
    workspace: PathBuf,
    pages: usize,
) -> impl Fn(&str, &[String]) -> Result<CommandOutput, CommandError> {
    move |program, args| match base(program) {
        "pdfinfo" => ok("Pages: 2\nEncrypted: no\n"),
        "pdftotext" => ok(format!("{}\u{000c}{}\u{000c}", "a".repeat(40), "Short")),
        "pdftoppm" => {
            let prefix = PathBuf::from(args.last().expect("prefix"));
            for page in 1..=pages {
                let path = workspace.join(format!(
                    "{}-{}.png",
                    prefix.file_name().unwrap().to_string_lossy(),
                    page
                ));
                write_png(&path, 10, 10);
            }
            ok("")
        }
        "tesseract" => ok(tesseract_tsv(&[("OCR", 87.0), ("TEXT", 90.0)])),
        other => Err(CommandError::not_found(other)),
    }
}

#[tokio::test]
async fn pdf_text_and_scanned_pages_dispatch_text_and_ocr() {
    let temp = tempdir().expect("tempdir");
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).unwrap();
    let source = temp.path().join("doc.pdf");
    std::fs::write(&source, b"%PDF-1.7").unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = FakeRunner::new(calls.clone(), pdf_writer(workspace.clone(), 2));
    let parsed = parser(runner, DocumentLimits::default())
        .parse(request(&source, "doc.pdf", &workspace, false))
        .await
        .expect("parse pdf");
    assert_eq!(parsed.pages.len(), 2);
    let first = &parsed.pages[0];
    assert_eq!(first.page_no, 1);
    assert_eq!(first.status, DocumentPageStatus::Succeeded);
    assert_eq!(first.extraction_method, Some(ExtractionMethod::Text));
    assert_eq!(first.text.as_deref(), Some("a".repeat(40).as_str()));
    assert_eq!(first.char_count, 40);
    assert_eq!(first.image_file.as_deref(), Some("page-1.png"));
    assert_eq!(first.width, Some(10));
    assert_eq!(first.height, Some(10));
    let second = &parsed.pages[1];
    assert_eq!(second.page_no, 2);
    assert_eq!(second.status, DocumentPageStatus::Succeeded);
    assert_eq!(second.extraction_method, Some(ExtractionMethod::Ocr));
    assert_eq!(second.text.as_deref(), Some("OCR TEXT"));
    let confidence = second.ocr_confidence.expect("confidence");
    assert!((confidence - 88.5).abs() < 0.01);
    assert_eq!(second.image_file.as_deref(), Some("page-2.png"));
    assert!(workspace.join("page-1.png").is_file());
    assert!(workspace.join("page-2.png").is_file());
    assert!(calls.load(Ordering::SeqCst) >= 4);
}

#[tokio::test]
async fn ocr_failure_preserves_text_and_reports_warning() {
    let temp = tempdir().expect("tempdir");
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).unwrap();
    let source = temp.path().join("doc.pdf");
    std::fs::write(&source, b"%PDF-1.7").unwrap();
    let runner = FakeRunner::new(Arc::new(AtomicUsize::new(0)), {
        let workspace = workspace.clone();
        move |program, args| match base(program) {
            "pdfinfo" => ok("Pages: 2\nEncrypted: no\n"),
            "pdftotext" => ok("\u{000c}Keep\u{000c}"),
            "pdftoppm" => {
                let prefix = PathBuf::from(args.last().unwrap());
                for page in 1..=2 {
                    write_png(
                        &workspace.join(format!(
                            "{}-{}.png",
                            prefix.file_name().unwrap().to_string_lossy(),
                            page
                        )),
                        10,
                        10,
                    );
                }
                ok("")
            }
            "tesseract" => Err(CommandError::not_found("tesseract")),
            other => Err(CommandError::not_found(other)),
        }
    });
    let parsed = parser(runner, DocumentLimits::default())
        .parse(request(&source, "doc.pdf", &workspace, false))
        .await
        .expect("parse pdf");
    let first = &parsed.pages[0];
    assert_eq!(first.status, DocumentPageStatus::Failed);
    assert!(first.text.is_none());
    let message = first.error_message.as_deref().expect("error");
    assert!(message.contains("OCR"));
    assert!(!message.contains(&workspace.to_string_lossy().to_string()));
    let second = &parsed.pages[1];
    assert_eq!(second.status, DocumentPageStatus::Succeeded);
    assert_eq!(second.extraction_method, Some(ExtractionMethod::Text));
    assert_eq!(second.text.as_deref(), Some("Keep"));
    let warning = second.warning.as_deref().expect("warning");
    assert!(warning.contains("OCR"));
    assert!(!warning.contains(&workspace.to_string_lossy().to_string()));
}

#[tokio::test]
async fn pdf_rejects_encrypted_corrupt_and_too_many_pages() {
    let temp = tempdir().expect("tempdir");
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).unwrap();
    let source = temp.path().join("doc.pdf");
    std::fs::write(&source, b"%PDF-1.7").unwrap();

    for output in [
        ok("Pages: 2\nEncrypted: yes\n"),
        ok("Pages: 2001\nEncrypted: no\n"),
        failed("Syntax Error: Couldn't read xref table"),
        Err(CommandError::not_found("pdfinfo")),
    ] {
        let runner = FakeRunner::new(Arc::new(AtomicUsize::new(0)), move |program, _args| {
            if base(program) == "pdfinfo" {
                output.clone()
            } else {
                Err(CommandError::not_found(program))
            }
        });
        let error = parser(runner, DocumentLimits::default())
            .parse(request(&source, "doc.pdf", &workspace, false))
            .await
            .expect_err("pdf must be rejected");
        assert!(!error.retryable, "{error:?}");
        assert!(!error.message.is_empty());
    }
}

#[tokio::test]
async fn image_parser_resizes_and_requires_ocr() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("scan.png");
    write_png(&source, 5000, 10);
    let workspace = temp.path().join("work-success");
    std::fs::create_dir_all(&workspace).unwrap();
    let runner = FakeRunner::new(Arc::new(AtomicUsize::new(0)), |program, _args| {
        if base(program) == "tesseract" {
            ok(tesseract_tsv(&[("Scanned", 91.0)]))
        } else {
            Err(CommandError::not_found(program))
        }
    });
    let parsed = parser(runner, DocumentLimits::default())
        .parse(request(&source, "scan.png", &workspace, false))
        .await
        .expect("parse image");
    assert_eq!(parsed.pages.len(), 1);
    let page = &parsed.pages[0];
    assert_eq!(page.status, DocumentPageStatus::Succeeded);
    assert_eq!(page.extraction_method, Some(ExtractionMethod::Ocr));
    assert_eq!(page.text.as_deref(), Some("Scanned"));
    assert_eq!(page.width, Some(4000));
    assert!(page.height.is_some());
    assert!(page.height.unwrap() <= 10);
    let normalized = workspace.join(page.image_file.as_deref().unwrap());
    let (width, height) = image::image_dimensions(&normalized).expect("normalized dimensions");
    assert_eq!(width, 4000);
    assert!(height <= 10);

    let failed_workspace = temp.path().join("work-failed");
    std::fs::create_dir_all(&failed_workspace).unwrap();
    let failed_runner = FakeRunner::new(Arc::new(AtomicUsize::new(0)), |program, _args| {
        if base(program) == "tesseract" {
            Err(CommandError::not_found("tesseract"))
        } else {
            Err(CommandError::not_found(program))
        }
    });
    let parsed = parser(failed_runner, DocumentLimits::default())
        .parse(request(&source, "scan.png", &failed_workspace, false))
        .await
        .expect("image parse should return a failed page");
    let page = &parsed.pages[0];
    assert_eq!(page.status, DocumentPageStatus::Failed);
    assert!(page.error_message.is_some());
    assert_eq!(page.width, Some(4000));
    assert!(page.image_file.is_some());
}

#[tokio::test]
async fn ocr_method_uses_existing_image() {
    let temp = tempdir().expect("tempdir");
    let image = temp.path().join("page.png");
    write_png(&image, 20, 20);
    let runner = FakeRunner::new(Arc::new(AtomicUsize::new(0)), |program, _args| {
        if base(program) == "tesseract" {
            ok(tesseract_tsv(&[("Existing", 80.0)]))
        } else {
            Err(CommandError::not_found(program))
        }
    });
    let result = parser(runner, DocumentLimits::default())
        .ocr(OcrRequest {
            page_no: 1,
            image_path: image,
            config: ParseConfig {
                force_ocr: false,
                ocr_languages: None,
                chunk_max_chars: 12_000,
            },
            cancel: Arc::new(AtomicBool::new(false)),
        })
        .await
        .expect("ocr existing image");
    assert_eq!(result.text, "Existing");
    assert_eq!(result.ocr_confidence, Some(80.0));
}

#[tokio::test]
async fn capabilities_report_missing_and_present_engines() {
    let present = FakeRunner::new(Arc::new(AtomicUsize::new(0)), |program, args| {
        match (base(program), args.first().map(String::as_str)) {
            ("pdfinfo" | "pdftotext" | "pdftoppm", Some("-v")) => {
                ok(format!("{} version 22.12.0\n", base(program)))
            }
            ("tesseract", Some("--version")) => ok("tesseract 5.3.0\n leptonica-1.82\n"),
            ("tesseract", Some("--list-langs")) => {
                ok("List of available languages in \"/usr/share/tessdata/\" (2):\nchi_sim\neng\n")
            }
            other => Err(CommandError::not_found(format!("{other:?}"))),
        }
    });
    let capabilities = parser(present, DocumentLimits::default())
        .capabilities()
        .await;
    assert!(capabilities.poppler.available);
    assert!(capabilities
        .poppler
        .version
        .as_deref()
        .unwrap_or("")
        .contains("22.12.0"));
    assert!(capabilities.tesseract.available);
    assert!(capabilities
        .tesseract
        .version
        .as_deref()
        .unwrap_or("")
        .contains("5.3.0"));
    assert_eq!(capabilities.ocr_languages, vec!["chi_sim", "eng"]);

    let missing = FakeRunner::new(Arc::new(AtomicUsize::new(0)), |program, _args| {
        Err(CommandError::not_found(program))
    });
    let capabilities = parser(missing, DocumentLimits::default())
        .capabilities()
        .await;
    assert!(!capabilities.poppler.available);
    assert!(!capabilities.tesseract.available);
    assert!(capabilities.ocr_languages.is_empty());
    assert!(capabilities.poppler.message.is_some());
    assert!(capabilities.tesseract.message.is_some());
    assert!(!capabilities
        .poppler
        .message
        .as_deref()
        .unwrap_or("")
        .contains("/usr/"));
}

#[tokio::test]
async fn cancelled_parse_stops_before_work() {
    let temp = tempdir().expect("tempdir");
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).unwrap();
    let source = temp.path().join("doc.pdf");
    std::fs::write(&source, b"%PDF-1.7").unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let runner = FakeRunner::new(calls.clone(), |program, _args| {
        Ok(CommandOutput {
            success: false,
            stdout: String::new(),
            stderr: format!("should not run {program}"),
        })
    });
    let mut request = request(&source, "doc.pdf", &workspace, false);
    request.cancel = Arc::new(AtomicBool::new(true));
    let error = parser(runner, DocumentLimits::default())
        .parse(request)
        .await
        .expect_err("cancelled parse must fail");
    assert!(error.message.contains("取消"), "{error:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn ocr_engine_stderr_redacts_unrelated_absolute_paths() {
    let temp = tempdir().expect("tempdir");
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).unwrap();
    let source = temp.path().join("doc.pdf");
    std::fs::write(&source, b"%PDF-1.7").unwrap();
    let runner = FakeRunner::new(Arc::new(AtomicUsize::new(0)), {
        let workspace = workspace.clone();
        move |program, args| match base(program) {
            "pdfinfo" => ok("Pages: 1\nEncrypted: no\n"),
            "pdftotext" => ok("\u{000c}"),
            "pdftoppm" => {
                let prefix = PathBuf::from(args.last().unwrap());
                write_png(
                    &workspace.join(format!(
                        "{}-1.png",
                        prefix.file_name().unwrap().to_string_lossy()
                    )),
                    10,
                    10,
                );
                ok("")
            }
            "tesseract" => {
                failed("Error opening data file /home/alice/.local/share/tessdata/eng.traineddata")
            }
            other => Err(CommandError::not_found(other)),
        }
    });
    let parsed = parser(runner, DocumentLimits::default())
        .parse(request(&source, "doc.pdf", &workspace, false))
        .await
        .expect("parse pdf");
    let message = parsed.pages[0]
        .error_message
        .as_deref()
        .expect("OCR error message");
    assert!(message.contains("OCR"), "{message}");
    assert!(message.contains("<路径>"), "{message}");
    assert!(!message.contains("/home/alice"), "{message}");
}
