//! Thin Tauri command adapter for unified settings and audit.

use aqb_application::content::Page;
use aqb_application::settings::{
    BatchUpdateSettingsRequest, SettingEntry, SettingsAuditEntry, SettingsService, SettingsView,
    UpdateSettingRequest,
};
use aqb_application::Application;
use aqb_common::CommandError;
use tauri::State;

use crate::commands::DesktopState;

fn settings(application: &Application) -> Result<&SettingsService, CommandError> {
    application.settings().map_err(CommandError::from)
}

pub async fn settings_get_for(application: &Application) -> Result<SettingsView, CommandError> {
    settings(application)?
        .list()
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn settings_get(state: State<'_, DesktopState>) -> Result<SettingsView, CommandError> {
    settings_get_for(state.application()).await
}

pub async fn settings_update_for(
    application: &Application,
    key: &str,
    request: UpdateSettingRequest,
) -> Result<SettingEntry, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    settings(application)?
        .update_one(key, request, "desktop")
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn settings_update(
    state: State<'_, DesktopState>,
    key: String,
    request: UpdateSettingRequest,
) -> Result<SettingEntry, CommandError> {
    settings_update_for(state.application(), &key, request).await
}

pub async fn settings_update_batch_for(
    application: &Application,
    request: BatchUpdateSettingsRequest,
) -> Result<SettingsView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    settings(application)?
        .update_batch(request, "desktop")
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn settings_update_batch(
    state: State<'_, DesktopState>,
    request: BatchUpdateSettingsRequest,
) -> Result<SettingsView, CommandError> {
    settings_update_batch_for(state.application(), request).await
}

pub async fn settings_audit_for(
    application: &Application,
    key: Option<&str>,
    page: i64,
    page_size: i64,
) -> Result<Page<SettingsAuditEntry>, CommandError> {
    settings(application)?
        .audit_list(key, page, page_size)
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn settings_audit(
    state: State<'_, DesktopState>,
    key: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
) -> Result<Page<SettingsAuditEntry>, CommandError> {
    settings_audit_for(
        state.application(),
        key.as_deref(),
        page.unwrap_or(1),
        page_size.unwrap_or(20),
    )
    .await
}
