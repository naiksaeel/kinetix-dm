use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{
    ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, RANGE, RETRY_AFTER,
};
use tauri::{AppHandle, Emitter};
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio::sync::{watch, Mutex};

use crate::models::{AppState, DownloadStatus, DownloadTask, SegmentProgress};

const PROGRESS_EVENT: &str = "download://progress";
const MIN_MULTI_SEGMENT_BYTES: u64 = 256 * 1024;
const MAX_SEGMENT_RETRIES: u32 = 5;
const MAX_RATE_LIMIT_RETRIES: u32 = 10;
const REQUEST_PACE_MS: u64 = 100;

pub struct ProbeResult {
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
    pub suggested_filename: Option<String>,
}

pub async fn probe_url(client: &reqwest::Client, url: &str) -> Result<ProbeResult, String> {
    let mut head_filename = None;
    if let Ok(resp) = client.head(url).send().await {
        if resp.status().is_success() {
            head_filename = resp
                .headers()
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_disposition_filename);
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
                    suggested_filename: head_filename,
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

    let get_filename = resp
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_disposition_filename)
        .or(head_filename);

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
            suggested_filename: get_filename,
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
        suggested_filename: get_filename,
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

    let check_info = {
        let tasks = state.tasks.read().await;
        let Some(task) = tasks.iter().find(|t| t.id == id) else {
            return;
        };
        let has_progress = task.downloaded_bytes > 0
            || task
                .segments
                .iter()
                .any(|s| s.downloaded_bytes > 0 || s.status == DownloadStatus::Completed);
        if supports_ranged_resume(task) && has_progress {
            task.total_bytes
                .map(|total| (part_file_path(&task.save_dir, &task.filename), total))
        } else {
            None
        }
    };

    let part_valid = match check_info {
        Some((part_path, total)) => is_part_file_valid_for_resume(&part_path, total).await,
        None => true,
    };

    let task_snapshot = {
        let mut tasks = state.tasks.write().await;
        let Some(task) = tasks.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if !supports_ranged_resume(task) || !part_valid {
            reset_task_progress(task);
        }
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
                    Ok(final_name) => {
                        task.filename = final_name;
                        mark_task_completed(task);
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
) -> Result<String, String> {
    let save_dir = PathBuf::from(&task.save_dir);
    tokio::fs::create_dir_all(&save_dir)
        .await
        .map_err(|e| format!("Cannot create save directory: {e}"))?;

    let final_path = save_dir.join(&task.filename);
    let part_path = part_file_path(&task.save_dir, &task.filename);

    let mut open_opts = OpenOptions::new();
    open_opts.create(true).write(true).read(true);
    if task.downloaded_bytes == 0 {
        open_opts.truncate(true);
    }
    let file = open_opts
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

    let (abort_tx, abort_rx) = watch::channel(false);
    let queue = Arc::new(ConnectionQueue::new(task.connections.max(1)));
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
        let abort = abort_rx.clone();
        let queue_ref = Arc::clone(&queue);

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
                abort,
                queue_ref,
            )
            .await
        }));
    }

    let mut first_error: Option<String> = None;
    for h in handles {
        match h.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) if first_error.is_none() => {
                first_error = Some(e);
                let _ = abort_tx.send(true);
            }
            Err(e) if first_error.is_none() => {
                first_error = Some(format!("Worker panicked: {e}"));
                let _ = abort_tx.send(true);
            }
            _ => {}
        }
    }

    let _ = done_tx.send(true);
    let _ = ticker_handle.await;

    if *cancel_rx.borrow() {
        return Ok(task.filename.clone());
    }
    if let Some(err) = first_error {
        return Err(err);
    }

    drop(shared_file);
    let finalized = finalize_part_file(&part_path, &final_path).await?;
    Ok(finalized
        .file_name()
        .and_then(|n| n.to_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| task.filename.clone()))
}

struct QueueState {
    in_flight: usize,
    initial_max: usize,
    max_concurrent: usize,
    cooldown_until: Option<Instant>,
    last_reduction_at: Option<Instant>,
    next_launch_at: Instant,
    rate_limit_hits: u32,
}

struct ConnectionQueue {
    state: std::sync::Mutex<QueueState>,
    changed_tx: watch::Sender<u64>,
    changed_rx: watch::Receiver<u64>,
}

struct QueuePermit {
    queue: Arc<ConnectionQueue>,
}

impl Drop for QueuePermit {
    fn drop(&mut self) {
        self.queue.release();
    }
}

impl ConnectionQueue {
    fn new(max_concurrent: usize) -> Self {
        let (changed_tx, changed_rx) = watch::channel(0u64);
        let initial = max_concurrent.max(1);
        Self {
            state: std::sync::Mutex::new(QueueState {
                in_flight: 0,
                initial_max: initial,
                max_concurrent: initial,
                cooldown_until: None,
                last_reduction_at: None,
                next_launch_at: Instant::now(),
                rate_limit_hits: 0,
            }),
            changed_tx,
            changed_rx,
        }
    }

    fn release(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.in_flight = s.in_flight.saturating_sub(1);
        self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn on_segment_completed(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let cooldown_clear = s
            .cooldown_until
            .map(|cd| Instant::now() >= cd + Duration::from_secs(3))
            .unwrap_or(true);
        if cooldown_clear && s.max_concurrent < s.initial_max {
            s.max_concurrent += 1;
            self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
        }
    }

    fn on_rate_limited(&self, retry_after_secs: Option<u64>) -> Duration {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        // Debounce reductions so a single 429 burst across concurrent workers
        // only steps down concurrency once instead of collapsing straight to 1.
        let should_reduce = s
            .last_reduction_at
            .map(|prev| now.duration_since(prev) >= Duration::from_secs(2))
            .unwrap_or(true);
        if should_reduce {
            s.rate_limit_hits = s.rate_limit_hits.saturating_add(1);
            if s.max_concurrent > 1 {
                s.max_concurrent = (s.max_concurrent / 2).max(1);
            }
            s.last_reduction_at = Some(now);
        }

        let hits = s.rate_limit_hits.max(1);
        let cooldown_secs = retry_after_secs
            .map(|secs| secs.clamp(1, 30))
            .unwrap_or_else(|| (3u64 * (1u64 << (hits - 1).min(3))).min(24));
        let delay = Duration::from_secs(cooldown_secs);
        let until = now + delay;
        s.cooldown_until = Some(match s.cooldown_until {
            Some(prev) => prev.max(until),
            None => until,
        });
        self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
        delay
    }

    async fn acquire(
        self: &Arc<Self>,
        cancel_rx: &mut watch::Receiver<bool>,
        abort_rx: &mut watch::Receiver<bool>,
    ) -> Option<QueuePermit> {
        let mut rx = self.changed_rx.clone();
        loop {
            if *cancel_rx.borrow() || *abort_rx.borrow() {
                return None;
            }

            let wait_for = {
                let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let _ = rx.borrow_and_update();
                let now = Instant::now();
                let earliest = match s.cooldown_until {
                    Some(cd) => cd.max(s.next_launch_at),
                    None => s.next_launch_at,
                };

                if s.in_flight < s.max_concurrent && now >= earliest {
                    s.in_flight += 1;
                    s.next_launch_at = now + Duration::from_millis(REQUEST_PACE_MS);
                    return Some(QueuePermit {
                        queue: Arc::clone(self),
                    });
                }

                if now < earliest {
                    Some(earliest.saturating_duration_since(now))
                } else {
                    None
                }
            };

            match wait_for {
                Some(dur) => {
                    tokio::select! {
                        _ = tokio::time::sleep(dur) => {}
                        _ = rx.changed() => {}
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                return None;
                            }
                        }
                        _ = abort_rx.changed() => {
                            if *abort_rx.borrow() {
                                return None;
                            }
                        }
                    }
                }
                None => {
                    tokio::select! {
                        _ = rx.changed() => {}
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                return None;
                            }
                        }
                        _ = abort_rx.changed() => {
                            if *abort_rx.borrow() {
                                return None;
                            }
                        }
                    }
                }
            }
        }
    }
}

struct SegmentAttemptError {
    message: String,
    retryable: bool,
    status: Option<reqwest::StatusCode>,
    retry_after_secs: Option<u64>,
}

#[allow(clippy::too_many_arguments)]
async fn download_segment(
    client: reqwest::Client,
    url: String,
    state: Arc<AppState>,
    file: Arc<Mutex<tokio::fs::File>>,
    task_id: String,
    seg: SegmentProgress,
    supports_ranges: bool,
    mut cancel_rx: watch::Receiver<bool>,
    mut abort_rx: watch::Receiver<bool>,
    queue: Arc<ConnectionQueue>,
) -> Result<(), String> {
    let mut current_offset = seg.start_byte + seg.downloaded_bytes;
    let mut attempt: u32 = 0;
    let mut rate_limit_attempts: u32 = 0;

    loop {
        if *cancel_rx.borrow() || *abort_rx.borrow() {
            return Ok(());
        }

        let Some(_permit) = queue.acquire(&mut cancel_rx, &mut abort_rx).await else {
            return Ok(());
        };

        let offset_before = current_offset;
        let result = attempt_segment_transfer(
            &client,
            &url,
            &state,
            &file,
            &task_id,
            &seg,
            supports_ranges,
            &mut current_offset,
            &mut cancel_rx,
            &mut abort_rx,
        )
        .await;
        drop(_permit);

        match result {
            Ok(()) => {
                queue.on_segment_completed();
                return Ok(());
            }
            Err(err) if err.status == Some(reqwest::StatusCode::TOO_MANY_REQUESTS) => {
                if rate_limit_attempts >= MAX_RATE_LIMIT_RETRIES {
                    return Err(err.message);
                }
                rate_limit_attempts += 1;
                let _ = queue.on_rate_limited(err.retry_after_secs);
            }
            Err(err) if err.retryable => {
                if current_offset > offset_before {
                    attempt = 0;
                }
                if attempt >= MAX_SEGMENT_RETRIES {
                    return Err(err.message);
                }
                attempt += 1;
                let backoff = compute_retry_delay(
                    attempt,
                    err.status,
                    err.retry_after_secs,
                    seg.index,
                );
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            return Ok(());
                        }
                    }
                    _ = abort_rx.changed() => {
                        if *abort_rx.borrow() {
                            return Ok(());
                        }
                    }
                }
            }
            Err(err) => return Err(err.message),
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn attempt_segment_transfer(
    client: &reqwest::Client,
    url: &str,
    state: &Arc<AppState>,
    file: &Arc<Mutex<tokio::fs::File>>,
    task_id: &str,
    seg: &SegmentProgress,
    supports_ranges: bool,
    current_offset: &mut u64,
    cancel_rx: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) -> Result<(), SegmentAttemptError> {
    let mut req = client.get(url);
    if supports_ranges {
        if *current_offset > seg.end_byte {
            return Ok(());
        }
        req = req.header(RANGE, format!("bytes={}-{}", *current_offset, seg.end_byte));
    }

    let resp = req.send().await.map_err(|e| SegmentAttemptError {
        message: format!("Segment {} request failed: {e}", seg.index),
        retryable: supports_ranges || *current_offset == 0,
        status: None,
        retry_after_secs: None,
    })?;

    let status = resp.status();
    let retry_after_secs = parse_retry_after_seconds(resp.headers().get(RETRY_AFTER));
    validate_segment_response_status(seg.index, status, supports_ranges).map_err(|msg| {
        SegmentAttemptError {
            message: msg,
            retryable: is_retryable_status(status),
            status: Some(status),
            retry_after_secs,
        }
    })?;

    let mut stream = resp.bytes_stream();
    loop {
        let next_chunk = tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Ok(());
                }
                continue;
            }
            _ = abort_rx.changed() => {
                if *abort_rx.borrow() {
                    return Ok(());
                }
                continue;
            }
            chunk = stream.next() => chunk,
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = chunk_res.map_err(|e| SegmentAttemptError {
            message: format!("Stream read error: {e}"),
            retryable: supports_ranges || *current_offset == 0,
            status: None,
            retry_after_secs: None,
        })?;
        if bytes.is_empty() {
            continue;
        }

        {
            let mut f = file.lock().await;
            f.seek(SeekFrom::Start(*current_offset))
                .await
                .map_err(|e| SegmentAttemptError {
                    message: format!("File seek failed: {e}"),
                    retryable: false,
                    status: None,
                    retry_after_secs: None,
                })?;
            f.write_all(&bytes)
                .await
                .map_err(|e| SegmentAttemptError {
                    message: format!("File write failed: {e}"),
                    retryable: false,
                    status: None,
                    retry_after_secs: None,
                })?;
        }

        let len = bytes.len() as u64;
        *current_offset += len;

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

async fn finalize_part_file(part_path: &Path, final_path: &Path) -> Result<PathBuf, String> {
    let target = next_available_file_path(final_path).await;
    tokio::fs::rename(part_path, &target)
        .await
        .map_err(|e| format!("Failed to finalize download file: {e}"))?;
    Ok(target)
}

async fn next_available_file_path(desired_path: &Path) -> PathBuf {
    if !tokio::fs::try_exists(desired_path).await.unwrap_or(false) {
        return desired_path.to_path_buf();
    }
    let parent = desired_path.parent().unwrap_or_else(|| Path::new("."));
    let name = desired_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download.bin");
    let (stem, ext) = split_filename_stem_ext(name);
    for idx in 1u32..10_000 {
        let candidate = match ext {
            Some(ext) => format!("{stem} ({idx}).{ext}"),
            None => format!("{stem} ({idx})"),
        };
        let path = parent.join(candidate);
        if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
            return path;
        }
    }
    desired_path.to_path_buf()
}

pub(crate) fn split_filename_stem_ext(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    }
}

pub(crate) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn parse_content_disposition_filename(header_val: &str) -> Option<String> {
    let mut plain_name: Option<String> = None;
    for part in header_val.split(';').skip(1) {
        let part = part.trim();
        let Some((key, val)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let val = val.trim();
        if key == "filename*" {
            let encoded = val
                .split_once("''")
                .map(|(_, rest)| rest)
                .unwrap_or(val)
                .trim_matches('"');
            let decoded = percent_decode(encoded);
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        } else if key == "filename" && plain_name.is_none() {
            let unquoted = val.trim_matches('"');
            let decoded = percent_decode(unquoted);
            if !decoded.trim().is_empty() {
                plain_name = Some(decoded);
            }
        }
    }
    plain_name
}

pub(crate) fn sanitize_filename(raw: &str) -> String {
    let decoded = percent_decode(raw);
    let leaf = decoded
        .rsplit(['/', '\\'])
        .find(|s| !s.trim().is_empty())
        .unwrap_or("");

    let mut cleaned: String = leaf
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            _ => c,
        })
        .collect();

    cleaned = cleaned.trim_matches(|c: char| c == ' ' || c == '.').to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return "download.bin".to_string();
    }

    let (stem, _) = split_filename_stem_ext(&cleaned);
    let upper = stem.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        format!("_{cleaned}")
    } else {
        cleaned
    }
}

pub(crate) fn part_file_path(save_dir: &str, filename: &str) -> PathBuf {
    let final_path = PathBuf::from(save_dir).join(filename);
    PathBuf::from(format!("{}.part", final_path.display()))
}

async fn is_part_file_valid_for_resume(part_path: &Path, expected_total: u64) -> bool {
    match tokio::fs::metadata(part_path).await {
        Ok(meta) => meta.is_file() && meta.len() == expected_total,
        Err(_) => false,
    }
}

fn supports_ranged_resume(task: &DownloadTask) -> bool {
    task.supports_ranges && task.total_bytes.is_some()
}

fn reset_task_progress(task: &mut DownloadTask) {
    task.downloaded_bytes = 0;
    task.speed_bps = 0.0;
    task.eta_seconds = None;
    for seg in &mut task.segments {
        seg.downloaded_bytes = 0;
        seg.status = DownloadStatus::Queued;
    }
}

fn mark_task_completed(task: &mut DownloadTask) {
    task.status = DownloadStatus::Completed;
    match task.total_bytes {
        Some(total) => task.downloaded_bytes = total,
        None => task.total_bytes = Some(task.downloaded_bytes),
    }
    for seg in &mut task.segments {
        if seg.end_byte == 0 && seg.downloaded_bytes > 0 {
            seg.end_byte = seg.downloaded_bytes.saturating_sub(1);
        }
        seg.status = DownloadStatus::Completed;
    }
}

fn parse_retry_after_seconds(header: Option<&reqwest::header::HeaderValue>) -> Option<u64> {
    header
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn compute_retry_delay(
    attempt: u32,
    status: Option<reqwest::StatusCode>,
    retry_after_secs: Option<u64>,
    seg_index: usize,
) -> Duration {
    let shift = attempt.saturating_sub(1).min(4);
    if status == Some(reqwest::StatusCode::TOO_MANY_REQUESTS) {
        let base_secs = retry_after_secs
            .map(|s| s.clamp(1, 30))
            .unwrap_or_else(|| (2u64 << shift.min(3)).min(16));
        return Duration::from_secs(base_secs) + Duration::from_millis((seg_index as u64) * 300);
    }

    let base_ms = 500 * (1u64 << shift);
    Duration::from_millis(base_ms + (seg_index as u64) * 100)
}

fn is_retryable_status(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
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
    use super::{
        build_segments, compute_retry_delay, is_part_file_valid_for_resume, is_retryable_status,
        mark_task_completed, parse_content_disposition_filename, parse_retry_after_seconds,
        percent_decode, reset_task_progress, sanitize_filename, supports_ranged_resume,
        validate_segment_response_status, ConnectionQueue,
    };
    use crate::models::{DownloadStatus, DownloadTask, FileCategory};
    use reqwest::header::HeaderValue;
    use reqwest::StatusCode;
    use std::time::Duration;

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

    #[test]
    fn completed_unknown_size_task_populates_total_and_segment_bounds() {
        let mut segments = build_segments(None, 8, false);
        segments[0].downloaded_bytes = 231_728;
        let mut task = DownloadTask {
            id: "dl-1".to_string(),
            url: "https://example.com/file.bin".to_string(),
            filename: "file.bin".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Documents,
            total_bytes: None,
            downloaded_bytes: 231_728,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: false,
            connections: 1,
            segments,
            error_message: None,
            created_at: "0".to_string(),
        };

        mark_task_completed(&mut task);

        assert_eq!(task.status, DownloadStatus::Completed);
        assert_eq!(task.total_bytes, Some(231_728));
        assert_eq!(task.segments[0].end_byte, 231_727);
        assert_eq!(task.segments[0].status, DownloadStatus::Completed);
    }

    #[test]
    fn retryable_statuses_match_transient_http_errors() {
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::REQUEST_TIMEOUT));
        assert!(is_retryable_status(StatusCode::SERVICE_UNAVAILABLE));
        assert!(!is_retryable_status(StatusCode::NOT_FOUND));
        assert!(!is_retryable_status(StatusCode::OK));
    }

    #[test]
    fn rate_limit_retry_delay_respects_retry_after_and_staggers() {
        let header = HeaderValue::from_static("5");
        assert_eq!(parse_retry_after_seconds(Some(&header)), Some(5));
        assert_eq!(
            compute_retry_delay(1, Some(StatusCode::TOO_MANY_REQUESTS), Some(5), 2),
            Duration::from_millis(5600)
        );
        assert_eq!(
            compute_retry_delay(2, Some(StatusCode::TOO_MANY_REQUESTS), None, 0),
            Duration::from_secs(4)
        );
    }

    #[test]
    fn connection_queue_reduces_concurrency_on_rate_limit() {
        let queue = ConnectionQueue::new(8);
        let delay = queue.on_rate_limited(Some(4));
        assert_eq!(delay, Duration::from_secs(4));
        assert_eq!(queue.state.lock().unwrap().max_concurrent, 4);

        // Concurrent 429s within the same 2s window should not collapse straight to 1.
        queue.on_rate_limited(None);
        assert_eq!(queue.state.lock().unwrap().max_concurrent, 4);

        // Once cooldown has cleared, completed segments recover concurrency upward.
        queue.state.lock().unwrap().cooldown_until = None;
        queue.on_segment_completed();
        assert_eq!(queue.state.lock().unwrap().max_concurrent, 5);
    }

    #[test]
    fn non_range_resume_resets_byte_counters() {
        let mut segments = build_segments(Some(1024), 8, false);
        segments[0].downloaded_bytes = 512;
        segments[0].status = DownloadStatus::Paused;
        let mut task = DownloadTask {
            id: "dl-nonrange".to_string(),
            url: "https://example.com/file.bin".to_string(),
            filename: "file.bin".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Documents,
            total_bytes: Some(1024),
            downloaded_bytes: 512,
            speed_bps: 100.0,
            eta_seconds: Some(5.0),
            status: DownloadStatus::Paused,
            supports_ranges: false,
            connections: 1,
            segments,
            error_message: None,
            created_at: "0".to_string(),
        };

        assert!(!supports_ranged_resume(&task));
        reset_task_progress(&mut task);

        assert_eq!(task.downloaded_bytes, 0);
        assert_eq!(task.speed_bps, 0.0);
        assert_eq!(task.eta_seconds, None);
        assert_eq!(task.segments[0].downloaded_bytes, 0);
        assert_eq!(task.segments[0].status, DownloadStatus::Queued);
    }

    #[tokio::test]
    async fn part_file_validation_detects_missing_or_mismatched_size() {
        let mut temp_path = std::env::temp_dir();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        temp_path.push(format!("kinetixdm_test_{unique}.part"));

        assert!(!is_part_file_valid_for_resume(&temp_path, 1024).await);

        let file = tokio::fs::File::create(&temp_path).await.unwrap();
        file.set_len(512).await.unwrap();
        drop(file);
        assert!(!is_part_file_valid_for_resume(&temp_path, 1024).await);

        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&temp_path)
            .await
            .unwrap();
        file.set_len(1024).await.unwrap();
        drop(file);
        assert!(is_part_file_valid_for_resume(&temp_path, 1024).await);

        let _ = tokio::fs::remove_file(&temp_path).await;
    }

    #[test]
    fn filename_decoding_parsing_and_sanitization() {
        assert_eq!(percent_decode("hello%20world%281%29.zip"), "hello world(1).zip");
        assert_eq!(
            parse_content_disposition_filename("attachment; filename=\"my report.pdf\""),
            Some("my report.pdf".to_string())
        );
        assert_eq!(
            parse_content_disposition_filename(
                "attachment; filename=\"fallback.bin\"; filename*=UTF-8''release%20v2.tar.gz"
            ),
            Some("release v2.tar.gz".to_string())
        );
        assert_eq!(sanitize_filename("../../evil:file?.exe"), "evil_file_.exe");
        assert_eq!(sanitize_filename(".."), "download.bin");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
    }
}
