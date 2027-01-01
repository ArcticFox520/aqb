use std::sync::Arc;

use aqb_api::router;
use aqb_application::{Application, StorageHealth};
use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use uuid::Uuid;

struct FailingStorage;

#[async_trait]
impl StorageHealth for FailingStorage {
    async fn check(&self) -> Result<(), String> {
        Err("database offline".to_owned())
    }
}

fn test_router() -> Router {
    router(Arc::new(Application::new()))
}

async fn send(app: Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let response = app.oneshot(request).await.expect("router must respond");
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("response body must be readable")
        .to_bytes();
    let json = serde_json::from_slice(&body).expect("response must be JSON");
    (status, headers, json)
}

async fn get(path: &str) -> (StatusCode, HeaderMap, Value) {
    send(
        test_router(),
        Request::builder()
            .uri(path)
            .body(Body::empty())
            .expect("request must build"),
    )
    .await
}

#[tokio::test]
async fn health_returns_the_success_envelope_and_a_generated_request_id() {
    let (status, headers, body) = get("/api/v1/health").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["code"], 0);
    assert_eq!(body["message"], "success");
    assert_eq!(body["data"]["status"], "ok");
    assert_eq!(body["data"]["version"], env!("CARGO_PKG_VERSION"));

    let response_id = headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .expect("response must carry x-request-id");
    assert_eq!(body["request_id"], response_id);
    Uuid::parse_str(response_id).expect("request id must be a UUID");
}

#[tokio::test]
async fn info_returns_application_identity() {
    let (status, _headers, body) = get("/api/v1/info").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["code"], 0);
    assert_eq!(body["data"]["name"], "AQB Next");
    assert_eq!(body["data"]["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn unknown_route_uses_the_unified_not_found_envelope() {
    let (status, headers, body) = get("/api/v1/does-not-exist").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], 40401);
    assert_eq!(body["message"], "resource not found");
    assert!(body["data"].is_null());
    assert_eq!(
        body["request_id"],
        headers["x-request-id"]
            .to_str()
            .expect("header must be text")
    );
}

#[tokio::test]
async fn wrong_method_uses_the_unified_method_not_allowed_envelope() {
    let (status, headers, body) = send(
        test_router(),
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/health")
            .body(Body::empty())
            .expect("request must build"),
    )
    .await;

    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(body["code"], 40501);
    assert_eq!(body["message"], "method not allowed");
    assert!(body["data"].is_null());
    assert_eq!(
        body["request_id"],
        headers["x-request-id"]
            .to_str()
            .expect("header must be text")
    );
}

#[tokio::test]
async fn valid_incoming_request_id_is_reused_in_header_and_body() {
    let request_id = "8c3f8f1e-7c26-4dbf-a2f1-35e4cf3f5e9b";
    let (status, headers, body) = send(
        test_router(),
        Request::builder()
            .uri("/api/v1/health")
            .header(header::HeaderName::from_static("x-request-id"), request_id)
            .body(Body::empty())
            .expect("request must build"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["x-request-id"], request_id);
    assert_eq!(body["request_id"], request_id);
}

#[tokio::test]
async fn health_reports_degraded_when_storage_check_fails() {
    let (status, _headers, body) = send(
        router(Arc::new(Application::with_storage(Arc::new(
            FailingStorage,
        )))),
        Request::builder()
            .uri("/api/v1/health")
            .body(Body::empty())
            .expect("request must build"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["code"], 0);
    assert_eq!(body["data"]["status"], "degraded");
}
