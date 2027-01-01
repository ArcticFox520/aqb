use std::collections::BTreeMap;

use aqb_application::ai::{
    AiProbeRequest, AiService, AiUsageFilter, CreateModel, CreateProvider, UpdateModel,
    UpdateProvider,
};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use crate::{
    app_error_response, parse_json, parse_query, respond_deleted_result, respond_result, ApiState,
    RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route(
            "/api/v1/ai/providers",
            get(list_providers).post(create_provider),
        )
        .route(
            "/api/v1/ai/providers/{id}",
            get(get_provider)
                .put(update_provider)
                .delete(delete_provider),
        )
        .route("/api/v1/ai/providers/{id}/test", post(test_provider))
        .route("/api/v1/ai/models", get(list_models).post(create_model))
        .route(
            "/api/v1/ai/models/{id}",
            get(get_model).put(update_model).delete(delete_model),
        )
        .route("/api/v1/ai/bindings", get(get_bindings).put(set_bindings))
        .route("/api/v1/ai/usage", get(list_usage))
}

fn service<'a>(state: &'a ApiState, request_id: &RequestId) -> Result<&'a AiService, Response> {
    state
        .application()
        .ai()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

#[derive(Debug, Deserialize, Default, utoipa::ToSchema)]
#[serde(default)]
struct ForceQuery {
    force: bool,
}

#[derive(Debug, Deserialize, Default, utoipa::ToSchema)]
#[serde(default)]
struct ModelListQuery {
    provider_id: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(untagged)]
enum SetBindingsBody {
    Wrapped {
        bindings: BTreeMap<String, Option<String>>,
    },
    Direct(BTreeMap<String, Option<String>>),
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/providers",
    tag = "ai",
    operation_id = "ai_list_providers",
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
async fn list_providers(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, ai.list_providers().await)
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/providers",
    tag = "ai",
    operation_id = "ai_create_provider",
    request_body = CreateProvider,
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
async fn create_provider(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateProvider>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::CREATED,
        ai.create_provider(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/providers/{id}",
    tag = "ai",
    operation_id = "ai_get_provider",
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
async fn get_provider(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, ai.get_provider(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/ai/providers/{id}",
    tag = "ai",
    operation_id = "ai_update_provider",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateProvider,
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
async fn update_provider(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateProvider>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        ai.update_provider(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/ai/providers/{id}",
    tag = "ai",
    operation_id = "ai_delete_provider",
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
async fn delete_provider(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    query: Result<Query<ForceQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_deleted_result(request_id, ai.delete_provider(&id, query.force).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/providers/{id}/test",
    tag = "ai",
    operation_id = "ai_test_provider",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = AiProbeRequest,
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
async fn test_provider(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<AiProbeRequest>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        ai.test_provider(&id, payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/models",
    tag = "ai",
    operation_id = "ai_list_models",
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
async fn list_models(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<ModelListQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        ai.list_models(query.provider_id.as_deref()).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/models",
    tag = "ai",
    operation_id = "ai_create_model",
    request_body = CreateModel,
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
async fn create_model(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateModel>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::CREATED,
        ai.create_model(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/models/{id}",
    tag = "ai",
    operation_id = "ai_get_model",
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
async fn get_model(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, ai.get_model(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/ai/models/{id}",
    tag = "ai",
    operation_id = "ai_update_model",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateModel,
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
async fn update_model(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateModel>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        ai.update_model(&id, payload).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/ai/models/{id}",
    tag = "ai",
    operation_id = "ai_delete_model",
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
async fn delete_model(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    query: Result<Query<ForceQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_deleted_result(request_id, ai.delete_model(&id, query.force).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/bindings",
    tag = "ai",
    operation_id = "ai_get_bindings",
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
async fn get_bindings(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, ai.get_bindings().await)
}

#[utoipa::path(
    put,
    path = "/api/v1/ai/bindings",
    tag = "ai",
    operation_id = "ai_set_bindings",
    request_body = SetBindingsBody,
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
async fn set_bindings(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<SetBindingsBody>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let bindings = match payload {
        SetBindingsBody::Wrapped { bindings } => bindings,
        SetBindingsBody::Direct(bindings) => bindings,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, ai.set_bindings(bindings).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/usage",
    tag = "ai",
    operation_id = "ai_list_usage",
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
async fn list_usage(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<AiUsageFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let ai = match service(&state, &request_id) {
        Ok(ai) => ai,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, ai.usage(query).await)
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        list_providers,
        create_provider,
        get_provider,
        update_provider,
        delete_provider,
        test_provider,
        list_models,
        create_model,
        get_model,
        update_model,
        delete_model,
        get_bindings,
        set_bindings,
        list_usage
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
