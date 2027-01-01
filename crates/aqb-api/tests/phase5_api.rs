use aqb_api::router;
use aqb_common::now_ms;
use aqb_domain::content::{
    Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
};
use aqb_infrastructure::bootstrap::build_application;
use aqb_infrastructure::{DataPaths, Database};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::tempdir;
use tower::ServiceExt;

struct ApiHarness {
    _temp: tempfile::TempDir,
    database: Database,
    app: Router,
}

async fn setup() -> ApiHarness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    insert_question(&database).await;
    let runtime = build_application(paths, database.clone())
        .await
        .expect("runtime");
    ApiHarness {
        _temp: temp,
        database,
        app: router(runtime.application),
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

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    idempotency_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    let request = if let Some(body) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        builder
            .body(Body::from(serde_json::to_vec(&body).expect("json")))
            .expect("request")
    } else {
        builder.body(Body::empty()).expect("request")
    };
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&bytes).to_string()}));
    (status, value)
}

#[tokio::test]
async fn practice_flow_errors_data_and_learning_routes() {
    let harness = setup().await;
    let selection = json!({
        "mode": "custom",
        "bank_id": "bank-1",
        "count": 1,
        "question_ids": ["q1"]
    });
    let (status, preview) = call(
        &harness.app,
        Method::POST,
        "/api/v1/practice/preview",
        None,
        Some(selection.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["data"]["valid"], json!(true));

    let (status, created) = call(
        &harness.app,
        Method::POST,
        "/api/v1/practice/sessions",
        Some("create-1"),
        Some(selection.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let session_id = created["data"]["session"]["id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let (status, replay) = call(
        &harness.app,
        Method::POST,
        "/api/v1/practice/sessions",
        Some("create-1"),
        Some(selection),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay["data"]["created"], json!(false));
    assert_eq!(replay["data"]["session"]["id"], json!(session_id));

    let (status, saved) = call(
        &harness.app,
        Method::POST,
        &format!("/api/v1/practice/sessions/{session_id}/answers"),
        None,
        Some(json!({
            "question_id": "q1",
            "answer_mode": "text",
            "answer_text": null,
            "answer_json": "A",
            "time_spent_ms": 1000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "save response {saved}");
    let (status, submitted) = call(
        &harness.app,
        Method::POST,
        &format!("/api/v1/practice/sessions/{session_id}/submit"),
        Some("submit-1"),
        Some(json!({"question_ids": []})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "submit response {submitted}");
    assert_eq!(
        submitted["data"]["submitted"][0]["grading_status"],
        json!("confirmed")
    );

    let (status, grading) = call(
        &harness.app,
        Method::GET,
        "/api/v1/grading?method=rule",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(grading["data"]["total"], json!(1));
    let grading_id = grading["data"]["items"][0]["grading_id"]
        .as_str()
        .expect("grading id")
        .to_owned();
    let (status, detail) = call(
        &harness.app,
        Method::GET,
        &format!("/api/v1/grading/{grading_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["data"]["status"], json!("confirmed"));

    let (status, overview) = call(
        &harness.app,
        Method::GET,
        "/api/v1/statistics/overview",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(overview["data"]["answer_count"], json!(1));
    assert_eq!(overview["data"]["correct_count"], json!(1));
    assert_eq!(overview["data"]["attempt_count"], json!(1));

    let (status, mistakes) = call(&harness.app, Method::GET, "/api/v1/mistakes", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mistakes["data"]["total"], json!(0));

    let (status, favorites) = call(
        &harness.app,
        Method::POST,
        "/api/v1/favorites",
        None,
        Some(json!({"question_id": "q1", "note": "重点"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let favorite_id = favorites["data"]["id"]
        .as_str()
        .expect("favorite id")
        .to_owned();
    let (status, favorite_list) = call(
        &harness.app,
        Method::GET,
        "/api/v1/favorites?question_id=q1",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(favorite_list["data"]["total"], json!(1));
    let (status, deleted) = call(
        &harness.app,
        Method::DELETE,
        &format!("/api/v1/favorites/{favorite_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deleted["data"]["deleted"], json!(true));

    let (status, summary) = call(
        &harness.app,
        Method::GET,
        "/api/v1/reviews/summary",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(summary["data"]["active_count"], json!(1));

    let (status, settings) = call(
        &harness.app,
        Method::GET,
        "/api/v1/settings/learning",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        settings["data"]["settings"]["stats_timezone"],
        json!("Asia/Shanghai")
    );
    assert_eq!(
        settings["data"]["sm2_policy"]["mastered_interval_days"],
        json!(21.0)
    );
    assert!(settings["data"]["stats_state"].is_object());

    let (status, update) = call(
        &harness.app,
        Method::PUT,
        "/api/v1/settings/learning",
        None,
        Some(json!({
            "review_include_exams": true,
            "exam_auto_submit_on_timeout": true,
            "stats_timezone": "UTC",
            "stats_subjective_correct_ratio": 0.5
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "settings update {update}");
    assert_eq!(update["data"]["settings"]["stats_timezone"], json!("UTC"));

    let (status, missing) = call(
        &harness.app,
        Method::POST,
        "/api/v1/practice/sessions",
        None,
        Some(json!({
            "mode": "custom",
            "bank_id": "bank-1",
            "count": 1,
            "question_ids": ["missing"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing["code"], json!(42200));
    assert_eq!(missing["data"]["missing_question_ids"], json!(["missing"]));
    assert!(missing["request_id"].is_string());

    let (status, not_found) = call(
        &harness.app,
        Method::GET,
        "/api/v1/practice/sessions/missing",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(not_found["code"], json!(40401));
    assert!(not_found["data"].is_null());

    let (status, favorite_missing) = call(
        &harness.app,
        Method::POST,
        "/api/v1/favorites",
        None,
        Some(json!({"question_id": "missing"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(favorite_missing["code"], json!(40401));
}
