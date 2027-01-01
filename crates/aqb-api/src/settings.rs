//! Unified settings HTTP routes (thin adapters over SettingsService).

use aqb_application::learning::UpdateLearningSettingsRequest;
use aqb_application::settings::{BatchUpdateSettingsRequest, UpdateSettingRequest};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;

use crate::{
    app_error_response, parse_json, parse_path, parse_query, respond_result, ApiState, RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route("/api/v1/settings", get(list_settings).put(update_batch))
        .route("/api/v1/settings/audit", get(list_audit))
        .route(
            "/api/v1/settings/learning",
            get(get_learning_settings).put(update_learning_settings),
        )
        .route("/api/v1/settings/{key}", put(update_setting))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AuditQuery {
    key: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a aqb_application::settings::SettingsService, Response> {
    state
        .application()
        .settings()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

async fn list_settings(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.list().await)
}

async fn update_setting(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    payload: Result<Json<UpdateSettingRequest>, JsonRejection>,
) -> Response {
    let key = match parse_path(&request_id, path) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.update_one(&key, request, "http").await,
    )
}

async fn update_batch(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<BatchUpdateSettingsRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.update_batch(request, "http").await,
    )
}

async fn list_audit(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<AuditQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service
            .audit_list(
                query.key.as_deref(),
                query.page.unwrap_or(1),
                query.page_size.unwrap_or(20),
            )
            .await,
    )
}

async fn get_learning_settings(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.learning_settings_view().await,
    )
}

async fn update_learning_settings(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<UpdateLearningSettingsRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    if let Err(error) = service.update_learning_settings(request, "http").await {
        return app_error_response(request_id, error);
    }
    respond_result(
        request_id,
        StatusCode::OK,
        service.learning_settings_view().await,
    )
}
