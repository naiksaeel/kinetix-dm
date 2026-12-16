# KinetixDM — Phase 1 & 2 Fixes and Improvements

Tracking bugs, specification mismatches, and technical improvements identified during the Phase 1 & 2 audit.

Status tags: `[DONE]` | `[IN PROGRESS]` | `[TODO]`

---

## 1. Bugs & Incorrect Behavior

- `[DONE]` **Duplicate download rows on add (`src/App.tsx`)**
  - `handleAddDownload` now uses `upsertTask` so an incoming `download://progress` event arriving before `addDownload()` resolves does not create a duplicate row or overwrite live status back to `queued`.

- `[TODO]` **`AddDownloadModal` ignores loaded/updated settings (`src/components/modals/AddDownloadModal.tsx`)**
  - `saveDir` and `connections` are initialized once from `INITIAL_SETTINGS` (`"Downloads"`, `8`) before `tauriApi.getSettings()` resolves in `src/App.tsx`, and never sync when `open` becomes `true` or after settings are saved.
  - **Fix:** Sync draft `saveDir` and `connections` via `useEffect` when `open`, `defaultSaveDir`, or `defaultConnections` updates.

- `[TODO]` **Require `206 Partial Content` for ranged segment requests (`src-tauri/src/engine/mod.rs`)**
  - `download_segment` currently checks `resp.status().is_success()` when `supports_ranges` is `true`. If a server ignores `Range` and responds with `200 OK`, all segment workers download from byte `0` and corrupt the `.part` file.
  - **Fix:** Require `reqwest::StatusCode::PARTIAL_CONTENT` when `supports_ranges` is `true` (or fall back cleanly to single-stream from offset `0`).

- `[TODO]` **Reset byte counters when resuming non-range downloads (`src-tauri/src/engine/mod.rs`)**
  - When `supports_ranges` is `false`, `resume_download` restarts the HTTP `GET` from byte `0` without resetting `task.downloaded_bytes` and `seg.downloaded_bytes`, causing progress to exceed `100%`.
  - **Fix:** Reset `downloaded_bytes` (and truncate/recreate `.part`) before restarting a non-range transfer.

- `[TODO]` **Verify `.part` file existence/size on resume (`src-tauri/src/engine/mod.rs`)**
  - `execute_transfer` opens `.part` with `.create(true)` without checking if the file was deleted externally while paused, which leaves sparse zero-filled gaps for previously recorded `downloaded_bytes`.
  - **Fix:** On resume, verify `.part` exists and matches expected size; otherwise reset progress and restart cleanly.

- `[TODO]` **Sanitize inferred filenames, decode URLs, and avoid silent overwrites (`src-tauri/src/commands/downloads.rs`, `src-tauri/src/engine/mod.rs`)**
  - `infer_filename` does not URL-decode (`%20`), strip Windows-invalid filename characters (`<>:"/\|?*`), guard against `..`, or parse `Content-Disposition`.
  - `finalize_part_file` deletes any existing file at `final_path` instead of auto-renaming (`file (1).ext`), and concurrent downloads with the same filename collide on the same `.part` file.

- `[TODO]` **Surface download and settings errors in the UI (`src/components/downloads/SegmentInspector.tsx`, `src/components/modals/SettingsModal.tsx`, `src/App.tsx`)**
  - `SegmentInspector` never renders `task.errorMessage` when `task.status === "error"`.
  - `SettingsModal.handleSubmit` closes the modal without `try/catch` or displaying save errors.
  - `handlePauseById`, `handleResumeById`, `handleRemoveById`, and initial `listDownloads()`/`getSettings()` calls in `src/App.tsx` do not handle rejected promises.

- `[TODO]` **Validate `update_settings` inputs and expose `deleteFile` on removal (`src-tauri/src/commands/settings.rs`, `src/App.tsx`)**
  - `update_settings` accepts unclamped `default_connections` and `max_concurrent_downloads` (e.g., `0`).
  - `handleRemoveById` hardcodes `removeDownload(id, false)`, leaving `.part` files orphaned on disk with no UI option to delete files.

---

## 2. Doc & Spec Mismatches

- `[TODO]` **Implement missing keyboard shortcuts (`src/App.tsx`, `docs/UI_COMPONENT_MAP.md`)**
  - `UI_COMPONENT_MAP.md` specifies `Ctrl+N` (Add URL), `Delete` (remove selected), `Space` (pause/resume selected), and `Escape` (close modal). `Delete` and `Space` are not wired up yet.

- `[TODO]` **Add `globalSpeedLimitBps` control to `SettingsModal` (`src/components/modals/SettingsModal.tsx`)**
  - `StatusBar` renders `globalSpeedLimitBps` and `AppSettings` includes it, but `SettingsModal` has no input to configure it (and numeric inputs use `|| 8` / `|| 3`, making clearing/clamping awkward).

- `[TODO]` **Sync `docs/PLAN.md` with existing `engine/mod.rs` work (`docs/PLAN.md`)**
  - Phase 3 marks URL probing (`HEAD` + `GET Range: bytes=0-0`), single-stream fallback, multi-connection downloader, and `.part` pre-allocation as `[TODO]`, even though initial implementations already exist in `src-tauri/src/engine/mod.rs`. Update Phase 3 items to distinguish completed basics from remaining work (SQLite, `ETag`/`If-Range`, `Content-Disposition`, pooled buffers, tests).

- `[TODO]` **Update package author metadata (`src-tauri/Cargo.toml`)**
  - Replace placeholder `authors = ["you"]`.

---

## 3. Performance, UX & Accessibility Improvements

- `[TODO]` **Reduce `tasks` write-lock and `File` mutex contention (`src-tauri/src/engine/mod.rs`)**
  - Every chunk read across all segment workers currently acquires `state.tasks.write().await` and `file.lock().await` for `seek` + `write_all`. Move per-segment byte counters to `AtomicU64` read by the 150 ms ticker, and batch/buffer writes or use positional writes on Windows.

- `[TODO]` **Make `SegmentInspector` grid adapt to connection count (`src/components/downloads/SegmentInspector.tsx`)**
  - Replace hardcoded `grid-cols-8` with a responsive/adaptive grid so `1–16` segments render without awkward gaps or uneven rows.

- `[TODO]` **Improve unknown-size (`totalBytes === null`) download display (`src/components/downloads/DownloadRow.tsx`)**
  - Show `downloadedBytes` and an indeterminate progress indicator instead of `--` size and `0%` so active unknown-size downloads don't appear stalled.

- `[TODO]` **Use CSS status tokens & add icon button accessibility labels (`src/components/downloads/DownloadRow.tsx`, `src/styles/tokens.css`, `src/components/layout/TitleToolbar.tsx`)**
  - Wire `--status-done`, `--status-paused`, `--status-error`, and `--status-queued` from `tokens.css` instead of hardcoded Tailwind palette colors.
  - Add `aria-label="Settings"` to the icon-only Settings button in `TitleToolbar.tsx`.
