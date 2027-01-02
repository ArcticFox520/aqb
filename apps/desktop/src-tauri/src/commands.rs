//! Thin Tauri command adapter. All data comes from the shared Application.

use std::sync::Arc;

use aqb_application::Application;
use aqb_common::{AppError, AppInfo, CommandError, ErrorCode, HealthReport};
use aqb_infrastructure::DataRootLock;
use tauri::State;
use tokio::sync::OwnedRwLockReadGuard;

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

/// Reject mutations while the process is in restore/pre-restore maintenance.
pub fn ensure_not_maintenance(application: &Application) -> Result<(), CommandError> {
    if application.is_maintenance() {
        return Err(CommandError::new(ErrorCode::Maintenance, "maintenance"));
    }
    Ok(())
}

/// Shared write permit for desktop mutations. Keeps the gate held for the whole
/// command so backup/restore can wait for writers before taking it exclusively.
pub async fn write_guard(
    application: &Application,
) -> Result<OwnedRwLockReadGuard<()>, CommandError> {
    ensure_not_maintenance(application)?;
    let guard = application.gate().clone().acquire_shared().await;
    // Maintenance may start while the shared permit is waiting.
    ensure_not_maintenance(application)?;
    Ok(guard)
}

#[tauri::command]
pub fn app_info(state: State<'_, DesktopState>) -> AppInfo {
    info_for(&state.application)
}

#[tauri::command]
pub async fn health(state: State<'_, DesktopState>) -> Result<HealthReport, String> {
    Ok(health_for(&state.application).await)
}
