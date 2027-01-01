//! Thin Tauri command adapter. All data comes from the shared Application.

use std::sync::Arc;

use aqb_application::Application;
use aqb_common::{AppError, AppInfo, CommandError, HealthReport};
use aqb_infrastructure::DataRootLock;
use tauri::State;

/// State managed by the Tauri application.
#[derive(Clone)]
pub struct DesktopState {
    application: Arc<Application>,
    _data_root_lock: Option<Arc<DataRootLock>>,
}

impl DesktopState {
    pub fn new(application: Arc<Application>) -> Self {
        Self {
            application,
            _data_root_lock: None,
        }
    }

    pub fn new_with_lock(application: Arc<Application>, lock: Arc<DataRootLock>) -> Self {
        Self {
            application,
            _data_root_lock: Some(lock),
        }
    }

    pub fn application(&self) -> &Application {
        &self.application
    }
}

pub fn info_for(application: &Application) -> AppInfo {
    application.info()
}

pub async fn health_for(application: &Application) -> HealthReport {
    application.health().await
}

pub fn command_error<E: Into<AppError>>(error: E) -> CommandError {
    CommandError::from(error.into())
}

#[tauri::command]
pub fn app_info(state: State<'_, DesktopState>) -> AppInfo {
    info_for(&state.application)
}

#[tauri::command]
pub async fn health(state: State<'_, DesktopState>) -> Result<HealthReport, String> {
    Ok(health_for(&state.application).await)
}
