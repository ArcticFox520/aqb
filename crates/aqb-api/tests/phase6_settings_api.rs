use aqb_api::router;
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
}

async fn setup() -> ApiHarness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let runtime = build_application(paths, database).await.expect("runtime");
    ApiHarness {
        _temp: temp,
        app: router(runtime.application),
    }
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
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
    (status, value)
}

fn entry<'a>(view: &'a Value, key: &str) -> &'a Value {
    view["data"]["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["key"] == json!(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

#[tokio::test]
async fn settings_api_validates_versions_and_audits_compat_learning_route() {
    let harness = setup().await;
    let app = harness.app;

    let (status, body) = call(&app, Method::GET, "/api/v1/settings", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["entries"].as_array().expect("entries").len(),
        10
    );
    assert_eq!(
        body["data"]["read_only"]["schema_version"],
        json!(20270101000007_i64)
    );
    assert_eq!(
        entry(&body, "stats.subjective_correct_ratio")["version"],
        json!(1)
    );
    assert_eq!(entry(&body, "backup.retention_count")["version"], json!(0));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/unknown.key",
        Some(json!({"value": true, "expected_version": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], json!(42200));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/sm2.ease_default",
        Some(json!({"value": 2.7, "expected_version": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/stats.subjective_correct_ratio",
        Some(json!({"value": 0.0, "expected_version": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/stats.subjective_correct_ratio",
        Some(json!({"value": 1.0, "expected_version": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["version"], json!(2));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/stats.subjective_correct_ratio",
        Some(json!({"value": 0.5, "expected_version": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], json!(40901));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/stats.timezone",
        Some(json!({"value": "UTC", "expected_version": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["version"], json!(2));
    let (status, learning) = call(&app, Method::GET, "/api/v1/settings/learning", None).await;
    assert_eq!(status, StatusCode::OK, "{learning}");
    assert_eq!(learning["data"]["stats_state"]["timezone"], json!("UTC"));
    assert_eq!(
        learning["data"]["stats_state"]["subjective_correct_ratio"],
        json!(1.0)
    );

    let (status, audit) = call(
        &app,
        Method::GET,
        "/api/v1/settings/audit?key=stats.timezone",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    assert_eq!(audit["data"]["total"], json!(1));
    assert_eq!(audit["data"]["items"][0]["actor"], json!("http"));
    assert_eq!(
        audit["data"]["items"][0]["old_value"],
        json!("Asia/Shanghai")
    );
    assert_eq!(audit["data"]["items"][0]["new_value"], json!("UTC"));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings",
        Some(json!({"changes": [
            {"key": "generation.default_count", "value": 7, "expected_version": 0},
            {"key": "backup.retention_count", "value": 5, "expected_version": 99}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, view) = call(&app, Method::GET, "/api/v1/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        entry(&view, "generation.default_count")["version"],
        json!(0)
    );
    assert_eq!(entry(&view, "generation.default_count")["value"], json!(10));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings",
        Some(json!({"changes": [
            {"key": "generation.default_count", "value": 7, "expected_version": 0},
            {"key": "backup.retention_count", "value": 5, "expected_version": 0}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(entry(&body, "generation.default_count")["value"], json!(7));
    assert_eq!(entry(&body, "backup.retention_count")["value"], json!(5));

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/v1/settings/learning",
        Some(json!({
            "review_include_exams": true,
            "exam_auto_submit_on_timeout": true,
            "stats_timezone": "Asia/Shanghai",
            "stats_subjective_correct_ratio": 0.5
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["settings"]["review_include_exams"],
        json!(true)
    );
    assert_eq!(
        body["data"]["settings"]["stats_subjective_correct_ratio"],
        json!(0.5)
    );
    let (status, audit) = call(
        &app,
        Method::GET,
        "/api/v1/settings/audit?key=stats.timezone",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    assert_eq!(audit["data"]["total"], json!(2));
    let (status, audit) = call(&app, Method::GET, "/api/v1/settings/audit", None).await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    assert!(audit["data"]["total"].as_i64().expect("total") >= 8);
}
