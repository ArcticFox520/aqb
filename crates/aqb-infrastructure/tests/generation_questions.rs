use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiMessage, AiProbeReport, AiPromptBuilder, AiService,
    CreateModel, CreateProvider, GenerationPromptInput, KnowledgeExtractionPrompt,
};
use aqb_application::content::{
    ContentService, CreateCategory, KnowledgePointFilter, QuestionFilter, ReviewFilter,
};
use aqb_application::generation::{
    CreateGeneration, CreateGenerationResult, GenerationConfig, GenerationError,
    GenerationRepository, GenerationService, QuestionGenerationHandler,
};
use aqb_application::jobs::{
    JobContext, JobFailure, JobFence, JobHandler, JobOutcome, JobOutcomeStatus,
};
use aqb_application::repositories::JobRepository;
use aqb_common::now_ms;
use aqb_domain::content::{
    ChangeType, Difficulty, KnowledgeOrigin, Question, QuestionDraft, QuestionOption,
    QuestionOrigin, QuestionSource, QuestionType, ReviewStatus,
};
use aqb_domain::{AiUsageStatus, GenerationStatus, GenerationTaskType, Job, JobKind, JobStatus};
use aqb_infrastructure::ai::{SecretApiKeyStore, SqliteAiRepository};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::generation::SqliteGenerationRepository;
use aqb_infrastructure::repositories::{SqliteJobRepository, SqliteSettingsRepository};
use aqb_infrastructure::{DataPaths, Database, SecretStore};
use async_trait::async_trait;
use serde_json::{json, Value};
use tempfile::tempdir;

#[derive(Default)]
struct PromptState {
    generation_inputs: Mutex<Vec<GenerationPromptInput>>,
}

struct FakePromptBuilder {
    state: Arc<PromptState>,
}

impl FakePromptBuilder {
    fn new(state: Arc<PromptState>) -> Self {
        Self { state }
    }
}

impl AiPromptBuilder for FakePromptBuilder {
    fn knowledge_extraction_messages(&self, prompt: &KnowledgeExtractionPrompt) -> Vec<AiMessage> {
        vec![AiMessage::user(format!(
            "pages {:?}: {}",
            prompt.chunk.page_numbers, prompt.chunk.text
        ))]
    }

    fn generation_messages(&self, input: &GenerationPromptInput) -> Vec<AiMessage> {
        self.state
            .generation_inputs
            .lock()
            .unwrap()
            .push(input.clone());
        vec![AiMessage::user(format!(
            "question generation count {}",
            input.count
        ))]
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

enum ScriptedResponse {
    Text(String),
    Error(String),
    ValidQuestions,
}

struct FakeAiClient {
    results: Mutex<VecDeque<ScriptedResponse>>,
    calls: AtomicUsize,
    state: Arc<PromptState>,
}

impl FakeAiClient {
    fn new(state: Arc<PromptState>) -> Self {
        Self {
            results: Mutex::new(VecDeque::new()),
            calls: AtomicUsize::new(0),
            state,
        }
    }

    fn push_success(&self, content: &str) {
        self.results
            .lock()
            .unwrap()
            .push_back(ScriptedResponse::Text(content.to_owned()));
    }

    fn push_error(&self, message: &str) {
        self.results
            .lock()
            .unwrap()
            .push_back(ScriptedResponse::Error(message.to_owned()));
    }

    fn push_valid_questions(&self) {
        self.results
            .lock()
            .unwrap()
            .push_back(ScriptedResponse::ValidQuestions);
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

fn valid_questions_json(input: &GenerationPromptInput) -> String {
    let question_types = if input.question_types.is_empty() {
        vec!["single_choice".to_owned()]
    } else {
        input.question_types.clone()
    };
    let knowledge_point_ids: Vec<&str> = input
        .allowed_knowledge_point_ids
        .first()
        .map(|id| vec![id.as_str()])
        .unwrap_or_default();
    let page_numbers: Vec<i64> = input
        .allowed_pages
        .first()
        .copied()
        .map(|page| vec![page])
        .unwrap_or_default();
    let mut questions = Vec::with_capacity(input.count);
    for index in 0..input.count {
        let question_type = question_types[index % question_types.len()].as_str();
        let (options, answer_json, reference_answer) = match question_type {
            "single_choice" => (
                json!([{"key": "A", "text": "Option A"}, {"key": "B", "text": "Option B"}]),
                json!("A"),
                None,
            ),
            "multiple_choice" => (
                json!([{"key": "A", "text": "Option A"}, {"key": "B", "text": "Option B"}]),
                json!(["A", "B"]),
                None,
            ),
            "true_false" => (json!([]), json!(true), None),
            "fill_blank" => (json!([]), Value::Null, Some("reference")),
            "short_answer" | "calculation" | "comprehensive" => {
                (json!([]), Value::Null, Some("reference"))
            }
            _ => (
                json!([{"key": "A", "text": "Option A"}, {"key": "B", "text": "Option B"}]),
                json!("A"),
                None,
            ),
        };
        questions.push(json!({
            "type": question_type,
            "stem": format!("Generated question {}", index + 1),
            "options": options,
            "answer_json": answer_json,
            "reference_answer": reference_answer,
            "explanation": "generated explanation",
            "difficulty": input.difficulty,
            "default_score": 1.0,
            "scoring_rubric": [],
            "knowledge_point_ids": knowledge_point_ids,
            "page_numbers": page_numbers,
            "source_excerpt": "generated excerpt",
        }));
    }
    json!({"questions": questions}).to_string()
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
        self.calls.fetch_add(1, Ordering::SeqCst);
        let scripted = self
            .results
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| ScriptedResponse::Error("no scripted AI result".to_owned()));
        match scripted {
            ScriptedResponse::Text(content) => Ok(AiChatResult {
                content,
                usage: vec![attempt_usage(AiUsageStatus::Success)],
            }),
            ScriptedResponse::Error(message) => Err(AiClientError {
                kind: AiClientErrorKind::Http,
                message,
                retryable: false,
                http_status: Some(500),
                usage: vec![attempt_usage(AiUsageStatus::Error)],
            }),
            ScriptedResponse::ValidQuestions => {
                let input = self.state.generation_inputs.lock().unwrap().last().cloned();
                let Some(input) = input else {
                    return Err(no_script_error("missing generation prompt"));
                };
                Ok(AiChatResult {
                    content: valid_questions_json(&input),
                    usage: vec![attempt_usage(AiUsageStatus::Success)],
                })
            }
        }
    }

    async fn probe(
        &self,
        _connection: &AiConnection,
        _checks: &[aqb_application::ai::AiProbeCheck],
    ) -> AiProbeReport {
        AiProbeReport::default()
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
    prompt_state: Arc<PromptState>,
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
    let prompt_state = Arc::new(PromptState::default());
    let client = Arc::new(FakeAiClient::new(prompt_state.clone()));
    let prompt_builder = Arc::new(FakePromptBuilder::new(prompt_state.clone()));
    let ai_service = Arc::new(AiService::new(ai_repo, settings, keys, client.clone()));
    let service = Arc::new(GenerationService::new(
        generation_repo.clone(),
        content.clone(),
        document_repo,
        ai_service.clone(),
        prompt_builder,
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
        prompt_state,
        service,
    }
}

async fn set_question_binding(harness: &Harness, model_id: Option<&str>) {
    harness
        .ai_service
        .set_bindings(BTreeMap::from([(
            "question_generation".to_owned(),
            model_id.map(str::to_owned),
        )]))
        .await
        .expect("bind question generation");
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
    set_question_binding(harness, Some(model.id.as_str())).await;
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

async fn insert_page(
    harness: &Harness,
    document_id: &str,
    page_no: i64,
    status: &str,
    text: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO document_pages \
         (id, document_id, page_no, status, extraction_method, content_text, char_count, \
          created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'text', ?, ?, 1, 1)",
    )
    .bind(format!("{document_id}-page-{page_no}"))
    .bind(document_id)
    .bind(page_no)
    .bind(status)
    .bind(text)
    .bind(text.map(|value| value.chars().count() as i64).unwrap_or(0))
    .execute(harness.database.pool())
    .await
    .expect("insert page");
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

#[allow(clippy::too_many_arguments)]
async fn insert_knowledge_point(
    harness: &Harness,
    id: &str,
    bank_id: &str,
    name: &str,
    source_document_id: Option<&str>,
    source_pages: &[i64],
    description: Option<&str>,
    source_excerpt: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO knowledge_points \
         (id, bank_id, name, description, origin, source_document_id, source_page_numbers_json, \
          source_excerpt, status, sort_order, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'manual', ?, ?, ?, 'active', 0, 1, 1)",
    )
    .bind(id)
    .bind(bank_id)
    .bind(name)
    .bind(description)
    .bind(source_document_id)
    .bind(json!(source_pages).to_string())
    .bind(source_excerpt)
    .execute(harness.database.pool())
    .await
    .expect("insert knowledge point");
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

async fn count_questions(harness: &Harness) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM questions")
        .fetch_one(harness.database.pool())
        .await
        .expect("count questions")
}

async fn count_knowledge_points(harness: &Harness, bank_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM knowledge_points WHERE bank_id = ? AND deleted_at IS NULL",
    )
    .bind(bank_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("count knowledge points")
}

async fn count_usage(harness: &Harness, generation_id: &str, request_type: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM ai_usage_logs \
         WHERE generation_job_id = ? AND request_type = ? \
           AND related_entity_type = 'generation' AND related_entity_id = ?",
    )
    .bind(generation_id)
    .bind(request_type)
    .bind(generation_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("count usage")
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
    let outcome = QuestionGenerationHandler::new(harness.service.clone())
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

async fn create_and_run(
    harness: &Harness,
    request: CreateGeneration,
) -> (CreateGenerationResult, Result<JobOutcome, JobFailure>, Job) {
    let created = harness
        .service
        .create_generation(request)
        .await
        .expect("create generation");
    let job = claim(harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    (created, outcome, finished)
}

fn candidate_single_choice(stem: &str, kp_id: Option<&str>, page: i64) -> Value {
    let kp_ids: Vec<&str> = kp_id.map(|id| vec![id]).unwrap_or_default();
    json!({
        "type": "single_choice",
        "stem": stem,
        "options": [{"key": "A", "text": "Option A"}, {"key": "B", "text": "Option B"}],
        "answer_json": "A",
        "reference_answer": null,
        "explanation": "candidate explanation",
        "difficulty": "medium",
        "default_score": 1.0,
        "scoring_rubric": [],
        "knowledge_point_ids": kp_ids,
        "page_numbers": [page],
        "source_excerpt": "candidate excerpt",
    })
}

fn questions_response(candidates: Vec<Value>) -> String {
    json!({"questions": candidates}).to_string()
}

async fn list_questions(
    harness: &Harness,
    bank_id: &str,
    review: Option<ReviewFilter>,
) -> Vec<Question> {
    harness
        .content
        .list_questions(&QuestionFilter {
            bank_id: Some(bank_id.to_owned()),
            review_status: review,
            page_size: 100,
            ..QuestionFilter::default()
        })
        .await
        .expect("list questions")
        .items
}

fn last_generation_input(harness: &Harness) -> GenerationPromptInput {
    harness
        .prompt_state
        .generation_inputs
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("generation prompt input")
}

#[tokio::test]
async fn question_generation_validates_defaults_and_creates_clean_pending_questions() {
    let harness = setup().await;
    let model_id = create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    create_bank(&harness, "bank-2").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_page(&harness, "doc-1", 1, "succeeded", Some("Doc page one")).await;
    insert_chunk(
        &harness,
        "doc-1",
        0,
        &[1],
        "CHUNK_SHOULD_NOT_APPEAR_IN_KP_MODE",
    )
    .await;
    insert_document(&harness, "doc-unparsed", Some("bank-1"), 1, 0, "uploaded").await;
    insert_knowledge_point(
        &harness,
        "kp-1",
        "bank-1",
        "KP One",
        Some("doc-1"),
        &[1],
        Some("desc one"),
        Some("excerpt one"),
    )
    .await;
    insert_knowledge_point(
        &harness,
        "kp-other",
        "bank-2",
        "KP Other",
        Some("doc-1"),
        &[1],
        None,
        None,
    )
    .await;
    let other_category = harness
        .content
        .create_category(CreateCategory {
            bank_id: "bank-2".to_owned(),
            parent_id: None,
            name: "Other category".to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("category");

    let dependency_defaults: CreateGeneration = serde_json::from_value(json!({
        "bank_id": "bank-1",
        "knowledge_point_ids": ["kp-1"]
    }))
    .expect("deserialize defaults");
    assert!(dependency_defaults.auto_extract_knowledge);

    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: String::new(),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "missing-bank".to_owned(),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::NotFound(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                document_id: Some("doc-unparsed".to_owned()),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                knowledge_point_ids: vec!["kp-other".to_owned()],
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                knowledge_point_ids: vec!["kp-1".to_owned()],
                category_id: Some(other_category.id.clone()),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    for count in [0_i64, 51] {
        assert!(matches!(
            harness
                .service
                .create_generation(CreateGeneration {
                    bank_id: "bank-1".to_owned(),
                    knowledge_point_ids: vec!["kp-1".to_owned()],
                    count: Some(count),
                    ..CreateGeneration::default()
                })
                .await,
            Err(GenerationError::Validation(_))
        ));
    }
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                knowledge_point_ids: vec!["kp-1".to_owned()],
                question_types: Some(Vec::new()),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                knowledge_point_ids: vec!["kp-1".to_owned()],
                idempotency_key: Some("   ".to_owned()),
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::Validation(_))
    ));
    set_question_binding(&harness, None).await;
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                bank_id: "bank-1".to_owned(),
                knowledge_point_ids: vec!["kp-1".to_owned()],
                ..CreateGeneration::default()
            })
            .await,
        Err(GenerationError::ModelCapability(_))
    ));
    set_question_binding(&harness, Some(model_id.as_str())).await;
    assert_eq!(count_generations(&harness).await, 0);
    assert_eq!(count_generation_jobs(&harness).await, 0);

    let request = CreateGeneration {
        bank_id: "bank-1".to_owned(),
        knowledge_point_ids: vec!["kp-1".to_owned()],
        ..CreateGeneration::default()
    };
    let created = harness
        .service
        .create_generation(request.clone())
        .await
        .expect("create generation");
    assert!(created.created);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.task_type, GenerationTaskType::QuestionGeneration);
    assert_eq!(generation.status, GenerationStatus::Pending);
    assert_eq!(generation.bank_id.as_deref(), Some("bank-1"));
    assert_eq!(generation.document_id, None);
    assert_eq!(generation.model_id.as_deref(), Some(model_id.as_str()));
    assert_eq!(generation.params["task_type"], json!("question_generation"));
    assert_eq!(generation.params["bank_id"], json!("bank-1"));
    assert_eq!(generation.params["document_id"], Value::Null);
    assert_eq!(generation.params["knowledge_point_ids"], json!(["kp-1"]));
    assert_eq!(generation.params["category_id"], Value::Null);
    assert_eq!(generation.params["count"], json!(10));
    assert_eq!(
        generation.params["question_types"],
        json!([
            "single_choice",
            "multiple_choice",
            "true_false",
            "short_answer"
        ])
    );
    assert_eq!(generation.params["difficulty"], json!("medium"));
    assert_eq!(generation.params["model_id"], Value::Null);
    assert_eq!(generation.params["instructions"], Value::Null);
    assert_eq!(generation.params["auto_extract_knowledge"], json!(true));
    let job = harness
        .jobs
        .get(&created.job_id)
        .await
        .expect("job")
        .expect("job row");
    assert_eq!(job.kind, JobKind::QuestionGeneration);
    assert_eq!(job.status, JobStatus::Pending);
    assert_eq!(job.payload, json!({"generation_id": created.generation_id}));
    assert_eq!(job.related_entity_type.as_deref(), Some("generation"));
    assert_eq!(
        job.related_entity_id.as_deref(),
        Some(created.generation_id.as_str())
    );
    assert_eq!(job.max_attempts, 3);

    harness.client.push_valid_questions();
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    assert_eq!(
        outcome.expect("generation outcome").status,
        JobOutcomeStatus::Succeeded
    );
    assert_eq!(finished.status, JobStatus::Succeeded);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Succeeded);
    assert_eq!(generation.result_count, 10);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["requested"], json!(10));
    assert_eq!(result["generated"], json!(10));
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(result["auto_extracted"], json!(false));
    assert_eq!(result["truncated_source"], json!(false));
    assert_eq!(result["counts"]["total"], json!(10));
    assert_eq!(result["counts"]["pending_review"], json!(10));
    assert_eq!(result["counts"]["approved"], json!(0));
    assert_eq!(result["counts"]["rejected"], json!(0));

    let input = last_generation_input(&harness);
    assert_eq!(input.count, 10);
    assert_eq!(
        input.question_types,
        vec![
            "single_choice",
            "multiple_choice",
            "true_false",
            "short_answer"
        ]
    );
    assert_eq!(input.difficulty, "medium");
    assert_eq!(input.instructions, None);
    assert_eq!(input.allowed_pages, vec![1]);
    assert_eq!(input.allowed_knowledge_point_ids, vec!["kp-1"]);
    assert!(input.source_text.contains("kp-1"));
    assert!(input.source_text.contains("KP One"));
    assert!(input.source_text.contains("desc one"));
    assert!(input.source_text.contains("excerpt one"));
    assert!(!input
        .source_text
        .contains("CHUNK_SHOULD_NOT_APPEAR_IN_KP_MODE"));
    assert!(!input.truncated);

    let default_page = harness
        .content
        .list_questions(&QuestionFilter {
            bank_id: Some("bank-1".to_owned()),
            ..QuestionFilter::default()
        })
        .await
        .expect("default list");
    assert_eq!(default_page.total, 0);
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::All)).await;
    assert_eq!(questions.len(), 10);
    let mut types: Vec<QuestionType> = Vec::new();
    for question in &questions {
        assert_eq!(question.created_via, QuestionOrigin::Ai);
        assert_eq!(question.review_status, ReviewStatus::PendingReview);
        assert!(question.ai_generated);
        assert_eq!(
            question.ai_generation_job_id.as_deref(),
            Some(created.generation_id.as_str())
        );
        assert_eq!(question.current_version_no, 1);
        assert_eq!(question.revision, 1);
        assert_eq!(question.source.document_id.as_deref(), Some("doc-1"));
        assert_eq!(question.source.page_numbers, vec![1]);
        let snapshot = question.source.snapshot.as_ref().expect("source snapshot");
        assert_eq!(snapshot.document_id, "doc-1");
        assert_eq!(snapshot.title, "Doc doc-1");
        assert_eq!(snapshot.original_filename, "doc-1.pdf");
        assert_eq!(snapshot.page_numbers, vec![1]);
        assert_eq!(question.knowledge_points.len(), 1);
        assert_eq!(question.knowledge_points[0].id, "kp-1");
        assert!(question.knowledge_points[0].is_primary);
        assert_eq!(question.reviewed_at, None);
        assert_eq!(question.rejected_reason, None);
        assert_eq!(question.default_score, 1.0);
        if !types.contains(&question.question_type) {
            types.push(question.question_type);
        }
        let versions = harness
            .content
            .list_question_versions(&question.id)
            .await
            .expect("versions");
        assert_eq!(versions.items.len(), 1);
        assert_eq!(versions.items[0].version_no, 1);
        assert_eq!(versions.items[0].change_type, ChangeType::AiGenerate);
    }
    assert_eq!(types.len(), 4);

    let items = harness
        .generation_repo
        .list_items(&created.generation_id)
        .await
        .expect("items");
    assert_eq!(items.len(), 10);
    for (index, item) in items.iter().enumerate() {
        assert_eq!(item.item_index, index as i64);
        assert!(item.question_id.is_some());
        assert_eq!(item.review_status, ReviewStatus::PendingReview);
        assert_eq!(item.reviewed_at, None);
        assert_eq!(item.rejected_reason, None);
        assert!(item.question_snapshot["stem"].is_string());
        assert_eq!(item.question_snapshot["bank_id"], json!("bank-1"));
        assert_eq!(
            item.question_snapshot["source"]["document_id"],
            json!("doc-1")
        );
    }
    assert_eq!(
        count_usage(&harness, &created.generation_id, "question_generation").await,
        1
    );
}

#[tokio::test]
async fn invalid_candidates_are_skipped_and_partial_or_failed() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_page(&harness, "doc-1", 1, "succeeded", Some("Doc page one")).await;
    insert_knowledge_point(
        &harness,
        "kp-1",
        "bank-1",
        "KP One",
        Some("doc-1"),
        &[1],
        None,
        None,
    )
    .await;
    let mut bad_type = candidate_single_choice("Bad type", Some("kp-1"), 1);
    bad_type["type"] = json!("essay");
    let candidates = vec![
        bad_type,
        candidate_single_choice("   ", Some("kp-1"), 1),
        candidate_single_choice("Duplicate stem", Some("kp-1"), 1),
        candidate_single_choice("Duplicate   stem", Some("kp-1"), 1),
        candidate_single_choice("Bad knowledge point", Some("missing-kp"), 1),
        candidate_single_choice("Bad page", Some("kp-1"), 99),
        candidate_single_choice("Valid one", Some("kp-1"), 1),
        candidate_single_choice("Valid two", Some("kp-1"), 1),
        candidate_single_choice("Valid three", Some("kp-1"), 1),
    ];
    harness.client.push_success(&questions_response(candidates));
    let (created, outcome, finished) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-1".to_owned()],
            count: Some(5),
            ..CreateGeneration::default()
        },
    )
    .await;
    let outcome = outcome.expect("partial generation");
    assert_eq!(outcome.status, JobOutcomeStatus::Partial);
    assert_eq!(finished.status, JobStatus::Partial);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Partial);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["requested"], json!(5));
    assert_eq!(result["generated"], json!(4));
    let skipped = result["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 5);
    assert_eq!(skipped[0]["index"], json!(0));
    assert!(skipped[0]["reason"]
        .as_str()
        .expect("reason")
        .contains("未知题型"));
    assert_eq!(skipped[1]["index"], json!(1));
    assert!(skipped[1]["reason"]
        .as_str()
        .expect("reason")
        .contains("题干不能为空"));
    assert_eq!(skipped[2]["index"], json!(3));
    assert!(skipped[2]["reason"]
        .as_str()
        .expect("reason")
        .contains("重复"));
    assert_eq!(skipped[3]["index"], json!(4));
    assert!(skipped[3]["reason"]
        .as_str()
        .expect("reason")
        .contains("知识点 ID 不在允许范围"));
    assert_eq!(skipped[4]["index"], json!(5));
    assert!(skipped[4]["reason"]
        .as_str()
        .expect("reason")
        .contains("来源页码不在允许范围"));
    assert_eq!(result["counts"]["total"], json!(4));
    assert_eq!(result["counts"]["pending_review"], json!(4));
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    assert_eq!(questions.len(), 4);
    assert_eq!(
        harness
            .generation_repo
            .list_items(&created.generation_id)
            .await
            .expect("items")
            .len(),
        4
    );

    let mut all_invalid = candidate_single_choice("Bad type two", Some("kp-1"), 1);
    all_invalid["type"] = json!("essay");
    harness.client.push_success(&questions_response(vec![
        all_invalid,
        candidate_single_choice("Bad page two", Some("kp-1"), 99),
    ]));
    let (failed, outcome, finished) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-1".to_owned()],
            count: Some(2),
            ..CreateGeneration::default()
        },
    )
    .await;
    let failure = outcome.expect_err("all invalid fails");
    assert_eq!(failure.code, "generation_failed");
    assert!(!failure.retryable);
    assert_eq!(finished.status, JobStatus::Failed);
    let generation = harness
        .generation_repo
        .get_generation(&failed.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Failed);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["requested"], json!(2));
    assert_eq!(result["generated"], json!(0));
    assert_eq!(result["skipped"].as_array().expect("skipped").len(), 2);
    assert_eq!(result["counts"]["total"], json!(0));
    assert_eq!(generation.result_count, 0);
    assert!(harness
        .generation_repo
        .list_items(&failed.generation_id)
        .await
        .expect("items")
        .is_empty());
    assert_eq!(count_questions(&harness).await, 4);

    harness.client.push_success("this is not json");
    let (invalid_json, outcome, finished) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-1".to_owned()],
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    let failure = outcome.expect_err("invalid json fails");
    assert_eq!(failure.code, "generation_failed");
    assert_eq!(finished.status, JobStatus::Failed);
    let generation = harness
        .generation_repo
        .get_generation(&invalid_json.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Failed);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["generated"], json!(0));
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(generation.result_count, 0);
    assert!(harness
        .generation_repo
        .list_items(&invalid_json.generation_id)
        .await
        .expect("items")
        .is_empty());
    assert_eq!(count_questions(&harness).await, 4);
}

#[tokio::test]
async fn auto_extract_knowledge_feeds_generation_and_falls_back() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-auto", Some("bank-1"), 2, 2, "parsed").await;
    insert_page(&harness, "doc-auto", 1, "succeeded", Some("Page one")).await;
    insert_page(&harness, "doc-auto", 2, "succeeded", Some("Page two")).await;
    insert_chunk(&harness, "doc-auto", 0, &[1], "AUTO_CHUNK_ONE").await;
    insert_chunk(&harness, "doc-auto", 1, &[2], "AUTO_CHUNK_TWO").await;

    harness.client.push_success(
        &json!({
            "knowledge_points": [{
                "name": "Auto One",
                "description": "desc one",
                "page_numbers": [1],
                "source_excerpt": "excerpt one"
            }]
        })
        .to_string(),
    );
    harness.client.push_success(
        &json!({
            "knowledge_points": [{
                "name": "Auto Two",
                "description": "desc two",
                "page_numbers": [2],
                "source_excerpt": "excerpt two"
            }]
        })
        .to_string(),
    );
    harness.client.push_valid_questions();
    let (created, outcome, finished) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-auto".to_owned()),
            count: Some(2),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("auto extraction generation").status,
        JobOutcomeStatus::Succeeded
    );
    assert_eq!(finished.status, JobStatus::Succeeded);
    let generation = harness
        .generation_repo
        .get_generation(&created.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Succeeded);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["auto_extracted"], json!(true));
    assert_eq!(result["truncated_source"], json!(false));
    assert_eq!(result["requested"], json!(2));
    assert_eq!(result["generated"], json!(2));

    let points = harness
        .content
        .list_knowledge_points(KnowledgePointFilter {
            bank_id: Some("bank-1".to_owned()),
            ..KnowledgePointFilter::default()
        })
        .await
        .expect("list knowledge points")
        .items;
    assert_eq!(points.len(), 2);
    let auto_one = points
        .iter()
        .find(|point| point.name == "Auto One")
        .expect("auto one");
    assert_eq!(auto_one.origin, KnowledgeOrigin::Ai);
    assert_eq!(auto_one.source_document_id.as_deref(), Some("doc-auto"));
    assert_eq!(auto_one.source_page_numbers, vec![1]);
    assert_eq!(
        auto_one.source_ai_job_id.as_deref(),
        Some(created.generation_id.as_str())
    );
    let auto_two = points
        .iter()
        .find(|point| point.name == "Auto Two")
        .expect("auto two");
    assert_eq!(auto_two.source_page_numbers, vec![2]);
    let point_ids: Vec<String> = points.iter().map(|point| point.id.clone()).collect();
    let input = last_generation_input(&harness);
    assert_eq!(input.count, 2);
    assert_eq!(input.allowed_pages, vec![1, 2]);
    assert_eq!(input.allowed_knowledge_point_ids.len(), 2);
    for point_id in &point_ids {
        assert!(input.allowed_knowledge_point_ids.contains(point_id));
    }
    assert!(input.source_text.contains("Auto One"));
    assert!(input.source_text.contains("desc one"));
    assert!(input.source_text.contains("excerpt one"));
    assert!(input.source_text.contains("Auto Two"));
    assert!(!input.source_text.contains("AUTO_CHUNK_ONE"));
    assert!(!input.source_text.contains("AUTO_CHUNK_TWO"));

    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    assert_eq!(questions.len(), 2);
    for question in &questions {
        assert_eq!(question.source.document_id.as_deref(), Some("doc-auto"));
        assert_eq!(question.knowledge_points.len(), 1);
        assert!(point_ids.contains(&question.knowledge_points[0].id));
    }
    assert_eq!(
        count_usage(&harness, &created.generation_id, "knowledge_extraction").await,
        2
    );
    assert_eq!(
        count_usage(&harness, &created.generation_id, "question_generation").await,
        1
    );

    harness.client.push_error("auto extraction failed one");
    harness.client.push_error("auto extraction failed two");
    harness.client.push_valid_questions();
    let (requested_fallback, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-auto".to_owned()),
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("failed auto extraction falls back").status,
        JobOutcomeStatus::Succeeded
    );
    let generation = harness
        .generation_repo
        .get_generation(&requested_fallback.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Succeeded);
    assert_eq!(
        generation.result.expect("result")["auto_extracted"],
        json!(false)
    );
    let input = last_generation_input(&harness);
    assert_eq!(input.allowed_pages, vec![1, 2]);
    assert!(input.allowed_knowledge_point_ids.is_empty());
    assert!(input.source_text.contains("AUTO_CHUNK_ONE"));
    assert!(input.source_text.contains("AUTO_CHUNK_TWO"));
    assert!(input.source_text.contains("[pages 1]"));
    assert!(!input.truncated);
    let fallback_questions =
        list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    let fallback_question = fallback_questions
        .iter()
        .find(|question| {
            question.ai_generation_job_id.as_deref()
                == Some(requested_fallback.generation_id.as_str())
        })
        .expect("fallback question");
    assert_eq!(
        fallback_question.source.document_id.as_deref(),
        Some("doc-auto")
    );
    assert!(fallback_question.knowledge_points.is_empty());

    harness.client.push_success(r#"{"knowledge_points":[]}"#);
    harness.client.push_success(r#"{"knowledge_points":[]}"#);
    harness.client.push_valid_questions();
    let (empty_fallback, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-auto".to_owned()),
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("empty auto extraction falls back").status,
        JobOutcomeStatus::Succeeded
    );
    let generation = harness
        .generation_repo
        .get_generation(&empty_fallback.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Succeeded);
    assert_eq!(
        generation.result.expect("result")["auto_extracted"],
        json!(false)
    );
    let input = last_generation_input(&harness);
    assert!(input.source_text.contains("AUTO_CHUNK_ONE"));
    assert!(input.source_text.contains("AUTO_CHUNK_TWO"));
    assert_eq!(count_knowledge_points(&harness, "bank-1").await, 2);
}

#[tokio::test]
async fn generation_idempotency_and_retry_do_not_duplicate_questions() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_page(&harness, "doc-1", 1, "succeeded", Some("Doc page one")).await;
    insert_knowledge_point(
        &harness,
        "kp-1",
        "bank-1",
        "KP One",
        Some("doc-1"),
        &[1],
        None,
        None,
    )
    .await;
    let request = CreateGeneration {
        bank_id: "bank-1".to_owned(),
        knowledge_point_ids: vec!["kp-1".to_owned()],
        count: Some(1),
        instructions: Some("  focus  ".to_owned()),
        idempotency_key: Some("key-1".to_owned()),
        ..CreateGeneration::default()
    };
    let first = harness
        .service
        .create_generation(request.clone())
        .await
        .expect("first create");
    assert!(first.created);
    let repeated = harness
        .service
        .create_generation(request.clone())
        .await
        .expect("repeat create");
    assert!(!repeated.created);
    assert_eq!(repeated.generation_id, first.generation_id);
    assert_eq!(repeated.job_id, first.job_id);
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);
    assert!(matches!(
        harness
            .service
            .create_generation(CreateGeneration {
                instructions: Some("different".to_owned()),
                ..request.clone()
            })
            .await,
        Err(GenerationError::Conflict(_))
    ));
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);

    harness.client.push_valid_questions();
    let job = claim(&harness, "worker-1").await;
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false))).await;
    assert_eq!(
        outcome.expect("generation outcome").status,
        JobOutcomeStatus::Succeeded
    );
    assert_eq!(finished.status, JobStatus::Succeeded);
    assert_eq!(count_questions(&harness).await, 1);
    assert_eq!(
        harness
            .generation_repo
            .list_items(&first.generation_id)
            .await
            .expect("items")
            .len(),
        1
    );
    let calls_before = harness.client.calls.load(Ordering::SeqCst);
    let ctx = job_context(&harness, &job, "worker-1", Arc::new(AtomicBool::new(false)));
    let repeated_outcome = QuestionGenerationHandler::new(harness.service.clone())
        .handle(&job, &ctx)
        .await
        .expect("terminal generation returns existing result");
    assert_eq!(repeated_outcome.status, JobOutcomeStatus::Succeeded);
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), calls_before);
    assert_eq!(count_questions(&harness).await, 1);
    assert_eq!(
        harness
            .generation_repo
            .list_items(&first.generation_id)
            .await
            .expect("items")
            .len(),
        1
    );

    let second = harness
        .service
        .create_generation(CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-1".to_owned()],
            count: Some(1),
            idempotency_key: Some("key-2".to_owned()),
            ..CreateGeneration::default()
        })
        .await
        .expect("second generation");
    let job = claim(&harness, "worker-1").await;
    let current_fence = JobFence {
        job_id: job.id.clone(),
        worker_id: "worker-1".to_owned(),
        attempt: job.attempt,
    };
    assert!(harness
        .generation_repo
        .mark_generation_running(&current_fence, &second.generation_id, now_ms())
        .await
        .expect("mark running"));
    let draft = QuestionDraft {
        question_type: QuestionType::SingleChoice,
        stem: "Fence question".to_owned(),
        options: vec![
            QuestionOption {
                key: "A".to_owned(),
                text: "Option A".to_owned(),
            },
            QuestionOption {
                key: "B".to_owned(),
                text: "Option B".to_owned(),
            },
        ],
        answer_json: Some(json!("A")),
        reference_answer: None,
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 1.0,
        scoring_rubric: Vec::new(),
        category_id: None,
        knowledge_point_ids: vec!["kp-1".to_owned()],
        primary_knowledge_point_id: Some("kp-1".to_owned()),
        tag_ids: Vec::new(),
        source: QuestionSource {
            document_id: Some("doc-1".to_owned()),
            page_numbers: vec![1],
            snapshot: None,
            excerpt: None,
        },
    };
    let record = harness
        .content
        .prepare_ai_question("bank-1", draft, &second.generation_id, now_ms())
        .await
        .expect("prepare record");
    let wrong_fence = JobFence {
        job_id: job.id.clone(),
        worker_id: "worker-2".to_owned(),
        attempt: job.attempt,
    };
    let wrong_job = harness
        .generation_repo
        .finalize_question_generation(
            &wrong_fence,
            &second.generation_id,
            &job.id,
            GenerationStatus::Succeeded,
            &json!({"requested": 1}),
            &[record],
            now_ms(),
        )
        .await
        .expect("finalize with wrong fence");
    assert!(wrong_job.is_none());
    assert_eq!(count_questions(&harness).await, 1);
    assert!(harness
        .generation_repo
        .list_items(&second.generation_id)
        .await
        .expect("items")
        .is_empty());
    let running = harness
        .generation_repo
        .get_generation(&second.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(running.status, GenerationStatus::Running);

    harness
        .jobs
        .cancel(&job.id, now_ms())
        .await
        .expect("cancel job");
    let calls_before = harness.client.calls.load(Ordering::SeqCst);
    let (outcome, finished) =
        execute_claimed(&harness, &job, "worker-1", Arc::new(AtomicBool::new(true))).await;
    assert_eq!(
        outcome.expect("cancelled generation").status,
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
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), calls_before);
    assert_eq!(count_questions(&harness).await, 1);
    assert!(harness
        .generation_repo
        .list_items(&second.generation_id)
        .await
        .expect("items")
        .is_empty());
    assert_eq!(
        count_usage(&harness, &second.generation_id, "question_generation").await,
        0
    );
}

#[tokio::test]
async fn source_document_attribution_rules() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    for (document_id, page) in [("doc-a", 1_i64), ("doc-b", 2_i64)] {
        insert_document(&harness, document_id, Some("bank-1"), 1, 1, "parsed").await;
        insert_page(
            &harness,
            document_id,
            page,
            "succeeded",
            Some("Document page"),
        )
        .await;
    }
    insert_document(
        &harness,
        "doc-req",
        Some("bank-1"),
        2,
        1,
        "partially_parsed",
    )
    .await;
    insert_page(
        &harness,
        "doc-req",
        1,
        "succeeded",
        Some("Request page one"),
    )
    .await;
    insert_page(&harness, "doc-req", 2, "failed", None).await;
    insert_chunk(&harness, "doc-req", 0, &[1], "CHUNK_REQ_MARKER").await;
    insert_chunk(&harness, "doc-req", 1, &[2], "CHUNK_FAILED_PAGE_MARKER").await;
    insert_document(&harness, "doc-deleted", Some("bank-1"), 1, 1, "parsed").await;
    sqlx::query("UPDATE documents SET deleted_at = 1 WHERE id = 'doc-deleted'")
        .execute(harness.database.pool())
        .await
        .expect("soft delete source document");
    insert_document(&harness, "doc-long", Some("bank-1"), 1, 1, "parsed").await;
    insert_page(&harness, "doc-long", 1, "succeeded", Some("Long page")).await;
    let long_text = format!("LONG_START{}", "X".repeat(13_000));
    insert_chunk(&harness, "doc-long", 0, &[1], &long_text).await;
    insert_knowledge_point(
        &harness,
        "kp-a",
        "bank-1",
        "A",
        Some("doc-a"),
        &[1],
        Some("desc A"),
        Some("ex A"),
    )
    .await;
    insert_knowledge_point(
        &harness,
        "kp-b",
        "bank-1",
        "B",
        Some("doc-a"),
        &[2],
        Some("desc B"),
        Some("ex B"),
    )
    .await;
    insert_knowledge_point(
        &harness,
        "kp-c",
        "bank-1",
        "C",
        Some("doc-b"),
        &[2],
        Some("desc C"),
        Some("ex C"),
    )
    .await;
    insert_knowledge_point(
        &harness,
        "kp-d",
        "bank-1",
        "D",
        None,
        &[1],
        Some("desc D"),
        Some("ex D"),
    )
    .await;
    insert_knowledge_point(
        &harness,
        "kp-e",
        "bank-1",
        "E",
        Some("doc-deleted"),
        &[1],
        Some("desc E"),
        Some("ex E"),
    )
    .await;

    harness
        .client
        .push_success(&questions_response(vec![candidate_single_choice(
            "Shared document question",
            Some("kp-a"),
            1,
        )]));
    let (shared, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-req".to_owned()),
            knowledge_point_ids: vec!["kp-b".to_owned(), "kp-a".to_owned()],
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("shared document generation").status,
        JobOutcomeStatus::Succeeded
    );
    let input = last_generation_input(&harness);
    assert_eq!(input.allowed_pages, vec![1, 2]);
    assert_eq!(
        input.allowed_knowledge_point_ids,
        vec!["kp-a".to_owned(), "kp-b".to_owned()]
    );
    assert!(input.source_text.contains("kp-a"));
    assert!(input.source_text.contains("desc A"));
    assert!(input.source_text.contains("ex A"));
    assert!(input.source_text.contains("kp-b"));
    assert!(!input.source_text.contains("CHUNK_REQ_MARKER"));
    assert!(!input.source_text.contains("CHUNK_DOC_B_MARKER"));
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    let question = questions
        .iter()
        .find(|question| {
            question.ai_generation_job_id.as_deref() == Some(shared.generation_id.as_str())
        })
        .expect("shared question");
    assert_eq!(question.source.document_id.as_deref(), Some("doc-a"));
    assert_eq!(question.source.page_numbers, vec![1]);
    let snapshot = question.source.snapshot.as_ref().expect("snapshot");
    assert_eq!(snapshot.document_id, "doc-a");
    assert_eq!(snapshot.title, "Doc doc-a");
    assert_eq!(snapshot.page_numbers, vec![1]);

    harness
        .client
        .push_success(&questions_response(vec![candidate_single_choice(
            "Multiple documents question",
            Some("kp-a"),
            1,
        )]));
    let (multiple, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-req".to_owned()),
            knowledge_point_ids: vec!["kp-a".to_owned(), "kp-c".to_owned()],
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("multiple documents generation").status,
        JobOutcomeStatus::Succeeded
    );
    let input = last_generation_input(&harness);
    assert!(input.source_text.contains("desc C"));
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    let question = questions
        .iter()
        .find(|question| {
            question.ai_generation_job_id.as_deref() == Some(multiple.generation_id.as_str())
        })
        .expect("multiple documents question");
    assert_eq!(question.source.document_id, None);
    assert!(question.source.snapshot.is_none());

    harness
        .client
        .push_success(&questions_response(vec![candidate_single_choice(
            "No document question",
            Some("kp-a"),
            1,
        )]));
    let (no_document, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-a".to_owned(), "kp-d".to_owned()],
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("no document generation").status,
        JobOutcomeStatus::Succeeded
    );
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    let question = questions
        .iter()
        .find(|question| {
            question.ai_generation_job_id.as_deref() == Some(no_document.generation_id.as_str())
        })
        .expect("no document question");
    assert_eq!(question.source.document_id, None);
    assert!(question.source.snapshot.is_none());

    harness
        .client
        .push_success(&questions_response(vec![candidate_single_choice(
            "Deleted document question",
            Some("kp-e"),
            1,
        )]));
    let (deleted, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            knowledge_point_ids: vec!["kp-e".to_owned()],
            count: Some(1),
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("deleted document generation").status,
        JobOutcomeStatus::Succeeded
    );
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    let question = questions
        .iter()
        .find(|question| {
            question.ai_generation_job_id.as_deref() == Some(deleted.generation_id.as_str())
        })
        .expect("deleted document question");
    assert_eq!(question.source.document_id, None);
    assert!(question.source.snapshot.is_none());

    harness.client.push_success(&questions_response(vec![
        candidate_single_choice("Failed page question", None, 2),
        candidate_single_choice("Document page question", None, 1),
    ]));
    let (document_pages, outcome, finished) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-req".to_owned()),
            count: Some(2),
            auto_extract_knowledge: false,
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("document page generation").status,
        JobOutcomeStatus::Partial
    );
    assert_eq!(finished.status, JobStatus::Partial);
    let generation = harness
        .generation_repo
        .get_generation(&document_pages.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Partial);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["requested"], json!(2));
    assert_eq!(result["generated"], json!(1));
    assert_eq!(result["auto_extracted"], json!(false));
    assert_eq!(result["truncated_source"], json!(false));
    let skipped = result["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0]["index"], json!(0));
    assert!(skipped[0]["reason"]
        .as_str()
        .expect("reason")
        .contains("来源页码不在允许范围"));
    let input = last_generation_input(&harness);
    assert_eq!(input.allowed_pages, vec![1]);
    assert!(input.allowed_knowledge_point_ids.is_empty());
    assert!(input.source_text.contains("CHUNK_REQ_MARKER"));
    assert!(input.source_text.contains("[pages 1]"));
    assert!(!input.source_text.contains("CHUNK_FAILED_PAGE_MARKER"));
    assert!(!input.source_text.contains("kp-a"));
    let questions = list_questions(&harness, "bank-1", Some(ReviewFilter::PendingReview)).await;
    let question = questions
        .iter()
        .find(|question| {
            question.ai_generation_job_id.as_deref() == Some(document_pages.generation_id.as_str())
        })
        .expect("document page question");
    assert_eq!(question.source.document_id.as_deref(), Some("doc-req"));
    assert_eq!(question.source.page_numbers, vec![1]);
    assert!(question.knowledge_points.is_empty());
    let snapshot = question.source.snapshot.as_ref().expect("snapshot");
    assert_eq!(snapshot.document_id, "doc-req");
    assert_eq!(snapshot.page_numbers, vec![1]);

    harness
        .client
        .push_success(&questions_response(vec![candidate_single_choice(
            "Truncated question",
            None,
            1,
        )]));
    let (truncated, outcome, _) = create_and_run(
        &harness,
        CreateGeneration {
            bank_id: "bank-1".to_owned(),
            document_id: Some("doc-long".to_owned()),
            count: Some(1),
            auto_extract_knowledge: false,
            ..CreateGeneration::default()
        },
    )
    .await;
    assert_eq!(
        outcome.expect("truncated generation").status,
        JobOutcomeStatus::Succeeded
    );
    let generation = harness
        .generation_repo
        .get_generation(&truncated.generation_id)
        .await
        .expect("generation")
        .expect("row");
    assert_eq!(generation.status, GenerationStatus::Succeeded);
    let result = generation.result.clone().expect("result");
    assert_eq!(result["truncated_source"], json!(true));
    let input = last_generation_input(&harness);
    assert!(input.truncated);
    assert_eq!(input.source_text.chars().count(), 12_000);
    assert!(input.source_text.starts_with("[pages 1]\nLONG_START"));
}

#[tokio::test]
async fn generation_idempotency_replays_before_mutable_checks() {
    let harness = setup().await;
    create_provider_and_binding(&harness).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", Some("bank-1"), 1, 1, "parsed").await;
    insert_page(&harness, "doc-1", 1, "succeeded", Some("Doc page one")).await;
    insert_chunk(&harness, "doc-1", 0, &[1], "Doc page one").await;
    insert_knowledge_point(
        &harness,
        "kp-1",
        "bank-1",
        "KP One",
        Some("doc-1"),
        &[1],
        None,
        None,
    )
    .await;
    let request = CreateGeneration {
        bank_id: "bank-1".to_owned(),
        knowledge_point_ids: vec!["kp-1".to_owned()],
        count: Some(1),
        instructions: Some("  focus  ".to_owned()),
        idempotency_key: Some("replay-generation".to_owned()),
        ..CreateGeneration::default()
    };
    let first = harness
        .service
        .create_generation(request.clone())
        .await
        .expect("first generation");
    assert!(first.created);
    sqlx::query("UPDATE knowledge_points SET deleted_at = 1, status = 'archived' WHERE id = ?")
        .bind("kp-1")
        .execute(harness.database.pool())
        .await
        .expect("soft delete knowledge point");
    sqlx::query("UPDATE documents SET deleted_at = 1, status = 'cancelled' WHERE id = ?")
        .bind("doc-1")
        .execute(harness.database.pool())
        .await
        .expect("soft delete document");
    set_question_binding(&harness, None).await;
    let replay = harness
        .service
        .create_generation(request.clone())
        .await
        .expect("replay after source/binding change");
    assert!(!replay.created);
    assert_eq!(replay.generation_id, first.generation_id);
    assert_eq!(replay.job_id, first.job_id);
    let mut different = request;
    different.count = Some(0);
    let conflict = harness
        .service
        .create_generation(different)
        .await
        .expect_err("same key with different invalid params must conflict");
    assert!(
        matches!(conflict, GenerationError::Conflict(_)),
        "{conflict:?}"
    );
    assert_eq!(count_generations(&harness).await, 1);
    assert_eq!(count_generation_jobs(&harness).await, 1);
}
