use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::engine::{build_segments, probe_url, spawn_download_task};
use crate::models::{AddDownloadRequest, AppState, DownloadStatus, DownloadTask, FileCategory};

fn infer_filename(url_str: &str, requested: Option<&str>) -> String {
    if let Some(name) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_string();
    }
    if let Ok(parsed) = Url::parse(url_str) {
        if let Some(segments) = parsed.path_segments() {
            if let Some(last) = segments.last().filter(|s| !s.is_empty()) {
                return last.to_string();
            }
        }
    }
    "download.bin".to_string()
}

#[tauri::command]
pub async fn list_downloads(state: State<'_, Arc<AppState>>) -> Result<Vec<DownloadTask>, String> {
    let tasks = state.tasks.read().await;
    Ok(tasks.clone())
}

#[tauri::command]
pub async fn add_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request: AddDownloadRequest,
) -> Result<DownloadTask, String> {
    let parsed = Url::parse(request.url.trim()).map_err(|_| "Invalid download URL".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http:// and https:// URLs are supported".to_string());
    }

    let settings = state.settings.read().await.clone();
    let filename = infer_filename(parsed.as_str(), request.filename.as_deref());
    let save_dir = request
        .save_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or(settings.default_save_dir);
    let requested_conns = request
        .connections
        .unwrap_or(settings.default_connections)
        .clamp(1, 16);

    let probe = probe_url(&state.client, parsed.as_str()).await?;
    let segments = build_segments(probe.total_bytes, requested_conns, probe.supports_ranges);
    let connections = segments.len();

    let id = state.next_task_id();
    let created_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string());

    let task = DownloadTask {
        id: id.clone(),
        url: parsed.to_string(),
        filename: filename.clone(),
        save_dir,
        category: FileCategory::from_filename(&filename),
        total_bytes: probe.total_bytes,
        downloaded_bytes: 0,
        speed_bps: 0.0,
        eta_seconds: None,
        status: DownloadStatus::Queued,
        supports_ranges: probe.supports_ranges,
        connections,
        segments,
        error_message: None,
        created_at,
    };

    {
        let mut tasks = state.tasks.write().await;
        tasks.insert(0, task.clone());
    }

    spawn_download_task(app, Arc::clone(state.inner()), id);
    Ok(task)
}

#[tauri::command]
pub async fn pause_download(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let tokens = state.cancel_tokens.read().await;
    if let Some(tx) = tokens.get(&id) {
        let _ = tx.send(true);
    }
    Ok(())
}

#[tauri::command]
pub async fn resume_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let can_resume = {
        let tasks = state.tasks.read().await;
        tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| matches!(t.status, DownloadStatus::Paused | DownloadStatus::Error))
            .unwrap_or(false)
    };
    if can_resume {
        spawn_download_task(app, Arc::clone(state.inner()), id);
    }
    Ok(())
}

#[tauri::command]
pub async fn remove_download(
    state: State<'_, Arc<AppState>>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    {
        let tokens = state.cancel_tokens.read().await;
        if let Some(tx) = tokens.get(&id) {
            let _ = tx.send(true);
        }
    }

    let removed = {
        let mut tasks = state.tasks.write().await;
        let idx = tasks.iter().position(|t| t.id == id);
        idx.map(|i| tasks.remove(i))
    };

    if delete_file {
        if let Some(task) = removed {
            let final_path = PathBuf::from(&task.save_dir).join(&task.filename);
            let part_path = PathBuf::from(format!("{}.part", final_path.display()));
            let _ = tokio::fs::remove_file(part_path).await;
            let _ = tokio::fs::remove_file(final_path).await;
        }
    }

    Ok(())
}

fn resolve_save_dir(save_dir: &str) -> Result<PathBuf, String> {
    let dir = PathBuf::from(save_dir.trim());
    if dir.is_absolute() {
        Ok(dir)
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(dir))
            .map_err(|e| format!("Cannot resolve directory: {e}"))
    }
}

#[tauri::command]
pub async fn open_download_folder(
    app: AppHandle,
    save_dir: String,
    filename: Option<String>,
) -> Result<(), String> {
    let abs_dir = resolve_save_dir(&save_dir)?;

    if let Some(name) = filename.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let file_path = abs_dir.join(name);
        if file_path.exists() {
            return app
                .opener()
                .reveal_item_in_dir(&file_path)
                .map_err(|e| format!("Failed to reveal file in folder: {e}"));
        }
    }

    app.opener()
        .open_path(abs_dir.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("Failed to open folder: {e}"))
}

#[tauri::command]
pub async fn open_downloaded_file(
    app: AppHandle,
    save_dir: String,
    filename: String,
) -> Result<(), String> {
    let abs_dir = resolve_save_dir(&save_dir)?;
    let file_path = abs_dir.join(filename.trim());
    app.opener()
        .open_path(file_path.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("Failed to open file: {e}"))
}
