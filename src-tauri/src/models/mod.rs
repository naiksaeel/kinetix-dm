use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{watch, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileCategory {
    Video,
    Programs,
    Documents,
    Compressed,
    Music,
}

impl FileCategory {
    pub fn from_filename(name: &str) -> Self {
        let ext = name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" => Self::Video,
            "exe" | "msi" | "msix" | "dmg" | "appimage" | "deb" | "rpm" => Self::Programs,
            "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "iso" => Self::Compressed,
            "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" => Self::Music,
            _ => Self::Documents,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentProgress {
    pub index: usize,
    pub start_byte: u64,
    pub end_byte: u64,
    pub downloaded_bytes: u64,
    pub status: DownloadStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub save_dir: String,
    pub category: FileCategory,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed_bps: f64,
    pub eta_seconds: Option<f64>,
    pub status: DownloadStatus,
    pub supports_ranges: bool,
    pub connections: usize,
    pub segments: Vec<SegmentProgress>,
    pub error_message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDownloadRequest {
    pub url: String,
    pub filename: Option<String>,
    pub save_dir: Option<String>,
    pub connections: Option<usize>,
    // Reserved for Phase 4 per-download rate limiting & SHA-256 verification.
    #[allow(dead_code)]
    pub speed_limit_bps: Option<u64>,
    #[allow(dead_code)]
    pub sha256_expected: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub default_save_dir: String,
    pub default_connections: usize,
    pub max_concurrent_downloads: usize,
    pub global_speed_limit_bps: Option<u64>,
    pub clipboard_watch: bool,
    pub minimize_to_tray: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_dir = std::env::var("USERPROFILE")
            .map(|home| format!("{home}\\Downloads"))
            .unwrap_or_else(|_| "Downloads".to_string());
        Self {
            default_save_dir: default_dir,
            default_connections: 8,
            max_concurrent_downloads: 3,
            global_speed_limit_bps: None,
            clipboard_watch: true,
            minimize_to_tray: true,
        }
    }
}

pub struct AppState {
    pub tasks: RwLock<Vec<DownloadTask>>,
    pub settings: RwLock<AppSettings>,
    pub cancel_tokens: RwLock<HashMap<String, watch::Sender<bool>>>,
    pub client: reqwest::Client,
    next_id: AtomicU64,
}

impl AppState {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .user_agent("KinetixDM/0.1")
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            tasks: RwLock::new(Vec::new()),
            settings: RwLock::new(AppSettings::default()),
            cancel_tokens: RwLock::new(HashMap::new()),
            client,
            next_id: AtomicU64::new(1),
        }
    }

    pub fn next_task_id(&self) -> String {
        let seq = self.next_id.fetch_add(1, Ordering::Relaxed);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("dl-{ts}-{seq}")
    }
}
