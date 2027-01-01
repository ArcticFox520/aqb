use aqb_application::content::{ContentError, ContentService};
use aqb_common::{AppError, ErrorCode};
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Path, Query};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

use crate::{app_error_response, error_response, ApiEnvelope, ApiState, RequestId};

mod questions;
mod taxonomy;

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route(
            "/api/v1/question-banks",
            get(taxonomy::list_banks).post(taxonomy::create_bank),
        )
        .route(
            "/api/v1/question-banks/{id}",
            get(taxonomy::get_bank)
                .put(taxonomy::update_bank)
                .delete(taxonomy::delete_bank),
        )
        .route(
            "/api/v1/categories",
            get(taxonomy::list_categories).post(taxonomy::create_category),
        )
        .route(
            "/api/v1/categories/{id}",
            get(taxonomy::get_category)
                .put(taxonomy::update_category)
                .delete(taxonomy::delete_category),
        )
        .route(
            "/api/v1/knowledge-points",
            get(taxonomy::list_knowledge_points).post(taxonomy::create_knowledge_point),
        )
        .route(
            "/api/v1/knowledge-points/{id}",
            get(taxonomy::get_knowledge_point)
                .put(taxonomy::update_knowledge_point)
                .delete(taxonomy::delete_knowledge_point),
        )
        .route(
            "/api/v1/knowledge-points/{source_id}/merge",
            post(taxonomy::merge_knowledge_points),
        )
        .route(
            "/api/v1/tags",
            get(taxonomy::list_tags).post(taxonomy::create_tag),
        )
        .route(
            "/api/v1/tags/{id}",
            get(taxonomy::get_tag)
                .put(taxonomy::update_tag)
                .delete(taxonomy::delete_tag),
        )
        .route(
            "/api/v1/questions",
            get(questions::list_questions).post(questions::create_question),
        )
        .route(
            "/api/v1/questions/import",
            post(questions::import_questions).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/v1/questions/export",
            post(questions::export_questions),
        )
        .route(
            "/api/v1/questions/{id}",
            get(questions::get_question)
                .put(questions::update_question)
                .delete(questions::delete_question),
        )
        .route(
            "/api/v1/questions/{id}/restore",
            post(questions::restore_question),
        )
        .route(
            "/api/v1/questions/{id}/review",
            post(questions::review_question),
        )
        .route(
            "/api/v1/questions/{id}/reviews",
            get(questions::list_review_events),
        )
        .route(
            "/api/v1/questions/{id}/versions",
            get(questions::list_question_versions),
        )
        .route(
            "/api/v1/questions/{id}/versions/{version_no}",
            get(questions::get_question_version),
        )
        .route(
            "/api/v1/questions/{id}/versions/{version_no}/restore",
            post(questions::restore_question_version),
        )
}

fn service<'a>(
    state: &'a ApiState,
    request_id: &RequestId,
) -> Result<&'a ContentService, Response> {
    state
        .application()
        .content()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

fn parse_json<T>(
    request_id: &RequestId,
    payload: Result<Json<T>, JsonRejection>,
) -> Result<T, Response> {
    payload.map(|Json(value)| value).map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            error_response(
                request_id.clone(),
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::FileTooLarge,
                "请求体过大",
            )
        } else {
            bad_request(
                request_id,
                format!("请求体格式无效: {}", rejection.body_text()),
            )
        }
    })
}

fn parse_query<T>(
    request_id: &RequestId,
    query: Result<Query<T>, QueryRejection>,
) -> Result<T, Response> {
    query.map(|Query(value)| value).map_err(|rejection| {
        bad_request(
            request_id,
            format!("查询参数无效: {}", rejection.body_text()),
        )
    })
}

fn parse_path<T>(
    request_id: &RequestId,
    path: Result<Path<T>, PathRejection>,
) -> Result<T, Response> {
    path.map(|Path(value)| value).map_err(|rejection| {
        bad_request(
            request_id,
            format!("路径参数无效: {}", rejection.body_text()),
        )
    })
}

fn bad_request(request_id: &RequestId, message: String) -> Response {
    error_response(
        request_id.clone(),
        StatusCode::BAD_REQUEST,
        ErrorCode::BadRequest,
        &message,
    )
}

fn success_response<T: Serialize>(request_id: RequestId, status: StatusCode, data: T) -> Response {
    (status, Json(ApiEnvelope::success(data, request_id.0))).into_response()
}

fn content_error_response(request_id: RequestId, error: ContentError) -> Response {
    let error: AppError = error.into();
    app_error_response(request_id, error)
}

fn respond<T: Serialize>(
    request_id: RequestId,
    status: StatusCode,
    result: Result<T, ContentError>,
) -> Response {
    match result {
        Ok(data) => success_response(request_id, status, data),
        Err(error) => content_error_response(request_id, error),
    }
}

fn respond_deleted(request_id: RequestId, result: Result<(), ContentError>) -> Response {
    match result {
        Ok(()) => success_response(
            request_id,
            StatusCode::OK,
            serde_json::json!({"deleted": true}),
        ),
        Err(error) => content_error_response(request_id, error),
    }
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    let mut document = taxonomy::openapi();
    document.merge(questions::openapi());
    document
}
