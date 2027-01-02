//! Thin Tauri command adapter for backup management and restore.

use aqb_application::backup::{
    BackupFilter, BackupView, CreateBackupRequest, RestorePrepareResult, RestoreStatus,
};
use aqb_application::content::Page;
use aqb_application::Application;
use aqb_common::CommandError;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use tauri::{Manager, State};

use crate::commands::DesktopState;
use crate::commands_content::{save_export_to_dir, SavedExport};

fn backups(
    application: &Application,
) -> Result<&dyn aqb_application::backup::BackupApplication, CommandError> {
    application.backups().map_err(CommandError::from)
}

pub async fn backup_list_for(
    application: &Application,
    filter: BackupFilter,
) -> Result<Page<BackupView>, CommandError> {
    backups(application)?
        .list_backups(filter)
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_list(
    state: State<'_, DesktopState>,
    filter: Option<BackupFilter>,
) -> Result<Page<BackupView>, CommandError> {
    backup_list_for(state.application(), filter.unwrap_or_default()).await
}

pub async fn backup_create_for(
    application: &Application,
    request: CreateBackupRequest,
) -> Result<BackupView, CommandError> {
    crate::commands::ensure_not_maintenance(application)?;
    backups(application)?
        .create_backup(request)
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_create(
    state: State<'_, DesktopState>,
    request: Option<CreateBackupRequest>,
) -> Result<BackupView, CommandError> {
    backup_create_for(state.application(), request.unwrap_or_default()).await
}

pub async fn backup_get_for(
    application: &Application,
    id: &str,
) -> Result<Option<BackupView>, CommandError> {
    backups(application)?
        .get_backup(id)
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_get(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<Option<BackupView>, CommandError> {
    backup_get_for(state.application(), &id).await
}

pub async fn backup_delete_for(application: &Application, id: &str) -> Result<bool, CommandError> {
    crate::commands::ensure_not_maintenance(application)?;
    backups(application)?
        .delete_backup(id)
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_delete(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<bool, CommandError> {
    backup_delete_for(state.application(), &id).await
}

pub async fn backup_restore_for(
    application: &Application,
    id: &str,
) -> Result<RestorePrepareResult, CommandError> {
    backups(application)?
        .restore_prepare(id)
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_restore(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<RestorePrepareResult, CommandError> {
    backup_restore_for(state.application(), &id).await
}

pub async fn backup_restore_status_for(
    application: &Application,
) -> Result<RestoreStatus, CommandError> {
    backups(application)?
        .restore_status()
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_restore_status(
    state: State<'_, DesktopState>,
) -> Result<RestoreStatus, CommandError> {
    backup_restore_status_for(state.application()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn backup_download(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    id: String,
) -> Result<SavedExport, CommandError> {
    let archive = backups(state.application())?
        .download_backup(&id)
        .await
        .map_err(CommandError::from)?;
    let directory = app.path().download_dir().map_err(|error| {
        CommandError::new(
            aqb_common::ErrorCode::Unavailable,
            format!("无法定位下载目录: {error}"),
        )
    })?;
    save_export_to_dir(
        &directory,
        &archive.filename,
        &STANDARD.encode(archive.bytes),
    )
}
