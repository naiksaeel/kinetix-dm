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
|  - commands/ : IPC entrypoints & validation                   |
|  - engine/   : HTTP probe, Range splitter, worker pool, hash  |
|  - queue/    : Concurrency scheduler & token-bucket limiter   |
|  - db/       : SQLite (WAL) persistence for tasks & segments  |
|  - tray/     : System tray & clipboard monitor                |
+-------------------------------+-------------------------------+
                                |
                    [Disk (.part -> final)] + [SQLite DB]
```

## 2. Performance Targets & Invariants

1. **Zero JS Byte Streaming:** File bytes never cross IPC. Only compact progress snapshots (`u64` offsets, `f64` speed) cross to WebView2.
2. **Bounded IPC Frequency:** Aggregate segment stats in memory and emit UI updates at ~150 ms intervals.
3. **Buffer Pooling:** Reuse fixed-size read buffers (e.g., 64 KiB – 256 KiB per worker) instead of allocating per TCP read.
4. **Safe Offset Writes:** Each segment writes to its assigned byte range `[start, end]` in a `.part` file, renaming atomically to the final filename only after all segments complete and optional checksum passes.
5. **ETag / `If-Range` Safety:** On resume, validate `ETag` or `Last-Modified`. If the remote file changed, restart cleanly instead of silently corrupting the file.
6. **Tray Idle Memory:** Allow closing/destroying the main WebView window to the system tray while Rust workers and IPC/Native Messaging stay alive.

## 3. Proposed Rust Module Layout (`src-tauri/src/`)

```text
src-tauri/src/
├── main.rs              # Windows subsystem entrypoint
├── lib.rs               # Tauri builder, plugins, managed state, tray setup
├── commands/
│   ├── mod.rs
│   ├── downloads.rs     # add, pause, resume, remove, list, open_folder
│   └── settings.rs      # get_settings, update_settings
├── engine/
│   ├── mod.rs
│   ├── probe.rs         # HEAD / Range=0-0 metadata & filename detection
│   ├── downloader.rs    # Multi-segment coordinator & single-stream fallback
│   ├── segment.rs       # Segment worker loop & retry backoff
│   └── limiter.rs       # Global & per-task async token bucket
├── queue/
│   └── scheduler.rs     # Max active downloads & FIFO/priority queue
├── db/
│   ├── mod.rs
│   └── sqlite.rs        # Tasks & segments tables (WAL mode)
└── models/
    └── mod.rs           # Serde DTOs shared with TypeScript
```

## 4. SQLite Data Model (Planned)

- `downloads`: `id`, `url`, `final_url`, `filename`, `save_dir`, `category`, `total_bytes`, `downloaded_bytes`, `status`, `supports_ranges`, `etag`, `last_modified`, `connections`, `speed_limit_bps`, `sha256_expected`, `error_message`, `created_at`, `completed_at`.
- `segments`: `id`, `download_id`, `segment_index`, `start_byte`, `end_byte`, `current_byte`, `status`.
- `settings`: `key`, `value` (JSON-encoded app config: `default_save_dir`, `default_connections`, `max_concurrent_downloads`, `global_speed_limit_bps`, `clipboard_watch`, `minimize_to_tray`).

## 5. Tauri IPC Contract

### Commands (`invoke`)
- `list_downloads() -> Vec<DownloadTask>`
- `probe_url(url: String) -> UrlProbeResult`
- `add_download(req: AddDownloadRequest) -> DownloadTask`
- `pause_download(id: String) -> ()`
- `resume_download(id: String) -> ()`
- `remove_download(id: String, delete_file: bool) -> ()`
- `open_download_location(id: String) -> ()`
- `get_settings() -> AppSettings`
- `update_settings(settings: AppSettings) -> ()`

### Events (`listen`)
- `download://progress` — Batched array of `{ id, downloadedBytes, totalBytes, speedBps, etaSeconds, segments[] }`
- `download://status` — `{ id, status, errorMessage? }`
