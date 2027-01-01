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
    Clock, CreateExamRequest, ExamAttemptFilter, ExamFilter, ExamGroupInput, ExamQuestionInput,
    LearningError, LearningService, PracticeSessionFilter, SaveAnswerRequest, StartExamRequest,
    UpdateLearningSettingsRequest,
};
use aqb_application::repositories::JobRepository;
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
use serde_json::json;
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

    fn set(&self, now: i64) {
        self.now.store(now, Ordering::SeqCst);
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

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    service: Arc<LearningService>,
    clock: Arc<TestClock>,
    client: Arc<FakeAiClient>,
    _jobs: Arc<dyn JobRepository>,
    worker: Arc<JobWorker>,
}

async fn setup() -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let clock = Arc::new(TestClock::new(1_000));
    let learning_repo: Arc<dyn aqb_application::learning::LearningRepository> =
        Arc::new(SqliteLearningRepository::new(database.clone()));
    let ai_repo = Arc::new(SqliteAiRepository::new(database.clone()));
    let settings = Arc::new(SqliteSettingsRepository::new(database.clone()));
    let secrets = Arc::new(SecretStore::open(&paths).expect("secrets"));
    let key_store = Arc::new(SecretApiKeyStore::new(secrets));
    let client = Arc::new(FakeAiClient::default());
    let ai_service = Arc::new(AiService::new(ai_repo, settings, key_store, client.clone()));
    let provider = ai_service
        .create_provider(CreateProvider {
            name: "Exam Provider".to_owned(),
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
            model_name: "exam-model".to_owned(),
            display_name: Some("Exam Model".to_owned()),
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
        learning_repo,
        clock.clone(),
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
        worker_id: "exam-worker".to_owned(),
        ..Default::default()
    };
    let worker = Arc::new(JobWorker::new(
        job_repo.clone(),
        Arc::new(dispatcher),
        config,
    ));
    Harness {
        _temp: temp,
        database,
        service,
        clock,
        client,
        _jobs: job_repo,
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

async fn insert_question(
    database: &Database,
    id: &str,
    question_type: QuestionType,
    answer_json: Option<serde_json::Value>,
    created: i64,
) {
    let options = if question_type == QuestionType::SingleChoice {
        vec![
            QuestionOption {
                key: "A".to_owned(),
                text: "A".to_owned(),
            },
            QuestionOption {
                key: "B".to_owned(),
                text: "B".to_owned(),
            },
        ]
    } else {
        Vec::new()
    };
    let snapshot = QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type,
        stem: format!("stem {id}"),
        options: options.clone(),
        answer_json: answer_json.clone(),
        reference_answer: None,
        explanation: Some("解析".to_owned()),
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
         VALUES (?, 'bank-1', ?, ?, ?, ?, 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, ?, ?)",
    )
    .bind(id)
    .bind(question_type.as_str())
    .bind(format!("stem {id}"))
    .bind(serde_json::to_string(&options).expect("options"))
    .bind(answer_json.as_ref().map(|value| value.to_string()))
    .bind(created)
    .bind(created)
    .execute(database.pool())
    .await
    .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES (?, ?, 1, ?, 1, 'create', ?)",
    )
    .bind(format!("{id}-v1"))
    .bind(id)
    .bind(serde_json::to_string(&snapshot).expect("snapshot"))
    .bind(created)
    .execute(database.pool())
    .await
    .expect("version");
}

fn exam_request(questions: Vec<(&str, f64)>, publish: bool) -> CreateExamRequest {
    CreateExamRequest {
        title: "期末考试".to_owned(),
        description: Some("描述".to_owned()),
        duration_minutes: 30,
        total_score: None,
        publish: Some(publish),
        questions: questions
            .into_iter()
            .map(|(question_id, score)| ExamQuestionInput {
                question_id: question_id.to_owned(),
                score,
            })
            .collect(),
        groups: Vec::new(),
        bank_ids: Vec::new(),
        random_seed: None,
    }
}

#[tokio::test]
async fn manual_exam_start_submit_confirm_and_timeout() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(
        &harness.database,
        "q1",
        QuestionType::SingleChoice,
        Some(json!("A")),
        10,
    )
    .await;
    insert_question(&harness.database, "q2", QuestionType::ShortAnswer, None, 20).await;
    let created = harness
        .service
        .create_exam(
            exam_request(vec![("q1", 3.0), ("q2", 2.0)], true),
            Some("exam-1"),
        )
        .await
        .expect("create exam");
    assert!(created.created);
    assert_eq!(created.exam.status, "published");
    assert_eq!(created.exam.total_score, 5.0);
    assert_eq!(created.exam.question_count, 2);
    assert_eq!(created.exam.questions[0].question_id, "q1");
    assert_eq!(created.exam.questions[0].score, 3.0);
    let replay = harness
        .service
        .create_exam(
            exam_request(vec![("q1", 3.0), ("q2", 2.0)], true),
            Some("exam-1"),
        )
        .await
        .expect("replay create");
    assert!(!replay.created);
    assert_eq!(replay.exam.id, created.exam.id);

    let started = harness
        .service
        .start_exam_attempt(
            &created.exam.id,
            StartExamRequest::default(),
            Some("start-1"),
        )
        .await
        .expect("start");
    assert!(started.created);
    assert_eq!(started.attempt.status, "in_progress");
    assert_eq!(started.attempt.deadline_at, 1_000 + 30 * 60_000);
    assert_eq!(started.session.session_type, "exam");
    assert_eq!(started.session.mode, "paper");
    assert_eq!(started.session.questions.len(), 2);
    assert!(started.session.questions[0].reveal.is_none());
    let replay = harness
        .service
        .start_exam_attempt(
            &created.exam.id,
            StartExamRequest::default(),
            Some("start-1"),
        )
        .await
        .expect("replay start");
    assert!(!replay.created);
    assert_eq!(replay.attempt.id, started.attempt.id);
    assert_eq!(replay.session.id, started.session.id);
    let second = harness
        .service
        .start_exam_attempt(&created.exam.id, StartExamRequest::default(), None)
        .await
        .expect("second attempt");
    assert_ne!(second.attempt.id, started.attempt.id);
    assert!(second.created);

    harness
        .service
        .save_answer(
            &started.session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("A")),
                time_spent_ms: Some(1_000),
            },
        )
        .await
        .expect("save objective");
    harness
        .service
        .save_answer(
            &started.session.id,
            SaveAnswerRequest {
                question_id: "q2".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: Some("文字答案".to_owned()),
                answer_json: None,
                time_spent_ms: Some(1_000),
            },
        )
        .await
        .expect("save subjective");
    harness
        .client
        .push_success(r#"{"score":1.5,"reason":"部分正确","scoring_points":[],"confidence":0.8}"#);
    let submitted = harness
        .service
        .submit_exam_attempt(&started.attempt.id, Some("submit-1"))
        .await
        .expect("submit");
    assert_eq!(submitted.attempt.status, "submitted");
    assert_eq!(submitted.attempt.raw_score, None);
    assert_eq!(submitted.attempt.confirmed_score, None);
    assert_eq!(submitted.attempt.confirmed_count, 1);
    assert_eq!(submitted.attempt.pending_count, 1);
    assert_eq!(submitted.submitted.len(), 2);
    assert!(
        submitted
            .submitted
            .iter()
            .all(|item| item.final_score.is_none()),
        "exam submission must not reveal per-answer scores before confirmation"
    );
    assert_eq!(submitted.summary.confirmed_score, 0.0);
    assert_eq!(submitted.summary.confirmed_max_score, 0.0);
    assert_eq!(submitted.session.summary.confirmed_score, 0.0);
    let sessions = harness
        .service
        .list_practice_sessions(PracticeSessionFilter {
            exam_id: Some(created.exam.id.clone()),
            page: 1,
            page_size: 20,
            ..Default::default()
        })
        .await
        .expect("exam sessions");
    assert!(
        sessions
            .items
            .iter()
            .all(|item| item.summary.confirmed_score == 0.0),
        "exam session lists must not reveal scores before confirmation"
    );
    let detail = harness
        .service
        .get_exam_attempt(&started.attempt.id)
        .await
        .expect("attempt detail");
    assert!(!detail.revealed);
    assert_eq!(detail.session.summary.confirmed_score, 0.0);
    assert!(detail
        .session
        .questions
        .iter()
        .all(|question| question.reveal.is_none()));

    let ran = harness
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("job");
    assert_eq!(ran.status, JobStatus::Succeeded);
    let grading_id: String = sqlx::query_scalar(
        "SELECT id FROM grading_records WHERE question_id = 'q2' AND is_current = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("grading id");
    let before_confirm = harness
        .service
        .get_exam_attempt(&started.attempt.id)
        .await
        .expect("attempt detail");
    assert_eq!(before_confirm.attempt.status, "submitted");
    assert!(!before_confirm.revealed);
    harness
        .service
        .confirm_grading(&grading_id, None)
        .await
        .expect("confirm grading");
    let confirmed = harness
        .service
        .get_exam_attempt(&started.attempt.id)
        .await
        .expect("attempt detail");
    assert_eq!(confirmed.attempt.status, "confirmed");
    assert_eq!(confirmed.attempt.raw_score, Some(4.5));
    assert_eq!(confirmed.attempt.confirmed_score, Some(4.5));
    assert!(confirmed.attempt.confirmed_at.is_some());
    assert!(confirmed.revealed);
    let q1 = &confirmed.session.questions[0];
    assert_eq!(q1.reveal.as_ref().unwrap().final_score, Some(3.0));
    assert_eq!(q1.reveal.as_ref().unwrap().answer_json, Some(json!("A")));
    let q2 = &confirmed.session.questions[1];
    assert_eq!(q2.reveal.as_ref().unwrap().final_score, Some(1.5));

    harness.clock.set(1_000 + 30 * 60_000);
    let late_submit = harness
        .service
        .submit_exam_attempt(&second.attempt.id, None)
        .await
        .expect("late manual submit uses the timeout path");
    assert_eq!(late_submit.attempt.status, "confirmed");
    assert_eq!(
        late_submit.attempt.submit_reason.as_deref(),
        Some("timeout")
    );
    assert_eq!(late_submit.attempt.confirmed_score, Some(0.0));
    assert_eq!(late_submit.attempt.confirmed_count, 2);
    let swept = harness.service.sweep_expired_exams().await.expect("sweep");
    assert_eq!(swept.processed, 0);
    assert!(swept.attempt_ids.is_empty());
    let again = harness
        .service
        .sweep_expired_exams()
        .await
        .expect("sweep again");
    assert_eq!(again.processed, 0);

    // With automatic timeout submission disabled, an expired attempt must still
    // accept a manual (late) submit.
    harness
        .service
        .update_learning_settings(UpdateLearningSettingsRequest {
            review_include_exams: false,
            exam_auto_submit_on_timeout: false,
            stats_timezone: "Asia/Shanghai".to_owned(),
            stats_subjective_correct_ratio: 0.6,
        })
        .await
        .expect("disable auto submit");
    let third = harness
        .service
        .start_exam_attempt(&created.exam.id, StartExamRequest::default(), None)
        .await
        .expect("third attempt");
    harness.clock.set(1_000 + 91 * 60_000);
    let manually_retaken = harness
        .service
        .submit_exam_attempt(&third.attempt.id, None)
        .await
        .expect("expired attempt can still be submitted when auto submit is off");
    assert_eq!(
        manually_retaken.attempt.submit_reason.as_deref(),
        Some("timeout")
    );
    assert_eq!(manually_retaken.attempt.status, "confirmed");
    let submit_again = harness
        .service
        .submit_exam_attempt(&started.attempt.id, None)
        .await
        .expect_err("already submitted");
    assert!(matches!(submit_again, LearningError::Conflict { .. }));

    sqlx::query(
        "UPDATE app_settings SET value_json = 'false' WHERE key = 'exam.auto_submit_on_timeout'",
    )
    .execute(harness.database.pool())
    .await
    .expect("disable auto submit");
    let third = harness
        .service
        .start_exam_attempt(&created.exam.id, StartExamRequest::default(), None)
        .await
        .expect("third attempt");
    harness.clock.set(1_000 + 30 * 60_000 + 1);
    let disabled = harness
        .service
        .sweep_expired_exams()
        .await
        .expect("disabled sweep");
    assert_eq!(disabled.processed, 0);
    let third_status: String = sqlx::query_scalar("SELECT status FROM exam_attempts WHERE id = ?")
        .bind(&third.attempt.id)
        .fetch_one(harness.database.pool())
        .await
        .expect("third status");
    assert_eq!(third_status, "in_progress");
}

#[tokio::test]
async fn random_assembly_is_deterministic_and_validates_groups() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    for (index, id) in ["q1", "q2", "q3"].iter().enumerate() {
        insert_question(
            &harness.database,
            id,
            QuestionType::SingleChoice,
            Some(json!("A")),
            10 + index as i64,
        )
        .await;
    }
    let request = CreateExamRequest {
        title: "随机试卷".to_owned(),
        description: None,
        duration_minutes: 60,
        total_score: None,
        publish: Some(true),
        questions: Vec::new(),
        groups: vec![ExamGroupInput {
            count: 2,
            score_each: 2.5,
            bank_ids: vec!["bank-1".to_owned()],
            category_ids: Vec::new(),
            knowledge_point_ids: Vec::new(),
            types: vec!["single_choice".to_owned()],
            difficulties: Vec::new(),
        }],
        bank_ids: Vec::new(),
        random_seed: Some(42),
    };
    let first = harness
        .service
        .create_exam(request.clone(), None)
        .await
        .expect("random exam");
    assert_eq!(first.exam.assembly_mode, "random");
    assert_eq!(first.exam.total_score, 5.0);
    assert_eq!(first.exam.question_count, 2);
    let first_ids: Vec<String> = first
        .exam
        .questions
        .iter()
        .map(|question| question.question_id.clone())
        .collect();
    let second = harness
        .service
        .create_exam(request.clone(), None)
        .await
        .expect("same seed");
    let second_ids: Vec<String> = second
        .exam
        .questions
        .iter()
        .map(|question| question.question_id.clone())
        .collect();
    assert_eq!(first_ids, second_ids);
    let mut different = first_ids.clone();
    different.sort();
    different.dedup();
    assert_eq!(different.len(), 2);

    let mut too_many = request.clone();
    too_many.groups[0].count = 5;
    let shortage = harness
        .service
        .create_exam(too_many, None)
        .await
        .expect_err("shortage");
    match shortage {
        LearningError::Conflict {
            data: Some(data), ..
        } => {
            assert_eq!(data["group_index"], json!(0));
            assert_eq!(data["available"], json!(3));
            assert_eq!(data["requested"], json!(5));
        }
        other => panic!("expected conflict data, got {other:?}"),
    }

    let mut bad_total = request.clone();
    bad_total.total_score = Some(9.0);
    let mismatch = harness
        .service
        .create_exam(bad_total, None)
        .await
        .expect_err("total mismatch");
    assert!(matches!(mismatch, LearningError::Validation { .. }));

    let partial = harness
        .service
        .list_exams(ExamFilter::default())
        .await
        .expect("list exams");
    assert_eq!(partial.total, 2);
    let archived = harness
        .service
        .archive_exam(&first.exam.id)
        .await
        .expect("archive");
    assert_eq!(archived.status, "archived");
    let default_list = harness
        .service
        .list_exams(ExamFilter::default())
        .await
        .expect("default list");
    assert_eq!(default_list.total, 1);
    let archived_list = harness
        .service
        .list_exams(ExamFilter {
            status: Some("archived".to_owned()),
            ..ExamFilter::default()
        })
        .await
        .expect("archived list");
    assert_eq!(archived_list.total, 1);
    let cannot_start = harness
        .service
        .start_exam_attempt(&first.exam.id, StartExamRequest::default(), None)
        .await
        .expect_err("start archived");
    assert!(matches!(cannot_start, LearningError::Conflict { .. }));
    let started = harness
        .service
        .start_exam_attempt(&second.exam.id, StartExamRequest::default(), None)
        .await
        .expect("start second");
    let restore_with_attempt = harness
        .service
        .restore_exam(&first.exam.id)
        .await
        .expect("restore archived without attempt");
    assert_eq!(restore_with_attempt.status, "draft");
    let published = harness
        .service
        .publish_exam(&first.exam.id)
        .await
        .expect("publish restored");
    assert_eq!(published.status, "published");
    let blocked = harness
        .service
        .update_exam(&second.exam.id, request.clone())
        .await
        .expect_err("update with attempt");
    assert!(matches!(blocked, LearningError::Conflict { .. }));
    harness
        .service
        .archive_exam(&second.exam.id)
        .await
        .expect("archive used");
    let restore_used = harness
        .service
        .restore_exam(&second.exam.id)
        .await
        .expect_err("restore used");
    assert!(matches!(restore_used, LearningError::Conflict { .. }));
    let attempts = harness
        .service
        .list_exam_attempts(ExamAttemptFilter::default())
        .await
        .expect("attempts");
    assert_eq!(attempts.total, 1);
    let _ = started;
}

#[tokio::test]
async fn exam_snapshot_survives_question_edits() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(
        &harness.database,
        "q1",
        QuestionType::SingleChoice,
        Some(json!("A")),
        10,
    )
    .await;
    let created = harness
        .service
        .create_exam(exam_request(vec![("q1", 5.0)], true), None)
        .await
        .expect("exam");
    let started = harness
        .service
        .start_exam_attempt(&created.exam.id, StartExamRequest::default(), None)
        .await
        .expect("start");
    sqlx::query("UPDATE questions SET stem = 'changed', status = 'archived' WHERE id = 'q1'")
        .execute(harness.database.pool())
        .await
        .expect("edit question");
    let detail = harness
        .service
        .get_exam_attempt(&started.attempt.id)
        .await
        .expect("detail");
    assert_eq!(detail.session.questions[0].stem, "stem q1");
    harness
        .service
        .save_answer(
            &started.session.id,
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
    let submitted = harness
        .service
        .submit_exam_attempt(&started.attempt.id, None)
        .await
        .expect("submit");
    assert_eq!(submitted.attempt.status, "confirmed");
    let detail = harness
        .service
        .get_exam_attempt(&started.attempt.id)
        .await
        .expect("detail after submit");
    assert!(detail.revealed);
    assert_eq!(detail.session.questions[0].stem, "stem q1");
    assert_eq!(
        detail.session.questions[0]
            .reveal
            .as_ref()
            .unwrap()
            .answer_json,
        Some(json!("A"))
    );
}

#[tokio::test]
async fn concurrent_exam_start_and_submit_are_serialized() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(
        &harness.database,
        "q1",
        QuestionType::SingleChoice,
        Some(json!("A")),
        10,
    )
    .await;
    insert_question(
        &harness.database,
        "q2",
        QuestionType::SingleChoice,
        Some(json!("A")),
        20,
    )
    .await;
    let exam = harness
        .service
        .create_exam(
            exam_request(vec![("q1", 2.0), ("q2", 2.0)], true),
            Some("race-exam"),
        )
        .await
        .expect("create exam")
        .exam;
    let service = harness.service.clone();
    let first =
        service.start_exam_attempt(&exam.id, StartExamRequest::default(), Some("race-start"));
    let second =
        service.start_exam_attempt(&exam.id, StartExamRequest::default(), Some("race-start"));
    let (first, second) = tokio::join!(first, second);
    let first = first.expect("start one");
    let second = second.expect("start replay");
    assert_eq!(first.attempt.id, second.attempt.id);
    assert_ne!(first.created, second.created);
    let attempt_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exam_attempts")
        .fetch_one(harness.database.pool())
        .await
        .expect("attempt count");
    assert_eq!(attempt_count, 1);

    let session_id = first.session.id.clone();
    for question_id in ["q1", "q2"] {
        harness
            .service
            .save_answer(
                &session_id,
                SaveAnswerRequest {
                    question_id: question_id.to_owned(),
                    answer_mode: "text".to_owned(),
                    answer_text: None,
                    answer_json: Some(json!("A")),
                    time_spent_ms: Some(100),
                },
            )
            .await
            .expect("save");
    }
    let attempt_id = first.attempt.id.clone();
    let service = harness.service.clone();
    let first = service.submit_exam_attempt(&attempt_id, Some("race-submit"));
    let second = service.submit_exam_attempt(&attempt_id, Some("race-submit"));
    let (first, second) = tokio::join!(first, second);
    let first = first.expect("submit one");
    let second = second.expect("submit replay");
    assert_eq!(first.attempt.status, "confirmed");
    assert_eq!(first.attempt.id, second.attempt.id);
    assert_eq!(first.submitted.len(), 2);
    let answer_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM practice_answers WHERE session_id = ?")
            .bind(&session_id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer count");
    assert_eq!(answer_count, 2);

    // Concurrent timeout sweeps must not double-submit or return backend errors.
    let expired = service
        .start_exam_attempt(&exam.id, StartExamRequest::default(), None)
        .await
        .expect("expired attempt");
    harness.clock.set(1_000 + 31 * 60_000);
    let (first, second) =
        tokio::join!(service.sweep_expired_exams(), service.sweep_expired_exams());
    let first = first.expect("sweep one");
    let second = second.expect("sweep two");
    assert_eq!(first.processed + second.processed, 1);
    let swept: (String, Option<String>) =
        sqlx::query_as("SELECT status, submit_reason FROM exam_attempts WHERE id = ?")
            .bind(&expired.attempt.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("swept attempt");
    assert_eq!(swept, ("confirmed".to_owned(), Some("timeout".to_owned())));
}
