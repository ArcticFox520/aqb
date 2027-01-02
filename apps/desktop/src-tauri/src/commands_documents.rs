//! Thin Tauri command adapter for Phase 4 document operations.

use aqb_application::content::Page;
use aqb_application::document::{
    CreateDocument, DocumentCapabilitiesView, DocumentFilter, DocumentJobView, DocumentOcrRequest,
    DocumentPageDetail, DocumentPageView, DocumentParseRequest, DocumentService, DocumentView,
};
use aqb_application::Application;
use aqb_common::CommandError;
use tauri::State;

use crate::commands::{command_error, DesktopState};
use crate::commands_content::DeletedPayload;

fn documents(application: &Application) -> Result<&DocumentService, CommandError> {
    application.documents().map_err(CommandError::from)
}

pub async fn list_documents_for(
    application: &Application,
    filter: DocumentFilter,
) -> Result<Page<DocumentView>, CommandError> {
    documents(application)?
        .list_documents(filter)
        .await
        .map_err(command_error)
}

pub async fn get_document_for(
    application: &Application,
    id: &str,
) -> Result<DocumentView, CommandError> {
    documents(application)?
        .get_document(id)
        .await
        .map_err(command_error)
}

pub async fn create_document_for(
    application: &Application,
    request: CreateDocument,
) -> Result<DocumentView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    documents(application)?
        .create_document(request)
        .await
        .map_err(command_error)
}

pub async fn delete_document_for(
    application: &Application,
    id: &str,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    documents(application)?
        .delete_document(id)
        .await
        .map_err(command_error)?;
    Ok(DeletedPayload { deleted: true })
}

pub async fn parse_document_for(
    application: &Application,
    id: &str,
    request: DocumentParseRequest,
) -> Result<DocumentJobView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    documents(application)?
        .trigger_parse(id, request)
        .await
        .map_err(command_error)
}

pub async fn ocr_document_for(
    application: &Application,
    id: &str,
    request: DocumentOcrRequest,
) -> Result<DocumentJobView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    documents(application)?
        .trigger_ocr(id, request)
        .await
        .map_err(command_error)
}

pub async fn list_document_pages_for(
    application: &Application,
    id: &str,
    page: i64,
    page_size: i64,
) -> Result<Page<DocumentPageView>, CommandError> {
    documents(application)?
        .list_pages(id, page, page_size)
        .await
        .map_err(command_error)
}

pub async fn get_document_page_for(
    application: &Application,
    id: &str,
    page_no: i64,
) -> Result<DocumentPageDetail, CommandError> {
    documents(application)?
        .get_page(id, page_no)
        .await
        .map_err(command_error)
}

pub async fn document_capabilities_for(
    application: &Application,
) -> Result<DocumentCapabilitiesView, CommandError> {
    Ok(documents(application)?.capabilities().await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_documents(
    state: State<'_, DesktopState>,
    filter: DocumentFilter,
) -> Result<Page<DocumentView>, CommandError> {
    list_documents_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_document(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<DocumentView, CommandError> {
    get_document_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_document(
    state: State<'_, DesktopState>,
    request: CreateDocument,
) -> Result<DocumentView, CommandError> {
    create_document_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_document(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<DeletedPayload, CommandError> {
    delete_document_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn parse_document(
    state: State<'_, DesktopState>,
    id: String,
    request: DocumentParseRequest,
) -> Result<DocumentJobView, CommandError> {
    parse_document_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn ocr_document(
    state: State<'_, DesktopState>,
    id: String,
    request: DocumentOcrRequest,
) -> Result<DocumentJobView, CommandError> {
    ocr_document_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_document_pages(
    state: State<'_, DesktopState>,
    id: String,
    page: i64,
    page_size: i64,
) -> Result<Page<DocumentPageView>, CommandError> {
    list_document_pages_for(state.application(), &id, page, page_size).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_document_page(
    state: State<'_, DesktopState>,
    id: String,
    page_no: i64,
) -> Result<DocumentPageDetail, CommandError> {
    get_document_page_for(state.application(), &id, page_no).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn document_capabilities(
    state: State<'_, DesktopState>,
) -> Result<DocumentCapabilitiesView, CommandError> {
    document_capabilities_for(state.application()).await
}
