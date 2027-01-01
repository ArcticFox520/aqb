//! Tauri desktop adapter. No localhost HTTP server is started in this mode.

pub mod commands;
pub mod commands_content;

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
            commands_content::save_question_export
        ])
        .run(tauri::generate_context!())
        .expect("error while running AQB Next desktop");
}
