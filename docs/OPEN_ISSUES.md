# KinetixDM — Open Issues & Follow-up Improvements

Tracking non-blocking bugs, edge cases, and technical polish items deferred for future work.

Status tags: `[DONE]` | `[IN PROGRESS]` | `[TODO]`

---

## 1. Download Engine Edge Cases

- `[DONE]` **Reject premature EOF on ranged segments (`src-tauri/src/engine/mod.rs`)**
  - In `attempt_segment_transfer`, returning a retryable `SegmentAttemptError` when `supports_ranges && *current_offset <= seg.end_byte` at stream EOF prevents truncated `206` streams from marking incomplete segments `Completed`.

- `[DONE]` **Avoid sending `Range: bytes=0-0` for 0-byte files (`src-tauri/src/engine/mod.rs`)**
  - `execute_transfer` now sets `supports_ranges = task.supports_ranges && task.total_bytes.is_some_and(|t| t > 0)`.

- `[TODO]` **Handle validator-drop edge cases & explicit loop-top cancel check (`src-tauri/src/engine/mod.rs`)**
  - `remote_resource_changed` only flags ETag changes when both old and new probes return `Some(etag)`; if a server stops returning an ETag or serves only a weak ETag (`W/"..."`) without `Last-Modified`, mid-transfer changes won't be detected by `If-Range`.
  - Add an explicit `if *cancel_rx.borrow()` check at the top of the `stream.next()` loop in `attempt_segment_transfer`.

- `[TODO]` **Surface SQLite startup fallback errors in the UI (`src-tauri/src/lib.rs`)**
  - If `Database::open_path` fails on startup, `lib.rs` logs via `eprintln!` and falls back to an in-memory DB without surfacing a warning banner to the frontend.

- `[TODO]` **Re-probe size & `Accept-Ranges` on resume even without `ETag`/`Last-Modified` (`src-tauri/src/engine/mod.rs`)**
  - `run_download_with_control` currently skips `probe_url_cancellable` when `etag` and `last_modified` are both `None` (`has_validator == false`), bypassing `total_bytes` and `supports_ranges` mismatch detection in `remote_resource_changed` when resuming against servers without validators.

- `[TODO]` **Emit `Queued` state immediately on `resume_download_by_id` (`src-tauri/src/commands/downloads.rs`)**
  - `resume_download_by_id` updates SQLite and in-memory state to `Queued`, but does not emit `download://progress` until `run_download_with_control` finishes its optional resume probe and reaches `Downloading`; on slow networks the UI continues showing `Paused` during that window.

- `[TODO]` **Pause signal sent before `spawn_download_task` registers a token is silently lost (`src-tauri/src/commands/downloads.rs`, `src-tauri/src/engine/mod.rs`)**
  - `create_and_enqueue_download` and `resume_download_by_id` claim a `run_id` before `spawn_download_task` inserts the new `ActiveTaskControl` into `cancel_tokens`. A `pause_download_by_id` arriving in that window hits no token (or the prior exiting run's token), and the new worker starts with a fresh `cancel_rx = false`.

- `[TODO]` **Skip immediate `t = 0` ticker emit and guard `ResourceChanged` reprobe write (`src-tauri/src/engine/mod.rs`)**
  - `tokio::time::interval(Duration::from_millis(150))` fires immediately on its first `.tick()`, causing `execute_transfer`'s progress ticker to emit a redundant `0 B/s` snapshot before 150 ms elapse (even if `cancel_rx` is already `true`). Consume the initial tick or set `interval.reset()` / `tokio::time::interval_at`.
  - In `run_download_with_control`, the `ResourceChanged` branch mutates `tasks` after `probe_url_cancellable` without re-checking `state.is_current_run(&id, run_id)`.

- `[TODO]` **Reuse `parse_content_range_header` in `probe_url` and enforce subrange `end` cap (`src-tauri/src/engine/mod.rs`)**
  - `probe_url`'s `206` fallback parses `Content-Range` via `s.split('/').nth(1)` instead of reusing `parse_content_range_header`, which rejects `bytes */total` and handles whitespace cleanly.
  - When a server returns a valid shorter subrange (e.g., `bytes 100-149/500` for a segment ending at `199`), `exceeds_segment_boundary` currently caps writes at `seg.end_byte + 1` rather than the response's advertised `end + 1`.

- `[TODO]` **Rate limiter: lowered cap bypasses in-flight sleep & cancelled wait retains debt (`src-tauri/src/engine/limiter.rs`)**
  - In `acquire_rate_limit`, waking on `global_changed` returns `true` immediately even when `set_rate` *lowered* the cap, allowing the single in-flight chunk to skip the rest of its wait (the next chunk uses the new slower rate).
  - Returning `false` on cancel/abort leaves the cancelled chunk's reserved bytes as debt in `global_limiter`, which can briefly stall other active downloads when the global cap is very low (e.g., `10 KB/s`).
  - `acquire_rate_limit` subscribes to `global.subscribe_changes()` after `global.reserve(bytes)`; subscribing before `reserve` avoids missing a concurrent `set_rate` update in that window.

- `[TODO]` **Work-stealing: derive `max_segments_for_task` from `requested_connections` (`src-tauri/src/engine/mod.rs`)**
  - `max_segments_for_task(task.segments.len())` doubles the *current* segment count rather than the user's initial `requested_connections`, so repeated pause/resume cycles after splits can expand the cap (`2 -> 4 -> 8 -> 16 -> 32`) up to `MAX_DYNAMIC_SEGMENTS`.

- `[TODO]` **Tray & clipboard background polish (`src-tauri/src/clipboard/mod.rs`, `src-tauri/src/tray/mod.rs`, `src-tauri/src/lib.rs`)**
  - When minimized to low-RAM tray mode (WebView2 destroyed), `clipboard://url-detected` emits to zero windows and is silently dropped; consider queuing it for the next open or offering an optional auto-open setting.
  - `platform::read_clipboard_text` runs on the Tokio worker thread instead of `spawn_blocking` and caps reads by `MAX_UTF16_UNITS` without checking `GlobalSize(handle)`.
  - Tray **Exit** calls `app.exit(0)` immediately without pausing/flushing active workers' latest `.part` progress to SQLite (up to 1.5 s since the last checkpoint).
  - `recreate_main_window` silently discards `WebviewWindowBuilder::from_config`/`.build()` errors instead of logging them, and `toggle_main_window` hides/destroys a visible-but-unfocused window on first tray click instead of bringing it to front.
  - `spawn_clipboard_watcher` never clears `last_emitted` when non-download text is copied, so copying URL A → cancelling → copying plain text → copying URL A again suppresses re-detection.

- `[TODO]` **Add verification status feedback & expose `Pause All` / `Resume All` in UI (`src/components/downloads/DownloadRow.tsx`, `src-tauri/src/commands/downloads.rs`)**
  - On multi-GB downloads with `sha256_expected`, the UI shows `100%` / `Downloading` at `0 B/s` while `verify_file_sha256` hashes `.part` on disk; consider showing a `Verifying` indicator.
  - `pause_all_downloads` and `resume_all_downloads` are currently only wired to the tray menu; optionally expose them as IPC commands / toolbar actions.

- `[TODO]` **Update stale atomic-progress comment & test name after work-stealing refactor (`src-tauri/src/engine/mod.rs`)**
  - The ticker comment (`reading lock-free atomics`) and test name `transfer_progress_atomics_sync_to_task_accurately` predate the switch to mutex-coordinated `SegmentCoord` work-stealing.

---

## 2. Frontend UX & Polish

- `[TODO]` **Clamp out-of-range `AddDownloadModal` connections on Enter submit (`src/components/modals/AddDownloadModal.tsx`)**
  - Add `noValidate` on the `<form>` and validate `http:`/`https:` URLs in `handleSubmit` so pressing **Enter** inside `#dl-conn` with an out-of-range number clamps via `parseBoundedInteger` instead of being blocked by native browser `min`/`max` validation.

- `[TODO]` **Finish UI token/constant cleanup and fractional `MB/s` unit preservation (`src/components/modals/DownloadCompleteModal.tsx`, `src/components/downloads/SegmentInspector.tsx`, `src/utils/settingsForm.ts`)**
  - Replace hardcoded `text-emerald-400` in `DownloadCompleteModal.tsx` with `text-status-done`, and replace raw `"completed"` / `"error"` string literals in `SegmentInspector.tsx` with `DOWNLOAD_STATUS`.
  - Optionally preserve fractional `MB/s` units (e.g., `1.5 MB/s`) in `createSettingsFormValues` instead of reopening as `KB/s`.

- `[TODO]` **Hide native spinner arrows on `type="number"` input fields (`src/components/ui/input.tsx`, `src/components/modals/AddDownloadModal.tsx`, `src/components/modals/SettingsModal.tsx`)**
  - Remove the browser/WebView2 up/down spinner arrows on numeric `Input` fields (such as connections, concurrent downloads, and speed limit inputs) using CSS (`::-webkit-inner-spin-button`, `::-webkit-outer-spin-button`, and `appearance: textfield`).

- `[TODO]` **Merge `listDownloads()` with live events & reuse `formatError` in `DownloadCompleteModal` (`src/hooks/useDownloadsWorkbench.ts`, `src/components/modals/DownloadCompleteModal.tsx`, `src/components/modals/RemoveDownloadModal.tsx`)**
  - `listDownloads().then(...)` replaces `tasks` via `setTasks(loaded)` rather than merging with any `download://progress` / `addDownload` updates or filtering `removedIdsRef` if events arrive before initial load resolves.
  - `DownloadCompleteModal.tsx` formats errors inline (`err instanceof Error ? ...`) instead of reusing `formatError`, and `RemoveDownloadModal.tsx` closes even when `removeDownload` fails (leaving the error only in `ErrorBanner`).

- `[TODO]` **Minor UI polish in `DownloadRow`, `CategorySidebar`, `DownloadCompleteModal`, and `StatusBar`**
  - `DownloadRow.tsx`: truncated filename cell uses `title={task.url}` instead of showing the full filename (URL is already shown in `SegmentInspector`).
  - `CategorySidebar.tsx` / `downloadFilters.ts`: consider adding `Paused` / `Error` sidebar filters for large download lists.
  - `DownloadCompleteModal.tsx`: reset `error` when `task?.id` changes directly without closing.
  - `StatusBar.tsx`: prefer explicit `speedLimitBps !== null && speedLimitBps > 0` check over truthiness.

- `[TODO]` **Guard `formatBytes` against `0 < bytes < 1` and filename edge cases (`src/utils/format.ts`, `src-tauri/src/engine/mod.rs`)**
  - `formatBytes(0.5)` (and `formatSpeed` for stalling downloads with `0 < speedBps < 1`) computes unit index `-1`, returning `"NaN undefined"` / `"NaN undefined/s"`; clamp the computed index with `Math.max(0, ...)`.
  - `parse_content_disposition_filename` splits on `;` without respecting quotes, truncating filenames containing semicolons (e.g., `filename="a;b.zip"`).
  - `sanitize_filename` checks Windows reserved device names (`CON`, `NUL`, etc.) against `split_filename_stem_ext` (last dot) instead of the prefix before the first dot (e.g., `CON.tar.gz`).

---

## 3. Documentation Sync

- `[DONE]` **Document `requested_connections` column in `docs/ARCHITECTURE.md` (`docs/ARCHITECTURE.md`)**
  - Added `requested_connections` to the `downloads` schema list in Section 4 (matching `src-tauri/src/db/sqlite.rs`) and removed the already-implemented `clipboard/` entry from the planned expansion block.
