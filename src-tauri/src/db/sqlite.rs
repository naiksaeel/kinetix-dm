use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};

use crate::models::{AppSettings, DownloadStatus, DownloadTask, FileCategory, SegmentProgress};

const SETTINGS_KEY_APP: &str = "app_settings";

const STATUS_QUEUED: &str = "queued";
const STATUS_DOWNLOADING: &str = "downloading";
const STATUS_PAUSED: &str = "paused";
const STATUS_COMPLETED: &str = "completed";
const STATUS_ERROR: &str = "error";

const CATEGORY_VIDEO: &str = "video";
const CATEGORY_PROGRAMS: &str = "programs";
const CATEGORY_DOCUMENTS: &str = "documents";
const CATEGORY_COMPRESSED: &str = "compressed";
const CATEGORY_MUSIC: &str = "music";

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open_path(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create database directory: {e}"))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| format!("Failed to open SQLite database: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| format!("Failed to configure SQLite pragmas: {e}"))?;
        init_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("Failed to open in-memory SQLite database: {e}"))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| format!("Failed to configure SQLite pragmas: {e}"))?;
        init_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn upsert_task(&self, task: &DownloadTask) -> Result<(), String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin SQLite transaction: {e}"))?;
        upsert_task_in_tx(&tx, task)?;
        tx.commit()
            .map_err(|e| format!("Failed to commit SQLite transaction: {e}"))
    }

    pub async fn upsert_task_async(self: &Arc<Self>, task: DownloadTask) -> Result<(), String> {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || db.upsert_task(&task))
            .await
            .map_err(|e| format!("Database write task panicked: {e}"))?
    }

    pub fn update_task_if_exists(&self, task: &DownloadTask) -> Result<bool, String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn
            .transaction()
            .map_err(|e| format!("Failed to begin SQLite transaction: {e}"))?;
        let updated = update_task_if_exists_in_tx(&tx, task)?;
        tx.commit()
            .map_err(|e| format!("Failed to commit SQLite transaction: {e}"))?;
        Ok(updated)
    }

    pub async fn update_task_if_exists_async(
        self: &Arc<Self>,
        task: DownloadTask,
    ) -> Result<bool, String> {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || db.update_task_if_exists(&task))
            .await
            .map_err(|e| format!("Database update task panicked: {e}"))?
    }

    pub fn delete_task(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("DELETE FROM downloads WHERE id = ?1", params![id])
            .map_err(|e| format!("Failed to delete download from SQLite: {e}"))?;
        Ok(())
    }

    pub async fn delete_task_async(self: &Arc<Self>, id: String) -> Result<(), String> {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || db.delete_task(&id))
            .await
            .map_err(|e| format!("Database delete task panicked: {e}"))?
    }

    pub fn load_tasks_and_recover(&self) -> Result<Vec<DownloadTask>, String> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut tasks = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, url, final_url, filename, save_dir, category, total_bytes, downloaded_bytes,
                            status, supports_ranges, etag, last_modified, connections,
                            requested_connections, error_message, created_at, speed_limit_bps,
                            sha256_expected, request_headers_json
                     FROM downloads
                     ORDER BY rowid DESC",
                )
                .map_err(|e| format!("Failed to prepare downloads query: {e}"))?;

            let rows = stmt
                .query_map([], |row| {
                    let final_url: Option<String> = row.get(2)?;
                    let category_str: String = row.get(5)?;
                    let total_bytes_i64: Option<i64> = row.get(6)?;
                    let downloaded_bytes_i64: i64 = row.get(7)?;
                    let status_str: String = row.get(8)?;
                    let supports_ranges_i64: i64 = row.get(9)?;
                    let connections_i64: i64 = row.get(12)?;
                    let requested_conns_i64: Option<i64> = row.get(13)?;
                    let speed_limit_i64: Option<i64> = row.get(16)?;
                    let headers_json: Option<String> = row.get(18)?;
                    let request_headers = headers_json
                        .as_deref()
                        .and_then(|raw| serde_json::from_str(raw).ok());

                    Ok(DownloadTask {
                        id: row.get(0)?,
                        url: row.get(1)?,
                        final_url,
                        filename: row.get(3)?,
                        save_dir: row.get(4)?,
                        category: str_to_category(&category_str),
                        total_bytes: total_bytes_i64.map(|v| v.max(0) as u64),
                        downloaded_bytes: downloaded_bytes_i64.max(0) as u64,
                        speed_bps: 0.0,
                        eta_seconds: None,
                        status: str_to_status(&status_str),
                        supports_ranges: supports_ranges_i64 != 0,
                        connections: connections_i64.max(1) as usize,
                        requested_connections: requested_conns_i64.map(|v| v.clamp(1, 16) as usize),
                        speed_limit_bps: speed_limit_i64.and_then(|v| (v > 0).then_some(v as u64)),
                        sha256_expected: row.get(17)?,
                        request_headers,
                        segments: Vec::new(),
                        etag: row.get(10)?,
                        last_modified: row.get(11)?,
                        error_message: row.get(14)?,
                        created_at: row.get(15)?,
                    })
                })
                .map_err(|e| format!("Failed to read downloads from SQLite: {e}"))?;

            let mut collected = Vec::new();
            for row in rows {
                collected.push(row.map_err(|e| format!("Failed to decode download row: {e}"))?);
            }
            collected
        };

        let mut recovered_ids = Vec::new();
        {
            let mut seg_stmt = conn
                .prepare(
                    "SELECT segment_index, start_byte, end_byte, current_byte, status
                     FROM segments
                     WHERE download_id = ?1
                     ORDER BY segment_index ASC",
                )
                .map_err(|e| format!("Failed to prepare segments query: {e}"))?;

            for task in &mut tasks {
                let seg_rows = seg_stmt
                    .query_map(params![&task.id], |row| {
                        let idx_i64: i64 = row.get(0)?;
                        let start_i64: i64 = row.get(1)?;
                        let end_i64: i64 = row.get(2)?;
                        let current_i64: i64 = row.get(3)?;
                        let seg_status_str: String = row.get(4)?;
                        Ok(SegmentProgress {
                            index: idx_i64.max(0) as usize,
                            start_byte: start_i64.max(0) as u64,
                            end_byte: end_i64.max(0) as u64,
                            downloaded_bytes: current_i64.max(0) as u64,
                            status: str_to_status(&seg_status_str),
                        })
                    })
                    .map_err(|e| format!("Failed to read segments from SQLite: {e}"))?;

                for seg in seg_rows {
                    task.segments
                        .push(seg.map_err(|e| format!("Failed to decode segment row: {e}"))?);
                }

                let was_active = matches!(
                    task.status,
                    DownloadStatus::Downloading | DownloadStatus::Queued
                );
                if was_active {
                    task.status = DownloadStatus::Paused;
                    for seg in &mut task.segments {
                        if matches!(seg.status, DownloadStatus::Downloading | DownloadStatus::Queued) {
                            seg.status = DownloadStatus::Paused;
                        }
                    }
                    recovered_ids.push(task.id.clone());
                }
            }
        }

        if !recovered_ids.is_empty() {
            let tx = conn
                .transaction()
                .map_err(|e| format!("Failed to begin recovery transaction: {e}"))?;
            for task in &tasks {
                if recovered_ids.iter().any(|id| id == &task.id) {
                    upsert_task_in_tx(&tx, task)?;
                }
            }
            tx.commit()
                .map_err(|e| format!("Failed to commit recovery transaction: {e}"))?;
        }

        Ok(tasks)
    }

    pub fn load_settings(&self) -> Result<Option<AppSettings>, String> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![SETTINGS_KEY_APP],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to read settings from SQLite: {e}"))?;

        match raw {
            Some(json) => {
                let parsed = serde_json::from_str::<AppSettings>(&json)
                    .map_err(|e| format!("Failed to parse stored settings JSON: {e}"))?;
                Ok(Some(parsed))
            }
            None => Ok(None),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let json = serde_json::to_string(settings)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO settings (key, value)
             VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SETTINGS_KEY_APP, json],
        )
        .map_err(|e| format!("Failed to save settings to SQLite: {e}"))?;
        Ok(())
    }

    pub async fn save_settings_async(
        self: &Arc<Self>,
        settings: AppSettings,
    ) -> Result<(), String> {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || db.save_settings(&settings))
            .await
            .map_err(|e| format!("Settings save task panicked: {e}"))?
    }
}

fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS downloads (
            id TEXT PRIMARY KEY,
            url TEXT NOT NULL,
            final_url TEXT,
            filename TEXT NOT NULL,
            save_dir TEXT NOT NULL,
            category TEXT NOT NULL,
            total_bytes INTEGER,
            downloaded_bytes INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL,
            supports_ranges INTEGER NOT NULL DEFAULT 0,
            etag TEXT,
            last_modified TEXT,
            connections INTEGER NOT NULL DEFAULT 1,
            requested_connections INTEGER,
            speed_limit_bps INTEGER,
            sha256_expected TEXT,
            request_headers_json TEXT,
            error_message TEXT,
            created_at TEXT NOT NULL,
            completed_at TEXT
        );

        CREATE TABLE IF NOT EXISTS segments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            download_id TEXT NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
            segment_index INTEGER NOT NULL,
            start_byte INTEGER NOT NULL,
            end_byte INTEGER NOT NULL,
            current_byte INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL,
            UNIQUE(download_id, segment_index)
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );",
    )
    .map_err(|e| format!("Failed to initialize SQLite schema: {e}"))?;

    ensure_downloads_column(conn, "requested_connections", "INTEGER")?;
    ensure_downloads_column(conn, "speed_limit_bps", "INTEGER")?;
    ensure_downloads_column(conn, "sha256_expected", "TEXT")?;
    ensure_downloads_column(conn, "request_headers_json", "TEXT")
}

fn ensure_downloads_column(
    conn: &Connection,
    column_name: &str,
    column_def: &str,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(downloads)")
        .map_err(|e| format!("Failed to inspect downloads table schema: {e}"))?;
    let existing = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Failed to read downloads table columns: {e}"))?;
    for col in existing {
        let name = col.map_err(|e| format!("Failed to decode column name: {e}"))?;
        if name == column_name {
            return Ok(());
        }
    }
    conn.execute(
        &format!("ALTER TABLE downloads ADD COLUMN {column_name} {column_def}"),
        [],
    )
    .map_err(|e| format!("Failed to add column {column_name} to downloads: {e}"))?;
    Ok(())
}

fn completed_at_for_task(task: &DownloadTask) -> Option<String> {
    if task.status != DownloadStatus::Completed {
        return None;
    }
    Some(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs().to_string())
            .unwrap_or_else(|_| "0".to_string()),
    )
}

fn replace_segments_in_tx(
    tx: &rusqlite::Transaction<'_>,
    task: &DownloadTask,
) -> Result<(), String> {
    tx.execute("DELETE FROM segments WHERE download_id = ?1", params![&task.id])
        .map_err(|e| format!("Failed to clear old segments: {e}"))?;

    let mut seg_stmt = tx
        .prepare(
            "INSERT INTO segments (
                download_id, segment_index, start_byte, end_byte, current_byte, status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(|e| format!("Failed to prepare segment insert: {e}"))?;

    for seg in &task.segments {
        seg_stmt
            .execute(params![
                &task.id,
                seg.index as i64,
                seg.start_byte as i64,
                seg.end_byte as i64,
                seg.downloaded_bytes as i64,
                status_to_str(seg.status),
            ])
            .map_err(|e| format!("Failed to insert segment row: {e}"))?;
    }

    Ok(())
}

fn serialize_request_headers(task: &DownloadTask) -> Option<String> {
    task.request_headers
        .as_ref()
        .filter(|h| !h.is_empty())
        .and_then(|h| serde_json::to_string(h).ok())
}

fn upsert_task_in_tx(tx: &rusqlite::Transaction<'_>, task: &DownloadTask) -> Result<(), String> {
    let completed_at = completed_at_for_task(task);
    let headers_json = serialize_request_headers(task);

    tx.execute(
        "INSERT INTO downloads (
            id, url, final_url, filename, save_dir, category, total_bytes,
            downloaded_bytes, status, supports_ranges, etag, last_modified,
            connections, requested_connections, speed_limit_bps, sha256_expected,
            request_headers_json, error_message, created_at, completed_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
        ON CONFLICT(id) DO UPDATE SET
            url = excluded.url,
            final_url = excluded.final_url,
            filename = excluded.filename,
            save_dir = excluded.save_dir,
            category = excluded.category,
            total_bytes = excluded.total_bytes,
            downloaded_bytes = excluded.downloaded_bytes,
            status = excluded.status,
            supports_ranges = excluded.supports_ranges,
            etag = excluded.etag,
            last_modified = excluded.last_modified,
            connections = excluded.connections,
            requested_connections = excluded.requested_connections,
            speed_limit_bps = excluded.speed_limit_bps,
            sha256_expected = excluded.sha256_expected,
            request_headers_json = excluded.request_headers_json,
            error_message = excluded.error_message,
            completed_at = COALESCE(excluded.completed_at, downloads.completed_at)",
        params![
            &task.id,
            &task.url,
            task.final_url.as_deref(),
            &task.filename,
            &task.save_dir,
            category_to_str(task.category),
            task.total_bytes.map(|v| v as i64),
            task.downloaded_bytes as i64,
            status_to_str(task.status),
            i64::from(task.supports_ranges),
            task.etag.as_deref(),
            task.last_modified.as_deref(),
            task.connections as i64,
            task.requested_connections.map(|v| v as i64),
            task.speed_limit_bps.map(|v| v as i64),
            task.sha256_expected.as_deref(),
            headers_json.as_deref(),
            task.error_message.as_deref(),
            &task.created_at,
            completed_at.as_deref(),
        ],
    )
    .map_err(|e| format!("Failed to upsert download row: {e}"))?;

    replace_segments_in_tx(tx, task)
}

fn update_task_if_exists_in_tx(
    tx: &rusqlite::Transaction<'_>,
    task: &DownloadTask,
) -> Result<bool, String> {
    let completed_at = completed_at_for_task(task);
    let headers_json = serialize_request_headers(task);

    let updated_rows = tx
        .execute(
            "UPDATE downloads SET
                url = ?2,
                final_url = ?3,
                filename = ?4,
                save_dir = ?5,
                category = ?6,
                total_bytes = ?7,
                downloaded_bytes = ?8,
                status = ?9,
                supports_ranges = ?10,
                etag = ?11,
                last_modified = ?12,
                connections = ?13,
                requested_connections = ?14,
                speed_limit_bps = ?15,
                sha256_expected = ?16,
                request_headers_json = ?17,
                error_message = ?18,
                completed_at = COALESCE(?19, completed_at)
             WHERE id = ?1",
            params![
                &task.id,
                &task.url,
                task.final_url.as_deref(),
                &task.filename,
                &task.save_dir,
                category_to_str(task.category),
                task.total_bytes.map(|v| v as i64),
                task.downloaded_bytes as i64,
                status_to_str(task.status),
                i64::from(task.supports_ranges),
                task.etag.as_deref(),
                task.last_modified.as_deref(),
                task.connections as i64,
                task.requested_connections.map(|v| v as i64),
                task.speed_limit_bps.map(|v| v as i64),
                task.sha256_expected.as_deref(),
                headers_json.as_deref(),
                task.error_message.as_deref(),
                completed_at.as_deref(),
            ],
        )
        .map_err(|e| format!("Failed to update download row: {e}"))?;

    if updated_rows == 0 {
        return Ok(false);
    }

    replace_segments_in_tx(tx, task)?;
    Ok(true)
}

fn status_to_str(status: DownloadStatus) -> &'static str {
    match status {
        DownloadStatus::Queued => STATUS_QUEUED,
        DownloadStatus::Downloading => STATUS_DOWNLOADING,
        DownloadStatus::Paused => STATUS_PAUSED,
        DownloadStatus::Completed => STATUS_COMPLETED,
        DownloadStatus::Error => STATUS_ERROR,
    }
}

fn str_to_status(s: &str) -> DownloadStatus {
    match s {
        STATUS_QUEUED => DownloadStatus::Queued,
        STATUS_DOWNLOADING => DownloadStatus::Downloading,
        STATUS_PAUSED => DownloadStatus::Paused,
        STATUS_COMPLETED => DownloadStatus::Completed,
        STATUS_ERROR => DownloadStatus::Error,
        _ => DownloadStatus::Paused,
    }
}

fn category_to_str(cat: FileCategory) -> &'static str {
    match cat {
        FileCategory::Video => CATEGORY_VIDEO,
        FileCategory::Programs => CATEGORY_PROGRAMS,
        FileCategory::Documents => CATEGORY_DOCUMENTS,
        FileCategory::Compressed => CATEGORY_COMPRESSED,
        FileCategory::Music => CATEGORY_MUSIC,
    }
}

fn str_to_category(s: &str) -> FileCategory {
    match s {
        CATEGORY_VIDEO => FileCategory::Video,
        CATEGORY_PROGRAMS => FileCategory::Programs,
        CATEGORY_COMPRESSED => FileCategory::Compressed,
        CATEGORY_MUSIC => FileCategory::Music,
        _ => FileCategory::Documents,
    }
}

#[cfg(test)]
mod tests {
    use super::Database;
    use crate::models::{AppSettings, DownloadStatus, DownloadTask, FileCategory, SegmentProgress};

    fn sample_task(id: &str, status: DownloadStatus) -> DownloadTask {
        DownloadTask {
            id: id.to_string(),
            url: "https://example.com/archive.zip".to_string(),
            final_url: Some("https://cdn.example.com/archive.zip".to_string()),
            filename: "archive.zip".to_string(),
            save_dir: "C:\\Downloads".to_string(),
            category: FileCategory::Compressed,
            total_bytes: Some(2048),
            downloaded_bytes: 512,
            speed_bps: 1024.0,
            eta_seconds: Some(1.5),
            status,
            supports_ranges: true,
            connections: 2,
            requested_connections: Some(8),
            speed_limit_bps: None,
            sha256_expected: None,
            request_headers: None,
            segments: vec![
                SegmentProgress {
                    index: 0,
                    start_byte: 0,
                    end_byte: 1023,
                    downloaded_bytes: 512,
                    status,
                },
                SegmentProgress {
                    index: 1,
                    start_byte: 1024,
                    end_byte: 2047,
                    downloaded_bytes: 0,
                    status,
                },
            ],
            etag: Some("\"abc-123\"".to_string()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".to_string()),
            error_message: None,
            created_at: "1700000000".to_string(),
        }
    }

    #[test]
    fn sqlite_persists_tasks_recovers_active_on_restart_and_saves_settings() {
        let mut temp_db = std::env::temp_dir();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        temp_db.push(format!("kinetixdm_db_test_{unique}.db"));

        {
            let db = Database::open_path(&temp_db).unwrap();
            db.upsert_task(&sample_task("dl-1", DownloadStatus::Downloading))
                .unwrap();
            db.upsert_task(&sample_task("dl-2", DownloadStatus::Completed))
                .unwrap();
            let settings = AppSettings {
                default_connections: 12,
                global_speed_limit_bps: Some(2 * 1024 * 1024),
                ..AppSettings::default()
            };
            db.save_settings(&settings).unwrap();
        }

        // Simulate app restart by opening a fresh Database handle on the same file.
        {
            let db = Database::open_path(&temp_db).unwrap();
            let loaded = db.load_tasks_and_recover().unwrap();
            assert_eq!(loaded.len(), 2);
            // ORDER BY rowid DESC puts newest (dl-2) first.
            assert_eq!(loaded[0].id, "dl-2");
            assert_eq!(loaded[0].status, DownloadStatus::Completed);
            assert_eq!(loaded[1].id, "dl-1");
            assert_eq!(loaded[1].status, DownloadStatus::Paused);
            assert_eq!(loaded[1].segments[0].status, DownloadStatus::Paused);
            assert_eq!(loaded[1].segments[0].downloaded_bytes, 512);
            assert_eq!(loaded[1].etag.as_deref(), Some("\"abc-123\""));

            let settings = db.load_settings().unwrap().unwrap();
            assert_eq!(settings.default_connections, 12);
            assert_eq!(settings.global_speed_limit_bps, Some(2 * 1024 * 1024));

            db.delete_task("dl-1").unwrap();
            assert_eq!(db.load_tasks_and_recover().unwrap().len(), 1);
        }

        let _ = std::fs::remove_file(&temp_db);
        let _ = std::fs::remove_file(format!("{}-wal", temp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", temp_db.display()));
    }

    #[test]
    fn update_task_if_exists_does_not_resurrect_deleted_task() {
        let db = Database::open_in_memory().unwrap();
        let mut task = sample_task("dl-race", DownloadStatus::Downloading);
        db.upsert_task(&task).unwrap();

        task.downloaded_bytes = 1024;
        assert!(db.update_task_if_exists(&task).unwrap());
        assert_eq!(db.load_tasks_and_recover().unwrap()[0].downloaded_bytes, 1024);

        db.delete_task("dl-race").unwrap();
        assert!(db.load_tasks_and_recover().unwrap().is_empty());

        task.downloaded_bytes = 2048;
        task.status = DownloadStatus::Completed;
        assert!(!db.update_task_if_exists(&task).unwrap());
        assert!(db.load_tasks_and_recover().unwrap().is_empty());
    }

    #[test]
    fn open_path_migrates_legacy_downloads_table_missing_phase4_columns() {
        let mut temp_db = std::env::temp_dir();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        temp_db.push(format!("kinetixdm_legacy_migration_{unique}.db"));

        {
            let conn = rusqlite::Connection::open(&temp_db).unwrap();
            conn.execute_batch(
                "CREATE TABLE downloads (
                    id TEXT PRIMARY KEY,
                    url TEXT NOT NULL,
                    final_url TEXT,
                    filename TEXT NOT NULL,
                    save_dir TEXT NOT NULL,
                    category TEXT NOT NULL,
                    total_bytes INTEGER,
                    downloaded_bytes INTEGER NOT NULL DEFAULT 0,
                    status TEXT NOT NULL,
                    supports_ranges INTEGER NOT NULL DEFAULT 0,
                    etag TEXT,
                    last_modified TEXT,
                    connections INTEGER NOT NULL DEFAULT 1,
                    error_message TEXT,
                    created_at TEXT NOT NULL,
                    completed_at TEXT
                );
                INSERT INTO downloads (
                    id, url, filename, save_dir, category, total_bytes,
                    downloaded_bytes, status, supports_ranges, connections, created_at
                ) VALUES (
                    'dl-old', 'https://example.com/old.zip', 'old.zip', 'Downloads',
                    'compressed', 1024, 256, 'paused', 1, 4, '100'
                );",
            )
            .unwrap();
        }

        let db = Database::open_path(&temp_db).unwrap();
        let loaded = db.load_tasks_and_recover().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "dl-old");
        assert_eq!(loaded[0].speed_limit_bps, None);
        assert_eq!(loaded[0].sha256_expected, None);
        assert_eq!(loaded[0].request_headers, None);

        let _ = std::fs::remove_file(&temp_db);
        let _ = std::fs::remove_file(format!("{}-wal", temp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", temp_db.display()));
    }
}
