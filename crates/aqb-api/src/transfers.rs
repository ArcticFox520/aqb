//! Async question import/export HTTP routes and export file downloads.

use aqb_application::content::{ExportQuestions, ImportQuestions, Page};
use aqb_application::jobs::JobView;
use aqb_application::transfers::{ExportFileFilter, ExportFileView, TransferApplication};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::{
    app_error_response, parse_json, parse_path, parse_query, respond_deleted_result,
    respond_result, ApiState, RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route(
            "/api/v1/questions/import-jobs",
            post(create_import_job).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/v1/questions/export-jobs", post(create_export_job))
        .route("/api/v1/exports", get(list_exports))
        .route(
            "/api/v1/exports/{id}",
            get(get_export).delete(delete_export),
        )
        .route("/api/v1/exports/{id}/download", get(download_export))
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a dyn TransferApplication, Response> {
    state
        .application()
        .transfers()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/import-jobs",
    tag = "content",
    operation_id = "content_create_import_job",
    request_body = ImportQuestions,
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<JobView>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn create_import_job(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<ImportQuestions>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(request) => request,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.create_import_job(request).await.map(JobView::from);
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/export-jobs",
    tag = "content",
    operation_id = "content_create_export_job",
    request_body = ExportQuestions,
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<JobView>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn create_export_job(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<ExportQuestions>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(request) => request,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.create_export_job(request).await.map(JobView::from);
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/exports",
    tag = "content",
    operation_id = "content_list_exports",
    params(
        ("include_deleted" = Option<bool>, Query, description = "是否包含已删除导出"),
        ("page" = Option<i64>, Query, description = "页码"),
        ("page_size" = Option<i64>, Query, description = "每页条数")
    ),
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<Page<ExportFileView>>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn list_exports(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<ExportFileFilter>, QueryRejection>,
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
        service.list_exports(query).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/exports/{id}",
    tag = "content",
    operation_id = "content_get_export",
    params(("id" = String, Path, description = "导出文件 ID")),
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<ExportFileView>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn get_export(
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
    match service.get_export(&id).await {
        Ok(Some(view)) => respond_result(
            request_id,
            StatusCode::OK,
            Ok::<_, aqb_common::AppError>(view),
        ),
        Ok(None) => app_error_response(
            request_id,
            aqb_common::AppError::new(aqb_common::ErrorCode::NotFound, "导出文件不存在"),
        ),
        Err(error) => app_error_response(request_id, error),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/exports/{id}",
    tag = "content",
    operation_id = "content_delete_export",
    params(("id" = String, Path, description = "导出文件 ID")),
    responses(
        (status = 200, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn delete_export(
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
    match service.delete_export(&id).await {
        Ok(true) => respond_deleted_result(request_id, Ok::<_, aqb_common::AppError>(())),
        Ok(false) => app_error_response(
            request_id,
            aqb_common::AppError::new(aqb_common::ErrorCode::NotFound, "导出文件不存在"),
        ),
        Err(error) => app_error_response(request_id, error),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/exports/{id}/download",
    tag = "content",
    operation_id = "content_download_export",
    params(("id" = String, Path, description = "导出文件 ID")),
    responses(
        (status = 200, description = "导出文件", body = String, content_type = "application/octet-stream"),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn download_export(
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
    let download = match service.download_export(&id).await {
        Ok(download) => download,
        Err(error) => return app_error_response(request_id, error),
    };
    let filename: String = download
        .filename
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .collect();
    let filename = if filename.is_empty() {
        "export.bin".to_owned()
    } else {
        filename
    };
    let disposition = match HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        Ok(value) => value,
        Err(_) => {
            return app_error_response(
                request_id,
                aqb_common::AppError::new(aqb_common::ErrorCode::Internal, "导出文件名无效"),
            )
        }
    };
    let content_type = HeaderValue::from_str(&download.mime_type)
        .unwrap_or(HeaderValue::from_static("application/octet-stream"));
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, content_type),
            (CONTENT_DISPOSITION, disposition),
        ],
        download.bytes,
    )
        .into_response()
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        create_import_job,
        create_export_job,
        list_exports,
        get_export,
        delete_export,
        download_export
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
