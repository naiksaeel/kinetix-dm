use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kinetixdm_lib::commands::downloads::{
    create_and_enqueue_download, pause_download_by_id, remove_download_by_id,
    resume_download_by_id,
};
use kinetixdm_lib::db::Database;
use kinetixdm_lib::models::{AddDownloadRequest, AppSettings, AppState, DownloadStatus, DownloadTask};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::RwLock;

#[derive(Clone, Debug)]
struct LoggedRequest {
    method: String,
    range: Option<String>,
    if_range: Option<String>,
}

struct MockServerState {
    payload: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
    supports_ranges: bool,
    content_disposition: Option<String>,
    chunk_size: usize,
    chunk_delay: Option<Duration>,
    slow_range_delay: Option<(usize, usize, Duration)>,
    rate_limit_429_remaining: AtomicUsize,
    requests: std::sync::Mutex<Vec<LoggedRequest>>,
}

impl MockServerState {
    fn new(payload: Vec<u8>) -> Self {
        Self {
            payload,
            etag: Some("\"v1-etag\"".to_string()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".to_string()),
            supports_ranges: true,
            content_disposition: None,
            chunk_size: 32 * 1024,
            chunk_delay: None,
            slow_range_delay: None,
            rate_limit_429_remaining: AtomicUsize::new(0),
            requests: std::sync::Mutex::new(Vec::new()),
        }
    }
}

async fn start_mock_server(server_state: Arc<RwLock<MockServerState>>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let state_ref = Arc::clone(&server_state);
            tokio::spawn(async move {
                let _ = handle_connection(stream, state_ref).await;
            });
        }
    });

    addr
}

async fn handle_connection(
    mut stream: TcpStream,
    server_state: Arc<RwLock<MockServerState>>,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 1024];
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 32 * 1024 {
            return Ok(());
        }
    }

    let raw_req = String::from_utf8_lossy(&buf);
    let mut lines = raw_req.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let method = request_line.split_whitespace().next().unwrap_or("GET").to_string();

    let mut range_hdr: Option<String> = None;
    let mut if_range_hdr: Option<String> = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                range_hdr = Some(v.trim().to_string());
            } else if k.eq_ignore_ascii_case("if-range") {
                if_range_hdr = Some(v.trim().to_string());
            }
        }
    }

    let (
        payload,
        etag,
        last_modified,
        supports_ranges,
        content_disposition,
        chunk_size,
        chunk_delay,
        slow_range_delay,
        send_429,
    ) = {
        let guard = server_state.read().await;
        guard.requests.lock().unwrap().push(LoggedRequest {
            method: method.clone(),
            range: range_hdr.clone(),
            if_range: if_range_hdr.clone(),
        });
        let hit_429 = method == "GET"
            && guard
                .rate_limit_429_remaining
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                    if v > 0 {
                        Some(v - 1)
                    } else {
                        None
                    }
                })
                .is_ok();
        (
            guard.payload.clone(),
            guard.etag.clone(),
            guard.last_modified.clone(),
            guard.supports_ranges,
            guard.content_disposition.clone(),
            guard.chunk_size.max(1024),
            guard.chunk_delay,
            guard.slow_range_delay,
            hit_429,
        )
    };

    if send_429 {
        let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        stream.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    let total = payload.len();
    let mut extra_headers = String::new();
    if let Some(tag) = &etag {
        extra_headers.push_str(&format!("ETag: {tag}\r\n"));
    }
    if let Some(lm) = &last_modified {
        extra_headers.push_str(&format!("Last-Modified: {lm}\r\n"));
    }
    if let Some(cd) = &content_disposition {
        extra_headers.push_str(&format!("Content-Disposition: {cd}\r\n"));
    }
    if supports_ranges {
        extra_headers.push_str("Accept-Ranges: bytes\r\n");
    }

    if method == "HEAD" {
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n{extra_headers}Connection: close\r\n\r\n"
        );
        stream.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    let if_range_matches = match if_range_hdr.as_deref() {
        Some(val) => {
            etag.as_deref() == Some(val) || last_modified.as_deref() == Some(val)
        }
        None => true,
    };

    if supports_ranges && if_range_matches {
        if let Some(range_val) = range_hdr.as_deref().and_then(|s| s.strip_prefix("bytes=")) {
            if total == 0 {
                let resp = "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                stream.write_all(resp.as_bytes()).await?;
                return Ok(());
            }
            if let Some((start_s, end_s)) = range_val.split_once('-') {
                let start = start_s.parse::<usize>().unwrap_or(0);
                let end = if end_s.is_empty() {
                    total.saturating_sub(1)
                } else {
                    end_s.parse::<usize>().unwrap_or(total.saturating_sub(1))
                };
                if start < total && start <= end {
                    let clamped_end = end.min(total - 1);
                    let slice = &payload[start..=clamped_end];
                    let effective_delay = slow_range_delay
                        .and_then(|(slow_start, slow_end, d)| {
                            (start >= slow_start && start < slow_end).then_some(d)
                        })
                        .or(chunk_delay);
                    let header = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{clamped_end}/{total}\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n",
                        slice.len()
                    );
                    stream.write_all(header.as_bytes()).await?;
                    write_chunked(&mut stream, slice, chunk_size, effective_delay).await?;
                    return Ok(());
                }
            }
        }
    }

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n{extra_headers}Connection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes()).await?;
    write_chunked(&mut stream, &payload, chunk_size, chunk_delay).await?;
    Ok(())
}

async fn write_chunked(
    stream: &mut TcpStream,
    data: &[u8],
    chunk_size: usize,
    delay: Option<Duration>,
) -> std::io::Result<()> {
    for chunk in data.chunks(chunk_size) {
        if let Some(d) = delay {
            tokio::time::sleep(d).await;
        }
        if stream.write_all(chunk).await.is_err() {
            return Ok(());
        }
    }
    Ok(())
}

fn make_temp_dir(label: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("kinetixdm_it_{label}_{unique}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn build_pattern_bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| seed.wrapping_add((i % 251) as u8).wrapping_mul(31))
        .collect()
}

async fn wait_for_task<F>(state: &Arc<AppState>, id: &str, timeout: Duration, pred: F) -> DownloadTask
where
    F: Fn(&DownloadTask) -> bool,
{
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        {
            let tasks = state.tasks.read().await;
            if let Some(t) = tasks.iter().find(|t| t.id == id) {
                if pred(t) {
                    return t.clone();
                }
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for task {id}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn multi_connection_range_download_reconstructs_exact_payload() {
    let payload = build_pattern_bytes(1024 * 1024 + 137, 7);
    let server_state = Arc::new(RwLock::new(MockServerState {
        content_disposition: Some("attachment; filename=\"payload%20test.bin\"".to_string()),
        ..MockServerState::new(payload.clone())
    }));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("multi");
    let db_path = temp_dir.join("kinetix.db");
    let db = Arc::new(Database::open_path(&db_path).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());
    {
        let mut settings = state.settings.write().await;
        *settings = AppSettings {
            default_save_dir: temp_dir.to_string_lossy().to_string(),
            ..AppSettings::default()
        };
    }

    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/files/raw.bin"),
            filename: None,
            save_dir: None,
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    assert_eq!(created.filename, "payload test.bin");
    assert_eq!(created.connections, 4);
    assert_eq!(created.etag.as_deref(), Some("\"v1-etag\""));

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;

    assert_eq!(completed.status, DownloadStatus::Completed, "err={:?}", completed.error_message);
    assert_eq!(completed.downloaded_bytes as usize, payload.len());

    let disk_bytes = tokio::fs::read(temp_dir.join(&completed.filename))
        .await
        .unwrap();
    assert_eq!(disk_bytes, payload);

    // Confirm If-Range header was sent on GET segment requests.
    let logged = server_state.read().await.requests.lock().unwrap().clone();
    assert!(logged.iter().any(|r| {
        r.method == "GET" && r.range.is_some() && r.if_range.as_deref() == Some("\"v1-etag\"")
    }));

    // Confirm SQLite persisted completion.
    let reopened = Database::open_path(&db_path).unwrap();
    let persisted = reopened.load_tasks_and_recover().unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].status, DownloadStatus::Completed);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn single_stream_fallback_downloads_when_ranges_unsupported() {
    let payload = build_pattern_bytes(300 * 1024, 19);
    let server_state = Arc::new(RwLock::new(MockServerState {
        supports_ranges: false,
        ..MockServerState::new(payload.clone())
    }));
    let addr = start_mock_server(server_state).await;

    let temp_dir = make_temp_dir("single");
    let state = Arc::new(AppState::new());
    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/stream.iso"),
            filename: None,
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    assert_eq!(created.connections, 1);
    assert!(!created.supports_ranges);

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(completed.status, DownloadStatus::Completed);

    let disk_bytes = tokio::fs::read(temp_dir.join(&completed.filename))
        .await
        .unwrap();
    assert_eq!(disk_bytes, payload);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_and_resume_across_simulated_restart_via_sqlite() {
    let payload = build_pattern_bytes(512 * 1024, 42);
    let server_state = Arc::new(RwLock::new(MockServerState {
        chunk_size: 16 * 1024,
        chunk_delay: Some(Duration::from_millis(35)),
        ..MockServerState::new(payload.clone())
    }));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("restart");
    let db_path = temp_dir.join("kinetix.db");
    let task_id = {
        let db = Arc::new(Database::open_path(&db_path).unwrap());
        let state = Arc::new(AppState::from_database(db).unwrap());
        let created = create_and_enqueue_download(
            None,
            Arc::clone(&state),
            AddDownloadRequest {
                url: format!("http://{addr}/big.bin"),
                filename: Some("big.bin".to_string()),
                save_dir: Some(temp_dir.to_string_lossy().to_string()),
                connections: Some(4),
                speed_limit_bps: None,
                sha256_expected: None,
                request_headers: None,
            },
        )
        .await
        .unwrap();

        let _ = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
            t.downloaded_bytes > 0
        })
        .await;
        pause_download_by_id(&state, &created.id).await.unwrap();

        let paused = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
            t.status == DownloadStatus::Paused
        })
        .await;
        assert!(paused.downloaded_bytes > 0);
        assert!(paused.downloaded_bytes < payload.len() as u64);
        created.id
    };

    // Speed up remainder and simulate app restart with a fresh Database + AppState.
    server_state.write().await.chunk_delay = None;
    let db2 = Arc::new(Database::open_path(&db_path).unwrap());
    let state2 = Arc::new(AppState::from_database(db2).unwrap());
    assert!(resume_download_by_id(None, Arc::clone(&state2), task_id.clone())
        .await
        .unwrap());

    let completed = wait_for_task(&state2, &task_id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(completed.status, DownloadStatus::Completed, "err={:?}", completed.error_message);

    let disk_bytes = tokio::fs::read(temp_dir.join("big.bin")).await.unwrap();
    assert_eq!(disk_bytes, payload);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn etag_mismatch_on_resume_restarts_cleanly_with_new_payload() {
    let payload_v1 = build_pattern_bytes(512 * 1024, 3);
    let payload_v2 = build_pattern_bytes(600 * 1024, 99);
    let server_state = Arc::new(RwLock::new(MockServerState {
        chunk_size: 16 * 1024,
        chunk_delay: Some(Duration::from_millis(35)),
        ..MockServerState::new(payload_v1.clone())
    }));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("etag_change");
    let state = Arc::new(AppState::new());
    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/release.bin"),
            filename: Some("release.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let _ = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        t.downloaded_bytes > 0
    })
    .await;
    pause_download_by_id(&state, &created.id).await.unwrap();
    let _ = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        t.status == DownloadStatus::Paused
    })
    .await;

    // Server swaps file and ETag while paused.
    {
        let mut srv = server_state.write().await;
        srv.payload = payload_v2.clone();
        srv.etag = Some("\"v2-etag\"".to_string());
        srv.chunk_delay = None;
    }

    assert!(resume_download_by_id(None, Arc::clone(&state), created.id.clone())
        .await
        .unwrap());

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(completed.status, DownloadStatus::Completed, "err={:?}", completed.error_message);
    assert_eq!(completed.etag.as_deref(), Some("\"v2-etag\""));

    let disk_bytes = tokio::fs::read(temp_dir.join("release.bin")).await.unwrap();
    assert_eq!(disk_bytes, payload_v2);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn handles_429_retry_after_and_clean_remove_with_file_delete() {
    let payload = build_pattern_bytes(320 * 1024, 55);
    let server_state = Arc::new(RwLock::new(MockServerState::new(payload.clone())));
    server_state
        .write()
        .await
        .rate_limit_429_remaining
        .store(2, Ordering::SeqCst);
    let addr = start_mock_server(server_state).await;

    let temp_dir = make_temp_dir("429_remove");
    let db_path = temp_dir.join("kinetix.db");
    let db = Arc::new(Database::open_path(&db_path).unwrap());
    let state = Arc::new(AppState::from_database(db).unwrap());

    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/limited.bin"),
            filename: Some("limited.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(15), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(completed.status, DownloadStatus::Completed, "err={:?}", completed.error_message);

    let file_path = temp_dir.join("limited.bin");
    assert_eq!(tokio::fs::read(&file_path).await.unwrap(), payload);

    remove_download_by_id(&state, &created.id, true).await.unwrap();
    assert!(!file_path.exists());
    assert!(state.tasks.read().await.is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn active_removal_waits_for_worker_shutdown_and_deletes_part_file() {
    let payload = build_pattern_bytes(512 * 1024, 77);
    let server_state = Arc::new(RwLock::new(MockServerState {
        chunk_size: 16 * 1024,
        chunk_delay: Some(Duration::from_millis(40)),
        ..MockServerState::new(payload)
    }));
    let addr = start_mock_server(server_state).await;

    let temp_dir = make_temp_dir("active_delete");
    let db_path = temp_dir.join("kinetix.db");
    let db = Arc::new(Database::open_path(&db_path).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/active.bin"),
            filename: Some("active.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let part_path = temp_dir.join("active.bin.part");
    let _ = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        t.downloaded_bytes > 0 && part_path.exists()
    })
    .await;

    remove_download_by_id(&state, &created.id, true).await.unwrap();
    assert!(!part_path.exists(), ".part file should be deleted after worker shutdown");
    assert!(!temp_dir.join("active.bin").exists());

    // Confirm no late ticker/finalization re-inserts the removed task.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!part_path.exists());
    assert!(db.load_tasks_and_recover().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn active_removal_without_file_delete_waits_for_worker_shutdown() {
    let payload = build_pattern_bytes(512 * 1024, 91);
    let server_state = Arc::new(RwLock::new(MockServerState {
        chunk_size: 16 * 1024,
        chunk_delay: Some(Duration::from_millis(40)),
        ..MockServerState::new(payload)
    }));
    let addr = start_mock_server(server_state).await;

    let temp_dir = make_temp_dir("active_remove_keep_file");
    let db_path = temp_dir.join("kinetix.db");
    let db = Arc::new(Database::open_path(&db_path).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/keep.bin"),
            filename: Some("keep.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let part_path = temp_dir.join("keep.bin.part");
    let _ = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        t.downloaded_bytes > 0 && part_path.exists()
    })
    .await;

    remove_download_by_id(&state, &created.id, false).await.unwrap();
    assert!(
        !state.cancel_tokens.read().await.contains_key(&created.id),
        "worker control token should be cleared before remove_download_by_id returns"
    );
    assert!(part_path.exists(), ".part file should be preserved when delete_file is false");
    assert!(state.tasks.read().await.is_empty());
    assert!(db.load_tasks_and_recover().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejects_206_with_mismatched_content_range_instead_of_corrupting() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let total = 300 * 1024usize;
    let body = vec![0xAAu8; 150 * 1024];

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let chunk = body.clone();
            tokio::spawn(async move {
                let mut req_buf = [0u8; 4096];
                let _ = stream.read(&mut req_buf).await;
                let req = String::from_utf8_lossy(&req_buf);
                if req.starts_with("HEAD ") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else {
                    // Always respond with offset 0 regardless of requested segment start.
                    let resp = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{total}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        chunk.len() - 1,
                        chunk.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.write_all(&chunk).await;
                }
            });
        }
    });

    let temp_dir = make_temp_dir("bad_content_range");
    let state = Arc::new(AppState::new());
    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/corrupt.bin"),
            filename: Some("corrupt.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let finished = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(finished.status, DownloadStatus::Error);
    assert!(
        finished
            .error_message
            .as_deref()
            .is_some_and(|m| m.contains("Content-Range")),
        "unexpected error: {:?}",
        finished.error_message
    );
    assert!(!temp_dir.join("corrupt.bin").exists());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_ranged_file_completes_without_range_416() {
    let server_state = Arc::new(RwLock::new(MockServerState::new(Vec::new())));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("empty_file");
    let state = Arc::new(AppState::new());
    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/empty.txt"),
            filename: Some("empty.txt".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(
        completed.status,
        DownloadStatus::Completed,
        "err={:?}",
        completed.error_message
    );
    assert_eq!(completed.total_bytes, Some(0));
    assert_eq!(completed.downloaded_bytes, 0);
    assert!(tokio::fs::read(temp_dir.join("empty.txt")).await.unwrap().is_empty());

    let logged = server_state.read().await.requests.lock().unwrap().clone();
    assert!(logged.iter().any(|r| r.method == "GET" && r.range.is_none()));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapid_pause_then_resume_does_not_overwrite_with_stale_paused_status() {
    let payload: Vec<u8> = (0..(512 * 1024)).map(|i| ((i * 19 + 5) % 251) as u8).collect();
    let mut mock = MockServerState::new(payload.clone());
    mock.chunk_size = 16 * 1024;
    mock.chunk_delay = Some(Duration::from_millis(15));
    let server_state = Arc::new(RwLock::new(mock));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("rapid_pause_resume");
    let db = Arc::new(Database::open_path(&temp_dir.join("state.db")).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/rapid.bin"),
            filename: Some("rapid.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let _ = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        t.downloaded_bytes > 0
    })
    .await;

    pause_download_by_id(&state, &created.id).await.unwrap();
    let paused = wait_for_task(&state, &created.id, Duration::from_secs(5), |t| {
        t.status == DownloadStatus::Paused
    })
    .await;
    assert_eq!(paused.status, DownloadStatus::Paused);

    // Trigger resume immediately as Paused is observed, racing with exiting worker cleanup.
    let resumed = resume_download_by_id(None, Arc::clone(&state), created.id.clone())
        .await
        .unwrap();
    assert!(resumed);

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(
        completed.status,
        DownloadStatus::Completed,
        "err={:?}",
        completed.error_message
    );
    assert_eq!(
        tokio::fs::read(temp_dir.join("rapid.bin")).await.unwrap(),
        payload
    );

    let persisted = db.load_tasks_and_recover().unwrap();
    let saved = persisted.iter().find(|t| t.id == created.id).unwrap();
    assert_eq!(saved.status, DownloadStatus::Completed);
    assert_eq!(saved.downloaded_bytes as usize, payload.len());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_enforces_max_concurrent_and_promotes_pending_automatically() {
    let payload: Vec<u8> = (0..(128 * 1024)).map(|i| ((i * 23 + 11) % 251) as u8).collect();
    let mut mock = MockServerState::new(payload.clone());
    mock.chunk_size = 16 * 1024;
    mock.chunk_delay = Some(Duration::from_millis(60));
    let server_state = Arc::new(RwLock::new(mock));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("queue_max_concurrent");
    let db = Arc::new(Database::open_path(&temp_dir.join("state.db")).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());
    {
        let mut settings = state.settings.write().await;
        settings.max_concurrent_downloads = 1;
    }

    let make_req = |name: &str| AddDownloadRequest {
        url: format!("http://{addr}/{name}"),
        filename: Some(name.to_string()),
        save_dir: Some(temp_dir.to_string_lossy().to_string()),
        connections: Some(1),
        speed_limit_bps: None,
        sha256_expected: None,
        request_headers: None,
    };

    let q1 = create_and_enqueue_download(None, Arc::clone(&state), make_req("q1.bin"))
        .await
        .unwrap();
    let q2 = create_and_enqueue_download(None, Arc::clone(&state), make_req("q2.bin"))
        .await
        .unwrap();
    let q3 = create_and_enqueue_download(None, Arc::clone(&state), make_req("q3.bin"))
        .await
        .unwrap();

    let _ = wait_for_task(&state, &q1.id, Duration::from_secs(5), |t| {
        t.status == DownloadStatus::Downloading
    })
    .await;

    assert_eq!(state.queue.active_count(), 1);
    assert_eq!(state.queue.pending_count(), 2);
    {
        let tasks = state.tasks.read().await;
        assert_eq!(tasks.iter().find(|t| t.id == q2.id).unwrap().status, DownloadStatus::Queued);
        assert_eq!(tasks.iter().find(|t| t.id == q3.id).unwrap().status, DownloadStatus::Queued);
    }

    // Pausing a queued (non-active) download removes it from the queue immediately.
    pause_download_by_id(&state, &q2.id).await.unwrap();
    assert_eq!(state.queue.pending_count(), 1);
    {
        let tasks = state.tasks.read().await;
        assert_eq!(tasks.iter().find(|t| t.id == q2.id).unwrap().status, DownloadStatus::Paused);
    }

    // Remove chunk delay so q1 completes and q3 auto-promotes to completion.
    server_state.write().await.chunk_delay = None;

    let q1_done = wait_for_task(&state, &q1.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    let q3_done = wait_for_task(&state, &q3.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;

    assert_eq!(q1_done.status, DownloadStatus::Completed, "err={:?}", q1_done.error_message);
    assert_eq!(q3_done.status, DownloadStatus::Completed, "err={:?}", q3_done.error_message);
    assert_eq!(tokio::fs::read(temp_dir.join("q1.bin")).await.unwrap(), payload);
    assert_eq!(tokio::fs::read(temp_dir.join("q3.bin")).await.unwrap(), payload);

    // Paused q2 must not have auto-started when slots freed up.
    {
        let tasks = state.tasks.read().await;
        assert_eq!(tasks.iter().find(|t| t.id == q2.id).unwrap().status, DownloadStatus::Paused);
    }
    assert_eq!(state.queue.active_count(), 0);
    assert_eq!(state.queue.pending_count(), 0);

    // Resuming q2 now completes cleanly as well.
    assert!(resume_download_by_id(None, Arc::clone(&state), q2.id.clone()).await.unwrap());
    let q2_done = wait_for_task(&state, &q2.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(q2_done.status, DownloadStatus::Completed, "err={:?}", q2_done.error_message);
    assert_eq!(tokio::fs::read(temp_dir.join("q2.bin")).await.unwrap(), payload);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rate_limiter_enforces_global_and_per_download_caps_and_persists_limit() {
    let payload: Vec<u8> = (0..(256 * 1024)).map(|i| ((i * 29 + 3) % 251) as u8).collect();
    let mut mock = MockServerState::new(payload.clone());
    mock.chunk_size = 16 * 1024;
    let server_state = Arc::new(RwLock::new(mock));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("rate_limiter_caps");
    let db = Arc::new(Database::open_path(&temp_dir.join("state.db")).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    // 1. Global cap at 256 KiB/s across 4 segments should take ~1.0 s for 256 KiB.
    state.global_limiter.set_rate(Some(256 * 1024));
    let global_start = std::time::Instant::now();
    let global_task = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/global.bin"),
            filename: Some("global.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let global_done = wait_for_task(&state, &global_task.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    let global_elapsed = global_start.elapsed();
    assert_eq!(
        global_done.status,
        DownloadStatus::Completed,
        "err={:?}",
        global_done.error_message
    );
    assert_eq!(
        tokio::fs::read(temp_dir.join("global.bin")).await.unwrap(),
        payload
    );
    assert!(
        global_elapsed >= Duration::from_millis(850) && global_elapsed <= Duration::from_millis(2500),
        "expected ~1s under 256 KiB/s global cap, got {:?}",
        global_elapsed
    );

    // 2. Per-download cap tighter than global cap should bind and persist in SQLite.
    state.global_limiter.set_rate(Some(1024 * 1024));
    let per_dl_start = std::time::Instant::now();
    let per_dl_task = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/per_dl.bin"),
            filename: Some("per_dl.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: Some(256 * 1024),
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let per_dl_done = wait_for_task(&state, &per_dl_task.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    let per_dl_elapsed = per_dl_start.elapsed();
    assert_eq!(
        per_dl_done.status,
        DownloadStatus::Completed,
        "err={:?}",
        per_dl_done.error_message
    );
    assert_eq!(
        tokio::fs::read(temp_dir.join("per_dl.bin")).await.unwrap(),
        payload
    );
    assert!(
        per_dl_elapsed >= Duration::from_millis(850) && per_dl_elapsed <= Duration::from_millis(2500),
        "expected ~1s under 256 KiB/s per-download cap, got {:?}",
        per_dl_elapsed
    );

    let persisted = db.load_tasks_and_recover().unwrap();
    let saved = persisted.iter().find(|t| t.id == per_dl_task.id).unwrap();
    assert_eq!(saved.speed_limit_bps, Some(256 * 1024));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_stealing_splits_slow_segment_and_reconstructs_exact_payload() {
    let payload: Vec<u8> = build_pattern_bytes(1024 * 1024, 17);
    let mut mock = MockServerState::new(payload.clone());
    mock.chunk_size = 16 * 1024;
    // Only throttle requests starting inside the beginning of segment 1 [512 KiB, 700 KiB).
    // Segment 0 finishes immediately and steals the fast tail of segment 1.
    mock.slow_range_delay = Some((512 * 1024, 700 * 1024, Duration::from_millis(25)));
    let server_state = Arc::new(RwLock::new(mock));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("work_stealing");
    let db = Arc::new(Database::open_path(&temp_dir.join("state.db")).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    let created = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/steal.bin"),
            filename: Some("steal.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let completed = wait_for_task(&state, &created.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(
        completed.status,
        DownloadStatus::Completed,
        "err={:?}",
        completed.error_message
    );
    assert!(
        completed.segments.len() >= 3,
        "expected work-stealing to split slow segment, got {} segments",
        completed.segments.len()
    );

    // Segments must remain disjoint and cover [0, payload.len() - 1] with zero gaps.
    let mut sorted = completed.segments.clone();
    sorted.sort_by_key(|s| s.start_byte);
    assert_eq!(sorted[0].start_byte, 0);
    for pair in sorted.windows(2) {
        assert_eq!(pair[0].end_byte + 1, pair[1].start_byte);
    }
    assert_eq!(sorted.last().unwrap().end_byte as usize, payload.len() - 1);

    assert_eq!(
        tokio::fs::read(temp_dir.join("steal.bin")).await.unwrap(),
        payload
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sha256_verifier_accepts_matching_hash_and_blocks_mismatched_finalize() {
    let payload: Vec<u8> = b"KinetixDM-SHA256-payload".to_vec();
    let temp_dir = make_temp_dir("sha256_it");
    let ref_path = temp_dir.join("ref.bin");
    std::fs::write(&ref_path, &payload).unwrap();
    let expected_hash =
        kinetixdm_lib::engine::checksum::compute_file_sha256(&ref_path).unwrap();
    let _ = std::fs::remove_file(&ref_path);

    let server_state = Arc::new(RwLock::new(MockServerState::new(payload.clone())));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let db = Arc::new(Database::open_path(&temp_dir.join("state.db")).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    // 1. Matching checksum finalizes cleanly and persists sha256_expected.
    let ok_task = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/verified.bin"),
            filename: Some("verified.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: Some(expected_hash.to_ascii_uppercase()),
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let ok_done = wait_for_task(&state, &ok_task.id, Duration::from_secs(5), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(ok_done.status, DownloadStatus::Completed, "err={:?}", ok_done.error_message);
    assert_eq!(tokio::fs::read(temp_dir.join("verified.bin")).await.unwrap(), payload);

    let persisted = db.load_tasks_and_recover().unwrap();
    let saved = persisted.iter().find(|t| t.id == ok_task.id).unwrap();
    assert_eq!(saved.sha256_expected.as_deref(), Some(expected_hash.as_str()));

    // 2. Mismatched checksum fails without finalizing the final file.
    let bad_task = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/bad.bin"),
            filename: Some("bad.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(2),
            speed_limit_bps: None,
            sha256_expected: Some("0".repeat(64)),
            request_headers: None,
        },
    )
    .await
    .unwrap();

    let bad_done = wait_for_task(&state, &bad_task.id, Duration::from_secs(5), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(bad_done.status, DownloadStatus::Error);
    assert_eq!(bad_done.downloaded_bytes, 0);
    assert!(
        bad_done
            .segments
            .iter()
            .all(|s| s.downloaded_bytes == 0 && s.status != DownloadStatus::Completed),
        "expected segments reset after checksum mismatch"
    );
    assert!(
        bad_done.error_message.as_deref().unwrap_or("").contains("SHA-256 mismatch"),
        "err={:?}",
        bad_done.error_message
    );
    assert!(!temp_dir.join("bad.bin").exists());
    assert!(!temp_dir.join("bad.bin.part").exists());

    // After correcting the expected hash, resuming must re-download from byte 0 and succeed.
    {
        let mut tasks = state.tasks.write().await;
        let t = tasks.iter_mut().find(|t| t.id == bad_task.id).unwrap();
        t.sha256_expected = Some(expected_hash.clone());
    }
    assert!(resume_download_by_id(None, Arc::clone(&state), bad_task.id.clone()).await.unwrap());
    let retried = wait_for_task(&state, &bad_task.id, Duration::from_secs(5), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(retried.status, DownloadStatus::Completed, "err={:?}", retried.error_message);
    assert_eq!(tokio::fs::read(temp_dir.join("bad.bin")).await.unwrap(), payload);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_concurrent_downloads_from_same_host_share_budget_and_progress_together() {
    let payload: Vec<u8> = build_pattern_bytes(512 * 1024, 41);
    let mut mock = MockServerState::new(payload.clone());
    mock.chunk_size = 16 * 1024;
    mock.chunk_delay = Some(Duration::from_millis(25));
    let server_state = Arc::new(RwLock::new(mock));
    let addr = start_mock_server(Arc::clone(&server_state)).await;

    let temp_dir = make_temp_dir("same_host_fairness");
    let db = Arc::new(Database::open_path(&temp_dir.join("state.db")).unwrap());
    let state = Arc::new(AppState::from_database(Arc::clone(&db)).unwrap());

    // Default max_concurrent_downloads is 3, so both downloads must run concurrently.
    let first = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/same1.bin"),
            filename: Some("same1.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    // Let first download grab permits before second starts against the same host.
    let _ = wait_for_task(&state, &first.id, Duration::from_secs(5), |t| {
        t.downloaded_bytes > 0
    })
    .await;

    let second = create_and_enqueue_download(
        None,
        Arc::clone(&state),
        AddDownloadRequest {
            url: format!("http://{addr}/same2.bin"),
            filename: Some("same2.bin".to_string()),
            save_dir: Some(temp_dir.to_string_lossy().to_string()),
            connections: Some(4),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
        },
    )
    .await
    .unwrap();

    // Both must make progress concurrently before the first finishes.
    let _ = wait_for_task(&state, &second.id, Duration::from_secs(5), |t| {
        t.downloaded_bytes > 0
    })
    .await;
    {
        let tasks = state.tasks.read().await;
        let t1 = tasks.iter().find(|t| t.id == first.id).unwrap();
        let t2 = tasks.iter().find(|t| t.id == second.id).unwrap();
        assert_eq!(t1.status, DownloadStatus::Downloading);
        assert_eq!(t2.status, DownloadStatus::Downloading);
        assert!(t1.downloaded_bytes > 0 && t2.downloaded_bytes > 0);
    }

    server_state.write().await.chunk_delay = None;
    let d1 = wait_for_task(&state, &first.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    let d2 = wait_for_task(&state, &second.id, Duration::from_secs(10), |t| {
        matches!(t.status, DownloadStatus::Completed | DownloadStatus::Error)
    })
    .await;
    assert_eq!(d1.status, DownloadStatus::Completed, "err={:?}", d1.error_message);
    assert_eq!(d2.status, DownloadStatus::Completed, "err={:?}", d2.error_message);
    assert_eq!(tokio::fs::read(temp_dir.join("same1.bin")).await.unwrap(), payload);
    assert_eq!(tokio::fs::read(temp_dir.join("same2.bin")).await.unwrap(), payload);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
