//! Application use-case layer. No HTTP, desktop or database framework lives here.

use std::fmt;
use std::sync::Arc;

use aqb_common::{AppError, AppInfo, ErrorCode, HealthReport, HealthStatus};
use async_trait::async_trait;

pub mod ai;
pub mod content;
pub mod document;
pub mod generation;
pub mod jobs;
pub mod repositories;

use content::ContentService;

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
    content: Option<Arc<ContentService>>,
}

impl fmt::Debug for Application {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Application")
            .field("info", &self.info)
            .field("has_storage", &self.storage.is_some())
            .field("has_content", &self.content.is_some())
            .finish()
    }
}

impl Application {
    pub fn new() -> Self {
        Self {
            info: AppInfo::current(),
            storage: None,
            content: None,
        }
    }

    pub fn with_storage(storage: Arc<dyn StorageHealth>) -> Self {
        Self {
            info: AppInfo::current(),
            storage: Some(storage),
            content: None,
        }
    }

    pub fn with_content(mut self, content: Arc<ContentService>) -> Self {
        self.content = Some(content);
        self
    }

    pub fn info(&self) -> AppInfo {
        self.info.clone()
    }

    pub fn content(&self) -> Result<&ContentService, AppError> {
        self.content
            .as_deref()
            .ok_or_else(|| AppError::new(ErrorCode::Unavailable, "内容服务不可用"))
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
