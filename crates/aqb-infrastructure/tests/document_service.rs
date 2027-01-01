use std::io::{Cursor, Write};
use std::sync::Arc;

use aqb_application::document::{
    build_page_chunks, CreateDocument, DocumentCapabilities, DocumentError, DocumentFileStore,
    DocumentFilter, DocumentLimits, DocumentOcrRequest, DocumentPageDetail, DocumentPageView,
    DocumentParseRequest, DocumentParser, DocumentRepository, DocumentService, OcrRequest,
    OcrResult, ParseError, ParseRequest, ParsedDocument,
};
use aqb_application::jobs::JobFilter;
use aqb_application::repositories::JobRepository;
use aqb_common::now_ms;
use aqb_domain::{
    DocumentPage, DocumentPageStatus, DocumentStatus, ExtractionMethod, JobKind, JobStatus,
};
use aqb_infrastructure::document::{FileDocumentFileStore, SqliteDocumentRepository};
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database, FileStorage};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const PDF_BYTES: &[u8] = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n";

struct FakeParser;

#[async_trait]
impl DocumentParser for FakeParser {
    async fn parse(&self, _request: ParseRequest) -> Result<ParsedDocument, ParseError> {
        Ok(ParsedDocument { pages: Vec::new() })
    }

    async fn ocr(&self, _request: OcrRequest) -> Result<OcrResult, ParseError> {
        Err(ParseError::permanent("not used"))
    }

    async fn capabilities(&self) -> DocumentCapabilities {
        DocumentCapabilities {
            poppler: aqb_application::document::EngineStatus {
                available: false,
                version: None,
                message: Some("fake".to_owned()),
            },
            tesseract: aqb_application::document::EngineStatus {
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
    parser: Arc<FakeParser>,
    jobs: Arc<SqliteJobRepository>,
    service: Arc<DocumentService>,
}

async fn setup_with_limits(limits: DocumentLimits) -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let repository = Arc::new(SqliteDocumentRepository::new(database.clone()));
    let files = Arc::new(FileDocumentFileStore::new(FileStorage::new(paths.clone())));
    let parser = Arc::new(FakeParser);
    let jobs = Arc::new(SqliteJobRepository::new(database.clone()));
    let service = Arc::new(DocumentService::new(
        repository.clone(),
        files.clone(),
        parser.clone(),
        jobs.clone(),
        limits,
    ));
    Harness {
        _temp: temp,
        paths,
        database,
        repository,
        files,
        parser,
        jobs,
        service,
    }
}

async fn setup() -> Harness {
    setup_with_limits(DocumentLimits::default()).await
}

async fn create_bank(harness: &Harness, id: &str) {
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES (?, ?, 0, 'active', 1, 1)",
    )
    .bind(id)
    .bind(format!("Bank {id}"))
    .execute(harness.database.pool())
    .await
    .expect("insert bank");
}

fn upload_request(
    filename: &str,
    bytes: &[u8],
    title: Option<&str>,
    bank_id: Option<&str>,
    auto_parse: bool,
) -> CreateDocument {
    CreateDocument {
        filename: filename.to_owned(),
        content_base64: STANDARD.encode(bytes),
        title: title.map(str::to_owned),
        bank_id: bank_id.map(str::to_owned),
        auto_parse,
    }
}

async fn count_documents(harness: &Harness) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM documents")
        .fetch_one(harness.database.pool())
        .await
        .expect("count documents")
}

fn count_files(harness: &Harness) -> usize {
    std::fs::read_dir(harness.paths.documents_dir())
        .expect("read documents dir")
        .count()
}

fn xlsx_bytes() -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        writer
            .start_file("xl/workbook.xml", SimpleFileOptions::default())
            .expect("start workbook");
        writer
            .write_all(
                b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>",
            )
            .expect("write workbook");
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

fn page(
    document_id: &str,
    page_no: i64,
    status: DocumentPageStatus,
    text: Option<&str>,
) -> DocumentPage {
    DocumentPage {
        id: format!("page-{page_no}"),
        document_id: document_id.to_owned(),
        page_no,
        status,
        extraction_method: matches!(status, DocumentPageStatus::Succeeded)
            .then_some(ExtractionMethod::Text),
        content_text: text.map(str::to_owned),
        ocr_confidence: None,
        image_relative_path: None,
        width: None,
        height: None,
        char_count: text.map(|value| value.chars().count() as i64).unwrap_or(0),
        error_message: None,
        created_at: 1,
        updated_at: 1,
    }
}

#[tokio::test]
async fn upload_decodes_validates_and_persists_bytes() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;

    let view = harness
        .service
        .create_document(upload_request(
            "notes.pdf",
            PDF_BYTES,
            Some("  Notes  "),
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload");
    assert_eq!(view.title, "Notes");
    assert_eq!(view.bank_id.as_deref(), Some("bank-1"));
    assert_eq!(view.original_filename, "notes.pdf");
    assert_eq!(view.file_ext, "pdf");
    assert_eq!(view.mime_type, "application/pdf");
    assert_eq!(view.size_bytes, PDF_BYTES.len() as i64);
    assert_eq!(view.sha256, hex::encode(Sha256::digest(PDF_BYTES)));
    assert_eq!(view.status, DocumentStatus::Uploaded);
    assert_eq!(view.chunk_count, 0);
    assert_eq!(view.latest_job_id, None);
    assert_eq!(view.page_count, 0);

    let stored = harness
        .repository
        .get_document(&view.id, false)
        .await
        .expect("get")
        .expect("stored document");
    assert_eq!(stored.stored_filename, stored.relative_path);
    assert!(!stored.relative_path.contains('/'));
    let on_disk = harness.paths.documents_dir().join(&stored.relative_path);
    assert_eq!(std::fs::read(&on_disk).expect("read stored"), PDF_BYTES);

    let json = serde_json::to_value(&view).expect("serialize");
    assert!(json.get("stored_filename").is_none());
    assert!(json.get("relative_path").is_none());
    assert!(!serde_json::to_string(&view)
        .expect("serialize")
        .contains(&stored.relative_path));

    let documents_before = count_documents(&harness).await;
    let files_before = count_files(&harness);

    let mut invalid_base64 = upload_request("bad.pdf", PDF_BYTES, None, None, false);
    invalid_base64.content_base64 = "***not-base64***".to_owned();
    assert!(matches!(
        harness.service.create_document(invalid_base64).await,
        Err(DocumentError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_document(upload_request("fake.pdf", b"not a pdf", None, None, false))
            .await,
        Err(DocumentError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_document(upload_request("notes.exe", PDF_BYTES, None, None, false))
            .await,
        Err(DocumentError::UnsupportedMedia(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_document(upload_request(
                "notes.pdf",
                PDF_BYTES,
                None,
                Some("missing-bank"),
                false
            ))
            .await,
        Err(DocumentError::NotFound(_))
    ));
    assert_eq!(count_documents(&harness).await, documents_before);
    assert_eq!(count_files(&harness), files_before);

    let small = setup_with_limits(DocumentLimits {
        max_file_bytes: 8,
        max_image_bytes: 8,
        ..DocumentLimits::default()
    })
    .await;
    let too_large = small
        .service
        .create_document(upload_request("big.pdf", PDF_BYTES, None, None, false))
        .await
        .expect_err("oversized file");
    assert!(matches!(too_large, DocumentError::FileTooLarge(_)));
    assert_eq!(count_documents(&small).await, 0);
    assert_eq!(count_files(&small), 0);

    let uneven = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\nX";
    assert_eq!(uneven.len() % 3, 1);
    let exact = setup_with_limits(DocumentLimits {
        max_file_bytes: uneven.len() as u64,
        max_image_bytes: 8,
        ..DocumentLimits::default()
    })
    .await;
    let accepted = exact
        .service
        .create_document(upload_request("exact.pdf", uneven, None, None, false))
        .await
        .expect("file at exact size limit");
    assert_eq!(accepted.size_bytes, uneven.len() as i64);
}

#[tokio::test]
async fn upload_with_auto_parse_creates_document_and_job_atomically() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;
    let view = harness
        .service
        .create_document(upload_request(
            "auto.pdf",
            PDF_BYTES,
            None,
            Some("bank-1"),
            true,
        ))
        .await
        .expect("upload");
    assert_eq!(view.title, "auto.pdf");
    assert_eq!(view.status, DocumentStatus::Queued);
    let job_id = view.latest_job_id.clone().expect("latest job");
    let job = harness
        .jobs
        .get(&job_id)
        .await
        .expect("get job")
        .expect("job");
    assert_eq!(job.kind, JobKind::DocumentParse);
    assert_eq!(job.status, JobStatus::Pending);
    assert_eq!(job.related_entity_type.as_deref(), Some("document"));
    assert_eq!(job.related_entity_id.as_deref(), Some(view.id.as_str()));
    assert_eq!(job.payload, json!({"document_id": view.id}));
    assert_eq!(job.max_attempts, 3);
    assert!(job.timeout_seconds.is_some());

    let stored = harness
        .repository
        .get_document(&view.id, false)
        .await
        .expect("get")
        .expect("document");
    let config = stored.parse_config.expect("parse config");
    assert_eq!(config["force_ocr"], json!(false));
    assert_eq!(config["chunk_max_chars"], json!(12_000));

    let second = harness
        .service
        .create_document(upload_request(
            "manual.pdf",
            PDF_BYTES,
            None,
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload");
    assert_eq!(second.status, DocumentStatus::Uploaded);
    assert_eq!(second.latest_job_id, None);
    let jobs = harness
        .jobs
        .list(&JobFilter {
            related_entity_type: Some("document".to_owned()),
            related_entity_id: Some(second.id.clone()),
            ..JobFilter::default()
        })
        .await
        .expect("list jobs");
    assert_eq!(jobs.total, 0);
}

#[tokio::test]
async fn list_and_get_hide_deleted_and_paths() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;
    let first = harness
        .service
        .create_document(upload_request(
            "first.pdf",
            PDF_BYTES,
            Some("First"),
            Some("bank-1"),
            false,
        ))
        .await
        .expect("first");
    let second = harness
        .service
        .create_document(upload_request(
            "second.pdf",
            PDF_BYTES,
            Some("Second"),
            Some("bank-1"),
            false,
        ))
        .await
        .expect("second");

    let filtered = harness
        .service
        .list_documents(DocumentFilter {
            q: Some("Second".to_owned()),
            ..DocumentFilter::default()
        })
        .await
        .expect("list");
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].id, second.id);
    let by_bank = harness
        .service
        .list_documents(DocumentFilter {
            bank_id: Some("bank-1".to_owned()),
            status: Some(DocumentStatus::Uploaded),
            ..DocumentFilter::default()
        })
        .await
        .expect("list");
    assert_eq!(by_bank.total, 2);

    harness
        .service
        .delete_document(&first.id)
        .await
        .expect("delete");
    let default_list = harness
        .service
        .list_documents(DocumentFilter::default())
        .await
        .expect("list");
    assert_eq!(default_list.total, 1);
    assert_eq!(default_list.items[0].id, second.id);
    let with_deleted = harness
        .service
        .list_documents(DocumentFilter {
            include_deleted: true,
            ..DocumentFilter::default()
        })
        .await
        .expect("list");
    assert_eq!(with_deleted.total, 2);
    let deleted = with_deleted
        .items
        .iter()
        .find(|item| item.id == first.id)
        .expect("deleted item");
    assert_eq!(deleted.status, DocumentStatus::Cancelled);
    assert!(deleted.deleted_at.is_some());
    assert!(matches!(
        harness.service.get_document(&first.id).await,
        Err(DocumentError::NotFound(_))
    ));
    assert!(matches!(
        harness.service.delete_document(&first.id).await,
        Err(DocumentError::NotFound(_))
    ));

    let queued = harness
        .service
        .create_document(upload_request("queued.pdf", PDF_BYTES, None, None, true))
        .await
        .expect("queued");
    let job_id = queued.latest_job_id.clone().expect("job");
    harness
        .service
        .delete_document(&queued.id)
        .await
        .expect("delete queued");
    let job = harness
        .jobs
        .get(&job_id)
        .await
        .expect("get job")
        .expect("job");
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(job.cancel_requested);
    assert!(job.finished_at.is_some());
}

#[tokio::test]
async fn pages_and_chunks_persist_and_serialize_without_paths() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;
    let view = harness
        .service
        .create_document(upload_request(
            "scan.pdf",
            PDF_BYTES,
            None,
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload");
    let image = harness
        .files
        .save_page_image(b"image-bytes", "png")
        .await
        .expect("save page image");
    assert_eq!(image.mime_type, "image/png");

    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, ocr_confidence, \
          image_relative_path, width, height, char_count, error_message, created_at, updated_at) \
         VALUES ('p1', ?, 1, 'succeeded', 'text', 'Hello page', NULL, ?, 100, 50, 10, NULL, 1, 1)",
    )
    .bind(&view.id)
    .bind(&image.relative_path)
    .execute(harness.database.pool())
    .await
    .expect("insert page 1");
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, ocr_confidence, \
          image_relative_path, width, height, char_count, error_message, created_at, updated_at) \
         VALUES ('p2', ?, 2, 'failed', NULL, NULL, NULL, NULL, NULL, NULL, 0, 'bad scan', 1, 1)",
    )
    .bind(&view.id)
    .execute(harness.database.pool())
    .await
    .expect("insert page 2");
    sqlx::query(
        "INSERT INTO document_chunks \
         (id, document_id, chunk_index, page_numbers_json, content_text, char_start, char_end, \
          content_hash, created_at) \
         VALUES ('c1', ?, 0, '[1]', 'Hello page', 0, 10, 'hash', 1)",
    )
    .bind(&view.id)
    .execute(harness.database.pool())
    .await
    .expect("insert chunk");

    let first_page = harness
        .service
        .list_pages(&view.id, 1, 1)
        .await
        .expect("list pages");
    assert_eq!(first_page.total, 2);
    assert_eq!(first_page.items.len(), 1);
    assert_eq!(first_page.page, 1);
    assert_eq!(first_page.page_size, 1);
    let summary: &DocumentPageView = &first_page.items[0];
    assert_eq!(summary.page_no, 1);
    assert_eq!(summary.status, DocumentPageStatus::Succeeded);
    assert!(summary.has_image);
    let summary_json = serde_json::to_value(summary).expect("serialize summary");
    assert!(summary_json.get("text").is_none());
    assert!(!serde_json::to_string(summary)
        .expect("serialize")
        .contains(&image.relative_path));
    let second_page = harness
        .service
        .list_pages(&view.id, 2, 1)
        .await
        .expect("list pages 2");
    assert_eq!(second_page.items[0].page_no, 2);

    let detail: DocumentPageDetail = harness
        .service
        .get_page(&view.id, 1)
        .await
        .expect("page detail");
    assert_eq!(detail.text.as_deref(), Some("Hello page"));
    assert_eq!(
        detail.image_base64.as_deref(),
        Some(STANDARD.encode(b"image-bytes").as_str())
    );
    assert_eq!(detail.image_mime_type.as_deref(), Some("image/png"));
    let detail_json = serde_json::to_value(&detail).expect("serialize detail");
    assert!(detail_json.get("relative_path").is_none());
    assert!(detail_json.get("stored_filename").is_none());
    assert!(!serde_json::to_string(&detail)
        .expect("serialize")
        .contains(&image.relative_path));
    let failed_detail = harness
        .service
        .get_page(&view.id, 2)
        .await
        .expect("failed detail");
    assert!(failed_detail.image_base64.is_none());
    assert_eq!(failed_detail.error_message.as_deref(), Some("bad scan"));
    assert!(matches!(
        harness.service.get_page(&view.id, 99).await,
        Err(DocumentError::NotFound(_))
    ));
    assert!(matches!(
        harness.service.list_pages("missing", 1, 20).await,
        Err(DocumentError::NotFound(_))
    ));

    let chunks = harness
        .repository
        .list_chunks(&view.id)
        .await
        .expect("chunks");
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].content_text, "Hello page");
    assert_eq!(chunks[0].page_numbers, vec![1]);

    let built_pages = vec![
        page("doc", 1, DocumentPageStatus::Succeeded, Some("abcdéfghij")),
        page(
            "doc",
            2,
            DocumentPageStatus::Failed,
            Some("should not be chunked"),
        ),
        page("doc", 3, DocumentPageStatus::Succeeded, Some("xyz")),
        page("doc", 4, DocumentPageStatus::Succeeded, None),
    ];
    let built = build_page_chunks(&built_pages, 4);
    assert_eq!(built.len(), 4);
    assert_eq!(
        built
            .iter()
            .map(|chunk| (
                chunk.chunk_index,
                chunk.page_numbers.clone(),
                chunk.content_text.as_str(),
                chunk.char_start,
                chunk.char_end
            ))
            .collect::<Vec<_>>(),
        vec![
            (0, vec![1], "abcd", 0, 4),
            (1, vec![1], "éfgh", 4, 8),
            (2, vec![1], "ij", 8, 10),
            (3, vec![3], "xyz", 0, 3),
        ]
    );
    for chunk in &built {
        assert_eq!(
            chunk.content_hash,
            hex::encode(Sha256::digest(chunk.content_text.as_bytes()))
        );
    }
}

#[tokio::test]
async fn triggers_validate_ocr_images_and_force_cancels_active_job() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;
    let document = harness
        .service
        .create_document(upload_request(
            "course.pdf",
            PDF_BYTES,
            None,
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload");

    let first = harness
        .service
        .trigger_parse(
            &document.id,
            DocumentParseRequest {
                force: false,
                force_ocr: true,
                ocr_languages: Some("chi_sim+eng".to_owned()),
            },
        )
        .await
        .expect("trigger parse");
    let first_job = harness
        .jobs
        .get(&first.job_id)
        .await
        .expect("get job")
        .expect("job");
    assert_eq!(first_job.kind, JobKind::DocumentParse);
    assert_eq!(first_job.status, JobStatus::Pending);
    assert_eq!(
        first_job.related_entity_id.as_deref(),
        Some(document.id.as_str())
    );
    assert_eq!(first_job.payload, json!({"document_id": document.id}));
    let queued = harness
        .repository
        .get_document(&document.id, false)
        .await
        .expect("get")
        .expect("document");
    assert_eq!(queued.status, DocumentStatus::Queued);
    assert_eq!(queued.latest_job_id.as_deref(), Some(first.job_id.as_str()));
    let config = queued.parse_config.expect("parse config");
    assert_eq!(config["force_ocr"], json!(true));
    assert_eq!(config["ocr_languages"], json!("chi_sim+eng"));

    assert!(matches!(
        harness
            .service
            .trigger_parse(&document.id, DocumentParseRequest::default())
            .await,
        Err(DocumentError::Conflict(_))
    ));
    let still_first = harness
        .repository
        .get_document(&document.id, false)
        .await
        .expect("get")
        .expect("document");
    assert_eq!(
        still_first.latest_job_id.as_deref(),
        Some(first.job_id.as_str())
    );

    let claimed = harness
        .jobs
        .claim_next("worker-1", now_ms() + 30_000, now_ms())
        .await
        .expect("claim")
        .expect("claimed");
    assert_eq!(claimed.id, first.job_id);
    let second = harness
        .service
        .trigger_parse(
            &document.id,
            DocumentParseRequest {
                force: true,
                force_ocr: false,
                ocr_languages: None,
            },
        )
        .await
        .expect("force parse");
    assert_ne!(second.job_id, first.job_id);
    let old_job = harness
        .jobs
        .get(&first.job_id)
        .await
        .expect("get")
        .expect("old job");
    assert_eq!(old_job.status, JobStatus::Running);
    assert!(old_job.cancel_requested);
    let new_job = harness
        .jobs
        .get(&second.job_id)
        .await
        .expect("get")
        .expect("new job");
    assert_eq!(new_job.status, JobStatus::Pending);
    let latest = harness
        .repository
        .get_document(&document.id, false)
        .await
        .expect("get")
        .expect("document");
    assert_eq!(
        latest.latest_job_id.as_deref(),
        Some(second.job_id.as_str())
    );
    assert_eq!(latest.status, DocumentStatus::Queued);

    let office = harness
        .service
        .create_document(upload_request(
            "sheet.xlsx",
            &xlsx_bytes(),
            None,
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload xlsx");
    assert!(matches!(
        harness
            .service
            .trigger_ocr(&office.id, DocumentOcrRequest::default())
            .await,
        Err(DocumentError::Conflict(_))
    ));
    let office_after = harness
        .repository
        .get_document(&office.id, false)
        .await
        .expect("get")
        .expect("office");
    assert_eq!(office_after.latest_job_id, None);

    let scan = harness
        .service
        .create_document(upload_request(
            "scan.pdf",
            PDF_BYTES,
            None,
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload scan");
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, content_text, image_relative_path, char_count, \
          created_at, updated_at) \
         VALUES ('scan-p1', ?, 1, 'succeeded', 'old text', 'page-1.png', 8, 1, 1)",
    )
    .bind(&scan.id)
    .execute(harness.database.pool())
    .await
    .expect("insert scan page");
    let ocr_job = harness
        .service
        .trigger_ocr(
            &scan.id,
            DocumentOcrRequest {
                force: false,
                ocr_languages: Some("eng".to_owned()),
            },
        )
        .await
        .expect("trigger ocr");
    let ocr_row = harness
        .jobs
        .get(&ocr_job.job_id)
        .await
        .expect("get")
        .expect("ocr job");
    assert_eq!(ocr_row.kind, JobKind::Ocr);
    assert_eq!(ocr_row.payload, json!({"document_id": scan.id}));
    let ocr_document = harness
        .repository
        .get_document(&scan.id, false)
        .await
        .expect("get")
        .expect("scan");
    assert_eq!(
        ocr_document.parse_config.expect("config")["ocr_languages"],
        json!("eng")
    );

    let invalid = harness
        .service
        .create_document(upload_request(
            "invalid.pdf",
            PDF_BYTES,
            None,
            Some("bank-1"),
            false,
        ))
        .await
        .expect("upload invalid");
    assert!(matches!(
        harness
            .service
            .trigger_parse(
                &invalid.id,
                DocumentParseRequest {
                    ocr_languages: Some("eng;rm -rf".to_owned()),
                    ..DocumentParseRequest::default()
                }
            )
            .await,
        Err(DocumentError::Validation(_))
    ));
    let invalid_after = harness
        .repository
        .get_document(&invalid.id, false)
        .await
        .expect("get")
        .expect("invalid");
    assert_eq!(invalid_after.latest_job_id, None);

    let bad_limits = DocumentService::new(
        harness.repository.clone(),
        harness.files.clone(),
        harness.parser.clone(),
        harness.jobs.clone(),
        DocumentLimits {
            chunk_max_chars: 0,
            ..DocumentLimits::default()
        },
    );
    assert!(matches!(
        bad_limits
            .trigger_parse(&invalid.id, DocumentParseRequest::default())
            .await,
        Err(DocumentError::Validation(_))
    ));
}

#[tokio::test]
async fn upload_rejects_soft_deleted_bank() {
    let harness = setup().await;
    create_bank(&harness, "bank-deleted").await;
    sqlx::query("UPDATE question_banks SET deleted_at = 1, status = 'archived' WHERE id = ?")
        .bind("bank-deleted")
        .execute(harness.database.pool())
        .await
        .expect("soft delete bank");
    let before = count_documents(&harness).await;
    let error = harness
        .service
        .create_document(upload_request(
            "doc.pdf",
            PDF_BYTES,
            None,
            Some("bank-deleted"),
            false,
        ))
        .await
        .expect_err("soft-deleted bank must be rejected");
    assert!(matches!(error, DocumentError::NotFound(_)), "{error:?}");
    assert_eq!(count_documents(&harness).await, before);
}
