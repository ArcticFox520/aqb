use std::sync::Arc;

use aqb_api::router;
use aqb_application::Application;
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
    app: Router,
    paths: DataPaths,
    application: Arc<Application>,
}

async fn setup() -> ApiHarness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let runtime = build_application(paths.clone(), database)
        .await
        .expect("runtime");
    let application = runtime.application.clone();
    ApiHarness {
        _temp: temp,
        app: router(runtime.application),
        paths,
        application,
    }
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

#[tokio::test]
async fn backup_api_manages_downloads_restore_and_sanitizes_paths() {
    let harness = setup().await;
    let app = harness.app;
    let root = harness.paths.root().to_string_lossy().to_string();

    let (status, body, raw) = call(
        &app,
        Method::POST,
        "/api/v1/backups",
        Some(json!({"note": "api-test", "include_uploads": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["note"], json!("api-test"));
    assert_eq!(body["data"]["status"], json!("succeeded"));
    assert!(!raw.contains(&root), "response leaked root path");
    assert!(
        !raw.contains("data/backups/"),
        "response leaked relative path"
    );
    let id = body["data"]["id"].as_str().expect("backup id").to_owned();
    assert!(body["data"]["included_areas"]
        .as_array()
        .expect("areas")
        .contains(&json!("pages")));
    assert!(body["data"]["excluded_areas"]
        .as_array()
        .expect("areas")
        .contains(&json!("secrets")));

    let (status, listed, _) = call(&app, Method::GET, "/api/v1/backups", None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["data"]["total"], json!(1));
    assert_eq!(listed["data"]["items"][0]["id"], json!(id));

    let (status, fetched, _) =
        call(&app, Method::GET, &format!("/api/v1/backups/{id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["data"]["id"], json!(id));

    let (status, missing, _) = call(&app, Method::GET, "/api/v1/backups/missing", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["code"], json!(40401));

    let request = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/backups/{id}/download"))
        .body(Body::empty())
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("download");
    assert_eq!(response.status(), StatusCode::OK);
    let disposition = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(disposition.contains("attachment"), "{disposition}");
    assert!(disposition.contains(".zip"), "{disposition}");
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("bytes")
        .to_bytes();
    assert!(bytes.starts_with(b"PK"), "download must be a zip archive");

    let (status, disposable, _) = call(
        &app,
        Method::POST,
        "/api/v1/backups",
        Some(json!({"note": "delete-me"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disposable}");
    let disposable_id = disposable["data"]["id"]
        .as_str()
        .expect("disposable id")
        .to_owned();
    let (status, deleted, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/v1/backups/{disposable_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["data"]["deleted"], json!(true));
    let (status, _, _) = call(
        &app,
        Method::GET,
        &format!("/api/v1/backups/{disposable_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/v1/backups/{disposable_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, initial, _) =
        call(&app, Method::GET, "/api/v1/backups/restore/status", None).await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    assert_eq!(initial["data"]["phase"], json!("none"));

    let (status, prepared, raw) = call(
        &app,
        Method::POST,
        &format!("/api/v1/backups/{id}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prepared}");
    assert_eq!(prepared["data"]["restart_required"], json!(true));
    assert!(prepared["data"]["pre_restore_backup_id"].is_string());
    assert!(!raw.contains(&root), "restore response leaked root path");
    assert!(
        harness.application.shutdown_requested(),
        "restore prepare must request server shutdown"
    );

    let (status, restore_status, _) =
        call(&app, Method::GET, "/api/v1/backups/restore/status", None).await;
    assert_eq!(status, StatusCode::OK, "{restore_status}");
    assert_eq!(restore_status["data"]["phase"], json!("ready"));
    assert_eq!(restore_status["data"]["restart_required"], json!(true));

    // Once restore is prepared the process is in maintenance: other writes
    // (including backup create/delete) are rejected until restart.
    let (status, blocked, _) = call(
        &app,
        Method::POST,
        "/api/v1/backups",
        Some(json!({"note": "too-late"})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{blocked}");
    assert_eq!(blocked["code"], json!(50302));
    let (status, blocked_delete, _) =
        call(&app, Method::DELETE, &format!("/api/v1/backups/{id}"), None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{blocked_delete}");
    assert_eq!(blocked_delete["code"], json!(50302));
    let (status, still_there, _) =
        call(&app, Method::GET, &format!("/api/v1/backups/{id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{still_there}");
}
