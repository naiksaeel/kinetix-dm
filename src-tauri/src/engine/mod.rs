use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use tauri::{AppHandle, Emitter};
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio::sync::{watch, Mutex};

use crate::models::{AppState, DownloadStatus, DownloadTask, SegmentProgress};

const PROGRESS_EVENT: &str = "download://progress";
const MIN_MULTI_SEGMENT_BYTES: u64 = 256 * 1024;

pub struct ProbeResult {
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
}

pub async fn probe_url(client: &reqwest::Client, url: &str) -> Result<ProbeResult, String> {
    if let Ok(resp) = client.head(url).send().await {
        if resp.status().is_success() {
            let total_bytes = resp
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let supports_ranges = resp
                .headers()
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.eq_ignore_ascii_case("bytes"))
                .unwrap_or(false);
            if total_bytes.is_some() {
                return Ok(ProbeResult {
                    total_bytes,
                    supports_ranges,
                });
            }
        }
    }

    let resp = client
        .get(url)
        .header(RANGE, "bytes=0-0")
        .send()
        .await
        .map_err(|e| format!("Failed to reach URL: {e}"))?;

    if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
        let total_bytes = resp
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split('/').nth(1))
            .and_then(|n| n.parse::<u64>().ok());
        return Ok(ProbeResult {
            total_bytes,
            supports_ranges: true,
        });
    }

    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}", resp.status()));
    }

    let total_bytes = resp
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    Ok(ProbeResult {
        total_bytes,
        supports_ranges: false,
    })
}

pub fn build_segments(total_bytes: Option<u64>, connections: usize, supports_ranges: bool) -> Vec<SegmentProgress> {
    match total_bytes {
        Some(total) if total > 0 => {
            let count = if supports_ranges && total >= MIN_MULTI_SEGMENT_BYTES {
                connections.clamp(1, 16)
            } else {
                1
            };
            let chunk = total / count as u64;
            (0..count)
                .map(|index| {
                    let start_byte = index as u64 * chunk;
                    let end_byte = if index + 1 == count {
                        total - 1
                    } else {
                        ((index as u64 + 1) * chunk) - 1
                    };
                    SegmentProgress {
                        index,
                        start_byte,
                        end_byte,
                        downloaded_bytes: 0,
                        status: DownloadStatus::Queued,
                    }
                })
                .collect()
        }
        _ => vec![SegmentProgress {
            index: 0,
            start_byte: 0,
            end_byte: 0,
            downloaded_bytes: 0,
            status: DownloadStatus::Queued,
        }],
    }
}

pub fn spawn_download_task(app: AppHandle, state: Arc<AppState>, id: String) {
    tauri::async_runtime::spawn(async move {
        run_download(app, state, id).await;
    });
}

async fn run_download(app: AppHandle, state: Arc<AppState>, id: String) {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    {
        let mut tokens = state.cancel_tokens.write().await;
        tokens.insert(id.clone(), cancel_tx);
    }

    let task_snapshot = {
        let mut tasks = state.tasks.write().await;
        let Some(task) = tasks.iter_mut().find(|t| t.id == id) else {
            return;
        };
        task.status = DownloadStatus::Downloading;
        task.error_message = None;
        for seg in &mut task.segments {
            if seg.status != DownloadStatus::Completed {
                seg.status = DownloadStatus::Downloading;
            }
        }
        task.clone()
    };
    emit_task(&app, &task_snapshot);

    let result = execute_transfer(&app, &state, &task_snapshot, cancel_rx.clone()).await;

    {
        let mut tokens = state.cancel_tokens.write().await;
        tokens.remove(&id);
    }

    let paused = *cancel_rx.borrow();
    let final_snapshot = {
        let mut tasks = state.tasks.write().await;
        if let Some(task) = tasks.iter_mut().find(|t| t.id == id) {
            task.speed_bps = 0.0;
            task.eta_seconds = None;
            if paused {
                task.status = DownloadStatus::Paused;
                for seg in &mut task.segments {
                    if seg.status == DownloadStatus::Downloading {
                        seg.status = DownloadStatus::Paused;
                    }
                }
            } else {
                match result {
                    Ok(()) => {
                        task.status = DownloadStatus::Completed;
                        if let Some(total) = task.total_bytes {
                            task.downloaded_bytes = total;
                        }
                        for seg in &mut task.segments {
                            seg.status = DownloadStatus::Completed;
                        }
                    }
                    Err(err) => {
                        task.status = DownloadStatus::Error;
                        task.error_message = Some(err);
                        for seg in &mut task.segments {
                            if seg.status == DownloadStatus::Downloading {
                                seg.status = DownloadStatus::Error;
                            }
                        }
                    }
                }
            }
            Some(task.clone())
        } else {
            None
        }
    };

    if let Some(task) = final_snapshot {
        emit_task(&app, &task);
    }
}

async fn execute_transfer(
    app: &AppHandle,
    state: &Arc<AppState>,
    task: &DownloadTask,
    cancel_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let save_dir = PathBuf::from(&task.save_dir);
    tokio::fs::create_dir_all(&save_dir)
        .await
        .map_err(|e| format!("Cannot create save directory: {e}"))?;

    let final_path = save_dir.join(&task.filename);
    let part_path = PathBuf::from(format!("{}.part", final_path.display()));

    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .read(true)
        .open(&part_path)
        .await
        .map_err(|e| format!("Cannot open part file: {e}"))?;

    if let Some(total) = task.total_bytes {
        file.set_len(total)
            .await
            .map_err(|e| format!("Cannot pre-allocate file: {e}"))?;
    }

    let shared_file = Arc::new(Mutex::new(file));

    // Spawn throttled 150ms progress ticker
    let ticker_app = app.clone();
    let ticker_state = Arc::clone(state);
    let ticker_id = task.id.clone();
    let mut ticker_cancel = cancel_rx.clone();
    let (done_tx, mut done_rx) = watch::channel(false);
    let initial_bytes = task.downloaded_bytes;
    let ticker_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(150));
        let mut last_bytes = initial_bytes;
        let mut last_instant = Instant::now();
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    let now = Instant::now();
                    let elapsed = now.duration_since(last_instant).as_secs_f64().max(0.05);
                    let mut snapshot = None;
                    {
                        let mut tasks = ticker_state.tasks.write().await;
                        if let Some(t) = tasks.iter_mut().find(|t| t.id == ticker_id) {
                            let delta = t.downloaded_bytes.saturating_sub(last_bytes);
                            let speed = delta as f64 / elapsed;
                            t.speed_bps = speed;
                            t.eta_seconds = match t.total_bytes {
                                Some(total) if speed > 1.0 && total > t.downloaded_bytes => {
                                    Some((total - t.downloaded_bytes) as f64 / speed)
                                }
                                _ => None,
                            };
                            last_bytes = t.downloaded_bytes;
                            last_instant = now;
                            snapshot = Some(t.clone());
                        }
                    }
                    if let Some(t) = snapshot {
                        emit_task(&ticker_app, &t);
                    }
                }
                _ = done_rx.changed() => break,
                _ = ticker_cancel.changed() => {
                    if *ticker_cancel.borrow() {
                        break;
                    }
                }
            }
        }
    });

    let mut handles = Vec::with_capacity(task.segments.len());
    for seg in &task.segments {
        if seg.status == DownloadStatus::Completed {
            continue;
        }
        let client = state.client.clone();
        let url = task.url.clone();
        let state_ref = Arc::clone(state);
        let file_ref = Arc::clone(&shared_file);
        let id = task.id.clone();
        let seg_clone = seg.clone();
        let supports_ranges = task.supports_ranges && task.total_bytes.is_some();
        let cancel = cancel_rx.clone();

        handles.push(tokio::spawn(async move {
            download_segment(
                client,
                url,
                state_ref,
                file_ref,
                id,
                seg_clone,
                supports_ranges,
                cancel,
            )
            .await
        }));
    }

    let mut first_error: Option<String> = None;
    for h in handles {
        match h.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) if first_error.is_none() => first_error = Some(e),
            Err(e) if first_error.is_none() => first_error = Some(format!("Worker panicked: {e}")),
            _ => {}
        }
    }

    let _ = done_tx.send(true);
    let _ = ticker_handle.await;

    if *cancel_rx.borrow() {
        return Ok(());
    }
    if let Some(err) = first_error {
        return Err(err);
    }

    drop(shared_file);
    finalize_part_file(&part_path, &final_path).await
}

async fn download_segment(
    client: reqwest::Client,
    url: String,
    state: Arc<AppState>,
    file: Arc<Mutex<tokio::fs::File>>,
    task_id: String,
    seg: SegmentProgress,
    supports_ranges: bool,
    mut cancel_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let mut current_offset = seg.start_byte + seg.downloaded_bytes;
    let mut req = client.get(&url);
    if supports_ranges {
        if current_offset > seg.end_byte {
            return Ok(());
        }
        req = req.header(RANGE, format!("bytes={current_offset}-{}", seg.end_byte));
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Segment {} request failed: {e}", seg.index))?;

    validate_segment_response_status(seg.index, resp.status(), supports_ranges)?;

    let mut stream = resp.bytes_stream();
    loop {
        let next_chunk = tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Ok(());
                }
                continue;
            }
            chunk = stream.next() => chunk,
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {e}"))?;
        if bytes.is_empty() {
            continue;
        }

        {
            let mut f = file.lock().await;
            f.seek(SeekFrom::Start(current_offset))
                .await
                .map_err(|e| format!("File seek failed: {e}"))?;
            f.write_all(&bytes)
                .await
                .map_err(|e| format!("File write failed: {e}"))?;
        }

        let len = bytes.len() as u64;
        current_offset += len;

        let mut tasks = state.tasks.write().await;
        if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
            t.downloaded_bytes += len;
            if let Some(s) = t.segments.get_mut(seg.index) {
                s.downloaded_bytes += len;
            }
        }
    }

    let mut tasks = state.tasks.write().await;
    if let Some(t) = tasks.iter_mut().find(|t| t.id == task_id) {
        if let Some(s) = t.segments.get_mut(seg.index) {
            s.status = DownloadStatus::Completed;
        }
    }

    Ok(())
}

async fn finalize_part_file(part_path: &Path, final_path: &Path) -> Result<(), String> {
    if tokio::fs::try_exists(final_path).await.unwrap_or(false) {
        let _ = tokio::fs::remove_file(final_path).await;
    }
    tokio::fs::rename(part_path, final_path)
        .await
        .map_err(|e| format!("Failed to finalize download file: {e}"))
}

fn validate_segment_response_status(
    seg_index: usize,
    status: reqwest::StatusCode,
    supports_ranges: bool,
) -> Result<(), String> {
    if supports_ranges {
        if status != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(format!(
                "Segment {seg_index} expected HTTP 206 Partial Content, got {status}"
            ));
        }
        return Ok(());
    }

    if !status.is_success() {
        return Err(format!("Segment {seg_index} HTTP error {status}"));
    }

    Ok(())
}

fn emit_task(app: &AppHandle, task: &DownloadTask) {
    let _ = app.emit(PROGRESS_EVENT, task);
}

#[cfg(test)]
mod tests {
    use super::validate_segment_response_status;
    use reqwest::StatusCode;

    #[test]
    fn ranged_segment_requires_partial_content() {
        assert!(validate_segment_response_status(0, StatusCode::PARTIAL_CONTENT, true).is_ok());
        assert!(validate_segment_response_status(0, StatusCode::OK, true).is_err());
        assert!(validate_segment_response_status(0, StatusCode::NOT_FOUND, true).is_err());
    }

    #[test]
    fn single_stream_accepts_success_statuses() {
        assert!(validate_segment_response_status(0, StatusCode::OK, false).is_ok());
        assert!(validate_segment_response_status(0, StatusCode::PARTIAL_CONTENT, false).is_ok());
        assert!(validate_segment_response_status(0, StatusCode::INTERNAL_SERVER_ERROR, false).is_err());
    }
}
