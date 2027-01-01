use aqb_application::learning::{
    CreatePracticeRequest, GradingFilter, LearningError, PracticeSelectionRequest,
    SaveAnswerRequest, SubmitPracticeRequest,
};
use aqb_desktop_lib::commands::command_error;
use aqb_desktop_lib::commands_learning::{
    exam_archive_for, grading_confirm_for, grading_list_for, learning_settings_get_for,
    practice_create_for, practice_get_session_for, practice_preview_for, practice_save_answer_for,
    practice_submit_for, statistics_overview_for,
};
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_infrastructure::bootstrap::build_application;
use aqb_infrastructure::{DataPaths, Database};
use serde_json::json;
use tempfile::tempdir;

struct Harness {
    _temp: tempfile::TempDir,
    runtime: aqb_infrastructure::bootstrap::AppRuntime,
}

async fn setup() -> Harness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    insert_question(&database).await;
    let runtime = build_application(paths, database).await.expect("runtime");
    Harness {
        _temp: temp,
        runtime,
    }
}

async fn insert_question(database: &Database) {
    sqlx::query(
        "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
         VALUES ('bank-1', 'Bank', 0, 'active', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("bank");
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
        stem: "stem q1".to_owned(),
        options: options.clone(),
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
         VALUES ('q1', 'bank-1', 'single_choice', 'stem q1', ?, '\"A\"', 'medium', 5.0, 'approved', 'active', 'manual', 0, 1, 1, 1)",
    )
    .bind(serde_json::to_string(&options).expect("options"))
    .execute(database.pool())
    .await
    .expect("question");
    sqlx::query(
        "INSERT INTO question_versions \
         (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
         VALUES ('q1-v1', 'q1', 1, ?, 1, 'create', 1)",
    )
    .bind(serde_json::to_string(&snapshot).expect("snapshot"))
    .execute(database.pool())
    .await
    .expect("version");
}

fn selection(question_ids: Vec<&str>) -> PracticeSelectionRequest {
    PracticeSelectionRequest {
        mode: "custom".to_owned(),
        bank_id: Some("bank-1".to_owned()),
        category_ids: Vec::new(),
        knowledge_point_ids: Vec::new(),
        types: Vec::new(),
        difficulties: Vec::new(),
        count: question_ids.len() as i64,
        question_ids: question_ids.into_iter().map(str::to_owned).collect(),
        random_seed: None,
    }
}

#[test]
fn desktop_learning_commands_contract_and_sweeper() {
    tauri::async_runtime::block_on(async {
        let harness = setup().await;
        let app = harness.runtime.application.as_ref();
        let preview = practice_preview_for(app, selection(vec!["q1"]))
            .await
            .expect("preview");
        assert!(preview.valid);
        let request = CreatePracticeRequest {
            selection: selection(vec!["q1"]),
            title: Some("Desktop".to_owned()),
        };
        let created = practice_create_for(app, request.clone(), Some("desktop-create".to_owned()))
            .await
            .expect("create");
        let session_id = created.session.id.clone();
        let replay = practice_create_for(app, request, Some("desktop-create".to_owned()))
            .await
            .expect("replay");
        assert!(!replay.created);
        assert_eq!(replay.session.id, session_id);
        let detail = practice_get_session_for(app, &session_id)
            .await
            .expect("detail");
        assert_eq!(detail.questions.len(), 1);
        practice_save_answer_for(
            app,
            &session_id,
            SaveAnswerRequest {
                question_id: "q1".to_owned(),
                answer_mode: "text".to_owned(),
                answer_text: None,
                answer_json: Some(json!("A")),
                time_spent_ms: Some(1_000),
            },
        )
        .await
        .expect("save");
        let submitted = practice_submit_for(
            app,
            &session_id,
            SubmitPracticeRequest::default(),
            Some("desktop-submit".to_owned()),
        )
        .await
        .expect("submit");
        assert_eq!(submitted.submitted[0].grading_status, "confirmed");
        let page = grading_list_for(app, GradingFilter::default())
            .await
            .expect("grading list");
        assert_eq!(page.total, 1);
        let grading_id = page.items[0].grading_id.clone().expect("grading id");
        let error = grading_confirm_for(app, &grading_id, None)
            .await
            .expect_err("confirmed rule cannot confirm again");
        assert_eq!(error.code, 40901);
        let overview = statistics_overview_for(app, Default::default())
            .await
            .expect("stats");
        assert_eq!(overview.answer_count, 1);
        let settings = learning_settings_get_for(app).await.expect("settings");
        assert_eq!(settings.settings.stats_timezone, "Asia/Shanghai");
        assert_eq!(settings.sm2_policy.ease_default, 2.5);
        let error = exam_archive_for(app, "missing")
            .await
            .expect_err("missing exam");
        assert_eq!(error.code, 40401);
        let missing = practice_preview_for(app, selection(vec!["missing"]))
            .await
            .expect("preview missing");
        assert!(!missing.valid);
        let _ = command_error(LearningError::validation("x"));

        let swept = harness.runtime.sweeper.sweep_once().await.expect("sweep");
        assert_eq!(swept.processed, 0);
        assert!(harness
            .runtime
            .worker
            .run_once()
            .await
            .expect("worker")
            .is_none());
    });
}
