use std::time::Duration;

use aqb_api::router;
use aqb_application::repositories::JobRepository;
use aqb_domain::{JobKind, JobLogLevel, JobStatus, NewJob};
use aqb_infrastructure::bootstrap::build_application;
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::tempdir;
use tower::ServiceExt;

struct SseHarness {
    _temp: tempfile::TempDir,
    _runtime: aqb_infrastructure::bootstrap::AppRuntime,
    app: Router,
    repository: SqliteJobRepository,
}

async fn setup() -> SseHarness {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let runtime = build_application(paths, database.clone())
        .await
        .expect("runtime");
    let app = router(runtime.application.clone());
    SseHarness {
        _temp: temp,
        _runtime: runtime,
        app,
        repository: SqliteJobRepository::new(database),
    }
}

async fn enqueue(harness: &SseHarness, payload: Value) -> String {
    harness
        .repository
        .enqueue(&NewJob::new(JobKind::Backup, payload))
        .await
        .expect("enqueue")
        .id
}

async fn next_frame(body: &mut Body, timeout: Duration) -> Option<String> {
    loop {
        match tokio::time::timeout(timeout, body.frame()).await {
            Ok(Some(Ok(frame))) => {
                if let Ok(data) = frame.into_data() {
                    if !data.is_empty() {
                        return Some(String::from_utf8_lossy(&data).into_owned());
                    }
                }
            }
            _ => return None,
        }
    }
}

async fn read_until_closed(body: &mut Body, timeout: Duration) -> (Vec<String>, bool) {
    let mut frames = Vec::new();
    loop {
        match tokio::time::timeout(timeout, body.frame()).await {
            Ok(Some(Ok(frame))) => {
                if let Ok(data) = frame.into_data() {
                    if !data.is_empty() {
                        frames.push(String::from_utf8_lossy(&data).into_owned());
                    }
                }
            }
            Ok(Some(Err(_))) => return (frames, true),
            Ok(None) => return (frames, true),
            Err(_) => return (frames, false),
        }
    }
}

async fn sse_request(
    app: &Router,
    job_id: &str,
    last_event_id_header: Option<&str>,
    query: &str,
) -> axum::response::Response {
    let uri = if query.is_empty() {
        format!("/api/v1/jobs/{job_id}/events")
    } else {
        format!("/api/v1/jobs/{job_id}/events?{query}")
    };
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    if let Some(value) = last_event_id_header {
        builder = builder.header("Last-Event-ID", value);
    }
    app.clone()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn error_body(response: axum::response::Response) -> Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("error body")
        .to_bytes();
    serde_json::from_slice(&bytes).expect("error json")
}

fn event_names(frames: &[String]) -> Vec<String> {
    frames
        .iter()
        .filter_map(|frame| {
            frame
                .lines()
                .find_map(|line| line.strip_prefix("event: ").map(str::to_owned))
        })
        .collect()
}

fn frame_ids(frames: &[String]) -> Vec<i64> {
    frames
        .iter()
        .filter_map(|frame| {
            frame
                .lines()
                .find_map(|line| line.strip_prefix("id: ").and_then(|id| id.parse().ok()))
        })
        .collect()
}

#[tokio::test]
async fn sse_sends_snapshot_follows_live_events_and_closes_on_terminal() {
    let harness = setup().await;
    let job_id = enqueue(
        &harness,
        json!({"path": "/tmp/secret-file", "api_key": "sk-secret"}),
    )
    .await;
    let response = sse_request(&harness.app, &job_id, None, "").await;
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(
        content_type.starts_with("text/event-stream"),
        "{content_type}"
    );
    let mut body = response.into_body();

    let snapshot = next_frame(&mut body, Duration::from_secs(2))
        .await
        .expect("snapshot frame");
    assert!(snapshot.contains("event: snapshot"), "{snapshot}");
    let snapshot_data: Value = snapshot
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .map(|raw| serde_json::from_str(raw).expect("snapshot json"))
        .expect("snapshot data");
    assert_eq!(snapshot_data["job"]["id"], json!(job_id));
    assert_eq!(snapshot_data["job"]["status"], json!("pending"));
    assert_eq!(snapshot_data["latest_event_id"], json!(1));
    assert_eq!(snapshot_data["logs"], json!([]));

    let claimed = harness
        .repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    assert_eq!(claimed.id, job_id);
    harness
        .repository
        .update_progress(&job_id, "worker-1", claimed.attempt, 50, 1_100)
        .await
        .unwrap();
    harness
        .repository
        .append_log(
            &job_id,
            JobLogLevel::Info,
            "working",
            Some(&json!({"path": "/tmp/secret-file", "api_key": "sk-secret"})),
            1_200,
        )
        .await
        .unwrap();
    harness
        .repository
        .complete(
            &job_id,
            "worker-1",
            claimed.attempt,
            JobStatus::Succeeded,
            Some(&json!({"path": "/tmp/secret-file"})),
            1_300,
        )
        .await
        .unwrap();

    let (frames, closed) = read_until_closed(&mut body, Duration::from_secs(5)).await;
    assert!(
        closed,
        "SSE stream did not close after terminal state: {frames:?}"
    );
    assert_eq!(
        event_names(&frames),
        vec!["started", "progress", "log", "succeeded"]
    );
    let ids = frame_ids(&frames);
    assert_eq!(ids, vec![2, 3, 4, 5]);
    let joined = format!("{snapshot}{}", frames.join(""));
    assert!(!joined.contains("/tmp/secret-file"), "SSE leaked a path");
    assert!(!joined.contains("sk-secret"), "SSE leaked a secret");
    assert!(
        !joined.contains("data/private"),
        "SSE leaked an internal path"
    );
    assert!(!joined.contains("details"), "SSE leaked log details");
}

#[tokio::test]
async fn sse_replays_after_last_event_id_and_validates_requests() {
    let harness = setup().await;
    let job_id = enqueue(&harness, json!({"path": "/tmp/secret-file"})).await;
    let claimed = harness
        .repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    harness
        .repository
        .update_progress(&job_id, "worker-1", claimed.attempt, 60, 1_100)
        .await
        .unwrap();
    harness
        .repository
        .append_log(&job_id, JobLogLevel::Info, "safe note", None, 1_200)
        .await
        .unwrap();
    harness
        .repository
        .complete(
            &job_id,
            "worker-1",
            claimed.attempt,
            JobStatus::Succeeded,
            None,
            1_300,
        )
        .await
        .unwrap();
    let events = harness
        .repository
        .list_job_events(&job_id, 0, 100)
        .await
        .unwrap();
    let started_id = events
        .iter()
        .find(|event| event.event_type == "started")
        .expect("started event")
        .id;
    let log_id = events
        .iter()
        .find(|event| event.event_type == "log")
        .expect("log event")
        .id;
    let succeeded_id = events
        .iter()
        .find(|event| event.event_type == "succeeded")
        .expect("succeeded event")
        .id;

    let response = sse_request(&harness.app, &job_id, Some(&started_id.to_string()), "").await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let (frames, closed) = read_until_closed(&mut body, Duration::from_secs(5)).await;
    assert!(closed, "replay stream did not close: {frames:?}");
    assert_eq!(event_names(&frames), vec!["progress", "log", "succeeded"]);
    assert_eq!(frame_ids(&frames), vec![3, 4, 5]);
    assert!(!frames.join("").contains("event: snapshot"));

    let response = sse_request(
        &harness.app,
        &job_id,
        None,
        &format!("last_event_id={log_id}"),
    )
    .await;
    let mut body = response.into_body();
    let (frames, closed) = read_until_closed(&mut body, Duration::from_secs(5)).await;
    assert!(closed);
    assert_eq!(event_names(&frames), vec!["succeeded"]);
    assert_eq!(frame_ids(&frames), vec![succeeded_id]);

    let response = sse_request(
        &harness.app,
        &job_id,
        Some(&started_id.to_string()),
        "snapshot=true",
    )
    .await;
    let mut body = response.into_body();
    let snapshot = next_frame(&mut body, Duration::from_secs(2))
        .await
        .expect("forced snapshot");
    assert!(snapshot.contains("event: snapshot"), "{snapshot}");
    assert!(snapshot.contains("\"status\":\"succeeded\""));
    let (frames, closed) = read_until_closed(&mut body, Duration::from_secs(5)).await;
    assert!(closed);
    assert!(event_names(&frames).is_empty(), "{frames:?}");

    for query in ["last_event_id=not-a-number", "last_event_id=-1"] {
        let response = sse_request(&harness.app, &job_id, None, query).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        let body = error_body(response).await;
        assert_eq!(body["code"], json!(40001));
    }
    let response = sse_request(&harness.app, &job_id, Some("nope"), "").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = sse_request(&harness.app, "missing-job", None, "").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = error_body(response).await;
    assert_eq!(body["code"], json!(40401));
}

#[tokio::test]
async fn sse_resets_an_impossible_last_event_id_to_a_fresh_snapshot() {
    let harness = setup().await;
    let job_id = enqueue(&harness, json!({"path": "/tmp/secret-file"})).await;
    let claimed = harness
        .repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    harness
        .repository
        .complete(
            &job_id,
            "worker-1",
            claimed.attempt,
            JobStatus::Succeeded,
            None,
            1_300,
        )
        .await
        .unwrap();
    // Simulate a client reconnecting with a cursor from a newer database after
    // restoring an older backup whose job_events ids are smaller.
    let response = sse_request(&harness.app, &job_id, Some("999999"), "").await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let snapshot = next_frame(&mut body, Duration::from_secs(2))
        .await
        .expect("snapshot after impossible cursor");
    assert!(snapshot.contains("event: snapshot"), "{snapshot}");
    assert!(snapshot.contains("\"status\":\"succeeded\""), "{snapshot}");
    let (_, closed) = read_until_closed(&mut body, Duration::from_secs(5)).await;
    assert!(closed, "terminal snapshot stream must close");
}
