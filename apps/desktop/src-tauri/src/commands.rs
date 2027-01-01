//! Thin Tauri command adapter. All data comes from the shared Application.

use std::sync::Arc;

use aqb_application::Application;
use aqb_common::{AppError, AppInfo, CommandError, HealthReport};
use tauri::State;

/// State managed by the Tauri application.
#[derive(Clone)]
pub struct DesktopState {
    application: Arc<Application>,
}

impl DesktopState {
    pub fn new(application: Arc<Application>) -> Self {
        Self { application }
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
