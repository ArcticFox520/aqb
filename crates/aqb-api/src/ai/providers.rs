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

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct ForceQuery {
    force: bool,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct ModelListQuery {
    provider_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SetBindingsBody {
    Wrapped {
        bindings: BTreeMap<String, Option<String>>,
    },
    Direct(BTreeMap<String, Option<String>>),
}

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
