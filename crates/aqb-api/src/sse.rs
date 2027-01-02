//! Durable job event Server-Sent Events stream.

use std::convert::Infallible;
use std::time::Duration;

use aqb_application::jobs::{JobError, JobLogView, JobService, JobView};
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::{app_error_response, bad_request, parse_query, ApiState, RequestId};

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
const EVENT_BATCH: i64 = 200;
const SNAPSHOT_LOG_LIMIT: i64 = 100;

#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub(crate) struct EventsQuery {
    last_event_id: Option<String>,
    snapshot: Option<String>,
}

fn parse_event_id(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let id: i64 = trimmed.parse().ok()?;
    (id >= 0).then_some(id)
}

fn encode_event(name: &str, id: Option<i64>, data: &Value) -> Event {
    let name = if !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        name
    } else {
        "message"
    };
    let mut event = Event::default().event(name).data(data.to_string());
    if let Some(id) = id {
        event = event.id(id.to_string());
    }
    event
}

fn encode_job_event(event: aqb_domain::JobEvent) -> Event {
    let name = event.event_type.clone();
    let id = event.id;
    let data = serde_json::to_value(&event).unwrap_or_else(|_| json!({"id": id}));
    encode_event(&name, Some(id), &data)
}

fn error_event(message: &str) -> Event {
    encode_event("error", None, &json!({ "message": message }))
}

async fn recent_logs(
    service: &JobService,
    job_id: &str,
) -> Result<Vec<aqb_domain::JobLog>, JobError> {
    let probe = service.logs(job_id, 1, 1).await?;
    if probe.total == 0 {
        return Ok(Vec::new());
    }
    let last_page = (probe.total + SNAPSHOT_LOG_LIMIT - 1) / SNAPSHOT_LOG_LIMIT;
    let page = service
        .logs(job_id, last_page.max(1), SNAPSHOT_LOG_LIMIT)
        .await?;
    Ok(page.items)
}

async fn build_snapshot(service: &JobService, job_id: &str) -> Result<(Event, i64), JobError> {
    // Capture the event cursor before reading state. Any event committed after
    // this point is replayed even if it is already reflected in the snapshot;
    // this ordering can duplicate an update but can never skip one.
    let latest = service.latest_event_id(job_id).await?.unwrap_or(0);
    let job = service.get(job_id).await?;
    let logs = recent_logs(service, job_id).await?;
    let data = json!({
        "job": JobView::from(job),
        "logs": logs.into_iter().map(JobLogView::from).collect::<Vec<_>>(),
        "latest_event_id": latest,
    });
    Ok((encode_event("snapshot", Some(latest), &data), latest))
}

async fn drain_events(
    service: &JobService,
    job_id: &str,
    cursor: &mut i64,
    sender: &mpsc::Sender<Result<Event, Infallible>>,
) -> Result<(), ()> {
    loop {
        let events = service
            .list_events(job_id, *cursor, EVENT_BATCH)
            .await
            .map_err(|_| ())?;
        if events.is_empty() {
            return Ok(());
        }
        let full = events.len() as i64 == EVENT_BATCH;
        for event in events {
            *cursor = event.id;
            sender
                .send(Ok(encode_job_event(event)))
                .await
                .map_err(|_| ())?;
        }
        if !full {
            return Ok(());
        }
    }
}

async fn run_event_stream(
    service: JobService,
    job_id: String,
    sender: mpsc::Sender<Result<Event, Infallible>>,
    mut cursor: i64,
    snapshot: bool,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    if *shutdown.borrow() {
        return;
    }
    if snapshot {
        match build_snapshot(&service, &job_id).await {
            Ok((event, latest)) => {
                cursor = cursor.max(latest);
                if sender.send(Ok(event)).await.is_err() {
                    return;
                }
            }
            Err(_) => {
                let _ = sender.send(Ok(error_event("任务快照读取失败"))).await;
                return;
            }
        }
    }

    loop {
        if *shutdown.borrow() {
            return;
        }
        if drain_events(&service, &job_id, &mut cursor, &sender)
            .await
            .is_err()
        {
            let _ = sender.send(Ok(error_event("任务事件读取失败"))).await;
            return;
        }

        match service.get(&job_id).await {
            Ok(job) if job.status.is_terminal() => {
                // A terminal transition and its event commit atomically. If the
                // job read observes the terminal state, drain once more so the
                // final event is delivered before the stream closes.
                if drain_events(&service, &job_id, &mut cursor, &sender)
                    .await
                    .is_err()
                {
                    let _ = sender.send(Ok(error_event("任务事件读取失败"))).await;
                }
                return;
            }
            Ok(_) => {}
            Err(_) => {
                let _ = sender.send(Ok(error_event("任务状态读取失败"))).await;
                return;
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(POLL_INTERVAL) => {}
            _ = sender.closed() => return,
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/jobs/{id}/events",
    tag = "jobs",
    operation_id = "jobs_job_events",
    params(
        ("id" = String, Path, description = "路径参数"),
    ),
    responses(
        (status = 200, description = "SSE 任务事件流", body = String, content_type = "text/event-stream"),
        (status = 400, description = "请求参数无效", body = crate::ErrorEnvelope),
        (status = 401, description = "未授权", body = crate::ErrorEnvelope),
        (status = 403, description = "禁止访问", body = crate::ErrorEnvelope),
        (status = 404, description = "资源不存在", body = crate::ErrorEnvelope),
        (status = 409, description = "资源冲突", body = crate::ErrorEnvelope),
        (status = 422, description = "业务校验失败", body = crate::ErrorEnvelope),
        (status = 500, description = "内部错误", body = crate::ErrorEnvelope)
    )
)]
pub(crate) async fn job_events(
    State(state): State<ApiState>,
    Extension(request_id): Extension<RequestId>,
    Path(id): Path<String>,
    headers: HeaderMap,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Response {
    let query = match parse_query(&request_id, query) {
        Ok(query) => query,
        Err(response) => return response,
    };

    let header_last = match headers.get("last-event-id") {
        Some(value) => match value.to_str().ok().and_then(parse_event_id) {
            Some(id) => Some(id),
            None => return bad_request(&request_id, "Last-Event-ID 无效".to_owned()),
        },
        None => None,
    };
    let query_last = match query.last_event_id.as_deref() {
        Some(raw) => match parse_event_id(raw) {
            Some(id) => Some(id),
            None => return bad_request(&request_id, "last_event_id 无效".to_owned()),
        },
        None => None,
    };
    let mut last_event_id = header_last.or(query_last);
    let force_snapshot = query
        .snapshot
        .as_deref()
        .is_some_and(|value| !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no"));

    let jobs = match state.application().jobs() {
        Ok(service) => service.clone(),
        Err(error) => return app_error_response(request_id, error),
    };
    if let Err(error) = jobs.get(&id).await {
        return app_error_response(request_id, error.into());
    }
    // A restored older database can have smaller event ids than a cursor held
    // by a long-lived client. Never replay with an impossible future cursor:
    // fall back to a fresh snapshot so the client receives the current state.
    if let Some(cursor) = last_event_id {
        let latest = match jobs.latest_event_id(&id).await {
            Ok(value) => value.unwrap_or(0),
            Err(error) => return app_error_response(request_id, error.into()),
        };
        if cursor > latest {
            last_event_id = None;
        }
    }

    let snapshot = force_snapshot || last_event_id.is_none();
    let cursor = last_event_id.unwrap_or(0);
    let shutdown = state.shutdown_receiver();
    let (sender, receiver) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(run_event_stream(
        jobs, id, sender, cursor, snapshot, shutdown,
    ));

    event_stream_response(receiver, HEARTBEAT_INTERVAL)
}

fn event_stream_response(
    receiver: mpsc::Receiver<Result<Event, Infallible>>,
    heartbeat_interval: Duration,
) -> Response {
    Sse::new(ReceiverStream::new(receiver))
        .keep_alive(
            KeepAlive::new()
                .interval(heartbeat_interval)
                .text("keep-alive"),
        )
        .into_response()
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(job_events))]
    struct ModuleApi;

    <ModuleApi as utoipa::OpenApi>::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn heartbeat_emits_keep_alive_comment() {
        let (sender, receiver) = mpsc::channel(4);
        let mut body = event_stream_response(receiver, Duration::from_millis(10)).into_body();
        let frame = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("heartbeat timeout")
            .expect("heartbeat frame")
            .expect("heartbeat body");
        let data = frame.into_data().expect("heartbeat data");
        let text = String::from_utf8_lossy(&data);
        assert!(text.contains(": keep-alive"), "{text}");
        drop(sender);
    }
}
