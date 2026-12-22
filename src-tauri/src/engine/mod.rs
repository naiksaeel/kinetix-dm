pub mod checksum;
pub mod host_queue;
pub mod limiter;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH,
    CONTENT_RANGE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use tauri::{AppHandle, Emitter};
use tokio::fs::OpenOptions;
use tokio::sync::watch;

use crate::engine::checksum::{verify_file_sha256, ChecksumError};
use crate::engine::host_queue::{ConnectionQueue, QueuePermit};
use crate::engine::limiter::{acquire_rate_limit, TokenBucketLimiter};
use crate::models::{
    ActiveTaskControl, AppState, DownloadStatus, DownloadTask, SegmentProgress,
};

const PROGRESS_EVENT: &str = "download://progress";
const MIN_MULTI_SEGMENT_BYTES: u64 = 256 * 1024;
const MIN_STEAL_SPLIT_BYTES: u64 = 256 * 1024;
const MAX_DYNAMIC_SEGMENTS: usize = 32;
const WRITE_BUFFER_CAPACITY: usize = 128 * 1024;
const WRITE_FLUSH_INTERVAL: Duration = Duration::from_millis(120);
const DB_CHECKPOINT_TICKS: u32 = 10;
const MAX_SEGMENT_RETRIES: u32 = 5;
const MAX_RATE_LIMIT_RETRIES: u32 = 10;

const ALLOWED_REQUEST_HEADERS: &[&str] = &[
    "referer",
    "user-agent",
    "cookie",
    "accept",
    "accept-language",
    "origin",
    "authorization",
];

pub struct ProbeResult {
    pub final_url: Option<String>,
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
    pub suggested_filename: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub suggested_referer: Option<String>,
}

/// Filters caller-supplied HTTP headers down to safe browser-download headers,
/// stripping hop-by-hop/framing overrides and invalid CR/LF header values.
pub fn sanitize_request_headers(
    raw: Option<&HashMap<String, String>>,
) -> Option<HashMap<String, String>> {
    let map = raw?;
    let mut cleaned = HashMap::new();
    for (k, v) in map {
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        let is_allowed = ALLOWED_REQUEST_HEADERS.contains(&key.as_str());
        let is_safe_val = !val.is_empty() && !val.contains(['\r', '\n', '\0']);
        if is_allowed && is_safe_val && HeaderValue::from_str(val).is_ok() {
            cleaned.insert(key, val.to_string());
        }
    }
    (!cleaned.is_empty()).then_some(cleaned)
}

fn build_header_map(headers: Option<&HashMap<String, String>>) -> HeaderMap {
    let mut map = HeaderMap::new();
    if let Some(entries) = headers {
        for (k, v) in entries {
            let key = k.trim().to_ascii_lowercase();
            if !ALLOWED_REQUEST_HEADERS.contains(&key.as_str()) {
                continue;
            }
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(key.as_bytes()),
                HeaderValue::from_str(v.trim()),
            ) {
                map.insert(name, val);
            }
        }
    }
    map
}

fn resolved_final_url(original_url: &str, response_url: &reqwest::Url) -> Option<String> {
    let final_str = response_url.as_str();
    (!final_str.is_empty() && final_str != original_url).then(|| final_str.to_string())
}

fn header_trimmed(headers: &reqwest::header::HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

pub fn if_range_validator<'a>(
    etag: Option<&'a str>,
    last_modified: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(tag) = etag.map(str::trim).filter(|s| !s.is_empty()) {
        let is_weak_etag = tag.starts_with("W/") || tag.starts_with("w/");
        if !is_weak_etag {
            return Some(tag);
        }
    }
    last_modified.map(str::trim).filter(|s| !s.is_empty())
}

fn remote_resource_changed(task: &DownloadTask, probe: &ProbeResult) -> bool {
    if task.total_bytes != probe.total_bytes {
        return true;
    }
    if task.supports_ranges && !probe.supports_ranges {
        return true;
    }
    if let (Some(prev_etag), Some(next_etag)) = (task.etag.as_deref(), probe.etag.as_deref()) {
        if prev_etag != next_etag {
            return true;
        }
    } else if let (Some(prev_lm), Some(next_lm)) =
        (task.last_modified.as_deref(), probe.last_modified.as_deref())
    {
        if prev_lm != next_lm {
            return true;
        }
    }
    false
}

fn same_origin_referer(url_str: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url_str).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?;
    match parsed.port() {
        Some(port) => Some(format!("{scheme}://{host}:{port}/")),
        None => Some(format!("{scheme}://{host}/")),
    }
}

fn is_cloudflare_challenge(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get("cf-mitigated")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("challenge"))
}

fn collect_error_chain(err: &dyn std::error::Error) -> Vec<String> {
    let mut parts = vec![err.to_string()];
    let mut current = err.source();
    while let Some(source) = current {
        let text = source.to_string();
        if !text.is_empty() && parts.last().map(String::as_str) != Some(text.as_str()) {
            parts.push(text);
        }
        current = source.source();
    }
    parts
}

fn format_error_with_hint(prefix: &str, chain: &[String]) -> String {
    let detail = chain.join(": ");
    let lower = detail.to_ascii_lowercase();
    let is_closed_abruptly = lower.contains("connection closed")
        || lower.contains("unexpected eof")
        || lower.contains("connection reset")
        || lower.contains("forcibly closed")
        || lower.contains("incomplete message");
    if is_closed_abruptly {
        return format!(
            "{prefix}: {detail} (the server closed the connection without responding — it may be temporarily unavailable, rate-limiting, or blocking this network/IP)"
        );
    }
    format!("{prefix}: {detail}")
}

fn format_reqwest_error(prefix: &str, err: &reqwest::Error) -> String {
    format_error_with_hint(prefix, &collect_error_chain(err))
}

fn is_transient_probe_error(err: &reqwest::Error) -> bool {
    if err.is_timeout() || err.is_builder() {
        return false;
    }
    let detail = collect_error_chain(err).join(": ").to_ascii_lowercase();
    detail.contains("connection closed")
        || detail.contains("connection reset")
        || detail.contains("incomplete message")
        || detail.contains("unexpected eof")
}

fn format_probe_http_error(resp: &reqwest::Response) -> String {
    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN && is_cloudflare_challenge(resp.headers()) {
        return "Blocked by a browser security challenge (Cloudflare HTTP 403). Open the page in your browser, complete the verification there, and start the actual file download.".to_string();
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return "Server returned HTTP 403 Forbidden (site may require browser cookies/session or block automated requests — try downloading via the KinetixDM browser extension)".to_string();
    }
    format!("Server returned HTTP {status}")
}

fn probe_result_from_response(
    original_url: &str,
    resp: &reqwest::Response,
    supports_ranges: bool,
    head_filename: Option<String>,
    head_etag: Option<String>,
    head_last_modified: Option<String>,
    head_final_url: Option<String>,
    suggested_referer: Option<String>,
) -> ProbeResult {
    let final_url = resolved_final_url(original_url, resp.url()).or(head_final_url);
    let suggested_filename = resp
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_disposition_filename)
        .or(head_filename);
    let etag = header_trimmed(resp.headers(), ETAG).or(head_etag);
    let last_modified = header_trimmed(resp.headers(), LAST_MODIFIED).or(head_last_modified);

    let total_bytes = if supports_ranges {
        resp.headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split('/').nth(1))
            .and_then(|n| n.trim().parse::<u64>().ok())
    } else {
        resp.headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
    };

    ProbeResult {
        final_url,
        total_bytes,
        supports_ranges,
        suggested_filename,
        etag,
        last_modified,
        suggested_referer,
    }
}

pub async fn probe_url(client: &reqwest::Client, url: &str) -> Result<ProbeResult, String> {
    probe_url_with_headers(client, url, None).await
}

pub async fn probe_url_with_headers(
    client: &reqwest::Client,
    url: &str,
    request_headers: Option<&HashMap<String, String>>,
) -> Result<ProbeResult, String> {
    let extra_headers = build_header_map(request_headers);
    let has_referer = extra_headers.contains_key(reqwest::header::REFERER);
    let mut head_filename = None;
    let mut head_etag = None;
    let mut head_last_modified = None;
    let mut head_final_url = None;
    if let Ok(resp) = client.head(url).headers(extra_headers.clone()).send().await {
        if resp.status().is_success() {
            head_final_url = resolved_final_url(url, resp.url());
            head_filename = resp
                .headers()
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_disposition_filename);
            head_etag = header_trimmed(resp.headers(), ETAG);
            head_last_modified = header_trimmed(resp.headers(), LAST_MODIFIED);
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
                    final_url: head_final_url,
                    total_bytes,
                    supports_ranges,
                    suggested_filename: head_filename,
                    etag: head_etag,
                    last_modified: head_last_modified,
                    suggested_referer: None,
                });
            }
        }
    }

    let first_get = client
        .get(url)
        .headers(extra_headers.clone())
        .header(RANGE, "bytes=0-0")
        .send()
        .await;

    let mut resp = match first_get {
        Ok(r) => r,
        Err(err) if is_transient_probe_error(&err) => {
            tokio::time::sleep(Duration::from_millis(250)).await;
            client
                .get(url)
                .headers(extra_headers.clone())
                .header(RANGE, "bytes=0-0")
                .send()
                .await
                .map_err(|retry_err| format_reqwest_error("Failed to reach URL", &retry_err))?
        }
        Err(err) => return Err(format_reqwest_error("Failed to reach URL", &err)),
    };

    let mut used_referer: Option<String> = None;

    // Some CDNs return 403 without a same-origin Referer header on direct links.
    // Skip retries when the server explicitly returns a browser challenge.
    let is_challenge = is_cloudflare_challenge(resp.headers());
    let should_retry_with_referer =
        resp.status() == reqwest::StatusCode::FORBIDDEN && !has_referer && !is_challenge;
    if should_retry_with_referer {
        if let Some(referer) = same_origin_referer(url) {
            if let Ok(ref_val) = HeaderValue::from_str(&referer) {
                let mut retry_headers = extra_headers.clone();
                retry_headers.insert(reqwest::header::REFERER, ref_val);
                if let Ok(retry_resp) = client
                    .get(url)
                    .headers(retry_headers.clone())
                    .header(RANGE, "bytes=0-0")
                    .send()
                    .await
                {
                    let is_better = retry_resp.status().is_success()
                        || retry_resp.status() == reqwest::StatusCode::PARTIAL_CONTENT
                        || retry_resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE;
                    if is_better {
                        used_referer = Some(referer);
                        resp = retry_resp;
                    } else if let Ok(plain_resp) =
                        client.get(url).headers(retry_headers).send().await
                    {
                        if plain_resp.status().is_success() {
                            used_referer = Some(referer);
                            resp = plain_resp;
                        }
                    }
                }
            }
        }
    }

    // Some servers reject Range: bytes=0-0 with 403 or 416 (e.g., 0-byte files) on valid GET URLs.
    let should_retry_plain_get = !is_challenge
        && matches!(
            resp.status(),
            reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::RANGE_NOT_SATISFIABLE
        );
    if should_retry_plain_get {
        if let Ok(plain_resp) = client.get(url).headers(extra_headers).send().await {
            if plain_resp.status().is_success() {
                resp = plain_resp;
            }
        }
    }

    if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
        return Ok(probe_result_from_response(
            url,
            &resp,
            true,
            head_filename,
            head_etag,
            head_last_modified,
            head_final_url,
            used_referer,
        ));
    }

    if !resp.status().is_success() {
        return Err(format_probe_http_error(&resp));
    }

    Ok(probe_result_from_response(
        url,
        &resp,
        false,
        head_filename,
        head_etag,
        head_last_modified,
        head_final_url,
        used_referer,
    ))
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

struct TaskDoneGuard(watch::Sender<bool>);

impl Drop for TaskDoneGuard {
    fn drop(&mut self) {
        let _ = self.0.send(true);
    }
}

async fn remove_cancel_token_if_run(state: &AppState, id: &str, run_id: u64) {
    let mut tokens = state.cancel_tokens.write().await;
    if tokens
        .get(id)
        .is_some_and(|control| control.run_id == run_id)
    {
        tokens.remove(id);
    }
}

pub async fn enqueue_download_task(
    app: Option<AppHandle>,
    state: Arc<AppState>,
    id: String,
    run_id: u64,
) {
    if !state.is_current_run(&id, run_id) {
        return;
    }
    state.queue.enqueue(id, run_id);
    promote_queued_downloads(app, state).await;
}

pub fn promote_queued_downloads(
    app: Option<AppHandle>,
    state: Arc<AppState>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
        let max_concurrent = state.settings.read().await.max_concurrent_downloads.max(1);
        while let Some(entry) = state.queue.pop_next_if_capacity(max_concurrent) {
            if !state.is_current_run(&entry.id, entry.run_id) {
                state.queue.release(&entry.id, entry.run_id);
                continue;
            }
            let started = spawn_download_task(
                app.clone(),
                Arc::clone(&state),
                entry.id.clone(),
                entry.run_id,
            )
            .await;
            if !started {
                state.queue.release(&entry.id, entry.run_id);
            }
        }
    })
}

pub async fn spawn_download_task(
    app: Option<AppHandle>,
    state: Arc<AppState>,
    id: String,
    run_id: u64,
) -> bool {
    if !state.is_current_run(&id, run_id) {
        return false;
    }
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (done_tx, done_rx) = watch::channel(false);
    let finalized_filename = Arc::new(std::sync::Mutex::new(None));
    {
        let mut tokens = state.cancel_tokens.write().await;
        if !state.is_current_run(&id, run_id) {
            return false;
        }
        tokens.insert(
            id.clone(),
            ActiveTaskControl {
                run_id,
                cancel_tx,
                done_rx,
                finalized_filename: Arc::clone(&finalized_filename),
            },
        );
    }

    tauri::async_runtime::spawn(async move {
        let done_guard = TaskDoneGuard(done_tx);
        run_download_with_control(
            app.clone(),
            Arc::clone(&state),
            id.clone(),
            run_id,
            cancel_rx,
            finalized_filename,
        )
        .await;
        remove_cancel_token_if_run(&state, &id, run_id).await;
        state.queue.release(&id, run_id);
        drop(done_guard);
        promote_queued_downloads(app, state).await;
    });
    true
}

enum TransferOutcome {
    Finished(String),
    Cancelled,
    ResourceChanged,
    ChecksumMismatch(String),
}

enum RunOutcome {
    Completed(String),
    Paused,
    Failed(String),
    ChecksumFailed(String),
}

fn apply_run_outcome(task: &mut DownloadTask, outcome: RunOutcome) {
    task.speed_bps = 0.0;
    task.eta_seconds = None;
    match outcome {
        RunOutcome::Completed(final_name) => {
            task.filename = final_name;
            mark_task_completed(task);
        }
        RunOutcome::Paused => {
            task.status = DownloadStatus::Paused;
            for seg in &mut task.segments {
                if seg.status == DownloadStatus::Downloading {
                    seg.status = DownloadStatus::Paused;
                }
            }
        }
        RunOutcome::Failed(err) => {
            task.status = DownloadStatus::Error;
            task.error_message = Some(err);
            for seg in &mut task.segments {
                if seg.status == DownloadStatus::Downloading {
                    seg.status = DownloadStatus::Error;
                }
            }
        }
        RunOutcome::ChecksumFailed(err) => {
            reset_task_progress(task);
            task.status = DownloadStatus::Error;
            task.error_message = Some(err);
        }
    }
}

fn apply_reprobe_reset(task: &mut DownloadTask, probe: ProbeResult) {
    let desired_connections = task
        .requested_connections
        .unwrap_or(task.connections)
        .clamp(1, 16);
    task.final_url = probe.final_url;
    task.total_bytes = probe.total_bytes;
    task.supports_ranges = probe.supports_ranges;
    task.etag = probe.etag;
    task.last_modified = probe.last_modified;
    task.segments = build_segments(probe.total_bytes, desired_connections, probe.supports_ranges);
    task.connections = task.segments.len();
    task.requested_connections = Some(desired_connections);
    reset_task_progress(task);
}

async fn probe_url_cancellable(
    client: &reqwest::Client,
    url: &str,
    request_headers: Option<&HashMap<String, String>>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> Option<Result<ProbeResult, String>> {
    let probe_fut = probe_url_with_headers(client, url, request_headers);
    tokio::pin!(probe_fut);
    loop {
        if *cancel_rx.borrow() {
            return None;
        }
        tokio::select! {
            res = &mut probe_fut => return Some(res),
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return None;
                }
            }
        }
    }
}

async fn run_download_with_control(
    app: Option<AppHandle>,
    state: Arc<AppState>,
    id: String,
    run_id: u64,
    mut cancel_rx: watch::Receiver<bool>,
    finalized_filename: Arc<std::sync::Mutex<Option<String>>>,
) {
    let mut restarted_on_change = false;

    let outcome = loop {
        if *cancel_rx.borrow() {
            break RunOutcome::Paused;
        }

        let resume_meta = {
            let tasks = state.tasks.read().await;
            let Some(task) = tasks.iter().find(|t| t.id == id) else {
                return;
            };
            let has_progress = task.downloaded_bytes > 0
                || task
                    .segments
                    .iter()
                    .any(|s| s.downloaded_bytes > 0 || s.status == DownloadStatus::Completed);
            let can_resume_ranged = supports_ranged_resume(task) && has_progress;
            if can_resume_ranged {
                task.total_bytes.map(|total| {
                    (
                        part_file_path(&task.save_dir, &task.filename),
                        total,
                        task.url.clone(),
                        task.request_headers.clone(),
                        task.etag.is_some() || task.last_modified.is_some(),
                    )
                })
            } else {
                None
            }
        };

        let (part_valid, changed_probe) = match resume_meta {
            Some((part_path, total, url, headers, has_validator)) => {
                let valid_file = is_part_file_valid_for_resume(&part_path, total).await;
                if valid_file && has_validator {
                    match probe_url_cancellable(&state.client, &url, headers.as_ref(), &mut cancel_rx).await {
                        Some(probe_res) => (true, probe_res.ok()),
                        None => (true, None),
                    }
                } else {
                    (valid_file, None)
                }
            }
            None => (true, None),
        };

        if *cancel_rx.borrow() {
            break RunOutcome::Paused;
        }

        let task_snapshot = {
            let mut tasks = state.tasks.write().await;
            if !state.is_current_run(&id, run_id) {
                return;
            }
            let Some(task) = tasks.iter_mut().find(|t| t.id == id) else {
                return;
            };

            if !supports_ranged_resume(task) || !part_valid {
                reset_task_progress(task);
            } else if let Some(probe) = changed_probe {
                if remote_resource_changed(task, &probe) {
                    apply_reprobe_reset(task, probe);
                } else if probe.final_url.is_some() {
                    task.final_url = probe.final_url;
                }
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

        let _ = state.db.update_task_if_exists_async(task_snapshot.clone()).await;
        if !state.is_current_run(&id, run_id) {
            return;
        }
        emit_task(app.as_ref(), &task_snapshot);

        match execute_transfer(
            app.as_ref(),
            &state,
            &task_snapshot,
            run_id,
            cancel_rx.clone(),
            Some(&finalized_filename),
        )
        .await
        {
            Ok(TransferOutcome::Finished(final_name)) => {
                break RunOutcome::Completed(final_name);
            }
            Ok(TransferOutcome::Cancelled) => break RunOutcome::Paused,
            Ok(TransferOutcome::ResourceChanged) if !restarted_on_change => {
                restarted_on_change = true;
                match probe_url_cancellable(
                    &state.client,
                    &task_snapshot.url,
                    task_snapshot.request_headers.as_ref(),
                    &mut cancel_rx,
                )
                .await
                {
                    Some(Ok(probe)) => {
                        let mut tasks = state.tasks.write().await;
                        if state.is_current_run(&id, run_id) {
                            if let Some(task) = tasks.iter_mut().find(|t| t.id == id) {
                                apply_reprobe_reset(task, probe);
                            }
                        }
                    }
                    Some(Err(_)) => {
                        let mut tasks = state.tasks.write().await;
                        if state.is_current_run(&id, run_id) {
                            if let Some(task) = tasks.iter_mut().find(|t| t.id == id) {
                                reset_task_progress(task);
                                task.etag = None;
                                task.last_modified = None;
                                task.final_url = None;
                            }
                        }
                    }
                    None => break RunOutcome::Paused,
                }
            }
            Ok(TransferOutcome::ResourceChanged) => {
                break RunOutcome::Failed(
                    "Remote file changed during transfer; please retry".to_string(),
                );
            }
            Ok(TransferOutcome::ChecksumMismatch(msg)) => {
                break RunOutcome::ChecksumFailed(msg);
            }
            Err(err) => break RunOutcome::Failed(err),
        }
    };

    let final_snapshot = {
        let mut tasks = state.tasks.write().await;
        if !state.is_current_run(&id, run_id) {
            None
        } else if let Some(task) = tasks.iter_mut().find(|t| t.id == id) {
            apply_run_outcome(task, outcome);
            Some(task.clone())
        } else {
            None
        }
    };

    if let Some(task) = final_snapshot {
        // Skip SQLite/UI finalization if a newer resume run already claimed this task ID.
        if state.is_current_run(&id, run_id) {
            let _ = state.db.update_task_if_exists_async(task.clone()).await;
            emit_task(app.as_ref(), &task);
        }
    }
}

struct PositionalFile {
    #[cfg(any(windows, unix))]
    file: std::fs::File,
    #[cfg(not(any(windows, unix)))]
    file: std::sync::Mutex<std::fs::File>,
}

impl PositionalFile {
    fn new(file: std::fs::File) -> Self {
        Self {
            #[cfg(any(windows, unix))]
            file,
            #[cfg(not(any(windows, unix)))]
            file: std::sync::Mutex::new(file),
        }
    }

    fn write_all_at(&self, mut buf: &[u8], mut offset: u64) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            while !buf.is_empty() {
                let written = self.file.seek_write(buf, offset)?;
                if written == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "failed to write whole buffer",
                    ));
                }
                buf = &buf[written..];
                offset += written as u64;
            }
            Ok(())
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            let _ = &mut buf;
            let _ = &mut offset;
            self.file.write_all_at(buf, offset)
        }
        #[cfg(not(any(windows, unix)))]
        {
            use std::io::{Seek, SeekFrom, Write};
            let _ = &mut buf;
            let _ = &mut offset;
            let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
            guard.seek(SeekFrom::Start(offset))?;
            guard.write_all(buf)
        }
    }
}

struct SegmentCoord {
    start_byte: u64,
    end_byte: u64,
    cursor: u64,
    downloaded_bytes: u64,
    completed: bool,
}

enum ChunkClaim {
    Take { len: usize, reached_end: bool },
    Done,
}

struct TransferProgress {
    segments: Mutex<Vec<SegmentCoord>>,
}

fn max_segments_for_task(initial_segments: usize) -> usize {
    initial_segments
        .saturating_mul(2)
        .clamp(initial_segments.max(1), MAX_DYNAMIC_SEGMENTS)
}

impl TransferProgress {
    fn from_task(task: &DownloadTask) -> Self {
        let segments = task
            .segments
            .iter()
            .map(|seg| SegmentCoord {
                start_byte: seg.start_byte,
                end_byte: seg.end_byte,
                cursor: seg.start_byte + seg.downloaded_bytes,
                downloaded_bytes: seg.downloaded_bytes,
                completed: seg.status == DownloadStatus::Completed,
            })
            .collect();
        Self {
            segments: Mutex::new(segments),
        }
    }

    fn lock_segments(&self) -> MutexGuard<'_, Vec<SegmentCoord>> {
        self.segments
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn segment_end_byte(&self, seg_index: usize) -> Option<u64> {
        let coords = self.lock_segments();
        coords.get(seg_index).map(|seg| seg.end_byte)
    }

    fn sync_cursor(&self, seg_index: usize, offset: u64) {
        let mut coords = self.lock_segments();
        if let Some(seg) = coords.get_mut(seg_index) {
            seg.cursor = offset;
        }
    }

    fn claim_chunk(&self, seg_index: usize, incoming_len: usize) -> ChunkClaim {
        let mut coords = self.lock_segments();
        let Some(seg) = coords.get_mut(seg_index) else {
            return ChunkClaim::Done;
        };
        if seg.cursor > seg.end_byte {
            return ChunkClaim::Done;
        }
        let max_allowed = seg.end_byte - seg.cursor + 1;
        let take_len = (incoming_len as u64).min(max_allowed);
        seg.cursor += take_len;
        let reached_end = seg.cursor > seg.end_byte;
        ChunkClaim::Take {
            len: take_len as usize,
            reached_end,
        }
    }

    /// Splits the trailing half of the largest remaining active segment when a fast
    /// worker finishes early. Returns the newly claimed segment if eligible.
    fn try_steal_segment(&self, max_segments: usize) -> Option<SegmentProgress> {
        let mut coords = self.lock_segments();
        if coords.len() >= max_segments {
            return None;
        }
        let mut victim_idx: Option<usize> = None;
        let mut largest_remaining: u64 = 0;

        for (idx, seg) in coords.iter().enumerate() {
            if seg.completed || seg.cursor > seg.end_byte {
                continue;
            }
            let remaining = (seg.end_byte - seg.cursor) + 1;
            if remaining >= MIN_STEAL_SPLIT_BYTES && remaining > largest_remaining {
                largest_remaining = remaining;
                victim_idx = Some(idx);
            }
        }

        let idx = victim_idx?;
        let new_index = coords.len();
        let victim = &mut coords[idx];
        let split_offset = victim.cursor + largest_remaining / 2;
        if split_offset <= victim.cursor || split_offset > victim.end_byte {
            return None;
        }
        let old_end = victim.end_byte;
        victim.end_byte = split_offset - 1;

        coords.push(SegmentCoord {
            start_byte: split_offset,
            end_byte: old_end,
            cursor: split_offset,
            downloaded_bytes: 0,
            completed: false,
        });

        Some(SegmentProgress {
            index: new_index,
            start_byte: split_offset,
            end_byte: old_end,
            downloaded_bytes: 0,
            status: DownloadStatus::Downloading,
        })
    }

    fn add_written_bytes(&self, seg_index: usize, len: u64) {
        let mut coords = self.lock_segments();
        if let Some(seg) = coords.get_mut(seg_index) {
            seg.downloaded_bytes = seg.downloaded_bytes.saturating_add(len);
        }
    }

    fn mark_segment_completed(&self, seg_index: usize) {
        let mut coords = self.lock_segments();
        if let Some(seg) = coords.get_mut(seg_index) {
            seg.completed = true;
        }
    }

    fn apply_to_task(&self, task: &mut DownloadTask) -> u64 {
        let coords = self.lock_segments();
        let mut total_downloaded = 0u64;
        for (idx, coord) in coords.iter().enumerate() {
            total_downloaded += coord.downloaded_bytes;
            if let Some(seg) = task.segments.get_mut(idx) {
                seg.start_byte = coord.start_byte;
                seg.end_byte = coord.end_byte;
                seg.downloaded_bytes = coord.downloaded_bytes;
                if coord.completed {
                    seg.status = DownloadStatus::Completed;
                }
            } else {
                let status = if coord.completed {
                    DownloadStatus::Completed
                } else {
                    DownloadStatus::Downloading
                };
                task.segments.push(SegmentProgress {
                    index: idx,
                    start_byte: coord.start_byte,
                    end_byte: coord.end_byte,
                    downloaded_bytes: coord.downloaded_bytes,
                    status,
                });
            }
        }
        task.downloaded_bytes = total_downloaded;
        total_downloaded
    }
}

async fn sync_task_progress(state: &Arc<AppState>, task_id: &str, progress: &TransferProgress) {
    let mut tasks = state.tasks.write().await;
    if let Some(task) = tasks.iter_mut().find(|t| t.id == task_id) {
        progress.apply_to_task(task);
    }
}

async fn write_vec_at_offset(
    file: Arc<PositionalFile>,
    mut buf: Vec<u8>,
    offset: u64,
) -> Result<Vec<u8>, (Vec<u8>, String)> {
    tokio::task::spawn_blocking(move || {
        let res = file.write_all_at(&buf, offset);
        buf.clear();
        match res {
            Ok(()) => Ok(buf),
            Err(e) => Err((buf, format!("File write failed: {e}"))),
        }
    })
    .await
    .map_err(|e| (Vec::new(), format!("File write task panicked: {e}")))?
}

async fn write_chunk_at_offset<B: AsRef<[u8]> + Send + 'static>(
    file: Arc<PositionalFile>,
    chunk: B,
    offset: u64,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        file.write_all_at(chunk.as_ref(), offset)
            .map_err(|e| format!("File write failed: {e}"))
    })
    .await
    .map_err(|e| format!("File write task panicked: {e}"))?
}

async fn execute_transfer(
    app: Option<&AppHandle>,
    state: &Arc<AppState>,
    task: &DownloadTask,
    run_id: u64,
    cancel_rx: watch::Receiver<bool>,
    finalized_filename: Option<&Arc<std::sync::Mutex<Option<String>>>>,
) -> Result<TransferOutcome, String> {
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

    let shared_file = Arc::new(PositionalFile::new(file.into_std().await));
    let progress = Arc::new(TransferProgress::from_task(task));

    // Spawn throttled 150ms progress ticker reading lock-free atomics
    let ticker_app = app.cloned();
    let ticker_state = Arc::clone(state);
    let ticker_progress = Arc::clone(&progress);
    let ticker_id = task.id.clone();
    let mut ticker_cancel = cancel_rx.clone();
    let (done_tx, mut done_rx) = watch::channel(false);
    let initial_bytes = task.downloaded_bytes;
    let ticker_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(150));
        let mut last_bytes = initial_bytes;
        let mut last_instant = Instant::now();
        let mut tick_count: u32 = 0;
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    tick_count = tick_count.wrapping_add(1);
                    let now = Instant::now();
                    let elapsed = now.duration_since(last_instant).as_secs_f64().max(0.05);
                    let mut snapshot = None;
                    {
                        let mut tasks = ticker_state.tasks.write().await;
                        if !ticker_state.is_current_run(&ticker_id, run_id) {
                            break;
                        }
                        if let Some(t) = tasks.iter_mut().find(|t| t.id == ticker_id) {
                            let downloaded = ticker_progress.apply_to_task(t);
                            let delta = downloaded.saturating_sub(last_bytes);
                            let speed = delta as f64 / elapsed;
                            t.speed_bps = speed;
                            t.eta_seconds = match t.total_bytes {
                                Some(total) if speed > 1.0 && total > downloaded => {
                                    Some((total - downloaded) as f64 / speed)
                                }
                                _ => None,
                            };
                            last_bytes = downloaded;
                            last_instant = now;
                            snapshot = Some(t.clone());
                        }
                    }
                    if let Some(t) = snapshot {
                        if !ticker_state.is_current_run(&ticker_id, run_id) {
                            break;
                        }
                        emit_task(ticker_app.as_ref(), &t);
                        if tick_count % DB_CHECKPOINT_TICKS == 0 {
                            let _ = ticker_state.db.update_task_if_exists_async(t).await;
                        }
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
    let effective_url = task.effective_url().to_string();
    let request_headers = task.request_headers.clone();
    let task_host_queue =
        state
            .host_queues
            .register_task(&effective_url, &task.id, task.connections.max(1));
    let queue = task_host_queue.queue();
    let supports_ranges = supports_ranged_resume(task);
    let if_range = if supports_ranges {
        if_range_validator(task.etag.as_deref(), task.last_modified.as_deref()).map(ToString::to_string)
    } else {
        None
    };

    let mut handles = Vec::with_capacity(task.segments.len());
    let expected_total = task.total_bytes;
    let max_segments = max_segments_for_task(task.segments.len());
    let global_limiter = Arc::clone(&state.global_limiter);
    let task_limiter = task
        .speed_limit_bps
        .filter(|&bps| bps > 0)
        .map(|bps| Arc::new(TokenBucketLimiter::new(Some(bps))));
    for seg in &task.segments {
        if seg.status == DownloadStatus::Completed {
            continue;
        }
        let client = state.client.clone();
        let task_id_clone = task.id.clone();
        let url = effective_url.clone();
        let request_headers_clone = request_headers.clone();
        let progress_ref = Arc::clone(&progress);
        let file_ref = Arc::clone(&shared_file);
        let mut current_seg = seg.clone();
        let if_range_clone = if_range.clone();
        let cancel = cancel_rx.clone();
        let abort = abort_rx.clone();
        let queue_ref = Arc::clone(&queue);
        let global_limiter_ref = Arc::clone(&global_limiter);
        let task_limiter_ref = task_limiter.clone();

        handles.push(tokio::spawn(async move {
            loop {
                download_segment(
                    task_id_clone.clone(),
                    client.clone(),
                    url.clone(),
                    request_headers_clone.clone(),
                    Arc::clone(&progress_ref),
                    Arc::clone(&file_ref),
                    current_seg,
                    supports_ranges,
                    expected_total,
                    if_range_clone.clone(),
                    cancel.clone(),
                    abort.clone(),
                    Arc::clone(&queue_ref),
                    Arc::clone(&global_limiter_ref),
                    task_limiter_ref.clone(),
                )
                .await?;

                let can_steal = supports_ranges && !*cancel.borrow() && !*abort.borrow();
                if !can_steal {
                    return Ok(());
                }
                match progress_ref.try_steal_segment(max_segments) {
                    Some(stolen) => {
                        current_seg = stolen;
                    }
                    None => return Ok(()),
                }
            }
        }));
    }

    let mut first_error: Option<SegmentOutcomeError> = None;
    for h in handles {
        match h.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) if first_error.is_none() => {
                first_error = Some(e);
                let _ = abort_tx.send(true);
            }
            Err(e) if first_error.is_none() => {
                first_error = Some(SegmentOutcomeError::Fatal(format!("Worker panicked: {e}")));
                let _ = abort_tx.send(true);
            }
            _ => {}
        }
    }
    drop(task_host_queue);

    let _ = done_tx.send(true);
    let _ = ticker_handle.await;
    if state.is_current_run(&task.id, run_id) {
        sync_task_progress(state, &task.id, &progress).await;
    }

    if *cancel_rx.borrow() {
        return Ok(TransferOutcome::Cancelled);
    }
    if let Some(err) = first_error {
        return match err {
            SegmentOutcomeError::ResourceChanged => Ok(TransferOutcome::ResourceChanged),
            SegmentOutcomeError::Fatal(msg) => Err(msg),
        };
    }

    if *cancel_rx.borrow() || !state.is_current_run(&task.id, run_id) {
        return Ok(TransferOutcome::Cancelled);
    }

    drop(shared_file);
    if let Some(expected_hash) = task.sha256_expected.as_deref() {
        match verify_file_sha256(&part_path, expected_hash, Some(cancel_rx.clone())).await {
            Ok(()) => {}
            Err(ChecksumError::Cancelled) => return Ok(TransferOutcome::Cancelled),
            Err(err @ ChecksumError::Mismatch { .. }) => {
                // Remove corrupted .part so retrying re-downloads cleanly instead of
                // re-hashing the same bad bytes forever.
                let _ = tokio::fs::remove_file(&part_path).await;
                return Ok(TransferOutcome::ChecksumMismatch(err.to_string()));
            }
            Err(ChecksumError::Failed(msg)) => return Err(msg),
        }
        if *cancel_rx.borrow() || !state.is_current_run(&task.id, run_id) {
            return Ok(TransferOutcome::Cancelled);
        }
    }
    let finalized = finalize_part_file(&part_path, &final_path).await?;
    let final_name = finalized
        .file_name()
        .and_then(|n| n.to_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| task.filename.clone());
    if let Some(slot) = finalized_filename {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(final_name.clone());
    }
    Ok(TransferOutcome::Finished(final_name))
}

enum AttemptOutcome {
    Completed,
    Yielded,
}

enum SegmentOutcomeError {
    ResourceChanged,
    Fatal(String),
}

struct SegmentAttemptError {
    message: String,
    retryable: bool,
    resource_changed: bool,
    status: Option<reqwest::StatusCode>,
    retry_after_secs: Option<u64>,
}

impl SegmentAttemptError {
    fn fatal(message: String) -> Self {
        Self {
            message,
            retryable: false,
            resource_changed: false,
            status: None,
            retry_after_secs: None,
        }
    }

    fn resource_changed() -> Self {
        Self {
            message: "Remote file changed (If-Range mismatch)".to_string(),
            retryable: false,
            resource_changed: true,
            status: Some(reqwest::StatusCode::OK),
            retry_after_secs: None,
        }
    }
}

async fn flush_write_buffer(
    file: &Arc<PositionalFile>,
    progress: &TransferProgress,
    seg_index: usize,
    current_offset: &mut u64,
    write_buf: &mut Vec<u8>,
) -> Result<(), SegmentAttemptError> {
    if write_buf.is_empty() {
        return Ok(());
    }
    let len = write_buf.len() as u64;
    let buf = std::mem::take(write_buf);
    match write_vec_at_offset(Arc::clone(file), buf, *current_offset).await {
        Ok(returned_buf) => {
            *write_buf = returned_buf;
            *current_offset += len;
            progress.add_written_bytes(seg_index, len);
            Ok(())
        }
        Err((returned_buf, message)) => {
            *write_buf = returned_buf;
            Err(SegmentAttemptError::fatal(message))
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn download_segment(
    task_id: String,
    client: reqwest::Client,
    url: String,
    request_headers: Option<HashMap<String, String>>,
    progress: Arc<TransferProgress>,
    file: Arc<PositionalFile>,
    seg: SegmentProgress,
    supports_ranges: bool,
    expected_total: Option<u64>,
    if_range: Option<String>,
    mut cancel_rx: watch::Receiver<bool>,
    mut abort_rx: watch::Receiver<bool>,
    queue: Arc<ConnectionQueue>,
    global_limiter: Arc<TokenBucketLimiter>,
    task_limiter: Option<Arc<TokenBucketLimiter>>,
) -> Result<(), SegmentOutcomeError> {
    let mut current_offset = seg.start_byte + seg.downloaded_bytes;
    let mut write_buf = Vec::with_capacity(WRITE_BUFFER_CAPACITY);
    let mut attempt: u32 = 0;
    let mut rate_limit_attempts: u32 = 0;

    loop {
        if *cancel_rx.borrow() || *abort_rx.borrow() {
            return Ok(());
        }

        let Some(permit) = queue.acquire(&task_id, &mut cancel_rx, &mut abort_rx).await else {
            return Ok(());
        };

        let offset_before = current_offset;
        progress.sync_cursor(seg.index, current_offset);
        let result = attempt_segment_transfer(
            &client,
            &url,
            request_headers.as_ref(),
            &progress,
            &file,
            &seg,
            supports_ranges,
            expected_total,
            if_range.as_deref(),
            &mut current_offset,
            &mut write_buf,
            &mut cancel_rx,
            &mut abort_rx,
            &global_limiter,
            task_limiter.as_deref(),
            &permit,
        )
        .await;
        drop(permit);

        match result {
            Ok(AttemptOutcome::Completed) => {
                queue.on_segment_completed();
                return Ok(());
            }
            Ok(AttemptOutcome::Yielded) => {
                attempt = 0;
                continue;
            }
            Err(err) if err.resource_changed => return Err(SegmentOutcomeError::ResourceChanged),
            Err(err) if err.status == Some(reqwest::StatusCode::TOO_MANY_REQUESTS) => {
                if rate_limit_attempts >= MAX_RATE_LIMIT_RETRIES {
                    return Err(SegmentOutcomeError::Fatal(err.message));
                }
                rate_limit_attempts += 1;
                let _ = queue.on_rate_limited(err.retry_after_secs);
            }
            Err(err) if err.retryable => {
                if current_offset > offset_before {
                    attempt = 0;
                }
                if attempt >= MAX_SEGMENT_RETRIES {
                    return Err(SegmentOutcomeError::Fatal(err.message));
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
            Err(err) => return Err(SegmentOutcomeError::Fatal(err.message)),
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn attempt_segment_transfer(
    client: &reqwest::Client,
    url: &str,
    request_headers: Option<&HashMap<String, String>>,
    progress: &TransferProgress,
    file: &Arc<PositionalFile>,
    seg: &SegmentProgress,
    supports_ranges: bool,
    expected_total: Option<u64>,
    if_range: Option<&str>,
    current_offset: &mut u64,
    write_buf: &mut Vec<u8>,
    cancel_rx: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
    global_limiter: &TokenBucketLimiter,
    task_limiter: Option<&TokenBucketLimiter>,
    permit: &QueuePermit,
) -> Result<AttemptOutcome, SegmentAttemptError> {
    write_buf.clear();

    let mut req = client.get(url);
    let extra_headers = build_header_map(request_headers);
    if !extra_headers.is_empty() {
        req = req.headers(extra_headers);
    }
    let request_end_byte = if supports_ranges {
        let end_byte = progress.segment_end_byte(seg.index).unwrap_or(seg.end_byte);
        if *current_offset > end_byte {
            progress.mark_segment_completed(seg.index);
            return Ok(AttemptOutcome::Completed);
        }
        req = req.header(RANGE, format!("bytes={}-{}", *current_offset, end_byte));
        if let Some(validator) = if_range {
            req = req.header(IF_RANGE, validator);
        }
        end_byte
    } else {
        seg.end_byte
    };

    let send_fut = req.send();
    tokio::pin!(send_fut);
    let resp = loop {
        if *cancel_rx.borrow() || *abort_rx.borrow() {
            return Ok(AttemptOutcome::Completed);
        }
        tokio::select! {
            res = &mut send_fut => {
                break res.map_err(|e| SegmentAttemptError {
                    message: format_reqwest_error(
                        &format!("Segment {} request failed", seg.index),
                        &e,
                    ),
                    retryable: supports_ranges || *current_offset == 0,
                    resource_changed: false,
                    status: None,
                    retry_after_secs: None,
                })?;
            }
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Ok(AttemptOutcome::Completed);
                }
            }
            _ = abort_rx.changed() => {
                if *abort_rx.borrow() {
                    return Ok(AttemptOutcome::Completed);
                }
            }
        }
    };

    let status = resp.status();
    if supports_ranges && if_range.is_some() && status == reqwest::StatusCode::OK {
        return Err(SegmentAttemptError::resource_changed());
    }

    let retry_after_secs = parse_retry_after_seconds(resp.headers().get(RETRY_AFTER));
    validate_segment_response_status(seg.index, status, supports_ranges).map_err(|msg| {
        SegmentAttemptError {
            message: msg,
            retryable: is_retryable_status(status),
            resource_changed: false,
            status: Some(status),
            retry_after_secs,
        }
    })?;

    if supports_ranges {
        let content_range = resp
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok());
        validate_segment_content_range(
            seg.index,
            content_range,
            *current_offset,
            request_end_byte,
            expected_total,
        )
        .map_err(|err| match err {
            ContentRangeError::ResourceChanged(msg) => SegmentAttemptError {
                message: msg,
                retryable: false,
                resource_changed: true,
                status: Some(status),
                retry_after_secs: None,
            },
            ContentRangeError::Invalid(msg) => SegmentAttemptError::fatal(msg),
        })?;
    }

    let mut stream = resp.bytes_stream();
    let mut last_flush = Instant::now();

    loop {
        let next_chunk = tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;
                    return Ok(AttemptOutcome::Completed);
                }
                continue;
            }
            _ = abort_rx.changed() => {
                if *abort_rx.borrow() {
                    let _ = flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await;
                    return Ok(AttemptOutcome::Completed);
                }
                continue;
            }
            chunk = stream.next() => chunk,
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };
        let bytes = match chunk_res {
            Ok(b) => b,
            Err(e) => {
                flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;
                return Err(SegmentAttemptError {
                    message: format!("Stream read error: {e}"),
                    retryable: supports_ranges || *current_offset == 0,
                    resource_changed: false,
                    status: None,
                    retry_after_secs: None,
                });
            }
        };
        if bytes.is_empty() {
            continue;
        }

        let exceeds_boundary = supports_ranges
            && exceeds_segment_boundary(
                *current_offset,
                write_buf.len(),
                bytes.len(),
                request_end_byte,
            );
        if exceeds_boundary {
            flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;
            return Err(SegmentAttemptError::fatal(format!(
                "Segment {} exceeded boundary (end byte {})",
                seg.index, request_end_byte
            )));
        }

        let rate_allowed = acquire_rate_limit(
            global_limiter,
            task_limiter,
            bytes.len() as u64,
            cancel_rx,
            abort_rx,
        )
        .await;
        if !rate_allowed {
            let _ = flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await;
            return Ok(AttemptOutcome::Completed);
        }

        let (write_slice, reached_end) = if supports_ranges {
            match progress.claim_chunk(seg.index, bytes.len()) {
                ChunkClaim::Done => {
                    flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;
                    progress.mark_segment_completed(seg.index);
                    return Ok(AttemptOutcome::Completed);
                }
                ChunkClaim::Take { len, reached_end } => (bytes.slice(..len), reached_end),
            }
        } else {
            (bytes, false)
        };

        let buffer_would_overflow =
            !write_buf.is_empty() && write_buf.len() + write_slice.len() > WRITE_BUFFER_CAPACITY;
        if buffer_would_overflow {
            flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;
            last_flush = Instant::now();
        }

        let is_large_direct_chunk =
            write_buf.is_empty() && write_slice.len() >= WRITE_BUFFER_CAPACITY;
        if is_large_direct_chunk {
            let len = write_slice.len() as u64;
            write_chunk_at_offset(Arc::clone(file), write_slice, *current_offset)
                .await
                .map_err(SegmentAttemptError::fatal)?;
            *current_offset += len;
            progress.add_written_bytes(seg.index, len);
            last_flush = Instant::now();
            if reached_end {
                progress.mark_segment_completed(seg.index);
                return Ok(AttemptOutcome::Completed);
            }
            let current_end = progress.segment_end_byte(seg.index).unwrap_or(request_end_byte);
            let should_yield = supports_ranges && *current_offset <= current_end && permit.try_begin_yield();
            if should_yield {
                return Ok(AttemptOutcome::Yielded);
            }
            continue;
        }

        write_buf.extend_from_slice(&write_slice);
        let should_flush_buffer = reached_end
            || write_buf.len() >= WRITE_BUFFER_CAPACITY
            || last_flush.elapsed() >= WRITE_FLUSH_INTERVAL;
        if should_flush_buffer {
            flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;
            last_flush = Instant::now();
            if !reached_end {
                let current_end = progress.segment_end_byte(seg.index).unwrap_or(request_end_byte);
                let should_yield =
                    supports_ranges && *current_offset <= current_end && permit.try_begin_yield();
                if should_yield {
                    return Ok(AttemptOutcome::Yielded);
                }
            }
        }
        if reached_end {
            progress.mark_segment_completed(seg.index);
            return Ok(AttemptOutcome::Completed);
        }
    }

    flush_write_buffer(file, progress, seg.index, current_offset, write_buf).await?;

    let current_end = progress.segment_end_byte(seg.index).unwrap_or(request_end_byte);
    let ended_prematurely = supports_ranges && *current_offset <= current_end;
    if ended_prematurely {
        return Err(SegmentAttemptError {
            message: format!(
                "Segment {} ended early at byte {} (expected through {})",
                seg.index,
                current_offset.saturating_sub(1),
                current_end
            ),
            retryable: true,
            resource_changed: false,
            status: None,
            retry_after_secs: None,
        });
    }

    progress.mark_segment_completed(seg.index);

    Ok(AttemptOutcome::Completed)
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
    task.supports_ranges && task.total_bytes.is_some_and(|total| total > 0)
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

#[derive(Debug, PartialEq, Eq)]
enum ContentRangeError {
    Invalid(String),
    ResourceChanged(String),
}

fn parse_content_range_header(header_val: &str) -> Option<(u64, u64, Option<u64>)> {
    let mut parts = header_val.trim().split_ascii_whitespace();
    let unit = parts.next()?;
    let range_spec = parts.next()?;
    if parts.next().is_some() || !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }

    let (range_part, total_part) = range_spec.split_once('/')?;
    if range_part == "*" {
        return None;
    }
    let (start_str, end_str) = range_part.split_once('-')?;
    let start = start_str.parse::<u64>().ok()?;
    let end = end_str.parse::<u64>().ok()?;
    if start > end {
        return None;
    }

    let total = if total_part == "*" {
        None
    } else {
        let parsed = total_part.parse::<u64>().ok()?;
        if parsed <= end {
            return None;
        }
        Some(parsed)
    };

    Some((start, end, total))
}

fn validate_segment_content_range(
    seg_index: usize,
    content_range: Option<&str>,
    expected_start: u64,
    expected_end: u64,
    expected_total: Option<u64>,
) -> Result<(), ContentRangeError> {
    let raw = content_range.map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| {
        ContentRangeError::Invalid(format!(
            "Segment {seg_index} missing Content-Range header on HTTP 206 response"
        ))
    })?;

    let (start, end, total) = parse_content_range_header(raw).ok_or_else(|| {
        ContentRangeError::Invalid(format!(
            "Segment {seg_index} invalid Content-Range header: {raw}"
        ))
    })?;

    let total_mismatch = matches!((expected_total, total), (Some(exp), Some(actual)) if exp != actual);
    if total_mismatch {
        return Err(ContentRangeError::ResourceChanged(format!(
            "Segment {seg_index} remote total size changed (Content-Range: {raw})"
        )));
    }
    if start != expected_start {
        return Err(ContentRangeError::Invalid(format!(
            "Segment {seg_index} Content-Range start {start} did not match requested offset {expected_start}"
        )));
    }
    if end > expected_end {
        return Err(ContentRangeError::Invalid(format!(
            "Segment {seg_index} Content-Range end {end} exceeded segment boundary {expected_end}"
        )));
    }

    Ok(())
}

fn exceeds_segment_boundary(
    current_offset: u64,
    buffered_len: usize,
    incoming_len: usize,
    seg_end_byte: u64,
) -> bool {
    let segment_limit = seg_end_byte.saturating_add(1);
    let buffered_end = current_offset.saturating_add(buffered_len as u64);
    let remaining = segment_limit.saturating_sub(buffered_end);
    (incoming_len as u64) > remaining
}

pub(crate) fn emit_task(app: Option<&AppHandle>, task: &DownloadTask) {
    if let Some(app_handle) = app {
        let _ = app_handle.emit(PROGRESS_EVENT, task);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        apply_reprobe_reset, apply_run_outcome, build_segments, compute_retry_delay,
        exceeds_segment_boundary, execute_transfer, if_range_validator,
        is_part_file_valid_for_resume, is_retryable_status, mark_task_completed,
        parse_content_disposition_filename, parse_content_range_header, parse_retry_after_seconds,
        percent_decode, remove_cancel_token_if_run, reset_task_progress, sanitize_filename,
        supports_ranged_resume, validate_segment_content_range, validate_segment_response_status,
        write_vec_at_offset, ChunkClaim, ContentRangeError, PositionalFile,
        ProbeResult, RunOutcome, TransferOutcome, TransferProgress, MIN_STEAL_SPLIT_BYTES,
    };
    use crate::models::{
        ActiveTaskControl, AppState, DownloadStatus, DownloadTask, FileCategory,
    };
    use tokio::sync::watch;
    use reqwest::header::HeaderValue;
    use reqwest::StatusCode;
    use std::sync::Arc;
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
            final_url: None,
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
            requested_connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments,
            etag: None,
            last_modified: None,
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
    fn non_range_resume_resets_byte_counters() {
        let mut segments = build_segments(Some(1024), 8, false);
        segments[0].downloaded_bytes = 512;
        segments[0].status = DownloadStatus::Paused;
        let mut task = DownloadTask {
            id: "dl-nonrange".to_string(),
            url: "https://example.com/file.bin".to_string(),
            final_url: None,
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
            requested_connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments,
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };

        assert!(!supports_ranged_resume(&task));
        task.supports_ranges = true;
        task.total_bytes = Some(0);
        assert!(!supports_ranged_resume(&task));
        task.total_bytes = Some(1);
        assert!(supports_ranged_resume(&task));

        task.supports_ranges = false;
        task.total_bytes = Some(1024);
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

    #[test]
    fn transfer_progress_atomics_sync_to_task_accurately() {
        let mut segments = build_segments(Some(1024 * 1024), 4, true);
        segments[0].downloaded_bytes = 100;
        let mut task = DownloadTask {
            id: "dl-atomics".to_string(),
            url: "https://example.com/file.bin".to_string(),
            final_url: None,
            filename: "file.bin".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Documents,
            total_bytes: Some(1024 * 1024),
            downloaded_bytes: 100,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 4,
            requested_connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments,
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };

        let progress = TransferProgress::from_task(&task);
        progress.add_written_bytes(0, 400);
        progress.add_written_bytes(2, 1024);
        progress.mark_segment_completed(2);

        let total = progress.apply_to_task(&mut task);
        assert_eq!(total, 1524);
        assert_eq!(task.downloaded_bytes, 1524);
        assert_eq!(task.segments[0].downloaded_bytes, 500);
        assert_eq!(task.segments[2].downloaded_bytes, 1024);
        assert_eq!(task.segments[2].status, DownloadStatus::Completed);
        assert_eq!(task.segments[1].status, DownloadStatus::Queued);
    }

    #[tokio::test]
    async fn positional_file_concurrent_writes_preserve_disjoint_segments() {
        let mut temp_path = std::env::temp_dir();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        temp_path.push(format!("kinetixdm_pos_test_{unique}.part"));

        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .read(true)
            .truncate(true)
            .open(&temp_path)
            .unwrap();
        file.set_len(256).unwrap();
        let positional = Arc::new(PositionalFile::new(file));

        let mut handles = Vec::new();
        for seg_idx in 0u8..4 {
            let file_ref = Arc::clone(&positional);
            handles.push(tokio::spawn(async move {
                let payload = vec![seg_idx + 1; 64];
                let returned = write_vec_at_offset(file_ref, payload, u64::from(seg_idx) * 64)
                    .await
                    .unwrap();
                assert!(returned.is_empty());
                assert!(returned.capacity() >= 64);
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        drop(positional);

        let written = tokio::fs::read(&temp_path).await.unwrap();
        assert_eq!(written.len(), 256);
        assert!(written[0..64].iter().all(|&b| b == 1));
        assert!(written[64..128].iter().all(|&b| b == 2));
        assert!(written[128..192].iter().all(|&b| b == 3));
        assert!(written[192..256].iter().all(|&b| b == 4));

        let _ = tokio::fs::remove_file(&temp_path).await;
    }

    #[test]
    fn if_range_validator_prefers_strong_etag_then_last_modified() {
        assert_eq!(
            if_range_validator(Some("\"strong-1\""), Some("Wed, 21 Oct 2015 07:28:00 GMT")),
            Some("\"strong-1\"")
        );
        assert_eq!(
            if_range_validator(Some("W/\"weak-1\""), Some("Wed, 21 Oct 2015 07:28:00 GMT")),
            Some("Wed, 21 Oct 2015 07:28:00 GMT")
        );
        assert_eq!(if_range_validator(Some("W/\"weak-1\""), None), None);
    }

    #[test]
    fn apply_reprobe_reset_preserves_requested_connections_across_fallback() {
        let mut task = DownloadTask {
            id: "dl-reprobe".to_string(),
            url: "https://example.com/file.bin".to_string(),
            final_url: None,
            filename: "file.bin".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Documents,
            total_bytes: Some(2 * 1024 * 1024),
            downloaded_bytes: 128,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Paused,
            supports_ranges: true,
            connections: 8,
            requested_connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: build_segments(Some(2 * 1024 * 1024), 8, true),
            etag: Some("\"v1\"".to_string()),
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };

        apply_reprobe_reset(
            &mut task,
            ProbeResult {
                final_url: None,
                total_bytes: Some(2 * 1024 * 1024),
                supports_ranges: false,
                suggested_filename: None,
                etag: Some("\"v2\"".to_string()),
                last_modified: None,
                suggested_referer: None,
            },
        );
        assert_eq!(task.connections, 1);
        assert_eq!(task.segments.len(), 1);
        assert_eq!(task.requested_connections, Some(8));

        apply_reprobe_reset(
            &mut task,
            ProbeResult {
                final_url: None,
                total_bytes: Some(2 * 1024 * 1024),
                supports_ranges: true,
                suggested_filename: None,
                etag: Some("\"v3\"".to_string()),
                last_modified: None,
                suggested_referer: None,
            },
        );
        assert_eq!(task.connections, 8);
        assert_eq!(task.segments.len(), 8);
        assert_eq!(task.requested_connections, Some(8));
    }

    #[tokio::test]
    async fn stale_run_guard_protects_newer_run_tokens_and_state() {
        let state = AppState::new();
        let run_1 = state.claim_run_id("dl-race");
        let (tx1, _rx1) = watch::channel(false);
        let (_dtx1, drx1) = watch::channel(false);
        {
            let mut tokens = state.cancel_tokens.write().await;
            tokens.insert(
                "dl-race".to_string(),
                ActiveTaskControl {
                    run_id: run_1,
                    cancel_tx: tx1,
                    done_rx: drx1,
                    finalized_filename: Arc::new(std::sync::Mutex::new(None)),
                },
            );
        }

        let run_2 = state.claim_run_id("dl-race");
        assert!(!state.is_current_run("dl-race", run_1));
        assert!(state.is_current_run("dl-race", run_2));

        let (tx2, _rx2) = watch::channel(false);
        let (_dtx2, drx2) = watch::channel(false);
        {
            let mut tokens = state.cancel_tokens.write().await;
            tokens.insert(
                "dl-race".to_string(),
                ActiveTaskControl {
                    run_id: run_2,
                    cancel_tx: tx2,
                    done_rx: drx2,
                    finalized_filename: Arc::new(std::sync::Mutex::new(None)),
                },
            );
        }

        remove_cancel_token_if_run(&state, "dl-race", run_1).await;
        assert_eq!(
            state
                .cancel_tokens
                .read()
                .await
                .get("dl-race")
                .map(|c| c.run_id),
            Some(run_2)
        );

        remove_cancel_token_if_run(&state, "dl-race", run_2).await;
        assert!(!state.cancel_tokens.read().await.contains_key("dl-race"));

        state.clear_run_id("dl-race");
        assert!(!state.is_current_run("dl-race", run_2));
    }

    #[test]
    fn apply_run_outcome_maps_completed_paused_and_failed_explicitly() {
        let mut segments = build_segments(Some(1024 * 1024), 2, true);
        segments[0].status = DownloadStatus::Completed;
        segments[0].downloaded_bytes = 512 * 1024;
        segments[1].status = DownloadStatus::Downloading;
        segments[1].downloaded_bytes = 128;

        let base_task = DownloadTask {
            id: "dl-outcome".to_string(),
            url: "https://example.com/archive.zip".to_string(),
            final_url: None,
            filename: "archive.zip".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Compressed,
            total_bytes: Some(1024 * 1024),
            downloaded_bytes: 512 * 1024 + 128,
            speed_bps: 4096.0,
            eta_seconds: Some(10.0),
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 2,
            requested_connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments,
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };

        let mut checksum_failed = base_task.clone();
        apply_run_outcome(
            &mut checksum_failed,
            RunOutcome::ChecksumFailed("SHA-256 mismatch".to_string()),
        );
        assert_eq!(checksum_failed.status, DownloadStatus::Error);
        assert_eq!(checksum_failed.downloaded_bytes, 0);
        assert_eq!(
            checksum_failed.error_message.as_deref(),
            Some("SHA-256 mismatch")
        );
        assert!(checksum_failed
            .segments
            .iter()
            .all(|s| s.downloaded_bytes == 0 && s.status != DownloadStatus::Completed));

        let mut completed = base_task.clone();
        apply_run_outcome(&mut completed, RunOutcome::Completed("archive (1).zip".to_string()));
        assert_eq!(completed.status, DownloadStatus::Completed);
        assert_eq!(completed.filename, "archive (1).zip");
        assert_eq!(completed.speed_bps, 0.0);
        assert_eq!(completed.eta_seconds, None);
        assert_eq!(completed.downloaded_bytes, 1024 * 1024);
        assert!(completed.segments.iter().all(|s| s.status == DownloadStatus::Completed));

        let mut paused = base_task.clone();
        apply_run_outcome(&mut paused, RunOutcome::Paused);
        assert_eq!(paused.status, DownloadStatus::Paused);
        assert_eq!(paused.speed_bps, 0.0);
        assert_eq!(paused.eta_seconds, None);
        assert_eq!(paused.segments[0].status, DownloadStatus::Completed);
        assert_eq!(paused.segments[1].status, DownloadStatus::Paused);

        let mut failed = base_task;
        apply_run_outcome(&mut failed, RunOutcome::Failed("disk full".to_string()));
        assert_eq!(failed.status, DownloadStatus::Error);
        assert_eq!(failed.error_message.as_deref(), Some("disk full"));
        assert_eq!(failed.segments[0].status, DownloadStatus::Completed);
        assert_eq!(failed.segments[1].status, DownloadStatus::Error);
    }

    #[tokio::test]
    async fn execute_transfer_returns_cancelled_when_cancel_signal_is_set() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("kinetixdm_cancel_test_{unique}"));
        let state = Arc::new(AppState::new());
        let task = DownloadTask {
            id: "dl-cancel".to_string(),
            url: "http://127.0.0.1:9/unreachable.bin".to_string(),
            final_url: None,
            filename: "unreachable.bin".to_string(),
            save_dir: temp_dir.to_string_lossy().to_string(),
            category: FileCategory::Documents,
            total_bytes: Some(1024),
            downloaded_bytes: 0,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 1,
            requested_connections: Some(1),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: build_segments(Some(1024), 1, true),
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };
        let run_id = state.claim_run_id(&task.id);
        let (_cancel_tx, cancel_rx) = watch::channel(true);

        let outcome = execute_transfer(None, &state, &task, run_id, cancel_rx, None)
            .await
            .unwrap();
        assert!(matches!(outcome, TransferOutcome::Cancelled));
        assert!(temp_dir.join("unreachable.bin.part").exists());
        assert!(!temp_dir.join("unreachable.bin").exists());

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }

    #[test]
    fn content_range_parsing_and_validation_enforce_bounds() {
        assert_eq!(
            parse_content_range_header("bytes 0-99/1000"),
            Some((0, 99, Some(1000)))
        );
        assert_eq!(
            parse_content_range_header("Bytes 50-99/*"),
            Some((50, 99, None))
        );
        assert_eq!(parse_content_range_header("bytes */1000"), None);
        assert_eq!(parse_content_range_header("bytes 100-50/1000"), None);
        assert_eq!(parse_content_range_header("bytes 0-1000/1000"), None);
        assert_eq!(parse_content_range_header("items 0-10/20"), None);

        assert!(validate_segment_content_range(0, Some("bytes 100-199/500"), 100, 199, Some(500)).is_ok());
        // Valid subrange shorter than requested end is allowed; premature-EOF retry fetches the rest.
        assert!(validate_segment_content_range(0, Some("bytes 100-149/500"), 100, 199, Some(500)).is_ok());
        assert!(matches!(
            validate_segment_content_range(0, None, 100, 199, Some(500)),
            Err(ContentRangeError::Invalid(_))
        ));
        assert!(matches!(
            validate_segment_content_range(0, Some("bytes 0-199/500"), 100, 199, Some(500)),
            Err(ContentRangeError::Invalid(_))
        ));
        assert!(matches!(
            validate_segment_content_range(0, Some("bytes 100-200/500"), 100, 199, Some(500)),
            Err(ContentRangeError::Invalid(_))
        ));
        assert!(matches!(
            validate_segment_content_range(0, Some("bytes 100-199/600"), 100, 199, Some(500)),
            Err(ContentRangeError::ResourceChanged(_))
        ));

        assert!(!exceeds_segment_boundary(100, 0, 100, 199));
        assert!(exceeds_segment_boundary(100, 0, 101, 199));
        assert!(!exceeds_segment_boundary(100, 50, 50, 199));
        assert!(exceeds_segment_boundary(100, 50, 51, 199));
    }

    #[test]
    fn work_stealing_splits_largest_segment_and_clips_victim_chunks() {
        let total = 2 * MIN_STEAL_SPLIT_BYTES * 2; // 1 MiB
        let mut task = DownloadTask {
            id: "dl-steal".to_string(),
            url: "https://example.com/file.bin".to_string(),
            final_url: None,
            filename: "file.bin".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Compressed,
            total_bytes: Some(total),
            downloaded_bytes: 0,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 2,
            requested_connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: build_segments(Some(total), 2, true),
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };

        let progress = TransferProgress::from_task(&task);
        // Mark segment 0 complete so segment 1 is stolen.
        let seg0_len = task.segments[0].end_byte - task.segments[0].start_byte + 1;
        progress.add_written_bytes(0, seg0_len);
        progress.mark_segment_completed(0);

        // Advance victim cursor slightly into segment 1.
        let seg1_start = task.segments[1].start_byte;
        let seg1_orig_end = task.segments[1].end_byte;
        assert!(matches!(
            progress.claim_chunk(1, 64 * 1024),
            ChunkClaim::Take { len: 65_536, reached_end: false }
        ));
        progress.add_written_bytes(1, 64 * 1024);

        // Thief steals trailing half of segment 1.
        let stolen = progress.try_steal_segment(4).expect("should steal segment");
        assert_eq!(stolen.index, 2);
        assert_eq!(stolen.end_byte, seg1_orig_end);
        let victim_new_end = progress.segment_end_byte(1).unwrap();
        assert_eq!(victim_new_end + 1, stolen.start_byte);

        // Victim chunk crossing the shrunk boundary must be clipped cleanly.
        let remaining_victim = (victim_new_end - (seg1_start + 64 * 1024) + 1) as usize;
        match progress.claim_chunk(1, remaining_victim + 4096) {
            ChunkClaim::Take { len, reached_end } => {
                assert_eq!(len, remaining_victim);
                assert!(reached_end);
            }
            ChunkClaim::Done => panic!("expected clipped chunk"),
        }
        assert!(matches!(progress.claim_chunk(1, 1024), ChunkClaim::Done));
        progress.add_written_bytes(1, remaining_victim as u64);
        progress.mark_segment_completed(1);

        // Respect max_segments cap.
        assert!(progress.try_steal_segment(3).is_none());

        progress.apply_to_task(&mut task);
        assert_eq!(task.segments.len(), 3);
        let mut sorted = task.segments.clone();
        sorted.sort_by_key(|s| s.start_byte);
        assert_eq!(sorted[0].start_byte, 0);
        assert_eq!(sorted[0].end_byte + 1, sorted[1].start_byte);
        assert_eq!(sorted[1].end_byte + 1, sorted[2].start_byte);
        assert_eq!(sorted[2].end_byte, total - 1);
    }

    #[test]
    fn sanitize_request_headers_keeps_allowed_and_strips_overrides() {
        let mut raw = std::collections::HashMap::new();
        raw.insert("Referer".to_string(), "https://site.example/page".to_string());
        raw.insert("Cookie".to_string(), "sid=abc123".to_string());
        raw.insert("User-Agent".to_string(), "Mozilla/5.0".to_string());
        raw.insert("Host".to_string(), "evil.example".to_string());
        raw.insert("Range".to_string(), "bytes=0-1".to_string());
        raw.insert("Authorization".to_string(), "bad\r\nInjected: 1".to_string());

        let cleaned = super::sanitize_request_headers(Some(&raw)).unwrap();
        assert_eq!(cleaned.get("referer").map(String::as_str), Some("https://site.example/page"));
        assert_eq!(cleaned.get("cookie").map(String::as_str), Some("sid=abc123"));
        assert_eq!(cleaned.get("user-agent").map(String::as_str), Some("Mozilla/5.0"));
        assert!(!cleaned.contains_key("host"));
        assert!(!cleaned.contains_key("range"));
        assert!(!cleaned.contains_key("authorization"));
    }

    #[test]
    fn same_origin_referer_and_challenge_detection_are_well_formed() {
        assert_eq!(
            super::same_origin_referer("https://cdn.example.com/path/file.zip?x=1").as_deref(),
            Some("https://cdn.example.com/")
        );
        assert_eq!(
            super::same_origin_referer("http://127.0.0.1:8080/a.bin").as_deref(),
            Some("http://127.0.0.1:8080/")
        );
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("cf-mitigated", HeaderValue::from_static("challenge"));
        assert!(super::is_cloudflare_challenge(&headers));
        headers.insert("cf-mitigated", HeaderValue::from_static("none"));
        assert!(!super::is_cloudflare_challenge(&headers));
    }

    #[test]
    fn format_error_with_hint_surfaces_root_cause_and_abrupt_close_guidance() {
        let closed = super::format_error_with_hint(
            "Failed to reach URL",
            &[
                "error sending request for url (https://fsn1-speed.hetzner.com/1GB.bin)"
                    .to_string(),
                "connection closed before message completed".to_string(),
            ],
        );
        assert!(closed.contains("connection closed before message completed"));
        assert!(closed.contains("server closed the connection without responding"));

        let dns = super::format_error_with_hint(
            "Failed to reach URL",
            &[
                "error sending request".to_string(),
                "no such host is known".to_string(),
            ],
        );
        assert_eq!(
            dns,
            "Failed to reach URL: error sending request: no such host is known"
        );
    }

    #[test]
    fn work_stealing_skips_segments_smaller_than_threshold() {
        let total = MIN_STEAL_SPLIT_BYTES;
        let task = DownloadTask {
            id: "dl-small".to_string(),
            url: "https://example.com/small.bin".to_string(),
            final_url: None,
            filename: "small.bin".to_string(),
            save_dir: "Downloads".to_string(),
            category: FileCategory::Compressed,
            total_bytes: Some(total),
            downloaded_bytes: 0,
            speed_bps: 0.0,
            eta_seconds: None,
            status: DownloadStatus::Downloading,
            supports_ranges: true,
            connections: 2,
            requested_connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: build_segments(Some(total), 2, true),
            etag: None,
            last_modified: None,
            error_message: None,
            created_at: "0".to_string(),
        };
        let progress = TransferProgress::from_task(&task);
        assert!(progress.try_steal_segment(8).is_none());
    }
}
