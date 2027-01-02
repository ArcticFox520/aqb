//! Backup management and restore HTTP routes.

use aqb_application::backup::{BackupFilter, CreateBackupRequest};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use crate::{
    app_error_response, parse_json, parse_path, parse_query, respond_result, ApiState, RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route("/api/v1/backups", get(list_backups).post(create_backup))
        .route("/api/v1/backups/restore/status", get(get_restore_status))
        .route(
            "/api/v1/backups/{id}",
            get(get_backup).delete(delete_backup),
        )
        .route("/api/v1/backups/{id}/download", get(download_backup))
        .route("/api/v1/backups/{id}/restore", post(restore_backup))
}

#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(default)]
struct BackupQuery {
    backup_type: Option<String>,
    status: Option<String>,
    include_deleted: Option<bool>,
    page: Option<i64>,
    page_size: Option<i64>,
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a dyn aqb_application::backup::BackupApplication, Response> {
    state
        .application()
        .backups()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

#[utoipa::path(
    get,
    path = "/api/v1/backups",
    tag = "backups",
    operation_id = "backups_list_backups",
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
async fn list_backups(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<BackupQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let filter = BackupFilter {
        backup_type: query.backup_type,
        status: query.status,
        include_deleted: query.include_deleted.unwrap_or(false),
        page: query.page.unwrap_or(1),
        page_size: query.page_size.unwrap_or(20),
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.list_backups(filter).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/backups",
    tag = "backups",
    operation_id = "backups_create_backup",
    request_body = CreateBackupRequest,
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
async fn create_backup(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateBackupRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(request) => request,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.create_backup(request).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/backups/{id}",
    tag = "backups",
    operation_id = "backups_get_backup",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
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
async fn get_backup(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let id = match parse_path(&request_id, path) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    match service.get_backup(&id).await {
        Ok(Some(view)) => respond_result(
            request_id,
            StatusCode::OK,
            Ok::<_, aqb_common::AppError>(view),
        ),
        Ok(None) => app_error_response(
            request_id,
            aqb_common::AppError::new(aqb_common::ErrorCode::NotFound, "备份不存在"),
        ),
        Err(error) => app_error_response(request_id, error),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/backups/{id}",
    tag = "backups",
    operation_id = "backups_delete_backup",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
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
async fn delete_backup(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let id = match parse_path(&request_id, path) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    match service.delete_backup(&id).await {
        Ok(true) => respond_result(
            request_id,
            StatusCode::OK,
            Ok::<_, aqb_common::AppError>(serde_json::json!({"deleted": true})),
        ),
        Ok(false) => app_error_response(
            request_id,
            aqb_common::AppError::new(aqb_common::ErrorCode::NotFound, "备份不存在"),
        ),
        Err(error) => app_error_response(request_id, error),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/restore",
    tag = "backups",
    operation_id = "backups_restore_backup",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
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
async fn restore_backup(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let id = match parse_path(&request_id, path) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.restore_prepare(&id).await;
    if result.is_ok() {
        state.application().request_shutdown();
    }
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/backups/restore/status",
    tag = "backups",
    operation_id = "backups_get_restore_status",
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
async fn get_restore_status(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.restore_status().await)
}

#[utoipa::path(
    get,
    path = "/api/v1/backups/{id}/download",
    tag = "backups",
    operation_id = "backups_download_backup",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    responses(
        (status = 200, description = "备份 ZIP 文件", body = String, content_type = "application/zip"),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn download_backup(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let id = match parse_path(&request_id, path) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let archive = match service.download_backup(&id).await {
        Ok(archive) => archive,
        Err(error) => return app_error_response(request_id, error),
    };
    let filename: String = archive
        .filename
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .collect();
    let filename = if filename.is_empty() {
        "backup.zip".to_owned()
    } else {
        filename
    };
    let disposition = match HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        Ok(value) => value,
        Err(_) => {
            return app_error_response(
                request_id,
                aqb_common::AppError::new(aqb_common::ErrorCode::Internal, "备份文件名无效"),
            )
        }
    };
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/zip")),
            (CONTENT_DISPOSITION, disposition),
        ],
        archive.bytes,
    )
        .into_response()
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        list_backups,
        create_backup,
        get_restore_status,
        get_backup,
        delete_backup,
        download_backup,
        restore_backup
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
