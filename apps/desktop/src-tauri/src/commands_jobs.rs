//! Thin Tauri command adapter for Phase 4 job operations.

use aqb_application::content::Page;
use aqb_application::jobs::{JobFilter, JobLogView, JobService, JobView};
use aqb_application::Application;
use aqb_common::CommandError;
use tauri::State;

use crate::commands::{command_error, DesktopState};

fn jobs(application: &Application) -> Result<&JobService, CommandError> {
    application.jobs().map_err(CommandError::from)
}

pub async fn list_jobs_for(
    application: &Application,
    filter: JobFilter,
) -> Result<Page<JobView>, CommandError> {
    let page = jobs(application)?
        .list(filter)
        .await
        .map_err(command_error)?;
    Ok(Page {
        items: page.items.into_iter().map(JobView::from).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    })
}

pub async fn get_job_for(application: &Application, id: &str) -> Result<JobView, CommandError> {
    jobs(application)?
        .get(id)
        .await
        .map(JobView::from)
        .map_err(command_error)
}

pub async fn list_job_logs_for(
    application: &Application,
    id: &str,
    page: i64,
    page_size: i64,
) -> Result<Page<JobLogView>, CommandError> {
    let page = jobs(application)?
        .logs(id, page, page_size)
        .await
        .map_err(command_error)?;
    Ok(Page {
        items: page.items.into_iter().map(JobLogView::from).collect(),
        total: page.total,
        page: page.page,
        page_size: page.page_size,
    })
}

pub async fn cancel_job_for(application: &Application, id: &str) -> Result<JobView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    jobs(application)?
        .cancel(id)
        .await
        .map(JobView::from)
        .map_err(command_error)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_jobs(
    state: State<'_, DesktopState>,
    filter: JobFilter,
) -> Result<Page<JobView>, CommandError> {
    list_jobs_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_job(state: State<'_, DesktopState>, id: String) -> Result<JobView, CommandError> {
    get_job_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_job_logs(
    state: State<'_, DesktopState>,
    id: String,
    page: i64,
    page_size: i64,
) -> Result<Page<JobLogView>, CommandError> {
    list_job_logs_for(state.application(), &id, page, page_size).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_job(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<JobView, CommandError> {
    cancel_job_for(state.application(), &id).await
}
