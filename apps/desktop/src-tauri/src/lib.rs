//! Tauri desktop adapter. No localhost HTTP server is started in this mode.

pub mod commands;

use std::sync::Arc;

use aqb_application::Application;
use commands::DesktopState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(DesktopState::new(Arc::new(Application::new())))
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::health
        ])
        .run(tauri::generate_context!())
        .expect("error while running AQB Next desktop");
}
