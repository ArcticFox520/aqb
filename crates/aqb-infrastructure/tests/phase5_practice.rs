use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use aqb_application::learning::{
    Clock, CreatePracticeRequest, FinishPracticeRequest, LearningError, LearningRepository,
    LearningService, PracticeSelectionRequest, PracticeSessionFilter, SaveAnswerRequest,
    SubmitPracticeRequest, SubmitPracticeResult,
};
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_infrastructure::learning::SqliteLearningRepository;
use aqb_infrastructure::{DataPaths, Database};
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

    fn set(&self, now: i64) {
        self.now.store(now, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

struct Harness {
    _temp: tempfile::TempDir,
    database: Database,
    service: Arc<LearningService>,
    clock: Arc<TestClock>,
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
    let repo = Arc::new(SqliteLearningRepository::new(database.clone()));
    let repo: Arc<dyn LearningRepository> = repo;
    let clock_trait: Arc<dyn Clock> = clock.clone();
    let service = Arc::new(LearningService::new(repo, clock_trait));
    Harness {
        _temp: temp,
        database,
        service,
        clock,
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

fn snapshot(
    id: &str,
    question_type: QuestionType,
    answer_json: Option<Value>,
    options: Vec<QuestionOption>,
) -> QuestionVersionSnapshot {
    QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type,
        stem: format!("stem {id}"),
        options,
        answer_json,
        reference_answer: None,
        explanation: None,
        difficulty: Difficulty::Medium,
        default_score: 5.0,
        scoring_rubric: Vec::new(),
        knowledge_points: Vec::new(),
        tags: Vec::new(),
        source: QuestionSource::default(),
    }
}

async fn insert_question(
    database: &Database,
    id: &str,
    question_type: QuestionType,
    answer_json: Option<Value>,
    created_at: i64,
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
    let snapshot = snapshot(id, question_type, answer_json.clone(), options.clone());
    let snapshot_json = serde_json::to_string(&snapshot).expect("snapshot json");
    let options_json = serde_json::to_string(&options).expect("options json");
    let answer_json_text = answer_json.as_ref().map(Value::to_string);
    sqlx::query(
        "INSERT INTO questions \
         (id, bank_id, type, stem, options_json, answer_json, difficulty, default_score, \
          review_status, status, created_via, ai_generated, current_version_no, created_at, updated_at) \
         VALUES (?, 'bank-1', ?, ?, ?, ?, 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, ?, ?)",
    )
    .bind(id)
    .bind(question_type.as_str())
    .bind(format!("stem {id}"))
    .bind(options_json)
    .bind(answer_json_text)
    .bind(created_at)
    .bind(created_at)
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
    .bind(snapshot_json)
    .bind(created_at)
    .execute(database.pool())
    .await
    .expect("version");
}

fn selection(mode: &str) -> PracticeSelectionRequest {
    PracticeSelectionRequest {
        mode: mode.to_owned(),
        bank_id: Some("bank-1".to_owned()),
        category_ids: Vec::new(),
        knowledge_point_ids: Vec::new(),
        types: Vec::new(),
        difficulties: Vec::new(),
        count: 2,
        question_ids: Vec::new(),
        random_seed: None,
    }
}

fn create_request(selection: PracticeSelectionRequest) -> CreatePracticeRequest {
    CreatePracticeRequest {
        selection,
        title: Some("Practice".to_owned()),
    }
}

#[tokio::test]
async fn preview_and_create_fix_snapshots_and_replay_idempotently() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    for (id, created) in [("q1", 10), ("q2", 20), ("q3", 30)] {
        insert_question(
            &harness.database,
            id,
            QuestionType::SingleChoice,
            Some(json!("A")),
            created,
        )
        .await;
    }

    let preview = harness
        .service
        .preview_practice(selection("sequential"))
        .await
        .expect("preview");
    assert!(preview.valid);
    assert_eq!(preview.available, 3);
    assert_eq!(preview.selected_count, 2);
    assert_eq!(
        preview
            .questions
            .iter()
            .map(|question| question.question_id.as_str())
            .collect::<Vec<_>>(),
        vec!["q1", "q2"]
    );

    let result = harness
        .service
        .create_practice(create_request(selection("sequential")), Some("create-1"))
        .await
        .expect("create");
    assert!(result.created);
    assert_eq!(result.session.status, "in_progress");
    assert_eq!(result.session.questions.len(), 2);
    assert_eq!(result.session.questions[0].question_version_id, "q1-v1");
    assert!(result.session.questions[0].user.is_none());
    assert!(result.session.questions[0].reveal.is_none());

    let replay = harness
        .service
        .create_practice(create_request(selection("sequential")), Some("create-1"))
        .await
        .expect("replay");
    assert!(!replay.created);
    assert_eq!(replay.session.id, result.session.id);

    let conflict = harness
        .service
        .create_practice(
            CreatePracticeRequest {
                selection: selection("sequential"),
                title: Some("Different".to_owned()),
            },
            Some("create-1"),
        )
        .await
        .expect_err("different body");
    assert!(matches!(conflict, LearningError::Conflict { .. }));

    let sessions = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM practice_sessions")
        .fetch_one(harness.database.pool())
        .await
        .expect("count");
    assert_eq!(sessions, 1);

    let page = harness
        .service
        .list_practice_sessions(PracticeSessionFilter::default())
        .await
        .expect("list");
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].summary.question_count, 2);
}

#[tokio::test]
async fn favorite_and_wrong_modes_use_current_flags() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    for (id, created) in [("q1", 10), ("q2", 20), ("q3", 30)] {
        insert_question(
            &harness.database,
            id,
            QuestionType::SingleChoice,
            Some(json!("A")),
            created,
        )
        .await;
    }
    sqlx::query(
        "INSERT INTO favorites (id, question_id, note, created_at, updated_at) \
         VALUES ('f1', 'q2', NULL, 1, 1)",
    )
    .execute(harness.database.pool())
    .await
    .expect("favorite");
    sqlx::query(
        "INSERT INTO mistakes \
         (id, question_id, question_version_id, wrong_count, first_wrong_at, last_wrong_at, \
          mastered, created_at, updated_at) \
         VALUES ('m1', 'q3', 'q3-v1', 1, 1, 1, 0, 1, 1)",
    )
    .execute(harness.database.pool())
    .await
    .expect("mistake");

    let favorites = harness
        .service
        .preview_practice(selection("favorite"))
        .await
        .expect("favorites");
    assert_eq!(
        favorites
            .questions
            .iter()
            .map(|question| question.question_id.as_str())
            .collect::<Vec<_>>(),
        vec!["q2"]
    );
    let wrong = harness
        .service
        .preview_practice(selection("wrong"))
        .await
        .expect("wrong");
    assert_eq!(
        wrong
            .questions
            .iter()
            .map(|question| question.question_id.as_str())
            .collect::<Vec<_>>(),
        vec!["q3"]
    );
}

#[tokio::test]
async fn custom_missing_and_shortage_are_distinct_errors() {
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

    let mut custom = selection("custom");
    custom.question_ids = vec!["q1".to_owned(), "missing".to_owned()];
    let preview = harness
        .service
        .preview_practice(custom.clone())
        .await
        .expect("preview custom");
    assert!(!preview.valid);
    assert_eq!(preview.missing_question_ids, vec!["missing"]);
    let error = harness
        .service
        .create_practice(create_request(custom), None)
        .await
        .expect_err("custom missing");
    assert!(matches!(
        error,
        LearningError::Validation { data: Some(_), .. }
    ));

    let mut shortage = selection("sequential");
    shortage.count = 5;
    let preview = harness
        .service
        .preview_practice(shortage.clone())
        .await
        .expect("preview shortage");
    assert!(!preview.valid);
    assert_eq!(preview.available, 1);
    assert_eq!(preview.requested, 5);
    let error = harness
        .service
        .create_practice(create_request(shortage), None)
        .await
        .expect_err("shortage");
    assert!(matches!(
        error,
        LearningError::Conflict { data: Some(_), .. }
    ));
}

#[tokio::test]
async fn submit_rule_grades_and_is_naturally_and_key_idempotent() {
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
    let mut custom = selection("custom");
    custom.question_ids = vec!["q1".to_owned(), "q2".to_owned()];
    let session = harness
        .service
        .create_practice(create_request(custom), None)
        .await
        .expect("create")
        .session;

    let after = harness
        .service
        .save_answer(
            &session.id,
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
    assert_eq!(
        after.questions[0].user.as_ref().unwrap().answer_json,
        Some(json!("A"))
    );
    assert!(after.questions[0].reveal.is_none());

    harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q2".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: Some("my answer".to_owned()),
                answer_json: None,
                time_spent_ms: None,
            },
        )
        .await
        .expect("save subjective");

    let submitted: SubmitPracticeResult = harness
        .service
        .submit_practice(
            &session.id,
            SubmitPracticeRequest::default(),
            Some("submit-1"),
        )
        .await
        .expect("submit");
    assert_eq!(submitted.submitted.len(), 2);
    let objective = submitted
        .submitted
        .iter()
        .find(|item| item.question_id == "q1")
        .expect("objective");
    assert_eq!(objective.grading_status, "confirmed");
    assert_eq!(objective.final_score, Some(5.0));
    let subjective = submitted
        .submitted
        .iter()
        .find(|item| item.question_id == "q2")
        .expect("subjective");
    assert_eq!(subjective.grading_status, "failed");
    assert_eq!(objective.failure_code, None);
    assert!(subjective.failure_code.is_some());
    assert_eq!(submitted.summary.confirmed_count, 1);
    assert_eq!(submitted.summary.failed_count, 1);
    assert_eq!(submitted.summary.attempt_count, 2);
    assert_eq!(submitted.summary.confirmed_score, 5.0);

    let detail = harness
        .service
        .get_practice_session(&session.id)
        .await
        .expect("detail");
    assert_eq!(
        detail.questions[0].user.as_ref().unwrap().submission_status,
        "submitted"
    );
    let reveal = detail.questions[0]
        .reveal
        .as_ref()
        .expect("objective reveal");
    assert_eq!(reveal.answer_json, Some(json!("A")));
    assert_eq!(reveal.final_score, Some(5.0));
    assert_eq!(
        detail.questions[1]
            .reveal
            .as_ref()
            .expect("subjective reveal")
            .final_score,
        None
    );

    let repeat = harness
        .service
        .submit_practice(&session.id, SubmitPracticeRequest::default(), None)
        .await
        .expect("repeat");
    assert!(repeat.submitted.is_empty());
    let grads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM grading_records")
        .fetch_one(harness.database.pool())
        .await
        .expect("grading count");
    assert_eq!(grads, 2);

    let replay = harness
        .service
        .submit_practice(
            &session.id,
            SubmitPracticeRequest::default(),
            Some("submit-1"),
        )
        .await
        .expect("replay");
    assert_eq!(replay.submitted.len(), 2);
}

#[tokio::test]
async fn empty_drafts_do_not_block_finish_and_non_empty_drafts_require_auto_submit() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(&harness.database, "q1", QuestionType::ShortAnswer, None, 10).await;
    let mut custom = selection("custom");
    custom.question_ids = vec!["q1".to_owned()];

    let empty_session = harness
        .service
        .create_practice(create_request(custom.clone()), None)
        .await
        .expect("create")
        .session;
    harness
        .service
        .save_answer(
            &empty_session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "image".to_owned(),
                answer_text: None,
                answer_json: None,
                time_spent_ms: None,
            },
        )
        .await
        .expect("empty draft");
    let finished = harness
        .service
        .finish_session(
            &empty_session.id,
            FinishPracticeRequest { auto_submit: false },
        )
        .await
        .expect("empty draft finish");
    assert_eq!(finished.status, "finished");

    let session = harness
        .service
        .create_practice(create_request(custom), None)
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
                answer_text: Some("answer".to_owned()),
                answer_json: None,
                time_spent_ms: None,
            },
        )
        .await
        .expect("draft");
    let conflict = harness
        .service
        .finish_session(&session.id, FinishPracticeRequest { auto_submit: false })
        .await
        .expect_err("draft blocks finish");
    assert!(matches!(
        conflict,
        LearningError::Conflict { data: Some(_), .. }
    ));
    let finished = harness
        .service
        .finish_session(&session.id, FinishPracticeRequest { auto_submit: true })
        .await
        .expect("auto submit");
    assert_eq!(finished.status, "finished");
    assert_eq!(finished.summary.failed_count, 1);
}

#[tokio::test]
async fn pause_resume_and_finish_use_wall_clock_without_pause_time() {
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
    let mut single = selection("sequential");
    single.count = 1;
    let session = harness
        .service
        .create_practice(create_request(single), None)
        .await
        .expect("create")
        .session;
    harness.clock.set(2_000);
    let paused = harness
        .service
        .pause_session(&session.id)
        .await
        .expect("pause");
    assert_eq!(paused.status, "paused");
    assert_eq!(paused.active_duration_ms, 1_000);
    harness.clock.set(5_000);
    let resumed = harness
        .service
        .resume_session(&session.id)
        .await
        .expect("resume");
    assert_eq!(resumed.status, "in_progress");
    harness.clock.set(6_000);
    let finished = harness
        .service
        .finish_session(&session.id, FinishPracticeRequest { auto_submit: false })
        .await
        .expect("finish");
    assert_eq!(finished.status, "finished");
    assert_eq!(finished.active_duration_ms, 2_000);
}

#[tokio::test]
async fn objective_image_draft_without_structured_answer_is_rejected_at_submit() {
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
    let mut single = selection("sequential");
    single.count = 1;
    let session = harness
        .service
        .create_practice(create_request(single), None)
        .await
        .expect("create")
        .session;
    let detail = harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "image".to_owned(),
                answer_text: None,
                answer_json: None,
                time_spent_ms: None,
            },
        )
        .await
        .expect("draft");
    let answer_id = detail.questions[0].user.as_ref().unwrap().id.clone();
    sqlx::query(
        "INSERT INTO answer_attachments \
         (id, answer_id, original_filename, original_relative_path, mime_type, size_bytes, \
          sha256, created_at, updated_at) \
         VALUES ('att-1', ?, 'a.png', 'att-1.png', 'image/png', 1, 'hash', 1, 1)",
    )
    .bind(&answer_id)
    .execute(harness.database.pool())
    .await
    .expect("attachment");
    let error = harness
        .service
        .submit_practice(&session.id, SubmitPracticeRequest::default(), None)
        .await
        .expect_err("objective image needs structured answer");
    match error {
        LearningError::Validation {
            data: Some(data), ..
        } => {
            assert_eq!(data["question_ids"], json!(["q1"]));
        }
        other => panic!("expected validation data, got {other:?}"),
    }
}

#[tokio::test]
async fn saving_after_submit_creates_a_new_attempt_and_does_not_replace_formal_history() {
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
    let mut single = selection("sequential");
    single.count = 1;
    let session = harness
        .service
        .create_practice(create_request(single), None)
        .await
        .expect("create")
        .session;

    let first = harness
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
        .expect("first draft");
    let first_answer = first.questions[0].user.as_ref().unwrap().id.clone();
    let second = harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("A")),
                time_spent_ms: Some(200),
            },
        )
        .await
        .expect("overwrite draft");
    assert_eq!(second.questions[0].user.as_ref().unwrap().id, first_answer);

    harness
        .service
        .submit_practice(&session.id, SubmitPracticeRequest::default(), None)
        .await
        .expect("submit first attempt");

    let third = harness
        .service
        .save_answer(
            &session.id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("B")),
                time_spent_ms: None,
            },
        )
        .await
        .expect("new attempt");
    let second_answer = third.questions[0].user.as_ref().expect("latest draft");
    assert_eq!(second_answer.attempt_no, 2);
    assert_ne!(second_answer.id, first_answer);
    assert_eq!(second_answer.submission_status, "draft");
    assert!(third.questions[0].reveal.is_none());
    assert_eq!(third.summary.confirmed_count, 1);
    assert_eq!(third.summary.confirmed_score, 5.0);
    let answers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM practice_answers")
        .fetch_one(harness.database.pool())
        .await
        .expect("answer count");
    assert_eq!(answers, 2);
}

#[tokio::test]
async fn concurrent_create_submit_and_save_never_return_backend_errors() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    for (id, created) in [("q1", 10), ("q2", 20)] {
        insert_question(
            &harness.database,
            id,
            QuestionType::SingleChoice,
            Some(json!("A")),
            created,
        )
        .await;
    }
    let mut custom = selection("custom");
    custom.question_ids = vec!["q1".to_owned(), "q2".to_owned()];
    let request = create_request(custom.clone());
    let service = harness.service.clone();
    let first = service.create_practice(request.clone(), Some("race-create"));
    let second = service.create_practice(request, Some("race-create"));
    let (first, second) = tokio::join!(first, second);
    let first = first.expect("first create");
    let second = second.expect("concurrent create replay");
    assert_eq!(first.session.id, second.session.id);
    assert_ne!(first.created, second.created);
    let session_id = first.session.id.clone();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM practice_sessions")
        .fetch_one(harness.database.pool())
        .await
        .expect("session count");
    assert_eq!(count, 1);

    let save = SaveAnswerRequest {
        question_id: "q1".to_owned(),
        answer_mode: "text".to_owned(),
        answer_text: None,
        answer_json: Some(json!("A")),
        time_spent_ms: Some(1_000),
    };
    let service = harness.service.clone();
    let save1 = service.save_answer(&session_id, save.clone());
    let save2 = service.save_answer(&session_id, save);
    let (save1, save2) = tokio::join!(save1, save2);
    for result in [save1, save2] {
        match result {
            Ok(_) | Err(LearningError::Conflict { .. }) => {}
            Err(error) => panic!("concurrent save must not return backend error: {error:?}"),
        }
    }
    let duplicate_latest: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT 1 FROM practice_answers WHERE session_id = ? \
         AND question_id = 'q1' AND is_latest = 1 GROUP BY session_id, question_id HAVING COUNT(*) > 1)",
    )
    .bind(&session_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("latest duplicates");
    assert_eq!(duplicate_latest, 0);
}

#[tokio::test]
async fn concurrent_submits_with_same_key_replay_and_different_keys_conflict() {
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
    let mut custom = selection("custom");
    custom.question_ids = vec!["q1".to_owned()];
    let session = harness
        .service
        .create_practice(create_request(custom), None)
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
    let service = harness.service.clone();
    let first =
        service.submit_practice(&session.id, SubmitPracticeRequest::default(), Some("same"));
    let second =
        service.submit_practice(&session.id, SubmitPracticeRequest::default(), Some("same"));
    let (first, second) = tokio::join!(first, second);
    let first = first.expect("submit one");
    let second = second.expect("same-key submit replay");
    assert_eq!(
        first.summary.confirmed_count,
        second.summary.confirmed_count
    );
    let gradings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM grading_records WHERE answer_id IN \
         (SELECT id FROM practice_answers WHERE session_id = ?)",
    )
    .bind(&session.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("grading count");
    assert_eq!(gradings, 1);

    // A second session with two different keys must serialize to one success and
    // one conflict, never a backend/500 error.
    let mut custom = selection("custom");
    custom.question_ids = vec!["q1".to_owned()];
    let session = harness
        .service
        .create_practice(create_request(custom), None)
        .await
        .expect("create second")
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
        .expect("save second");
    let service = harness.service.clone();
    let first = service.submit_practice(&session.id, SubmitPracticeRequest::default(), Some("a"));
    let second = service.submit_practice(&session.id, SubmitPracticeRequest::default(), Some("b"));
    let (first, second) = tokio::join!(first, second);
    let mut ok = 0;
    let mut conflict = 0;
    for result in [first, second] {
        match result {
            Ok(_) => ok += 1,
            Err(LearningError::Conflict { .. }) => conflict += 1,
            Err(error) => panic!("concurrent submit must not return backend error: {error:?}"),
        }
    }
    assert!(ok >= 1, "one submit must succeed");
    assert_eq!(ok + conflict, 2);
    let gradings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM grading_records WHERE answer_id IN \
         (SELECT id FROM practice_answers WHERE session_id = ?)",
    )
    .bind(&session.id)
    .fetch_one(harness.database.pool())
    .await
    .expect("grading count");
    assert_eq!(gradings, 1);
    let answers: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM practice_answers WHERE session_id = ?")
            .bind(&session.id)
            .fetch_one(harness.database.pool())
            .await
            .expect("answer count");
    assert_eq!(answers, 1);
}
