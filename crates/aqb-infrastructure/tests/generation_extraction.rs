use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiMessage, AiProbeReport, AiPromptBuilder, AiService,
    CreateModel, CreateProvider, GenerationPromptInput, KnowledgeExtractionPrompt,
};
use aqb_application::content::{ContentService, CreateKnowledgePoint, KnowledgePointFilter};
use aqb_application::generation::{
    CreateGeneration, CreateGenerationResult, CreateKnowledgeExtraction, GenerationConfig,
    GenerationError, GenerationRepository, GenerationService, KnowledgeExtractionHandler,
    PreparedKnowledgePoint,
};
use aqb_application::jobs::{
    JobContext, JobFailure, JobFailureOutcome, JobFence, JobHandler, JobOutcome, JobOutcomeStatus,
};
use aqb_application::repositories::JobRepository;
use aqb_common::now_ms;
use aqb_domain::{
    AiUsageStatus, GenerationStatus, GenerationTaskType, Job, JobKind, JobStatus, KnowledgeOrigin,
};
use aqb_infrastructure::ai::{SecretApiKeyStore, SqliteAiRepository};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::generation::SqliteGenerationRepository;
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::repositories::SqliteSettingsRepository;
use aqb_infrastructure::{DataPaths, Database, SecretStore};
use async_trait::async_trait;
use serde_json::{json, Value};
use tempfile::tempdir;

#[derive(Default)]
struct FakePromptBuilder {
    prompts: Mutex<Vec<KnowledgeExtractionPrompt>>,
}

impl AiPromptBuilder for FakePromptBuilder {
    fn knowledge_extraction_messages(&self, prompt: &KnowledgeExtractionPrompt) -> Vec<AiMessage> {
        self.prompts.lock().unwrap().push(prompt.clone());
        vec![AiMessage::user(format!(
            "pages {:?}: {}",
            prompt.chunk.page_numbers, prompt.chunk.text
        ))]
    }

    fn generation_messages(&self, _input: &GenerationPromptInput) -> Vec<AiMessage> {
        Vec::new()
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
    results: Mutex<VecDeque<Result<AiChatResult, AiClientError>>>,
    connections: Mutex<Vec<AiConnection>>,
    calls: AtomicUsize,
}

impl FakeAiClient {
    fn push_success(&self, content: &str) {
        self.results.lock().unwrap().push_back(Ok(AiChatResult {
            content: content.to_owned(),
            usage: vec![attempt_usage(AiUsageStatus::Success)],
        }));
    }

    fn push_error(&self, message: &str) {
        self.results.lock().unwrap().push_back(Err(AiClientError {
            kind: AiClientErrorKind::Http,
            message: message.to_owned(),
            retryable: false,
            http_status: Some(500),
            usage: vec![attempt_usage(AiUsageStatus::Error)],
        }));
    }
}

fn attempt_usage(status: AiUsageStatus) -> AiAttemptUsage {
    AiAttemptUsage {
        request_type: "chat".to_owned(),
        status,
        request_at: 100,
        response_at: Some(150),
        latency_ms: Some(50),
        http_status: Some(if status == AiUsageStatus::Success {
            200
        } else {
            500
        }),
        prompt_tokens: Some(5),
        completion_tokens: Some(3),
        total_tokens: Some(8),
        error_code: (status != AiUsageStatus::Success).then(|| "http_500".to_owned()),
        error_message: (status != AiUsageStatus::Success).then(|| "AI failure".to_owned()),
        upstream_request_id: None,
        metadata: None,
    }
}

#[async_trait]
impl AiClient for FakeAiClient {
    async fn list_models(
        &self,
        _connection: &AiConnection,
    ) -> Result<AiListModelsResult, AiClientError> {
        Err(unused_error())
    }

    async fn chat(
        &self,
        connection: &AiConnection,
        _request: AiChatRequest,
    ) -> Result<AiChatResult, AiClientError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.connections.lock().unwrap().push(connection.clone());
        self.results.lock().unwrap().pop_front().unwrap_or_else(|| {
            Err(AiClientError {
                kind: AiClientErrorKind::Configuration,
                message: "no scripted AI result".to_owned(),
                retryable: false,
                http_status: None,
                usage: Vec::new(),
            })
        })
    }

    async fn probe(
        &self,
        _connection: &AiConnection,
        _checks: &[aqb_application::ai::AiProbeCheck],
    ) -> AiProbeReport {
        AiProbeReport::default()
    }
}

fn unused_error() -> AiClientError {
    AiClientError {
        kind: AiClientErrorKind::Configuration,
        message: "unused".to_owned(),
        retryable: false,
        http_status: None,
        usage: Vec::new(),
    }
}

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    generation_repo: Arc<SqliteGenerationRepository>,
    content: Arc<ContentService>,
    ai_service: Arc<AiService>,
    jobs: Arc<SqliteJobRepository>,
    client: Arc<FakeAiClient>,
    prompt_builder: Arc<FakePromptBuilder>,
    service: Arc<GenerationService>,
}

async fn setup() -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let content_repo = Arc::new(SqliteContentRepository::new(database.clone()));
    let content = Arc::new(ContentService::new(
        content_repo.clone(),
        content_repo,
        Arc::new(SpreadsheetQuestionCodec),
    ));
    let document_repo = Arc::new(aqb_infrastructure::SqliteDocumentRepository::new(
        database.clone(),
    ));
    let generation_repo = Arc::new(SqliteGenerationRepository::new(database.clone()));
    let ai_repo = Arc::new(SqliteAiRepository::new(database.clone()));
    let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
    let secrets = Arc::new(SecretStore::open(&paths).expect("secrets"));
    let keys = Arc::new(SecretApiKeyStore::new(secrets));
    let client = Arc::new(FakeAiClient::default());
    let ai_service = Arc::new(AiService::new(ai_repo, settings, keys, client.clone()));
    let prompt_builder = Arc::new(FakePromptBuilder::default());
    let service = Arc::new(GenerationService::new(
        generation_repo.clone(),
        content.clone(),
        document_repo,
        ai_service.clone(),
        prompt_builder.clone(),
        client.clone(),
        GenerationConfig::default(),
    ));
    let jobs = Arc::new(SqliteJobRepository::new(database.clone()));
    Harness {
        _temp: temp,
        database,
        generation_repo,
        content,
        ai_service,
        jobs,
        client,
        prompt_builder,
        service,
    }
}

async fn create_provider_and_binding(harness: &Harness) -> String {
    let provider = harness
        .ai_service
        .create_provider(CreateProvider {
            name: "Local".to_owned(),
            base_url: "http://localhost:1234/v1".to_owned(),
            api_key: None,
            timeout_seconds: 30.0,
            max_retries: 0,
            custom_headers: BTreeMap::new(),
            enabled: true,
        })
        .await
        .expect("provider");
    let model = harness
        .ai_service
        .create_model(CreateModel {
            provider_id: provider.id,
            model_name: "test-model".to_owned(),
            display_name: Some("Test Model".to_owned()),
            context_window: Some(4096),
            max_output_tokens: Some(1024),
            default_temperature: Some(0.7),
            capabilities: BTreeMap::new(),
            enabled: true,
        })
        .await
        .expect("model");
    harness
        .ai_service
        .set_bindings(BTreeMap::from([(
            "knowledge_extraction".to_owned(),
            Some(model.id.clone()),
        )]))
        .await
        .expect("bind");
    model.id
}

async fn create_bank(harness: &Harness, bank_id: &str) {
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

async fn insert_document(
    harness: &Harness,
    document_id: &str,
    bank_id: Option<&str>,
    page_count: i64,
    parsed_page_count: i64,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO documents \
         (id, bank_id, title, original_filename, stored_filename, relative_path, file_ext, \
          mime_type, size_bytes, sha256, status, page_count, parsed_page_count, ocr_page_count, \
          created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 'pdf', 'application/pdf', 10, 'seed', ?, ?, ?, 0, 1, 1)",
    )
    .bind(document_id)
    .bind(bank_id)
    .bind(format!("Doc {document_id}"))
    .bind(format!("{document_id}.pdf"))
    .bind(format!("{document_id}.pdf"))
    .bind(format!("documents/{document_id}.pdf"))
    .bind(status)
    .bind(page_count)
    .bind(parsed_page_count)
    .execute(harness.database.pool())
    .await
    .expect("insert document");
}

async fn insert_chunk(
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

fn extraction_request(bank_id: &str, document_id: &str) -> CreateKnowledgeExtraction {
    CreateKnowledgeExtraction {
        bank_id: bank_id.to_owned(),
        document_id: document_id.to_owned(),
        page_from: None,
        page_to: None,
        model_id: None,
        instructions: None,
        idempotency_key: None,
    }
}

async fn count_generations(harness: &Harness) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM ai_generation_jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("count generations")
}

async fn count_generation_jobs(harness: &Harness) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE related_entity_type = 'generation'")
        .fetch_one(harness.database.pool())
        .await
        .expect("count jobs")
}

async fn count_knowledge_points(harness: &Harness, bank_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM knowledge_points WHERE bank_id = ? AND deleted_at IS NULL",
    )
    .bind(bank_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("count kps")
}

async fn claim(harness: &Harness, worker: &str) -> Job {
    harness
        .jobs
        .claim_next(worker, now_ms() + 60_000, now_ms())
        .await
        .expect("claim")
        .expect("claimed job")
}

fn job_context(
    harness: &Harness,
    job: &Job,
    worker: &str,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> JobContext {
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
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> (Result<JobOutcome, JobFailure>, Job) {
    let ctx = job_context(harness, job, worker, cancel.clone());
    let outcome = KnowledgeExtractionHandler::new(harness.service.clone())
        .handle(job, &ctx)
        .await;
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

async fn create_extraction(
    harness: &Harness,
    request: CreateKnowledgeExtraction,
) -> CreateGenerationResult {
    harness
        .service
        .create_knowledge_extraction(request)
        .await
        .expect("create extraction")
}

#[tokio::test]
async fn create_extraction_validates_source_and_idempotency() {
    let harness = setup().await;
    let model_id = create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-valid", Some("bank-1"), 2, 2, "parsed").await;
    insert_chunk(&harness, "doc-valid", 0, &[1], "alpha").await;
    insert_chunk(&harness, "doc-valid", 1, &[2], "beta").await;
    insert_document(&harness, "doc-unparsed", Some("bank-1"), 2, 0, "uploaded").await;
    insert_document(&harness, "doc-no-chunk", Some("bank-1"), 2, 2, "parsed").await;
    insert_document(&harness, "doc-page1", Some("bank-1"), 2, 2, "parsed").await;
    insert_chunk(&harness, "doc-page1", 0, &[1], "alpha").await;

    let mut unparsed = extraction_request("bank-1", "doc-unparsed");
    unparsed.idempotency_key = Some("unused".to_owned());
    assert!(matches!(
        harness.service.create_knowledge_extraction(unparsed).await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_knowledge_extraction(extraction_request("bank-1", "doc-no-chunk"))
            .await,
        Err(GenerationError::Validation(_))
    ));
    for (page_from, page_to) in [(Some(2), Some(1)), (Some(1), Some(3)), (Some(0), None)] {
        let mut request = extraction_request("bank-1", "doc-valid");
        request.page_from = page_from;
        request.page_to = page_to;
        assert!(matches!(
            harness.service.create_knowledge_extraction(request).await,
            Err(GenerationError::Validation(_))
        ));
    }
    let mut outside_text = extraction_request("bank-1", "doc-page1");
    outside_text.page_from = Some(2);
    outside_text.page_to = Some(2);
    assert!(matches!(
        harness
            .service
            .create_knowledge_extraction(outside_text)
            .await,
        Err(GenerationError::Validation(_))
    ));

    harness
        .ai_service
        .set_bindings(BTreeMap::from([("knowledge_extraction".to_owned(), None)]))
        .await
        .expect("unbind");
    assert!(matches!(
        harness
            .service
            .create_knowledge_extraction(extraction_request("bank-1", "doc-valid"))
            .await,
        Err(GenerationError::ModelCapability(_))
    ));
    harness
        .ai_service
        .set_bindings(BTreeMap::from([(
            "knowledge_extraction".to_owned(),
            Some(model_id.clone()),
        )]))
        .await
        .expect("rebind");
    assert_eq!(count_generations(&harness).await, 0);
    assert_eq!(count_generation_jobs(&harness).await, 0);

    let mut first = extraction_request("bank-1", "doc-valid");
    first.page_from = Some(1);
    first.page_to = Some(2);
    first.instructions = Some("  focus  ".to_owned());
    first.idempotency_key = Some("key-1".to_owned());
    let created = create_extraction(&harness, first.clone()).await;
    assert!(created.created);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("generation row");
    assert_eq!(
        generation.task_type,
        GenerationTaskType::KnowledgeExtraction
    );
    assert_eq!(generation.status, GenerationStatus::Pending);
    assert_eq!(generation.bank_id.as_deref(), Some("bank-1"));
    assert_eq!(generation.document_id.as_deref(), Some("doc-valid"));
    assert_eq!(generation.model_id.as_deref(), Some(model_id.as_str()));
    assert_eq!(generation.params["page_from"], json!(1));
    assert_eq!(generation.params["page_to"], json!(2));
    assert_eq!(generation.params["instructions"], json!("focus"));
    assert_eq!(generation.params["model_id"], Value::Null);
    let job = harness
        .jobs
        .get(&created.job_id)
        .await
        .expect("job")
        .expect("job row");
    assert_eq!(job.kind, JobKind::KnowledgeExtraction);
    assert_eq!(job.status, JobStatus::Pending);
    assert_eq!(job.payload, json!({"generation_id": created.generation_id}));
    assert_eq!(job.related_entity_type.as_deref(), Some("generation"));
    assert_eq!(
        job.related_entity_id.as_deref(),
        Some(created.generation_id.as_str())
    );
    assert_eq!(job.max_attempts, 3);

    let repeated = create_extraction(&harness, first.clone()).await;
    assert!(!repeated.created);
    assert_eq!(repeated.generation_id, created.generation_id);
    assert_eq!(repeated.job_id, created.job_id);
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);

    let mut different = first.clone();
    different.instructions = Some("different".to_owned());
    assert!(matches!(
        harness.service.create_knowledge_extraction(different).await,
        Err(GenerationError::Conflict(_))
    ));
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);

    let first_no_key = create_extraction(&harness, extraction_request("bank-1", "doc-valid")).await;
    let second_no_key =
        create_extraction(&harness, extraction_request("bank-1", "doc-valid")).await;
    assert!(first_no_key.created);
    assert!(second_no_key.created);
    assert_ne!(first_no_key.generation_id, second_no_key.generation_id);
    assert_eq!(count_generations(&harness).await, 3);
    assert_eq!(count_generation_jobs(&harness).await, 3);
    let defaulted = harness
        .generation_repo
        .get_generation(&first_no_key.generation_id)
        .await
        .expect("get")
        .expect("generation");
    assert_eq!(defaulted.params["page_from"], json!(1));
    assert_eq!(defaulted.params["page_to"], json!(2));

    let mut blank_key = extraction_request("bank-1", "doc-valid");
    blank_key.idempotency_key = Some("   ".to_owned());
    assert!(matches!(
        harness.service.create_knowledge_extraction(blank_key).await,
        Err(GenerationError::Validation(_))
    ));
}

#[tokio::test]
async fn concurrent_extraction_idempotency_creates_one_job() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-valid", Some("bank-1"), 2, 2, "parsed").await;
    insert_chunk(&harness, "doc-valid", 0, &[1], "alpha").await;
    let mut request = extraction_request("bank-1", "doc-valid");
    request.idempotency_key = Some("same-key".to_owned());
    let service = harness.service.clone();
    let first = request.clone();
    let second = request;
    let (left, right) = tokio::join!(
        service.create_knowledge_extraction(first),
        service.create_knowledge_extraction(second)
    );
    let left = left.expect("left");
    let right = right.expect("right");
    assert_ne!(left.created, right.created);
    assert_eq!(left.generation_id, right.generation_id);
    assert_eq!(left.job_id, right.job_id);
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);
}

#[tokio::test]
async fn extraction_job_upserts_root_points_and_marks_partial() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 2, 2, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    insert_chunk(&harness, "doc-1", 1, &[2], "chunk two").await;
    let alpha = harness
        .content
        .create_knowledge_point(CreateKnowledgePoint {
            bank_id: "bank-1".to_owned(),
            parent_id: None,
            name: "Alpha".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("manual kp");
    harness.client.push_success(
        &json!({
            "knowledge_points": [
                {
                    "name": "Alpha",
                    "description": "AI description",
                    "page_numbers": [1],
                    "source_excerpt": "excerpt one"
                },
                {
                    "name": "Beta",
                    "description": "Beta desc",
                    "page_numbers": [1],
                    "source_excerpt": "excerpt beta"
                }
            ]
        })
        .to_string(),
    );
    harness.client.push_success(
        &json!({
            "knowledge_points": [{
                "name": "Delta",
                "description": "bad page",
                "page_numbers": [99],
                "source_excerpt": "bad"
            }]
        })
        .to_string(),
    );

    let mut request = extraction_request("bank-1", "doc-1");
    request.instructions = Some("focus".to_owned());
    let created = create_extraction(&harness, request).await;
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) = execute_claimed(
        &harness,
        &job,
        "worker-1",
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .await;
    let outcome = outcome.expect("partial extraction");
    assert_eq!(outcome.status, JobOutcomeStatus::Partial);
    assert_eq!(finished.status, JobStatus::Partial);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Partial);
    let result = generation.result.expect("result");
    assert_eq!(result["chunks_total"], json!(2));
    assert_eq!(result["chunks_succeeded"], json!(1));
    assert_eq!(result["chunks_failed"], json!(1));
    assert_eq!(result["created"], json!(1));
    assert_eq!(result["existing"], json!(1));
    assert_eq!(result["points"].as_array().expect("points").len(), 2);
    assert_eq!(result["errors"].as_array().expect("errors").len(), 1);
    assert_eq!(generation.result_count, 2);

    let points = harness
        .content
        .list_knowledge_points(KnowledgePointFilter {
            bank_id: Some("bank-1".to_owned()),
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("list kps")
        .items;
    assert_eq!(points.len(), 2);
    let updated_alpha = points
        .iter()
        .find(|point| point.name == "Alpha")
        .expect("alpha");
    assert_eq!(updated_alpha.id, alpha.id);
    assert_eq!(updated_alpha.origin, KnowledgeOrigin::Manual);
    assert_eq!(updated_alpha.parent_id, None);
    assert_eq!(updated_alpha.description.as_deref(), Some("AI description"));
    assert_eq!(
        updated_alpha.source_ai_job_id.as_deref(),
        Some(created.generation_id.as_str())
    );
    assert_eq!(updated_alpha.source_document_id.as_deref(), Some("doc-1"));
    assert_eq!(updated_alpha.source_page_numbers, vec![1]);
    assert_eq!(updated_alpha.source_excerpt.as_deref(), Some("excerpt one"));
    assert!(updated_alpha.revision >= 2);
    let beta = points
        .iter()
        .find(|point| point.name == "Beta")
        .expect("beta");
    assert_eq!(beta.origin, KnowledgeOrigin::Ai);
    assert_eq!(beta.parent_id, None);
    assert_eq!(beta.description.as_deref(), Some("Beta desc"));
    assert_eq!(
        beta.source_ai_job_id.as_deref(),
        Some(created.generation_id.as_str())
    );
    assert_eq!(beta.source_document_id.as_deref(), Some("doc-1"));
    assert_eq!(beta.source_page_numbers, vec![1]);
    assert_eq!(beta.source_excerpt.as_deref(), Some("excerpt beta"));

    let usage_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ai_usage_logs \
         WHERE generation_job_id = ? AND request_type = 'knowledge_extraction' \
           AND related_entity_type = 'generation' AND related_entity_id = ?",
    )
    .bind(&created.generation_id)
    .bind(&created.generation_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("usage count");
    assert_eq!(usage_count, 2);
    let prompts = harness.prompt_builder.prompts.lock().unwrap();
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0].chunk.page_numbers, vec![1]);
    assert_eq!(prompts[0].chunk.text, "chunk one");
    assert_eq!(prompts[0].instructions.as_deref(), Some("focus"));
    assert_eq!(prompts[1].chunk.page_numbers, vec![2]);
}

#[tokio::test]
async fn extraction_zero_valid_points_fails() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 2, 2, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    insert_chunk(&harness, "doc-1", 1, &[2], "chunk two").await;
    harness.client.push_error("AI service failed");
    harness.client.push_success(
        &json!({
            "knowledge_points": [{
                "name": "Bad",
                "description": "bad page",
                "page_numbers": [99],
                "source_excerpt": "bad"
            }]
        })
        .to_string(),
    );
    let failed = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) = execute_claimed(
        &harness,
        &job,
        "worker-1",
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .await;
    let failure = outcome.expect_err("all chunks failed");
    assert!(!failure.retryable);
    assert_eq!(failure.code, "extraction_failed");
    assert_eq!(finished.status, JobStatus::Failed);
    let generation = harness
        .generation_repo
        .get_generation(&failed.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Failed);
    let result = generation.result.expect("result");
    assert_eq!(result["chunks_failed"], json!(2));
    assert_eq!(result["created"], json!(0));
    assert_eq!(result["existing"], json!(0));
    assert_eq!(result["points"], json!([]));
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 0);

    harness.client.push_success(r#"{"knowledge_points":[]}"#);
    harness.client.push_success(r#"{"knowledge_points":[]}"#);
    let succeeded = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) = execute_claimed(
        &harness,
        &job,
        "worker-1",
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .await;
    assert_eq!(
        outcome.expect("empty result succeeds").status,
        JobOutcomeStatus::Succeeded
    );
    assert_eq!(finished.status, JobStatus::Succeeded);
    let generation = harness
        .generation_repo
        .get_generation(&succeeded.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Succeeded);
    let result = generation.result.expect("result");
    assert_eq!(result["chunks_succeeded"], json!(2));
    assert_eq!(result["chunks_failed"], json!(0));
    assert_eq!(result["created"], json!(0));
    assert_eq!(result["existing"], json!(0));
    assert_eq!(result["points"], json!([]));
    assert_eq!(generation.result_count, 0);
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 0);

    let calls_before = harness.client.calls.load(Ordering::SeqCst);
    let ctx = job_context(
        &harness,
        &job,
        "worker-1",
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let repeated = KnowledgeExtractionHandler::new(harness.service.clone())
        .handle(&job, &ctx)
        .await
        .expect("terminal generation returns existing result");
    assert_eq!(repeated.status, JobOutcomeStatus::Succeeded);
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), calls_before);
}

#[tokio::test]
async fn generation_job_fence_rejects_old_worker() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    let created = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let old_job = claim(&harness, "worker-1").await;
    sqlx::query(
        "UPDATE jobs SET status = 'pending', worker_id = NULL, attempt = 2, \
         lease_expires_at = NULL, heartbeat_at = NULL WHERE id = ?",
    )
    .bind(&old_job.id)
    .execute(harness.database.pool())
    .await
    .expect("simulate reclaim");
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ctx = job_context(&harness, &old_job, "worker-1", cancel);
    let outcome = KnowledgeExtractionHandler::new(harness.service.clone())
        .handle(&old_job, &ctx)
        .await;
    assert_eq!(
        outcome.expect("old handler").status,
        JobOutcomeStatus::Cancelled
    );
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), 0);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Pending);

    sqlx::query(
        "UPDATE jobs SET status = 'running', worker_id = 'worker-2', attempt = 2, \
         lease_expires_at = ?, heartbeat_at = ? WHERE id = ?",
    )
    .bind(now_ms() + 60_000)
    .bind(now_ms())
    .bind(&old_job.id)
    .execute(harness.database.pool())
    .await
    .expect("advance job");
    let stale_fence = JobFence {
        job_id: old_job.id.clone(),
        worker_id: "worker-1".to_owned(),
        attempt: 1,
    };
    let current_fence = JobFence {
        job_id: old_job.id.clone(),
        worker_id: "worker-2".to_owned(),
        attempt: 2,
    };
    let point = PreparedKnowledgePoint {
        name: "Stale".to_owned(),
        description: Some("stale point".to_owned()),
        page_numbers: vec![1],
        source_excerpt: Some("stale".to_owned()),
    };
    let result =
        json!({"chunks_total": 1, "chunks_succeeded": 1, "chunks_failed": 0, "errors": []});
    let rejected = harness
        .generation_repo
        .finalize_knowledge_extraction(
            &stale_fence,
            &created.generation_id,
            &old_job.id,
            GenerationStatus::Succeeded,
            &result,
            std::slice::from_ref(&point),
            now_ms(),
        )
        .await
        .expect("finalize stale");
    assert!(rejected.is_none());
    assert_eq!(
        harness
            .generation_repo
            .get_generation(&created.generation_id)
            .await
            .expect("generation")
            .expect("row")
            .status,
        GenerationStatus::Pending
    );
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 0);
    let wrong_job_fence = JobFence {
        job_id: "other-job".to_owned(),
        worker_id: "worker-2".to_owned(),
        attempt: 2,
    };
    let wrong_job = harness
        .generation_repo
        .finalize_knowledge_extraction(
            &wrong_job_fence,
            &created.generation_id,
            &old_job.id,
            GenerationStatus::Succeeded,
            &result,
            std::slice::from_ref(&point),
            now_ms(),
        )
        .await
        .expect("finalize wrong job");
    assert!(wrong_job.is_none());
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 0);
    let accepted = harness
        .generation_repo
        .finalize_knowledge_extraction(
            &current_fence,
            &created.generation_id,
            &old_job.id,
            GenerationStatus::Succeeded,
            &result,
            &[point],
            now_ms(),
        )
        .await
        .expect("finalize current")
        .expect("finalized generation");
    assert_eq!(accepted.status, GenerationStatus::Succeeded);
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 1);

    let second = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let job = claim(&harness, "worker-1").await;
    harness
        .jobs
        .cancel(&job.id, now_ms())
        .await
        .expect("cancel job");
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (outcome, finished) = execute_claimed(&harness, &job, "worker-1", cancel).await;
    assert_eq!(
        outcome.expect("cancelled extraction").status,
        JobOutcomeStatus::Cancelled
    );
    assert_eq!(finished.status, JobStatus::Cancelled);
    let cancelled = harness
        .generation_repo
        .get_generation(&second.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(cancelled.status, GenerationStatus::Cancelled);
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 1);
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), 0);
    let usage_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM ai_usage_logs WHERE generation_job_id = ?")
            .bind(&second.generation_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("usage count");
    assert_eq!(usage_count, 0);
}

#[tokio::test]
async fn pending_generation_cancel_syncs_generation_status() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    let created = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let job = harness
        .jobs
        .get(&created.job_id)
        .await
        .expect("job")
        .expect("job row");
    let cancelled = harness
        .jobs
        .cancel(&job.id, now_ms())
        .await
        .expect("cancel pending generation")
        .expect("job");
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Cancelled);
    assert_eq!(generation.error_code.as_deref(), Some("cancelled"));
}

#[tokio::test]
async fn exhausted_generation_retries_and_handler_missing_mark_generation_failed() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    let created = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    for attempt in 1..=3 {
        let job = claim(&harness, "worker-1").await;
        let fence = JobFence {
            job_id: job.id.clone(),
            worker_id: "worker-1".to_owned(),
            attempt: job.attempt,
        };
        assert!(harness
            .generation_repo
            .mark_generation_running(&fence, &created.generation_id, now_ms())
            .await
            .expect("mark running"));
        let outcome = harness
            .jobs
            .retry_or_fail(
                &job.id,
                "worker-1",
                job.attempt,
                true,
                "temporary_failure",
                "temporary failure",
                now_ms(),
            )
            .await
            .expect("retry")
            .expect("outcome");
        if attempt < 3 {
            assert_eq!(outcome, JobFailureOutcome::Retried);
        } else {
            assert_eq!(outcome, JobFailureOutcome::Failed);
        }
    }
    let failed = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(failed.status, GenerationStatus::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("temporary_failure"));
    assert_eq!(failed.error_message.as_deref(), Some("temporary failure"));

    let second = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let job = claim(&harness, "worker-1").await;
    let fence = JobFence {
        job_id: job.id.clone(),
        worker_id: "worker-1".to_owned(),
        attempt: job.attempt,
    };
    assert!(harness
        .generation_repo
        .mark_generation_running(&fence, &second.generation_id, now_ms())
        .await
        .expect("mark running"));
    let outcome = harness
        .jobs
        .retry_or_fail(
            &job.id,
            "worker-1",
            job.attempt,
            false,
            "handler_missing",
            "未注册任务处理器",
            now_ms(),
        )
        .await
        .expect("fail")
        .expect("outcome");
    assert_eq!(outcome, JobFailureOutcome::Failed);
    let missing = harness
        .generation_repo
        .get_generation(&second.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(missing.status, GenerationStatus::Failed);
    assert_eq!(missing.error_code.as_deref(), Some("handler_missing"));
}

#[tokio::test]
async fn reclaimed_terminal_generation_attempt_marks_generation_failed() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    let created = create_extraction(&harness, extraction_request("bank-1", "doc-1")).await;
    let job = claim(&harness, "worker-1").await;
    let fence = JobFence {
        job_id: job.id.clone(),
        worker_id: "worker-1".to_owned(),
        attempt: job.attempt,
    };
    assert!(harness
        .generation_repo
        .mark_generation_running(&fence, &created.generation_id, now_ms())
        .await
        .expect("mark running"));
    sqlx::query(
        "UPDATE jobs SET attempt = max_attempts, lease_expires_at = 1, heartbeat_at = 1 \
         WHERE id = ?",
    )
    .bind(&job.id)
    .execute(harness.database.pool())
    .await
    .expect("expire lease");
    let reclaimed = harness
        .jobs
        .reclaim_expired(now_ms())
        .await
        .expect("reclaim");
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].status, JobStatus::Failed);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Failed);
    assert_eq!(generation.error_code.as_deref(), Some("lease_expired"));
}

#[tokio::test]
async fn soft_deleted_bank_is_rejected_for_extraction_and_generation() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-deleted").await;
    insert_document(
        &harness,
        "doc-deleted",
        Some("bank-deleted"),
        1,
        1,
        "parsed",
    )
    .await;
    insert_chunk(&harness, "doc-deleted", 0, &[1], "chunk one").await;
    sqlx::query("UPDATE question_banks SET deleted_at = 1, status = 'archived' WHERE id = ?")
        .bind("bank-deleted")
        .execute(harness.database.pool())
        .await
        .expect("soft delete bank");
    let extraction = harness
        .service
        .create_knowledge_extraction(extraction_request("bank-deleted", "doc-deleted"))
        .await
        .expect_err("deleted bank extraction must fail");
    assert!(matches!(extraction, GenerationError::NotFound(_)));
    assert!(extraction.to_string().contains("题库不存在"));
    let generation = harness
        .service
        .create_generation(CreateGeneration {
            bank_id: "bank-deleted".to_owned(),
            knowledge_point_ids: vec!["kp-any".to_owned()],
            ..CreateGeneration::default()
        })
        .await
        .expect_err("deleted bank generation must fail");
    assert!(matches!(generation, GenerationError::NotFound(_)));
    assert!(generation.to_string().contains("题库不存在"));
    assert_eq!(count_generations(&harness).await, 0);
    assert_eq!(count_generation_jobs(&harness).await, 0);
}

#[tokio::test]
async fn extraction_idempotency_replays_before_mutable_checks() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 2, 2, "parsed").await;
    insert_chunk(&harness, "doc-1", 0, &[1], "chunk one").await;
    let mut request = extraction_request("bank-1", "doc-1");
    request.idempotency_key = Some("replay-key".to_owned());
    request.instructions = Some("focus".to_owned());
    let first = create_extraction(&harness, request.clone()).await;
    sqlx::query("UPDATE documents SET deleted_at = 1, status = 'cancelled' WHERE id = ?")
        .bind("doc-1")
        .execute(harness.database.pool())
        .await
        .expect("soft delete document");
    harness
        .ai_service
        .set_bindings(BTreeMap::from([("knowledge_extraction".to_owned(), None)]))
        .await
        .expect("unbind extraction model");
    let replay = harness
        .service
        .create_knowledge_extraction(request.clone())
        .await
        .expect("replay after source/binding change");
    assert!(!replay.created);
    assert_eq!(replay.generation_id, first.generation_id);
    assert_eq!(replay.job_id, first.job_id);
    let mut different = request;
    different.page_from = Some(0);
    let conflict = harness
        .service
        .create_knowledge_extraction(different)
        .await
        .expect_err("same key with different invalid params must conflict");
    assert!(
        matches!(conflict, GenerationError::Conflict(_)),
        "{conflict:?}"
    );
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);
}
