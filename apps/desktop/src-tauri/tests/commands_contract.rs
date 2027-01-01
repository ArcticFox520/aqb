use std::sync::Arc;

use aqb_application::{Application, StorageHealth};
use aqb_common::HealthStatus;
use aqb_desktop_lib::commands::{health_for, info_for};
use aqb_desktop_lib::{initialize_desktop_runtime, initialize_desktop_state};
use aqb_infrastructure::{DataPaths, ServerConfig};
use async_trait::async_trait;
use tauri::Manager;
use tempfile::tempdir;

struct FailingStorage;

#[async_trait]
impl StorageHealth for FailingStorage {
    async fn check(&self) -> Result<(), String> {
        Err("database offline".to_owned())
    }
}

#[test]
fn desktop_command_payloads_come_from_the_shared_application() {
    let application = Application::new();

    assert_eq!(info_for(&application), application.info());
    let health = tauri::async_runtime::block_on(health_for(&application));
    assert_eq!(health, tauri::async_runtime::block_on(application.health()));
    assert_eq!(health.status, HealthStatus::Ok);
}

#[test]
fn desktop_health_command_reports_degraded_storage() {
    let application = Application::with_storage(Arc::new(FailingStorage));

    let health = tauri::async_runtime::block_on(health_for(&application));

    assert_eq!(health.status, HealthStatus::Degraded);
}

#[test]
fn desktop_bootstrap_creates_and_migrates_its_database() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("com.aqb.next");

    let state = initialize_desktop_state(&root).expect("desktop bootstrap");

    assert!(DataPaths::new(&root).database_path().is_file());
    let health = tauri::async_runtime::block_on(state.application().health());
    assert_eq!(health.status, HealthStatus::Ok);
    assert!(state.application().content().is_ok());
    assert!(state.application().documents().is_ok());
    assert!(state.application().ai().is_ok());
    assert!(state.application().generations().is_ok());
    assert!(state.application().jobs().is_ok());
}

#[test]
fn desktop_runtime_builds_all_services_and_a_worker() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("com.aqb.next");

    let runtime = initialize_desktop_runtime(&root).expect("desktop runtime");

    assert!(runtime.application.documents().is_ok());
    assert!(runtime.application.ai().is_ok());
    assert!(runtime.application.generations().is_ok());
    assert!(runtime.application.jobs().is_ok());
    assert!(tauri::async_runtime::block_on(runtime.worker.run_once())
        .expect("worker iteration")
        .is_none());
}

#[test]
fn desktop_app_data_dir_is_isolated_from_the_server_default() {
    let app = tauri::test::mock_builder()
        .build(tauri::generate_context!())
        .expect("mock desktop app");
    let desktop_root = app.path().app_data_dir().expect("desktop app data dir");
    let server_root = ServerConfig::default().data_dir;

    assert_ne!(desktop_root, server_root);
    assert_ne!(
        DataPaths::new(desktop_root).database_path(),
        DataPaths::new(server_root).database_path()
    );
}
