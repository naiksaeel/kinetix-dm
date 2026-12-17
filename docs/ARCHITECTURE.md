# KinetixDM System Architecture

## 1. High-Level Split

```text
+---------------------------------------------------------------+
|  React + TypeScript Frontend (Edge WebView2)                  |
|  - CategorySidebar, DownloadTable, SegmentInspector, Modals   |
|  - Subscribes to throttled Tauri events (150ms progress tick) |
+-------------------------------+-------------------------------+
                                | Tauri v2 IPC (invoke / emit)
+-------------------------------v-------------------------------+
|  Rust Backend (src-tauri/src/)                                |
|  - commands/ : IPC entrypoints & input sanitization           |
|  - engine/   : HTTP probe, Range splitter, worker pool, retry |
|  - models/   : AppState & Serde DTOs shared with TypeScript   |
|  - queue/    : (Planned) Concurrency scheduler & rate limiter |
|  - db/       : (Planned) SQLite (WAL) persistence             |
|  - tray/     : (Planned) System tray & clipboard monitor      |
+-------------------------------+-------------------------------+
                                |
                    [Disk (.part -> final)] + [SQLite DB (Planned)]
```

## 2. Performance Targets & Invariants

1. **Zero JS Byte Streaming:** File bytes never cross IPC. Only compact progress snapshots (`u64` offsets, `f64` speed) cross to WebView2.
2. **Bounded IPC Frequency:** Aggregate segment stats in memory and emit UI updates on state transitions and at ~150 ms intervals.
3. **Buffer Pooling (Target):** Move from per-chunk `reqwest::bytes_stream()` allocations and `Mutex<File>`/`tasks.write()` lock contention to pooled read buffers, `AtomicU64` counters, and positional writes.
4. **Safe Offset Writes:** Each segment writes to its assigned byte range `[start, end]` in a `.part` file, renaming atomically to a unique final filename only after all segments complete.
5. **ETag / `If-Range` Safety (Target):** Currently `.part` existence/length is verified on ranged resume (`is_part_file_valid_for_resume`). Full `ETag` / `Last-Modified` / `If-Range` validation across restarts is planned for Phase 3 SQLite persistence.
6. **Tray Idle Memory (Target):** Allow closing/destroying the main WebView window to the system tray while Rust workers and IPC/Native Messaging stay alive (planned Phase 4).

## 3. Rust Module Layout (`src-tauri/src/`)

### Current Implemented Layout
```text
src-tauri/src/
├── main.rs              # Windows subsystem entrypoint
├── lib.rs               # Tauri builder, dialog/opener plugins, managed AppState, IPC handler
├── commands/
│   ├── mod.rs
│   ├── downloads.rs     # list, add, pause, resume, remove, open_download_folder, open_downloaded_file
│   └── settings.rs      # get_settings, update_settings (+ sanitize_settings)
├── engine/
│   └── mod.rs           # probe_url, build_segments, ConnectionQueue, segment workers, 150ms ticker
└── models/
    └── mod.rs           # AppState & Serde DTOs shared with TypeScript
```

### Planned Phase 3–4 Expansion
```text
src-tauri/src/
├── engine/
│   ├── probe.rs         # HEAD / Range=0-0 metadata, ETag/Last-Modified, filename detection
│   ├── downloader.rs    # Multi-segment coordinator & single-stream fallback
│   ├── segment.rs       # Segment worker loop, retry backoff & work-stealing
│   └── limiter.rs       # Global & per-task async token bucket
├── queue/
│   └── scheduler.rs     # Max active downloads & FIFO/priority queue
├── db/
│   ├── mod.rs
│   └── sqlite.rs        # Tasks & segments tables (WAL mode)
└── tray/
    └── mod.rs           # Windows system tray & clipboard monitor
```

## 4. SQLite Data Model (Planned)

- `downloads`: `id`, `url`, `final_url`, `filename`, `save_dir`, `category`, `total_bytes`, `downloaded_bytes`, `status`, `supports_ranges`, `etag`, `last_modified`, `connections`, `speed_limit_bps`, `sha256_expected`, `error_message`, `created_at`, `completed_at`.
- `segments`: `id`, `download_id`, `segment_index`, `start_byte`, `end_byte`, `current_byte`, `status`.
- `settings`: `key`, `value` (JSON-encoded app config: `default_save_dir`, `default_connections`, `max_concurrent_downloads`, `global_speed_limit_bps`, `clipboard_watch`, `minimize_to_tray`).

## 5. Tauri IPC Contract

### Commands (`invoke`)
- `list_downloads() -> Vec<DownloadTask>`
- `add_download(request: AddDownloadRequest) -> DownloadTask` (internally calls `engine::probe_url` before spawning)
- `pause_download(id: String) -> ()`
- `resume_download(id: String) -> ()`
- `remove_download(id: String, delete_file: bool) -> ()` (accepts camelCase `deleteFile` from frontend)
- `open_download_folder(save_dir: String, filename: Option<String>) -> ()` (reveals file if present, otherwise opens directory)
- `open_downloaded_file(save_dir: String, filename: String) -> ()`
- `get_settings() -> AppSettings`
- `update_settings(settings: AppSettings) -> AppSettings` (sanitizes and returns the normalized settings)

### Events (`listen`)
- `download://progress` — Emits a single `DownloadTask` (`serde` camelCase) snapshot on status transitions (start, pause, complete, error) and every ~150 ms during active transfers (`tauriApi.onDownloadProgress`).
