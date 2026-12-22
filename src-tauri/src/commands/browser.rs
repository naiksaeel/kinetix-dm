use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

use crate::browser_bridge::protocol::{BrowserDownloadPayload, BrowserHostStatus};
use crate::browser_bridge::registry::{
    query_browser_host_status, register_native_host, unregister_native_host,
};
use crate::models::AppState;

fn resolve_app_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("Failed to resolve app data directory: {e}"))
}

#[tauri::command]
pub async fn get_browser_host_status(app: AppHandle) -> Result<BrowserHostStatus, String> {
    let dir = resolve_app_data_dir(&app)?;
    Ok(query_browser_host_status(&dir, None))
}

#[tauri::command]
pub async fn register_browser_host(
    app: AppHandle,
    extension_id: String,
    host_path: Option<String>,
) -> Result<BrowserHostStatus, String> {
    let dir = resolve_app_data_dir(&app)?;
    let exe_path = host_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(crate::browser_bridge::registry::default_host_binary_path);
    register_native_host(&dir, &exe_path, &extension_id)
}

#[tauri::command]
pub async fn unregister_browser_host(app: AppHandle) -> Result<BrowserHostStatus, String> {
    let dir = resolve_app_data_dir(&app)?;
    unregister_native_host(&dir)
}

#[tauri::command]
pub async fn take_pending_browser_downloads(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<BrowserDownloadPayload>, String> {
    Ok(state.take_pending_browser_downloads())
}
