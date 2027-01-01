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

#[derive(Debug, Deserialize)]
pub(super) struct BankListQuery {
    #[serde(default)]
    status: Option<BankStatus>,
}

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
