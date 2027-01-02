use aqb_api::router;
use aqb_application::content::{CreateBank, CreateQuestion};
use aqb_application::jobs::JobView;
use aqb_domain::content::{Difficulty, QuestionOption, QuestionType};
use aqb_domain::JobStatus;
use aqb_infrastructure::bootstrap::{bootstrap_runtime, AppRuntime};
use aqb_infrastructure::DataPaths;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::tempdir;
use tower::ServiceExt;

struct TransferHarness {
    _temp: tempfile::TempDir,
    runtime: AppRuntime,
    app: Router,
    paths: DataPaths,
}

async fn setup() -> TransferHarness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let runtime = bootstrap_runtime(paths.clone())
        .await
        .expect("bootstrap runtime");
    let app = router(runtime.application.clone());
    TransferHarness {
        _temp: temp,
        runtime,
        app,
        paths,
    }
}

async fn create_bank(harness: &TransferHarness, name: &str) -> String {
    harness
        .runtime
        .application
        .content()
        .expect("content")
        .create_bank(CreateBank {
            name: name.to_owned(),
            description: None,
            sort_order: 0,
        })
        .await
        .expect("bank")
        .id
}

async fn create_question(harness: &TransferHarness, bank_id: &str, stem: &str) {
    harness
        .runtime
        .application
        .content()
        .expect("content")
        .create_question(CreateQuestion {
            bank_id: bank_id.to_owned(),
            category_id: None,
            question_type: QuestionType::SingleChoice,
            stem: stem.to_owned(),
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
            source_document_id: None,
            source_page_numbers: Vec::new(),
            source_excerpt: None,
        })
        .await
        .expect("question");
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value, String) {
    let mut builder = Request::builder().method(method).uri(uri);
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
    (status, value, String::from_utf8_lossy(&bytes).to_string())
}

fn base64_json(value: &Value) -> String {
    STANDARD.encode(serde_json::to_vec(value).expect("json"))
}

#[tokio::test]
async fn async_transfer_api_runs_jobs_lists_downloads_and_deletes_exports() {
    let harness = setup().await;
    let app = harness.app.clone();
    let bank_id = create_bank(&harness, "Transfer Bank").await;
    let rows = json!([
        {
            "type": "single_choice",
            "stem": "API Async Import",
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
    let (status, body, raw) = call(
        &app,
        Method::POST,
        "/api/v1/questions/import-jobs",
        Some(json!({
            "bank_id": bank_id,
            "filename": "questions.json",
            "content_base64": base64_json(&rows)
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["kind"], "question_import");
    assert_eq!(body["data"]["status"], "pending");
    let job_id = body["data"]["id"].as_str().expect("job id").to_owned();
    assert!(!raw.contains("relative_path"));
    assert!(!raw.contains("data/imports"));
    let job: JobView = serde_json::from_value(body["data"].clone()).expect("job view");
    assert_eq!(job.status, "pending");

    let finished = harness
        .runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("finished import");
    assert_eq!(finished.id, job_id);
    assert_eq!(finished.status, JobStatus::Partial);

    let (status, job_body, job_raw) =
        call(&app, Method::GET, &format!("/api/v1/jobs/{job_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{job_body}");
    assert_eq!(job_body["data"]["status"], "partial");
    assert_eq!(job_body["data"]["result"]["imported"], 1);
    assert_eq!(job_body["data"]["result"]["failed"], 1);
    assert!(!job_raw.contains("data/imports"));
    assert!(!job_raw.contains(&harness.paths.root().to_string_lossy().to_string()));
    let (status, logs, _) = call(
        &app,
        Method::GET,
        &format!("/api/v1/jobs/{job_id}/logs?page=1&page_size=100"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let logs_raw = logs.to_string();
    assert!(!logs_raw.contains("data/imports"));

    create_question(&harness, &bank_id, "API Export Question").await;
    let (status, body, _) = call(
        &app,
        Method::POST,
        "/api/v1/questions/export-jobs",
        Some(json!({
            "format": "json",
            "filter": {"bank_id": bank_id}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["kind"], "question_export");
    let export_job_id = body["data"]["id"]
        .as_str()
        .expect("export job id")
        .to_owned();
    let finished = harness
        .runtime
        .worker
        .run_once()
        .await
        .expect("worker")
        .expect("finished export");
    assert_eq!(finished.id, export_job_id);
    assert_eq!(finished.status, JobStatus::Succeeded);
    let result = finished.result.expect("export result");
    let export_id = result["export_id"].as_str().expect("export id").to_owned();
    let filename = result["filename"].as_str().expect("filename").to_owned();
    let sha256 = result["sha256"].as_str().expect("sha").to_owned();
    assert_eq!(sha256.len(), 64);
    assert!(!result.to_string().contains("data/exports"));

    let (status, list, list_raw) = call(&app, Method::GET, "/api/v1/exports", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["data"]["total"], 1);
    assert_eq!(list["data"]["items"][0]["id"], export_id);
    assert_eq!(list["data"]["items"][0]["filename"], filename);
    assert_eq!(list["data"]["items"][0]["sha256"], sha256);
    assert!(!list_raw.contains("relative_path"));
    assert!(!list_raw.contains("data/exports"));
    assert!(!list_raw.contains(&harness.paths.root().to_string_lossy().to_string()));

    let (status, item, _) = call(
        &app,
        Method::GET,
        &format!("/api/v1/exports/{export_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["data"]["id"], export_id);

    let request = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/exports/{export_id}/download"))
        .body(Body::empty())
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("download");
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(
        content_type.starts_with("application/json"),
        "{content_type}"
    );
    let disposition = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(disposition.contains("attachment"), "{disposition}");
    assert!(disposition.contains(&filename), "{disposition}");
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("download bytes")
        .to_bytes();
    assert_eq!(bytes.len() as i64, item["data"]["size_bytes"]);
    let wrapper: Value = serde_json::from_slice(&bytes).expect("export json");
    assert_eq!(wrapper["format"], "aqb-questions");
    assert_eq!(wrapper["questions"][0]["stem"], "API Export Question");

    let (status, deleted, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/v1/exports/{export_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["data"]["deleted"], true);
    assert!(!harness.paths.exports_dir().join(&filename).exists());
    let (status, missing, _) = call(
        &app,
        Method::GET,
        &format!("/api/v1/exports/{export_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["code"], 40401);
    let (status, missing, _) = call(
        &app,
        Method::GET,
        &format!("/api/v1/exports/{export_id}/download"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    let (status, list, _) = call(&app, Method::GET, "/api/v1/exports", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["data"]["total"], 0);
}

#[tokio::test]
async fn async_transfer_api_validates_requests_before_creating_jobs() {
    let harness = setup().await;
    let app = harness.app.clone();
    let bank_id = create_bank(&harness, "Validation Bank").await;

    let (status, body, _) = call(
        &app,
        Method::POST,
        "/api/v1/questions/import-jobs",
        Some(json!({
            "bank_id": bank_id,
            "filename": "questions.json",
            "content_base64": "not base64!"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], 42200);

    let (status, body, _) = call(
        &app,
        Method::POST,
        "/api/v1/questions/import-jobs",
        Some(json!({
            "bank_id": bank_id,
            "filename": "questions.txt",
            "content_base64": STANDARD.encode(b"[]")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], 42200);

    let (status, body, _) = call(
        &app,
        Method::POST,
        "/api/v1/questions/import-jobs",
        Some(json!({
            "bank_id": "missing-bank",
            "filename": "questions.json",
            "content_base64": STANDARD.encode(b"[]")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], 40401);

    let (status, body, _) = call(
        &app,
        Method::POST,
        "/api/v1/questions/export-jobs",
        Some(json!({
            "format": "csv",
            "filter": {}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], 40001);

    let (status, body, _) = call(&app, Method::GET, "/api/v1/exports/missing", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], 40401);
}
