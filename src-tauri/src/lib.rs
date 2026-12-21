pub mod commands;
pub mod db;
pub mod engine;
pub mod models;
pub mod queue;

use std::sync::Arc;

use db::Database;
use models::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_state = match app.path().app_data_dir() {
                Ok(dir) => {
                    let db_path = dir.join("kinetixdm.db");
                    match Database::open_path(&db_path) {
                        Ok(db) => AppState::from_database(Arc::new(db))
                            .unwrap_or_else(|_| AppState::new()),
                        Err(err) => {
                            eprintln!("Failed to open SQLite DB at {}: {err}", db_path.display());
                            AppState::new()
                        }
                    }
                }
                Err(err) => {
                    eprintln!("Failed to resolve app_data_dir: {err}");
                    AppState::new()
                }
            };

            app.manage(Arc::new(app_state));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::downloads::list_downloads,
            commands::downloads::add_download,
            commands::downloads::pause_download,
            commands::downloads::resume_download,
            commands::downloads::remove_download,
            commands::downloads::open_download_folder,
            commands::downloads::open_downloaded_file,
            commands::settings::get_settings,
            commands::settings::update_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
