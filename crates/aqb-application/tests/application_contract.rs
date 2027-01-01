use std::sync::Arc;

use aqb_application::{Application, StorageHealth};
use aqb_common::HealthStatus;
use async_trait::async_trait;

struct HealthyStorage;

#[async_trait]
impl StorageHealth for HealthyStorage {
    async fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

struct FailingStorage;

#[async_trait]
impl StorageHealth for FailingStorage {
    async fn check(&self) -> Result<(), String> {
        Err("database unavailable".to_owned())
    }
}

#[tokio::test]
async fn application_exposes_info_and_healthy_version() {
    let application = Application::new();
    let info = application.info();
    let health = application.health().await;

    assert_eq!(info.name, "AQB Next");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(health.status, HealthStatus::Ok);
    assert_eq!(health.version, info.version);
}

#[tokio::test]
async fn healthy_storage_keeps_health_ok() {
    let application = Application::with_storage(Arc::new(HealthyStorage));

    let health = application.health().await;

    assert_eq!(health.status, HealthStatus::Ok);
    assert_eq!(health.version, application.info().version);
}

#[tokio::test]
async fn failing_storage_degrades_health_without_losing_version() {
    let application = Application::with_storage(Arc::new(FailingStorage));

    let health = application.health().await;

    assert_eq!(health.status, HealthStatus::Degraded);
    assert_eq!(health.version, application.info().version);
}
