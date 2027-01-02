//! Tauri desktop adapter. No localhost HTTP server is started in this mode.

pub mod commands;
pub mod commands_ai;
pub mod commands_backups;
pub mod commands_content;
pub mod commands_documents;
pub mod commands_jobs;
pub mod commands_learning;
pub mod commands_settings;
pub mod commands_transfers;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use aqb_infrastructure::bootstrap::{bootstrap_runtime_with_runtime_info, AppRuntime};
use aqb_infrastructure::{DataPaths, Database, StorageError};
use commands::DesktopState;
use tauri::Manager;

/// Bootstrap the desktop state from its own app-data directory.
pub fn initialize_desktop_runtime(root: &Path) -> Result<AppRuntime, StorageError> {
    let paths = DataPaths::new(root);
    tauri::async_runtime::block_on(bootstrap_runtime_with_runtime_info(
        paths, "desktop", "loopback",
    ))
}

/// Bootstrap only the desktop state (commands/tests that do not start a worker).
pub fn initialize_desktop_state(root: &Path) -> Result<DesktopState, StorageError> {
    let runtime = initialize_desktop_runtime(root)?;
    let lock = runtime.data_root_lock.clone();
    Ok(DesktopState::new_with_lock(runtime.application, lock))
}

/// Owns desktop background tasks and shuts them down before the database closes.
pub struct DesktopBackground {
    shutdown: tokio::sync::watch::Sender<bool>,
    database: Database,
    tasks: tokio::sync::Mutex<Vec<tauri::async_runtime::JoinHandle<()>>>,
    stopped: AtomicBool,
}

impl DesktopBackground {
    pub fn start(runtime: &AppRuntime) -> Self {
        let worker = runtime.worker.clone();
        let worker_shutdown = runtime.shutdown_receiver();
        let worker_task = tauri::async_runtime::spawn(async move {
            worker.run_with_shutdown(worker_shutdown).await;
        });
        let sweeper = runtime.sweeper.clone();
        let sweeper_shutdown = runtime.shutdown_receiver();
        let sweeper_task = tauri::async_runtime::spawn(async move {
            sweeper.run_with_shutdown(sweeper_shutdown).await;
        });
        let scheduler = runtime.backup_scheduler.as_ref().clone();
        let scheduler_shutdown = runtime.shutdown_receiver();
        let scheduler_task = tauri::async_runtime::spawn(async move {
            scheduler.run_with_shutdown(scheduler_shutdown).await;
        });
        Self {
            shutdown: runtime.shutdown_sender(),
            database: runtime.database.clone(),
            tasks: tokio::sync::Mutex::new(vec![worker_task, sweeper_task, scheduler_task]),
            stopped: AtomicBool::new(false),
        }
    }

    /// Signal all background loops, wait for them to finish current work and
    /// close the SQLite pool exactly once.
    pub async fn shutdown(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.shutdown.send(true);
        let mut tasks = self.tasks.lock().await;
        for task in tasks.drain(..) {
            let _ = task.await;
        }
        self.database.pool().close().await;
    }
}

/// Resolve the portable desktop root when `portable.flag` is present and no
/// explicit `AQB_NEXT_DATA_DIR` override is configured.
fn portable_desktop_root() -> Option<std::path::PathBuf> {
    let explicit_data_dir = std::env::var("AQB_NEXT_DATA_DIR")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .is_some();
    if explicit_data_dir {
        return None;
    }
    let executable_dir = aqb_infrastructure::portable::executable_dir()?;
    aqb_infrastructure::portable::portable_data_root(&executable_dir, "desktop")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    if let Some(root) = portable_desktop_root() {
        // Keep Tauri/WebKit/WebView2 state (localStorage, caches, HSTS, etc.)
        // inside the portable directory. AppDirectoriesOverride is honored by
        // Tauri for app_local_data_dir on Windows and Linux; using a dedicated
        // `webview` subdirectory keeps it separate from the app database.
        let _ = std::fs::create_dir_all(&root);
        context.config_mut().app.app_directories_override =
            Some(tauri::utils::config::AppDirectoriesOverride::Directories(
                tauri::utils::config::AppDirectoryOverrides {
                    config: Some(root.join("config")),
                    data: Some(root.clone()),
                    local_data: Some(root.join("webview")),
                    cache: Some(root.join("cache")),
                    log: Some(root.join("logs")),
                },
            ));
    }
    tauri::Builder::default()
        .setup(|app| {
            let default_root = app.path().app_data_dir()?;
            let root = aqb_infrastructure::portable::desktop_data_root(default_root);
            let runtime = initialize_desktop_runtime(&root)?;
            let background = DesktopBackground::start(&runtime);
            let lock = runtime.data_root_lock.clone();
            app.manage(DesktopState::new_with_lock(
                runtime.application.clone(),
                lock,
            ));
            app.manage(background);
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
            commands_ai::list_question_reviews,
            commands_learning::practice_preview,
            commands_learning::practice_create,
            commands_learning::practice_list_sessions,
            commands_learning::practice_get_session,
            commands_learning::practice_save_answer,
            commands_learning::practice_submit,
            commands_learning::practice_pause,
            commands_learning::practice_resume,
            commands_learning::practice_finish,
            commands_learning::practice_upload_attachments,
            commands_learning::practice_reorder_attachments,
            commands_learning::practice_process_attachment,
            commands_learning::practice_delete_attachment,
            commands_learning::learning_attachment_content,
            commands_learning::practice_trigger_recognition,
            commands_learning::practice_confirm_recognition,
            commands_learning::practice_recognition_capabilities,
            commands_learning::grading_list,
            commands_learning::grading_get,
            commands_learning::grading_confirm,
            commands_learning::grading_adjust,
            commands_learning::grading_reject,
            commands_learning::grading_regrade,
            commands_learning::grading_batch_confirm,
            commands_learning::mistakes_list,
            commands_learning::mistake_update,
            commands_learning::favorites_list,
            commands_learning::favorite_create,
            commands_learning::favorite_update,
            commands_learning::reviews_list,
            commands_learning::review_summary,
            commands_learning::review_get,
            commands_learning::review_events,
            commands_learning::reviews_events_all,
            commands_learning::review_pause,
            commands_learning::review_resume,
            commands_learning::review_master,
            commands_learning::review_reopen,
            commands_learning::review_create_session,
            commands_learning::exams_list,
            commands_learning::exam_get,
            commands_learning::exam_create,
            commands_learning::exam_update,
            commands_learning::exam_archive,
            commands_learning::exam_restore,
            commands_learning::exam_publish,
            commands_learning::exam_start_attempt,
            commands_learning::exam_list_attempts,
            commands_learning::exam_get_attempt,
            commands_learning::exam_submit_attempt,
            commands_learning::statistics_overview,
            commands_learning::statistics_trends,
            commands_learning::statistics_knowledge_points,
            commands_learning::statistics_mistakes,
            commands_learning::statistics_rebuild,
            commands_learning::learning_settings_get,
            commands_learning::favorite_delete,
            commands_learning::learning_settings_update,
            commands_settings::settings_get,
            commands_settings::settings_update,
            commands_settings::settings_update_batch,
            commands_settings::settings_audit,
            commands_backups::backup_list,
            commands_backups::backup_create,
            commands_backups::backup_get,
            commands_backups::backup_delete,
            commands_backups::backup_restore,
            commands_backups::backup_restore_status,
            commands_backups::backup_download,
            commands_transfers::create_import_job,
            commands_transfers::create_export_job,
            commands_transfers::list_exports,
            commands_transfers::get_export,
            commands_transfers::delete_export,
            commands_transfers::download_export,
        ])
        .build(context)
        .expect("error while building AQB Next desktop")
        .run(|app_handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                if let Some(background) = app_handle.try_state::<DesktopBackground>() {
                    tauri::async_runtime::block_on(background.shutdown());
                }
            }
        });
}
