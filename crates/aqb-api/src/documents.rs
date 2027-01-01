use aqb_application::document::{
    CreateDocument, DocumentFilter, DocumentOcrRequest, DocumentParseRequest, DocumentService,
};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::{
    app_error_response, parse_json, parse_path, parse_query, respond_deleted_result,
    respond_result, success_response, ApiState, PageQuery, RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route(
            "/api/v1/documents",
            get(list_documents)
                .post(create_document)
                .layer(DefaultBodyLimit::max(200 * 1024 * 1024)),
        )
        .route("/api/v1/documents/capabilities", get(capabilities))
        .route(
            "/api/v1/documents/{id}",
            get(get_document).delete(delete_document),
        )
        .route("/api/v1/documents/{id}/parse", post(trigger_parse))
        .route("/api/v1/documents/{id}/ocr", post(trigger_ocr))
        .route("/api/v1/documents/{id}/pages", get(list_pages))
        .route("/api/v1/documents/{id}/pages/{page_no}", get(get_page))
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a DocumentService, Response> {
    state
        .application()
        .documents()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

#[utoipa::path(
    get,
    path = "/api/v1/documents",
    tag = "documents",
    operation_id = "documents_list_documents",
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
async fn list_documents(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<DocumentFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        documents.list_documents(query).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/documents",
    tag = "documents",
    operation_id = "documents_create_document",
    request_body = CreateDocument,
    responses(
        (status = 201, description = "成功", body = crate::ApiEnvelope<serde_json::Value>),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
async fn create_document(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateDocument>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::CREATED,
        documents.create_document(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/documents/{id}",
    tag = "documents",
    operation_id = "documents_get_document",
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
async fn get_document(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        documents.get_document(&id).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/documents/{id}",
    tag = "documents",
    operation_id = "documents_delete_document",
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
async fn delete_document(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_deleted_result(request_id, documents.delete_document(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/documents/{id}/parse",
    tag = "documents",
    operation_id = "documents_trigger_parse",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = DocumentParseRequest,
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
async fn trigger_parse(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<DocumentParseRequest>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::ACCEPTED,
        documents.trigger_parse(&id, payload).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/documents/{id}/ocr",
    tag = "documents",
    operation_id = "documents_trigger_ocr",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = DocumentOcrRequest,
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
async fn trigger_ocr(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<DocumentOcrRequest>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::ACCEPTED,
        documents.trigger_ocr(&id, payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/documents/{id}/pages",
    tag = "documents",
    operation_id = "documents_list_pages",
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
async fn list_pages(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        documents.list_pages(&id, query.page, query.page_size).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/documents/{id}/pages/{page_no}",
    tag = "documents",
    operation_id = "documents_get_page",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("page_no" = i64, Path, description = "路径参数"),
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
async fn get_page(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<(String, i64)>, PathRejection>,
) -> Response {
    let (id, page_no) = match parse_path(&request_id, path) {
        Ok(path) => path,
        Err(response) => return response,
    };
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        documents.get_page(&id, page_no).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/documents/capabilities",
    tag = "documents",
    operation_id = "documents_capabilities",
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
async fn capabilities(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let documents = match service(&state, &request_id) {
        Ok(documents) => documents,
        Err(response) => return response,
    };
    success_response(request_id, StatusCode::OK, documents.capabilities().await)
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        list_documents,
        create_document,
        capabilities,
        get_document,
        delete_document,
        trigger_parse,
        trigger_ocr,
        list_pages,
        get_page
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
