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
