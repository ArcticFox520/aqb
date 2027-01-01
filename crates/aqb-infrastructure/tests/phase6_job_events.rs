use aqb_application::jobs::JobFailureOutcome;
use aqb_application::repositories::JobRepository;
use aqb_domain::{JobEvent, JobKind, JobLogLevel, JobStatus, NewJob};
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database};
use serde_json::json;
use tempfile::tempdir;

async fn repository() -> (tempfile::TempDir, SqliteJobRepository) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    (temp, SqliteJobRepository::new(database))
}

fn types(events: &[JobEvent]) -> Vec<&str> {
    events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect()
}

fn assert_event_payloads_safe(events: &[JobEvent]) {
    for event in events {
        let raw = serde_json::to_string(&event.payload).expect("payload json");
        assert!(
            !raw.contains("/tmp/secret-file")
                && !raw.contains("sk-secret")
                && !raw.contains("data/private"),
            "unsafe event payload: {raw}"
        );
    }
}

#[tokio::test]
async fn lifecycle_events_are_ordered_and_payloads_are_safe() {
    let (_temp, repository) = repository().await;
    let job = repository
        .enqueue(&NewJob::new(
            JobKind::Backup,
            json!({
                "path": "/tmp/secret-file",
                "api_key": "sk-secret",
            }),
        ))
        .await
        .expect("enqueue");
    assert_eq!(
        types(&repository.list_job_events(&job.id, 0, 100).await.unwrap()),
        vec!["created"]
    );

    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .expect("claim")
        .expect("claimed job");
    assert_eq!(claimed.id, job.id);
    assert!(!repository
        .update_progress(&job.id, "wrong-worker", claimed.attempt, 40, 1_100)
        .await
        .unwrap());
    let events = repository.list_job_events(&job.id, 0, 100).await.unwrap();
    assert_eq!(types(&events), vec!["created", "started"]);
    assert!(repository
        .update_progress(&job.id, "worker-1", claimed.attempt, 40, 1_200)
        .await
        .unwrap());
    repository
        .append_log(
            &job.id,
            JobLogLevel::Info,
            "progress noted",
            Some(&json!({
                "path": "/tmp/secret-file",
                "token": "sk-secret",
            })),
            1_300,
        )
        .await
        .expect("append log");
    assert!(!repository
        .complete(
            &job.id,
            "wrong-worker",
            claimed.attempt,
            JobStatus::Succeeded,
            Some(&json!({"path": "/tmp/secret-file"})),
            1_400,
        )
        .await
        .unwrap());
    assert!(repository
        .complete(
            &job.id,
            "worker-1",
            claimed.attempt,
            JobStatus::Succeeded,
            Some(&json!({"path": "/tmp/secret-file", "api_key": "sk-secret"})),
            1_500,
        )
        .await
        .unwrap());

    let events = repository.list_job_events(&job.id, 0, 100).await.unwrap();
    assert_eq!(
        types(&events),
        vec!["created", "started", "progress", "log", "succeeded"]
    );
    assert!(events.windows(2).all(|pair| pair[0].id < pair[1].id));
    assert_eq!(events[2].payload["progress"], json!(40));
    assert_eq!(events[3].payload["message"], json!("progress noted"));
    assert_eq!(events[4].payload["status"], json!("succeeded"));
    assert_eq!(events[4].payload["progress"], json!(100));
    assert!(events[0].created_at > 0);
    assert_event_payloads_safe(&events);

    let after_first = repository
        .list_job_events(&job.id, events[0].id, 2)
        .await
        .unwrap();
    assert_eq!(types(&after_first), vec!["started", "progress"]);
    assert_eq!(
        repository.latest_job_event_id(&job.id).await.unwrap(),
        Some(events.last().expect("last event").id)
    );
    assert!(repository
        .list_job_events("missing-job", 0, 100)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        repository.latest_job_event_id("missing-job").await.unwrap(),
        None
    );
}

#[tokio::test]
async fn retry_failure_and_cancel_append_events_atomically() {
    let (_temp, repository) = repository().await;

    let retry_job = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim retry job");
    let outcome = repository
        .retry_or_fail(
            &retry_job.id,
            "worker-1",
            1,
            true,
            "temporary",
            "boom /tmp/secret-file sk-secret",
            1_100,
        )
        .await
        .unwrap();
    assert_eq!(outcome, Some(JobFailureOutcome::Retried));
    let events = repository
        .list_job_events(&retry_job.id, 0, 100)
        .await
        .unwrap();
    assert_eq!(types(&events), vec!["created", "started", "retried"]);
    assert_eq!(events[2].payload["attempt"], json!(2));
    assert_eq!(events[2].payload["error_code"], json!("temporary"));
    assert_event_payloads_safe(&events);

    repository
        .claim_next("worker-2", 20_000, 2_000)
        .await
        .unwrap()
        .expect("claim retried job");
    repository
        .retry_or_fail(
            &retry_job.id,
            "worker-2",
            2,
            false,
            "permanent",
            "failed",
            2_100,
        )
        .await
        .unwrap();
    let events = repository
        .list_job_events(&retry_job.id, 0, 100)
        .await
        .unwrap();
    assert_eq!(
        types(&events),
        vec!["created", "started", "retried", "started", "failed"]
    );
    assert_eq!(events.len(), 5);

    let pending = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let cancelled = repository
        .cancel(&pending.id, 3_000)
        .await
        .unwrap()
        .expect("cancel pending");
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    let events = repository
        .list_job_events(&pending.id, 0, 100)
        .await
        .unwrap();
    assert_eq!(types(&events), vec!["created", "cancelled"]);

    let running = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let claimed = repository
        .claim_next("worker-3", 30_000, 4_000)
        .await
        .unwrap()
        .expect("claim cancel job");
    let requested = repository
        .cancel(&running.id, 4_100)
        .await
        .unwrap()
        .expect("request cancel");
    assert_eq!(requested.status, JobStatus::Running);
    assert!(requested.cancel_requested);
    let events = repository
        .list_job_events(&running.id, 0, 100)
        .await
        .unwrap();
    assert_eq!(types(&events), vec!["created", "started", "progress"]);
    assert_eq!(events[2].payload["cancel_requested"], json!(true));
    // Repeated cancel requests do not emit duplicate non-terminal events.
    repository.cancel(&running.id, 4_200).await.unwrap();
    assert_eq!(
        repository
            .list_job_events(&running.id, 0, 100)
            .await
            .unwrap()
            .len(),
        3
    );
    assert!(repository
        .finish_cancelled(&running.id, "worker-3", claimed.attempt, 4_300)
        .await
        .unwrap());
    let events = repository
        .list_job_events(&running.id, 0, 100)
        .await
        .unwrap();
    assert_eq!(
        types(&events),
        vec!["created", "started", "progress", "cancelled"]
    );
}

#[tokio::test]
async fn reclaim_appends_terminal_and_retry_events() {
    let (_temp, repository) = repository().await;
    let mut retry = NewJob::new(JobKind::Backup, json!({}));
    retry.max_attempts = 2;
    let first = repository.enqueue(&retry).await.unwrap();
    repository
        .claim_next("worker-1", 1_000, 100)
        .await
        .unwrap()
        .expect("claim first");
    let reclaimed = repository.reclaim_expired(2_000).await.unwrap();
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].status, JobStatus::Pending);
    let events = repository.list_job_events(&first.id, 0, 100).await.unwrap();
    assert_eq!(types(&events), vec!["created", "started", "reclaimed"]);
    assert_eq!(events[2].payload["attempt"], json!(2));

    repository
        .claim_next("worker-2", 3_000, 2_500)
        .await
        .unwrap()
        .expect("claim retry");
    let exhausted = repository.reclaim_expired(3_100).await.unwrap();
    assert_eq!(exhausted[0].status, JobStatus::Failed);
    let events = repository.list_job_events(&first.id, 0, 100).await.unwrap();
    assert_eq!(
        types(&events),
        vec!["created", "started", "reclaimed", "started", "failed"]
    );
    assert_eq!(events[4].payload["error_code"], json!("lease_expired"));

    let mut single = NewJob::new(JobKind::Backup, json!({}));
    single.max_attempts = 1;
    let cancelled_job = repository.enqueue(&single).await.unwrap();
    let claimed = repository
        .claim_next("worker-3", 4_000, 3_500)
        .await
        .unwrap()
        .expect("claim single");
    repository.cancel(&claimed.id, 3_600).await.unwrap();
    let cancelled = repository.reclaim_expired(4_100).await.unwrap();
    assert_eq!(cancelled[0].status, JobStatus::Cancelled);
    let events = repository
        .list_job_events(&cancelled_job.id, 0, 100)
        .await
        .unwrap();
    assert_eq!(
        types(&events),
        vec!["created", "started", "progress", "cancelled"]
    );
}
