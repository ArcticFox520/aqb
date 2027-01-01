//! Tauri desktop adapter. No localhost HTTP server is started in this mode.

pub mod commands;
pub mod commands_ai;
pub mod commands_content;
pub mod commands_documents;
pub mod commands_jobs;

use std::path::Path;

use aqb_infrastructure::bootstrap::{build_application, AppRuntime};
use aqb_infrastructure::{DataPaths, Database, StorageError};
use commands::DesktopState;
use tauri::Manager;

/// Bootstrap the desktop state from its own app-data directory.
pub fn initialize_desktop_runtime(root: &Path) -> Result<AppRuntime, StorageError> {
    let paths = DataPaths::new(root);
    paths.ensure()?;
    tauri::async_runtime::block_on(async move {
        let database = Database::connect(&paths.database_path()).await?;
        database.migrate().await?;
        build_application(paths, database).await
    })
}

/// Bootstrap only the desktop state (commands/tests that do not start a worker).
pub fn initialize_desktop_state(root: &Path) -> Result<DesktopState, StorageError> {
    let runtime = initialize_desktop_runtime(root)?;
    Ok(DesktopState::new(runtime.application))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            let runtime = initialize_desktop_runtime(&root)?;
            let worker = runtime.worker.clone();
            tauri::async_runtime::spawn(async move {
                worker.run().await;
            });
            app.manage(DesktopState::new(runtime.application));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::health,
            commands_content::list_question_banks,
            commands_content::get_question_bank,
            commands_content::create_question_bank,
            commands_content::update_question_bank,
            commands_content::delete_question_bank,
            commands_content::list_categories,
            commands_content::get_category,
            commands_content::create_category,
            commands_content::update_category,
            commands_content::delete_category,
            commands_content::list_knowledge_points,
            commands_content::get_knowledge_point,
            commands_content::create_knowledge_point,
            commands_content::update_knowledge_point,
            commands_content::delete_knowledge_point,
            commands_content::merge_knowledge_points,
            commands_content::list_tags,
            commands_content::get_tag,
            commands_content::create_tag,
            commands_content::update_tag,
            commands_content::delete_tag,
            commands_content::list_questions,
            commands_content::get_question,
            commands_content::create_question,
            commands_content::update_question,
            commands_content::delete_question,
            commands_content::restore_question,
            commands_content::list_question_versions,
            commands_content::get_question_version,
            commands_content::restore_question_version,
            commands_content::import_questions,
            commands_content::export_questions,
            commands_content::save_question_export,
            commands_documents::list_documents,
            commands_documents::get_document,
            commands_documents::create_document,
            commands_documents::delete_document,
            commands_documents::parse_document,
            commands_documents::ocr_document,
            commands_documents::list_document_pages,
            commands_documents::get_document_page,
            commands_documents::document_capabilities,
            commands_jobs::list_jobs,
            commands_jobs::get_job,
            commands_jobs::list_job_logs,
            commands_jobs::cancel_job,
            commands_ai::list_ai_providers,
            commands_ai::get_ai_provider,
            commands_ai::create_ai_provider,
            commands_ai::update_ai_provider,
            commands_ai::delete_ai_provider,
            commands_ai::test_ai_provider,
            commands_ai::list_ai_models,
            commands_ai::get_ai_model,
            commands_ai::create_ai_model,
            commands_ai::update_ai_model,
            commands_ai::delete_ai_model,
            commands_ai::get_ai_bindings,
            commands_ai::set_ai_bindings,
            commands_ai::list_ai_usage,
            commands_ai::create_knowledge_extraction,
            commands_ai::create_generation,
            commands_ai::list_generations,
            commands_ai::get_generation,
            commands_ai::confirm_generation,
            commands_ai::reject_generation,
            commands_ai::review_question,
            commands_ai::list_question_reviews
        ])
        .run(tauri::generate_context!())
        .expect("error while running AQB Next desktop");
}
