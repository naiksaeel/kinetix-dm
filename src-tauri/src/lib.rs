pub mod browser_bridge;
pub mod clipboard;
pub mod commands;
pub mod db;
pub mod engine;
pub mod models;
pub mod queue;
pub mod tray;

use std::sync::Arc;

use db::Database;
use models::AppState;
use tauri::{Manager, RunEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_state = match app.path().app_data_dir() {
                Ok(dir) => {
                    let db_path = dir.join("kinetixdm.db");
                    match Database::open_path(&db_path) {
                        Ok(db) => match AppState::from_database(Arc::new(db)) {
                            Ok(state) => state,
                            Err(err) => {
                                eprintln!(
                                    "Failed to load persisted state from {}: {err}",
                                    db_path.display()
                                );
                                AppState::new()
                            }
                        },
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

            let state_arc = Arc::new(app_state);
            app.manage(Arc::clone(&state_arc));
            if let Ok(app_data_dir) = app.path().app_data_dir() {
                match browser_bridge::server::spawn_bridge_server(
                    app.handle().clone(),
                    Arc::clone(&state_arc),
                    app_data_dir,
                ) {
                    Ok(guard) => {
                        app.manage(guard);
                    }
                    Err(err) => {
                        eprintln!("Failed to start browser bridge server: {err}");
                    }
                }
            }
            tray::setup_tray(app)?;
            clipboard::spawn_clipboard_watcher(app.handle().clone(), state_arc);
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
            commands::browser::get_browser_host_status,
            commands::browser::register_browser_host,
            commands::browser::unregister_browser_host,
            commands::browser::take_pending_browser_downloads,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if let Some(state) = app_handle.try_state::<Arc<AppState>>() {
                let prevent = tray::should_prevent_exit(
                    code,
                    state.is_exiting(),
                    state.should_minimize_to_tray(),
                );
                if prevent {
                    api.prevent_exit();
                }
            }
        }
    });
}
