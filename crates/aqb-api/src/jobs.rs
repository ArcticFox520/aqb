use aqb_application::content::Page;
use aqb_application::jobs::{JobFilter, JobService};
use aqb_domain::{Job, JobKind, JobLog, JobLogLevel, JobStatus};
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use serde::{Deserialize, Serialize};

use crate::{
    app_error_response, bad_request, parse_query, respond_result, ApiState, PageQuery, RequestId,
};

pub(crate) fn router() -> Router<ApiState> {
    Router::new()
        .route("/api/v1/jobs", get(list_jobs))
        .route("/api/v1/jobs/{id}", get(get_job))
        .route("/api/v1/jobs/{id}/logs", get(list_logs))
        .route("/api/v1/jobs/{id}/cancel", post(cancel_job))
}

fn service<'a>(state: &'a ApiState, request_id: &RequestId) -> Result<&'a JobService, Response> {
    state
        .application()
        .jobs()
        .map_err(|error| app_error_response(request_id.clone(), error))
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct JobView {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub priority: i32,
    pub result: Option<serde_json::Value>,
    pub progress: i32,
    pub attempt: i32,
    pub max_attempts: i32,
    pub retry_of_job_id: Option<String>,
    pub cancel_requested: bool,
    pub timeout_seconds: Option<i32>,
    pub related_entity_type: Option<String>,
    pub related_entity_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

impl From<Job> for JobView {
    fn from(job: Job) -> Self {
        Self {
            id: job.id,
            kind: job.kind.as_str().to_owned(),
            status: job.status.as_str().to_owned(),
            priority: job.priority,
            result: job.result,
            progress: job.progress,
            attempt: job.attempt,
            max_attempts: job.max_attempts,
            retry_of_job_id: job.retry_of_job_id,
            cancel_requested: job.cancel_requested,
            timeout_seconds: job.timeout_seconds,
            related_entity_type: job.related_entity_type,
            related_entity_id: job.related_entity_id,
            error_code: job.error_code,
            error_message: job.error_message,
            created_at: job.created_at,
            updated_at: job.updated_at,
            started_at: job.started_at,
            finished_at: job.finished_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct JobLogView {
    id: String,
    job_id: String,
    level: JobLogLevel,
    message: String,
    details: Option<serde_json::Value>,
    created_at: i64,
}

impl From<JobLog> for JobLogView {
    fn from(log: JobLog) -> Self {
        Self {
            id: log.id,
            job_id: log.job_id,
            level: log.level,
            message: log.message,
            details: log.details,
            created_at: log.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct JobListQuery {
    kind: Option<String>,
    status: Option<String>,
    related_entity_type: Option<String>,
    related_entity_id: Option<String>,
    page: i64,
    page_size: i64,
}

impl Default for JobListQuery {
    fn default() -> Self {
        Self {
            kind: None,
            status: None,
            related_entity_type: None,
            related_entity_id: None,
            page: 1,
            page_size: 20,
        }
    }
}

fn parse_filter(request_id: &RequestId, query: JobListQuery) -> Result<JobFilter, Response> {
    let kind = match query.kind.as_deref() {
        Some(raw) => Some(
            JobKind::parse(raw.trim())
                .ok_or_else(|| bad_request(request_id, format!("无效的任务类型: {raw}")))?,
        ),
        None => None,
    };
    let status = match query.status.as_deref() {
        Some(raw) => Some(
            JobStatus::parse(raw.trim())
                .ok_or_else(|| bad_request(request_id, format!("无效的任务状态: {raw}")))?,
        ),
        None => None,
    };
    Ok(JobFilter {
        kind,
        status,
        related_entity_type: query.related_entity_type,
        related_entity_id: query.related_entity_id,
        page: query.page,
        page_size: query.page_size,
    })
}

async fn list_jobs(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    query: Result<Query<JobListQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let filter = match parse_filter(&request_id, query) {
        Ok(filter) => filter,
        Err(response) => return response,
    };
    let jobs = match service(&state, &request_id) {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let result = jobs.list(filter).await.map(|page| Page {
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
