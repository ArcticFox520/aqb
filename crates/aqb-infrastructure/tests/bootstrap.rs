use std::sync::Arc;

use aqb_application::repositories::JobRepository;
use aqb_common::HealthStatus;
use aqb_domain::{JobKind, JobStatus, NewJob};
use aqb_infrastructure::bootstrap::build_application;
use aqb_infrastructure::repositories::SqliteJobRepository;
use aqb_infrastructure::{DataPaths, Database};
use serde_json::json;
use tempfile::tempdir;

#[tokio::test]
async fn bootstrap_builds_all_services_and_worker() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let runtime = build_application(paths.clone(), database.clone())
        .await
        .expect("bootstrap");

    assert!(paths.database_path().is_file());
    assert!(paths.master_key_path().is_file());
    assert_eq!(runtime.application.health().await.status, HealthStatus::Ok);
    assert!(runtime.application.content().is_ok());
    assert!(runtime.application.documents().is_ok());
    assert!(runtime.application.ai().is_ok());
    assert!(runtime.application.generations().is_ok());
    assert!(runtime.application.jobs().is_ok());
    assert!(runtime.worker.run_once().await.expect("worker").is_none());

    let jobs = Arc::new(SqliteJobRepository::new(database));
    for kind in [
        JobKind::DocumentParse,
        JobKind::Ocr,
        JobKind::KnowledgeExtraction,
        JobKind::QuestionGeneration,
    ] {
        jobs.enqueue(&NewJob::new(kind, json!({})))
            .await
            .expect("enqueue job");
    }
    for _ in 0..4 {
        let processed = runtime
            .worker
            .run_once()
            .await
            .expect("worker iteration")
            .expect("processed job");
        assert_eq!(processed.status, JobStatus::Failed);
        assert_eq!(processed.error_code.as_deref(), Some("invalid_payload"));
    }
}
