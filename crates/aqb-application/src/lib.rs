//! Application use-case layer. No HTTP, desktop or database framework lives here.

use std::fmt;
use std::sync::Arc;

use aqb_common::{AppInfo, HealthReport, HealthStatus};
use async_trait::async_trait;

pub mod content;
pub mod repositories;

/// Port used to check whether the backing storage is reachable.
#[async_trait]
pub trait StorageHealth: Send + Sync {
    async fn check(&self) -> Result<(), String>;
}

/// Shared application context created by both the Axum server and Tauri desktop.
#[derive(Clone)]
pub struct Application {
    info: AppInfo,
    storage: Option<Arc<dyn StorageHealth>>,
}

impl fmt::Debug for Application {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Application")
            .field("info", &self.info)
            .field("has_storage", &self.storage.is_some())
            .finish()
    }
}

impl Application {
    pub fn new() -> Self {
        Self {
            info: AppInfo::current(),
            storage: None,
        }
    }

    pub fn with_storage(storage: Arc<dyn StorageHealth>) -> Self {
        Self {
            info: AppInfo::current(),
            storage: Some(storage),
        }
    }

    pub fn info(&self) -> AppInfo {
        self.info.clone()
    }

    pub async fn health(&self) -> HealthReport {
        let status = match &self.storage {
            Some(storage) if storage.check().await.is_err() => HealthStatus::Degraded,
            _ => HealthStatus::Ok,
        };
        HealthReport {
            status,
            version: self.info.version.clone(),
        }
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}
