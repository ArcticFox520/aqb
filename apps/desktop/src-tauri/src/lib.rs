//! Tauri desktop adapter. No localhost HTTP server is started in this mode.

pub mod commands;

use std::path::Path;
use std::sync::Arc;

use aqb_application::Application;
use aqb_infrastructure::{DataPaths, Database, StorageError};
use commands::DesktopState;
use tauri::Manager;

/// Bootstrap the desktop state from its own app-data directory.
pub fn initialize_desktop_state(root: &Path) -> Result<DesktopState, StorageError> {
    let paths = DataPaths::new(root);
    paths.ensure()?;
    let database = tauri::async_runtime::block_on(async {
        let database = Database::connect(&paths.database_path()).await?;
        database.migrate().await?;
        Ok::<_, StorageError>(database)
    })?;
    Ok(DesktopState::new(Arc::new(Application::with_storage(
        Arc::new(database),
    ))))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            let state = initialize_desktop_state(&root)?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::health
        ])
        .run(tauri::generate_context!())
        .expect("error while running AQB Next desktop");
}
