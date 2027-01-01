use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aqb_ai::DefaultPromptBuilder;
use aqb_application::ai::{
    AiAttemptUsage, AiChatRequest, AiChatResult, AiClient, AiClientError, AiClientErrorKind,
    AiConnection, AiListModelsResult, AiProbeCheck, AiProbeReport, AiPromptBuilder, AiService,
    CreateModel, CreateProvider,
};
use aqb_application::learning::time;
use aqb_application::learning::{
    Clock, CreatePracticeRequest, LearningError, LearningService, PracticeSelectionRequest,
    SaveAnswerRequest, StatsQuery, StatsTrendsQuery, SubmitPracticeRequest,
    UpdateLearningSettingsRequest,
};
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_domain::{AiUsageStatus, JobKind};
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
            usage: vec![AiAttemptUsage {
                request_type: "chat".to_owned(),
                status: AiUsageStatus::Success,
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
            }],
        }));
    }
}

#[async_trait]
impl AiClient for FakeAiClient {
    async fn list_models(
        &self,
        _connection: &AiConnection,
    ) -> Result<AiListModelsResult, AiClientError> {
        Err(AiClientError {
            kind: AiClientErrorKind::Configuration,
            message: "unused".to_owned(),
            retryable: false,
            http_status: None,
            usage: Vec::new(),
        })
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

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    service: Arc<LearningService>,
    clock: Arc<TestClock>,
    client: Arc<FakeAiClient>,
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
    let keys = Arc::new(SecretApiKeyStore::new(secrets));
    let client = Arc::new(FakeAiClient::default());
    let ai_service = Arc::new(AiService::new(ai_repo, settings, keys, client.clone()));
    let provider = ai_service
        .create_provider(CreateProvider {
            name: "Stats Provider".to_owned(),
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
            model_name: "stats-model".to_owned(),
            display_name: Some("Stats Model".to_owned()),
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
            Some(model.id),
        )]))
        .await
        .expect("bindings");
    let prompt: Arc<dyn AiPromptBuilder> = Arc::new(DefaultPromptBuilder);
    let service = Arc::new(LearningService::with_ai(
        learning_repo,
        clock.clone(),
        ai_service,
        client.clone(),
        prompt,
    ));
    let job_repo: Arc<dyn aqb_application::repositories::JobRepository> =
        Arc::new(SqliteJobRepository::new(database.clone()));
    let mut dispatcher = JobDispatcher::new();
    dispatcher.register(
        JobKind::TextGrading,
        Arc::new(aqb_application::learning::TextGradingHandler::new(
            service.clone(),
        )),
    );
    let config = WorkerConfig {
        worker_id: "stats-worker".to_owned(),
        ..Default::default()
    };
    let worker = Arc::new(JobWorker::new(job_repo, Arc::new(dispatcher), config));
    Harness {
        _temp: temp,
        database,
        service,
        clock,
        client,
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
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 5.0,
        scoring_rubric: Vec::new(),
        knowledge_points: vec![aqb_domain::content::QuestionKnowledgePoint {
            id: "kp1".to_owned(),
            name: "知识点一".to_owned(),
            is_primary: true,
        }],
        tags: Vec::new(),
        source: QuestionSource::default(),
    };
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, options_json, answer_json, difficulty, default_score, \
          review_status, status, created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES (?, 'bank-1', ?, ?, ?, ?, 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, 1, 1)",
    )
    .bind(id)
    .bind(question_type.as_str())
    .bind(format!("stem {id}"))
    .bind(serde_json::to_string(&options).expect("options"))
    .bind(answer_json.as_ref().map(|value| value.to_string()))
    .execute(database.pool())
    .await
    .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES (?, ?, 1, ?, 1, 'create', 1)",
    )
    .bind(format!("{id}-v1"))
    .bind(id)
    .bind(serde_json::to_string(&snapshot).expect("snapshot"))
    .execute(database.pool())
    .await
    .expect("version");
    sqlx::query(
        "INSERT OR IGNORE INTO knowledge_points \
         (id, bank_id, name, created_at, updated_at) \
         VALUES ('kp1', 'bank-1', '知识点一', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("knowledge point");
    sqlx::query(
        "INSERT OR IGNORE INTO question_knowledge_points \
         (id, question_id, knowledge_point_id, is_primary, created_at) \
         VALUES (?, ?, 'kp1', 1, 1)",
    )
    .bind(format!("{id}-kp1"))
    .bind(id)
    .execute(database.pool())
    .await
    .expect("question kp");
}

async fn create_session(harness: &Harness, question_ids: &[&str]) -> String {
    harness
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
                    count: question_ids.len() as i64,
                    question_ids: question_ids.iter().map(|id| (*id).to_owned()).collect(),
                    random_seed: None,
                },
                title: Some("Stats".to_owned()),
            },
            None,
        )
        .await
        .expect("create")
        .session
        .id
}

#[tokio::test]
async fn stats_count_latest_confirmed_attempts_and_breakdowns() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(
        &harness.database,
        "q1",
        QuestionType::SingleChoice,
        Some(json!("A")),
    )
    .await;
    insert_question(&harness.database, "q2", QuestionType::ShortAnswer, None).await;
    let session_id = create_session(&harness, &["q1", "q2"]).await;
    harness
        .service
        .save_answer(
            &session_id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("B")),
                time_spent_ms: Some(1_000),
            },
        )
        .await
        .expect("save q1 wrong");
    harness
        .service
        .save_answer(
            &session_id,
            SaveAnswerRequest {
                question_id: "q2".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: Some("subjective".to_owned()),
                answer_json: None,
                time_spent_ms: None,
            },
        )
        .await
        .expect("save q2");
    harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit first");
    let mid = harness
        .service
        .stats_overview(StatsQuery::default())
        .await
        .expect("mid overview");
    assert_eq!(mid.answer_count, 1);
    assert_eq!(mid.correct_count, 0);
    assert_eq!(mid.wrong_count, 1);
    assert_eq!(mid.attempt_count, 2);
    assert_eq!(mid.confirmed_score_sum, 0.0);
    assert_eq!(mid.max_score_sum, 5.0);

    harness
        .service
        .save_answer(
            &session_id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("A")),
                time_spent_ms: None,
            },
        )
        .await
        .expect("save q1 correct new attempt");
    harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit second");
    let after_second = harness
        .service
        .stats_overview(StatsQuery::default())
        .await
        .expect("overview second");
    assert_eq!(after_second.answer_count, 1);
    assert_eq!(after_second.correct_count, 1);
    assert_eq!(after_second.attempt_count, 3);
    assert_eq!(after_second.confirmed_score_sum, 5.0);

    harness
        .service
        .finish_session(
            &session_id,
            aqb_application::learning::FinishPracticeRequest::default(),
        )
        .await
        .expect("finish");
    harness
        .client
        .push_success(r#"{"score":3.0,"reason":"部分正确","scoring_points":[],"confidence":0.8}"#);
    harness.worker.run_once().await.expect("worker");
    let grading_id: String = sqlx::query_scalar(
        "SELECT id FROM grading_records WHERE question_id = 'q2' AND is_current = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("q2 grading");
    harness
        .service
        .confirm_grading(&grading_id, None)
        .await
        .expect("confirm q2");
    let overview = harness
        .service
        .stats_overview(StatsQuery::default())
        .await
        .expect("overview");
    assert_eq!(overview.answer_count, 2);
    assert_eq!(overview.correct_count, 2);
    assert_eq!(overview.attempt_count, 3);
    assert_eq!(overview.confirmed_score_sum, 8.0);
    assert_eq!(overview.max_score_sum, 10.0);
    assert_eq!(overview.score_rate, 0.8);
    assert_eq!(overview.practice_session_count, 1);
    assert_eq!(overview.study_duration_ms, 0);
    assert_eq!(overview.by_type.len(), 2);
    let points = harness
        .service
        .stats_knowledge_points(StatsQuery::default())
        .await
        .expect("knowledge points");
    assert_eq!(points.items.len(), 1);
    assert_eq!(points.items[0].key, "kp1");
    assert_eq!(points.items[0].label.as_deref(), Some("知识点一"));
    assert_eq!(points.items[0].answer_count, 2);
    assert_eq!(points.items[0].correct_count, 2);

    let filtered = harness
        .service
        .stats_overview(StatsQuery {
            bank_id: Some("bank-1".to_owned()),
            ..StatsQuery::default()
        })
        .await
        .expect("bank filter");
    assert_eq!(filtered.answer_count, 2);
    let other_bank = harness
        .service
        .stats_overview(StatsQuery {
            bank_id: Some("bank-other".to_owned()),
            ..StatsQuery::default()
        })
        .await
        .expect("other bank");
    assert_eq!(other_bank.answer_count, 0);
    assert_eq!(other_bank.practice_session_count, 0);

    let mistakes = harness
        .service
        .stats_mistakes(StatsQuery::default())
        .await
        .expect("mistakes stats");
    assert_eq!(mistakes.total, 2);
    assert_eq!(mistakes.unmastered, 2);
    assert_eq!(mistakes.mastered, 0);
}

#[tokio::test]
async fn settings_threshold_timezone_rebuild_and_trends() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(&harness.database, "q1", QuestionType::ShortAnswer, None).await;
    let utc_midnight = time::parse_local_date_start_ms_tz("2026-03-08", "UTC").expect("date");
    harness
        .clock
        .set(utc_midnight + 4 * 3_600_000 + 30 * 60_000);
    let session_id = create_session(&harness, &["q1"]).await;
    harness
        .service
        .save_answer(
            &session_id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: Some("答案".to_owned()),
                answer_json: None,
                time_spent_ms: None,
            },
        )
        .await
        .expect("save");
    harness
        .service
        .submit_practice(&session_id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit");
    harness
        .client
        .push_success(r#"{"score":3.0,"reason":"部分正确","scoring_points":[],"confidence":0.8}"#);
    harness.worker.run_once().await.expect("worker");
    let grading_id: String = sqlx::query_scalar(
        "SELECT id FROM grading_records WHERE question_id = 'q1' AND is_current = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("grading");
    harness
        .service
        .confirm_grading(&grading_id, None)
        .await
        .expect("confirm");

    let defaults = harness
        .service
        .get_learning_settings()
        .await
        .expect("settings");
    assert_eq!(defaults.stats_timezone, "Asia/Shanghai");
    assert_eq!(defaults.stats_subjective_correct_ratio, 0.6);
    assert!(!defaults.review_include_exams);
    assert!(defaults.exam_auto_submit_on_timeout);

    let overview = harness
        .service
        .stats_overview(StatsQuery::default())
        .await
        .expect("overview");
    assert_eq!(overview.answer_count, 1);
    assert_eq!(overview.correct_count, 1);

    let updated = harness
        .service
        .update_learning_settings(UpdateLearningSettingsRequest {
            review_include_exams: true,
            exam_auto_submit_on_timeout: false,
            stats_timezone: "America/New_York".to_owned(),
            stats_subjective_correct_ratio: 0.8,
        })
        .await
        .expect("update settings");
    assert_eq!(updated.stats_timezone, "America/New_York");
    let state = harness.service.stats_rebuild().await.expect("rebuild");
    assert_eq!(state.state.timezone, "America/New_York");
    assert_eq!(state.state.subjective_correct_ratio, 0.8);
    assert!(state.rows >= 1);
    let state_row: (String, f64, i64) = sqlx::query_as(
        "SELECT timezone, subjective_correct_ratio, caliber_version FROM learning_stats_state WHERE id = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("state row");
    assert_eq!(state_row, ("America/New_York".to_owned(), 0.8, 1));
    let daily_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM learning_daily_stats")
        .fetch_one(harness.database.pool())
        .await
        .expect("daily rows");
    assert!(daily_rows >= 1);

    let overview = harness
        .service
        .stats_overview(StatsQuery::default())
        .await
        .expect("overview after threshold");
    assert_eq!(overview.answer_count, 1);
    assert_eq!(overview.correct_count, 0, "0.6 ratio is below 0.8");

    let local_day = harness
        .service
        .stats_overview(StatsQuery {
            from_date: Some("2026-03-07".to_owned()),
            to_date: Some("2026-03-07".to_owned()),
            ..StatsQuery::default()
        })
        .await
        .expect("NY date 03-07");
    assert_eq!(local_day.answer_count, 1);
    let next_day = harness
        .service
        .stats_overview(StatsQuery {
            from_date: Some("2026-03-08".to_owned()),
            to_date: Some("2026-03-08".to_owned()),
            ..StatsQuery::default()
        })
        .await
        .expect("NY date 03-08");
    assert_eq!(next_day.answer_count, 0);

    let trends = harness
        .service
        .stats_trends(StatsTrendsQuery {
            from_date: Some("2026-03-06".to_owned()),
            to_date: Some("2026-03-09".to_owned()),
            granularity: Some("week".to_owned()),
            ..StatsTrendsQuery::default()
        })
        .await
        .expect("weekly trends");
    assert_eq!(trends.granularity, "week");
    assert_eq!(trends.points.len(), 2);
    assert_eq!(trends.points[0].date, "2026-03-02");
    assert_eq!(trends.points[0].answer_count, 1);
    assert_eq!(trends.points[1].date, "2026-03-09");
    assert_eq!(trends.points[1].answer_count, 0);

    let default_trends = harness
        .service
        .stats_trends(StatsTrendsQuery::default())
        .await
        .expect("default trends");
    assert_eq!(default_trends.points.len(), 30);
    assert_eq!(default_trends.to_date, "2026-03-07");

    let invalid_timezone = harness
        .service
        .update_learning_settings(UpdateLearningSettingsRequest {
            stats_timezone: "No/SuchZone".to_owned(),
            ..updated
        })
        .await
        .expect_err("invalid timezone");
    assert!(matches!(invalid_timezone, LearningError::Validation { .. }));
    let invalid_ratio = harness
        .service
        .update_learning_settings(UpdateLearningSettingsRequest {
            stats_subjective_correct_ratio: 1.5,
            ..defaults.clone()
        })
        .await
        .expect_err("invalid ratio");
    assert!(matches!(invalid_ratio, LearningError::Validation { .. }));
    let zero_ratio = harness
        .service
        .update_learning_settings(UpdateLearningSettingsRequest {
            stats_subjective_correct_ratio: 0.0,
            ..defaults.clone()
        })
        .await
        .expect_err("zero ratio would mark every subjective answer correct");
    assert!(matches!(zero_ratio, LearningError::Validation { .. }));

    sqlx::query(
        "UPDATE learning_stats_state SET timezone = 'UTC', caliber_version = 0 WHERE id = 1",
    )
    .execute(harness.database.pool())
    .await
    .expect("corrupt state");
    let _ = harness
        .service
        .stats_overview(StatsQuery::default())
        .await
        .expect("overview rebuilds stale state");
    let repaired: (String, i64) =
        sqlx::query_as("SELECT timezone, caliber_version FROM learning_stats_state WHERE id = 1")
            .fetch_one(harness.database.pool())
            .await
            .expect("repaired state");
    assert_eq!(repaired, ("America/New_York".to_owned(), 1));

    let _ = json!({"ok": true});
}

#[tokio::test]
async fn concurrent_stats_reads_and_rebuilds_are_serialized() {
    let harness = setup().await;
    sqlx::query("UPDATE learning_stats_state SET rebuilt_at = 0, caliber_version = 0")
        .execute(harness.database.pool())
        .await
        .expect("mark stale");
    let service = harness.service.clone();
    let read1 = service.stats_overview(StatsQuery::default());
    let read2 = service.stats_overview(StatsQuery::default());
    let rebuild1 = service.stats_rebuild();
    let rebuild2 = service.stats_rebuild();
    let (read1, read2, rebuild1, rebuild2) = tokio::join!(read1, read2, rebuild1, rebuild2);
    read1.expect("overview one");
    read2.expect("overview two");
    rebuild1.expect("rebuild one");
    rebuild2.expect("rebuild two");
    let state: (String, i64, i64) = sqlx::query_as(
        "SELECT timezone, caliber_version, rebuilt_at FROM learning_stats_state WHERE id = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("state");
    assert_eq!(state.0, "Asia/Shanghai");
    assert_eq!(state.1, 1);
    assert!(state.2 > 0);
}
