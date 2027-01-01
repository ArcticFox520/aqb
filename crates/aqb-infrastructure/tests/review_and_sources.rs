use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiMessage, AiProbeReport, AiPromptBuilder, AiService,
    CreateModel, CreateProvider, GenerationPromptInput, KnowledgeExtractionPrompt,
};
use aqb_application::content::{ContentError, ContentService, CreateQuestion, ReviewQuestion};
use aqb_application::generation::{
    CreateGeneration, CreateGenerationResult, GenerationConfig, GenerationError, GenerationFilter,
    GenerationRepository, GenerationService, QuestionGenerationHandler,
};
use aqb_application::jobs::{JobContext, JobFence, JobHandler, JobOutcomeStatus};
use aqb_application::repositories::JobRepository;
use aqb_common::now_ms;
use aqb_domain::content::{Difficulty, QuestionOption, QuestionType, ReviewAction, ReviewStatus};
use aqb_domain::{AiUsageStatus, GenerationItem, GenerationStatus, GenerationTaskType, JobStatus};
use aqb_infrastructure::ai::{SecretApiKeyStore, SqliteAiRepository};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::generation::SqliteGenerationRepository;
use aqb_infrastructure::repositories::{SqliteJobRepository, SqliteSettingsRepository};
use aqb_infrastructure::{DataPaths, Database, SecretStore};
use async_trait::async_trait;
use serde_json::{json, Value};
use tempfile::tempdir;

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

fn attempt_usage(status: AiUsageStatus) -> AiAttemptUsage {
    AiAttemptUsage {
        request_type: "chat".to_owned(),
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
            usage: vec![attempt_usage(AiUsageStatus::Success)],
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

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    content: Arc<ContentService>,
    generation_repo: Arc<SqliteGenerationRepository>,
    ai_service: Arc<AiService>,
    jobs: Arc<SqliteJobRepository>,
    client: Arc<FakeAiClient>,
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
    let service = Arc::new(GenerationService::new(
        generation_repo.clone(),
        content.clone(),
        document_repo,
        ai_service.clone(),
        Arc::new(FakePromptBuilder),
        client.clone(),
        GenerationConfig::default(),
    ));
    let jobs = Arc::new(SqliteJobRepository::new(database.clone()));
    Harness {
        _temp: temp,
        database,
        content,
        generation_repo,
        ai_service,
        jobs,
        client,
        service,
    }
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

async fn insert_document(harness: &Harness, document_id: &str, page_count: i64) {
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

async fn insert_knowledge_point(
    harness: &Harness,
    id: &str,
    bank_id: &str,
    name: &str,
    source_document_id: Option<&str>,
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

async fn create_provider_and_binding(harness: &Harness, api_key: Option<&str>) -> String {
    let provider = harness
        .ai_service
        .create_provider(CreateProvider {
            name: "Local".to_owned(),
            base_url: "http://localhost:1234/v1".to_owned(),
            api_key: api_key.map(str::to_owned),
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
            "question_generation".to_owned(),
            Some(model.id.clone()),
        )]))
        .await
        .expect("bind");
    model.id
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

fn questions_response(candidates: Vec<Value>) -> String {
    json!({"questions": candidates}).to_string()
}

async fn run_generation_with_response(
    harness: &Harness,
    bank_id: &str,
    kp_id: &str,
    count: i64,
    response: &str,
) -> CreateGenerationResult {
    harness.client.push_success(response);
    let created = harness
        .service
        .create_generation(CreateGeneration {
            bank_id: bank_id.to_owned(),
            knowledge_point_ids: vec![kp_id.to_owned()],
            count: Some(count),
            ..CreateGeneration::default()
        })
        .await
        .expect("create generation");
    let job = harness
        .jobs
        .claim_next("worker-1", now_ms() + 60_000, now_ms())
        .await
        .expect("claim")
        .expect("job");
    let ctx = JobContext::new(
        JobFence {
            job_id: job.id.clone(),
            worker_id: "worker-1".to_owned(),
            attempt: job.attempt,
        },
        harness.jobs.clone(),
        Arc::new(AtomicBool::new(false)),
    );
    let outcome = QuestionGenerationHandler::new(harness.service.clone())
        .handle(&job, &ctx)
        .await
        .expect("generation handler");
    assert_eq!(outcome.status, JobOutcomeStatus::Succeeded);
    harness
        .jobs
        .complete(
            &job.id,
            "worker-1",
            job.attempt,
            JobStatus::Succeeded,
            outcome.result.as_ref(),
            now_ms(),
        )
        .await
        .expect("complete job");
    created
}

async fn run_generation(
    harness: &Harness,
    bank_id: &str,
    kp_id: &str,
    count: i64,
) -> CreateGenerationResult {
    let response = questions_response(valid_candidates(count as usize, kp_id));
    run_generation_with_response(harness, bank_id, kp_id, count, &response).await
}

fn source_question_request(
    bank_id: &str,
    source_document_id: Option<&str>,
    source_page_numbers: &[i64],
) -> CreateQuestion {
    CreateQuestion {
        bank_id: bank_id.to_owned(),
        category_id: None,
        question_type: QuestionType::SingleChoice,
        stem: "Source question".to_owned(),
        options: vec![
            QuestionOption {
                key: "A".to_owned(),
                text: "Alpha".to_owned(),
            },
            QuestionOption {
                key: "B".to_owned(),
                text: "Beta".to_owned(),
            },
        ],
        answer_json: Some(json!("A")),
        reference_answer: None,
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 1.0,
        scoring_rubric: Vec::new(),
        knowledge_point_ids: Vec::new(),
        primary_knowledge_point_id: None,
        tag_ids: Vec::new(),
        source_document_id: source_document_id.map(str::to_owned),
        source_page_numbers: source_page_numbers.to_vec(),
        source_excerpt: None,
    }
}

fn find_item<'a>(items: &'a [GenerationItem], question_id: &str) -> &'a GenerationItem {
    items
        .iter()
        .find(|item| item.question_id.as_deref() == Some(question_id))
        .expect("generation item")
}

async fn items_for(harness: &Harness, generation_id: &str) -> Vec<GenerationItem> {
    harness
        .generation_repo
        .list_items(generation_id)
        .await
        .expect("list items")
}

#[tokio::test]
async fn review_syncs_question_items_events_and_rejects_non_pending() {
    let harness = setup().await;
    create_provider_and_binding(&harness, None).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", 3).await;
    insert_knowledge_point(&harness, "kp-1", "bank-1", "KP One", Some("doc-1"), &[1]).await;
    let created = run_generation(&harness, "bank-1", "kp-1", 3).await;
    let items = items_for(&harness, &created.generation_id).await;
    assert_eq!(items.len(), 3);
    let question_ids: Vec<String> = items
        .iter()
        .map(|item| item.question_id.clone().expect("question id"))
        .collect();
    let first = question_ids[0].clone();
    let second = question_ids[1].clone();
    let third = question_ids[2].clone();

    let current = harness
        .content
        .get_question(&first)
        .await
        .expect("question");
    assert_eq!(current.review_status, ReviewStatus::PendingReview);
    let approved = harness
        .content
        .review_question(
            &first,
            ReviewQuestion {
                expected_revision: current.revision,
                action: ReviewAction::Confirm,
                reason: None,
            },
        )
        .await
        .expect("confirm");
    assert_eq!(approved.review_status, ReviewStatus::Approved);
    assert_eq!(approved.rejected_reason, None);
    assert_eq!(approved.revision, 2);
    assert_eq!(approved.current_version_no, 1);
    assert_eq!(
        harness
            .content
            .list_question_versions(&first)
            .await
            .expect("versions")
            .items
            .len(),
        1
    );
    let items = items_for(&harness, &created.generation_id).await;
    let item = find_item(&items, &first);
    assert_eq!(item.review_status, ReviewStatus::Approved);
    assert!(item.reviewed_at.is_some());
    assert_eq!(item.rejected_reason, None);
    let events = harness
        .content
        .list_review_events(&first)
        .await
        .expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, ReviewAction::Confirm);
    assert_eq!(events[0].from_status, ReviewStatus::PendingReview);
    assert_eq!(events[0].to_status, ReviewStatus::Approved);
    assert_eq!(events[0].reason, None);

    assert!(matches!(
        harness
            .content
            .review_question(
                &first,
                ReviewQuestion {
                    expected_revision: approved.revision,
                    action: ReviewAction::Reject,
                    reason: Some("again".to_owned()),
                },
            )
            .await,
        Err(ContentError::Conflict(_))
    ));
    assert_eq!(
        harness
            .content
            .list_review_events(&first)
            .await
            .expect("events")
            .len(),
        1
    );

    let second_current = harness
        .content
        .get_question(&second)
        .await
        .expect("question");
    assert!(matches!(
        harness
            .content
            .review_question(
                &second,
                ReviewQuestion {
                    expected_revision: second_current.revision,
                    action: ReviewAction::Reject,
                    reason: None,
                },
            )
            .await,
        Err(ContentError::Validation(_))
    ));
    let unchanged = harness
        .content
        .get_question(&second)
        .await
        .expect("question");
    assert_eq!(unchanged.review_status, ReviewStatus::PendingReview);
    assert_eq!(unchanged.revision, 1);
    let items = items_for(&harness, &created.generation_id).await;
    let item = find_item(&items, &second);
    assert_eq!(item.review_status, ReviewStatus::PendingReview);
    assert_eq!(item.reviewed_at, None);

    let rejected = harness
        .content
        .review_question(
            &second,
            ReviewQuestion {
                expected_revision: second_current.revision,
                action: ReviewAction::Reject,
                reason: Some("  not good  ".to_owned()),
            },
        )
        .await
        .expect("reject");
    assert_eq!(rejected.review_status, ReviewStatus::Rejected);
    assert_eq!(rejected.rejected_reason.as_deref(), Some("not good"));
    assert_eq!(rejected.current_version_no, 1);
    assert_eq!(
        harness
            .content
            .list_question_versions(&second)
            .await
            .expect("versions")
            .items
            .len(),
        1
    );
    let items = items_for(&harness, &created.generation_id).await;
    let item = find_item(&items, &second);
    assert_eq!(item.review_status, ReviewStatus::Rejected);
    assert!(item.reviewed_at.is_some());
    assert_eq!(item.rejected_reason.as_deref(), Some("not good"));
    let events = harness
        .content
        .list_review_events(&second)
        .await
        .expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, ReviewAction::Reject);
    assert_eq!(events[0].to_status, ReviewStatus::Rejected);
    assert_eq!(events[0].reason.as_deref(), Some("not good"));

    sqlx::query(
        "UPDATE knowledge_points SET status = 'archived', updated_at = 2 WHERE id = 'kp-1'",
    )
    .execute(harness.database.pool())
    .await
    .expect("archive knowledge point");
    assert!(matches!(
        harness
            .content
            .review_question(
                &third,
                ReviewQuestion {
                    expected_revision: 1,
                    action: ReviewAction::Confirm,
                    reason: None,
                },
            )
            .await,
        Err(ContentError::Validation(_))
    ));
    let third_after = harness
        .content
        .get_question(&third)
        .await
        .expect("question");
    assert_eq!(third_after.review_status, ReviewStatus::PendingReview);
    assert_eq!(third_after.revision, 1);
    assert_eq!(third_after.reviewed_at, None);
    let items = items_for(&harness, &created.generation_id).await;
    let item = find_item(&items, &third);
    assert_eq!(item.review_status, ReviewStatus::PendingReview);
    assert_eq!(item.reviewed_at, None);
    assert_eq!(item.rejected_reason, None);
    assert!(harness
        .content
        .list_review_events(&third)
        .await
        .expect("events")
        .is_empty());
    assert_eq!(
        harness
            .content
            .list_question_versions(&third)
            .await
            .expect("versions")
            .items
            .len(),
        1
    );
}

#[tokio::test]
async fn source_pages_must_be_within_document_page_count() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-3", 3).await;
    insert_document(&harness, "doc-deleted", 2).await;
    sqlx::query("UPDATE documents SET deleted_at = 1 WHERE id = 'doc-deleted'")
        .execute(harness.database.pool())
        .await
        .expect("soft delete document");

    for pages in [vec![1_i64], vec![1, 3, 3], Vec::new()] {
        let question = harness
            .content
            .create_question(source_question_request(
                "bank-1",
                Some("doc-3"),
                pages.as_slice(),
            ))
            .await
            .expect("valid source pages");
        let mut expected = pages.clone();
        expected.sort_unstable();
        expected.dedup();
        assert_eq!(question.source.page_numbers, expected);
        let snapshot = question.source.snapshot.as_ref().expect("source snapshot");
        assert_eq!(snapshot.document_id, "doc-3");
        assert_eq!(snapshot.page_numbers, expected);
    }
    for pages in [vec![4_i64], vec![0], vec![-1], vec![2, 4]] {
        assert!(matches!(
            harness
                .content
                .create_question(source_question_request(
                    "bank-1",
                    Some("doc-3"),
                    pages.as_slice(),
                ))
                .await,
            Err(ContentError::Validation(_))
        ));
    }
    assert!(matches!(
        harness
            .content
            .create_question(source_question_request("bank-1", Some("doc-deleted"), &[1],))
            .await,
        Err(ContentError::Validation(_))
    ));
    assert!(matches!(
        harness
            .content
            .create_question(source_question_request(
                "bank-1",
                Some("missing-document"),
                &[1],
            ))
            .await,
        Err(ContentError::Validation(_))
    ));
    let no_document = harness
        .content
        .create_question(source_question_request("bank-1", None, &[2, 100]))
        .await
        .expect("pages without a document keep existing rules");
    assert_eq!(no_document.source.page_numbers, vec![2, 100]);
    assert!(no_document.source.snapshot.is_none());
}

#[tokio::test]
async fn review_history_is_newest_first() {
    let harness = setup().await;
    create_bank(&harness, "bank-1").await;
    let question = harness
        .content
        .create_question(source_question_request("bank-1", None, &[]))
        .await
        .expect("question");
    let events = [
        ("event-old", "confirm", "approved", None, 100_i64),
        ("event-mid", "reject", "rejected", Some("middle"), 200),
        ("event-new", "confirm", "approved", None, 300),
    ];
    for (id, action, to_status, reason, created_at) in events {
        sqlx::query(
            "INSERT INTO question_review_events \
             (id, question_id, action, from_status, to_status, reason, created_at) \
             VALUES (?, ?, ?, 'pending_review', ?, ?, ?)",
        )
        .bind(id)
        .bind(&question.id)
        .bind(action)
        .bind(to_status)
        .bind(reason)
        .bind(created_at)
        .execute(harness.database.pool())
        .await
        .expect("insert review event");
    }
    let history = harness
        .content
        .list_review_events(&question.id)
        .await
        .expect("review history");
    assert_eq!(history.len(), 3);
    assert_eq!(history[0].id, "event-new");
    assert_eq!(history[0].action, ReviewAction::Confirm);
    assert_eq!(history[0].from_status, ReviewStatus::PendingReview);
    assert_eq!(history[0].to_status, ReviewStatus::Approved);
    assert_eq!(history[0].reason, None);
    assert_eq!(history[0].created_at, 300);
    assert_eq!(history[0].question_id, question.id);
    assert_eq!(history[1].id, "event-mid");
    assert_eq!(history[1].action, ReviewAction::Reject);
    assert_eq!(history[1].to_status, ReviewStatus::Rejected);
    assert_eq!(history[1].reason.as_deref(), Some("middle"));
    assert_eq!(history[1].created_at, 200);
    assert_eq!(history[2].id, "event-old");
    assert_eq!(history[2].action, ReviewAction::Confirm);
    assert_eq!(history[2].created_at, 100);
    assert!(matches!(
        harness.content.list_review_events("missing-question").await,
        Err(ContentError::NotFound(_))
    ));
}

#[tokio::test]
async fn batch_review_partial_and_counts() {
    let harness = setup().await;
    create_provider_and_binding(&harness, None).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", 3).await;
    insert_knowledge_point(&harness, "kp-1", "bank-1", "KP One", Some("doc-1"), &[1]).await;
    let created = run_generation(&harness, "bank-1", "kp-1", 4).await;
    let items = items_for(&harness, &created.generation_id).await;
    let question_ids: Vec<String> = items
        .iter()
        .map(|item| item.question_id.clone().expect("question id"))
        .collect();
    assert_eq!(question_ids.len(), 4);

    let first_current = harness
        .content
        .get_question(&question_ids[0])
        .await
        .expect("question");
    harness
        .content
        .review_question(
            &question_ids[0],
            ReviewQuestion {
                expected_revision: first_current.revision,
                action: ReviewAction::Confirm,
                reason: None,
            },
        )
        .await
        .expect("pre-approve");

    assert!(matches!(
        harness
            .service
            .review_generation(
                &created.generation_id,
                ReviewAction::Confirm,
                Some(vec![question_ids[3].clone()]),
                true,
                None,
            )
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .review_generation(
                &created.generation_id,
                ReviewAction::Confirm,
                None,
                false,
                None,
            )
            .await,
        Err(GenerationError::Validation(_))
    ));
    assert!(matches!(
        harness
            .service
            .review_generation(
                &created.generation_id,
                ReviewAction::Reject,
                Some(vec![question_ids[3].clone()]),
                false,
                None,
            )
            .await,
        Err(GenerationError::Validation(_))
    ));
    let still_pending = harness
        .content
        .get_question(&question_ids[3])
        .await
        .expect("question");
    assert_eq!(still_pending.review_status, ReviewStatus::PendingReview);

    let result = harness
        .service
        .review_generation(
            &created.generation_id,
            ReviewAction::Confirm,
            Some(vec![
                question_ids[1].clone(),
                question_ids[0].clone(),
                "missing-question".to_owned(),
                question_ids[2].clone(),
            ]),
            false,
            None,
        )
        .await
        .expect("batch confirm");
    assert_eq!(result.approved, 2);
    assert_eq!(result.rejected, 0);
    assert_eq!(result.skipped.len(), 2);
    let already_reviewed = result
        .skipped
        .iter()
        .find(|entry| entry.question_id == question_ids[0])
        .expect("already reviewed skip");
    assert_eq!(already_reviewed.reason, "题目已审核");
    let foreign = result
        .skipped
        .iter()
        .find(|entry| entry.question_id == "missing-question")
        .expect("foreign skip");
    assert_eq!(foreign.reason, "题目不属于该生成记录");
    assert_eq!(result.counts.total, 4);
    assert_eq!(result.counts.pending_review, 1);
    assert_eq!(result.counts.approved, 3);
    assert_eq!(result.counts.rejected, 0);
    let items = items_for(&harness, &created.generation_id).await;
    for question_id in &question_ids[..3] {
        let item = find_item(&items, question_id);
        assert_eq!(item.review_status, ReviewStatus::Approved);
        assert!(item.reviewed_at.is_some());
        assert_eq!(item.rejected_reason, None);
    }
    assert_eq!(
        find_item(&items, &question_ids[3]).review_status,
        ReviewStatus::PendingReview
    );

    let result = harness
        .service
        .review_generation(
            &created.generation_id,
            ReviewAction::Reject,
            None,
            true,
            Some("  poor  ".to_owned()),
        )
        .await
        .expect("batch reject all");
    assert_eq!(result.approved, 0);
    assert_eq!(result.rejected, 1);
    assert_eq!(result.skipped.len(), 3);
    assert!(result
        .skipped
        .iter()
        .all(|entry| entry.reason == "题目已审核"));
    assert_eq!(result.counts.total, 4);
    assert_eq!(result.counts.pending_review, 0);
    assert_eq!(result.counts.approved, 3);
    assert_eq!(result.counts.rejected, 1);
    let items = items_for(&harness, &created.generation_id).await;
    let rejected_item = find_item(&items, &question_ids[3]);
    assert_eq!(rejected_item.review_status, ReviewStatus::Rejected);
    assert!(rejected_item.reviewed_at.is_some());
    assert_eq!(rejected_item.rejected_reason.as_deref(), Some("poor"));
    let events = harness
        .content
        .list_review_events(&question_ids[3])
        .await
        .expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].action, ReviewAction::Reject);
    assert_eq!(events[0].reason.as_deref(), Some("poor"));
    assert_eq!(
        harness
            .content
            .list_review_events(&question_ids[1])
            .await
            .expect("events")
            .len(),
        1
    );

    sqlx::query(
        "INSERT INTO ai_generation_jobs \
         (id, task_type, status, bank_id, params_json, created_at, updated_at) \
         VALUES ('extract-1', 'knowledge_extraction', 'succeeded', 'bank-1', '{}', 1, 1)",
    )
    .execute(harness.database.pool())
    .await
    .expect("insert extraction generation");
    assert!(matches!(
        harness
            .service
            .review_generation(
                "extract-1",
                ReviewAction::Confirm,
                Some(vec![question_ids[3].clone()]),
                false,
                None,
            )
            .await,
        Err(GenerationError::Validation(_))
    ));
    sqlx::query(
        "INSERT INTO ai_generation_jobs \
         (id, task_type, status, bank_id, params_json, created_at, updated_at) \
         VALUES ('empty-1', 'question_generation', 'failed', 'bank-1', '{}', 1, 1)",
    )
    .execute(harness.database.pool())
    .await
    .expect("insert empty generation");
    assert!(matches!(
        harness
            .service
            .review_generation("empty-1", ReviewAction::Confirm, None, true, None,)
            .await,
        Err(GenerationError::Validation(_))
    ));
}

#[tokio::test]
async fn generation_detail_lists_items_without_secrets() {
    let harness = setup().await;
    create_provider_and_binding(&harness, Some("sk-test-detail-secret")).await;
    create_bank(&harness, "bank-1").await;
    insert_document(&harness, "doc-1", 3).await;
    sqlx::query(
        "UPDATE documents \
         SET stored_filename = 'SECRET_STORED_FILENAME.pdf', \
             relative_path = 'documents/SECRET_RELATIVE_PATH.pdf' \
         WHERE id = 'doc-1'",
    )
    .execute(harness.database.pool())
    .await
    .expect("rename stored document");
    insert_knowledge_point(&harness, "kp-1", "bank-1", "KP One", Some("doc-1"), &[1]).await;
    let response = json!({
        "questions": valid_candidates(2, "kp-1"),
        "raw_response_marker": "SECRET_RAW_AI_RESPONSE"
    })
    .to_string();
    let created = run_generation_with_response(&harness, "bank-1", "kp-1", 2, &response).await;
    let detail = harness
        .service
        .get_generation(&created.generation_id)
        .await
        .expect("generation detail");
    assert_eq!(detail.generation.id, created.generation_id);
    assert_eq!(
        detail.generation.task_type,
        GenerationTaskType::QuestionGeneration
    );
    assert_eq!(detail.generation.status, GenerationStatus::Succeeded);
    assert!(detail.generation.job_id.is_some());
    assert_eq!(
        detail.generation.result.as_ref().expect("result")["generated"],
        json!(2)
    );
    assert_eq!(detail.items.len(), 2);
    for (index, item) in detail.items.iter().enumerate() {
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
        assert_eq!(
            item.question_snapshot["source"]["snapshot"]["document_id"],
            json!("doc-1")
        );
        assert_eq!(
            item.question_snapshot["source"]["snapshot"]["page_numbers"],
            json!([1])
        );
    }
    assert_eq!(detail.counts.total, 2);
    assert_eq!(detail.counts.pending_review, 2);
    assert_eq!(detail.counts.approved, 0);
    assert_eq!(detail.counts.rejected, 0);
    let serialized = serde_json::to_string(&detail).expect("serialize detail");
    assert!(!serialized.contains("SECRET_RAW_AI_RESPONSE"));
    assert!(!serialized.contains("sk-test-detail-secret"));
    assert!(!serialized.contains("SECRET_STORED_FILENAME"));
    assert!(!serialized.contains("SECRET_RELATIVE_PATH"));
    assert!(!serialized.contains("\"payload\""));
    assert!(!serialized.contains("api_key"));
    let serialized_value: Value =
        serde_json::from_str(&serialized).expect("parse serialized detail");
    assert_eq!(serialized_value["id"], json!(created.generation_id));
    assert_eq!(
        serialized_value["items"].as_array().expect("items").len(),
        2
    );
    assert_eq!(serialized_value["counts"]["total"], json!(2));
    assert_eq!(serialized_value["result"]["generated"], json!(2));

    let page = harness
        .service
        .list_generations(GenerationFilter {
            task_type: Some(GenerationTaskType::QuestionGeneration),
            status: Some(GenerationStatus::Succeeded),
            bank_id: Some("bank-1".to_owned()),
            document_id: None,
            page: 1,
            page_size: 1,
        })
        .await
        .expect("list generations");
    assert_eq!(page.total, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, created.generation_id);
    assert_eq!(page.items[0].result_count, 2);
    assert_eq!(page.items[0].job_id, detail.generation.job_id);
    assert_eq!(
        page.items[0].result.as_ref().expect("result")["generated"],
        json!(2)
    );
    let empty = harness
        .service
        .list_generations(GenerationFilter {
            document_id: Some("missing-document".to_owned()),
            page: 1,
            page_size: 20,
            ..GenerationFilter::default()
        })
        .await
        .expect("empty list");
    assert_eq!(empty.total, 0);
}
