use aqb_application::backup::{BackupFilter, CreateBackupRequest};
use aqb_desktop_lib::commands_backups::{
    backup_create_for, backup_delete_for, backup_get_for, backup_list_for, backup_restore_for,
    backup_restore_status_for,
};
use aqb_desktop_lib::initialize_desktop_state;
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

    let prepared = tauri::async_runtime::block_on(backup_restore_for(application, &created.id))
        .expect("prepare restore");
    assert!(prepared.restart_required);
    let status = tauri::async_runtime::block_on(backup_restore_status_for(application))
        .expect("restore status");
    assert_eq!(status.phase, "ready");
    assert!(status.restart_required);

    let deleted = tauri::async_runtime::block_on(backup_delete_for(application, &created.id))
        .expect("delete backup");
    assert!(deleted);
}
