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

#[derive(Debug, Default, Deserialize)]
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
    respond_result(
        request_id,
        StatusCode::OK,
        service.restore_prepare(&id).await,
    )
}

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
