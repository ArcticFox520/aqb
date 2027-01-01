use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiMessage, AiProbeCheck, AiProbeCheckReport, AiProbeReport,
    AiPromptBuilder, AiService, AiUsageFilter, CreateModel, CreateProvider, GenerationPromptInput,
    KnowledgeExtractionPrompt,
};
use aqb_application::content::{ContentService, ReviewQuestion};
use aqb_application::document::{
    CreateDocument, DocumentCapabilities, DocumentFilter, DocumentLimits, DocumentOcrRequest,
    DocumentParseRequest, DocumentParser, DocumentService, EngineStatus, OcrRequest, OcrResult,
    ParseError, ParseRequest, ParsedDocument,
};
use aqb_application::generation::{
    CreateGeneration, CreateKnowledgeExtraction, GenerationConfig, GenerationFilter,
    GenerationService, QuestionGenerationHandler,
};
use aqb_application::jobs::{
    JobContext, JobFence, JobFilter, JobHandler, JobOutcomeStatus, JobService,
};
use aqb_application::repositories::JobRepository;
use aqb_application::Application;
use aqb_common::{now_ms, ErrorCode};
use aqb_desktop_lib::commands_ai::{
    confirm_generation_for, create_ai_model_for, create_ai_provider_for, create_generation_for,
    create_knowledge_extraction_for, delete_ai_model_for, delete_ai_provider_for,
    get_ai_bindings_for, get_ai_provider_for, get_generation_for, list_ai_models_for,
    list_ai_providers_for, list_ai_usage_for, list_generations_for, list_question_reviews_for,
    reject_generation_for, review_question_for, set_ai_bindings_for, test_ai_provider_for,
    GenerationReviewInput,
};
use aqb_desktop_lib::commands_documents::{
    create_document_for, document_capabilities_for, get_document_for, get_document_page_for,
    list_document_pages_for, list_documents_for, ocr_document_for, parse_document_for,
};
use aqb_desktop_lib::commands_jobs::{
    cancel_job_for, get_job_for, list_job_logs_for, list_jobs_for,
};
use aqb_domain::content::{ReviewAction, ReviewStatus};
use aqb_domain::{
    AiProbeStatus, AiTestStatus, AiUsageStatus, GenerationStatus, GenerationTaskType, JobKind,
    JobLogLevel, JobStatus, NewJob,
};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::generation::SqliteGenerationRepository;
use aqb_infrastructure::repositories::{SqliteJobRepository, SqliteSettingsRepository};
use aqb_infrastructure::{
    DataPaths, Database, FileDocumentFileStore, FileStorage, SecretApiKeyStore, SecretStore,
    SqliteAiRepository, SqliteDocumentRepository,
};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use tempfile::{tempdir, TempDir};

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
    application: Arc<Application>,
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
    let limits = DocumentLimits::default();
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
        application,
        generations,
        job_repo,
        client,
    }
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

async fn seed_document(harness: &Harness, document_id: &str) {
    sqlx::query(
        "INSERT INTO documents \
         (id, bank_id, title, original_filename, stored_filename, relative_path, file_ext, \
          mime_type, size_bytes, sha256, status, page_count, parsed_page_count, ocr_page_count, \
          created_at, updated_at) \
         VALUES (?, 'bank-1', ?, ?, ?, ?, 'pdf', 'application/pdf', 10, 'seed', 'parsed', 1, 1, 0, \
                 1, 1)",
    )
    .bind(document_id)
    .bind(format!("Doc {document_id}"))
    .bind(format!("{document_id}.pdf"))
    .bind(format!("{document_id}.pdf"))
    .bind(format!("documents/{document_id}.pdf"))
    .execute(harness.database.pool())
    .await
    .expect("insert document");
}

async fn seed_page(harness: &Harness, document_id: &str) {
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, char_count, \
          created_at, updated_at) \
         VALUES (?, ?, 1, 'succeeded', 'text', 'Page one', 8, 1, 1)",
    )
    .bind(format!("{document_id}-page-1"))
    .bind(document_id)
    .execute(harness.database.pool())
    .await
    .expect("insert page");
}

async fn seed_chunk(harness: &Harness, document_id: &str) {
    sqlx::query(
        "INSERT INTO document_chunks \
         (id, document_id, chunk_index, page_numbers_json, content_text, char_start, char_end, \
          content_hash, created_at) \
         VALUES (?, ?, 0, '[1]', 'Chunk one', 0, 9, 'seed', 1)",
    )
    .bind(format!("{document_id}-chunk-0"))
    .bind(document_id)
    .execute(harness.database.pool())
    .await
    .expect("insert chunk");
}

async fn seed_knowledge_point(harness: &Harness, id: &str, bank_id: &str, document_id: &str) {
    sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, name, origin, source_document_id, source_page_numbers_json, status, \
          sort_order, created_at, updated_at) \
         VALUES (?, ?, ?, 'manual', ?, '[1]', 'active', 0, 1, 1)",
    )
    .bind(id)
    .bind(bank_id)
    .bind(format!("KP {id}"))
    .bind(document_id)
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

async fn create_provider_and_model(
    harness: &Harness,
    provider_name: &str,
    api_key: Option<&str>,
    bind_extraction: bool,
) -> (
    aqb_application::ai::AiProviderView,
    aqb_application::ai::AiModelView,
) {
    let provider = create_ai_provider_for(
        &harness.application,
        CreateProvider {
            name: provider_name.to_owned(),
            base_url: "http://localhost:1234/v1".to_owned(),
            api_key: api_key.map(str::to_owned),
            timeout_seconds: 30.0,
            max_retries: 0,
            custom_headers: BTreeMap::new(),
            enabled: true,
        },
    )
    .await
    .expect("create provider");
    let model = create_ai_model_for(
        &harness.application,
        CreateModel {
            provider_id: provider.id.clone(),
            model_name: "test-model".to_owned(),
            display_name: Some("Test Model".to_owned()),
            context_window: Some(4096),
            max_output_tokens: Some(1024),
            default_temperature: Some(0.7),
            capabilities: BTreeMap::new(),
            enabled: true,
        },
    )
    .await
    .expect("create model");
    let mut bindings = BTreeMap::new();
    bindings.insert("question_generation".to_owned(), Some(model.id.clone()));
    if bind_extraction {
        bindings.insert("knowledge_extraction".to_owned(), Some(model.id.clone()));
    }
    set_ai_bindings_for(&harness.application, bindings)
        .await
        .expect("bind model");
    (provider, model)
}

async fn run_next_generation(harness: &Harness) {
    let job = harness
        .job_repo
        .claim_next("desktop-worker", now_ms() + 60_000, now_ms())
        .await
        .expect("claim")
        .expect("pending job");
    let ctx = JobContext::new(
        JobFence {
            job_id: job.id.clone(),
            worker_id: "desktop-worker".to_owned(),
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
            "desktop-worker",
            job.attempt,
            JobStatus::Succeeded,
            outcome.result.as_ref(),
            now_ms(),
        )
        .await
        .expect("complete job");
}

#[test]
fn document_commands_upload_get_pages_and_no_paths() {
    tauri::async_runtime::block_on(async {
        let harness = setup().await;
        seed_bank(&harness, "bank-1").await;
        let created = create_document_for(
            &harness.application,
            CreateDocument {
                filename: "desktop.pdf".to_owned(),
                content_base64: pdf_base64(),
                title: Some("Desktop document".to_owned()),
                bank_id: Some("bank-1".to_owned()),
                auto_parse: false,
            },
        )
        .await
        .expect("create document");
        let serialized = serde_json::to_string(&created).expect("serialize document");
        assert!(!serialized.contains("stored_filename"));
        assert!(!serialized.contains("relative_path"));

        let page = list_documents_for(
            &harness.application,
            DocumentFilter {
                bank_id: Some("bank-1".to_owned()),
                ..DocumentFilter::default()
            },
        )
        .await
        .expect("list documents");
        assert_eq!(page.total, 1);
        let detail = get_document_for(&harness.application, &created.id)
            .await
            .expect("get document");
        assert_eq!(detail.id, created.id);
        assert!(!serde_json::to_string(&detail)
            .expect("serialize detail")
            .contains("stored_filename"));

        std::fs::write(harness.paths.pages_dir().join("image.png"), b"fake-png")
            .expect("write page image");
        sqlx::query(
            "INSERT INTO document_pages \
             (id, document_id, page_no, status, extraction_method, content_text, ocr_confidence, \
              image_relative_path, char_count, created_at, updated_at) \
             VALUES (?, ?, 1, 'succeeded', 'ocr', 'Page one text', 0.9, 'image.png', 13, 1, 1)",
        )
        .bind(format!("{}-page-1", created.id))
        .bind(&created.id)
        .execute(harness.database.pool())
        .await
        .expect("insert page");

        let capabilities = document_capabilities_for(&harness.application)
            .await
            .expect("capabilities");
        assert!(!capabilities.poppler.available);
        assert!(!capabilities.tesseract.available);

        let pages = list_document_pages_for(&harness.application, &created.id, 1, 10)
            .await
            .expect("list pages");
        assert_eq!(pages.total, 1);
        assert!(pages.items[0].has_image);
        assert!(!serde_json::to_string(&pages)
            .expect("serialize pages")
            .contains("image.png"));

        let page_detail = get_document_page_for(&harness.application, &created.id, 1)
            .await
            .expect("page detail");
        assert_eq!(page_detail.text.as_deref(), Some("Page one text"));
        let expected_image = STANDARD.encode(b"fake-png");
        assert_eq!(
            page_detail.image_base64.as_deref(),
            Some(expected_image.as_str())
        );
        assert_eq!(page_detail.image_mime_type.as_deref(), Some("image/png"));
        assert!(!serde_json::to_string(&page_detail)
            .expect("serialize page detail")
            .contains("image.png"));

        let ocr_job = ocr_document_for(
            &harness.application,
            &created.id,
            DocumentOcrRequest::default(),
        )
        .await
        .expect("ocr trigger");
        assert!(!ocr_job.job_id.is_empty());
        let parse_job = parse_document_for(
            &harness.application,
            &created.id,
            DocumentParseRequest {
                force: true,
                ..DocumentParseRequest::default()
            },
        )
        .await
        .expect("parse trigger");
        assert!(!parse_job.job_id.is_empty());
        assert_ne!(parse_job.job_id, ocr_job.job_id);

        let missing = get_document_for(&harness.application, "missing-document")
            .await
            .expect_err("missing document");
        assert_eq!(missing.code, ErrorCode::NotFound.as_i32());
        let invalid = create_document_for(
            &harness.application,
            CreateDocument {
                filename: "invalid.pdf".to_owned(),
                content_base64: "@@@@".to_owned(),
                title: None,
                bank_id: None,
                auto_parse: false,
            },
        )
        .await
        .expect_err("invalid base64");
        assert_eq!(invalid.code, ErrorCode::Validation.as_i32());

        let no_service = Application::new();
        let unavailable = list_documents_for(&no_service, DocumentFilter::default())
            .await
            .expect_err("missing service");
        assert_eq!(unavailable.code, ErrorCode::Unavailable.as_i32());
    });
}

#[test]
fn ai_commands_provider_key_redaction_and_binding_errors() {
    tauri::async_runtime::block_on(async {
        let harness = setup().await;
        let secret = "sk-desktop-secret";
        let (provider, model) =
            create_provider_and_model(&harness, "Desktop AI", Some(secret), true).await;
        assert!(provider.has_api_key);
        assert_eq!(provider.api_key_hint.as_deref(), Some("cret"));
        assert!(!serde_json::to_string(&provider)
            .expect("serialize provider")
            .contains(secret));
        assert!(!serde_json::to_string(&model)
            .expect("serialize model")
            .contains(secret));

        let fetched = get_ai_provider_for(&harness.application, &provider.id)
            .await
            .expect("get provider");
        assert!(!serde_json::to_string(&fetched)
            .expect("serialize provider")
            .contains(secret));
        let providers = list_ai_providers_for(&harness.application)
            .await
            .expect("list providers");
        assert_eq!(providers.len(), 1);
        let models = list_ai_models_for(&harness.application, Some(&provider.id))
            .await
            .expect("list models");
        assert_eq!(models.len(), 1);
        let bindings = get_ai_bindings_for(&harness.application)
            .await
            .expect("bindings");
        assert_eq!(
            bindings.bindings.get("question_generation").cloned(),
            Some(Some(model.id.clone()))
        );
        assert_eq!(
            bindings.bindings.get("knowledge_extraction").cloned(),
            Some(Some(model.id.clone()))
        );

        let probe = test_ai_provider_for(
            &harness.application,
            &provider.id,
            aqb_application::ai::AiProbeRequest {
                model_id: Some(model.id.clone()),
                checks: vec![AiProbeCheck::Connectivity],
            },
        )
        .await
        .expect("probe");
        assert_eq!(probe.checks[0].check, AiProbeCheck::Connectivity);
        assert_eq!(probe.provider.last_test_status, Some(AiTestStatus::Ok));
        assert_eq!(
            probe.model.as_ref().expect("model").last_probe_status,
            Some(AiProbeStatus::Ok)
        );
        assert!(!serde_json::to_string(&probe)
            .expect("serialize probe")
            .contains(secret));
        let usage = list_ai_usage_for(
            &harness.application,
            AiUsageFilter {
                provider_id: Some(provider.id.clone()),
                ..AiUsageFilter::default()
            },
        )
        .await
        .expect("usage");
        assert!(usage.total >= 1);
        assert_eq!(usage.items[0].request_type, "probe_connectivity".to_owned());

        let unknown = set_ai_bindings_for(
            &harness.application,
            BTreeMap::from([("document_analysis".to_owned(), Some("whatever".to_owned()))]),
        )
        .await
        .expect_err("unknown purpose");
        assert_eq!(unknown.code, ErrorCode::Validation.as_i32());
        let bound_model = delete_ai_model_for(&harness.application, &model.id, false)
            .await
            .expect_err("bound model");
        assert_eq!(bound_model.code, ErrorCode::ModelCapability.as_i32());
        let bound_provider = delete_ai_provider_for(&harness.application, &provider.id, false)
            .await
            .expect_err("bound provider");
        assert_eq!(bound_provider.code, ErrorCode::ModelCapability.as_i32());
        let deleted = delete_ai_model_for(&harness.application, &model.id, true)
            .await
            .expect("force delete model");
        assert!(deleted.deleted);
        let bindings = get_ai_bindings_for(&harness.application)
            .await
            .expect("bindings");
        assert_eq!(
            bindings.bindings.get("question_generation").cloned(),
            Some(None)
        );

        let no_service = Application::new();
        let unavailable = list_ai_providers_for(&no_service)
            .await
            .expect_err("missing service");
        assert_eq!(unavailable.code, ErrorCode::Unavailable.as_i32());
    });
}

#[test]
fn job_and_review_commands_errors_and_results() {
    tauri::async_runtime::block_on(async {
        let harness = setup().await;
        seed_bank(&harness, "bank-1").await;
        seed_document(&harness, "doc-1").await;
        seed_page(&harness, "doc-1").await;
        seed_chunk(&harness, "doc-1").await;
        seed_knowledge_point(&harness, "kp-1", "bank-1", "doc-1").await;

        let job = harness
            .job_repo
            .enqueue(&NewJob::new(
                JobKind::DocumentParse,
                json!({
                    "document_id": "secret-document",
                    "SECRET_PAYLOAD_MARKER": "hidden"
                }),
            ))
            .await
            .expect("enqueue");
        harness
            .job_repo
            .append_log(
                &job.id,
                JobLogLevel::Info,
                "safe log",
                Some(&json!({"safe": true})),
                now_ms(),
            )
            .await
            .expect("append log");
        let jobs = list_jobs_for(
            &harness.application,
            JobFilter {
                kind: Some(JobKind::DocumentParse),
                status: Some(JobStatus::Pending),
                ..JobFilter::default()
            },
        )
        .await
        .expect("list jobs");
        assert_eq!(jobs.total, 1);
        let serialized = serde_json::to_string(&jobs).expect("serialize jobs");
        assert!(!serialized.contains("SECRET_PAYLOAD_MARKER"));
        assert!(!serialized.contains("\"payload\""));
        let job_view = get_job_for(&harness.application, &job.id)
            .await
            .expect("get job");
        assert_eq!(job_view.id, job.id);
        assert_eq!(job_view.kind, "document_parse");
        let logs = list_job_logs_for(&harness.application, &job.id, 1, 10)
            .await
            .expect("logs");
        assert_eq!(logs.total, 1);
        assert_eq!(logs.items[0].message, "safe log");
        let cancelled = cancel_job_for(&harness.application, &job.id)
            .await
            .expect("cancel");
        assert_eq!(cancelled.status, "cancelled");
        assert!(cancelled.cancel_requested);
        let missing_job = get_job_for(&harness.application, "missing-job")
            .await
            .expect_err("missing job");
        assert_eq!(missing_job.code, ErrorCode::NotFound.as_i32());

        create_provider_and_model(&harness, "Desktop AI", None, true).await;
        harness.client.push_success(
            &json!({
                "questions": valid_candidates(3, "kp-1"),
                "raw_response_marker": "SECRET_AI_RAW"
            })
            .to_string(),
        );
        let created = create_generation_for(
            &harness.application,
            CreateGeneration {
                bank_id: "bank-1".to_owned(),
                knowledge_point_ids: vec!["kp-1".to_owned()],
                count: Some(3),
                ..CreateGeneration::default()
            },
        )
        .await
        .expect("create generation");
        assert!(created.created);
        run_next_generation(&harness).await;

        let detail = get_generation_for(&harness.application, &created.generation_id)
            .await
            .expect("generation detail");
        assert_eq!(detail.detail.generation.status, GenerationStatus::Succeeded);
        assert_eq!(detail.detail.items.len(), 3);
        assert_eq!(detail.detail.counts.pending_review, 3);
        assert_eq!(detail.job.as_ref().expect("job summary").id, created.job_id);
        let serialized = serde_json::to_string(&detail).expect("serialize detail");
        assert!(!serialized.contains("SECRET_AI_RAW"));
        assert!(!serialized.contains("\"payload\""));
        let question_ids: Vec<String> = detail
            .detail
            .items
            .iter()
            .map(|item| item.question_id.clone().expect("question id"))
            .collect();

        let listed = list_generations_for(
            &harness.application,
            GenerationFilter {
                task_type: Some(GenerationTaskType::QuestionGeneration),
                status: Some(GenerationStatus::Succeeded),
                bank_id: Some("bank-1".to_owned()),
                ..GenerationFilter::default()
            },
        )
        .await
        .expect("list generations");
        assert_eq!(listed.total, 1);

        let reviewed = review_question_for(
            &harness.application,
            &question_ids[0],
            ReviewQuestion {
                expected_revision: 1,
                action: ReviewAction::Confirm,
                reason: None,
            },
        )
        .await
        .expect("single review");
        assert_eq!(reviewed.review_status, ReviewStatus::Approved);
        let events = list_question_reviews_for(&harness.application, &question_ids[0])
            .await
            .expect("review events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].action, ReviewAction::Confirm);

        let batch = confirm_generation_for(
            &harness.application,
            &created.generation_id,
            GenerationReviewInput {
                question_ids: Some(vec![question_ids[1].clone(), "missing-question".to_owned()]),
                all: false,
                reason: None,
            },
        )
        .await
        .expect("batch confirm");
        assert_eq!(batch.approved, 1);
        assert_eq!(batch.skipped.len(), 1);
        assert_eq!(batch.counts.total, 3);
        assert_eq!(batch.counts.approved, 2);
        assert_eq!(batch.counts.pending_review, 1);

        let no_reason = reject_generation_for(
            &harness.application,
            &created.generation_id,
            GenerationReviewInput {
                question_ids: Some(vec![question_ids[2].clone()]),
                all: false,
                reason: None,
            },
        )
        .await
        .expect_err("reject without reason");
        assert_eq!(no_reason.code, ErrorCode::Validation.as_i32());
        let rejected = reject_generation_for(
            &harness.application,
            &created.generation_id,
            GenerationReviewInput {
                question_ids: Some(vec![question_ids[2].clone()]),
                all: false,
                reason: Some("bad".to_owned()),
            },
        )
        .await
        .expect("batch reject");
        assert_eq!(rejected.rejected, 1);
        assert_eq!(rejected.counts.pending_review, 0);
        assert_eq!(rejected.counts.approved, 2);
        assert_eq!(rejected.counts.rejected, 1);

        let mutual = confirm_generation_for(
            &harness.application,
            &created.generation_id,
            GenerationReviewInput {
                question_ids: Some(vec![question_ids[2].clone()]),
                all: true,
                reason: None,
            },
        )
        .await
        .expect_err("mutual targets");
        assert_eq!(mutual.code, ErrorCode::Validation.as_i32());
        let missing_generation = confirm_generation_for(
            &harness.application,
            "missing-generation",
            GenerationReviewInput {
                all: true,
                ..GenerationReviewInput::default()
            },
        )
        .await
        .expect_err("missing generation");
        assert_eq!(missing_generation.code, ErrorCode::NotFound.as_i32());

        let extraction = create_knowledge_extraction_for(
            &harness.application,
            CreateKnowledgeExtraction {
                bank_id: "bank-1".to_owned(),
                document_id: "doc-1".to_owned(),
                page_from: None,
                page_to: None,
                model_id: None,
                instructions: None,
                idempotency_key: None,
            },
        )
        .await
        .expect("create extraction");
        assert!(extraction.created);

        let no_service = Application::new();
        let unavailable = list_jobs_for(&no_service, JobFilter::default())
            .await
            .expect_err("missing service");
        assert_eq!(unavailable.code, ErrorCode::Unavailable.as_i32());
    });
}

#[test]
fn command_registration_includes_phase4_commands() {
    let source = include_str!("../src/lib.rs");
    let modules = [
        (
            "commands_documents",
            &[
                "list_documents",
                "get_document",
                "create_document",
                "delete_document",
                "parse_document",
                "ocr_document",
                "list_document_pages",
                "get_document_page",
                "document_capabilities",
            ][..],
        ),
        (
            "commands_jobs",
            &["list_jobs", "get_job", "list_job_logs", "cancel_job"][..],
        ),
        (
            "commands_ai",
            &[
                "list_ai_providers",
                "get_ai_provider",
                "create_ai_provider",
                "update_ai_provider",
                "delete_ai_provider",
                "test_ai_provider",
                "list_ai_models",
                "get_ai_model",
                "create_ai_model",
                "update_ai_model",
                "delete_ai_model",
                "get_ai_bindings",
                "set_ai_bindings",
                "list_ai_usage",
                "create_knowledge_extraction",
                "create_generation",
                "list_generations",
                "get_generation",
                "confirm_generation",
                "reject_generation",
                "review_question",
                "list_question_reviews",
            ][..],
        ),
    ];
    for (module, names) in modules {
        assert!(
            source.contains(&format!("pub mod {module};")),
            "missing module declaration {module}"
        );
        for name in names {
            assert!(
                source.contains(&format!("{module}::{name}")),
                "missing registered command {module}::{name}"
            );
        }
    }
}
