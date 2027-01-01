use std::sync::Arc;

use aqb_application::jobs::{JobError, JobFilter, JobService};
use aqb_application::repositories::JobRepository;
use aqb_common::ErrorCode;
use aqb_domain::{JobKind, JobStatus, NewJob};
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database};
use serde_json::json;
use tempfile::tempdir;

async fn database() -> (tempfile::TempDir, Database) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("directories");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    (temp, database)
}

#[tokio::test]
async fn job_service_maps_missing_and_cancels() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);
    let service = JobService::new(Arc::new(repository.clone()));

    assert!(matches!(
        service.get("missing").await,
        Err(JobError::NotFound(_))
    ));
    assert!(matches!(
        service.logs("missing", 1, 20).await,
        Err(JobError::NotFound(_))
    ));
    assert!(matches!(
        service.cancel("missing").await,
        Err(JobError::NotFound(_))
    ));

    let pending = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let cancelled = service.cancel(&pending.id).await.unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);

    let running = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    assert_eq!(claimed.id, running.id);
    let requested = service.cancel(&claimed.id).await.unwrap();
    assert_eq!(requested.status, JobStatus::Running);
    assert!(requested.cancel_requested);

    let mapped: aqb_common::AppError = JobError::NotFound("x".to_owned()).into();
    assert_eq!(mapped.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn job_service_lists_with_page_clamping() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);
    for _ in 0..3 {
        repository
            .enqueue(&NewJob::new(JobKind::Backup, json!({})))
            .await
            .unwrap();
    }
    let service = JobService::new(Arc::new(repository));
    let page = service
        .list(JobFilter {
            page: 0,
            page_size: 1000,
            ..JobFilter::default()
        })
        .await
        .unwrap();
    assert_eq!(page.page, 1);
    assert_eq!(page.page_size, 200);
    assert_eq!(page.total, 3);
    assert_eq!(page.items.len(), 3);

    let second = service
        .list(JobFilter {
            page: 2,
            page_size: 1,
            ..JobFilter::default()
        })
        .await
        .unwrap();
    assert_eq!(second.page, 2);
    assert_eq!(second.page_size, 1);
    assert_eq!(second.total, 3);
    assert_eq!(second.items.len(), 1);
}
