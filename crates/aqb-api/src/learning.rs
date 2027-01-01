//! Phase 5 learning HTTP routes (thin adapters over LearningService).

use aqb_application::learning::*;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Extension, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, patch, post, put};
use axum::Json;
use axum::Router;

use crate::{
    app_error_response, bad_request, parse_json, parse_query, respond_deleted_result,
    respond_result, ApiState, RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route("/api/v1/practice/preview", post(preview_practice))
        .route(
            "/api/v1/practice/sessions",
            get(list_sessions).post(create_practice),
        )
        .route("/api/v1/practice/sessions/{id}", get(get_session))
        .route("/api/v1/practice/sessions/{id}/answers", post(save_answer))
        .route(
            "/api/v1/practice/sessions/{id}/submit",
            post(submit_practice),
        )
        .route("/api/v1/practice/sessions/{id}/pause", post(pause_session))
        .route(
            "/api/v1/practice/sessions/{id}/resume",
            post(resume_session),
        )
        .route(
            "/api/v1/practice/sessions/{id}/finish",
            post(finish_session),
        )
        .route(
            "/api/v1/practice/answers/{id}/attachments",
            post(upload_attachments).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/api/v1/practice/answers/{id}/attachments/order",
            put(reorder_attachments),
        )
        .route(
            "/api/v1/practice/answers/{id}/attachments/{attachment_id}",
            put(process_attachment).delete(delete_attachment),
        )
        .route(
            "/api/v1/practice/attachments/{attachment_id}/content",
            get(attachment_content),
        )
        .route(
            "/api/v1/practice/answers/{id}/recognition",
            post(trigger_recognition),
        )
        .route(
            "/api/v1/practice/answers/{id}/recognition/confirm",
            post(confirm_recognition),
        )
        .route(
            "/api/v1/practice/recognition/capabilities",
            get(recognition_capabilities),
        )
        .route("/api/v1/grading", get(list_gradings))
        .route("/api/v1/grading/batch-confirm", post(batch_confirm))
        .route("/api/v1/grading/{id}", get(get_grading))
        .route("/api/v1/grading/{id}/confirm", post(confirm_grading))
        .route("/api/v1/grading/{id}/adjust", post(adjust_grading))
        .route("/api/v1/grading/{id}/reject", post(reject_grading))
        .route("/api/v1/grading/{id}/regrade", post(regrade_grading))
        .route("/api/v1/mistakes", get(list_mistakes))
        .route("/api/v1/mistakes/{id}", patch(update_mistake))
        .route(
            "/api/v1/favorites",
            get(list_favorites).post(create_favorite),
        )
        .route(
            "/api/v1/favorites/{id}",
            patch(update_favorite).delete(delete_favorite),
        )
        .route("/api/v1/reviews", get(list_reviews))
        .route("/api/v1/reviews/summary", get(review_summary))
        .route("/api/v1/reviews/events", get(list_review_events))
        .route("/api/v1/reviews/sessions", post(create_review_session))
        .route("/api/v1/reviews/{id}", get(get_review))
        .route("/api/v1/reviews/{id}/events", get(review_events))
        .route("/api/v1/reviews/{id}/pause", post(pause_review))
        .route("/api/v1/reviews/{id}/resume", post(resume_review))
        .route("/api/v1/reviews/{id}/master", post(master_review))
        .route("/api/v1/reviews/{id}/reopen", post(reopen_review))
        .route("/api/v1/exams", get(list_exams).post(create_exam))
        .route("/api/v1/exams/attempts", get(list_exam_attempts))
        .route("/api/v1/exams/attempts/{id}", get(get_exam_attempt))
        .route(
            "/api/v1/exams/attempts/{id}/submit",
            post(submit_exam_attempt),
        )
        .route(
            "/api/v1/exams/{id}",
            get(get_exam).put(update_exam).delete(archive_exam),
        )
        .route("/api/v1/exams/{id}/restore", post(restore_exam))
        .route("/api/v1/exams/{id}/publish", post(publish_exam))
        .route("/api/v1/exams/{id}/attempts", post(start_exam_attempt))
        .route("/api/v1/statistics/overview", get(stats_overview))
        .route("/api/v1/statistics/trends", get(stats_trends))
        .route(
            "/api/v1/statistics/knowledge-points",
            get(stats_knowledge_points),
        )
        .route("/api/v1/statistics/mistakes", get(stats_mistakes))
        .route("/api/v1/statistics/rebuild", post(stats_rebuild))
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a LearningService, Response> {
    state
        .application()
        .learning()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

fn idempotency_key(
    request_id: &RequestId,
    headers: &HeaderMap,
) -> Result<Option<String>, Response> {
    match headers.get("idempotency-key") {
        None => Ok(None),
        Some(value) => value
            .to_str()
            .map(|value| Some(value.to_owned()))
            .map_err(|_| bad_request(request_id, "Idempotency-Key 无效".to_owned())),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/preview",
    tag = "learning",
    operation_id = "learning_preview_practice",
    request_body = PracticeSelectionRequest,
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
async fn preview_practice(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<PracticeSelectionRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.preview_practice(request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions",
    tag = "learning",
    operation_id = "learning_create_practice",
    params(
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = CreatePracticeRequest,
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
async fn create_practice(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<CreatePracticeRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.create_practice(request, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/sessions",
    tag = "learning",
    operation_id = "learning_list_sessions",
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
async fn list_sessions(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<PracticeSessionFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.list_practice_sessions(query).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/sessions/{id}",
    tag = "learning",
    operation_id = "learning_get_session",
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
async fn get_session(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.get_practice_session(&id).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/answers",
    tag = "learning",
    operation_id = "learning_save_answer",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = SaveAnswerRequest,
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
async fn save_answer(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<SaveAnswerRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.save_answer(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/submit",
    tag = "learning",
    operation_id = "learning_submit_practice",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = SubmitPracticeRequest,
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
async fn submit_practice(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<SubmitPracticeRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.submit_practice(&id, request, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/pause",
    tag = "learning",
    operation_id = "learning_pause_session",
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
async fn pause_session(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.pause_session(&id).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/resume",
    tag = "learning",
    operation_id = "learning_resume_session",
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
async fn resume_session(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.resume_session(&id).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/sessions/{id}/finish",
    tag = "learning",
    operation_id = "learning_finish_session",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = FinishPracticeRequest,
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
async fn finish_session(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<FinishPracticeRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.finish_session(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/answers/{id}/attachments",
    tag = "learning",
    operation_id = "learning_upload_attachments",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UploadAttachmentsRequest,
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
async fn upload_attachments(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<UploadAttachmentsRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.upload_attachments(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    put,
    path = "/api/v1/practice/answers/{id}/attachments/order",
    tag = "learning",
    operation_id = "learning_reorder_attachments",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = ReorderAttachmentsRequest,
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
async fn reorder_attachments(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<ReorderAttachmentsRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.reorder_attachments(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    put,
    path = "/api/v1/practice/answers/{id}/attachments/{attachment_id}",
    tag = "learning",
    operation_id = "learning_process_attachment",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("attachment_id" = String, Path, description = "路径参数"),
    ),
    request_body = ProcessAttachmentRequest,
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
async fn process_attachment(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path((id, attachment_id)): axum::extract::Path<(String, String)>,
    payload: Result<Json<ProcessAttachmentRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service
        .process_attachment(&id, &attachment_id, request)
        .await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    delete,
    path = "/api/v1/practice/answers/{id}/attachments/{attachment_id}",
    tag = "learning",
    operation_id = "learning_delete_attachment",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("attachment_id" = String, Path, description = "路径参数"),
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
async fn delete_attachment(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path((id, attachment_id)): axum::extract::Path<(String, String)>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.delete_attachment(&id, &attachment_id).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[derive(Default, serde::Deserialize, utoipa::ToSchema)]
#[serde(default)]
struct VariantQuery {
    variant: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/attachments/{attachment_id}/content",
    tag = "learning",
    operation_id = "learning_attachment_content",
    params(
        ("attachment_id" = String, Path, description = "路径参数"),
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
async fn attachment_content(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(attachment_id): axum::extract::Path<String>,
    query: Result<Query<VariantQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service
        .get_attachment_content(&attachment_id, query.variant.as_deref())
        .await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/answers/{id}/recognition",
    tag = "learning",
    operation_id = "learning_trigger_recognition",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = TriggerRecognitionRequest,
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
async fn trigger_recognition(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<TriggerRecognitionRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.trigger_recognition(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/practice/answers/{id}/recognition/confirm",
    tag = "learning",
    operation_id = "learning_confirm_recognition",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = ConfirmRecognitionRequest,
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
async fn confirm_recognition(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<ConfirmRecognitionRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.confirm_recognition(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/practice/recognition/capabilities",
    tag = "learning",
    operation_id = "learning_recognition_capabilities",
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
async fn recognition_capabilities(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.recognition_capabilities().await;
    respond_result(request_id, StatusCode::OK, Ok::<_, LearningError>(result))
}

#[utoipa::path(
    get,
    path = "/api/v1/grading",
    tag = "learning",
    operation_id = "learning_list_gradings",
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
async fn list_gradings(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<GradingFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.list_gradings(query).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/grading/{id}",
    tag = "learning",
    operation_id = "learning_get_grading",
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
async fn get_grading(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.get_grading(&id).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/grading/{id}/confirm",
    tag = "learning",
    operation_id = "learning_confirm_grading",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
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
async fn confirm_grading(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.confirm_grading(&id, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/grading/{id}/adjust",
    tag = "learning",
    operation_id = "learning_adjust_grading",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = AdjustGradingRequest,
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
async fn adjust_grading(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<AdjustGradingRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.adjust_grading(&id, request, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/grading/{id}/reject",
    tag = "learning",
    operation_id = "learning_reject_grading",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = RejectGradingRequest,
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
async fn reject_grading(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<RejectGradingRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.reject_grading(&id, request, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/grading/{id}/regrade",
    tag = "learning",
    operation_id = "learning_regrade_grading",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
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
async fn regrade_grading(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.regrade_grading(&id, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/grading/batch-confirm",
    tag = "learning",
    operation_id = "learning_batch_confirm",
    request_body = BatchConfirmRequest,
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
async fn batch_confirm(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<BatchConfirmRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.batch_confirm_gradings(request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/mistakes",
    tag = "learning",
    operation_id = "learning_list_mistakes",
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
async fn list_mistakes(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<MistakeFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.list_mistakes(query).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    patch,
    path = "/api/v1/mistakes/{id}",
    tag = "learning",
    operation_id = "learning_update_mistake",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateMistakeRequest,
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
async fn update_mistake(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<UpdateMistakeRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.update_mistake(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/favorites",
    tag = "learning",
    operation_id = "learning_list_favorites",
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
async fn list_favorites(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<FavoriteFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.list_favorites(query).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/favorites",
    tag = "learning",
    operation_id = "learning_create_favorite",
    request_body = CreateFavoriteRequest,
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
async fn create_favorite(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    payload: Result<Json<CreateFavoriteRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.create_favorite(request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    patch,
    path = "/api/v1/favorites/{id}",
    tag = "learning",
    operation_id = "learning_update_favorite",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateFavoriteRequest,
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
async fn update_favorite(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<UpdateFavoriteRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.update_favorite(&id, request).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    delete,
    path = "/api/v1/favorites/{id}",
    tag = "learning",
    operation_id = "learning_delete_favorite",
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
async fn delete_favorite(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_deleted_result(request_id, service.delete_favorite(&id).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/reviews",
    tag = "learning",
    operation_id = "learning_list_reviews",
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
async fn list_reviews(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<ReviewFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.list_reviews(query).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/reviews/summary",
    tag = "learning",
    operation_id = "learning_review_summary",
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
async fn review_summary(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.review_summary().await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/reviews/{id}",
    tag = "learning",
    operation_id = "learning_get_review",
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
async fn get_review(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.get_review(&id).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/reviews/{id}/events",
    tag = "learning",
    operation_id = "learning_review_events",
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
async fn review_events(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service
        .list_review_events(ReviewEventFilter {
            schedules: vec![id],
            ..ReviewEventFilter::default()
        })
        .await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    get,
    path = "/api/v1/reviews/events",
    tag = "learning",
    operation_id = "learning_list_review_events",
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
async fn list_review_events(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<ReviewEventFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.list_review_events(query).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/reviews/sessions",
    tag = "learning",
    operation_id = "learning_create_review_session",
    params(
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = CreateReviewSessionRequest,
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
async fn create_review_session(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<CreateReviewSessionRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    let result = service.create_review_session(request, key.as_deref()).await;
    respond_result(request_id, StatusCode::OK, result)
}

#[utoipa::path(
    post,
    path = "/api/v1/reviews/{id}/pause",
    tag = "learning",
    operation_id = "learning_pause_review",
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
async fn pause_review(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.pause_review(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/reviews/{id}/resume",
    tag = "learning",
    operation_id = "learning_resume_review",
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
async fn resume_review(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.resume_review(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/reviews/{id}/master",
    tag = "learning",
    operation_id = "learning_master_review",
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
async fn master_review(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.master_review(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/reviews/{id}/reopen",
    tag = "learning",
    operation_id = "learning_reopen_review",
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
async fn reopen_review(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.reopen_review(&id).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/exams",
    tag = "learning",
    operation_id = "learning_list_exams",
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
async fn list_exams(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<ExamFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.list_exams(query).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/exams",
    tag = "learning",
    operation_id = "learning_create_exam",
    params(
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = CreateExamRequest,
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
async fn create_exam(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<CreateExamRequest>, JsonRejection>,
) -> Response {
    let request = match parse_json(&request_id, payload) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.create_exam(request, key.as_deref()).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/exams/{id}",
    tag = "learning",
    operation_id = "learning_get_exam",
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
async fn get_exam(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.get_exam(&id).await)
}

#[utoipa::path(
    put,
    path = "/api/v1/exams/{id}",
    tag = "learning",
    operation_id = "learning_update_exam",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    request_body = UpdateExamRequest,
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
async fn update_exam(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Result<Json<UpdateExamRequest>, JsonRejection>,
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
        service.update_exam(&id, request).await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/exams/{id}",
    tag = "learning",
    operation_id = "learning_archive_exam",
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
async fn archive_exam(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.archive_exam(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/exams/{id}/restore",
    tag = "learning",
    operation_id = "learning_restore_exam",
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
async fn restore_exam(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.restore_exam(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/exams/{id}/publish",
    tag = "learning",
    operation_id = "learning_publish_exam",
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
async fn publish_exam(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.publish_exam(&id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/exams/{id}/attempts",
    tag = "learning",
    operation_id = "learning_start_exam_attempt",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
    ),
    request_body = StartExamRequest,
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
async fn start_exam_attempt(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    payload: Option<Json<StartExamRequest>>,
) -> Response {
    let request = payload.map(|Json(value)| value).unwrap_or_default();
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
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
            .start_exam_attempt(&id, request, key.as_deref())
            .await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/exams/attempts",
    tag = "learning",
    operation_id = "learning_list_exam_attempts",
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
async fn list_exam_attempts(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<ExamAttemptFilter>, QueryRejection>,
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
        service.list_exam_attempts(query).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/exams/attempts/{id}",
    tag = "learning",
    operation_id = "learning_get_exam_attempt",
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
async fn get_exam_attempt(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.get_exam_attempt(&id).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/exams/attempts/{id}/submit",
    tag = "learning",
    operation_id = "learning_submit_exam_attempt",
    params(
        ("id" = String, Path, description = "路径参数"),
        ("Idempotency-Key" = Option<String>, Header, description = "客户端幂等键"),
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
async fn submit_exam_attempt(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let key = match idempotency_key(&request_id, &headers) {
        Ok(key) => key,
        Err(response) => return response,
    };
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(
        request_id,
        StatusCode::OK,
        service.submit_exam_attempt(&id, key.as_deref()).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/statistics/overview",
    tag = "learning",
    operation_id = "learning_stats_overview",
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
async fn stats_overview(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<StatsQuery>, QueryRejection>,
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
        service.stats_overview(query).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/statistics/trends",
    tag = "learning",
    operation_id = "learning_stats_trends",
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
async fn stats_trends(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<StatsTrendsQuery>, QueryRejection>,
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
        service.stats_trends(query).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/statistics/knowledge-points",
    tag = "learning",
    operation_id = "learning_stats_knowledge_points",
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
async fn stats_knowledge_points(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<StatsQuery>, QueryRejection>,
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
        service.stats_knowledge_points(query).await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/statistics/mistakes",
    tag = "learning",
    operation_id = "learning_stats_mistakes",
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
async fn stats_mistakes(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<StatsQuery>, QueryRejection>,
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
        service.stats_mistakes(query).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/statistics/rebuild",
    tag = "learning",
    operation_id = "learning_stats_rebuild",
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
async fn stats_rebuild(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
) -> Response {
    let service = match service(&state, &request_id) {
        Ok(service) => service,
        Err(response) => return response,
    };
    respond_result(request_id, StatusCode::OK, service.stats_rebuild().await)
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(
        preview_practice,
        list_sessions,
        create_practice,
        get_session,
        save_answer,
        submit_practice,
        pause_session,
        resume_session,
        finish_session,
        upload_attachments,
        reorder_attachments,
        process_attachment,
        delete_attachment,
        attachment_content,
        trigger_recognition,
        confirm_recognition,
        recognition_capabilities,
        list_gradings,
        batch_confirm,
        get_grading,
        confirm_grading,
        adjust_grading,
        reject_grading,
        regrade_grading,
        list_mistakes,
        update_mistake,
        list_favorites,
        create_favorite,
        update_favorite,
        delete_favorite,
        list_reviews,
        review_summary,
        list_review_events,
        create_review_session,
        get_review,
        review_events,
        pause_review,
        resume_review,
        master_review,
        reopen_review,
        list_exams,
        create_exam,
        list_exam_attempts,
        get_exam_attempt,
        submit_exam_attempt,
        get_exam,
        update_exam,
        archive_exam,
        restore_exam,
        publish_exam,
        start_exam_attempt,
        stats_overview,
        stats_trends,
        stats_knowledge_points,
        stats_mistakes,
        stats_rebuild
    ))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}
