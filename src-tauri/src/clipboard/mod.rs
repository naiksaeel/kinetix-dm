use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use url::Url;

use crate::models::AppState;

pub const CLIPBOARD_URL_EVENT: &str = "clipboard://url-detected";
const POLL_INTERVAL: Duration = Duration::from_secs(1);

const DOWNLOADABLE_EXTENSIONS: &[&str] = &[
    "zip", "rar", "7z", "7zip", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz2", "zst", "iso",
    "img", "cab", "exe", "msi", "msix", "dmg", "pkg", "run", "appimage", "deb", "rpm", "apk",
    "xapk", "ipa", "jar", "whl", "nupkg", "vsix", "crx", "mp4", "mkv", "webm", "avi", "mov",
    "flv", "wmv", "m4v", "3gp", "ts", "mp3", "flac", "wav", "aac", "ogg", "opus", "m4a", "wma",
    "aiff", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "rtf", "epub", "mobi", "csv",
    "json", "xml", "torrent", "bin",
];

const DOWNLOAD_QUERY_FLAG_KEYS: &[&str] = &["download", "dl"];
const DOWNLOAD_QUERY_TRUE_VALUES: &[&str] = &["1", "true", "yes"];

fn has_downloadable_extension(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    DOWNLOADABLE_EXTENSIONS.contains(&lower.as_str())
}

/// Returns the trimmed URL when `text` is a single-line http(s) URL pointing to a
/// recognizable downloadable file extension or explicit download query hint.
pub fn extract_downloadable_url(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let is_single_line = !trimmed.is_empty() && !trimmed.contains(['\n', '\r']);
    if !is_single_line {
        return None;
    }

    let parsed = Url::parse(trimmed).ok()?;
    let is_http = parsed.scheme() == "http" || parsed.scheme() == "https";
    if !is_http {
        return None;
    }

    let path_has_ext = parsed
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .is_some_and(has_downloadable_extension);
    let query_hints_download = parsed.query_pairs().any(|(key, val)| {
        let lower_key = key.to_ascii_lowercase();
        let lower_val = val.to_ascii_lowercase();
        let is_flag = DOWNLOAD_QUERY_FLAG_KEYS.contains(&lower_key.as_str())
            && DOWNLOAD_QUERY_TRUE_VALUES.contains(&lower_val.as_str());
        is_flag || has_downloadable_extension(&val)
    });

    if !path_has_ext && !query_hints_download {
        return None;
    }

    Some(parsed.to_string())
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    const CF_UNICODETEXT: u32 = 13;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
    }

    pub fn clipboard_sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    pub fn read_clipboard_text() -> Option<String> {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let result = (|| {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() {
                    return None;
                }
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                let mut len = 0usize;
                // Cap scan length to avoid reading unbounded memory if malformed.
                const MAX_UTF16_UNITS: usize = 8 * 1024;
                while len < MAX_UTF16_UNITS && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                GlobalUnlock(handle);
                Some(text)
            })();
            CloseClipboard();
            result
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn clipboard_sequence() -> u32 {
        0
    }

    pub fn read_clipboard_text() -> Option<String> {
        None
    }
}

/// Polls clipboard sequence changes on a low-overhead 1 s tick when `clipboard_watch`
/// is enabled and emits `clipboard://url-detected` for new downloadable file URLs.
pub fn spawn_clipboard_watcher(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut last_seq = platform::clipboard_sequence();
        let mut last_emitted: Option<String> = None;
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.tick().await;

        loop {
            interval.tick().await;
            let seq = platform::clipboard_sequence();
            if seq == last_seq {
                continue;
            }
            last_seq = seq;

            if !state.should_watch_clipboard() {
                continue;
            }

            let Some(text) = platform::read_clipboard_text() else {
                last_emitted = None;
                continue;
            };
            let Some(url) = extract_downloadable_url(&text) else {
                last_emitted = None;
                continue;
            };
            if last_emitted.as_deref() == Some(url.as_str()) {
                continue;
            }

            last_emitted = Some(url.clone());
            let _ = app.emit(CLIPBOARD_URL_EVENT, url);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::extract_downloadable_url;

    #[test]
    fn extracts_only_single_line_http_download_urls() {
        assert_eq!(
            extract_downloadable_url("  https://example.com/files/app.zip?dl=1  "),
            Some("https://example.com/files/app.zip?dl=1".to_string())
        );
        assert_eq!(
            extract_downloadable_url("http://example.com/ubuntu.ISO"),
            Some("http://example.com/ubuntu.ISO".to_string())
        );
        assert_eq!(
            extract_downloadable_url("https://example.com/export?dl=1"),
            Some("https://example.com/export?dl=1".to_string())
        );
        assert_eq!(
            extract_downloadable_url("https://example.com/get?file=report.pdf"),
            Some("https://example.com/get?file=report.pdf".to_string())
        );
        assert_eq!(extract_downloadable_url("https://example.com/article"), None);
        assert_eq!(extract_downloadable_url("ftp://example.com/app.zip"), None);
        assert_eq!(
            extract_downloadable_url("https://example.com/a.zip\nhttps://example.com/b.zip"),
            None
        );
        assert_eq!(extract_downloadable_url("not a url"), None);
    }
}
