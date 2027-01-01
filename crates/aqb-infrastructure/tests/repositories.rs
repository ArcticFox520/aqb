use std::sync::Arc;

use aqb_application::jobs::{JobFailureOutcome, JobFilter};
use aqb_application::repositories::{BackupRepository, JobRepository, SettingsRepository};
use aqb_domain::{
    BackupStatus, BackupType, JobKind, JobLogLevel, JobStatus, NewBackupRecord, NewJob,
};
use aqb_infrastructure::repositories::{
    SqliteBackupRepository, SqliteJobRepository, SqliteSettingsRepository,
};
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
async fn settings_crud_updates_version_and_survives_reopen() {
    let (temp, database) = database().await;
    let repository = SqliteSettingsRepository::new(database.clone());

    assert!(repository.get("app.theme_default").await.unwrap().is_none());

    let created = repository
        .upsert("app.theme_default", &json!("dark"), "app", Some("theme"))
        .await
        .unwrap();
    assert_eq!(created.value, json!("dark"));
    assert_eq!(created.version, 1);

    let updated = repository
        .upsert("app.theme_default", &json!("light"), "app", None)
        .await
        .unwrap();
    assert_eq!(updated.value, json!("light"));
    assert_eq!(updated.version, 2);
    // Phase 5 seeds four learning settings; the explicit test setting is the fifth.
    assert_eq!(repository.list().await.unwrap().len(), 5);

    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let reopened = Database::connect(&paths.database_path())
        .await
        .expect("reopen");
    let reopened_repository = SqliteSettingsRepository::new(reopened);
    let persisted = reopened_repository
        .get("app.theme_default")
        .await
        .unwrap()
        .expect("setting");
    assert_eq!(persisted.value, json!("light"));
    assert_eq!(persisted.version, 2);

    assert!(reopened_repository
        .delete("app.theme_default")
        .await
        .unwrap());
    assert!(reopened_repository
        .get("app.theme_default")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn jobs_enqueue_claim_complete_fail_and_cancel() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);

    let low = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({"name": "low"})))
        .await
        .unwrap();
    let mut high_spec = NewJob::new(JobKind::Backup, json!({"name": "high"}));
    high_spec.priority = 10;
    let high = repository.enqueue(&high_spec).await.unwrap();
    assert_eq!(low.status, JobStatus::Pending);

    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("first job");
    assert_eq!(claimed.id, high.id);
    assert_eq!(claimed.status, JobStatus::Running);
    assert_eq!(claimed.worker_id.as_deref(), Some("worker-1"));
    assert_eq!(claimed.lease_expires_at, Some(10_000));

    assert!(repository
        .complete(
            &claimed.id,
            "worker-1",
            claimed.attempt,
            JobStatus::Succeeded,
            Some(&json!({"ok": true})),
            2_000,
        )
        .await
        .unwrap());
    let completed = repository.get(&claimed.id).await.unwrap().unwrap();
    assert_eq!(completed.status, JobStatus::Succeeded);
    assert_eq!(completed.result, Some(json!({"ok": true})));
    assert_eq!(completed.finished_at, Some(2_000));

    let second = repository
        .claim_next("worker-2", 20_000, 2_100)
        .await
        .unwrap()
        .expect("second job");
    assert_eq!(second.id, low.id);
    assert!(repository
        .fail(
            &second.id,
            "worker-2",
            second.attempt,
            "permanent_error",
            "bad input",
            2_200,
        )
        .await
        .unwrap());
    assert_eq!(
        repository.get(&second.id).await.unwrap().unwrap().status,
        JobStatus::Failed
    );

    let pending = repository
        .enqueue(&NewJob::new(JobKind::StatsRebuild, json!({})))
        .await
        .unwrap();
    let cancelled = repository
        .cancel(&pending.id, 2_300)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert_eq!(
        repository.get(&pending.id).await.unwrap().unwrap().status,
        JobStatus::Cancelled
    );
}

#[tokio::test]
async fn concurrent_claims_never_return_the_same_job() {
    let (_temp, database) = database().await;
    let repository = Arc::new(SqliteJobRepository::new(database));
    repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({"index": 1})))
        .await
        .unwrap();
    repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({"index": 2})))
        .await
        .unwrap();

    let (left, right) = tokio::join!(
        repository.claim_next("worker-a", 10_000, 1_000),
        repository.claim_next("worker-b", 10_000, 1_000)
    );
    let left = left.unwrap().expect("left claim");
    let right = right.unwrap().expect("right claim");

    assert_ne!(left.id, right.id);
    assert_eq!(repository.list_recent(10).await.unwrap().len(), 2);
}

#[tokio::test]
async fn running_cancel_is_cooperative() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);
    let job = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");

    let requested = repository
        .cancel(&claimed.id, 2_000)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(requested.status, JobStatus::Running);
    assert!(requested.cancel_requested);
    assert_eq!(requested.finished_at, None);
    assert!(!repository
        .finish_cancelled(&claimed.id, "worker-2", claimed.attempt, 3_000)
        .await
        .unwrap());
    assert!(!repository
        .finish_cancelled(&claimed.id, "worker-1", claimed.attempt + 1, 3_000)
        .await
        .unwrap());
    assert!(repository
        .finish_cancelled(&claimed.id, "worker-1", claimed.attempt, 3_000)
        .await
        .unwrap());
    let cancelled = repository.get(&job.id).await.unwrap().unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert_eq!(cancelled.finished_at, Some(3_000));
    assert_eq!(cancelled.error_code.as_deref(), Some("cancelled"));
    assert!(cancelled.cancel_requested);
}

#[tokio::test]
async fn late_completion_after_cancel_request_is_allowed_but_other_workers_are_fenced() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);
    let job = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    repository
        .cancel(&claimed.id, 2_000)
        .await
        .unwrap()
        .expect("cancel request");
    assert!(!repository
        .complete(
            &claimed.id,
            "worker-2",
            claimed.attempt,
            JobStatus::Succeeded,
            None,
            3_000,
        )
        .await
        .unwrap());
    assert!(repository
        .complete(
            &claimed.id,
            "worker-1",
            claimed.attempt,
            JobStatus::Succeeded,
            Some(&json!({"late": true})),
            3_000,
        )
        .await
        .unwrap());
    let completed = repository.get(&job.id).await.unwrap().unwrap();
    assert_eq!(completed.status, JobStatus::Succeeded);
    assert_eq!(completed.result, Some(json!({"late": true})));
    assert_eq!(completed.finished_at, Some(3_000));
    assert!(completed.cancel_requested);
}

#[tokio::test]
async fn retry_or_fail_requeues_until_max_attempts() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);
    let mut spec = NewJob::new(JobKind::Backup, json!({}));
    spec.max_attempts = 2;
    let job = repository.enqueue(&spec).await.unwrap();
    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    assert_eq!(
        repository
            .retry_or_fail(
                &claimed.id,
                "worker-1",
                claimed.attempt,
                true,
                "temporary",
                "try again",
                2_000
            )
            .await
            .unwrap(),
        Some(JobFailureOutcome::Retried)
    );
    let pending = repository.get(&job.id).await.unwrap().unwrap();
    assert_eq!(pending.status, JobStatus::Pending);
    assert_eq!(pending.attempt, 2);
    assert_eq!(pending.worker_id, None);
    assert_eq!(pending.lease_expires_at, None);
    assert_eq!(pending.heartbeat_at, None);
    assert_eq!(pending.result, None);
    assert_eq!(pending.error_code, None);
    assert_eq!(pending.finished_at, None);

    let claimed_again = repository
        .claim_next("worker-2", 20_000, 2_100)
        .await
        .unwrap()
        .expect("retry claim");
    assert_eq!(claimed_again.attempt, 2);
    assert_eq!(
        repository
            .retry_or_fail(
                &claimed_again.id,
                "worker-2",
                claimed_again.attempt,
                true,
                "again",
                "still failing",
                3_000
            )
            .await
            .unwrap(),
        Some(JobFailureOutcome::Failed)
    );
    let failed = repository.get(&job.id).await.unwrap().unwrap();
    assert_eq!(failed.status, JobStatus::Failed);
    assert_eq!(failed.attempt, 2);
    assert_eq!(failed.error_code.as_deref(), Some("again"));
    assert_eq!(failed.error_message.as_deref(), Some("still failing"));
    assert_eq!(failed.finished_at, Some(3_000));

    let permanent = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let permanent_claim = repository
        .claim_next("worker-3", 30_000, 4_000)
        .await
        .unwrap()
        .expect("permanent claim");
    assert_eq!(
        repository
            .retry_or_fail(
                &permanent.id,
                "worker-3",
                permanent_claim.attempt,
                false,
                "bad",
                "permanent",
                4_100
            )
            .await
            .unwrap(),
        Some(JobFailureOutcome::Failed)
    );
}

#[tokio::test]
async fn job_logs_progress_and_list_filters() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database);
    let mut first_spec = NewJob::new(JobKind::Backup, json!({"index": 1}));
    first_spec.related_entity_type = Some("document".to_owned());
    first_spec.related_entity_id = Some("d1".to_owned());
    let first = repository.enqueue(&first_spec).await.unwrap();
    let mut second_spec = NewJob::new(JobKind::Ocr, json!({"index": 2}));
    second_spec.related_entity_type = Some("document".to_owned());
    second_spec.related_entity_id = Some("d2".to_owned());
    repository.enqueue(&second_spec).await.unwrap();
    let mut third_spec = NewJob::new(JobKind::Backup, json!({"index": 3}));
    third_spec.related_entity_type = Some("document".to_owned());
    third_spec.related_entity_id = Some("d1".to_owned());
    repository.enqueue(&third_spec).await.unwrap();

    let info = repository
        .append_log(&first.id, JobLogLevel::Info, "one", None, 10)
        .await
        .unwrap();
    assert_eq!(info.message, "one");
    repository
        .append_log(
            &first.id,
            JobLogLevel::Warning,
            "two",
            Some(&json!({"k": 1})),
            20,
        )
        .await
        .unwrap();
    let logs = repository.list_logs(&first.id, 1, 20).await.unwrap();
    assert_eq!(logs.total, 2);
    assert_eq!(logs.items[0].message, "one");
    assert_eq!(logs.items[1].level, JobLogLevel::Warning);
    assert_eq!(logs.items[1].details, Some(json!({"k": 1})));
    let second_page = repository.list_logs(&first.id, 2, 1).await.unwrap();
    assert_eq!(second_page.total, 2);
    assert_eq!(second_page.items[0].message, "two");

    let claimed = repository
        .claim_next("worker-1", 10_000, 1_000)
        .await
        .unwrap()
        .expect("claim");
    assert!(!repository
        .update_progress(&claimed.id, "worker-2", claimed.attempt, 40, 30)
        .await
        .unwrap());
    assert!(repository
        .update_progress(&claimed.id, "worker-1", claimed.attempt, 40, 30)
        .await
        .unwrap());
    assert_eq!(
        repository.get(&claimed.id).await.unwrap().unwrap().progress,
        40
    );

    let filter = JobFilter {
        kind: Some(JobKind::Backup),
        related_entity_type: Some("document".to_owned()),
        related_entity_id: Some("d1".to_owned()),
        page: 1,
        page_size: 1,
        ..JobFilter::default()
    };
    let page = repository.list(&filter).await.unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.page, 1);
    assert_eq!(page.page_size, 1);
    let second = repository
        .list(&JobFilter {
            page: 2,
            page_size: 1,
            ..filter
        })
        .await
        .unwrap();
    assert_eq!(second.total, 2);
    assert_eq!(second.items.len(), 1);
    assert_ne!(second.items[0].id, page.items[0].id);
}

#[tokio::test]
async fn legacy_cancel_requested_running_jobs_are_fenced_until_reclaimed() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database.clone());
    let job = repository
        .enqueue(&NewJob::new(JobKind::Backup, json!({})))
        .await
        .unwrap();
    let claimed = repository
        .claim_next("worker-1", 1_000, 100)
        .await
        .unwrap()
        .expect("claim");
    sqlx::query("UPDATE jobs SET cancel_requested = 1 WHERE id = ?")
        .bind(&job.id)
        .execute(database.pool())
        .await
        .expect("simulate legacy cancel request");

    assert!(!repository
        .complete(
            &claimed.id,
            "worker-2",
            claimed.attempt,
            JobStatus::Succeeded,
            None,
            200,
        )
        .await
        .unwrap());
    assert!(!repository
        .fail(
            &claimed.id,
            "worker-1",
            claimed.attempt,
            "late",
            "late failure",
            200,
        )
        .await
        .unwrap());
    assert!(!repository
        .heartbeat(&claimed.id, "worker-1", claimed.attempt, 2_000, 200)
        .await
        .unwrap());

    let reclaimed = repository.reclaim_expired(2_000).await.unwrap();
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].status, JobStatus::Cancelled);
    assert_eq!(reclaimed[0].error_code.as_deref(), Some("cancelled"));
}

#[tokio::test]
async fn heartbeat_and_expired_leases_are_fenced_and_reclaimed() {
    let (_temp, database) = database().await;
    let repository = SqliteJobRepository::new(database.clone());
    let mut spec = NewJob::new(JobKind::Backup, json!({}));
    spec.max_attempts = 2;
    let job = repository.enqueue(&spec).await.unwrap();
    let claimed = repository
        .claim_next("worker-1", 1_000, 100)
        .await
        .unwrap()
        .expect("claim");
    assert_eq!(claimed.attempt, 1);
    sqlx::query("UPDATE jobs SET progress = 40, result_json = '{\"partial\":true}' WHERE id = ?")
        .bind(&job.id)
        .execute(database.pool())
        .await
        .expect("simulate partial progress");

    assert!(!repository
        .heartbeat(&claimed.id, "worker-2", 1, 5_000, 200)
        .await
        .unwrap());
    assert!(!repository
        .heartbeat(&claimed.id, "worker-1", 99, 5_000, 200)
        .await
        .unwrap());
    assert!(repository
        .heartbeat(&claimed.id, "worker-1", 1, 5_000, 200)
        .await
        .unwrap());
    let alive = repository.get(&job.id).await.unwrap().unwrap();
    assert_eq!(alive.lease_expires_at, Some(5_000));
    assert_eq!(alive.heartbeat_at, Some(200));

    assert!(!repository
        .complete(
            &claimed.id,
            "worker-2",
            claimed.attempt,
            JobStatus::Succeeded,
            None,
            300,
        )
        .await
        .unwrap());
    assert!(!repository
        .fail(
            &claimed.id,
            "worker-1",
            claimed.attempt + 1,
            "wrong_attempt",
            "stale attempt",
            300,
        )
        .await
        .unwrap());

    let reclaimed = repository.reclaim_expired(6_000).await.unwrap();
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].status, JobStatus::Pending);
    assert_eq!(reclaimed[0].attempt, 2);
    assert_eq!(reclaimed[0].worker_id, None);
    assert_eq!(reclaimed[0].lease_expires_at, None);
    assert_eq!(reclaimed[0].progress, 0);
    assert_eq!(reclaimed[0].result, None);

    let reclaimed_job = repository
        .claim_next("worker-2", 7_000, 6_100)
        .await
        .unwrap()
        .expect("reclaimed claim");
    assert_eq!(reclaimed_job.id, job.id);
    assert_eq!(reclaimed_job.attempt, 2);

    let exhausted = repository.reclaim_expired(8_000).await.unwrap();
    assert_eq!(exhausted.len(), 1);
    assert_eq!(exhausted[0].status, JobStatus::Failed);
    assert_eq!(exhausted[0].attempt, 2);
    assert_eq!(exhausted[0].error_code.as_deref(), Some("lease_expired"));
    assert_eq!(exhausted[0].worker_id, None);
    assert_eq!(exhausted[0].finished_at, Some(8_000));
}

#[tokio::test]
async fn backup_records_crud_and_soft_delete() {
    let (_temp, database) = database().await;
    let repository = SqliteBackupRepository::new(database);

    let record = repository
        .create(&NewBackupRecord {
            id: None,
            filename: "backup-1.zip".to_owned(),
            relative_path: "backup-1.zip".to_owned(),
            format_version: 1,
            backup_type: BackupType::Manual,
            includes_uploads: true,
            includes_documents: true,
            job_id: None,
            note: Some("first".to_owned()),
        })
        .await
        .unwrap();
    assert_eq!(record.status, BackupStatus::Pending);
    assert!(record.includes_documents);

    let updated = repository
        .update_status(
            &record.id,
            BackupStatus::Succeeded,
            Some(123),
            Some("abc"),
            None,
            Some(2_000),
        )
        .await
        .unwrap()
        .expect("updated");
    assert_eq!(updated.status, BackupStatus::Succeeded);
    assert_eq!(updated.size_bytes, Some(123));
    assert_eq!(updated.sha256.as_deref(), Some("abc"));

    assert_eq!(repository.list(10, false).await.unwrap().len(), 1);
    let deleted = repository
        .mark_deleted(&record.id, 2_100)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(deleted.status, BackupStatus::Deleted);
    assert_eq!(repository.list(10, false).await.unwrap().len(), 0);
    assert_eq!(repository.list(10, true).await.unwrap().len(), 1);
    assert!(repository
        .update_status(&record.id, BackupStatus::Succeeded, None, None, None, None,)
        .await
        .unwrap()
        .is_none());
}
