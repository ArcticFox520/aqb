use std::sync::atomic::Ordering;
use std::time::Duration;

use aqb_application::backup::{BackupFilter, CreateBackupRequest};
use aqb_application::settings::UpdateSettingRequest;
use aqb_common::ErrorCode;
use aqb_desktop_lib::commands_backups::{
    backup_create_for, backup_delete_for, backup_get_for, backup_list_for, backup_restore_for,
    backup_restore_status_for,
};
use aqb_desktop_lib::commands_settings::{settings_get_for, settings_update_for};
use aqb_desktop_lib::{initialize_desktop_runtime, initialize_desktop_state, DesktopBackground};
use serde_json::json;
use tempfile::tempdir;

#[test]
fn backup_commands_expose_safe_views_and_restore_status() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("com.aqb.next");
    let state = initialize_desktop_state(&root).expect("desktop state");
    let application = state.application();
    let created = tauri::async_runtime::block_on(backup_create_for(
        application,
        CreateBackupRequest {
            note: Some("desktop".to_owned()),
            ..CreateBackupRequest::default()
        },
    ))
    .expect("create backup");
    assert!(created.filename.ends_with(".zip"));
    assert!(!created.filename.contains('/'));
    assert_eq!(created.note.as_deref(), Some("desktop"));
    assert_eq!(created.status, "succeeded");
    let json = serde_json::to_value(&created).expect("view json");
    assert!(!json
        .to_string()
        .contains(&root.to_string_lossy().to_string()));

    let listed =
        tauri::async_runtime::block_on(backup_list_for(application, BackupFilter::default()))
            .expect("list backups");
    assert_eq!(listed.total, 1);
    let fetched = tauri::async_runtime::block_on(backup_get_for(application, &created.id))
        .expect("get backup")
        .expect("backup present");
    assert_eq!(fetched.id, created.id);

    let disposable = tauri::async_runtime::block_on(backup_create_for(
        application,
        CreateBackupRequest {
            note: Some("delete-me".to_owned()),
            ..CreateBackupRequest::default()
        },
    ))
    .expect("create disposable backup");
    let deleted = tauri::async_runtime::block_on(backup_delete_for(application, &disposable.id))
        .expect("delete backup");
    assert!(deleted);

    let prepared = tauri::async_runtime::block_on(backup_restore_for(application, &created.id))
        .expect("prepare restore");
    assert!(prepared.restart_required);
    let status = tauri::async_runtime::block_on(backup_restore_status_for(application))
        .expect("restore status");
    assert_eq!(status.phase, "ready");
    assert!(status.restart_required);

    // Restore preparation enters maintenance; deleting a backup is now refused.
    let error = tauri::async_runtime::block_on(backup_delete_for(application, &created.id))
        .expect_err("maintenance blocks backup deletion");
    assert_eq!(error.code, ErrorCode::Maintenance.as_i32());
}

#[test]
fn write_commands_reject_maintenance_and_wait_for_exclusive_gate() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("com.aqb.next");
    let state = initialize_desktop_state(&root).expect("desktop state");
    let application = state.application();
    let request = || UpdateSettingRequest {
        value: json!(10),
        expected_version: 0,
    };

    application.maintenance_flag().store(true, Ordering::SeqCst);
    let error = tauri::async_runtime::block_on(settings_update_for(
        application,
        "backup.retention_count",
        request(),
    ))
    .expect_err("maintenance blocks settings writes");
    assert_eq!(error.code, ErrorCode::Maintenance.as_i32());
    let backup_error = tauri::async_runtime::block_on(backup_create_for(
        application,
        CreateBackupRequest::default(),
    ))
    .expect_err("maintenance blocks backup creation");
    assert_eq!(backup_error.code, ErrorCode::Maintenance.as_i32());
    let delete_error = tauri::async_runtime::block_on(backup_delete_for(application, "missing"))
        .expect_err("maintenance blocks backup deletion");
    assert_eq!(delete_error.code, ErrorCode::Maintenance.as_i32());
    application
        .maintenance_flag()
        .store(false, Ordering::SeqCst);

    let guard = tauri::async_runtime::block_on(application.gate().clone().acquire_exclusive());
    let waited = tauri::async_runtime::block_on(async {
        tokio::time::timeout(
            Duration::from_millis(50),
            settings_update_for(application, "backup.retention_count", request()),
        )
        .await
    });
    assert!(waited.is_err(), "write must wait for the exclusive gate");
    drop(guard);
    let updated = tauri::async_runtime::block_on(settings_update_for(
        application,
        "backup.retention_count",
        request(),
    ))
    .expect("write succeeds after exclusive gate release");
    assert_eq!(updated.version, 1);
}

#[test]
fn desktop_background_shutdown_stops_tasks_and_closes_database() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("com.aqb.next-bg");
    let runtime = initialize_desktop_runtime(&root).expect("desktop runtime");
    let background = DesktopBackground::start(&runtime);
    tauri::async_runtime::block_on(background.shutdown());
    assert!(runtime.database.pool().is_closed());
    assert!(!runtime.is_maintenance());
    // A second shutdown is a no-op.
    tauri::async_runtime::block_on(background.shutdown());
    assert!(runtime.database.pool().is_closed());
}

#[test]
fn partial_backup_filter_and_desktop_runtime_mode_are_supported() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("com.aqb.next-filter");
    let state = initialize_desktop_state(&root).expect("desktop state");
    let application = state.application();
    let filter: BackupFilter = serde_json::from_value(json!({
        "page": 1,
        "page_size": 100
    }))
    .expect("partial backup filter");
    let listed = tauri::async_runtime::block_on(backup_list_for(application, filter))
        .expect("backup list accepts a partial filter");
    assert_eq!(listed.total, 0);
    let settings =
        tauri::async_runtime::block_on(settings_get_for(application)).expect("settings view");
    assert_eq!(settings.read_only.entry_mode, "desktop");
    assert_eq!(settings.read_only.security_mode, "loopback");
}
