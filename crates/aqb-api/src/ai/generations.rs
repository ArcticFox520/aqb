use aqb_application::generation::{
    CreateGeneration, CreateKnowledgeExtraction, GenerationDetailResponse, GenerationFilter,
    GenerationService,
};
use aqb_application::jobs::{JobError, JobView};
use aqb_domain::content::ReviewAction;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use crate::{
    app_error_response, parse_json, parse_query, respond_result, success_response, ApiState,
    RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route(
            "/api/v1/ai/knowledge-extractions",
            post(create_knowledge_extraction),
        )
        .route(
            "/api/v1/ai/generations",
            get(list_generations).post(create_generation),
        )
        .route("/api/v1/ai/generations/{id}", get(get_generation))
        .route(
            "/api/v1/ai/generations/{id}/confirm",
            post(confirm_generation),
        )
        .route(
            "/api/v1/ai/generations/{id}/reject",
            post(reject_generation),
        )
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a GenerationService, Response> {
    state
        .application()
        .generations()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

#[derive(Debug, Deserialize, Default, utoipa::ToSchema)]
#[serde(default)]
struct GenerationReviewBody {
    question_ids: Option<Vec<String>>,
    all: bool,
    reason: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/knowledge-extractions",
    tag = "ai",
    operation_id = "ai_create_knowledge_extraction",
    request_body = CreateKnowledgeExtraction,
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
async fn create_knowledge_extraction(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateKnowledgeExtraction>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let generations = match service(&state, &request_id) {
        Ok(generations) => generations,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::ACCEPTED,
        generations.create_knowledge_extraction(payload).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/generations",
    tag = "ai",
    operation_id = "ai_create_generation",
    request_body = CreateGeneration,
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
async fn create_generation(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateGeneration>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let generations = match service(&state, &request_id) {
        Ok(generations) => generations,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::ACCEPTED,
        generations.create_generation(payload).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/generations",
    tag = "ai",
    operation_id = "ai_list_generations",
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
async fn list_generations(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<GenerationFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let generations = match service(&state, &request_id) {
        Ok(generations) => generations,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        generations.list_generations(query).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/ai/generations/{id}",
    tag = "ai",
    operation_id = "ai_get_generation",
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
async fn get_generation(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let generations = match service(&state, &request_id) {
        Ok(generations) => generations,
        Err(response) => return response,
    };
    let detail = match generations.get_generation(&id).await {
        Ok(detail) => detail,
        Err(error) => return app_error_response(request_id, error.into()),
    };
    let job = match detail.generation.job_id.as_deref() {
        Some(job_id) => {
            let jobs = match state.application().jobs() {
                Ok(jobs) => jobs,
                Err(error) => return app_error_response(request_id, error),
            };
            match jobs.get(job_id).await {
                Ok(job) => Some(JobView::from(job)),
                Err(JobError::NotFound(_)) => None,
                Err(error) => return app_error_response(request_id, error.into()),
            }
        }
        None => None,
    };
    success_response(
        request_id,
        StatusCode::OK,
        GenerationDetailResponse { detail, job },
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/generations/{id}/confirm",
    tag = "ai",
    operation_id = "ai_confirm_generation",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = GenerationReviewBody,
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
async fn confirm_generation(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<GenerationReviewBody>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let generations = match service(&state, &request_id) {
        Ok(generations) => generations,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        generations
            .review_generation(
                &id,
                ReviewAction::Confirm,
                payload.question_ids,
                payload.all,
                None,
            )
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/ai/generations/{id}/reject",
    tag = "ai",
    operation_id = "ai_reject_generation",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = GenerationReviewBody,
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
async fn reject_generation(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    payload: Result<Json<GenerationReviewBody>, JsonRejection>,
) -> Response {
    let payload = match parse_json(&request_id, payload) {
        Ok(payload) => payload,
        Err(response) => return response,
    };
    let generations = match service(&state, &request_id) {
        Ok(generations) => generations,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        generations
            .review_generation(
                &id,
                ReviewAction::Reject,
                payload.question_ids,
                payload.all,
                payload.reason,
            )
            .await,
    )
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        create_knowledge_extraction,
        list_generations,
        create_generation,
        get_generation,
        confirm_generation,
        reject_generation
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
