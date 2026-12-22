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
|  - db/       : SQLite (WAL) persistence & startup recovery              |
|  - queue/    : Concurrency scheduler (FIFO pending queue)       |
|  - tray/     : System tray & low-RAM background lifecycle       |
+-------------------------------+-------------------------------+
                                |
                    [Disk (.part -> final)] + [SQLite DB (WAL)]
```

## 2. Performance Targets & Invariants

1. **Zero JS Byte Streaming:** File bytes never cross IPC. Only compact progress snapshots (`u64` offsets, `f64` speed) cross to WebView2.
2. **Bounded IPC Frequency:** Aggregate segment stats in memory and emit UI updates on state transitions and at ~150 ms intervals.
3. **Buffered Positional Writes & Coordinated Work-Stealing:** Workers buffer chunks in reusable 128 KiB buffers and write concurrently at exact byte offsets via `PositionalFile` (`FileExt::seek_write` on Windows, `write_all_at` on Unix), coordinating segment bounds/cursors/progress in `TransferProgress` so fast workers can split trailing bytes of slow segments without overlap or gaps (synced by the 150 ms ticker and persisted in SQLite).
4. **Safe Offset Writes:** Each segment writes to its assigned byte range `[start, end]` in a `.part` file, renaming atomically to a unique final filename only after all segments complete.
5. **ETag / `If-Range` Safety:** Probes capture `ETag` and `Last-Modified`; ranged resume verifies `.part` existence/length (`is_part_file_valid_for_resume`), re-probes validators, and sends `If-Range` on segment `Range` requests—restarting cleanly from byte `0` if the remote resource changed.
6. **Tray Idle Memory:** When `minimize_to_tray` is enabled, closing/hiding destroys the main WebView2 window and intercepts `RunEvent::ExitRequested` so Rust workers, SQLite, and the tray icon stay alive with minimal background RAM; showing recreates the window from `tauri.conf.json`.

## 3. Rust Module Layout (`src-tauri/src/`)

### Current Implemented Layout
```text
src-tauri/src/
├── main.rs              # Windows subsystem entrypoint
├── bin/
│   └── kinetixdm_host.rs # Native Messaging host binary (KinetixDM-host.exe) for Chrome/Edge
├── lib.rs               # Tauri builder, dialog/opener plugins, SQLite AppState, browser bridge setup
├── browser_bridge/
│   ├── mod.rs
│   ├── protocol.rs      # Native Messaging framing, DTOs, token & header helpers
│   ├── registry.rs      # Manifest generation & HKCU Chrome/Edge registry helper
│   └── server.rs        # Authenticated loopback TCP bridge server -> IPC/events
├── commands/
│   ├── mod.rs
│   ├── browser.rs       # get_browser_host_status, register_browser_host, unregister_browser_host
│   ├── downloads.rs     # list, add, pause, resume, remove, open_download_folder, open_downloaded_file
│   └── settings.rs      # get_settings, update_settings (+ sanitize_settings)
├── db/
│   ├── mod.rs
│   └── sqlite.rs        # SQLite WAL persistence for downloads, segments, settings & startup recovery
├── engine/
│   ├── mod.rs           # probe_url, build_segments, work-stealing TransferProgress, PositionalFile, If-Range resume, 150ms ticker
│   ├── checksum.rs      # SHA-256 normalization, streaming file hashing, and pre-finalize verification
│   ├── host_queue.rs    # Shared per-host ConnectionQueue with fair FIFO turns, 429 cooldown, and soft yielding
│   └── limiter.rs       # Global & per-download debt-based async token-bucket rate limiter
├── clipboard/
│   └── mod.rs           # Optional Windows clipboard URL watcher emitting clipboard://url-detected
├── queue/
│   ├── mod.rs
│   └── scheduler.rs     # QueueScheduler enforcing max_concurrent_downloads with FIFO promotion
├── tray/
│   └── mod.rs           # Windows system tray (Hide/Show, Pause All, Resume All, Exit) & low-RAM window lifecycle
└── models/
    └── mod.rs           # AppState & Serde DTOs shared with TypeScript
```

### Planned Future Refactors (Optional)
```text
src-tauri/src/
└── engine/
    ├── probe.rs         # Split probe helpers (optional refactor)
    ├── downloader.rs    # Multi-segment coordinator & work-stealing
    └── segment.rs       # Segment worker loop & retry backoff
```

## 4. SQLite Data Model (`kinetixdm.db`)

- `downloads`: `id`, `url`, `final_url`, `filename`, `save_dir`, `category`, `total_bytes`, `downloaded_bytes`, `status`, `supports_ranges`, `etag`, `last_modified`, `connections`, `requested_connections`, `speed_limit_bps`, `sha256_expected`, `request_headers_json`, `error_message`, `created_at`, `completed_at`.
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
- `get_browser_host_status() -> BrowserHostStatus`
- `register_browser_host(extension_id: String, host_path: Option<String>) -> BrowserHostStatus`
- `unregister_browser_host() -> BrowserHostStatus`
- `take_pending_browser_downloads() -> Vec<BrowserDownloadPayload>`

### Events (`listen`)
- `download://progress` — Emits a single `DownloadTask` (`serde` camelCase) snapshot on status transitions (start, pause, complete, error) and every ~150 ms during active transfers (`tauriApi.onDownloadProgress`).
- `clipboard://url-detected` — Emits a detected downloadable `http(s)` URL string when `clipboard_watch` is enabled (`tauriApi.onClipboardUrl`).
- `browser://download-request` — Emits a `BrowserDownloadPayload` from `KinetixDM-host.exe` to open `AddDownloadModal` with browser cookies/headers attached (`tauriApi.onBrowserDownloadRequest`).
- `browser://batch-links` — Emits a `BrowserBatchPayload` from `KinetixDM-host.exe` to open `BatchGrabberModal` (`tauriApi.onBrowserBatchLinks`).
