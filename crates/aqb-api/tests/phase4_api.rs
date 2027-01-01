use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use aqb_api::router;
use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiMessage, AiProbeCheck, AiProbeCheckReport, AiProbeReport,
    AiPromptBuilder, AiService, GenerationPromptInput, KnowledgeExtractionPrompt,
};
use aqb_application::content::ContentService;
use aqb_application::document::{
    DocumentCapabilities, DocumentLimits, DocumentParser, DocumentService, EngineStatus,
    OcrRequest, OcrResult, ParseError, ParseRequest, ParsedDocument,
};
use aqb_application::generation::{GenerationConfig, GenerationService, QuestionGenerationHandler};
use aqb_application::jobs::{JobContext, JobFence, JobHandler, JobOutcomeStatus, JobService};
use aqb_application::repositories::JobRepository;
use aqb_application::Application;
use aqb_common::now_ms;
use aqb_domain::{
    AiProbeStatus, AiTestStatus, AiUsageStatus, JobKind, JobLogLevel, JobStatus, NewJob,
};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::generation::SqliteGenerationRepository;
use aqb_infrastructure::repositories::{SqliteJobRepository, SqliteSettingsRepository};
use aqb_infrastructure::{
    DataPaths, Database, FileDocumentFileStore, FileStorage, SecretApiKeyStore, SecretStore,
    SqliteAiRepository, SqliteDocumentRepository,
};
use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::{tempdir, TempDir};
use tower::ServiceExt;

struct FakeParser {
    limits: DocumentLimits,
}

impl FakeParser {
    fn new(limits: DocumentLimits) -> Self {
        Self { limits }
    }
}

#[async_trait]
impl DocumentParser for FakeParser {
    async fn parse(&self, _request: ParseRequest) -> Result<ParsedDocument, ParseError> {
        Err(ParseError::permanent("fake parser"))
    }

    async fn ocr(&self, _request: OcrRequest) -> Result<OcrResult, ParseError> {
        Err(ParseError::permanent("fake parser"))
    }

    async fn capabilities(&self) -> DocumentCapabilities {
        DocumentCapabilities {
            poppler: EngineStatus {
                available: false,
                version: None,
                message: Some("not installed".to_owned()),
            },
            tesseract: EngineStatus {
                available: false,
                version: None,
                message: Some("not installed".to_owned()),
            },
            ocr_languages: vec!["eng".to_owned()],
            limits: self.limits.clone(),
        }
    }
}

struct FakePromptBuilder;

impl AiPromptBuilder for FakePromptBuilder {
    fn knowledge_extraction_messages(&self, _prompt: &KnowledgeExtractionPrompt) -> Vec<AiMessage> {
        vec![AiMessage::user("knowledge extraction prompt")]
    }

    fn generation_messages(&self, _input: &GenerationPromptInput) -> Vec<AiMessage> {
        vec![AiMessage::user("question generation prompt")]
    }

    fn text_grading_messages(
        &self,
        _prompt: &aqb_application::ai::TextGradingPrompt,
    ) -> Vec<AiMessage> {
        Vec::new()
    }

    fn image_grading_messages(
        &self,
        _prompt: &aqb_application::ai::ImageGradingPrompt,
    ) -> Vec<AiMessage> {
        Vec::new()
    }

    fn image_recognition_messages(
        &self,
        _prompt: &aqb_application::ai::ImageRecognitionPrompt,
    ) -> Vec<AiMessage> {
        Vec::new()
    }

    fn parse_json_object(&self, raw: &str) -> Result<Value, String> {
        serde_json::from_str(raw).map_err(|error| error.to_string())
    }
}

#[derive(Default)]
struct FakeAiClient {
    results: Mutex<VecDeque<String>>,
}

impl FakeAiClient {
    fn push_success(&self, content: &str) {
        self.results.lock().unwrap().push_back(content.to_owned());
    }
}

fn attempt_usage(status: AiUsageStatus, request_type: &str) -> AiAttemptUsage {
    AiAttemptUsage {
        request_type: request_type.to_owned(),
        status,
        request_at: 100,
        response_at: Some(150),
        latency_ms: Some(50),
        http_status: Some(200),
        prompt_tokens: Some(5),
        completion_tokens: Some(3),
        total_tokens: Some(8),
        error_code: None,
        error_message: None,
        upstream_request_id: None,
        metadata: None,
    }
}

fn no_script_error(message: &str) -> AiClientError {
    AiClientError {
        kind: AiClientErrorKind::Configuration,
        message: message.to_owned(),
        retryable: false,
        http_status: None,
        usage: Vec::new(),
    }
}

#[async_trait]
impl AiClient for FakeAiClient {
    async fn list_models(
        &self,
        _connection: &AiConnection,
    ) -> Result<AiListModelsResult, AiClientError> {
        Err(no_script_error("unused"))
    }

    async fn chat(
        &self,
        _connection: &AiConnection,
        _request: AiChatRequest,
    ) -> Result<AiChatResult, AiClientError> {
        let content = self
            .results
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| no_script_error("no scripted AI result"))?;
        Ok(AiChatResult {
            content,
            usage: vec![attempt_usage(AiUsageStatus::Success, "chat")],
        })
    }

    async fn probe(&self, _connection: &AiConnection, _checks: &[AiProbeCheck]) -> AiProbeReport {
        AiProbeReport {
            checks: vec![AiProbeCheckReport {
                check: AiProbeCheck::Connectivity,
                ok: true,
                supported: Some(true),
                error: None,
            }],
            usage: vec![attempt_usage(AiUsageStatus::Success, "probe_connectivity")],
            provider_status: Some(AiTestStatus::Ok),
            provider_message: None,
            model_status: Some(AiProbeStatus::Ok),
            capabilities: Default::default(),
        }
    }
}

struct Harness {
    _temp: TempDir,
    paths: DataPaths,
    database: Database,
    app: Router,
    generations: Arc<GenerationService>,
    job_repo: Arc<SqliteJobRepository>,
    client: Arc<FakeAiClient>,
}

async fn setup() -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let content_repository = Arc::new(SqliteContentRepository::new(database.clone()));
    let content = Arc::new(ContentService::new(
        content_repository.clone(),
        content_repository,
        Arc::new(SpreadsheetQuestionCodec),
    ));
    let document_repository = Arc::new(SqliteDocumentRepository::new(database.clone()));
    let job_repo = Arc::new(SqliteJobRepository::new(database.clone()));
    let limits = DocumentLimits {
        max_file_bytes: 1024,
        max_image_bytes: 1024,
        max_request_bytes: 2048,
        ..DocumentLimits::default()
    };
    let documents = Arc::new(DocumentService::new(
        document_repository.clone(),
        Arc::new(FileDocumentFileStore::new(FileStorage::new(paths.clone()))),
        Arc::new(FakeParser::new(limits.clone())),
        job_repo.clone(),
        limits,
    ));
    let secrets = Arc::new(SecretStore::open(&paths).expect("secrets"));
    let key_store = Arc::new(SecretApiKeyStore::new(secrets));
    let ai_repository = Arc::new(SqliteAiRepository::new(database.clone()));
    let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
    let client = Arc::new(FakeAiClient::default());
    let ai = Arc::new(AiService::new(
        ai_repository,
        settings,
        key_store,
        client.clone(),
    ));
    let generation_repository = Arc::new(SqliteGenerationRepository::new(database.clone()));
    let generations = Arc::new(GenerationService::new(
        generation_repository,
        content.clone(),
        document_repository,
        ai.clone(),
        Arc::new(FakePromptBuilder),
        client.clone(),
        GenerationConfig::default(),
    ));
    let jobs = Arc::new(JobService::new(job_repo.clone()));
    let application = Arc::new(
        Application::with_storage(Arc::new(database.clone()))
            .with_content(content)
            .with_documents(documents)
            .with_ai(ai)
            .with_generations(generations.clone())
            .with_jobs(jobs),
    );
    Harness {
        _temp: temp,
        paths,
        database,
        app: router(application),
        generations,
        job_repo,
        client,
    }
}

async fn send_bytes(
    app: &Router,
    method: Method,
    path: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let request = builder
        .body(Body::from(body.to_vec()))
        .expect("request must build");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("response body must be readable")
        .to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!("response must be JSON: {error}; status={status}; bytes={bytes:?}")
    });
    (status, headers, json)
}

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    match body {
        Some(body) => {
            let bytes = serde_json::to_vec(&body).expect("serialize request body");
            send_bytes(app, method, path, Some("application/json"), &bytes).await
        }
        None => send_bytes(app, method, path, None, &[]).await,
    }
}

fn assert_request_id(headers: &HeaderMap, body: &Value) {
    let header_id = headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .expect("response must carry x-request-id");
    assert_eq!(body["request_id"], header_id);
}

fn assert_error_envelope(
    status: StatusCode,
    headers: &HeaderMap,
    body: &Value,
    expected_status: StatusCode,
    expected_code: i64,
) {
    assert_eq!(status, expected_status, "body: {body}");
    assert_eq!(body["code"], expected_code, "body: {body}");
    assert!(body["data"].is_null(), "body: {body}");
    assert!(
        !body["message"]
            .as_str()
            .expect("error message must be text")
            .is_empty(),
        "body: {body}"
    );
    assert_request_id(headers, body);
}

fn id_of(body: &Value) -> String {
    body["data"]["id"]
        .as_str()
        .expect("response must contain data.id")
        .to_owned()
}

fn assert_no_secret(body: &Value, marker: &str) {
    let serialized = serde_json::to_string(body).expect("serialize response");
    assert!(
        !serialized.contains(marker),
        "response leaked marker {marker}: {serialized}"
    );
}

fn pdf_base64() -> String {
    STANDARD.encode(b"%PDF-1.4\nhello")
}

async fn seed_bank(harness: &Harness, bank_id: &str) {
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES (?, ?, 0, 'active', 1, 1)",
    )
    .bind(bank_id)
    .bind(format!("Bank {bank_id}"))
    .execute(harness.database.pool())
    .await
    .expect("insert bank");
}

async fn seed_document(harness: &Harness, document_id: &str, page_count: i64) {
    sqlx::query(
        "INSERT INTO documents \
         (id, bank_id, title, original_filename, stored_filename, relative_path, file_ext, \
          mime_type, size_bytes, sha256, status, page_count, parsed_page_count, ocr_page_count, \
          created_at, updated_at) \
         VALUES (?, 'bank-1', ?, ?, ?, ?, 'pdf', 'application/pdf', 10, 'seed', 'parsed', ?, ?, 0, \
                 1, 1)",
    )
    .bind(document_id)
    .bind(format!("Doc {document_id}"))
    .bind(format!("{document_id}.pdf"))
    .bind(format!("{document_id}.pdf"))
    .bind(format!("documents/{document_id}.pdf"))
    .bind(page_count)
    .bind(page_count)
    .execute(harness.database.pool())
    .await
    .expect("insert document");
}

async fn seed_page(harness: &Harness, document_id: &str, page_no: i64, text: &str) {
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, char_count, \
          created_at, updated_at) \
         VALUES (?, ?, ?, 'succeeded', 'text', ?, ?, 1, 1)",
    )
    .bind(format!("{document_id}-page-{page_no}"))
    .bind(document_id)
    .bind(page_no)
    .bind(text)
    .bind(text.chars().count() as i64)
    .execute(harness.database.pool())
    .await
    .expect("insert page");
}

async fn seed_chunk(
    harness: &Harness,
    document_id: &str,
    chunk_index: i64,
    page_numbers: &[i64],
    text: &str,
) {
    sqlx::query(
        "INSERT INTO document_chunks \
         (id, document_id, chunk_index, page_numbers_json, content_text, char_start, char_end, \
          content_hash, created_at) \
         VALUES (?, ?, ?, ?, ?, 0, ?, 'seed', 1)",
    )
    .bind(format!("{document_id}-chunk-{chunk_index}"))
    .bind(document_id)
    .bind(chunk_index)
    .bind(json!(page_numbers).to_string())
    .bind(text)
    .bind(text.chars().count() as i64)
    .execute(harness.database.pool())
    .await
    .expect("insert chunk");
}

async fn seed_knowledge_point(
    harness: &Harness,
    id: &str,
    bank_id: &str,
    name: &str,
    source_document_id: &str,
    source_pages: &[i64],
) {
    sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, name, origin, source_document_id, source_page_numbers_json, status, \
          sort_order, created_at, updated_at) \
         VALUES (?, ?, ?, 'manual', ?, ?, 'active', 0, 1, 1)",
    )
    .bind(id)
    .bind(bank_id)
    .bind(name)
    .bind(source_document_id)
    .bind(json!(source_pages).to_string())
    .execute(harness.database.pool())
    .await
    .expect("insert knowledge point");
}

fn valid_candidates(count: usize, kp_id: &str) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "type": "single_choice",
                "stem": format!("Generated question {}", index + 1),
                "options": [{"key": "A", "text": "Option A"}, {"key": "B", "text": "Option B"}],
                "answer_json": "A",
                "reference_answer": null,
                "explanation": "generated explanation",
                "difficulty": "medium",
                "default_score": 1.0,
                "scoring_rubric": [],
                "knowledge_point_ids": [kp_id],
                "page_numbers": [1],
                "source_excerpt": "generated excerpt",
            })
        })
        .collect()
}

async fn run_next_generation(harness: &Harness) {
    let job = harness
        .job_repo
        .claim_next("api-worker", now_ms() + 60_000, now_ms())
        .await
        .expect("claim")
        .expect("pending job");
    let ctx = JobContext::new(
        JobFence {
            job_id: job.id.clone(),
            worker_id: "api-worker".to_owned(),
            attempt: job.attempt,
        },
        harness.job_repo.clone(),
        Arc::new(AtomicBool::new(false)),
    );
    let outcome = QuestionGenerationHandler::new(harness.generations.clone())
        .handle(&job, &ctx)
        .await
        .expect("generation handler");
    assert_eq!(outcome.status, JobOutcomeStatus::Succeeded);
    harness
        .job_repo
        .complete(
            &job.id,
            "api-worker",
            job.attempt,
            JobStatus::Succeeded,
            outcome.result.as_ref(),
            now_ms(),
        )
        .await
        .expect("complete job");
}

async fn create_provider_and_model(
    harness: &Harness,
    provider_name: &str,
    api_key: Option<&str>,
) -> (String, String) {
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/providers",
        Some(json!({
            "name": provider_name,
            "base_url": "http://localhost:1234/v1",
            "api_key": api_key,
            "timeout_seconds": 30.0,
            "max_retries": 0,
            "custom_headers": {},
            "enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let provider_id = id_of(&body);
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/models",
        Some(json!({
            "provider_id": provider_id,
            "model_name": "test-model",
            "display_name": "Test Model",
            "enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let model_id = id_of(&body);
    (provider_id, model_id)
}

async fn bind_generation_model(harness: &Harness, model_id: &str, bind_extraction: bool) {
    let mut bindings = serde_json::Map::new();
    bindings.insert("question_generation".to_owned(), json!(model_id));
    if bind_extraction {
        bindings.insert("knowledge_extraction".to_owned(), json!(model_id));
    }
    let (status, _headers, body) = send(
        &harness.app,
        Method::PUT,
        "/api/v1/ai/bindings",
        Some(json!({"bindings": bindings})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
}

#[tokio::test]
async fn documents_api_upload_list_pages_capabilities_and_errors() {
    let harness = setup().await;
    seed_bank(&harness, "bank-1").await;

    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "doc1.pdf",
            "content_base64": pdf_base64(),
            "title": "Doc One",
            "bank_id": "bank-1",
            "auto_parse": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    assert_request_id(&headers, &body);
    let doc1 = id_of(&body);
    assert_no_secret(&body, "stored_filename");
    assert_no_secret(&body, "relative_path");

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "doc2.pdf",
            "content_base64": pdf_base64(),
            "bank_id": "bank-1",
            "auto_parse": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let doc2 = id_of(&body);
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "doc3.pdf",
            "content_base64": pdf_base64(),
            "bank_id": "bank-1",
            "auto_parse": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let doc3 = id_of(&body);

    std::fs::write(harness.paths.pages_dir().join("image.png"), b"fake-png")
        .expect("write page image");
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, ocr_confidence, \
          image_relative_path, char_count, created_at, updated_at) \
         VALUES (?, ?, 1, 'succeeded', 'ocr', 'Page one text', 0.9, 'image.png', 13, 1, 1)",
    )
    .bind(format!("{doc2}-page-1"))
    .bind(&doc2)
    .execute(harness.database.pool())
    .await
    .expect("insert page");

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/documents/{doc1}/parse"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "body: {body}");
    assert!(body["data"]["job_id"].is_string());
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/documents/{doc2}/ocr"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "body: {body}");
    assert!(body["data"]["job_id"].is_string());

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/documents?bank_id=bank-1&page=1&page_size=10",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(3));
    assert_eq!(body["data"]["items"].as_array().expect("items").len(), 3);
    let serialized = serde_json::to_string(&body).expect("serialize list");
    assert!(!serialized.contains("stored_filename"));
    assert!(!serialized.contains("relative_path"));

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/documents/{doc1}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["id"], json!(doc1));
    let serialized = serde_json::to_string(&body).expect("serialize detail");
    assert!(!serialized.contains("stored_filename"));
    assert!(!serialized.contains("relative_path"));

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/documents/{doc2}/pages?page=1&page_size=10"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(1));
    assert_eq!(body["data"]["items"][0]["page_no"], json!(1));
    assert_eq!(body["data"]["items"][0]["has_image"], json!(true));
    let serialized = serde_json::to_string(&body).expect("serialize pages");
    assert!(!serialized.contains("image.png"));

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/documents/{doc2}/pages/1"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["text"], json!("Page one text"));
    assert_eq!(
        body["data"]["image_base64"],
        json!(STANDARD.encode(b"fake-png"))
    );
    assert_eq!(body["data"]["image_mime_type"], json!("image/png"));
    assert_no_secret(&body, "image.png");

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/documents/capabilities",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["poppler"]["available"], json!(false));
    assert_eq!(body["data"]["tesseract"]["available"], json!(false));
    assert_eq!(body["data"]["limits"]["max_file_bytes"], json!(1024));

    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "bad.pdf",
            "content_base64": "@@@@",
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNPROCESSABLE_ENTITY,
        42200,
    );
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "bad.exe",
            "content_base64": STANDARD.encode(b"hello"),
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        41501,
    );
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "missing-bank.pdf",
            "content_base64": pdf_base64(),
            "bank_id": "missing-bank",
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "big.pdf",
            "content_base64": "A".repeat(3000),
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::PAYLOAD_TOO_LARGE,
        41301,
    );

    let (status, _headers, body) = send(
        &harness.app,
        Method::DELETE,
        &format!("/api/v1/documents/{doc3}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], json!(true));
    let (status, headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/documents/{doc3}"),
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);
}

#[tokio::test]
async fn jobs_api_list_get_logs_cancel_and_payload_hidden() {
    let harness = setup().await;
    let job1 = harness
        .job_repo
        .enqueue(&NewJob::new(
            JobKind::DocumentParse,
            json!({
                "document_id": "secret-document-id",
                "SECRET_PAYLOAD_MARKER": "hidden"
            }),
        ))
        .await
        .expect("enqueue first job");
    let job2 = harness
        .job_repo
        .enqueue(&NewJob::new(
            JobKind::QuestionGeneration,
            json!({"generation_id": "secret-generation-id"}),
        ))
        .await
        .expect("enqueue second job");
    harness
        .job_repo
        .append_log(
            &job1.id,
            JobLogLevel::Info,
            "safe log message",
            Some(&json!({"safe": true})),
            now_ms(),
        )
        .await
        .expect("append log");

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/jobs?kind=document_parse&status=pending&page=1&page_size=1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(1));
    assert_eq!(body["data"]["items"][0]["id"], json!(job1.id));
    assert!(body["data"]["items"][0].get("payload").is_none());
    assert_no_secret(&body, "SECRET_PAYLOAD_MARKER");
    assert_no_secret(&body, "secret-document-id");

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/jobs?page=1&page_size=1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(2));
    assert_eq!(body["data"]["items"].as_array().expect("items").len(), 1);
    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/jobs?page=2&page_size=1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["page"], json!(2));
    assert_eq!(body["data"]["items"].as_array().expect("items").len(), 1);

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/jobs/{}", job1.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["id"], json!(job1.id));
    assert_eq!(body["data"]["kind"], json!("document_parse"));
    assert_eq!(body["data"]["status"], json!("pending"));
    assert!(body["data"].get("payload").is_none());
    assert_no_secret(&body, "SECRET_PAYLOAD_MARKER");

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/jobs/{}/logs?page=1&page_size=10", job1.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(1));
    assert_eq!(
        body["data"]["items"][0]["message"],
        json!("safe log message")
    );
    assert_eq!(body["data"]["items"][0]["details"]["safe"], json!(true));

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/jobs/{}/cancel", job1.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["status"], json!("cancelled"));
    assert_eq!(body["data"]["cancel_requested"], json!(true));
    assert!(body["data"].get("payload").is_none());

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/jobs/{}", job2.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["status"], json!("pending"));

    let (status, headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/jobs/does-not-exist",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/jobs/does-not-exist/cancel",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);
    let (status, headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/jobs?kind=not-a-kind",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);
}

#[tokio::test]
async fn providers_api_key_never_returned_and_bindings_force_delete() {
    let harness = setup().await;
    let secret_key = "sk-super-secret-value";
    let (provider_id, model_id) =
        create_provider_and_model(&harness, "Local", Some(secret_key)).await;
    let (status, _headers, body) =
        send(&harness.app, Method::GET, "/api/v1/ai/providers", None).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"].as_array().expect("providers").len(), 1);
    assert_eq!(body["data"][0]["id"], json!(provider_id));
    assert_no_secret(&body, secret_key);
    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/ai/models?provider_id={provider_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"].as_array().expect("models").len(), 1);
    assert_eq!(body["data"][0]["id"], json!(model_id));
    assert_no_secret(&body, secret_key);
    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/ai/models/{model_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["id"], json!(model_id));
    assert_no_secret(&body, secret_key);
    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/ai/providers/{provider_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["has_api_key"], json!(true));
    assert_eq!(body["data"]["api_key_hint"], json!("alue"));
    assert_no_secret(&body, secret_key);

    let (status, _headers, body) = send(
        &harness.app,
        Method::PUT,
        &format!("/api/v1/ai/providers/{provider_id}"),
        Some(json!({
            "name": "Local Renamed",
            "base_url": "http://localhost:1234/v1",
            "api_key": null,
            "clear_api_key": false,
            "timeout_seconds": 45.0,
            "max_retries": 1,
            "custom_headers": {"X-Test": "1"},
            "enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["name"], json!("Local Renamed"));
    assert_no_secret(&body, secret_key);

    let (status, _headers, body) = send(
        &harness.app,
        Method::PUT,
        &format!("/api/v1/ai/models/{model_id}"),
        Some(json!({
            "model_name": "test-model",
            "display_name": "Test Model",
            "context_window": 4096,
            "max_output_tokens": 1024,
            "default_temperature": 0.7,
            "capabilities": null,
            "enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["model_name"], json!("test-model"));

    bind_generation_model(&harness, &model_id, false).await;
    let (status, _headers, body) =
        send(&harness.app, Method::GET, "/api/v1/ai/bindings", None).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(
        body["data"]["bindings"]["question_generation"],
        json!(model_id)
    );
    assert_eq!(body["data"]["models"][0]["id"], json!(model_id));

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/ai/providers/{provider_id}/test"),
        Some(json!({"model_id": model_id, "checks": ["connectivity"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["checks"][0]["check"], json!("connectivity"));
    assert_eq!(body["data"]["provider"]["last_test_status"], json!("ok"));
    assert_eq!(body["data"]["model"]["last_probe_status"], json!("ok"));
    assert_no_secret(&body, secret_key);

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/ai/usage?provider_id={provider_id}&page=1&page_size=10"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert!(body["data"]["total"].as_i64().expect("total") >= 1);
    assert_eq!(
        body["data"]["items"][0]["request_type"],
        json!("probe_connectivity")
    );
    assert_no_secret(&body, secret_key);

    let (status, _headers, body) = send(
        &harness.app,
        Method::PUT,
        "/api/v1/ai/bindings",
        Some(json!({"bindings": {"document_analysis": "whatever"}})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "body: {body}");
    assert_eq!(body["code"], json!(42200));

    let (status, headers, body) = send(
        &harness.app,
        Method::DELETE,
        &format!("/api/v1/ai/models/{model_id}"),
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40905);
    assert_no_secret(&body, secret_key);
    let (status, headers, body) = send(
        &harness.app,
        Method::DELETE,
        &format!("/api/v1/ai/providers/{provider_id}"),
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40905);
    assert_no_secret(&body, secret_key);

    let (status, _headers, body) = send(
        &harness.app,
        Method::DELETE,
        &format!("/api/v1/ai/models/{model_id}?force=true"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], json!(true));
    let (status, _headers, body) =
        send(&harness.app, Method::GET, "/api/v1/ai/bindings", None).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["bindings"]["question_generation"], Value::Null);

    let (second_provider, second_model) = create_provider_and_model(&harness, "Second", None).await;
    bind_generation_model(&harness, &second_model, false).await;
    let (status, _headers, body) = send(
        &harness.app,
        Method::DELETE,
        &format!("/api/v1/ai/providers/{second_provider}?force=true"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], json!(true));
    let (status, _headers, body) =
        send(&harness.app, Method::GET, "/api/v1/ai/bindings", None).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["bindings"]["question_generation"], Value::Null);
}

#[tokio::test]
async fn generation_api_create_idempotent_list_detail_and_review() {
    let harness = setup().await;
    seed_bank(&harness, "bank-1").await;
    seed_document(&harness, "doc-1", 1).await;
    seed_page(&harness, "doc-1", 1, "Page one").await;
    seed_chunk(&harness, "doc-1", 0, &[1], "Chunk one").await;
    seed_knowledge_point(&harness, "kp-1", "bank-1", "KP One", "doc-1", &[1]).await;
    let (_provider_id, model_id) = create_provider_and_model(&harness, "Local", None).await;
    bind_generation_model(&harness, &model_id, true).await;

    let request = json!({
        "bank_id": "bank-1",
        "knowledge_point_ids": ["kp-1"],
        "count": 2,
        "idempotency_key": "api-key-1"
    });
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/generations",
        Some(request.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "body: {body}");
    assert_eq!(body["data"]["created"], json!(true));
    let generation_id = body["data"]["generation_id"]
        .as_str()
        .expect("generation id")
        .to_owned();
    let job_id = body["data"]["job_id"].as_str().expect("job id").to_owned();
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/generations",
        Some(request),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "body: {body}");
    assert_eq!(body["data"]["created"], json!(false));
    assert_eq!(body["data"]["generation_id"], json!(generation_id));
    assert_eq!(body["data"]["job_id"], json!(job_id));
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/generations",
        Some(json!({
            "bank_id": "bank-1",
            "knowledge_point_ids": ["kp-1"],
            "count": 3,
            "idempotency_key": "api-key-1"
        })),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/ai/generations?task_type=question_generation&status=pending&page=1&page_size=10",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(1));
    assert_eq!(body["data"]["items"][0]["id"], json!(generation_id));

    harness.client.push_success(
        &json!({
            "questions": valid_candidates(2, "kp-1"),
            "raw_response_marker": "SECRET_AI_RAW"
        })
        .to_string(),
    );
    run_next_generation(&harness).await;

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/ai/generations/{generation_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["id"], json!(generation_id));
    assert_eq!(body["data"]["status"], json!("succeeded"));
    assert_eq!(body["data"]["result"]["generated"], json!(2));
    assert_eq!(body["data"]["counts"]["total"], json!(2));
    assert_eq!(body["data"]["counts"]["pending_review"], json!(2));
    assert_eq!(body["data"]["job"]["id"], json!(job_id));
    assert!(body["data"]["job"].get("payload").is_none());
    assert_eq!(body["data"]["items"].as_array().expect("items").len(), 2);
    let question_one = body["data"]["items"][0]["question_id"]
        .as_str()
        .expect("question one")
        .to_owned();
    let question_two = body["data"]["items"][1]["question_id"]
        .as_str()
        .expect("question two")
        .to_owned();
    assert_eq!(
        body["data"]["items"][0]["review_status"],
        json!("pending_review")
    );
    assert!(body["data"]["items"][0]["question_snapshot"]["stem"].is_string());
    let serialized = serde_json::to_string(&body).expect("serialize detail");
    assert!(!serialized.contains("SECRET_AI_RAW"));
    assert!(!serialized.contains("\"payload\""));

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/questions?bank_id=bank-1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(0));
    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/questions?bank_id=bank-1&review_status=all",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(2));

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/questions/{question_one}/review"),
        Some(json!({"expected_revision": 1, "action": "confirm"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["review_status"], json!("approved"));
    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        &format!("/api/v1/questions/{question_one}/reviews"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"].as_array().expect("reviews").len(), 1);
    assert_eq!(body["data"][0]["action"], json!("confirm"));
    assert_eq!(body["data"][0]["to_status"], json!("approved"));

    let (status, _headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/questions?bank_id=bank-1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], json!(1));

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/ai/generations/{generation_id}/confirm"),
        Some(json!({"question_ids": [question_one, "missing-question"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["approved"], json!(0));
    assert_eq!(body["data"]["rejected"], json!(0));
    assert_eq!(
        body["data"]["skipped"].as_array().expect("skipped").len(),
        2
    );
    assert_eq!(body["data"]["counts"]["total"], json!(2));
    assert_eq!(body["data"]["counts"]["approved"], json!(1));
    assert_eq!(body["data"]["counts"]["pending_review"], json!(1));

    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/ai/generations/{generation_id}/confirm"),
        Some(json!({"question_ids": [question_two], "all": true})),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNPROCESSABLE_ENTITY,
        42200,
    );
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/ai/generations/{generation_id}/reject"),
        Some(json!({"question_ids": [question_two]})),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNPROCESSABLE_ENTITY,
        42200,
    );
    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        &format!("/api/v1/ai/generations/{generation_id}/reject"),
        Some(json!({"question_ids": [question_two], "reason": "not good"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["rejected"], json!(1));
    assert_eq!(body["data"]["approved"], json!(0));
    assert_eq!(body["data"]["counts"]["pending_review"], json!(0));
    assert_eq!(body["data"]["counts"]["approved"], json!(1));
    assert_eq!(body["data"]["counts"]["rejected"], json!(1));

    let (status, _headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/knowledge-extractions",
        Some(json!({"bank_id": "bank-1", "document_id": "doc-1"})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "body: {body}");
    assert_eq!(body["data"]["created"], json!(true));
    assert!(body["data"]["generation_id"].is_string());
    assert!(body["data"]["job_id"].is_string());
}

#[tokio::test]
async fn phase4_error_envelope_and_status_mapping() {
    let harness = setup().await;
    seed_bank(&harness, "bank-1").await;
    seed_document(&harness, "doc-1", 1).await;
    seed_knowledge_point(&harness, "kp-1", "bank-1", "KP One", "doc-1", &[1]).await;

    let (status, headers, body) = send_bytes(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some("application/json"),
        b"{bad",
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);
    let (status, headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/documents?page=abc",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);
    let (status, headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/documents/doc-1/pages/not-a-number",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);

    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "big.pdf",
            "content_base64": "A".repeat(3000),
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::PAYLOAD_TOO_LARGE,
        41301,
    );
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "bad.exe",
            "content_base64": STANDARD.encode(b"hello"),
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        41501,
    );
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/documents",
        Some(json!({
            "filename": "bad.pdf",
            "content_base64": "@@@@",
            "auto_parse": false
        })),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNPROCESSABLE_ENTITY,
        42200,
    );
    let (status, headers, body) = send(
        &harness.app,
        Method::GET,
        "/api/v1/documents/missing-document",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);

    let (status, _headers, _body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/question-banks",
        Some(json!({"name": "Duplicate Bank"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/question-banks",
        Some(json!({"name": "Duplicate Bank"})),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, headers, body) = send(
        &harness.app,
        Method::POST,
        "/api/v1/ai/generations",
        Some(json!({
            "bank_id": "bank-1",
            "knowledge_point_ids": ["kp-1"],
            "count": 1
        })),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40905);

    let empty = router(Arc::new(Application::new()));
    let (status, headers, body) = send(&empty, Method::GET, "/api/v1/jobs", None).await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::SERVICE_UNAVAILABLE,
        50301,
    );
}
