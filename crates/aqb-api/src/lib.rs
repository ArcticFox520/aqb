//! HTTP adapter. Phase 1 exposes only health and application information.

use std::sync::Arc;

use aqb_application::Application;
use aqb_common::{AppInfo, ErrorCode, HealthReport};
use axum::extract::{Extension, Request, State};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

const REQUEST_ID_HEADER: &str = "x-request-id";

/// Shared API state. The HTTP adapter never owns business logic.
#[derive(Clone)]
pub struct ApiState {
    application: Arc<Application>,
}

impl ApiState {
    pub fn new(application: Arc<Application>) -> Self {
        Self { application }
    }
}

/// Uniform successful response envelope.
#[derive(Debug, Serialize)]
pub struct ApiEnvelope<T> {
    pub code: i32,
    pub message: String,
    pub data: T,
    pub request_id: String,
}

impl<T> ApiEnvelope<T> {
    fn success(data: T, request_id: String) -> Self {
        Self {
            code: ErrorCode::Success.as_i32(),
            message: "success".to_owned(),
            data,
            request_id,
        }
    }
}

#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    code: i32,
    message: String,
    data: Option<Value>,
    request_id: String,
}

#[derive(Clone, Debug)]
struct RequestId(String);

/// Build the Phase 1 API router.
pub fn router(application: Arc<Application>) -> Router {
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/info", get(info))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(with_request_id))
        .with_state(ApiState::new(application))
}

async fn health(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Json<ApiEnvelope<HealthReport>> {
    Json(ApiEnvelope::success(
        state.application.health().await,
        request_id.0,
    ))
}

async fn info(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Json<ApiEnvelope<AppInfo>> {
    Json(ApiEnvelope::success(state.application.info(), request_id.0))
}

async fn not_found(Extension(request_id): Extension<RequestId>) -> Response {
    error_response(
        request_id,
        StatusCode::NOT_FOUND,
        ErrorCode::NotFound,
        "resource not found",
    )
}

async fn method_not_allowed(Extension(request_id): Extension<RequestId>) -> Response {
    error_response(
        request_id,
        StatusCode::METHOD_NOT_ALLOWED,
        ErrorCode::MethodNotAllowed,
        "method not allowed",
    )
}

fn error_response(
    request_id: RequestId,
    status: StatusCode,
    code: ErrorCode,
    message: &str,
) -> Response {
    (
        status,
        Json(ErrorEnvelope {
            code: code.as_i32(),
            message: message.to_owned(),
            data: None,
            request_id: request_id.0,
        }),
    )
        .into_response()
}

async fn with_request_id(mut request: Request, next: Next) -> Response {
    let request_id = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| Uuid::parse_str(value).ok())
        .map(|value| value.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));

    let mut response = next.run(request).await;
    response.headers_mut().insert(
        HeaderName::from_static(REQUEST_ID_HEADER),
        HeaderValue::from_str(&request_id).expect("UUID is a valid header value"),
    );
    response
}
