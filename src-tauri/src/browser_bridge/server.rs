use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

use crate::commands::downloads::create_and_enqueue_download;
use crate::engine::sanitize_request_headers;
use crate::models::{AddDownloadRequest, AppState};
use crate::tray;

use super::protocol::{
    bridge_config_path, constant_time_eq, generate_bridge_token, merge_browser_headers,
    read_length_prefixed_json, write_length_prefixed_json, BridgeEndpoint, BridgeEnvelope,
    BrowserBatchPayload, BrowserDownloadPayload, BrowserLinkItem, BrowserMessage, BrowserResponse,
    BATCH_LINKS_EVENT, DOWNLOAD_REQUEST_EVENT, MAX_BATCH_LINKS, MAX_NATIVE_MESSAGE_BYTES,
};

pub struct BridgeServerGuard {
    config_path: PathBuf,
}

impl Drop for BridgeServerGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.config_path);
    }
}

pub fn spawn_bridge_server(
    app: AppHandle,
    state: Arc<AppState>,
    app_data_dir: PathBuf,
) -> Result<BridgeServerGuard, String> {
    std::fs::create_dir_all(&app_data_dir)
        .map_err(|e| format!("Failed to create app data directory for browser bridge: {e}"))?;
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind local browser bridge socket: {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to configure browser bridge socket: {e}"))?;
    let port = std_listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect browser bridge address: {e}"))?
        .port();

    let token = generate_bridge_token();
    let endpoint = BridgeEndpoint {
        port,
        token: token.clone(),
    };
    let config_path = bridge_config_path(&app_data_dir);
    let json = serde_json::to_string_pretty(&endpoint)
        .map_err(|e| format!("Failed to serialize bridge endpoint config: {e}"))?;
    std::fs::write(&config_path, json)
        .map_err(|e| format!("Failed to write bridge endpoint config: {e}"))?;

    let token_arc = Arc::new(token);
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::from_std(std_listener) else {
            eprintln!("Failed to register browser bridge listener on Tokio runtime");
            return;
        };
        loop {
            match listener.accept().await {
                Ok((stream, _addr)) => {
                    let app_ref = app.clone();
                    let state_ref = Arc::clone(&state);
                    let token_ref = Arc::clone(&token_arc);
                    tauri::async_runtime::spawn(async move {
                        handle_connection(stream, app_ref, state_ref, token_ref).await;
                    });
                }
                Err(err) => {
                    eprintln!("Browser bridge accept error: {err}");
                    break;
                }
            }
        }
    });

    Ok(BridgeServerGuard { config_path })
}

async fn handle_connection(
    stream: TcpStream,
    app: AppHandle,
    state: Arc<AppState>,
    expected_token: Arc<String>,
) {
    let Ok(std_stream) = stream.into_std() else {
        return;
    };
    let _ = std_stream.set_nonblocking(false);
    let _ = std_stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let _ = std_stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));

    let read_result = tokio::task::spawn_blocking(move || {
        let mut reader = std_stream
            .try_clone()
            .map_err(|e| format!("Failed to clone bridge stream: {e}"))?;
        let env: Option<BridgeEnvelope> =
            read_length_prefixed_json(&mut reader, MAX_NATIVE_MESSAGE_BYTES)?;
        Ok::<_, String>((std_stream, env))
    })
    .await;

    let Ok(Ok((mut writer, Some(envelope)))) = read_result else {
        return;
    };

    let response = if !constant_time_eq(envelope.token.as_bytes(), expected_token.as_bytes()) {
        BrowserResponse::err("Unauthorized browser bridge request")
    } else {
        dispatch_message(app, state, envelope.message).await
    };

    let _ = tokio::task::spawn_blocking(move || {
        let _ = write_length_prefixed_json(&mut writer, &response);
    })
    .await;
}

fn filter_http_links(links: Vec<BrowserLinkItem>) -> Vec<BrowserLinkItem> {
    let mut seen = std::collections::HashSet::new();
    let mut filtered = Vec::new();
    for item in links {
        let trimmed = item.url.trim();
        let Ok(parsed) = Url::parse(trimmed) else {
            continue;
        };
        let is_http = parsed.scheme() == "http" || parsed.scheme() == "https";
        if !is_http {
            continue;
        }
        let normalized = parsed.to_string();
        if !seen.insert(normalized.clone()) {
            continue;
        }
        filtered.push(BrowserLinkItem {
            url: normalized,
            filename: item.filename.filter(|s| !s.trim().is_empty()),
            text: item.text.filter(|s| !s.trim().is_empty()),
        });
        if filtered.len() >= MAX_BATCH_LINKS {
            break;
        }
    }
    filtered
}

async fn dispatch_message(
    app: AppHandle,
    state: Arc<AppState>,
    message: BrowserMessage,
) -> BrowserResponse {
    match message {
        BrowserMessage::Ping => BrowserResponse::ok_message("pong"),
        BrowserMessage::AddDownload {
            url,
            filename,
            save_dir,
            connections,
            referrer,
            user_agent,
            cookie,
            headers,
            auto_start,
        } => {
            let parsed = match Url::parse(url.trim()) {
                Ok(u) if u.scheme() == "http" || u.scheme() == "https" => u,
                _ => return BrowserResponse::err("Only http:// and https:// URLs are supported"),
            };
            let merged_headers = merge_browser_headers(
                referrer.as_deref(),
                user_agent.as_deref(),
                cookie.as_deref(),
                headers.as_ref(),
            );
            let request_headers = sanitize_request_headers(merged_headers.as_ref());

            if auto_start.unwrap_or(false) {
                let req = AddDownloadRequest {
                    url: parsed.to_string(),
                    filename,
                    save_dir,
                    connections,
                    speed_limit_bps: None,
                    sha256_expected: None,
                    request_headers,
                };
                return match create_and_enqueue_download(Some(app), state, req).await {
                    Ok(task) => BrowserResponse::ok_task(task.id),
                    Err(err) => BrowserResponse::err(err),
                };
            }

            let payload = BrowserDownloadPayload {
                url: parsed.to_string(),
                filename: filename.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                save_dir: save_dir.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                connections,
                request_headers,
            };
            let window_exists = app.get_webview_window(tray::MAIN_WINDOW_LABEL).is_some();
            if !window_exists {
                state.push_pending_browser_download(payload.clone());
            }
            tray::show_main_window(&app);
            if window_exists {
                if let Err(err) = app.emit(DOWNLOAD_REQUEST_EVENT, payload) {
                    return BrowserResponse::err(format!("Failed to open download popup: {err}"));
                }
            }
            BrowserResponse::ok_message("prompted")
        }
        BrowserMessage::BatchLinks {
            page_url,
            referrer,
            user_agent,
            cookie,
            headers,
            links,
        } => {
            let valid_links = filter_http_links(links);
            if valid_links.is_empty() {
                return BrowserResponse::err("No valid http(s) links found in browser selection");
            }
            let count = valid_links.len();
            let payload = BrowserBatchPayload {
                page_url,
                referrer,
                user_agent,
                cookie,
                headers,
                links: valid_links,
            };
            tray::show_main_window(&app);
            if let Err(err) = app.emit(BATCH_LINKS_EVENT, payload) {
                return BrowserResponse::err(format!("Failed to open batch grabber: {err}"));
            }
            BrowserResponse::ok_batch(count)
        }
    }
}
