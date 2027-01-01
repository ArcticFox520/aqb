use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use aqb_application::learning::{
    AdjustGradingRequest, Clock, CreateFavoriteRequest, CreatePracticeRequest,
    CreateReviewSessionRequest, FavoriteFilter, LearningError, LearningRepository, LearningService,
    MistakeFilter, PracticeSelectionRequest, ReviewEventFilter, ReviewFilter, SaveAnswerRequest,
    SubmitPracticeRequest, UpdateFavoriteRequest, UpdateMistakeRequest,
};
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_infrastructure::learning::SqliteLearningRepository;
use aqb_infrastructure::{DataPaths, Database};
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
    let repo: Arc<dyn LearningRepository> =
        Arc::new(SqliteLearningRepository::new(database.clone()));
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

async fn insert_question(
    database: &Database,
    id: &str,
    answer_json: serde_json::Value,
    created: i64,
) {
    let options = vec![
        QuestionOption {
            key: "A".to_owned(),
            text: "A".to_owned(),
        },
        QuestionOption {
            key: "B".to_owned(),
            text: "B".to_owned(),
        },
    ];
    let snapshot = QuestionVersionSnapshot {
        snapshot_version: 1,
        bank_id: "bank-1".to_owned(),
        category_id: None,
        question_type: QuestionType::SingleChoice,
        stem: format!("stem {id}"),
        options: options.clone(),
        answer_json: Some(answer_json.clone()),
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
         VALUES (?, 'bank-1', 'single_choice', ?, ?, ?, 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, ?, ?)",
    )
    .bind(id)
    .bind(format!("stem {id}"))
    .bind(serde_json::to_string(&options).expect("options"))
    .bind(answer_json.to_string())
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

async fn submit_answer(
    harness: &Harness,
    question_id: &str,
    answer_json: serde_json::Value,
) -> (String, String) {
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
                    question_ids: vec![question_id.to_owned()],
                    random_seed: None,
                },
                title: Some("Practice".to_owned()),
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
                question_id: question_id.to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(answer_json),
                time_spent_ms: Some(1_000),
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
        "SELECT id FROM grading_records WHERE question_id = ? AND is_current = 1",
    )
    .bind(question_id)
    .fetch_one(harness.database.pool())
    .await
    .expect("grading id");
    (session.id, grading_id)
}

#[tokio::test]
async fn mistakes_and_favorites_reads_patch_and_visibility() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(&harness.database, "q1", json!("A"), 10).await;
    insert_question(&harness.database, "q2", json!("A"), 20).await;
    submit_answer(&harness, "q1", json!("B")).await;

    let page = harness
        .service
        .list_mistakes(MistakeFilter::default())
        .await
        .expect("mistakes");
    assert_eq!(page.total, 1);
    let mistake = &page.items[0];
    assert_eq!(mistake.question_id, "q1");
    assert_eq!(mistake.wrong_count, 1);
    assert!(!mistake.mastered);

    let updated = harness
        .service
        .update_mistake(
            &mistake.id,
            UpdateMistakeRequest {
                mastered: Some(true),
                note: Some(" 注意审题 ".to_owned()),
            },
        )
        .await
        .expect("update mistake");
    assert!(updated.mastered);
    assert_eq!(updated.user_note.as_deref(), Some("注意审题"));
    let mastered = harness
        .service
        .list_mistakes(MistakeFilter {
            mastered: Some(true),
            ..MistakeFilter::default()
        })
        .await
        .expect("mastered filter");
    assert_eq!(mastered.total, 1);

    harness.clock.set(2_000);
    submit_answer(&harness, "q1", json!("B")).await;
    let reloaded = harness
        .service
        .list_mistakes(MistakeFilter::default())
        .await
        .expect("mistakes after new wrong");
    assert_eq!(reloaded.items[0].wrong_count, 2);
    assert!(!reloaded.items[0].mastered);
    assert_eq!(reloaded.items[0].user_note.as_deref(), Some("注意审题"));

    let grading_id: String = sqlx::query_scalar(
        "SELECT id FROM grading_records WHERE question_id = 'q1' AND is_current = 1",
    )
    .fetch_one(harness.database.pool())
    .await
    .expect("current grading");
    harness
        .service
        .adjust_grading(
            &grading_id,
            AdjustGradingRequest {
                score: 5.0,
                reason: "补分".to_owned(),
            },
            None,
        )
        .await
        .expect("adjust full");
    let remaining: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM mistakes WHERE question_id = 'q1'")
            .fetch_one(harness.database.pool())
            .await
            .expect("mistakes");
    assert_eq!(remaining, 1, "earlier wrong grading remains");

    let favorite = harness
        .service
        .create_favorite(CreateFavoriteRequest {
            question_id: "q1".to_owned(),
            note: Some("收藏".to_owned()),
        })
        .await
        .expect("favorite");
    let duplicate = harness
        .service
        .create_favorite(CreateFavoriteRequest {
            question_id: "q1".to_owned(),
            note: None,
        })
        .await
        .expect_err("duplicate favorite");
    assert!(matches!(duplicate, LearningError::Conflict { .. }));
    let unavailable = harness
        .service
        .create_favorite(CreateFavoriteRequest {
            question_id: "missing".to_owned(),
            note: None,
        })
        .await
        .expect_err("missing question");
    assert!(matches!(unavailable, LearningError::NotFound { .. }));
    let favorites = harness
        .service
        .list_favorites(FavoriteFilter::default())
        .await
        .expect("favorites");
    assert_eq!(favorites.total, 1);
    assert_eq!(favorites.items[0].id, favorite.id);
    let updated = harness
        .service
        .update_favorite(
            &favorite.id,
            UpdateFavoriteRequest {
                note: Some("新备注".to_owned()),
            },
        )
        .await
        .expect("update favorite");
    assert_eq!(updated.note.as_deref(), Some("新备注"));
    let cleared = harness
        .service
        .update_favorite(
            &favorite.id,
            UpdateFavoriteRequest {
                note: Some("   ".to_owned()),
            },
        )
        .await
        .expect("clear favorite note");
    assert_eq!(cleared.note, None);

    sqlx::query("UPDATE questions SET status = 'archived' WHERE id = 'q1'")
        .execute(harness.database.pool())
        .await
        .expect("archive");
    let hidden = harness
        .service
        .list_favorites(FavoriteFilter::default())
        .await
        .expect("hidden favorites");
    assert_eq!(hidden.total, 0);
    let row_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM favorites")
        .fetch_one(harness.database.pool())
        .await
        .expect("favorite row");
    assert_eq!(row_count, 1);

    harness
        .service
        .delete_favorite(&favorite.id)
        .await
        .expect("delete favorite");
    let after_delete = harness
        .service
        .delete_favorite(&favorite.id)
        .await
        .expect_err("delete again");
    assert!(matches!(after_delete, LearningError::NotFound { .. }));
}

#[tokio::test]
async fn review_summary_actions_events_and_sessions() {
    let harness = setup().await;
    create_bank(&harness.database).await;
    insert_question(&harness.database, "q1", json!("A"), 10).await;
    insert_question(&harness.database, "q2", json!("A"), 20).await;
    submit_answer(&harness, "q1", json!("A")).await;
    submit_answer(&harness, "q2", json!("A")).await;

    let schedule_id: String =
        sqlx::query_scalar("SELECT id FROM review_schedules WHERE question_id = 'q1'")
            .fetch_one(harness.database.pool())
            .await
            .expect("schedule");
    let due_at: i64 = sqlx::query_scalar("SELECT due_at FROM review_schedules WHERE id = ?")
        .bind(&schedule_id)
        .fetch_one(harness.database.pool())
        .await
        .expect("due");
    assert_eq!(due_at, 1_000 + 86_400_000);

    let summary = harness.service.review_summary().await.expect("summary");
    assert_eq!(summary.active_count, 2);
    assert_eq!(summary.due_now, 0);
    assert_eq!(summary.next_due_at, Some(due_at));
    assert_eq!(summary.timezone, "Asia/Shanghai");
    assert!(!summary.include_exams);

    let manual_not_due = harness
        .service
        .create_review_session(
            CreateReviewSessionRequest {
                mode: "manual".to_owned(),
                question_ids: vec!["q2".to_owned()],
                ..CreateReviewSessionRequest::default()
            },
            None,
        )
        .await
        .expect("manual review may select a not-yet-due question");
    assert_eq!(manual_not_due.session.session_type, "review");
    assert_eq!(manual_not_due.session.mode, "manual");
    assert_eq!(manual_not_due.session.questions.len(), 1);
    assert_eq!(manual_not_due.session.questions[0].question_id, "q2");

    let paused = harness
        .service
        .pause_review(&schedule_id)
        .await
        .expect("pause");
    assert_eq!(paused.status, "paused");
    let paused_again = harness
        .service
        .pause_review(&schedule_id)
        .await
        .expect_err("pause again");
    assert!(matches!(paused_again, LearningError::Conflict { .. }));
    let resumed = harness
        .service
        .resume_review(&schedule_id)
        .await
        .expect("resume");
    assert_eq!(resumed.status, "active");
    let mastered = harness
        .service
        .master_review(&schedule_id)
        .await
        .expect("master");
    assert_eq!(mastered.status, "mastered");
    assert!(mastered.manual_mastered);
    assert!(mastered.manual_mastered_at.is_some());
    let paused_mastered = harness
        .service
        .pause_review(&schedule_id)
        .await
        .expect("pause mastered");
    assert_eq!(paused_mastered.status, "paused");
    assert!(paused_mastered.manual_mastered);
    let resumed_mastered = harness
        .service
        .resume_review(&schedule_id)
        .await
        .expect("resume mastered");
    assert_eq!(resumed_mastered.status, "mastered");
    harness.clock.set(5_000);
    let reopened = harness
        .service
        .reopen_review(&schedule_id)
        .await
        .expect("reopen");
    assert_eq!(reopened.status, "active");
    assert!(!reopened.manual_mastered);
    assert_eq!(reopened.due_at, 5_000);

    let detail = harness
        .service
        .get_review(&schedule_id)
        .await
        .expect("detail");
    assert_eq!(detail.review.id, schedule_id);
    let manual_events = detail
        .events
        .iter()
        .filter(|event| event.event_kind == "manual")
        .count();
    assert_eq!(manual_events, 6);
    assert!(detail
        .events
        .iter()
        .any(|event| event.event_kind == "confirm"));

    let missing_action = harness
        .service
        .pause_review("missing")
        .await
        .expect_err("missing schedule");
    assert!(matches!(missing_action, LearningError::NotFound { .. }));

    let events = harness
        .service
        .list_review_events(ReviewEventFilter {
            question_id: Some("q1".to_owned()),
            from_date: Some("1970-01-01".to_owned()),
            to_date: Some("1970-01-01".to_owned()),
            page: 1,
            page_size: 50,
            ..ReviewEventFilter::default()
        })
        .await
        .expect("events");
    assert!(events.total >= 6);

    harness.clock.set(200_000_000);
    let summary = harness
        .service
        .review_summary()
        .await
        .expect("later summary");
    assert_eq!(summary.due_now, 2);
    assert_eq!(summary.overdue, 2);
    assert_eq!(summary.mastered_count, 0);
    assert_eq!(summary.next_due_at, None);

    let due_session = harness
        .service
        .create_review_session(
            CreateReviewSessionRequest {
                mode: "due".to_owned(),
                question_ids: Vec::new(),
                knowledge_point_ids: Vec::new(),
                limit: 20,
                include_overdue: true,
            },
            Some("due-1"),
        )
        .await
        .expect("due session");
    assert!(due_session.created);
    assert_eq!(due_session.session.session_type, "review");
    assert_eq!(due_session.session.mode, "due");
    assert_eq!(due_session.session.title.as_deref(), Some("间隔复习"));
    assert_eq!(due_session.session.questions.len(), 2);
    assert_eq!(due_session.session.questions[0].question_id, "q1");
    let replay = harness
        .service
        .create_review_session(
            CreateReviewSessionRequest {
                mode: "due".to_owned(),
                question_ids: Vec::new(),
                knowledge_point_ids: Vec::new(),
                limit: 20,
                include_overdue: true,
            },
            Some("due-1"),
        )
        .await
        .expect("replay due");
    assert!(!replay.created);
    assert_eq!(replay.session.id, due_session.session.id);

    let exclude_overdue = harness
        .service
        .create_review_session(
            CreateReviewSessionRequest {
                mode: "due".to_owned(),
                include_overdue: false,
                ..CreateReviewSessionRequest::default()
            },
            None,
        )
        .await
        .expect_err("exclude overdue");
    assert!(matches!(exclude_overdue, LearningError::Conflict { .. }));

    let manual_session = harness
        .service
        .create_review_session(
            CreateReviewSessionRequest {
                mode: "manual".to_owned(),
                question_ids: vec!["q2".to_owned()],
                ..CreateReviewSessionRequest::default()
            },
            None,
        )
        .await
        .expect("manual session");
    assert_eq!(manual_session.session.mode, "manual");
    assert_eq!(manual_session.session.title.as_deref(), Some("手动复习"));
    assert_eq!(manual_session.session.questions[0].question_id, "q2");

    let manual_missing_filters = harness
        .service
        .create_review_session(
            CreateReviewSessionRequest {
                mode: "manual".to_owned(),
                ..CreateReviewSessionRequest::default()
            },
            None,
        )
        .await
        .expect_err("manual requires filters");
    assert!(matches!(
        manual_missing_filters,
        LearningError::Validation { .. }
    ));

    let reviews = harness
        .service
        .list_reviews(ReviewFilter {
            due_only: Some(true),
            exclude_paused: Some(true),
            ..ReviewFilter::default()
        })
        .await
        .expect("reviews");
    assert_eq!(reviews.total, 2);
    assert_eq!(reviews.items[0].question_id, "q1");
}
