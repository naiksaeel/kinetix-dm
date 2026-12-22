use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const NATIVE_HOST_NAME: &str = "com.kinetixdm.host";
pub const NATIVE_HOST_DESCRIPTION: &str = "KinetixDM Native Messaging Host";
pub const APP_IDENTIFIER: &str = "com.kinetixdm.app";
pub const BRIDGE_CONFIG_FILENAME: &str = "bridge.json";
pub const MANIFEST_DIR_NAME: &str = "native-messaging";
pub const MANIFEST_FILENAME: &str = "com.kinetixdm.host.json";
pub const BATCH_LINKS_EVENT: &str = "browser://batch-links";
pub const DOWNLOAD_REQUEST_EVENT: &str = "browser://download-request";
pub const MAX_NATIVE_MESSAGE_BYTES: usize = 1024 * 1024;
pub const MAX_BATCH_LINKS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeEndpoint {
    pub port: u16,
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserLinkItem {
    pub url: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBatchPayload {
    #[serde(default)]
    pub page_url: Option<String>,
    #[serde(default)]
    pub referrer: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub cookie: Option<String>,
    #[serde(default)]
    pub headers: Option<HashMap<String, String>>,
    pub links: Vec<BrowserLinkItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDownloadPayload {
    pub url: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub save_dir: Option<String>,
    #[serde(default)]
    pub connections: Option<usize>,
    #[serde(default)]
    pub request_headers: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BrowserMessage {
    Ping,
    #[serde(rename_all = "camelCase")]
    AddDownload {
        url: String,
        #[serde(default)]
        filename: Option<String>,
        #[serde(default)]
        save_dir: Option<String>,
        #[serde(default)]
        connections: Option<usize>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default)]
        user_agent: Option<String>,
        #[serde(default)]
        cookie: Option<String>,
        #[serde(default)]
        headers: Option<HashMap<String, String>>,
        #[serde(default)]
        auto_start: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    BatchLinks {
        #[serde(default)]
        page_url: Option<String>,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(default)]
        user_agent: Option<String>,
        #[serde(default)]
        cookie: Option<String>,
        #[serde(default)]
        headers: Option<HashMap<String, String>>,
        #[serde(default)]
        links: Vec<BrowserLinkItem>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeEnvelope {
    pub token: String,
    pub message: BrowserMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl BrowserResponse {
    pub fn ok_message(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: Some(message.into()),
            task_id: None,
            count: None,
            error: None,
        }
    }

    pub fn ok_task(task_id: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: None,
            task_id: Some(task_id.into()),
            count: None,
            error: None,
        }
    }

    pub fn ok_batch(count: usize) -> Self {
        Self {
            ok: true,
            message: None,
            task_id: None,
            count: Some(count),
            error: None,
        }
    }

    pub fn err(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: None,
            task_id: None,
            count: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserHostStatus {
    pub registered_chrome: bool,
    pub registered_edge: bool,
    pub manifest_path: String,
    pub host_path: String,
    pub host_exists: bool,
    pub allowed_origin: Option<String>,
}

pub fn bridge_config_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(BRIDGE_CONFIG_FILENAME)
}

pub fn manifest_file_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(MANIFEST_DIR_NAME).join(MANIFEST_FILENAME)
}

pub fn default_app_data_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(|dir| PathBuf::from(dir).join(APP_IDENTIFIER))
            .ok_or_else(|| "APPDATA environment variable is not set".to_string())
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Ok(PathBuf::from(xdg).join(APP_IDENTIFIER));
        }
        std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".config").join(APP_IDENTIFIER))
            .ok_or_else(|| "HOME environment variable is not set".to_string())
    }
}

pub fn generate_bridge_token() -> String {
    let mut hasher = Sha256::new();
    let now_nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.update(now_nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    for i in 0u64..4 {
        let mut s = RandomState::new().build_hasher();
        s.write_u64(i);
        hasher.update(s.finish().to_le_bytes());
    }
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn merge_browser_headers(
    referrer: Option<&str>,
    user_agent: Option<&str>,
    cookie: Option<&str>,
    extra: Option<&HashMap<String, String>>,
) -> Option<HashMap<String, String>> {
    let mut merged: HashMap<String, String> = extra.cloned().unwrap_or_default();
    if let Some(r) = referrer.map(str::trim).filter(|s| !s.is_empty()) {
        merged.insert("referer".to_string(), r.to_string());
    }
    if let Some(ua) = user_agent.map(str::trim).filter(|s| !s.is_empty()) {
        merged.insert("user-agent".to_string(), ua.to_string());
    }
    if let Some(c) = cookie.map(str::trim).filter(|s| !s.is_empty()) {
        merged.insert("cookie".to_string(), c.to_string());
    }
    (!merged.is_empty()).then_some(merged)
}

pub fn read_length_prefixed_json<R: Read, T: DeserializeOwned>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<T>, String> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(format!("Failed to read message length: {e}")),
    }

    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 {
        return Err("Received empty native message".to_string());
    }
    if len > max_bytes {
        return Err(format!("Native message exceeds limit ({len} > {max_bytes} bytes)"));
    }

    let mut payload = vec![0u8; len];
    reader
        .read_exact(&mut payload)
        .map_err(|e| format!("Failed to read message body: {e}"))?;
    let parsed = serde_json::from_slice::<T>(&payload)
        .map_err(|e| format!("Invalid JSON message: {e}"))?;
    Ok(Some(parsed))
}

pub fn write_length_prefixed_json<W: Write, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|e| format!("Failed to serialize JSON: {e}"))?;
    if bytes.len() > MAX_NATIVE_MESSAGE_BYTES {
        return Err("Response exceeds native messaging size limit".to_string());
    }
    let len = (bytes.len() as u32).to_le_bytes();
    writer
        .write_all(&len)
        .and_then(|()| writer.write_all(&bytes))
        .and_then(|()| writer.flush())
        .map_err(|e| format!("Failed to write message: {e}"))
}

#[cfg(test)]
mod tests {
    use super::{
        constant_time_eq, generate_bridge_token, merge_browser_headers, read_length_prefixed_json,
        write_length_prefixed_json, BrowserMessage, MAX_NATIVE_MESSAGE_BYTES,
    };
    use std::collections::HashMap;
    use std::io::Cursor;

    #[test]
    fn round_trips_length_prefixed_browser_messages() {
        let msg = BrowserMessage::AddDownload {
            url: "https://example.com/file.zip".to_string(),
            filename: Some("file.zip".to_string()),
            save_dir: None,
            connections: Some(8),
            referrer: Some("https://example.com/".to_string()),
            user_agent: Some("Mozilla/5.0".to_string()),
            cookie: Some("sid=123".to_string()),
            headers: None,
            auto_start: None,
        };
        let mut buf = Vec::new();
        write_length_prefixed_json(&mut buf, &msg).unwrap();

        let mut reader = Cursor::new(buf);
        let decoded: BrowserMessage = read_length_prefixed_json(&mut reader, MAX_NATIVE_MESSAGE_BYTES)
            .unwrap()
            .unwrap();
        assert!(matches!(decoded, BrowserMessage::AddDownload { .. }));
        assert!(
            read_length_prefixed_json::<_, BrowserMessage>(&mut reader, MAX_NATIVE_MESSAGE_BYTES)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn token_and_header_helpers_behave_safely() {
        let t1 = generate_bridge_token();
        let t2 = generate_bridge_token();
        assert_eq!(t1.len(), 64);
        assert_ne!(t1, t2);
        assert!(constant_time_eq(t1.as_bytes(), t1.as_bytes()));
        assert!(!constant_time_eq(t1.as_bytes(), t2.as_bytes()));

        let mut extra = HashMap::new();
        extra.insert("accept".to_string(), "*/*".to_string());
        let merged = merge_browser_headers(
            Some("https://ref.example/"),
            Some("TestUA"),
            Some("a=b"),
            Some(&extra),
        )
        .unwrap();
        assert_eq!(merged.get("referer").map(String::as_str), Some("https://ref.example/"));
        assert_eq!(merged.get("user-agent").map(String::as_str), Some("TestUA"));
        assert_eq!(merged.get("cookie").map(String::as_str), Some("a=b"));
        assert_eq!(merged.get("accept").map(String::as_str), Some("*/*"));
    }

    #[test]
    fn deserializes_exact_extension_add_and_batch_payloads() {
        let add_json = r#"{
            "type": "add_download",
            "url": "https://cdn.example.com/file.zip",
            "filename": "file.zip",
            "referrer": "https://example.com/page",
            "userAgent": "Mozilla/5.0",
            "cookie": "sid=abc"
        }"#;
        let parsed: BrowserMessage = serde_json::from_str(add_json).unwrap();
        assert!(matches!(parsed, BrowserMessage::AddDownload { .. }));

        let batch_json = r#"{
            "type": "batch_links",
            "pageUrl": "https://example.com/downloads",
            "referrer": "https://example.com/downloads",
            "userAgent": "Mozilla/5.0",
            "links": [{ "url": "https://example.com/a.zip", "text": "A" }]
        }"#;
        let parsed_batch: BrowserMessage = serde_json::from_str(batch_json).unwrap();
        assert!(matches!(parsed_batch, BrowserMessage::BatchLinks { .. }));
    }
}
