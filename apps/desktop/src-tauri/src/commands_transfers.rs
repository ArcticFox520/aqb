//! Thin Tauri command adapter for async question transfer and export files.

use aqb_application::content::{ExportFile, ExportQuestions, ImportQuestions, Page};
use aqb_application::jobs::JobView;
use aqb_application::transfers::{ExportFileFilter, ExportFileView};
use aqb_application::Application;
use aqb_common::{CommandError, ErrorCode};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use tauri::State;

use crate::commands::DesktopState;

fn transfers(
    application: &Application,
) -> Result<&dyn aqb_application::transfers::TransferApplication, CommandError> {
    application.transfers().map_err(CommandError::from)
}

pub async fn create_import_job_for(
    application: &Application,
    request: ImportQuestions,
) -> Result<JobView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    transfers(application)?
        .create_import_job(request)
        .await
        .map(JobView::from)
        .map_err(CommandError::from)
}

pub async fn create_export_job_for(
    application: &Application,
    request: ExportQuestions,
) -> Result<JobView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    transfers(application)?
        .create_export_job(request)
        .await
        .map(JobView::from)
        .map_err(CommandError::from)
}

pub async fn list_exports_for(
    application: &Application,
    filter: ExportFileFilter,
) -> Result<Page<ExportFileView>, CommandError> {
    transfers(application)?
        .list_exports(filter)
        .await
        .map_err(CommandError::from)
}

pub async fn get_export_for(
    application: &Application,
    id: &str,
) -> Result<ExportFileView, CommandError> {
    transfers(application)?
        .get_export(id)
        .await
        .map_err(CommandError::from)?
        .ok_or_else(|| CommandError::new(ErrorCode::NotFound, "导出文件不存在"))
}

pub async fn delete_export_for(application: &Application, id: &str) -> Result<bool, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    transfers(application)?
        .delete_export(id)
        .await
        .map_err(CommandError::from)
}

pub async fn download_export_for(
    application: &Application,
    id: &str,
) -> Result<ExportFile, CommandError> {
    let download = transfers(application)?
        .download_export(id)
        .await
        .map_err(CommandError::from)?;
    Ok(ExportFile {
        filename: download.filename,
        mime_type: download.mime_type,
        content_base64: STANDARD.encode(download.bytes),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_import_job(
    state: State<'_, DesktopState>,
    request: ImportQuestions,
) -> Result<JobView, CommandError> {
    create_import_job_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_export_job(
    state: State<'_, DesktopState>,
    request: ExportQuestions,
) -> Result<JobView, CommandError> {
    create_export_job_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_exports(
    state: State<'_, DesktopState>,
    filter: Option<ExportFileFilter>,
) -> Result<Page<ExportFileView>, CommandError> {
    list_exports_for(state.application(), filter.unwrap_or_default()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_export(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExportFileView, CommandError> {
    get_export_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_export(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<bool, CommandError> {
    delete_export_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn download_export(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExportFile, CommandError> {
    download_export_for(state.application(), &id).await
}
