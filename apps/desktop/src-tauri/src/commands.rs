//! Thin Tauri command adapter. All data comes from the shared Application.

use std::sync::Arc;

use aqb_application::Application;
use aqb_common::{AppInfo, HealthReport};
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
}

pub fn info_for(application: &Application) -> AppInfo {
    application.info()
}

pub fn health_for(application: &Application) -> HealthReport {
    application.health()
}

#[tauri::command]
pub fn app_info(state: State<'_, DesktopState>) -> AppInfo {
    info_for(&state.application)
}

#[tauri::command]
pub fn health(state: State<'_, DesktopState>) -> HealthReport {
    health_for(&state.application)
}
