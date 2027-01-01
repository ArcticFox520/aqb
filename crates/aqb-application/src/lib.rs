//! Application use-case layer. No HTTP, desktop or database framework lives here.

use aqb_common::{AppInfo, HealthReport, HealthStatus};

pub mod repositories;

/// Shared application context created by both the Axum server and Tauri desktop.
#[derive(Debug, Clone)]
pub struct Application {
    info: AppInfo,
}

impl Application {
    pub fn new() -> Self {
        Self {
            info: AppInfo::current(),
        }
    }

    pub fn info(&self) -> AppInfo {
        self.info.clone()
    }

    pub fn health(&self) -> HealthReport {
        HealthReport {
            status: HealthStatus::Ok,
            version: self.info.version.clone(),
        }
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}
