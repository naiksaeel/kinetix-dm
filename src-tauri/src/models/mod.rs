use crate::db::Database;
use crate::engine::host_queue::HostQueueRegistry;
use crate::engine::limiter::TokenBucketLimiter;
use crate::queue::QueueScheduler;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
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
    #[serde(default)]
    pub final_url: Option<String>,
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
    #[serde(default)]
    pub requested_connections: Option<usize>,
    #[serde(default)]
    pub speed_limit_bps: Option<u64>,
    #[serde(default)]
    pub sha256_expected: Option<String>,
    #[serde(default)]
    pub request_headers: Option<HashMap<String, String>>,
    pub segments: Vec<SegmentProgress>,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    pub error_message: Option<String>,
    pub created_at: String,
}

impl DownloadTask {
    pub fn effective_url(&self) -> &str {
        self.final_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.url)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDownloadRequest {
    pub url: String,
    pub filename: Option<String>,
    pub save_dir: Option<String>,
    pub connections: Option<usize>,
    pub speed_limit_bps: Option<u64>,
    pub sha256_expected: Option<String>,
    #[serde(default)]
    pub request_headers: Option<HashMap<String, String>>,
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

#[derive(Clone)]
pub struct ActiveTaskControl {
    pub run_id: u64,
    pub cancel_tx: watch::Sender<bool>,
    pub done_rx: watch::Receiver<bool>,
    pub finalized_filename: Arc<std::sync::Mutex<Option<String>>>,
}

pub struct AppState {
    pub tasks: RwLock<Vec<DownloadTask>>,
    pub settings: RwLock<AppSettings>,
    pub cancel_tokens: RwLock<HashMap<String, ActiveTaskControl>>,
    pub queue: QueueScheduler,
    pub host_queues: HostQueueRegistry,
    pub global_limiter: Arc<TokenBucketLimiter>,
    pub client: reqwest::Client,
    pub db: Arc<Database>,
    next_id: AtomicU64,
    next_run_id: AtomicU64,
    latest_run_ids: std::sync::Mutex<HashMap<String, u64>>,
    minimize_to_tray: AtomicBool,
    clipboard_watch: AtomicBool,
    exiting: AtomicBool,
    pending_browser_downloads:
        std::sync::Mutex<Vec<crate::browser_bridge::protocol::BrowserDownloadPayload>>,
}

impl AppState {
    fn build_client() -> reqwest::Client {
        let mut default_headers = reqwest::header::HeaderMap::new();
        default_headers.insert(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            ),
        );
        default_headers.insert(
            reqwest::header::ACCEPT_LANGUAGE,
            reqwest::header::HeaderValue::from_static("en-US,en;q=0.9"),
        );
        reqwest::Client::builder()
            .user_agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .default_headers(default_headers)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    }

    pub fn new() -> Self {
        let db = Arc::new(
            Database::open_in_memory().expect("failed to initialize in-memory SQLite database"),
        );
        let default_settings = AppSettings::default();
        let initial_limit = default_settings.global_speed_limit_bps;
        let initial_minimize_to_tray = default_settings.minimize_to_tray;
        let initial_clipboard_watch = default_settings.clipboard_watch;
        Self {
            tasks: RwLock::new(Vec::new()),
            settings: RwLock::new(default_settings),
            cancel_tokens: RwLock::new(HashMap::new()),
            queue: QueueScheduler::new(),
            host_queues: HostQueueRegistry::new(),
            global_limiter: Arc::new(TokenBucketLimiter::new(initial_limit)),
            client: Self::build_client(),
            db,
            next_id: AtomicU64::new(1),
            next_run_id: AtomicU64::new(1),
            latest_run_ids: std::sync::Mutex::new(HashMap::new()),
            minimize_to_tray: AtomicBool::new(initial_minimize_to_tray),
            clipboard_watch: AtomicBool::new(initial_clipboard_watch),
            exiting: AtomicBool::new(false),
            pending_browser_downloads: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub fn from_database(db: Arc<Database>) -> Result<Self, String> {
        let recovered_tasks = db.load_tasks_and_recover()?;
        let loaded_settings = db.load_settings()?.unwrap_or_default();
        let initial_seq = (recovered_tasks.len() as u64).saturating_add(1);
        let initial_limit = loaded_settings.global_speed_limit_bps;
        let initial_minimize_to_tray = loaded_settings.minimize_to_tray;
        let initial_clipboard_watch = loaded_settings.clipboard_watch;
        Ok(Self {
            tasks: RwLock::new(recovered_tasks),
            settings: RwLock::new(loaded_settings),
            cancel_tokens: RwLock::new(HashMap::new()),
            queue: QueueScheduler::new(),
            host_queues: HostQueueRegistry::new(),
            global_limiter: Arc::new(TokenBucketLimiter::new(initial_limit)),
            client: Self::build_client(),
            db,
            next_id: AtomicU64::new(initial_seq),
            next_run_id: AtomicU64::new(1),
            latest_run_ids: std::sync::Mutex::new(HashMap::new()),
            minimize_to_tray: AtomicBool::new(initial_minimize_to_tray),
            clipboard_watch: AtomicBool::new(initial_clipboard_watch),
            exiting: AtomicBool::new(false),
            pending_browser_downloads: std::sync::Mutex::new(Vec::new()),
        })
    }

    pub fn push_pending_browser_download(
        &self,
        payload: crate::browser_bridge::protocol::BrowserDownloadPayload,
    ) {
        let mut pending = self
            .pending_browser_downloads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.push(payload);
    }

    pub fn take_pending_browser_downloads(
        &self,
    ) -> Vec<crate::browser_bridge::protocol::BrowserDownloadPayload> {
        let mut pending = self
            .pending_browser_downloads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *pending)
    }

    /// Assigns a monotonically increasing run ID as the active generation for a task.
    pub fn claim_run_id(&self, id: &str) -> u64 {
        let run_id = self
            .next_run_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut runs = self
            .latest_run_ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        runs.insert(id.to_string(), run_id);
        run_id
    }

    /// Returns true when `run_id` still matches the latest run claimed for `id`.
    pub fn is_current_run(&self, id: &str, run_id: u64) -> bool {
        let runs = self
            .latest_run_ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        runs.get(id).copied() == Some(run_id)
    }

    /// Clears the tracked run ID when a download task is removed.
    pub fn clear_run_id(&self, id: &str) {
        let mut runs = self
            .latest_run_ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        runs.remove(id);
    }

    pub fn should_minimize_to_tray(&self) -> bool {
        self.minimize_to_tray.load(Ordering::Acquire)
    }

    pub fn set_minimize_to_tray(&self, enabled: bool) {
        self.minimize_to_tray.store(enabled, Ordering::Release);
    }

    pub fn should_watch_clipboard(&self) -> bool {
        self.clipboard_watch.load(Ordering::Acquire)
    }

    pub fn set_clipboard_watch(&self, enabled: bool) {
        self.clipboard_watch.store(enabled, Ordering::Release);
    }

    pub fn request_exit(&self) {
        self.exiting.store(true, Ordering::Release);
    }

    pub fn is_exiting(&self) -> bool {
        self.exiting.load(Ordering::Acquire)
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
