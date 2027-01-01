use aqb_application::content::{
    CategoryFilter, CreateBank, CreateCategory, CreateKnowledgePoint, CreateTag,
    KnowledgePointFilter, MergeKnowledgePoints, RevisionRequest, UpdateBank, UpdateCategory,
    UpdateKnowledgePoint, UpdateTag,
};
use aqb_domain::content::BankStatus;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde::Deserialize;

use super::{parse_json, parse_query, respond, respond_deleted, service};
use crate::{ApiState, RequestId};

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub(super) struct BankListQuery {
    #[serde(default)]
    status: Option<BankStatus>,
}

#[utoipa::path(
    get,
    path = "/api/v1/question-banks",
    tag = "content",
    operation_id = "content_list_banks",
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
pub(super) async fn list_banks(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<BankListQuery>, QueryRejection>,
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
        content.list_banks(query.status).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/question-banks",
    tag = "content",
    operation_id = "content_create_bank",
    request_body = CreateBank,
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
pub(super) async fn create_bank(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateBank>, JsonRejection>,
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
        content.create_bank(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/question-banks/{id}",
    tag = "content",
    operation_id = "content_get_bank",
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
pub(super) async fn get_bank(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(request_id, StatusCode::OK, content.get_bank(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/question-banks/{id}",
    tag = "content",
    operation_id = "content_update_bank",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateBank,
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
pub(super) async fn update_bank(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateBank>, JsonRejection>,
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
        content.update_bank(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/question-banks/{id}",
    tag = "content",
    operation_id = "content_delete_bank",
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
pub(super) async fn delete_bank(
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
        content.delete_bank(&id, query.expected_revision).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/categories",
    tag = "content",
    operation_id = "content_list_categories",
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
pub(super) async fn list_categories(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<CategoryFilter>, QueryRejection>,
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
        content.list_categories(query).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/categories",
    tag = "content",
    operation_id = "content_create_category",
    request_body = CreateCategory,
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
pub(super) async fn create_category(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateCategory>, JsonRejection>,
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
        content.create_category(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/categories/{id}",
    tag = "content",
    operation_id = "content_get_category",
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
pub(super) async fn get_category(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(request_id, StatusCode::OK, content.get_category(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/categories/{id}",
    tag = "content",
    operation_id = "content_update_category",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateCategory,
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
pub(super) async fn update_category(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateCategory>, JsonRejection>,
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
        content.update_category(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/categories/{id}",
    tag = "content",
    operation_id = "content_delete_category",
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
pub(super) async fn delete_category(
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
        content.delete_category(&id, query.expected_revision).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/knowledge-points",
    tag = "content",
    operation_id = "content_list_knowledge_points",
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
pub(super) async fn list_knowledge_points(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<KnowledgePointFilter>, QueryRejection>,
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
        content.list_knowledge_points(query).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/knowledge-points",
    tag = "content",
    operation_id = "content_create_knowledge_point",
    request_body = CreateKnowledgePoint,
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
pub(super) async fn create_knowledge_point(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateKnowledgePoint>, JsonRejection>,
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
        content.create_knowledge_point(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/knowledge-points/{id}",
    tag = "content",
    operation_id = "content_get_knowledge_point",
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
pub(super) async fn get_knowledge_point(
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
        content.get_knowledge_point(&id).await,
    )
}

#[utoipa::path(
    put,
    path = "/api/v1/knowledge-points/{id}",
    tag = "content",
    operation_id = "content_update_knowledge_point",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateKnowledgePoint,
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
pub(super) async fn update_knowledge_point(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateKnowledgePoint>, JsonRejection>,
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
        content.update_knowledge_point(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/knowledge-points/{id}",
    tag = "content",
    operation_id = "content_delete_knowledge_point",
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
pub(super) async fn delete_knowledge_point(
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
        content
            .delete_knowledge_point(&id, query.expected_revision)
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/knowledge-points/{source_id}/merge",
    tag = "content",
    operation_id = "content_merge_knowledge_points",
    params(
        ("source_id" = String, Path, description = "路径参数"),
    ),
    request_body = MergeKnowledgePoints,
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
pub(super) async fn merge_knowledge_points(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(source_id): Path<String>,
    payload: Result<Json<MergeKnowledgePoints>, JsonRejection>,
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
        content.merge_knowledge_points(&source_id, payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/tags",
    tag = "content",
    operation_id = "content_list_tags",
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
pub(super) async fn list_tags(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(request_id, StatusCode::OK, content.list_tags().await)
}

#[utoipa::path(
    post,
    path = "/api/v1/tags",
    tag = "content",
    operation_id = "content_create_tag",
    request_body = CreateTag,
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
pub(super) async fn create_tag(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateTag>, JsonRejection>,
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
        content.create_tag(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/tags/{id}",
    tag = "content",
    operation_id = "content_get_tag",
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
pub(super) async fn get_tag(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let content = match service(&state, &request_id) {
        Ok(content) => content,
        Err(response) => return response,
    };
    respond(request_id, StatusCode::OK, content.get_tag(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/tags/{id}",
    tag = "content",
    operation_id = "content_update_tag",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateTag,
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
pub(super) async fn update_tag(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateTag>, JsonRejection>,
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
        content.update_tag(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/tags/{id}",
    tag = "content",
    operation_id = "content_delete_tag",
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
pub(super) async fn delete_tag(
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
        content.delete_tag(&id, query.expected_revision).await,
    )
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        list_banks,
        create_bank,
        get_bank,
        update_bank,
        delete_bank,
        list_categories,
        create_category,
        get_category,
        update_category,
        delete_category,
        list_knowledge_points,
        create_knowledge_point,
        get_knowledge_point,
        update_knowledge_point,
        delete_knowledge_point,
        merge_knowledge_points,
        list_tags,
        create_tag,
        get_tag,
        update_tag,
        delete_tag
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
