use std::time::Duration;

use aqb_application::ops::OperationGate;
use aqb_infrastructure::{DataPaths, DataRootLock, Database, StorageError};
use tempfile::tempdir;

async fn migrated() -> (tempfile::TempDir, DataPaths, Database) {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("paths");
    let database = Database::connect(&paths.database_path())
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    (temp, paths, database)
}

async fn object_exists(database: &Database, kind: &str, name: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sqlite_master WHERE type = ? AND name = ?")
        .bind(kind)
        .bind(name)
        .fetch_one(database.pool())
        .await
        .expect("sqlite master")
        > 0
}

#[tokio::test]
async fn migration_7_adds_append_only_tables_and_triggers() {
    let (_temp, _paths, database) = migrated().await;
    for table in ["job_events", "settings_audit", "export_files"] {
        assert!(object_exists(&database, "table", table).await, "{table}");
    }
    for index in [
        "idx_job_events_job_id_id",
        "idx_settings_audit_key_created",
        "idx_export_files_job_id",
        "idx_export_files_deleted_at",
    ] {
        assert!(object_exists(&database, "index", index).await, "{index}");
    }
    for trigger in [
        "trg_job_events_immutable_update",
        "trg_job_events_immutable_delete",
        "trg_settings_audit_immutable_update",
        "trg_settings_audit_immutable_delete",
    ] {
        assert!(
            object_exists(&database, "trigger", trigger).await,
            "{trigger}"
        );
    }

    sqlx::query(
        "INSERT INTO jobs (id, kind, status, payload_json, max_attempts, created_at, updated_at) \
         VALUES ('job-1', 'backup', 'pending', '{}', 3, 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("job");
    sqlx::query(
        "INSERT INTO job_events (job_id, event_type, payload_json, created_at) \
         VALUES ('job-1', 'created', '{}', 1)",
    )
    .execute(database.pool())
    .await
    .expect("job event");
    assert!(sqlx::query("UPDATE job_events SET event_type = 'failed'")
        .execute(database.pool())
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM job_events")
        .execute(database.pool())
        .await
        .is_err());

    sqlx::query(
        "INSERT INTO settings_audit \
         (id, setting_key, old_value_json, new_value_json, actor, version, created_at) \
         VALUES ('audit-1', 'stats.timezone', NULL, '\"UTC\"', 'test', 1, 1)",
    )
    .execute(database.pool())
    .await
    .expect("audit");
    assert!(sqlx::query("UPDATE settings_audit SET actor = 'other'")
        .execute(database.pool())
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM settings_audit")
        .execute(database.pool())
        .await
        .is_err());

    sqlx::query(
        "INSERT INTO export_files \
         (id, job_id, filename, relative_path, mime_type, size_bytes, sha256, created_at) \
         VALUES ('export-1', 'job-1', 'questions.xlsx', 'exports/questions.xlsx', \
                 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', 10, 'abc', 1)",
    )
    .execute(database.pool())
    .await
    .expect("export record");
    let version: i64 =
        sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(database.pool())
            .await
            .expect("migration version");
    assert_eq!(version, 20270101000007);
}

#[test]
fn data_root_lock_is_exclusive_per_root_and_released_on_drop() {
    let temp = tempdir().expect("tempdir");
    let first_paths = DataPaths::new(temp.path().join("root-one"));
    let second_paths = DataPaths::new(temp.path().join("root-two"));
    first_paths.ensure().expect("first paths");
    second_paths.ensure().expect("second paths");

    let first = DataRootLock::acquire(&first_paths).expect("first lock");
    let second = DataRootLock::acquire(&second_paths).expect("different root lock");
    let blocked = DataRootLock::acquire(&first_paths);
    assert!(matches!(blocked, Err(StorageError::DataRootLocked)));
    drop(second);
    drop(first);
    let reacquired = DataRootLock::acquire(&first_paths).expect("released lock");
    assert_eq!(
        DataRootLock::lock_path(&first_paths),
        first_paths.data_dir().join(".instance.lock")
    );
    drop(reacquired);
}

#[tokio::test]
async fn operation_gate_allows_shared_reads_and_waits_for_exclusive() {
    let gate = OperationGate::new();
    let read_one = gate.clone().acquire_shared().await;
    let read_two = gate.clone().try_shared().expect("second shared permit");
    assert!(gate.try_exclusive().is_none());

    let writer = gate.clone().acquire_exclusive();
    tokio::pin!(writer);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut writer)
            .await
            .is_err(),
        "exclusive permit must wait for active shared permits"
    );
    drop(read_one);
    drop(read_two);
    let exclusive = tokio::time::timeout(Duration::from_secs(1), &mut writer)
        .await
        .expect("exclusive permit after shared drop");
    assert!(gate.try_shared().is_none());
    drop(exclusive);
    let _ = gate
        .try_shared()
        .expect("shared permit after exclusive drop");
}
