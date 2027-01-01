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

#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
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

#[utoipa::path(
    get,
    path = "/api/v1/settings",
    tag = "settings",
    operation_id = "settings_list_settings",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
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

#[utoipa::path(
    put,
    path = "/api/v1/settings/{key}",
    tag = "settings",
    operation_id = "settings_update_setting",
    params(
        ("key" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateSettingRequest,
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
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

#[utoipa::path(
    put,
    path = "/api/v1/settings",
    tag = "settings",
    operation_id = "settings_update_batch",
    request_body = BatchUpdateSettingsRequest,
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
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

#[utoipa::path(
    get,
    path = "/api/v1/settings/audit",
    tag = "settings",
    operation_id = "settings_list_audit",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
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

#[utoipa::path(
    get,
    path = "/api/v1/settings/learning",
    tag = "settings",
    operation_id = "settings_get_learning_settings",
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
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

#[utoipa::path(
    put,
    path = "/api/v1/settings/learning",
    tag = "settings",
    operation_id = "settings_update_learning_settings",
    request_body = UpdateLearningSettingsRequest,
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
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

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        list_settings,
        update_batch,
        list_audit,
        get_learning_settings,
        update_learning_settings,
        update_setting
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
