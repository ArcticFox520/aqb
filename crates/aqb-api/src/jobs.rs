use aqb_application::content::Page;
use aqb_application::jobs::{JobFilter, JobLogView, JobService, JobView};
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;

use crate::sse::job_events;
use crate::{app_error_response, parse_query, respond_result, ApiState, PageQuery, RequestId};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route("/api/v1/jobs", get(list_jobs))
        .route("/api/v1/jobs/{id}", get(get_job))
        .route("/api/v1/jobs/{id}/logs", get(list_logs))
        .route("/api/v1/jobs/{id}/events", get(job_events))
        .route("/api/v1/jobs/{id}/cancel", post(cancel_job))
}

fn service<'a>(state: &'a ApiState, request_id: &RequestId) -> Result<&'a JobService, Response> {
    state
        .application()
        .jobs()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

async fn list_jobs(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<JobFilter>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let jobs = match service(&state, &request_id) {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let result = jobs.list(query).await.map(|page| Page {
        items: page.items.into_iter().map(JobView::from).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    });
    respond_result(request_id, StatusCode::OK, result)
}

async fn get_job(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let jobs = match service(&state, &request_id) {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let result = jobs.get(&id).await.map(JobView::from);
    respond_result(request_id, StatusCode::OK, result)
}

async fn list_logs(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let jobs = match service(&state, &request_id) {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let result = jobs
        .logs(&id, query.page, query.page_size)
        .await
        .map(|page| Page {
            items: page.items.into_iter().map(JobLogView::from).collect(),
            total: page.total,
            page: page.page,
            page_size: page.page_size,
        });
    respond_result(request_id, StatusCode::OK, result)
}

async fn cancel_job(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> Response {
    let jobs = match service(&state, &request_id) {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let result = jobs.cancel(&id).await.map(JobView::from);
    respond_result(request_id, StatusCode::OK, result)
}
