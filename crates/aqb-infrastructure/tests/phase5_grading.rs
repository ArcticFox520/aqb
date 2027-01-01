use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_ai::DefaultPromptBuilder;
use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiProbeCheck, AiProbeReport, AiPromptBuilder, AiService,
    CreateModel, CreateProvider,
};
use aqb_application::learning::{
    AdjustGradingRequest, AiGradingProposal, AnswerGradingContext, BatchConfirmRequest, Clock,
    CreatePracticeRequest, GradingFilter, LearningError, LearningRepository, LearningService,
    PracticeSelectionRequest, RejectGradingRequest, SaveAnswerRequest, SubmitPracticeRequest,
};
use aqb_application::repositories::{JobRepository, RepositoryError};
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_domain::{AiUsageStatus, JobKind, JobStatus};
use aqb_infrastructure::ai::{SecretApiKeyStore, SqliteAiRepository};
use aqb_infrastructure::learning::SqliteLearningRepository;
use aqb_infrastructure::repositories::{SqliteJobRepository, SqliteSettingsRepository};
use aqb_infrastructure::{DataPaths, Database, SecretStore};
use aqb_jobs::{JobDispatcher, JobWorker, WorkerConfig};
use async_trait::async_trait;
use serde_json::{json, Value};
use tempfile::tempdir;

struct TestClock {
    now: AtomicI64,
}

impl TestClock {
    fn new(now: i64) -> Self {
        Self {
            now: AtomicI64::new(now),
        }
    }
}

impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct FakeAiClient {
    results: Mutex<VecDeque<Result<AiChatResult, AiClientError>>>,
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
            retryable: true,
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
        _connection: &AiConnection,
        _request: AiChatRequest,
    ) -> Result<AiChatResult, AiClientError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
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

    async fn probe(&self, _connection: &AiConnection, _checks: &[AiProbeCheck]) -> AiProbeReport {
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

type GradingRecordRow = (
    String,
    f64,
    Option<f64>,
    String,
    Option<String>,
    Option<String>,
    i64,
    Option<String>,
);

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    service: Arc<LearningService>,
    learning_repo: Arc<dyn LearningRepository>,
    client: Arc<FakeAiClient>,
    jobs: Arc<dyn JobRepository>,
    worker: Arc<JobWorker>,
}

async fn setup(configure_ai: bool) -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let clock = Arc::new(TestClock::new(1_000));
    let learning_repo: Arc<dyn LearningRepository> =
        Arc::new(SqliteLearningRepository::new(database.clone()));
    let clock_trait: Arc<dyn Clock> = clock.clone();
    let client = Arc::new(FakeAiClient::default());
    let (service, jobs, worker) = if configure_ai {
        let ai_repo = Arc::new(SqliteAiRepository::new(database.clone()));
        let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
        let secrets = Arc::new(SecretStore::open(&paths).expect("secret store"));
        let key_store = Arc::new(SecretApiKeyStore::new(secrets));
        let ai_service = Arc::new(AiService::new(ai_repo, settings, key_store, client.clone()));
        let provider = ai_service
            .create_provider(CreateProvider {
                name: "Test Provider".to_owned(),
                base_url: "http://localhost:1234/v1/".to_owned(),
                api_key: Some("sk-test-key-12345678".to_owned()),
                timeout_seconds: 30.0,
                max_retries: 2,
                custom_headers: BTreeMap::new(),
                enabled: true,
            })
            .await
            .expect("provider");
        let model = ai_service
            .create_model(CreateModel {
                provider_id: provider.id.clone(),
                model_name: "grading-model".to_owned(),
                display_name: Some("Grading Model".to_owned()),
                context_window: Some(4096),
                max_output_tokens: Some(1024),
                default_temperature: Some(0.0),
                capabilities: BTreeMap::new(),
                enabled: true,
            })
            .await
            .expect("model");
        ai_service
            .set_bindings(BTreeMap::from([(
                "text_grading".to_owned(),
                Some(model.id.clone()),
            )]))
            .await
            .expect("bindings");
        let prompt_builder: Arc<dyn AiPromptBuilder> = Arc::new(DefaultPromptBuilder);
        let service = Arc::new(LearningService::with_ai(
            learning_repo.clone(),
            clock_trait,
            ai_service,
            client.clone(),
            prompt_builder,
        ));
        let job_repo: Arc<dyn JobRepository> = Arc::new(SqliteJobRepository::new(database.clone()));
        let mut dispatcher = JobDispatcher::new();
        dispatcher.register(
            JobKind::TextGrading,
            Arc::new(aqb_application::learning::TextGradingHandler::new(
                service.clone(),
            )),
        );
        let config = WorkerConfig {
            worker_id: "test-worker".to_owned(),
            ..Default::default()
        };
        let worker = Arc::new(JobWorker::new(
            job_repo.clone(),
            Arc::new(dispatcher),
            config,
        ));
        (service, job_repo, worker)
    } else {
        let service = Arc::new(LearningService::new(learning_repo.clone(), clock_trait));
        let job_repo: Arc<dyn JobRepository> = Arc::new(SqliteJobRepository::new(database.clone()));
        let worker = Arc::new(JobWorker::new(
            job_repo.clone(),
            Arc::new(JobDispatcher::new()),
            WorkerConfig::default(),
        ));
        (service, job_repo, worker)
    };
    Harness {
        _temp: temp,
        database,
        service,
        learning_repo,
        client,
        jobs,
        worker,
    }
}

async fn create_bank(database: &Database) {
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES ('bank-1', 'Bank', 0, 'active', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("bank");
}

async fn insert_subjective_question(database: &Database, id: &str) {
    let snapshot = QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type: QuestionType::ShortAnswer,
        stem: format!("stem {id}"),
        options: Vec::<QuestionOption>::new(),
        answer_json: None,
        reference_answer: Some("标准答案".to_owned()),
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 5.0,
        scoring_rubric: Vec::new(),
        knowledge_points: Vec::new(),
        tags: Vec::new(),
        source: QuestionSource::default(),
    };
    let snapshot_json = serde_json::to_string(&snapshot).expect("snapshot json");
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, options_json, answer_json, difficulty, default_score, \
          review_status, status, created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES (?, 'bank-1', 'short_answer', ?, '[]', NULL, 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, 10, 10)",
    )
    .bind(id)
    .bind(format!("stem {id}"))
    .execute(database.pool())
    .await
    .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES (?, ?, 1, ?, 1, 'create', 10)",
    )
    .bind(format!("{id}-v1"))
    .bind(id)
    .bind(snapshot_json)
    .execute(database.pool())
    .await
    .expect("version");
}

async fn submit_subjective(
    harness: &Harness,
    idempotency_key: Option<&str>,
) -> (String, aqb_application::learning::SubmitPracticeResult) {
    create_bank(&harness.database).await;
    insert_subjective_question(&harness.database, "q1").await;
    let mut custom = PracticeSelectionRequest {
        mode: "custom".to_owned(),
        bank_id: Some("bank-1".to_owned()),
        category_ids: Vec::new(),
        knowledge_point_ids: Vec::new(),
        types: Vec::new(),
        difficulties: Vec::new(),
        count: 1,
        question_ids: vec!["q1".to_owned()],
        random_seed: None,
    };
    custom.count = 1;
    let session = harness
        .service
        .create_practice(
            CreatePracticeRequest {
                selection: custom,
                title: Some("Grading".to_owned()),
            },
            None,
        )
        .await
        .expect("create")
        .session;
    harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: Some("我的作答".to_owned()),
                answer_json: None,
                time_spent_ms: Some(1_000),
            },
        )
        .await
        .expect("save");
    let result = harness
        .service
        .submit_practice(
            &session.id,
            SubmitPracticeRequest::default(),
            idempotency_key,
        )
        .await
        .expect("submit");
    let answer_id: String = sqlx::query_scalar(
        "SELECT id FROM practice_answers WHERE session_id = ? AND question_id = 'q1' \
         AND is_latest = 1",
    )
    .bind(&session.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("answer id");
    (answer_id, result)
}

#[tokio::test]
async fn ai_submit_queues_job_and_worker_writes_pending_confirmation() {
    let harness = setup(true).await;
    harness.client.push_success(
        r#"{"score":4.5,"reason":"要点齐全","scoring_points":[{"point":"要点","score":4.5}],"loss_reason":"略","suggestions":"继续","confidence":0.8}"#,
    );
    let (answer_id, submitted) = submit_subjective(&harness, None).await;
    assert_eq!(submitted.submitted.len(), 1);
    assert_eq!(submitted.submitted[0].grading_status, "queued");
    assert_eq!(submitted.submitted[0].failure_code, None);

    let (job_id, kind, status, payload_raw): (String, String, String, String) = sqlx::query_as(
        "SELECT id, kind, status, payload_json FROM jobs WHERE related_entity_id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("job");
    assert_eq!(kind, "text_grading");
    assert_eq!(status, "pending");
    let payload: Value = serde_json::from_str(&payload_raw).expect("payload");
    assert_eq!(payload["answer_id"], json!(answer_id));
    assert_eq!(payload["question_id"], json!("q1"));
    assert_eq!(payload["max_score"], json!(5.0));

    let queued: (String, Option<String>) =
        sqlx::query_as("SELECT grading_status, grading_job_id FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer");
    assert_eq!(queued.0, "queued");
    assert_eq!(queued.1.as_deref(), Some(job_id.as_str()));

    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    assert_eq!(harness.client.calls.load(Ordering::SeqCst), 1);

    let record: GradingRecordRow = sqlx::query_as(
        "SELECT status, raw_score, final_score, method, reason, job_id, is_current, provider_name \
             FROM grading_records WHERE answer_id = ?",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("grading");
    assert_eq!(record.0, "pending_confirmation");
    assert_eq!(record.1, 4.5);
    assert_eq!(record.2, None);
    assert_eq!(record.3, "ai");
    assert_eq!(record.4.as_deref(), Some("要点齐全"));
    assert_eq!(record.5.as_deref(), Some(job_id.as_str()));
    assert_eq!(record.6, 1);
    assert_eq!(record.7.as_deref(), Some("Test Provider"));

    let answer_status: String =
        sqlx::query_scalar("SELECT grading_status FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("status");
    assert_eq!(answer_status, "pending_confirmation");

    let usage: (i64, String, String) = sqlx::query_as(
        "SELECT COUNT(*), MIN(request_type), MIN(related_entity_type) FROM ai_usage_logs",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("usage");
    assert_eq!(usage.0, 1);
    assert_eq!(usage.1, "text_grading");
    assert_eq!(usage.2, "practice_answer");

    assert!(harness.worker.run_once().await.expect("worker").is_none());
}

#[tokio::test]
async fn exhausted_ai_retries_create_one_failed_record() {
    let harness = setup(true).await;
    harness.client.push_error("AI down");
    harness.client.push_error("AI down");
    harness.client.push_error("AI down");
    let (answer_id, submitted) = submit_subjective(&harness, None).await;
    assert_eq!(submitted.submitted[0].grading_status, "queued");

    for attempt in 1..=2 {
        let ran = harness
            .worker
            .run_once()
            .await
            .expect("worker")
            .expect("job");
        assert_eq!(ran.status, JobStatus::Pending);
        assert_eq!(ran.attempt, attempt + 1);
    }
    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Failed);
    assert_eq!(ran.error_code.as_deref(), Some("ai_request_failed"));

    let answer: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT status, failure_code, failure_message FROM grading_records \
         WHERE answer_id = ? AND is_current = 1",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("failed record");
    assert_eq!(answer.0, "failed");
    assert_eq!(answer.1.as_deref(), Some("ai_request_failed"));
    assert_eq!(answer.2.as_deref(), Some("AI down"));
    let grading_status: String =
        sqlx::query_scalar("SELECT grading_status FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("status");
    assert_eq!(grading_status, "failed");

    assert_eq!(harness.client.calls.load(Ordering::SeqCst), 3);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM grading_records WHERE answer_id = ?")
        .bind(&answer_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("count");
    assert_eq!(count, 1);
    assert!(harness.worker.run_once().await.expect("worker").is_none());
}

#[tokio::test]
async fn cancelling_pending_grading_marks_answer_failed() {
    let harness = setup(true).await;
    let (answer_id, _) = submit_subjective(&harness, None).await;
    let job_id: String = sqlx::query_scalar("SELECT id FROM jobs WHERE related_entity_id = ?")
        .bind(&answer_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("job id");
    let cancelled = harness
        .jobs
        .cancel(&job_id, 5_000)
        .await
        .expect("cancel")
        .expect("job");
    assert_eq!(cancelled.status, JobStatus::Cancelled);

    let record: (String, String, Option<String>) = sqlx::query_as(
        "SELECT status, method, failure_code FROM grading_records \
         WHERE answer_id = ? AND is_current = 1",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("failed record");
    assert_eq!(record.0, "failed");
    assert_eq!(record.1, "ai");
    assert_eq!(record.2.as_deref(), Some("cancelled"));
    let grading_status: String =
        sqlx::query_scalar("SELECT grading_status FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("status");
    assert_eq!(grading_status, "failed");
    assert!(harness.worker.run_once().await.expect("worker").is_none());
}

#[tokio::test]
async fn stale_grading_fence_and_context_validation() {
    let harness = setup(true).await;
    let (answer_id, _) = submit_subjective(&harness, None).await;
    let context: AnswerGradingContext = harness
        .learning_repo
        .load_answer_grading_context(&answer_id)
        .await
        .expect("context")
        .expect("answer");
    assert_eq!(context.session_type, "practice");
    assert_eq!(context.snapshot.question_type, QuestionType::ShortAnswer);
    assert_eq!(
        context.snapshot.reference_answer.as_deref(),
        Some("标准答案")
    );
    assert_eq!(context.answer.answer_text.as_deref(), Some("我的作答"));

    let job_id: String = sqlx::query_scalar("SELECT id FROM jobs WHERE related_entity_id = ?")
        .bind(&answer_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("job id");
    let claimed = harness
        .jobs
        .claim_next("live-worker", 10_000_000, 5_000)
        .await
        .expect("claim")
        .expect("job");
    assert_eq!(claimed.id, job_id);
    assert_eq!(claimed.attempt, 1);

    let proposal = AiGradingProposal {
        fence: aqb_application::jobs::JobFence {
            job_id: job_id.clone(),
            worker_id: "live-worker".to_owned(),
            attempt: 2,
        },
        answer_id: answer_id.clone(),
        question_id: "q1".to_owned(),
        raw_score: 4.0,
        max_score: 5.0,
        scoring_points: None,
        reason: Some("ok".to_owned()),
        loss_reason: None,
        reference_answer: None,
        suggestions: None,
        confidence: Some(0.9),
        provider_id: Some("missing".to_owned()),
        model_id: Some("missing".to_owned()),
        provider_name: Some("P".to_owned()),
        model_name: Some("M".to_owned()),
    };
    let error = harness
        .learning_repo
        .finalize_ai_grading(proposal)
        .await
        .expect_err("stale fence");
    assert!(matches!(error, RepositoryError::Conflict(_)));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM grading_records WHERE answer_id = ?")
        .bind(&answer_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("count");
    assert_eq!(count, 0);
}

#[tokio::test]
async fn idempotent_submit_replay_creates_one_grading_job() {
    let harness = setup(true).await;
    let (answer_id, first) = submit_subjective(&harness, Some("submit-key")).await;
    let session_id: String =
        sqlx::query_scalar("SELECT session_id FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("session");
    // Replay with the same key returns the stored result.
    let replay = harness
        .service
        .submit_practice(
            &session_id,
            SubmitPracticeRequest::default(),
            Some("submit-key"),
        )
        .await
        .expect("replay");
    assert_eq!(replay.submitted.len(), first.submitted.len());
    assert_eq!(replay.submitted[0].grading_status, "queued");
    // Natural repeat does not resubmit.
    let repeat = harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("repeat");
    assert!(repeat.submitted.is_empty());
    let job_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("jobs");
    assert_eq!(job_count, 1);
}

#[tokio::test]
async fn subjective_submit_without_ai_creates_failed_record_and_no_job() {
    let harness = setup(false).await;
    let (answer_id, submitted) = submit_subjective(&harness, None).await;
    assert_eq!(submitted.submitted[0].grading_status, "failed");
    assert_eq!(
        submitted.submitted[0].failure_code.as_deref(),
        Some("ai_binding_unavailable")
    );
    let job_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("jobs");
    assert_eq!(job_count, 0);
    let record_status: String = sqlx::query_scalar(
        "SELECT status FROM grading_records WHERE answer_id = ? AND is_current = 1",
    )
    .bind(&answer_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("record");
    assert_eq!(record_status, "failed");
}

const CONTENT: &str = r#"{"score":4.5,"reason":"要点齐全","scoring_points":[{"point":"要点","score":4.5}],"loss_reason":"略","suggestions":"继续","confidence":0.8}"#;

async fn pending_grading(harness: &Harness) -> (String, String) {
    harness.client.push_success(CONTENT);
    let (answer_id, _) = submit_subjective(harness, None).await;
    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    let grading_id: String =
        sqlx::query_scalar("SELECT id FROM grading_records WHERE answer_id = ? AND is_current = 1")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("grading id");
    (answer_id, grading_id)
}

#[tokio::test]
async fn grading_list_shows_queued_entries_then_current_records_and_detail() {
    let harness = setup(true).await;
    let (answer_id, _) = submit_subjective(&harness, None).await;
    let page = harness
        .service
        .list_gradings(GradingFilter::default())
        .await
        .expect("list");
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    assert_eq!(item.grading_id, None);
    assert_eq!(item.answer_id, answer_id);
    assert_eq!(item.status, "queued");
    assert_eq!(item.method, None);
    assert_eq!(item.max_score, Some(5.0));
    let queued = harness
        .service
        .list_gradings(GradingFilter {
            status: Some("queued".to_owned()),
            ..GradingFilter::default()
        })
        .await
        .expect("queued");
    assert_eq!(queued.total, 1);
    let rule = harness
        .service
        .list_gradings(GradingFilter {
            method: Some("rule".to_owned()),
            ..GradingFilter::default()
        })
        .await
        .expect("rule");
    assert_eq!(rule.total, 0);

    harness.client.push_success(CONTENT);
    harness.worker.run_once().await.expect("worker");
    let page = harness
        .service
        .list_gradings(GradingFilter::default())
        .await
        .expect("list");
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    let grading_id = item.grading_id.clone().expect("grading id");
    assert_eq!(item.status, "pending_confirmation");
    assert_eq!(item.method.as_deref(), Some("ai"));
    assert_eq!(item.raw_score, Some(4.5));
    assert_eq!(item.final_score, None);
    assert_eq!(item.max_score, Some(5.0));

    let detail = harness
        .service
        .get_grading(&grading_id)
        .await
        .expect("detail");
    assert_eq!(detail.id, grading_id);
    assert_eq!(detail.answer_id, answer_id);
    assert_eq!(detail.question_id, "q1");
    assert_eq!(detail.session_type, "practice");
    assert_eq!(detail.answer.answer_text.as_deref(), Some("我的作答"));
    assert_eq!(detail.question.stem, "stem q1");
    assert_eq!(
        detail.question.reference_answer.as_deref(),
        Some("标准答案")
    );
    assert_eq!(detail.reason.as_deref(), Some("要点齐全"));
    assert!(detail.attachments.is_empty());
    assert!(detail.adjustments.is_empty());
    let missing = harness
        .service
        .get_grading("missing")
        .await
        .expect_err("missing");
    assert!(matches!(missing, LearningError::NotFound { .. }));
}

#[tokio::test]
async fn confirm_adjust_and_replay_update_formal_mistakes_and_review() {
    let harness = setup(true).await;
    let (answer_id, grading_id) = pending_grading(&harness).await;

    let confirmed = harness
        .service
        .confirm_grading(&grading_id, Some("confirm-1"))
        .await
        .expect("confirm");
    assert_eq!(confirmed.status, "confirmed");
    assert_eq!(confirmed.final_score, Some(4.5));
    assert_eq!(confirmed.decision_version, 1);
    assert!(confirmed.review_eligible);
    let confirmed_at = confirmed.confirmed_at.expect("confirmed_at");
    assert_eq!(confirmed_at, 1_000);
    let answer_status: String =
        sqlx::query_scalar("SELECT grading_status FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer status");
    assert_eq!(answer_status, "confirmed");

    let events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM learning_events WHERE grading_id = ? AND event_type = 'grading_confirmed'",
    )
    .bind(&grading_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("events");
    assert_eq!(events, 1);
    let mistake: (i64, i64) =
        sqlx::query_as("SELECT wrong_count, mastered FROM mistakes WHERE question_id = 'q1'")
            .fetch_one(harness.database.pool())
            .await
            .expect("mistake");
    assert_eq!(mistake, (1, 0));
    let schedule: (String, i64, f64, Option<i64>, i64) = sqlx::query_as(
        "SELECT status, repetitions, interval_days, last_quality, due_at FROM review_schedules \
         WHERE question_id = 'q1'",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("schedule");
    assert_eq!(schedule.0, "active");
    assert_eq!(schedule.1, 1);
    assert_eq!(schedule.2, 1.0);
    assert_eq!(schedule.3, Some(5));
    assert_eq!(schedule.4, confirmed_at + 86_400_000);
    let review_event: (String, String, i64) = sqlx::query_as(
        "SELECT event_kind, event_key, quality FROM review_events WHERE grading_id = ?",
    )
    .bind(&grading_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("review event");
    assert_eq!(review_event.0, "confirm");
    assert_eq!(review_event.1, format!("grading:{grading_id}:v1"));
    assert_eq!(review_event.2, 5);

    let replay = harness
        .service
        .confirm_grading(&grading_id, Some("confirm-1"))
        .await
        .expect("replay");
    assert_eq!(replay, confirmed);
    let conflict = harness
        .service
        .confirm_grading(&grading_id, None)
        .await
        .expect_err("second confirm");
    assert!(matches!(conflict, LearningError::Conflict { .. }));

    let adjusted = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 5.0,
                reason: "补分".to_owned(),
            },
            Some("adjust-1"),
        )
        .await
        .expect("adjust");
    assert_eq!(adjusted.status, "confirmed");
    assert_eq!(adjusted.final_score, Some(5.0));
    assert_eq!(adjusted.decision_version, 2);
    assert_eq!(adjusted.confirmed_at, Some(confirmed_at));
    let adjustment: (i64, f64, f64, String) = sqlx::query_as(
        "SELECT sequence, before_score, after_score, reason FROM grading_adjustments \
         WHERE grading_id = ?",
    )
    .bind(&grading_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("adjustment");
    assert_eq!(adjustment, (1, 4.5, 5.0, "补分".to_owned()));
    let events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM learning_events WHERE grading_id = ? AND event_type = 'grading_adjusted'",
    )
    .bind(&grading_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("adjust events");
    assert_eq!(events, 1);
    let mistakes: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM mistakes WHERE question_id = 'q1'")
            .fetch_one(harness.database.pool())
            .await
            .expect("mistakes");
    assert_eq!(mistakes, 0);
    let review_events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM review_events WHERE grading_id = ?")
            .bind(&grading_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("review events");
    assert_eq!(review_events, 2);

    let replay = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 5.0,
                reason: "补分".to_owned(),
            },
            Some("adjust-1"),
        )
        .await
        .expect("replay adjust");
    assert_eq!(replay, adjusted);
    let adjustments: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM grading_adjustments WHERE grading_id = ?")
            .bind(&grading_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("adjustments");
    assert_eq!(adjustments, 1);
    let mismatch = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 4.0,
                reason: "不同请求".to_owned(),
            },
            Some("adjust-1"),
        )
        .await
        .expect_err("mismatched replay");
    assert!(matches!(mismatch, LearningError::Conflict { .. }));

    let adjusted = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 4.0,
                reason: "重新核对".to_owned(),
            },
            None,
        )
        .await
        .expect("adjust again");
    assert_eq!(adjusted.final_score, Some(4.0));
    assert_eq!(adjusted.decision_version, 3);
    let mistake: (i64,) =
        sqlx::query_as("SELECT wrong_count FROM mistakes WHERE question_id = 'q1'")
            .fetch_one(harness.database.pool())
            .await
            .expect("mistake again");
    assert_eq!(mistake.0, 1);
    let review_events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM review_events WHERE grading_id = ?")
            .bind(&grading_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("review events");
    assert_eq!(review_events, 3);
    let too_high = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 6.0,
                reason: "超过满分".to_owned(),
            },
            None,
        )
        .await
        .expect_err("too high");
    assert!(matches!(too_high, LearningError::Validation { .. }));
    let empty_reason = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 4.0,
                reason: "   ".to_owned(),
            },
            None,
        )
        .await
        .expect_err("empty reason");
    assert!(matches!(empty_reason, LearningError::Validation { .. }));
}

#[tokio::test]
async fn reject_keeps_raw_and_adjust_from_rejected_formalizes() {
    let harness = setup(true).await;
    let (answer_id, grading_id) = pending_grading(&harness).await;
    let rejected = harness
        .service
        .reject_grading(
            &grading_id,
            RejectGradingRequest {
                reason: "内容不符".to_owned(),
            },
            Some("reject-1"),
        )
        .await
        .expect("reject");
    assert_eq!(rejected.status, "rejected");
    assert_eq!(rejected.final_score, None);
    assert!(!rejected.review_eligible);
    let detail = harness
        .service
        .get_grading(&grading_id)
        .await
        .expect("detail");
    assert_eq!(detail.raw_score, Some(4.5));
    assert_eq!(detail.final_score, None);
    assert!(detail.rejected_at.is_some());
    assert_eq!(detail.reject_reason.as_deref(), Some("内容不符"));
    let answer_status: String =
        sqlx::query_scalar("SELECT grading_status FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer status");
    assert_eq!(answer_status, "rejected");
    let event: (String, i64, Option<f64>) = sqlx::query_as(
        "SELECT event_type, review_eligible, final_score FROM learning_events WHERE grading_id = ?",
    )
    .bind(&grading_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("event");
    assert_eq!(event, ("grading_rejected".to_owned(), 0, None));
    let mistakes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mistakes")
        .fetch_one(harness.database.pool())
        .await
        .expect("mistakes");
    assert_eq!(mistakes, 0);
    let schedules: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_schedules")
        .fetch_one(harness.database.pool())
        .await
        .expect("schedules");
    assert_eq!(schedules, 0);

    let replay = harness
        .service
        .reject_grading(
            &grading_id,
            RejectGradingRequest {
                reason: "内容不符".to_owned(),
            },
            Some("reject-1"),
        )
        .await
        .expect("replay reject");
    assert_eq!(replay, rejected);
    let events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM learning_events WHERE grading_id = ?")
            .bind(&grading_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("events");
    assert_eq!(events, 1);

    let adjusted = harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 5.0,
                reason: "人工确认".to_owned(),
            },
            Some("adjust-rejected"),
        )
        .await
        .expect("adjust rejected");
    assert_eq!(adjusted.status, "confirmed");
    assert_eq!(adjusted.final_score, Some(5.0));
    assert!(adjusted.review_eligible);
    let detail = harness
        .service
        .get_grading(&grading_id)
        .await
        .expect("detail");
    assert_eq!(detail.rejected_at, None);
    assert_eq!(detail.reject_reason, None);
    assert_eq!(detail.confirmed_at, Some(1_000));
    let schedules: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_schedules")
        .fetch_one(harness.database.pool())
        .await
        .expect("schedules");
    assert_eq!(schedules, 1);
    let review_events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_events")
        .fetch_one(harness.database.pool())
        .await
        .expect("review events");
    assert_eq!(review_events, 1);
}

#[tokio::test]
async fn regrade_supersedes_old_record_and_creates_new_attempt() {
    let harness = setup(true).await;
    let (answer_id, grading_id) = pending_grading(&harness).await;
    harness
        .client
        .push_success(r#"{"score":3.0,"reason":"重新评分","scoring_points":[],"confidence":0.7}"#);
    let regraded = harness
        .service
        .regrade_grading(&grading_id, Some("regrade-1"))
        .await
        .expect("regrade");
    assert_eq!(regraded.grading_id, grading_id);
    assert_eq!(regraded.answer_id, answer_id);
    assert_eq!(regraded.grading_status, "queued");
    assert_eq!(regraded.superseded_grading_id, grading_id);
    let job_id = regraded.job_id.clone();
    assert!(!job_id.is_empty());
    let old: (i64, String) =
        sqlx::query_as("SELECT is_current, status FROM grading_records WHERE id = ?")
            .bind(&grading_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("old record");
    assert_eq!(old, (0, "superseded".to_owned()));
    let answer: (String, Option<String>) =
        sqlx::query_as("SELECT grading_status, grading_job_id FROM practice_answers WHERE id = ?")
            .bind(&answer_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer");
    assert_eq!(answer.0, "queued");
    assert_eq!(answer.1.as_deref(), Some(job_id.as_str()));
    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("jobs");
    assert_eq!(jobs, 2);
    let replay = harness
        .service
        .regrade_grading(&grading_id, Some("regrade-1"))
        .await
        .expect("replay regrade");
    assert_eq!(replay, regraded);
    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("jobs");
    assert_eq!(jobs, 2);
    let page = harness
        .service
        .list_gradings(GradingFilter::default())
        .await
        .expect("list");
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].status, "queued");
    assert_eq!(page.items[0].grading_id, None);
    assert_eq!(
        page.items[0].grading_job_id.as_deref(),
        Some(job_id.as_str())
    );

    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    let records: Vec<(String, i64, String, Option<f64>, i64)> = sqlx::query_as(
        "SELECT id, attempt_no, status, raw_score, is_current FROM grading_records \
         WHERE answer_id = ? ORDER BY attempt_no ASC",
    )
    .bind(&answer_id)
    .fetch_all(harness.database.pool())
    .await
    .expect("records");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].0, grading_id);
    assert_eq!(records[0].1, 1);
    assert_eq!(records[0].2, "superseded");
    assert_eq!(records[0].4, 0);
    assert_eq!(records[1].1, 2);
    assert_eq!(records[1].2, "pending_confirmation");
    assert_eq!(records[1].3, Some(3.0));
    assert_eq!(records[1].4, 1);
    let new_grading_id = records[1].0.clone();
    let confirmed = harness
        .service
        .confirm_grading(&new_grading_id, Some("confirm-new"))
        .await
        .expect("confirm new");
    assert_eq!(confirmed.final_score, Some(3.0));
    let conflict = harness
        .service
        .regrade_grading(&new_grading_id, None)
        .await
        .expect_err("confirmed regrade");
    assert!(matches!(conflict, LearningError::Conflict { .. }));
    let replay = harness
        .service
        .regrade_grading(&grading_id, Some("regrade-1"))
        .await
        .expect("replay after confirm");
    assert_eq!(replay, regraded);
    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(harness.database.pool())
        .await
        .expect("jobs");
    assert_eq!(jobs, 2);
}

#[tokio::test]
async fn batch_confirm_is_deduplicated_and_reports_partial_failures() {
    let harness = setup(true).await;
    create_bank(&harness.database).await;
    insert_subjective_question(&harness.database, "q1").await;
    insert_subjective_question(&harness.database, "q2").await;
    let session = harness
        .service
        .create_practice(
            CreatePracticeRequest {
                selection: PracticeSelectionRequest {
                    mode: "custom".to_owned(),
                    bank_id: Some("bank-1".to_owned()),
                    category_ids: Vec::new(),
                    knowledge_point_ids: Vec::new(),
                    types: Vec::new(),
                    difficulties: Vec::new(),
                    count: 2,
                    question_ids: vec!["q1".to_owned(), "q2".to_owned()],
                    random_seed: None,
                },
                title: Some("Batch".to_owned()),
            },
            None,
        )
        .await
        .expect("create")
        .session;
    for question_id in ["q1", "q2"] {
        harness
            .service
            .save_answer(
                &session.id,
                SaveAnswerRequest {
                    question_id: question_id.to_owned(),
                    answer_mode: "text".to_owned(),
                    answer_text: Some("我的作答".to_owned()),
                    answer_json: None,
                    time_spent_ms: None,
                },
            )
            .await
            .expect("save");
    }
    harness
        .service
        .submit_practice(&session.id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit");
    harness.client.push_success(CONTENT);
    harness.client.push_success(CONTENT);
    harness.worker.run_once().await.expect("worker one");
    harness.worker.run_once().await.expect("worker two");
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM grading_records WHERE is_current = 1 ORDER BY question_id ASC",
    )
    .fetch_all(harness.database.pool())
    .await
    .expect("ids");
    assert_eq!(ids.len(), 2);
    let result = harness
        .service
        .batch_confirm_gradings(BatchConfirmRequest {
            grading_ids: vec![
                ids[0].clone(),
                ids[1].clone(),
                ids[0].clone(),
                "missing".to_owned(),
            ],
        })
        .await
        .expect("batch");
    assert_eq!(result.succeeded, vec![ids[0].clone(), ids[1].clone()]);
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].grading_id, "missing");
    let again = harness
        .service
        .batch_confirm_gradings(BatchConfirmRequest {
            grading_ids: vec![ids[0].clone()],
        })
        .await
        .expect("batch again");
    assert!(again.succeeded.is_empty());
    assert_eq!(again.failed.len(), 1);
    assert_eq!(again.failed[0].grading_id, ids[0]);
}

#[tokio::test]
async fn concurrent_confirm_allows_only_one_success() {
    let harness = setup(true).await;
    let (_, grading_id) = pending_grading(&harness).await;
    let service = harness.service.clone();
    let first = service.confirm_grading(&grading_id, None);
    let second = harness.service.confirm_grading(&grading_id, None);
    let (left, right) = tokio::join!(first, second);
    let successes = [&left, &right]
        .iter()
        .filter(|result| result.is_ok())
        .count();
    assert_eq!(successes, 1);
    let failures = [&left, &right]
        .iter()
        .filter(|result| result.is_err())
        .count();
    assert_eq!(failures, 1);
    let events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM learning_events WHERE grading_id = ?")
            .bind(&grading_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("events");
    assert_eq!(events, 1);
}

#[tokio::test]
async fn rule_grading_cannot_be_regraded() {
    let harness = setup(true).await;
    create_bank(&harness.database).await;
    let snapshot = QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type: QuestionType::SingleChoice,
        stem: "stem q1".to_owned(),
        options: vec![
            QuestionOption {
                key: "A".to_owned(),
                text: "A".to_owned(),
            },
            QuestionOption {
                key: "B".to_owned(),
                text: "B".to_owned(),
            },
        ],
        answer_json: Some(json!("A")),
        reference_answer: None,
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 5.0,
        scoring_rubric: Vec::new(),
        knowledge_points: Vec::new(),
        tags: Vec::new(),
        source: QuestionSource::default(),
    };
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, options_json, answer_json, difficulty, default_score, \
          review_status, status, created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES ('q1', 'bank-1', 'single_choice', 'stem q1', ?, '\"A\"', 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, 10, 10)",
    )
    .bind(serde_json::to_string(&snapshot.options).expect("options"))
    .execute(harness.database.pool())
    .await
    .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES ('q1-v1', 'q1', 1, ?, 1, 'create', 10)",
    )
    .bind(serde_json::to_string(&snapshot).expect("snapshot"))
    .execute(harness.database.pool())
    .await
    .expect("version");
    let session = harness
        .service
        .create_practice(
            CreatePracticeRequest {
                selection: PracticeSelectionRequest {
                    mode: "custom".to_owned(),
                    bank_id: Some("bank-1".to_owned()),
                    category_ids: Vec::new(),
                    knowledge_point_ids: Vec::new(),
                    types: Vec::new(),
                    difficulties: Vec::new(),
                    count: 1,
                    question_ids: vec!["q1".to_owned()],
                    random_seed: None,
                },
                title: Some("Rule".to_owned()),
            },
            None,
        )
        .await
        .expect("create")
        .session;
    harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("A")),
                time_spent_ms: None,
            },
        )
        .await
        .expect("save");
    harness
        .service
        .submit_practice(&session.id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit");
    let grading_id: String = sqlx::query_scalar(
        "SELECT id FROM grading_records WHERE question_id = 'q1' AND is_current = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("grading id");
    let error = harness
        .service
        .regrade_grading(&grading_id, None)
        .await
        .expect_err("rule regrade");
    assert!(matches!(error, LearningError::Conflict { .. }));
    let schedule: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM review_schedules WHERE question_id = 'q1'")
            .fetch_one(harness.database.pool())
            .await
            .expect("schedule");
    assert_eq!(schedule.0, 1);
}
