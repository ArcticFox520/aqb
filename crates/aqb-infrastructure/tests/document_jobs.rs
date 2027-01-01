use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aqb_application::document::{
    CreateDocument, DocumentCapabilities, DocumentFileStore, DocumentJobView, DocumentLimits,
    DocumentOcrHandler, DocumentOcrRequest, DocumentParseHandler, DocumentParseRequest,
    DocumentParser, DocumentRepository, DocumentService, EngineStatus, OcrRequest, OcrResult,
    ParseError, ParseRequest, ParsedDocument, ParsedPage,
};
use aqb_application::jobs::{
    JobContext, JobFailure, JobFence, JobHandler, JobOutcome, JobOutcomeStatus,
};
use aqb_application::repositories::JobRepository;
use aqb_common::now_ms;
use aqb_domain::{
    DocumentPageStatus, DocumentStatus, ExtractionMethod, Job, JobKind, JobLogLevel, JobStatus,
};
use aqb_infrastructure::document::{FileDocumentFileStore, SqliteDocumentRepository};
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database, FileStorage};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::json;
use tempfile::tempdir;
use tokio::sync::Notify;

const PDF_BYTES: &[u8] = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n";

struct Pause {
    started: Arc<Notify>,
    release: Arc<Notify>,
}

#[derive(Default)]
struct ScriptedParser {
    parse_results: Mutex<VecDeque<Result<ParsedDocument, ParseError>>>,
    ocr_results: Mutex<VecDeque<Result<OcrResult, ParseError>>>,
    parse_calls: AtomicUsize,
    ocr_calls: AtomicUsize,
    pause: Mutex<Option<Pause>>,
}

impl ScriptedParser {
    fn new() -> Self {
        Self::default()
    }

    fn push_parse(&self, result: Result<ParsedDocument, ParseError>) {
        self.parse_results.lock().unwrap().push_back(result);
    }

    fn push_ocr(&self, result: Result<OcrResult, ParseError>) {
        self.ocr_results.lock().unwrap().push_back(result);
    }

    fn pause_next_parse(&self) -> (Arc<Notify>, Arc<Notify>) {
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        *self.pause.lock().unwrap() = Some(Pause {
            started: started.clone(),
            release: release.clone(),
        });
        (started, release)
    }
}

#[async_trait]
impl DocumentParser for ScriptedParser {
    async fn parse(&self, request: ParseRequest) -> Result<ParsedDocument, ParseError> {
        self.parse_calls.fetch_add(1, Ordering::SeqCst);
        let pause = self.pause.lock().unwrap().take();
        if let Some(pause) = pause {
            pause.started.notify_one();
            pause.release.notified().await;
        }
        let result = self
            .parse_results
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(ParsedDocument { pages: Vec::new() }));
        if let Ok(document) = &result {
            for page in &document.pages {
                if let Some(image_file) = page.image_file.as_deref() {
                    tokio::fs::write(
                        request.workspace_dir.join(image_file),
                        format!("image-{}", page.page_no),
                    )
                    .await
                    .map_err(|_| ParseError::permanent("fake image write failed"))?;
                }
            }
        }
        result
    }

    async fn ocr(&self, _request: OcrRequest) -> Result<OcrResult, ParseError> {
        self.ocr_calls.fetch_add(1, Ordering::SeqCst);
        self.ocr_results
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(ParseError::permanent("no scripted OCR result")))
    }

    async fn capabilities(&self) -> DocumentCapabilities {
        DocumentCapabilities {
            poppler: EngineStatus {
                available: false,
                version: None,
                message: Some("fake".to_owned()),
            },
            tesseract: EngineStatus {
                available: false,
                version: None,
                message: Some("fake".to_owned()),
            },
            ocr_languages: Vec::new(),
            limits: DocumentLimits::default(),
        }
    }
}

struct Harness {
    _temp: tempfile::TempDir,
    paths: DataPaths,
    database: Database,
    repository: Arc<SqliteDocumentRepository>,
    files: Arc<FileDocumentFileStore>,
    jobs: Arc<SqliteJobRepository>,
    service: Arc<DocumentService>,
}

async fn setup_with_parser(parser: Arc<dyn DocumentParser>) -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let repository = Arc::new(SqliteDocumentRepository::new(database.clone()));
    let files = Arc::new(FileDocumentFileStore::new(FileStorage::new(paths.clone())));
    let jobs = Arc::new(SqliteJobRepository::new(database.clone()));
    let service = Arc::new(DocumentService::new(
        repository.clone(),
        files.clone(),
        parser,
        jobs.clone(),
        DocumentLimits::default(),
    ));
    Harness {
        _temp: temp,
        paths,
        database,
        repository,
        files,
        jobs,
        service,
    }
}

async fn upload(harness: &Harness, auto_parse: bool) -> aqb_application::document::DocumentView {
    harness
        .service
        .create_document(CreateDocument {
            filename: "doc.pdf".to_owned(),
            content_base64: STANDARD.encode(PDF_BYTES),
            title: Some("Doc".to_owned()),
            bank_id: None,
            auto_parse,
        })
        .await
        .expect("upload")
}

#[allow(clippy::too_many_arguments)]
fn parsed_page(
    page_no: i64,
    status: DocumentPageStatus,
    method: Option<ExtractionMethod>,
    text: Option<&str>,
    confidence: Option<f64>,
    image_file: Option<&str>,
    error: Option<&str>,
    warning: Option<&str>,
) -> ParsedPage {
    ParsedPage {
        page_no,
        status,
        extraction_method: method,
        text: text.map(str::to_owned),
        ocr_confidence: confidence,
        image_file: image_file.map(str::to_owned),
        width: image_file.map(|_| 100),
        height: image_file.map(|_| 50),
        char_count: text.map(|value| value.chars().count() as i64).unwrap_or(0),
        error_message: error.map(str::to_owned),
        warning: warning.map(str::to_owned),
    }
}

fn document(pages: Vec<ParsedPage>) -> ParsedDocument {
    ParsedDocument { pages }
}

async fn save_image(harness: &Harness, bytes: &[u8]) -> String {
    harness
        .files
        .save_page_image(bytes, "png")
        .await
        .expect("save image")
        .relative_path
}

#[allow(clippy::too_many_arguments)]
async fn insert_page(
    harness: &Harness,
    document_id: &str,
    page_no: i64,
    status: DocumentPageStatus,
    method: Option<ExtractionMethod>,
    text: Option<&str>,
    image: Option<&str>,
    error: Option<&str>,
    now: i64,
) {
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, ocr_confidence, \
          image_relative_path, width, height, char_count, error_message, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(format!("{document_id}-page-{page_no}"))
    .bind(document_id)
    .bind(page_no)
    .bind(status.as_str())
    .bind(method.map(ExtractionMethod::as_str))
    .bind(text)
    .bind(image)
    .bind(image.map(|_| 100))
    .bind(image.map(|_| 50))
    .bind(text.map(|value| value.chars().count() as i64).unwrap_or(0))
    .bind(error)
    .bind(now)
    .bind(now)
    .execute(harness.database.pool())
    .await
    .expect("insert page");
}

async fn insert_chunk(
    harness: &Harness,
    document_id: &str,
    chunk_index: i64,
    page_no: i64,
    text: &str,
) {
    sqlx::query(
        "INSERT INTO document_chunks \
         (id, document_id, chunk_index, page_numbers_json, content_text, char_start, char_end, \
          content_hash, created_at) \
         VALUES (?, ?, ?, ?, ?, 0, ?, 'seed-hash', 1)",
    )
    .bind(format!("{document_id}-chunk-{chunk_index}"))
    .bind(document_id)
    .bind(chunk_index)
    .bind(json!([page_no]).to_string())
    .bind(text)
    .bind(text.chars().count() as i64)
    .execute(harness.database.pool())
    .await
    .expect("insert chunk");
}

async fn update_document_counts(
    harness: &Harness,
    document_id: &str,
    page_count: i64,
    parsed: i64,
    ocr: i64,
) {
    sqlx::query(
        "UPDATE documents SET page_count = ?, parsed_page_count = ?, ocr_page_count = ? WHERE id = ?",
    )
    .bind(page_count)
    .bind(parsed)
    .bind(ocr)
    .bind(document_id)
    .execute(harness.database.pool())
    .await
    .expect("update counts");
}

async fn claim(harness: &Harness, worker: &str) -> Job {
    harness
        .jobs
        .claim_next(worker, now_ms() + 60_000, now_ms())
        .await
        .expect("claim")
        .expect("claimed job")
}

fn job_context(harness: &Harness, job: &Job, worker: &str, cancel: Arc<AtomicBool>) -> JobContext {
    JobContext::new(
        JobFence {
            job_id: job.id.clone(),
            worker_id: worker.to_owned(),
            attempt: job.attempt,
        },
        harness.jobs.clone(),
        cancel,
    )
}

async fn apply_job_outcome(
    harness: &Harness,
    job: &Job,
    worker: &str,
    cancelled: bool,
    outcome: &Result<JobOutcome, JobFailure>,
) -> Job {
    let now = now_ms();
    match outcome {
        Ok(outcome) => match outcome.status {
            JobOutcomeStatus::Succeeded => {
                harness
                    .jobs
                    .complete(
                        &job.id,
                        worker,
                        job.attempt,
                        JobStatus::Succeeded,
                        outcome.result.as_ref(),
                        now,
                    )
                    .await
                    .expect("complete");
            }
            JobOutcomeStatus::Partial => {
                harness
                    .jobs
                    .complete(
                        &job.id,
                        worker,
                        job.attempt,
                        JobStatus::Partial,
                        outcome.result.as_ref(),
                        now,
                    )
                    .await
                    .expect("complete partial");
            }
            JobOutcomeStatus::Cancelled => {
                harness
                    .jobs
                    .finish_cancelled(&job.id, worker, job.attempt, now)
                    .await
                    .expect("finish cancelled");
            }
        },
        Err(failure) => {
            if cancelled {
                harness
                    .jobs
                    .finish_cancelled(&job.id, worker, job.attempt, now)
                    .await
                    .expect("finish cancelled");
            } else {
                harness
                    .jobs
                    .retry_or_fail(
                        &job.id,
                        worker,
                        job.attempt,
                        failure.retryable,
                        &failure.code,
                        &failure.message,
                        now,
                    )
                    .await
                    .expect("retry or fail");
            }
        }
    }
    harness
        .jobs
        .get(&job.id)
        .await
        .expect("get job")
        .expect("job")
}

async fn execute_claimed(
    harness: &Harness,
    job: &Job,
    worker: &str,
    cancel: Arc<AtomicBool>,
) -> (Result<JobOutcome, JobFailure>, Job) {
    let ctx = job_context(harness, job, worker, cancel.clone());
    let outcome = match job.kind {
        JobKind::DocumentParse => {
            DocumentParseHandler::new(harness.service.clone())
                .handle(job, &ctx)
                .await
        }
        JobKind::Ocr => {
            DocumentOcrHandler::new(harness.service.clone())
                .handle(job, &ctx)
                .await
        }
        _ => Err(JobFailure::permanent("unsupported_job", "unsupported job")),
    };
    let updated = apply_job_outcome(
        harness,
        job,
        worker,
        cancel.load(Ordering::SeqCst),
        &outcome,
    )
    .await;
    (outcome, updated)
}

fn page_files(harness: &Harness) -> Vec<String> {
    std::fs::read_dir(harness.paths.pages_dir())
        .expect("read pages dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[tokio::test]
async fn parse_job_persists_pages_images_chunks_and_document_status() {
    let parser = Arc::new(ScriptedParser::new());
    parser.push_parse(Ok(document(vec![
        parsed_page(
            1,
            DocumentPageStatus::Succeeded,
            Some(ExtractionMethod::Text),
            Some("Page one text"),
            None,
            Some("page-1.png"),
            None,
            None,
        ),
        parsed_page(
            2,
            DocumentPageStatus::Succeeded,
            Some(ExtractionMethod::Ocr),
            Some("Scanned text"),
            Some(88.5),
            Some("page-2.png"),
            None,
            None,
        ),
    ])));
    let harness = setup_with_parser(parser.clone()).await;
    let document = upload(&harness, true).await;
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let outcome = outcome.expect("parse outcome");
    assert_eq!(outcome.status, JobOutcomeStatus::Succeeded);
    assert_eq!(finished.status, JobStatus::Succeeded);
    let result = finished.result.expect("job result");
    assert_eq!(result["pages_total"], json!(2));
    assert_eq!(result["succeeded"], json!(2));
    assert_eq!(result["failed"], json!(0));
    assert_eq!(result["ocr_pages"], json!(1));
    assert_eq!(result["warnings"], json!([]));

    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Parsed);
    assert_eq!(view.page_count, 2);
    assert_eq!(view.parsed_page_count, 2);
    assert_eq!(view.ocr_page_count, 1);
    assert_eq!(view.chunk_count, 2);
    assert!(view.parse_started_at.is_some());
    assert!(view.parse_finished_at.is_some());
    assert_eq!(view.error_message, None);

    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 2);
    let first = &pages[0];
    assert_eq!(first.status, DocumentPageStatus::Succeeded);
    assert_eq!(first.extraction_method, Some(ExtractionMethod::Text));
    assert_eq!(first.content_text.as_deref(), Some("Page one text"));
    assert_eq!(first.ocr_confidence, None);
    assert_eq!(first.width, Some(100));
    assert_eq!(first.height, Some(50));
    assert_eq!(first.char_count, 13);
    let first_image = first.image_relative_path.as_deref().expect("first image");
    assert_ne!(first_image, "page-1.png");
    assert_eq!(
        std::fs::read(harness.paths.pages_dir().join(first_image)).expect("read image"),
        b"image-1"
    );
    let second = &pages[1];
    assert_eq!(second.extraction_method, Some(ExtractionMethod::Ocr));
    assert_eq!(second.content_text.as_deref(), Some("Scanned text"));
    assert!((second.ocr_confidence.expect("confidence") - 0.885).abs() < 1e-9);
    let second_image = second.image_relative_path.as_deref().expect("second image");
    assert_eq!(
        std::fs::read(harness.paths.pages_dir().join(second_image)).expect("read image"),
        b"image-2"
    );

    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].chunk_index, 0);
    assert_eq!(chunks[0].page_numbers, vec![1]);
    assert_eq!(chunks[0].content_text, "Page one text");
    assert_eq!(chunks[1].chunk_index, 1);
    assert_eq!(chunks[1].page_numbers, vec![2]);
    assert_eq!(chunks[1].content_text, "Scanned text");
}

#[tokio::test]
async fn parse_job_preserves_old_pages_on_page_failure_and_rebuilds_chunks() {
    let parser = Arc::new(ScriptedParser::new());
    parser.push_parse(Ok(document(vec![
        parsed_page(
            1,
            DocumentPageStatus::Failed,
            None,
            None,
            None,
            None,
            Some("OCR 识别失败"),
            None,
        ),
        parsed_page(
            2,
            DocumentPageStatus::Succeeded,
            Some(ExtractionMethod::Text),
            Some("New page two"),
            None,
            Some("page-2.png"),
            None,
            None,
        ),
    ])));
    let harness = setup_with_parser(parser).await;
    let document = upload(&harness, true).await;
    let old_one = save_image(&harness, b"old-image-1").await;
    let old_two = save_image(&harness, b"old-image-2").await;
    let old_three = save_image(&harness, b"old-image-3").await;
    let now = now_ms();
    insert_page(
        &harness,
        &document.id,
        1,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old page one"),
        Some(&old_one),
        None,
        now,
    )
    .await;
    insert_page(
        &harness,
        &document.id,
        2,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old page two"),
        Some(&old_two),
        None,
        now,
    )
    .await;
    insert_page(
        &harness,
        &document.id,
        3,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old page three"),
        Some(&old_three),
        None,
        now,
    )
    .await;
    insert_chunk(&harness, &document.id, 0, 1, "Old page one").await;
    insert_chunk(&harness, &document.id, 1, 2, "Old page two").await;
    insert_chunk(&harness, &document.id, 2, 3, "Old page three").await;
    update_document_counts(&harness, &document.id, 3, 3, 0).await;

    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let outcome = outcome.expect("partial parse");
    assert_eq!(outcome.status, JobOutcomeStatus::Partial);
    assert_eq!(finished.status, JobStatus::Partial);
    let result = finished.result.expect("result");
    assert_eq!(result["pages_total"], json!(2));
    assert_eq!(result["succeeded"], json!(1));
    assert_eq!(result["failed"], json!(1));
    let warnings = result["warnings"].as_array().expect("warnings");
    assert!(warnings.iter().any(|warning| warning
        .as_str()
        .is_some_and(|value| value.contains("第 1 页"))));

    let logs = harness.jobs.list_logs(&job.id, 1, 100).await.expect("logs");
    assert!(logs
        .items
        .iter()
        .any(|log| log.level == JobLogLevel::Warning));

    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::PartiallyParsed);
    assert_eq!(view.page_count, 2);
    assert_eq!(view.parsed_page_count, 2);
    assert_eq!(view.ocr_page_count, 0);
    assert_eq!(view.chunk_count, 2);
    assert!(view
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("部分页面")));

    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].content_text.as_deref(), Some("Old page one"));
    assert_eq!(
        pages[0].image_relative_path.as_deref(),
        Some(old_one.as_str())
    );
    assert_eq!(pages[1].content_text.as_deref(), Some("New page two"));
    let new_two = pages[1].image_relative_path.as_deref().expect("new image");
    assert_ne!(new_two, old_two);
    assert_eq!(
        std::fs::read(harness.paths.pages_dir().join(new_two)).expect("new image"),
        b"image-2"
    );
    assert!(harness.paths.pages_dir().join(&old_one).is_file());
    assert!(!harness.paths.pages_dir().join(&old_two).exists());
    assert!(!harness.paths.pages_dir().join(&old_three).exists());

    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].content_text, "Old page one");
    assert_eq!(chunks[1].content_text, "New page two");
    assert_eq!(chunks[0].page_numbers, vec![1]);
    assert_eq!(chunks[1].page_numbers, vec![2]);
}

#[tokio::test]
async fn parse_job_all_failed_keeps_old_pages_and_marks_document_failed() {
    let parser = Arc::new(ScriptedParser::new());
    parser.push_parse(Ok(document(vec![parsed_page(
        1,
        DocumentPageStatus::Failed,
        None,
        None,
        None,
        None,
        Some("OCR 识别失败"),
        None,
    )])));
    let harness = setup_with_parser(parser).await;
    let document = upload(&harness, true).await;
    let old = save_image(&harness, b"old-image").await;
    let now = now_ms();
    insert_page(
        &harness,
        &document.id,
        1,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old only page"),
        Some(&old),
        None,
        now,
    )
    .await;
    insert_chunk(&harness, &document.id, 0, 1, "Old only page").await;
    update_document_counts(&harness, &document.id, 1, 1, 0).await;
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let failure = outcome.expect_err("all failed parse must fail");
    assert!(!failure.retryable);
    assert_eq!(failure.code, "parse_failed");
    assert_eq!(finished.status, JobStatus::Failed);
    assert_eq!(finished.error_code.as_deref(), Some("parse_failed"));

    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Failed);
    assert_eq!(view.page_count, 1);
    assert_eq!(view.parsed_page_count, 1);
    assert!(view
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("保留上次成功页面")));
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].content_text.as_deref(), Some("Old only page"));
    assert!(harness.paths.pages_dir().join(&old).is_file());
    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].content_text, "Old only page");
}

#[tokio::test]
async fn force_reparse_old_job_cannot_write() {
    let parser = Arc::new(ScriptedParser::new());
    let (started, release) = parser.pause_next_parse();
    parser.push_parse(Ok(document(vec![parsed_page(
        1,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old job page"),
        None,
        Some("page-1.png"),
        None,
        None,
    )])));
    parser.push_parse(Ok(document(vec![parsed_page(
        1,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("New job page"),
        None,
        None,
        None,
        None,
    )])));
    let harness = setup_with_parser(parser.clone()).await;
    let document = upload(&harness, true).await;
    let job_one = claim(&harness, "worker-1").await;
    let cancel = Arc::new(AtomicBool::new(false));
    let ctx = job_context(&harness, &job_one, "worker-1", cancel.clone());
    let service = harness.service.clone();
    let job_clone = job_one.clone();
    let handle = tokio::spawn(async move {
        DocumentParseHandler::new(service)
            .handle(&job_clone, &ctx)
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .expect("parser started");

    let next: DocumentJobView = harness
        .service
        .trigger_parse(
            &document.id,
            DocumentParseRequest {
                force: true,
                ..DocumentParseRequest::default()
            },
        )
        .await
        .expect("force trigger");
    release.notify_one();
    let old_outcome = tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("old handler timed out")
        .expect("join");
    assert_eq!(
        old_outcome.as_ref().expect("old outcome").status,
        JobOutcomeStatus::Cancelled
    );
    let old_job = apply_job_outcome(&harness, &job_one, "worker-1", false, &old_outcome).await;
    assert_eq!(old_job.status, JobStatus::Cancelled);
    assert!(old_job.cancel_requested);

    let after_old = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(after_old.status, DocumentStatus::Queued);
    assert_eq!(
        after_old.latest_job_id.as_deref(),
        Some(next.job_id.as_str())
    );
    assert_eq!(after_old.page_count, 0);
    assert!(page_files(&harness).is_empty());
    let page_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_pages WHERE document_id = ?")
            .bind(&document.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("count pages");
    assert_eq!(page_count, 0);

    let job_two = claim(&harness, "worker-2").await;
    assert_eq!(job_two.id, next.job_id);
    let (new_outcome, finished) = execute_claimed(
        &harness,
        &job_two,
        "worker-2",
        Arc::new(AtomicBool::new(false)),
    )
    .await;
    assert_eq!(
        new_outcome.expect("new outcome").status,
        JobOutcomeStatus::Succeeded
    );
    assert_eq!(finished.status, JobStatus::Succeeded);
    let final_document = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(final_document.status, DocumentStatus::Parsed);
    assert_eq!(
        final_document.latest_job_id.as_deref(),
        Some(job_two.id.as_str())
    );
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].content_text.as_deref(), Some("New job page"));
    assert!(page_files(&harness).is_empty());
}

#[tokio::test]
async fn ocr_job_preserves_old_on_failure_and_marks_partial() {
    let parser = Arc::new(ScriptedParser::new());
    parser.push_ocr(Ok(OcrResult {
        text: "New one".to_owned(),
        ocr_confidence: Some(80.0),
    }));
    parser.push_ocr(Err(ParseError::permanent("OCR 识别失败")));
    parser.push_ocr(Err(ParseError::permanent("OCR 识别失败")));
    parser.push_ocr(Err(ParseError::permanent("OCR 识别失败")));
    let harness = setup_with_parser(parser.clone()).await;
    let document = upload(&harness, false).await;
    let image_one = save_image(&harness, b"page-one").await;
    let image_two = save_image(&harness, b"page-two").await;
    let now = now_ms();
    insert_page(
        &harness,
        &document.id,
        1,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old one"),
        Some(&image_one),
        None,
        now,
    )
    .await;
    insert_page(
        &harness,
        &document.id,
        2,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old two"),
        Some(&image_two),
        None,
        now,
    )
    .await;
    insert_page(
        &harness,
        &document.id,
        3,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old three"),
        None,
        None,
        now,
    )
    .await;
    insert_chunk(&harness, &document.id, 0, 1, "Old one").await;
    insert_chunk(&harness, &document.id, 1, 2, "Old two").await;
    insert_chunk(&harness, &document.id, 2, 3, "Old three").await;
    update_document_counts(&harness, &document.id, 3, 3, 0).await;

    harness
        .service
        .trigger_ocr(&document.id, DocumentOcrRequest::default())
        .await
        .expect("trigger ocr");
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let outcome = outcome.expect("partial ocr");
    assert_eq!(outcome.status, JobOutcomeStatus::Partial);
    assert_eq!(finished.status, JobStatus::Partial);
    let result = finished.result.expect("result");
    assert_eq!(result["pages_total"], json!(2));
    assert_eq!(result["succeeded"], json!(1));
    assert_eq!(result["failed"], json!(1));
    assert_eq!(result["ocr_pages"], json!(1));
    assert!(!result["warnings"].as_array().expect("warnings").is_empty());

    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::PartiallyParsed);
    assert_eq!(view.page_count, 3);
    assert_eq!(view.parsed_page_count, 3);
    assert_eq!(view.ocr_page_count, 1);
    assert_eq!(view.chunk_count, 3);
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages[0].content_text.as_deref(), Some("New one"));
    assert_eq!(pages[0].extraction_method, Some(ExtractionMethod::Ocr));
    assert!((pages[0].ocr_confidence.expect("confidence") - 0.8).abs() < 1e-9);
    assert_eq!(
        pages[0].image_relative_path.as_deref(),
        Some(image_one.as_str())
    );
    assert_eq!(pages[1].content_text.as_deref(), Some("Old two"));
    assert_eq!(pages[1].extraction_method, Some(ExtractionMethod::Text));
    assert_eq!(pages[2].content_text.as_deref(), Some("Old three"));
    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(
        chunks
            .iter()
            .map(|chunk| chunk.content_text.as_str())
            .collect::<Vec<_>>(),
        vec!["New one", "Old two", "Old three"]
    );

    harness
        .service
        .trigger_ocr(&document.id, DocumentOcrRequest::default())
        .await
        .expect("trigger all-fail ocr");
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let failure = outcome.expect_err("all OCR failed");
    assert!(!failure.retryable);
    assert_eq!(failure.code, "ocr_failed");
    assert_eq!(finished.status, JobStatus::Failed);
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Failed);
    assert_eq!(view.parsed_page_count, 3);
    assert!(view
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("OCR")));
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(
        pages
            .iter()
            .map(|page| page.content_text.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("New one"), Some("Old two"), Some("Old three")]
    );
    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 3);

    harness
        .service
        .trigger_ocr(&document.id, DocumentOcrRequest::default())
        .await
        .expect("trigger no-image ocr");
    sqlx::query("UPDATE document_pages SET image_relative_path = NULL WHERE document_id = ?")
        .bind(&document.id)
        .execute(harness.database.pool())
        .await
        .expect("clear images");
    let calls_before = parser.ocr_calls.load(Ordering::SeqCst);
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let failure = outcome.expect_err("no images");
    assert_eq!(failure.code, "ocr_no_images");
    assert!(!failure.retryable);
    assert_eq!(finished.status, JobStatus::Failed);
    assert_eq!(parser.ocr_calls.load(Ordering::SeqCst), calls_before);
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Failed);
    assert!(view
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("页面图像")));
}

#[tokio::test]
async fn parse_and_ocr_errors_mark_document_without_corrupting_pages() {
    let parser = Arc::new(ScriptedParser::new());
    parser.push_parse(Err(ParseError::permanent("PDF 已加密，无法解析")));
    parser.push_parse(Err(ParseError::retryable("PDF 解析命令执行超时")));
    let harness = setup_with_parser(parser).await;
    let document = upload(&harness, true).await;
    let image = save_image(&harness, b"old-image").await;
    let now = now_ms();
    insert_page(
        &harness,
        &document.id,
        1,
        DocumentPageStatus::Succeeded,
        Some(ExtractionMethod::Text),
        Some("Old text"),
        Some(&image),
        None,
        now,
    )
    .await;
    insert_chunk(&harness, &document.id, 0, 1, "Old text").await;
    update_document_counts(&harness, &document.id, 1, 1, 0).await;

    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let failure = outcome.expect_err("permanent parse error");
    assert!(!failure.retryable);
    assert_eq!(failure.code, "parse_failed");
    assert_eq!(finished.status, JobStatus::Failed);
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Failed);
    assert!(view
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("加密") && message.contains("保留上次成功页面")));
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].content_text.as_deref(), Some("Old text"));
    assert!(harness.paths.pages_dir().join(&image).is_file());
    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].content_text, "Old text");

    harness
        .service
        .trigger_parse(&document.id, DocumentParseRequest::default())
        .await
        .expect("trigger retryable parse");
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let failure = outcome.expect_err("retryable parse error");
    assert!(failure.retryable);
    assert_eq!(finished.status, JobStatus::Pending);
    assert_eq!(finished.attempt, 2);
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Failed);
    assert!(view
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("超时") && message.contains("保留上次成功页面")));
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].content_text.as_deref(), Some("Old text"));

    let next = harness
        .service
        .trigger_parse(
            &document.id,
            DocumentParseRequest {
                force: true,
                ..DocumentParseRequest::default()
            },
        )
        .await
        .expect("force trigger");
    let job = claim(&harness, "worker-1").await;
    assert_eq!(job.id, next.job_id);
    harness
        .jobs
        .cancel(&job.id, now_ms())
        .await
        .expect("cancel job");
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(true))).await;
    assert_eq!(
        outcome.expect("cancelled outcome").status,
        JobOutcomeStatus::Cancelled
    );
    assert_eq!(finished.status, JobStatus::Cancelled);
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Cancelled);
    let pages = harness
        .repository
        .list_all_pages(&document.id)
        .await
        .expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].content_text.as_deref(), Some("Old text"));
    let chunks = harness
        .repository
        .list_chunks(&document.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].content_text, "Old text");
}

#[tokio::test]
async fn cancelling_pending_parse_job_marks_document_cancelled() {
    let parser = Arc::new(ScriptedParser::new());
    let harness = setup_with_parser(parser).await;
    let document = upload(&harness, true).await;
    assert_eq!(document.status, DocumentStatus::Queued);
    let job_id = document.latest_job_id.expect("latest job");
    let cancelled = harness
        .jobs
        .cancel(&job_id, now_ms())
        .await
        .expect("cancel pending job")
        .expect("job");
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Cancelled);
    assert!(view.error_message.is_some());
}

#[tokio::test]
async fn parse_job_failure_redacts_absolute_paths_from_document_and_logs() {
    let parser = Arc::new(ScriptedParser::new());
    parser.push_parse(Err(ParseError::permanent(
        "解析失败: /home/alice/private/source.pdf 无法读取",
    )));
    let harness = setup_with_parser(parser).await;
    let document = upload(&harness, true).await;
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    let failure = outcome.expect_err("parse failure");
    assert!(!failure.message.contains("/home/alice"));
    assert!(failure.message.contains("<路径>"));
    assert_eq!(finished.status, JobStatus::Failed);
    assert!(!finished
        .error_message
        .as_deref()
        .unwrap_or_default()
        .contains("/home/alice"));
    let view = harness
        .service
        .get_document(&document.id)
        .await
        .expect("document");
    assert_eq!(view.status, DocumentStatus::Failed);
    assert!(!view
        .error_message
        .as_deref()
        .unwrap_or_default()
        .contains("/home/alice"));
    let logs = harness
        .jobs
        .list_logs(&job.id, 1, 100)
        .await
        .expect("job logs");
    for log in logs.items {
        assert!(
            !log.message.contains("/home/alice"),
            "job log leaked path: {}",
            log.message
        );
    }
}
