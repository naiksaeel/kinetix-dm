use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::engine::checksum::normalize_sha256;
use crate::engine::{
    build_segments, emit_task, enqueue_download_task, part_file_path, probe_url_with_headers,
    sanitize_filename, sanitize_request_headers, split_filename_stem_ext,
};
use crate::models::{AddDownloadRequest, AppState, DownloadStatus, DownloadTask, FileCategory};

fn resolve_download_filename(url_str: &str, requested: Option<&str>, probed: Option<&str>) -> String {
    if let Some(name) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return sanitize_filename(name);
    }
    if let Some(name) = probed.map(str::trim).filter(|s| !s.is_empty()) {
        return sanitize_filename(name);
    }
    if let Ok(parsed) = Url::parse(url_str) {
        if let Some(segments) = parsed.path_segments() {
            if let Some(last) = segments.rev().find(|s| !s.trim().is_empty()) {
                return sanitize_filename(last);
            }
        }
    }
    "download.bin".to_string()
}

fn allocate_unique_filename(
    save_dir: &str,
    desired: &str,
    existing_tasks: &[DownloadTask],
) -> String {
    let dir_path = Path::new(save_dir);
    let is_taken = |candidate: &str| -> bool {
        let in_tasks = existing_tasks.iter().any(|t| {
            t.status != DownloadStatus::Completed
                && t.save_dir.eq_ignore_ascii_case(save_dir)
                && t.filename.eq_ignore_ascii_case(candidate)
        });
        in_tasks
            || dir_path.join(candidate).exists()
            || part_file_path(save_dir, candidate).exists()
    };

    if !is_taken(desired) {
        return desired.to_string();
    }

    let (stem, ext) = split_filename_stem_ext(desired);
    for idx in 1u32..10_000 {
        let candidate = match ext {
            Some(ext) => format!("{stem} ({idx}).{ext}"),
            None => format!("{stem} ({idx})"),
        };
        if !is_taken(&candidate) {
            return candidate;
        }
    }

    desired.to_string()
}

#[tauri::command]
pub async fn list_downloads(state: State<'_, Arc<AppState>>) -> Result<Vec<DownloadTask>, String> {
    let tasks = state.tasks.read().await;
    Ok(tasks.clone())
}

pub async fn create_and_enqueue_download(
    app: Option<AppHandle>,
    state: Arc<AppState>,
    request: AddDownloadRequest,
) -> Result<DownloadTask, String> {
    let parsed = Url::parse(request.url.trim()).map_err(|_| "Invalid download URL".to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http:// and https:// URLs are supported".to_string());
    }
    let sha256_expected = normalize_sha256(request.sha256_expected.as_deref())?;

    let settings = state.settings.read().await.clone();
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

    let mut request_headers = sanitize_request_headers(request.request_headers.as_ref());
    let probe =
        probe_url_with_headers(&state.client, parsed.as_str(), request_headers.as_ref()).await?;
    if let Some(referer) = probe.suggested_referer.as_deref() {
        let headers = request_headers.get_or_insert_with(Default::default);
        headers
            .entry("referer".to_string())
            .or_insert_with(|| referer.to_string());
    }
    let base_filename = resolve_download_filename(
        parsed.as_str(),
        request.filename.as_deref(),
        probe.suggested_filename.as_deref(),
    );
    let segments = build_segments(probe.total_bytes, requested_conns, probe.supports_ranges);
    let connections = segments.len();

    let id = state.next_task_id();
    let created_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string());

    let (task, run_id) = {
        let mut tasks = state.tasks.write().await;
        let filename = allocate_unique_filename(&save_dir, &base_filename, &tasks);
        let task = DownloadTask {
            id: id.clone(),
            url: parsed.to_string(),
            final_url: probe.final_url,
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
            requested_connections: Some(requested_conns),
            speed_limit_bps: request.speed_limit_bps.filter(|&bps| bps > 0),
            sha256_expected,
            request_headers,
            segments,
            etag: probe.etag,
            last_modified: probe.last_modified,
            error_message: None,
            created_at,
        };
        tasks.insert(0, task.clone());
        let run_id = state.claim_run_id(&id);
        (task, run_id)
    };

    if let Err(err) = state.db.upsert_task_async(task.clone()).await {
        rollback_unpersisted_task(&state, &id).await;
        return Err(err);
    }
    enqueue_download_task(app, state, id, run_id).await;
    Ok(task)
}

async fn rollback_unpersisted_task(state: &AppState, id: &str) {
    state.clear_run_id(id);
    let mut tasks = state.tasks.write().await;
    tasks.retain(|t| t.id != id);
}

#[tauri::command]
pub async fn add_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request: AddDownloadRequest,
) -> Result<DownloadTask, String> {
    create_and_enqueue_download(Some(app), Arc::clone(state.inner()), request).await
}

pub async fn pause_download_with_app(
    app: Option<AppHandle>,
    state: &Arc<AppState>,
    id: &str,
) -> Result<(), String> {
    let had_active_token = {
        let tokens = state.cancel_tokens.read().await;
        if let Some(control) = tokens.get(id) {
            let _ = control.cancel_tx.send(true);
            true
        } else {
            false
        }
    };

    if had_active_token {
        return Ok(());
    }

    let paused_snapshot = {
        let mut tasks = state.tasks.write().await;
        if let Some(task) = tasks
            .iter_mut()
            .find(|t| t.id == id && t.status == DownloadStatus::Queued)
        {
            state.queue.remove_pending(id);
            state.clear_run_id(id);
            task.status = DownloadStatus::Paused;
            task.speed_bps = 0.0;
            task.eta_seconds = None;
            for seg in &mut task.segments {
                if seg.status != DownloadStatus::Completed {
                    seg.status = DownloadStatus::Paused;
                }
            }
            Some(task.clone())
        } else {
            None
        }
    };

    // Guard against a concurrent promotion that inserted a token right before clear_run_id.
    {
        let tokens = state.cancel_tokens.read().await;
        if let Some(control) = tokens.get(id) {
            let _ = control.cancel_tx.send(true);
        }
    }

    if let Some(task) = paused_snapshot {
        let _ = state.db.update_task_if_exists_async(task.clone()).await;
        emit_task(app.as_ref(), &task);
    }

    Ok(())
}

pub async fn pause_download_by_id(state: &Arc<AppState>, id: &str) -> Result<(), String> {
    pause_download_with_app(None, state, id).await
}

#[tauri::command]
pub async fn pause_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    pause_download_with_app(Some(app), state.inner(), &id).await
}

pub async fn pause_all_downloads(app: Option<AppHandle>, state: Arc<AppState>) -> usize {
    let ids: Vec<String> = {
        let tasks = state.tasks.read().await;
        tasks
            .iter()
            .filter(|t| matches!(t.status, DownloadStatus::Downloading | DownloadStatus::Queued))
            .map(|t| t.id.clone())
            .collect()
    };
    for id in &ids {
        let _ = pause_download_with_app(app.clone(), &state, id).await;
    }
    ids.len()
}

pub async fn resume_all_downloads(app: Option<AppHandle>, state: Arc<AppState>) -> usize {
    // Resume oldest-first because `tasks` stores newest downloads at index 0.
    let ids: Vec<String> = {
        let tasks = state.tasks.read().await;
        tasks
            .iter()
            .rev()
            .filter(|t| matches!(t.status, DownloadStatus::Paused | DownloadStatus::Error))
            .map(|t| t.id.clone())
            .collect()
    };
    let mut resumed = 0usize;
    for id in ids {
        if resume_download_by_id(app.clone(), Arc::clone(&state), id)
            .await
            .unwrap_or(false)
        {
            resumed += 1;
        }
    }
    resumed
}

fn try_mark_task_for_resume(tasks: &mut [DownloadTask], id: &str) -> Option<DownloadTask> {
    let task = tasks
        .iter_mut()
        .find(|t| t.id == id && matches!(t.status, DownloadStatus::Paused | DownloadStatus::Error))?;
    task.status = DownloadStatus::Queued;
    task.error_message = None;
    Some(task.clone())
}

pub async fn resume_download_by_id(
    app: Option<AppHandle>,
    state: Arc<AppState>,
    id: String,
) -> Result<bool, String> {
    let resume_plan = {
        let mut tasks = state.tasks.write().await;
        try_mark_task_for_resume(&mut tasks, &id).map(|task| {
            let run_id = state.claim_run_id(&id);
            (task, run_id)
        })
    };
    if let Some((task, run_id)) = resume_plan {
        let prior_done_rx = {
            let tokens = state.cancel_tokens.read().await;
            tokens
                .get(&id)
                .filter(|control| control.run_id != run_id)
                .map(|control| control.done_rx.clone())
        };
        if let Some(mut done_rx) = prior_done_rx {
            wait_for_task_shutdown(&mut done_rx).await;
        }
        if !state.is_current_run(&id, run_id) {
            return Ok(false);
        }
        let _ = state.db.update_task_if_exists_async(task).await;
        enqueue_download_task(app, state, id, run_id).await;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn resume_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let _ = resume_download_by_id(Some(app), Arc::clone(state.inner()), id).await?;
    Ok(())
}

async fn wait_for_task_shutdown(done_rx: &mut tokio::sync::watch::Receiver<bool>) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    while !*done_rx.borrow_and_update() {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, done_rx.changed()).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) | Err(_) => break,
        }
    }
}

fn files_to_delete_on_remove(task: &DownloadTask, finalized_filename: Option<&str>) -> Vec<PathBuf> {
    let mut paths = vec![part_file_path(&task.save_dir, &task.filename)];
    if let Some(name) = finalized_filename.map(str::trim).filter(|s| !s.is_empty()) {
        paths.push(PathBuf::from(&task.save_dir).join(name));
    } else if task.status == DownloadStatus::Completed {
        paths.push(PathBuf::from(&task.save_dir).join(&task.filename));
    }
    paths
}

pub async fn remove_download_by_id(
    state: &Arc<AppState>,
    id: &str,
    delete_file: bool,
) -> Result<(), String> {
    let active_control = {
        let tokens = state.cancel_tokens.read().await;
        tokens.get(id).map(|control| {
            let _ = control.cancel_tx.send(true);
            (
                control.done_rx.clone(),
                Arc::clone(&control.finalized_filename),
            )
        })
    };

    state.clear_run_id(id);
    state.queue.remove_pending(id);

    let removed = {
        let mut tasks = state.tasks.write().await;
        let idx = tasks.iter().position(|t| t.id == id);
        idx.map(|i| tasks.remove(i))
    };

    state.db.delete_task_async(id.to_string()).await?;

    let mut finalized_name = None;
    if let Some((mut rx, finalized_slot)) = active_control {
        wait_for_task_shutdown(&mut rx).await;
        finalized_name = finalized_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
    }

    if delete_file {
        if let Some(task) = removed {
            for path in files_to_delete_on_remove(&task, finalized_name.as_deref()) {
                remove_file_with_retry(&path).await;
            }
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn remove_download(
    state: State<'_, Arc<AppState>>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    remove_download_by_id(state.inner(), &id, delete_file).await
}

async fn remove_file_with_retry(path: &Path) {
    for _ in 0..10 {
        match tokio::fs::remove_file(path).await {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
        }
    }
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

fn resolve_child_file_path(save_dir: &Path, filename: &str) -> Result<PathBuf, String> {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return Err("Filename cannot be empty".to_string());
    }
    let has_separator = trimmed.contains(['/', '\\']);
    let mut components = Path::new(trimmed).components();
    let is_single_normal = matches!(components.next(), Some(std::path::Component::Normal(_)))
        && components.next().is_none();
    if has_separator || !is_single_normal {
        return Err(
            "Invalid filename: must be a single file name inside the save directory".to_string(),
        );
    }
    Ok(save_dir.join(trimmed))
}

#[tauri::command]
pub async fn open_download_folder(
    app: AppHandle,
    save_dir: String,
    filename: Option<String>,
) -> Result<(), String> {
    let abs_dir = resolve_save_dir(&save_dir)?;

    if let Some(name) = filename.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let file_path = resolve_child_file_path(&abs_dir, name)?;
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
    let file_path = resolve_child_file_path(&abs_dir, &filename)?;
    app.opener()
        .open_path(file_path.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("Failed to open file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::{
        allocate_unique_filename, files_to_delete_on_remove, resolve_child_file_path,
        resolve_download_filename, try_mark_task_for_resume,
    };
    use crate::models::{DownloadStatus, DownloadTask, FileCategory};
    use std::path::PathBuf;

    #[test]
    fn resolve_filename_prefers_requested_then_probed_then_decoded_url() {
        assert_eq!(
            resolve_download_filename(
                "https://example.com/a%20b.zip",
                Some("../custom:name.zip"),
                Some("server.zip")
            ),
            "custom_name.zip"
        );
        assert_eq!(
            resolve_download_filename(
                "https://example.com/a%20b.zip",
                None,
                Some("server%20file.zip")
            ),
            "server file.zip"
        );
        assert_eq!(
            resolve_download_filename("https://example.com/path/my%20archive.tar.gz?dl=1", None, None),
            "my archive.tar.gz"
        );
    }

    #[test]
    fn allocate_unique_filename_avoids_colliding_with_active_tasks() {
        let existing = vec![DownloadTask {
            id: "dl-1".to_string(),
            url: "https://example.com/archive.zip".to_string(),
            final_url: None,
            filename: "archive.zip".to_string(),
            save_dir: "nonexistent_test_dir_kinetix".to_string(),
            category: FileCategory::Compressed,
            total_bytes: None,
            downloaded_bytes: 0,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 8,
            requested_connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: vec![],
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        }];

        assert_eq!(
            allocate_unique_filename("nonexistent_test_dir_kinetix", "Archive.zip", &existing),
            "Archive (1).zip"
        );
    }

    #[test]
    fn try_mark_task_for_resume_prevents_double_spawn() {
        let mut tasks = vec![DownloadTask {
            id: "dl-1".to_string(),
            url: "https://example.com/archive.zip".to_string(),
            final_url: None,
            filename: "archive.zip".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Compressed,
            total_bytes: None,
            downloaded_bytes: 0,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Paused,
            supports_ranges: true,
            connections: 8,
            requested_connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: vec![],
            etag: None,
            last_modified: None,
            error_message: Some("previous error".to_string()),
            created_at: "0".to_string(),
        }];

        assert!(try_mark_task_for_resume(&mut tasks, "dl-1").is_some());
        assert_eq!(tasks[0].status, DownloadStatus::Queued);
        assert_eq!(tasks[0].error_message, None);
        assert!(try_mark_task_for_resume(&mut tasks, "dl-1").is_none());
    }

    #[test]
    fn files_to_delete_on_remove_protects_unrelated_final_files() {
        let mut task = DownloadTask {
            id: "dl-rm".to_string(),
            url: "https://example.com/archive.zip".to_string(),
            final_url: None,
            filename: "archive.zip".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Compressed,
            total_bytes: Some(1024),
            downloaded_bytes: 512,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 4,
            requested_connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: vec![],
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };

        // Active/paused task without finalization only deletes .part.
        assert_eq!(
            files_to_delete_on_remove(&task, None),
            vec![PathBuf::from("Downloads").join("archive.zip.part")]
        );

        // If worker auto-renamed on collision during removal, delete the actual finalized file.
        assert_eq!(
            files_to_delete_on_remove(&task, Some("archive (1).zip")),
            vec![
                PathBuf::from("Downloads").join("archive.zip.part"),
                PathBuf::from("Downloads").join("archive (1).zip"),
            ]
        );

        // Completed task deletes both .part (if present) and task.filename.
        task.status = DownloadStatus::Completed;
        assert_eq!(
            files_to_delete_on_remove(&task, None),
            vec![
                PathBuf::from("Downloads").join("archive.zip.part"),
                PathBuf::from("Downloads").join("archive.zip"),
            ]
        );
    }

    #[tokio::test]
    async fn pause_all_pauses_queued_and_ignores_completed_tasks() {
        let state = std::sync::Arc::new(crate::models::AppState::new());
        {
            let mut tasks = state.tasks.write().await;
            let make = |id: &str, status: DownloadStatus| DownloadTask {
                id: id.to_string(),
                url: "https://example.com/file.bin".to_string(),
                final_url: None,
                filename: format!("{id}.bin"),
                save_dir: "Downloads".to_string(),
                category: FileCategory::Compressed,
                total_bytes: Some(1024),
                downloaded_bytes: 0,
                speed_bps: 0.0,
                eta_seconds: None,
                status,
                supports_ranges: true,
                connections: 1,
                requested_connections: Some(1),
                speed_limit_bps: None,
                sha256_expected: None,
                request_headers: None,
                segments: vec![],
                etag: None,
                last_modified: None,
                error_message: None,
                created_at: "0".to_string(),
            };
            tasks.push(make("dl-queued", DownloadStatus::Queued));
            tasks.push(make("dl-done", DownloadStatus::Completed));
        }
        state.queue.enqueue("dl-queued".to_string(), state.claim_run_id("dl-queued"));

        let paused_count = super::pause_all_downloads(None, std::sync::Arc::clone(&state)).await;
        assert_eq!(paused_count, 1);
        assert_eq!(state.queue.pending_count(), 0);

        let tasks = state.tasks.read().await;
        assert_eq!(
            tasks.iter().find(|t| t.id == "dl-queued").unwrap().status,
            DownloadStatus::Paused
        );
        assert_eq!(
            tasks.iter().find(|t| t.id == "dl-done").unwrap().status,
            DownloadStatus::Completed
        );
    }

    #[test]
    fn resolve_child_file_path_rejects_traversal_and_absolute_paths() {
        let base = std::path::Path::new("Downloads");
        assert_eq!(
            resolve_child_file_path(base, "  archive.zip  ").unwrap(),
            base.join("archive.zip")
        );
        assert!(resolve_child_file_path(base, "").is_err());
        assert!(resolve_child_file_path(base, "   ").is_err());
        assert!(resolve_child_file_path(base, "..").is_err());
        assert!(resolve_child_file_path(base, "../secret.txt").is_err());
        assert!(resolve_child_file_path(base, "sub\\file.zip").is_err());
        assert!(resolve_child_file_path(base, "sub/file.zip").is_err());
        assert!(resolve_child_file_path(base, "C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(resolve_child_file_path(base, "/etc/passwd").is_err());
    }

    #[tokio::test]
    async fn rollback_unpersisted_task_removes_task_and_clears_run_id() {
        let state = crate::models::AppState::new();
        let run_id = state.claim_run_id("dl-orphan");
        {
            let mut tasks = state.tasks.write().await;
            tasks.push(DownloadTask {
                id: "dl-orphan".to_string(),
                url: "https://example.com/a.bin".to_string(),
                final_url: None,
                filename: "a.bin".to_string(),
                save_dir: "Downloads".to_string(),
                category: FileCategory::Documents,
                total_bytes: None,
                downloaded_bytes: 0,
                speed_bps: 0.0,
                eta_seconds: None,
                status: DownloadStatus::Queued,
                supports_ranges: false,
                connections: 1,
                requested_connections: Some(1),
                speed_limit_bps: None,
                sha256_expected: None,
                request_headers: None,
                segments: vec![],
                etag: None,
                last_modified: None,
                error_message: None,
                created_at: "0".to_string(),
            });
        }

        super::rollback_unpersisted_task(&state, "dl-orphan").await;
        assert!(state.tasks.read().await.is_empty());
        assert!(!state.is_current_run("dl-orphan", run_id));
    }
}
