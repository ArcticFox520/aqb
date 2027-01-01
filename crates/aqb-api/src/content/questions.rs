use aqb_application::content::{
    CreateQuestion, ExportQuestions, ImportQuestions, QuestionFilter, ReviewQuestion,
    RevisionRequest, UpdateQuestion,
};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;

use super::{parse_json, parse_path, parse_query, respond, respond_deleted, service};
use crate::{ApiState, RequestId};

#[utoipa::path(
    get,
    path = "/api/v1/questions",
    tag = "content",
    operation_id = "content_list_questions",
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
pub(super) async fn list_questions(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<QuestionFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.list_questions(&query).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/questions",
    tag = "content",
    operation_id = "content_create_question",
    request_body = CreateQuestion,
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
pub(super) async fn create_question(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateQuestion>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::CREATED,
        content.create_question(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/questions/{id}",
    tag = "content",
    operation_id = "content_get_question",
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
pub(super) async fn get_question(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(request_id, StatusCode::OK, content.get_question(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/questions/{id}",
    tag = "content",
    operation_id = "content_update_question",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateQuestion,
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
pub(super) async fn update_question(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateQuestion>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.update_question(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/questions/{id}",
    tag = "content",
    operation_id = "content_delete_question",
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
pub(super) async fn delete_question(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    query: Result<Query<RevisionRequest>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond_deleted(
        request_id,
        content.delete_question(&id, query.expected_revision).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/{id}/restore",
    tag = "content",
    operation_id = "content_restore_question",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = RevisionRequest,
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
pub(super) async fn restore_question(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<RevisionRequest>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content
            .restore_question(&id, payload.expected_revision)
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/{id}/review",
    tag = "content",
    operation_id = "content_review_question",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = ReviewQuestion,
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
pub(super) async fn review_question(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<ReviewQuestion>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.review_question(&id, payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/questions/{id}/reviews",
    tag = "content",
    operation_id = "content_list_review_events",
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
pub(super) async fn list_review_events(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.list_review_events(&id).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/questions/{id}/versions",
    tag = "content",
    operation_id = "content_list_question_versions",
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
pub(super) async fn list_question_versions(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.list_question_versions(&id).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/questions/{id}/versions/{version_no}",
    tag = "content",
    operation_id = "content_get_question_version",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("version_no" = i64, Path, description = "路径参数"),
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
pub(super) async fn get_question_version(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<(String, i64)>, PathRejection>,
) -> Response {
    let (id, version_no) = match parse_path(&request_id, path) {
        Ok(path) => path,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.get_question_version(&id, version_no).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/{id}/versions/{version_no}/restore",
    tag = "content",
    operation_id = "content_restore_question_version",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("version_no" = i64, Path, description = "路径参数"),
    ),
    request_body = RevisionRequest,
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
pub(super) async fn restore_question_version(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    path: Result<Path<(String, i64)>, PathRejection>,
    payload: Result<Json<RevisionRequest>, JsonRejection>,
) -> Response {
    let (id, version_no) = match parse_path(&request_id, path) {
        Ok(path) => path,
        Err(response) => return response,
    };
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content
            .restore_question_version(&id, version_no, payload.expected_revision)
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/import",
    tag = "content",
    operation_id = "content_import_questions",
    request_body = ImportQuestions,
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
pub(super) async fn import_questions(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<ImportQuestions>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.import_questions(payload).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/questions/export",
    tag = "content",
    operation_id = "content_export_questions",
    request_body = ExportQuestions,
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
pub(super) async fn export_questions(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<ExportQuestions>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(
        request_id,
        StatusCode::OK,
        content.export_questions(payload).await,
    )
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        list_questions,
        create_question,
        import_questions,
        export_questions,
        get_question,
        update_question,
        delete_question,
        restore_question,
        review_question,
        list_review_events,
        list_question_versions,
        get_question_version,
        restore_question_version
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
