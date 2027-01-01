use std::sync::Arc;

use aqb_api::router;
use aqb_application::content::{ContentService, CreateQuestion};
use aqb_application::Application;
use aqb_domain::content::{Difficulty, QuestionType};
use aqb_infrastructure::content::{SpreadsheetQuestionCodec, SqliteContentRepository};
use aqb_infrastructure::{DataPaths, Database};
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::{tempdir, TempDir};
use tower::ServiceExt;

async fn setup() -> (TempDir, Router, Arc<ContentService>) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure data dirs");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect database");
    database.migrate().await.expect("migrate database");
    let repository = Arc::new(SqliteContentRepository::new(database.clone()));
    let codec = Arc::new(SpreadsheetQuestionCodec);
    let service = Arc::new(ContentService::new(repository.clone(), repository, codec));
    let application =
        Arc::new(Application::with_storage(Arc::new(database)).with_content(service.clone()));
    (temp, router(application), service)
}

async fn send_bytes(
    app: &Router,
    method: Method,
    path: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let request = builder
        .body(Body::from(body.to_vec()))
        .expect("request must build");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("response body must be readable")
        .to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!("response must be JSON: {error}; status={status}; bytes={bytes:?}")
    });
    (status, headers, json)
}

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    match body {
        Some(body) => {
            let bytes = serde_json::to_vec(&body).expect("serialize request body");
            send_bytes(app, method, path, Some("application/json"), &bytes).await
        }
        None => send_bytes(app, method, path, None, &[]).await,
    }
}

fn assert_request_id(headers: &HeaderMap, body: &Value) {
    let header_id = headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .expect("response must carry x-request-id");
    assert_eq!(body["request_id"], header_id);
}

fn assert_error_envelope(
    status: StatusCode,
    headers: &HeaderMap,
    body: &Value,
    expected_status: StatusCode,
    expected_code: i64,
) {
    assert_eq!(status, expected_status, "body: {body}");
    assert_eq!(body["code"], expected_code, "body: {body}");
    assert!(body["data"].is_null(), "body: {body}");
    assert!(
        !body["message"]
            .as_str()
            .expect("error message must be text")
            .is_empty(),
        "body: {body}"
    );
    assert_request_id(headers, body);
}

fn id_of(body: &Value) -> String {
    body["data"]["id"]
        .as_str()
        .expect("response must contain data.id")
        .to_owned()
}

async fn create_bank(app: &Router, name: &str) -> String {
    let (status, _headers, body) = send(
        app,
        Method::POST,
        "/api/v1/question-banks",
        Some(json!({"name": name})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    id_of(&body)
}

#[tokio::test]
async fn content_routes_require_the_content_service() {
    let app = router(Arc::new(Application::new()));
    let (status, headers, body) = send(&app, Method::GET, "/api/v1/question-banks", None).await;

    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::SERVICE_UNAVAILABLE,
        50301,
    );
}

#[tokio::test]
async fn taxonomy_routes_enforce_conflicts_cycles_revisions_and_delete_guards() {
    let (_temp, app, _service) = setup().await;
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/question-banks",
        Some(json!({
            "name": "  Bank  ",
            "description": "  Description  ",
            "sort_order": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    assert_eq!(body["code"], 0);
    assert_eq!(body["message"], "success");
    assert_eq!(body["data"]["name"], "Bank");
    assert_eq!(body["data"]["description"], "Description");
    assert_eq!(body["data"]["revision"], 1);
    assert_eq!(body["data"]["status"], "active");
    assert_request_id(&headers, &body);
    let bank_id = id_of(&body);

    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/question-banks",
        Some(json!({"name": "Bank"})),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/question-banks",
        Some(json!({"name": "   "})),
    )
    .await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::UNPROCESSABLE_ENTITY,
        42200,
    );

    let (status, _headers, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/question-banks/{bank_id}"),
        Some(json!({
            "expected_revision": 1,
            "name": "Renamed",
            "description": null,
            "sort_order": 2,
            "status": "archived"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["revision"], 2);
    assert_eq!(body["data"]["status"], "archived");

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        "/api/v1/question-banks?status=archived",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["id"], bank_id);

    let (status, headers, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/question-banks/{bank_id}"),
        Some(json!({
            "expected_revision": 1,
            "name": "Stale",
            "description": null,
            "sort_order": 0,
            "status": "active"
        })),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(json!({
            "bank_id": bank_id,
            "parent_id": null,
            "name": "Root",
            "description": null,
            "sort_order": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let root_id = id_of(&body);
    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/categories",
        Some(json!({
            "bank_id": bank_id,
            "parent_id": root_id,
            "name": "Child",
            "description": null,
            "sort_order": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let child_id = id_of(&body);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/categories?bank_id={bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 2);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/categories/{child_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["name"], "Child");

    let (status, headers, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/categories/{root_id}"),
        Some(json!({
            "expected_revision": 1,
            "name": "Root",
            "parent_id": child_id
        })),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, headers, body) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/question-banks/{bank_id}?expected_revision=2"),
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, _headers, body) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/categories/{child_id}?expected_revision=1"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], true);
    let (status, _headers, body) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/categories/{root_id}?expected_revision=1"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/knowledge-points",
        Some(json!({
            "bank_id": bank_id,
            "parent_id": null,
            "name": "Source",
            "description": null,
            "sort_order": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let source_id = id_of(&body);
    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/knowledge-points",
        Some(json!({
            "bank_id": bank_id,
            "parent_id": null,
            "name": "Target",
            "description": null,
            "sort_order": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let target_id = id_of(&body);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/knowledge-points?bank_id={bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 2);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/knowledge-points/{target_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["name"], "Target");

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        &format!("/api/v1/knowledge-points/{source_id}/merge"),
        Some(json!({
            "target_id": target_id,
            "source_expected_revision": 1,
            "target_expected_revision": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["status"], "merged");
    assert_eq!(body["data"]["revision"], 2);

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/tags",
        Some(json!({"name": "Tag"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    let tag_id = id_of(&body);
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/tags",
        Some(json!({"name": "tag"})),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);
    let (status, _headers, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/tags/{tag_id}"),
        Some(json!({"expected_revision": 1, "name": "Renamed"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["revision"], 2);
    let (status, _headers, body) =
        send(&app, Method::GET, &format!("/api/v1/tags/{tag_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["name"], "Renamed");
    let (status, _headers, body) = send(&app, Method::GET, "/api/v1/tags", None).await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);
    let (status, _headers, body) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/tags/{tag_id}?expected_revision=2"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], true);

    let (status, _headers, body) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/question-banks/{bank_id}?expected_revision=2"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], true);
}

#[tokio::test]
async fn questions_expose_crud_versions_soft_restore_and_default_review_filter() {
    let (_temp, app, service) = setup().await;
    let bank_id = create_bank(&app, "Question Bank").await;

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/questions",
        Some(json!({
            "bank_id": bank_id,
            "category_id": null,
            "type": "single_choice",
            "stem": "Original",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A",
            "reference_answer": null,
            "explanation": null,
            "difficulty": "medium",
            "default_score": 1.0,
            "scoring_rubric": [],
            "knowledge_point_ids": [],
            "primary_knowledge_point_id": null,
            "tag_ids": [],
            "source_document_id": null,
            "source_page_numbers": [],
            "source_excerpt": null
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    assert_eq!(body["data"]["revision"], 1);
    assert_eq!(body["data"]["current_version_no"], 1);
    assert_eq!(body["data"]["review_status"], "approved");
    assert_eq!(body["data"]["created_via"], "manual");
    let question_id = id_of(&body);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions/{question_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["stem"], "Original");

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["page"], 1);
    assert_eq!(body["data"]["page_size"], 20);
    assert_eq!(body["data"]["items"][0]["id"], question_id);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}&type=single_choice"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);

    let (status, _headers, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/questions/{question_id}"),
        Some(json!({
            "expected_revision": 1,
            "category_id": null,
            "type": "single_choice",
            "stem": "Updated",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A",
            "reference_answer": null,
            "explanation": null,
            "difficulty": "medium",
            "default_score": 1.0,
            "scoring_rubric": [],
            "knowledge_point_ids": [],
            "primary_knowledge_point_id": null,
            "tag_ids": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["revision"], 2);
    assert_eq!(body["data"]["current_version_no"], 2);

    let (status, headers, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/questions/{question_id}"),
        Some(json!({
            "expected_revision": 1,
            "category_id": null,
            "type": "single_choice",
            "stem": "Stale",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A",
            "reference_answer": null,
            "explanation": null,
            "difficulty": "medium",
            "default_score": 1.0,
            "scoring_rubric": [],
            "knowledge_point_ids": [],
            "primary_knowledge_point_id": null,
            "tag_ids": []
        })),
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::CONFLICT, 40901);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions/{question_id}/versions"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 2);
    assert_eq!(body["data"]["items"][0]["version_no"], 2);
    assert_eq!(body["data"]["items"][1]["version_no"], 1);
    assert_eq!(body["data"]["items"][1]["snapshot"]["stem"], "Original");

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions/{question_id}/versions/1"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["version_no"], 1);
    assert_eq!(body["data"]["change_type"], "create");
    assert_eq!(body["data"]["snapshot"]["stem"], "Original");

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        &format!("/api/v1/questions/{question_id}/versions/1/restore"),
        Some(json!({"expected_revision": 2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["revision"], 3);
    assert_eq!(body["data"]["current_version_no"], 3);
    assert_eq!(body["data"]["stem"], "Original");

    let (status, _headers, body) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/questions/{question_id}?expected_revision=3"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["deleted"], true);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 0);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}&include_deleted=true&status=all"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        &format!("/api/v1/questions/{question_id}/restore"),
        Some(json!({"expected_revision": 4})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["revision"], 5);
    assert!(body["data"]["deleted_at"].is_null());
    assert_eq!(body["data"]["status"], "active");

    let ai = service
        .create_ai_question(
            CreateQuestion {
                bank_id: bank_id.clone(),
                category_id: None,
                question_type: QuestionType::TrueFalse,
                stem: "AI Pending".to_owned(),
                options: Vec::new(),
                answer_json: Some(json!(true)),
                reference_answer: None,
                explanation: None,
                difficulty: Difficulty::Medium,
                default_score: 1.0,
                scoring_rubric: Vec::new(),
                knowledge_point_ids: Vec::new(),
                primary_knowledge_point_id: None,
                tag_ids: Vec::new(),
                source_document_id: None,
                source_page_numbers: Vec::new(),
                source_excerpt: None,
            },
            None,
        )
        .await
        .expect("create ai question");

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}&review_status=all"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 2);
    let pending = body["data"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["id"] == ai.id.as_str())
        .expect("pending ai question");
    assert_eq!(pending["review_status"], "pending_review");

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions/{}", ai.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["review_status"], "pending_review");
}

#[tokio::test]
async fn import_export_roundtrips_json_and_xlsx_through_base64() {
    let (_temp, app, _service) = setup().await;
    let bank_id = create_bank(&app, "Import Bank").await;
    let second_bank_id = create_bank(&app, "Second Bank").await;

    let rows = json!([
        {
            "type": "single_choice",
            "stem": "Imported JSON",
            "options": [
                {"key": "A", "text": "Alpha"},
                {"key": "B", "text": "Beta"}
            ],
            "answer_json": "A"
        },
        {
            "type": "single_choice",
            "stem": "Broken",
            "options": [{"key": "A", "text": "Alpha"}],
            "answer_json": "A"
        }
    ]);
    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/questions/import",
        Some(json!({
            "bank_id": bank_id,
            "filename": "questions.json",
            "content_base64": STANDARD.encode(serde_json::to_vec(&rows).expect("json"))
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["imported"], 1);
    assert_eq!(body["data"]["failed"], 1);
    assert_eq!(body["data"]["errors"][0]["row"], 2);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["created_via"], "import");
    assert_eq!(body["data"]["items"][0]["review_status"], "approved");
    assert_eq!(body["data"]["items"][0]["stem"], "Imported JSON");

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/questions/export",
        Some(json!({
            "format": "json",
            "filter": {"bank_id": bank_id}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["mime_type"], "application/json");
    let json_filename = body["data"]["filename"].as_str().expect("json filename");
    assert!(json_filename.starts_with("questions-export-"));
    assert!(json_filename.ends_with(".json"));
    let json_bytes = STANDARD
        .decode(
            body["data"]["content_base64"]
                .as_str()
                .expect("json base64"),
        )
        .expect("decode json base64");
    let wrapper: Value = serde_json::from_slice(&json_bytes).expect("json export");
    assert_eq!(wrapper["format"], "aqb-questions");
    assert_eq!(wrapper["format_version"], 2);
    assert_eq!(wrapper["questions"].as_array().expect("questions").len(), 1);
    assert_eq!(wrapper["questions"][0]["stem"], "Imported JSON");

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/questions/export",
        Some(json!({
            "format": "xlsx",
            "filter": {"bank_id": bank_id}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(
        body["data"]["mime_type"],
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let xlsx_filename = body["data"]["filename"].as_str().expect("xlsx filename");
    assert!(xlsx_filename.ends_with(".xlsx"));
    let xlsx_base64 = body["data"]["content_base64"]
        .as_str()
        .expect("xlsx base64")
        .to_owned();

    let (status, _headers, body) = send(
        &app,
        Method::POST,
        "/api/v1/questions/import",
        Some(json!({
            "bank_id": second_bank_id,
            "filename": "questions.xlsx",
            "content_base64": xlsx_base64
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["imported"], 1);
    assert_eq!(body["data"]["failed"], 0);

    let (status, _headers, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/questions?bank_id={second_bank_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["total"], 1);
    assert_eq!(body["data"]["items"][0]["stem"], "Imported JSON");
    assert_eq!(body["data"]["items"][0]["bank_id"], second_bank_id);
}

#[tokio::test]
async fn malformed_requests_use_unified_envelopes_and_preserve_404_405() {
    let (_temp, app, _service) = setup().await;

    let (status, headers, body) = send(
        &app,
        Method::GET,
        "/api/v1/question-banks?status=not-a-status",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);

    let (status, headers, body) = send_bytes(
        &app,
        Method::POST,
        "/api/v1/question-banks",
        Some("application/json"),
        b"{",
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);

    let (status, headers, body) = send_bytes(
        &app,
        Method::POST,
        "/api/v1/question-banks",
        Some("application/json"),
        b"{}",
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);

    let (status, headers, body) = send(&app, Method::DELETE, "/api/v1/tags/some-id", None).await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);

    let (status, headers, body) = send(
        &app,
        Method::GET,
        "/api/v1/questions/some-id/versions/not-a-number",
        None,
    )
    .await;
    assert_error_envelope(status, &headers, &body, StatusCode::BAD_REQUEST, 40001);

    let (status, headers, body) = send(&app, Method::PATCH, "/api/v1/question-banks", None).await;
    assert_error_envelope(
        status,
        &headers,
        &body,
        StatusCode::METHOD_NOT_ALLOWED,
        40501,
    );

    let (status, headers, body) = send(&app, Method::GET, "/api/v1/does-not-exist", None).await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);

    let (status, headers, body) =
        send(&app, Method::GET, "/api/v1/questions/missing-id", None).await;
    assert_error_envelope(status, &headers, &body, StatusCode::NOT_FOUND, 40401);
}

#[tokio::test]
async fn import_route_accepts_bodies_above_the_default_json_limit() {
    let (_temp, app, _service) = setup().await;
    let bank_id = create_bank(&app, "Large Body Bank").await;
    let rows = json!([{
        "type": "true_false",
        "stem": "x".repeat(2_500_000),
        "answer_json": true
    }]);
    let content_base64 = STANDARD.encode(serde_json::to_vec(&rows).expect("large json import"));
    let request_body = json!({
        "bank_id": bank_id,
        "filename": "questions.json",
        "content_base64": content_base64
    });
    let bytes = serde_json::to_vec(&request_body).expect("large request body");
    assert!(bytes.len() > 2 * 1024 * 1024);

    let (status, _headers, body) = send_bytes(
        &app,
        Method::POST,
        "/api/v1/questions/import",
        Some("application/json"),
        &bytes,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["data"]["imported"], 0);
    assert_eq!(body["data"]["failed"], 1);
    assert!(!body["data"]["errors"][0]["message"]
        .as_str()
        .expect("row error")
        .is_empty());
}
