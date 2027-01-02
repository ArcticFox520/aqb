//! Thin Tauri command adapter for Phase 3 content operations.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use aqb_application::content::{
    CategoryFilter, ContentError, ContentService, CreateBank, CreateCategory, CreateKnowledgePoint,
    CreateQuestion, CreateTag, ExportFile, ExportQuestions, ImportQuestions, ImportReport,
    KnowledgePointFilter, List, MergeKnowledgePoints, Page, QuestionFilter, UpdateBank,
    UpdateCategory, UpdateKnowledgePoint, UpdateQuestion, UpdateTag,
};
use aqb_application::Application;
use aqb_common::{AppError, CommandError, ErrorCode};
use aqb_domain::content::{
    BankStatus, Category, KnowledgePoint, Question, QuestionBank, QuestionTag, QuestionVersion,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use tauri::{Manager, State};

use crate::commands::DesktopState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeletedPayload {
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedExport {
    pub filename: String,
}

fn content(application: &Application) -> Result<&ContentService, CommandError> {
    application.content().map_err(CommandError::from)
}

fn command_error(error: ContentError) -> CommandError {
    CommandError::from(AppError::from(error))
}

fn deleted() -> DeletedPayload {
    DeletedPayload { deleted: true }
}

pub async fn list_question_banks_for(
    application: &Application,
    status: Option<BankStatus>,
) -> Result<List<QuestionBank>, CommandError> {
    content(application)?
        .list_banks(status)
        .await
        .map_err(command_error)
}

pub async fn get_question_bank_for(
    application: &Application,
    id: &str,
) -> Result<QuestionBank, CommandError> {
    content(application)?
        .get_bank(id)
        .await
        .map_err(command_error)
}

pub async fn create_question_bank_for(
    application: &Application,
    request: CreateBank,
) -> Result<QuestionBank, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .create_bank(request)
        .await
        .map_err(command_error)
}

pub async fn update_question_bank_for(
    application: &Application,
    id: &str,
    request: UpdateBank,
) -> Result<QuestionBank, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .update_bank(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_question_bank_for(
    application: &Application,
    id: &str,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .delete_bank(id, expected_revision)
        .await
        .map_err(command_error)?;
    Ok(deleted())
}

pub async fn list_categories_for(
    application: &Application,
    filter: CategoryFilter,
) -> Result<List<Category>, CommandError> {
    content(application)?
        .list_categories(filter)
        .await
        .map_err(command_error)
}

pub async fn get_category_for(
    application: &Application,
    id: &str,
) -> Result<Category, CommandError> {
    content(application)?
        .get_category(id)
        .await
        .map_err(command_error)
}

pub async fn create_category_for(
    application: &Application,
    request: CreateCategory,
) -> Result<Category, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .create_category(request)
        .await
        .map_err(command_error)
}

pub async fn update_category_for(
    application: &Application,
    id: &str,
    request: UpdateCategory,
) -> Result<Category, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .update_category(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_category_for(
    application: &Application,
    id: &str,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .delete_category(id, expected_revision)
        .await
        .map_err(command_error)?;
    Ok(deleted())
}

pub async fn list_knowledge_points_for(
    application: &Application,
    filter: KnowledgePointFilter,
) -> Result<List<KnowledgePoint>, CommandError> {
    content(application)?
        .list_knowledge_points(filter)
        .await
        .map_err(command_error)
}

pub async fn get_knowledge_point_for(
    application: &Application,
    id: &str,
) -> Result<KnowledgePoint, CommandError> {
    content(application)?
        .get_knowledge_point(id)
        .await
        .map_err(command_error)
}

pub async fn create_knowledge_point_for(
    application: &Application,
    request: CreateKnowledgePoint,
) -> Result<KnowledgePoint, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .create_knowledge_point(request)
        .await
        .map_err(command_error)
}

pub async fn update_knowledge_point_for(
    application: &Application,
    id: &str,
    request: UpdateKnowledgePoint,
) -> Result<KnowledgePoint, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .update_knowledge_point(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_knowledge_point_for(
    application: &Application,
    id: &str,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .delete_knowledge_point(id, expected_revision)
        .await
        .map_err(command_error)?;
    Ok(deleted())
}

pub async fn merge_knowledge_points_for(
    application: &Application,
    source_id: &str,
    request: MergeKnowledgePoints,
) -> Result<KnowledgePoint, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .merge_knowledge_points(source_id, request)
        .await
        .map_err(command_error)
}

pub async fn list_tags_for(application: &Application) -> Result<List<QuestionTag>, CommandError> {
    content(application)?
        .list_tags()
        .await
        .map_err(command_error)
}

pub async fn get_tag_for(application: &Application, id: &str) -> Result<QuestionTag, CommandError> {
    content(application)?
        .get_tag(id)
        .await
        .map_err(command_error)
}

pub async fn create_tag_for(
    application: &Application,
    request: CreateTag,
) -> Result<QuestionTag, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .create_tag(request)
        .await
        .map_err(command_error)
}

pub async fn update_tag_for(
    application: &Application,
    id: &str,
    request: UpdateTag,
) -> Result<QuestionTag, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .update_tag(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_tag_for(
    application: &Application,
    id: &str,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .delete_tag(id, expected_revision)
        .await
        .map_err(command_error)?;
    Ok(deleted())
}

pub async fn list_questions_for(
    application: &Application,
    filter: QuestionFilter,
) -> Result<Page<Question>, CommandError> {
    content(application)?
        .list_questions(&filter)
        .await
        .map_err(command_error)
}

pub async fn get_question_for(
    application: &Application,
    id: &str,
) -> Result<Question, CommandError> {
    content(application)?
        .get_question(id)
        .await
        .map_err(command_error)
}

pub async fn create_question_for(
    application: &Application,
    request: CreateQuestion,
) -> Result<Question, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .create_question(request)
        .await
        .map_err(command_error)
}

pub async fn update_question_for(
    application: &Application,
    id: &str,
    request: UpdateQuestion,
) -> Result<Question, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .update_question(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_question_for(
    application: &Application,
    id: &str,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .delete_question(id, expected_revision)
        .await
        .map_err(command_error)?;
    Ok(deleted())
}

pub async fn restore_question_for(
    application: &Application,
    id: &str,
    expected_revision: i64,
) -> Result<Question, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .restore_question(id, expected_revision)
        .await
        .map_err(command_error)
}

pub async fn list_question_versions_for(
    application: &Application,
    id: &str,
) -> Result<List<QuestionVersion>, CommandError> {
    content(application)?
        .list_question_versions(id)
        .await
        .map_err(command_error)
}

pub async fn get_question_version_for(
    application: &Application,
    id: &str,
    version_no: i64,
) -> Result<QuestionVersion, CommandError> {
    content(application)?
        .get_question_version(id, version_no)
        .await
        .map_err(command_error)
}

pub async fn restore_question_version_for(
    application: &Application,
    id: &str,
    version_no: i64,
    expected_revision: i64,
) -> Result<Question, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .restore_question_version(id, version_no, expected_revision)
        .await
        .map_err(command_error)
}

pub async fn import_questions_for(
    application: &Application,
    request: ImportQuestions,
) -> Result<ImportReport, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .import_questions(request)
        .await
        .map_err(command_error)
}

pub async fn export_questions_for(
    application: &Application,
    request: ExportQuestions,
) -> Result<ExportFile, CommandError> {
    content(application)?
        .export_questions(request)
        .await
        .map_err(command_error)
}

pub fn validate_export_filename(filename: &str) -> Result<String, CommandError> {
    let filename = filename.trim();
    if filename.is_empty() {
        return Err(CommandError::new(
            ErrorCode::Validation,
            "导出文件名不能为空",
        ));
    }
    if filename == "." || filename == ".." {
        return Err(CommandError::new(ErrorCode::Validation, "导出文件名无效"));
    }
    if filename.contains('/') || filename.contains('\\') {
        return Err(CommandError::new(
            ErrorCode::Validation,
            "导出文件名不能包含路径分隔符",
        ));
    }
    if filename.chars().any(char::is_control) {
        return Err(CommandError::new(
            ErrorCode::Validation,
            "导出文件名不能包含控制字符",
        ));
    }
    if Path::new(filename)
        .file_name()
        .and_then(|name| name.to_str())
        != Some(filename)
    {
        return Err(CommandError::new(
            ErrorCode::Validation,
            "导出文件名必须是纯文件名",
        ));
    }
    Ok(filename.to_owned())
}

pub fn save_export_to_dir(
    directory: &Path,
    filename: &str,
    content_base64: &str,
) -> Result<SavedExport, CommandError> {
    let filename = validate_export_filename(filename)?;
    let bytes = STANDARD
        .decode(content_base64.trim())
        .map_err(|_| CommandError::new(ErrorCode::Validation, "导出文件内容不是有效 Base64"))?;
    save_export_bytes(directory, &filename, &bytes)
}

fn save_export_bytes(
    directory: &Path,
    filename: &str,
    bytes: &[u8],
) -> Result<SavedExport, CommandError> {
    fs::create_dir_all(directory).map_err(|error| {
        CommandError::new(ErrorCode::Internal, format!("创建下载目录失败: {error}"))
    })?;
    for index in 0..=9_999u32 {
        let candidate = export_filename_candidate(filename, index);
        let path = directory.join(&candidate);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(CommandError::new(
                        ErrorCode::Internal,
                        format!("保存导出文件失败: {error}"),
                    ));
                }
                return Ok(SavedExport {
                    filename: candidate,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(CommandError::new(
                    ErrorCode::Internal,
                    format!("保存导出文件失败: {error}"),
                ));
            }
        }
    }
    Err(CommandError::new(
        ErrorCode::Conflict,
        "无法生成不重名的导出文件名",
    ))
}

fn export_filename_candidate(filename: &str, index: u32) -> String {
    if index == 0 {
        return filename.to_owned();
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(filename);
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) => format!("{stem}-{index}.{extension}"),
        None => format!("{stem}-{index}"),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_question_banks(
    state: State<'_, DesktopState>,
    status: Option<BankStatus>,
) -> Result<List<QuestionBank>, CommandError> {
    list_question_banks_for(state.application(), status).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_question_bank(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<QuestionBank, CommandError> {
    get_question_bank_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_question_bank(
    state: State<'_, DesktopState>,
    request: CreateBank,
) -> Result<QuestionBank, CommandError> {
    create_question_bank_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_question_bank(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateBank,
) -> Result<QuestionBank, CommandError> {
    update_question_bank_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_question_bank(
    state: State<'_, DesktopState>,
    id: String,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    delete_question_bank_for(state.application(), &id, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_categories(
    state: State<'_, DesktopState>,
    filter: CategoryFilter,
) -> Result<List<Category>, CommandError> {
    list_categories_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_category(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<Category, CommandError> {
    get_category_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_category(
    state: State<'_, DesktopState>,
    request: CreateCategory,
) -> Result<Category, CommandError> {
    create_category_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_category(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateCategory,
) -> Result<Category, CommandError> {
    update_category_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_category(
    state: State<'_, DesktopState>,
    id: String,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    delete_category_for(state.application(), &id, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_knowledge_points(
    state: State<'_, DesktopState>,
    filter: KnowledgePointFilter,
) -> Result<List<KnowledgePoint>, CommandError> {
    list_knowledge_points_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_knowledge_point(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<KnowledgePoint, CommandError> {
    get_knowledge_point_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_knowledge_point(
    state: State<'_, DesktopState>,
    request: CreateKnowledgePoint,
) -> Result<KnowledgePoint, CommandError> {
    create_knowledge_point_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_knowledge_point(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateKnowledgePoint,
) -> Result<KnowledgePoint, CommandError> {
    update_knowledge_point_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_knowledge_point(
    state: State<'_, DesktopState>,
    id: String,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    delete_knowledge_point_for(state.application(), &id, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn merge_knowledge_points(
    state: State<'_, DesktopState>,
    source_id: String,
    request: MergeKnowledgePoints,
) -> Result<KnowledgePoint, CommandError> {
    merge_knowledge_points_for(state.application(), &source_id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_tags(state: State<'_, DesktopState>) -> Result<List<QuestionTag>, CommandError> {
    list_tags_for(state.application()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_tag(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<QuestionTag, CommandError> {
    get_tag_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_tag(
    state: State<'_, DesktopState>,
    request: CreateTag,
) -> Result<QuestionTag, CommandError> {
    create_tag_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_tag(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateTag,
) -> Result<QuestionTag, CommandError> {
    update_tag_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_tag(
    state: State<'_, DesktopState>,
    id: String,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    delete_tag_for(state.application(), &id, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_questions(
    state: State<'_, DesktopState>,
    filter: QuestionFilter,
) -> Result<Page<Question>, CommandError> {
    list_questions_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_question(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<Question, CommandError> {
    get_question_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_question(
    state: State<'_, DesktopState>,
    request: CreateQuestion,
) -> Result<Question, CommandError> {
    create_question_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_question(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateQuestion,
) -> Result<Question, CommandError> {
    update_question_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_question(
    state: State<'_, DesktopState>,
    id: String,
    expected_revision: i64,
) -> Result<DeletedPayload, CommandError> {
    delete_question_for(state.application(), &id, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn restore_question(
    state: State<'_, DesktopState>,
    id: String,
    expected_revision: i64,
) -> Result<Question, CommandError> {
    restore_question_for(state.application(), &id, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_question_versions(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<List<QuestionVersion>, CommandError> {
    list_question_versions_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_question_version(
    state: State<'_, DesktopState>,
    id: String,
    version_no: i64,
) -> Result<QuestionVersion, CommandError> {
    get_question_version_for(state.application(), &id, version_no).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn restore_question_version(
    state: State<'_, DesktopState>,
    id: String,
    version_no: i64,
    expected_revision: i64,
) -> Result<Question, CommandError> {
    restore_question_version_for(state.application(), &id, version_no, expected_revision).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_questions(
    state: State<'_, DesktopState>,
    request: ImportQuestions,
) -> Result<ImportReport, CommandError> {
    import_questions_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_questions(
    state: State<'_, DesktopState>,
    request: ExportQuestions,
) -> Result<ExportFile, CommandError> {
    export_questions_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_question_export(
    app: tauri::AppHandle,
    filename: String,
    content_base64: String,
) -> Result<SavedExport, CommandError> {
    let directory = app.path().download_dir().map_err(|error| {
        CommandError::new(ErrorCode::Unavailable, format!("无法定位下载目录: {error}"))
    })?;
    save_export_to_dir(&directory, &filename, &content_base64)
}
