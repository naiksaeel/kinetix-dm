# KinetixDM — Known Issues & Improvements

Tracking bugs, specification mismatches, and technical improvements identified during Phase 1–3 audits.

Status tags: `[DONE]` | `[IN PROGRESS]` | `[TODO]`

---

## 1. Bugs & Incorrect Behavior

- `[DONE]` **Duplicate download rows on add (`src/App.tsx`)**
  - `handleAddDownload` now uses `upsertTask` so an incoming `download://progress` event arriving before `addDownload()` resolves does not create a duplicate row or overwrite live status back to `queued`.

- `[DONE]` **`AddDownloadModal` ignores loaded/updated settings (`src/components/modals/AddDownloadModal.tsx`, `src/components/modals/SettingsModal.tsx`)**
  - Added a `useEffect` syncing `saveDir`, `connections`, and clearing `error` whenever `open`, `defaultSaveDir`, or `defaultConnections` updates, clamped submitted `connections` to `1..16`, and added native **Browse** folder pickers (`tauri-plugin-dialog` + `tauriApi.pickFolder`) to both `AddDownloadModal` and `SettingsModal`.

- `[DONE]` **Require `206 Partial Content` for ranged segment requests (`src-tauri/src/engine/mod.rs`)**
  - Added `validate_segment_response_status` so ranged segment requests require `HTTP 206 Partial Content` instead of accepting `200 OK`, preventing overlapping full-body writes across segments (with unit tests).

- `[DONE]` **Unknown-size (`Content-Length` absent) completed downloads show `0%` and narrow bottom segment bar (`src-tauri/src/engine/mod.rs`, `src/components/downloads/DownloadRow.tsx`, `src/components/downloads/SegmentInspector.tsx`)**
  - Chunked responses without `Content-Length` (e.g., HTML/GitHub pages) left `total_bytes = None` and `end_byte = 0` on completion, causing `DownloadRow` to show `0%` and `--` size, while `SegmentInspector`'s fixed `grid-cols-8` squeezed a 1-segment download into 1/8th width.
  - Added `mark_task_completed` to populate `total_bytes` and segment `end_byte` upon completion, fixed `DownloadRow` to show `100%` when completed and downloaded size / indeterminate pulse while streaming, and made `SegmentInspector`'s grid adapt to `task.segments.length`.

- `[DONE]` **Transient segment errors & `429 Too Many Requests` fail large downloads mid-transfer (e.g., `https://fsn1-speed.hetzner.com/1GB.bin`) (`src-tauri/src/engine/mod.rs`, `src-tauri/src/models/mod.rs`, `src/components/downloads/SegmentInspector.tsx`, `src/components/downloads/DownloadRow.tsx`)**
  - Added `connect_timeout` (15s) and `read_timeout` (30s) on the shared `reqwest::Client`, a paced `ConnectionQueue` that staggers outgoing segment requests (100 ms), enforces shared `Retry-After`/exponential cooldowns across all segments, debounces `429` concurrency step-down (once per 2s window so a burst doesn't collapse straight to `1`) and recovers concurrency on clean segment completions, plus early sibling abort on fatal errors and visible `errorMessage` rendering in `SegmentInspector` + `DownloadRow` badge tooltip.

- `[DONE]` **Download completion notification modal & clickable destination path (`src/components/modals/DownloadCompleteModal.tsx`, `src/App.tsx`, `src/components/downloads/DownloadRow.tsx`, `src-tauri/src/commands/downloads.rs`, `src-tauri/src/lib.rs`)**
  - Added `DownloadCompleteModal` triggered when a task finishes, displaying file name, size, connections, source URL, a clickable destination folder path, and **Open File** / **Open Folder** actions backed by `open_download_folder` and `open_downloaded_file` IPC commands (plus an **Open folder** item in `DownloadRow`'s context menu).

- `[DONE]` **Reset byte counters when resuming non-range downloads (`src-tauri/src/engine/mod.rs`)**
  - Added `supports_ranged_resume` and `reset_task_progress` in `run_download` so non-range transfers reset `downloaded_bytes`, `speed_bps`, `eta_seconds`, and segment progress to `0` before restarting from byte `0`, and `execute_transfer` truncates `.part` when `downloaded_bytes == 0` (with unit test).

- `[DONE]` **Verify `.part` file existence/size on resume (`src-tauri/src/engine/mod.rs`)**
  - Added `part_file_path` and `is_part_file_valid_for_resume` in `run_download` so resuming a ranged download verifies the `.part` file exists with the expected pre-allocated length; if missing or mismatched, progress resets to `0` and restarts cleanly (with async unit test).

- `[DONE]` **Sanitize inferred filenames, decode URLs, and avoid silent overwrites (`src-tauri/src/commands/downloads.rs`, `src-tauri/src/engine/mod.rs`)**
  - Added `Content-Disposition` (`filename*` / `filename`) extraction in `probe_url`, `percent_decode`, `sanitize_filename` (strips traversal segments, Windows-invalid characters `<>:"/\|?*`, trailing dots/spaces, and Windows reserved device names), and `allocate_unique_filename` + `next_available_file_path` so existing files and concurrent `.part` transfers auto-rename (`file (1).ext`) instead of overwriting or colliding (with unit tests).

- `[DONE]` **Surface settings and IPC action errors in the UI (`src/components/modals/SettingsModal.tsx`, `src/components/downloads/DownloadRow.tsx`, `src/components/downloads/DownloadTable.tsx`, `src/utils/format.ts`, `src/App.tsx`)**
  - Added `formatError` in `src/utils/format.ts`, `try/catch` + inline error banner + saving state in `SettingsModal`, and `runAction`/promise `.catch` handling with a dismissible error banner in `App.tsx` covering `listDownloads`, `getSettings`, `onDownloadProgress`, pause, resume, remove, and `DownloadRow` context-menu `openDownloadFolder`.

- `[DONE]` **Validate `update_settings` inputs and expose `deleteFile` on removal (`src-tauri/src/commands/settings.rs`, `src-tauri/src/commands/downloads.rs`, `src/components/modals/RemoveDownloadModal.tsx`, `src/components/downloads/DownloadRow.tsx`, `src/App.tsx`)**
  - Added `sanitize_settings` (with unit tests) in `settings.rs` to reject empty `default_save_dir`, clamp `default_connections` (`1..16`) and `max_concurrent_downloads` (`1..10`), normalize `0` speed limits to `None`, and return the sanitized `AppSettings`.
  - Added `remove_file_with_retry` in `downloads.rs`, a **Remove & delete file** context-menu action in `DownloadRow`, and `RemoveDownloadModal` (with a toggle to delete `.part`/downloaded files from disk) triggered from the toolbar **Remove** button.

- `[DONE]` **Prevent duplicate worker spawn on rapid `resume_download` calls (`src-tauri/src/commands/downloads.rs`)**
  - Added `try_mark_task_for_resume` under `tasks.write()` in `resume_download` so the task transitions atomically from `Paused`/`Error` to `Queued` before spawning `run_download`, ignoring duplicate rapid resume clicks (with unit test).

---

## 2. Doc & Spec Mismatches

- `[DONE]` **Implement missing keyboard shortcuts (`src/App.tsx`, `src/hooks/useWorkbenchShortcuts.ts`, `src/utils/keyboardShortcuts.ts`, `docs/UI_COMPONENT_MAP.md`)**
  - Added `resolveWorkbenchShortcut` and `isAddUrlShortcut` in `src/utils/keyboardShortcuts.ts` (with unit tests in `tests/keyboardShortcuts.test.ts`) and extracted `useWorkbenchShortcuts` in `src/hooks/useWorkbenchShortcuts.ts` wired from `src/App.tsx` for `Ctrl+N` (Add URL), `Delete` (open `RemoveDownloadModal` for selected download), `Space` (pause/resume selected download), and `Escape` (fallback modal close), guarding against open modals/menus, key repeats, editable inputs, and focused interactive controls.

- `[DONE]` **Add `globalSpeedLimitBps` control to `SettingsModal` (`src/components/modals/SettingsModal.tsx`, `src/utils/settingsForm.ts`)**
  - Added string-backed form state and validation/clamping helpers in `src/utils/settingsForm.ts` (with unit tests in `tests/settingsForm.test.ts`) so `defaultConnections` (`1..16`) and `maxConcurrentDownloads` (`1..10`) can be cleared freely and clamped cleanly on blur/submit instead of snapping back via `|| 8` / `|| 3`.
  - Added a Global Speed Limit numeric input with `KB/s` / `MB/s` unit toggle and live `Unlimited`/formatted speed preview in `SettingsModal`, normalizing blank or `0` to `null`.

- `[DONE]` **Sync `docs/PLAN.md` and `docs/ARCHITECTURE.md` with existing `src-tauri/src/` implementation (`docs/PLAN.md`, `docs/ARCHITECTURE.md`)**
  - Updated `docs/PLAN.md` Phase 3 and Phase 4 statuses to reflect implemented URL probing, single-stream fallback, multi-connection downloader with `ConnectionQueue`, `.part` pre-allocation/atomic rename, and `open_download_folder` / `open_downloaded_file` while keeping SQLite persistence, `ETag`/`If-Range` validation, and mock-server integration tests marked `[TODO]` / `[IN PROGRESS]`.
  - Updated `docs/ARCHITECTURE.md` Sections 1–5 to distinguish current `src-tauri/src/` modules from planned Phase 3–4 modules and document the exact IPC commands (`add_download(request)`, `open_download_folder`, `open_downloaded_file`, `update_settings -> AppSettings`) and single-`DownloadTask` `download://progress` event contract.

- `[DONE]` **Update package author metadata (`src-tauri/Cargo.toml`)**
  - Replaced placeholder `authors = ["you"]` with `authors = ["naiksaeel <saeelnaik51@gmail.com>"]`.

---

## 3. Performance, UX & Accessibility Improvements

- `[DONE]` **Reduce `tasks` write-lock and `File` mutex contention (`src-tauri/src/engine/mod.rs`)**
  - Replaced per-chunk `state.tasks.write().await` updates with lock-free per-segment `AtomicU64` + `AtomicBool` counters in `TransferProgress`, read by the 150 ms ticker and flushed back on transfer completion/pause/error (`sync_task_progress`).
  - Replaced per-chunk `Mutex<tokio::fs::File>` `seek` + `write_all` with a lock-free `PositionalFile` (`FileExt::seek_write` on Windows, `write_all_at` on Unix) and reusable 128 KiB per-worker write buffers flushed on capacity or 120 ms interval (with unit tests).

- `[DONE]` **Make `SegmentInspector` grid adapt to connection count (`src/components/downloads/SegmentInspector.tsx`)**
  - Updated `SegmentInspector` to compute columns from `task.segments.length` (`1..8`) instead of hardcoding `grid-cols-8`.

- `[DONE]` **Improve unknown-size (`totalBytes === null`) download display (`src/components/downloads/DownloadRow.tsx`)**
  - Updated `DownloadRow` to show `downloadedBytes` in Size, an indeterminate pulse indicator while streaming, and `100%` upon completion.

- `[DONE]` **Use CSS status tokens & add icon button accessibility labels (`src/components/downloads/DownloadRow.tsx`, `src/styles/tokens.css`, `src/components/layout/TitleToolbar.tsx`)**
  - Mapped `--color-status-done`, `--color-status-paused`, `--color-status-error`, and `--color-status-queued` in `src/styles/tokens.css` (`@theme inline`) and updated `DownloadRow.tsx` (`STATUS_BADGE_CLASSES`, `DOWNLOAD_STATUS`) to use semantic status tokens instead of hardcoded Tailwind palette colors.
  - Added `aria-label="Settings"` to the icon-only Settings button in `TitleToolbar.tsx`.

---

## 4. Phase 3 Follow-up Issues

- `[DONE]` **Prevent in-flight SQLite checkpoints from resurrecting deleted downloads (`src-tauri/src/db/sqlite.rs`, `src-tauri/src/engine/mod.rs`, `src-tauri/src/commands/downloads.rs`)**
  - Added `update_task_if_exists` / `update_task_if_exists_async` (`UPDATE downloads ... WHERE id = ?1`, skipping segment replacement when `0` rows match) and shared `replace_segments_in_tx` / `completed_at_for_task` helpers in `sqlite.rs`.
  - Kept `upsert_task_async` for initial creation in `create_and_enqueue_download` and switched `resume_download_by_id`, `run_download`, and the 150 ms ticker checkpoints to `update_task_if_exists_async` (with unit test `update_task_if_exists_does_not_resurrect_deleted_task`).

- `[DONE]` **Wait for worker shutdown before deleting `.part` files on active removal (`src-tauri/src/commands/downloads.rs`, `src-tauri/src/engine/mod.rs`, `src-tauri/src/models/mod.rs`)**
  - Replaced bare `watch::Sender<bool>` entries in `AppState::cancel_tokens` with `ActiveTaskControl { cancel_tx, done_rx }`, registered prior to spawning `run_download_with_control` and signaled via an RAII `TaskDoneGuard` after `execute_transfer` drops `PositionalFile`.
  - Raced `probe_url_cancellable` and `req.send()` against `cancel_rx`/`abort_rx`, and updated `remove_download_by_id(..., delete_file: true)` to await `wait_for_task_shutdown` (up to 5 s) before deleting `.part` and final files (with integration test).

- `[DONE]` **Align `supports_ranged_resume` with `execute_transfer` for 0-byte files (`src-tauri/src/engine/mod.rs`)**
  - Updated `supports_ranged_resume` to require `task.total_bytes.is_some_and(|total| total > 0)` and reused it in `execute_transfer`, ensuring 0-byte files download via plain `GET` without sending `Range` (with unit assertions and `empty_ranged_file_completes_without_range_416` integration test).

- `[DONE]` **Preserve requested `connections` across `apply_reprobe_reset` (`src-tauri/src/engine/mod.rs`, `src-tauri/src/models/mod.rs`, `src-tauri/src/db/sqlite.rs`, `src-tauri/src/commands/downloads.rs`, `src/types/download.ts`)**
  - Added `requested_connections: Option<usize>` on `DownloadTask` (with idempotent SQLite `ALTER TABLE` migration in `db/sqlite.rs`) populated in `create_and_enqueue_download`.
  - Updated `apply_reprobe_reset` to split segments using `task.requested_connections.unwrap_or(task.connections)` while keeping `task.connections` equal to active `segments.len()` (with unit test `apply_reprobe_reset_preserves_requested_connections_across_fallback`).

- `[DONE]` **Prevent rapid pause-then-resume from overwriting queued status with stale `Paused` snapshot (`src-tauri/src/engine/mod.rs`, `src-tauri/src/commands/downloads.rs`, `src-tauri/src/models/mod.rs`)**
  - Added per-spawn `run_id` tracking (`AppState::claim_run_id`, `is_current_run`, `clear_run_id`, `ActiveTaskControl.run_id`) and run-checked `remove_cancel_token_if_run`.
  - Updated `resume_download_by_id` to claim a new `run_id` atomically while setting `Queued`, await any still-exiting worker via `wait_for_task_shutdown` before persisting/spawning, and updated `run_download_with_control` to skip stale SQLite/UI finalization unless `is_current_run` holds and remove only its own `cancel_tokens` entry afterward (with unit test `stale_run_guard_protects_newer_run_tokens_and_state` and integration test `rapid_pause_then_resume_does_not_overwrite_with_stale_paused_status`).

- `[DONE]` **Prevent delayed `download://progress` events from resurrecting removed tasks in the React UI (`src/hooks/useDownloadsWorkbench.ts`, `src/utils/downloadFilters.ts`, `src-tauri/src/engine/mod.rs`, `src-tauri/src/commands/downloads.rs`)**
  - Passed `run_id` into `execute_transfer`, guarded pre-transfer emission, ticker updates/emissions/checkpoints, and final `sync_task_progress` with `state.is_current_run(&id, run_id)`, and moved `wait_for_task_shutdown` outside `if delete_file` in `remove_download_by_id` so removing an active task always waits for worker/ticker shutdown.
  - Added pure helpers `applyProgressUpdate` and `shouldNotifyCompleted` in `src/utils/downloadFilters.ts` (with unit tests in `tests/downloadFilters.test.ts`), tracked `removedIdsRef` in `useDownloadsWorkbench` across `removeById` (rolling back only if removal fails and this call added the mark), `addDownload`, and `onDownloadProgress`, and filtered removed IDs out of `completedQueue`. Added integration test `active_removal_without_file_delete_waits_for_worker_shutdown`.

- `[DONE]` **Do not mark already-finalized downloads as `Paused` on late pause signal (`src-tauri/src/engine/mod.rs`)**
  - Added `TransferOutcome::Cancelled`, `RunOutcome` (`Completed` / `Paused` / `Failed`), and `apply_run_outcome` so `execute_transfer` returns `TransferOutcome::Cancelled` when stopped before finalization and `TransferOutcome::Finished(final_name)` once `finalize_part_file` succeeds.
  - Removed the unconditional post-loop `*cancel_rx.borrow()` check in `run_download_with_control` so a late pause signal arriving after rename always finalizes as `DownloadStatus::Completed`, and guarded final mutation with `state.is_current_run(&id, run_id)`. Added unit tests `apply_run_outcome_maps_completed_paused_and_failed_explicitly` and `execute_transfer_returns_cancelled_when_cancel_signal_is_set`.

- `[DONE]` **Validate `Content-Range` bounds and cap ranged segment writes (`src-tauri/src/engine/mod.rs`)**
  - Added `parse_content_range_header`, `validate_segment_content_range`, and `exceeds_segment_boundary` (`ContentRangeError::Invalid` / `ContentRangeError::ResourceChanged`), passing `task.total_bytes` through `download_segment` -> `attempt_segment_transfer`.
  - Ranged `206` responses now require a valid `Content-Range` matching `expected_start`, `end <= expected_end`, and matching `total` (triggering `ResourceChanged` reprobe on total mismatch), and incoming chunks are rejected before buffering/writing if they would exceed `seg.end_byte + 1` (with unit test `content_range_parsing_and_validation_enforce_bounds` and integration test `rejects_206_with_mismatched_content_range_instead_of_corrupting`).

- `[DONE]` **Prevent `remove_download_by_id(..., delete_file: true)` racing with `finalize_part_file` from deleting the wrong file (`src-tauri/src/engine/mod.rs`, `src-tauri/src/commands/downloads.rs`, `src-tauri/src/models/mod.rs`)**
  - Guarded `finalize_part_file` with `if *cancel_rx.borrow() || !state.is_current_run(&task.id, run_id)` so removed/superseded runs return `TransferOutcome::Cancelled` without renaming `.part`.
  - Added `finalized_filename: Arc<Mutex<Option<String>>>` on `ActiveTaskControl` populated immediately after `finalize_part_file` succeeds, and added `files_to_delete_on_remove` in `commands/downloads.rs` so `remove_download_by_id(..., delete_file: true)` deletes the actual renamed file if the worker finalized during removal and only deletes `task.filename` when `task.status == DownloadStatus::Completed` (with unit test `files_to_delete_on_remove_protects_unrelated_final_files`).

- `[DONE]` **Avoid stale `RemoveDownloadModal` snapshot deleting a freshly completed file (`src/App.tsx`, `src/components/modals/RemoveDownloadModal.tsx`)**
  - Replaced `pendingRemoveTask` state in `src/App.tsx` with `pendingRemoveId` and derived the live `pendingRemoveTask` via `useMemo` from `tasks`, clearing `pendingRemoveId` on close or successful removal.
  - Updated `RemoveDownloadModal.tsx` to use `DOWNLOAD_STATUS.COMPLETED` and named booleans/labels, and replaced the `[task]`-keyed `deleteFile` effect with a `(taskId, isCompleted)`-scoped `deleteFileChoice` so progress ticks preserve the user's toggle while transitioning to `completed` immediately resets `deleteFile` to `false` and updates the label to `downloaded file`.

---

## 5. Phase 4 Follow-up Issues

- `[DONE]` **SHA-256 mismatch leaves download permanently un-retryable (`src-tauri/src/engine/checksum.rs`, `src-tauri/src/engine/mod.rs`)**
  - Added typed `ChecksumError` (`Mismatch` / `Failed`), `TransferOutcome::ChecksumMismatch`, and `RunOutcome::ChecksumFailed`. On mismatch, `execute_transfer` deletes the corrupted `.part` file and `apply_run_outcome` calls `reset_task_progress` while marking status `Error` with the mismatch message so retrying re-downloads cleanly from byte `0` (transient I/O errors preserve `.part`). Extended `apply_run_outcome_maps_completed_paused_and_failed_explicitly` and `sha256_verifier_accepts_matching_hash_and_blocks_mismatched_finalize` to cover full reset + retry.

- `[DONE]` **SHA-256 verification blocks pause/removal shutdown on large files (`src-tauri/src/engine/checksum.rs`, `src-tauri/src/engine/mod.rs`)**
  - Added `ChecksumError::Cancelled` and `compute_file_sha256_cancellable`, passing an `AtomicBool` checked on every 128 KiB read iteration. `verify_file_sha256` now accepts `cancel_rx`, signals the flag on cancellation, awaits the blocking reader so the `.part` file handle closes cleanly, and returns `TransferOutcome::Cancelled` in `execute_transfer` without deleting `.part` or finalizing.

- `[DONE]` **Clipboard URL events overwrite in-progress `AddDownloadModal` input and linger after Cancel (`src/App.tsx`, `src/components/modals/AddDownloadModal.tsx`)**
  - Passed `initialUrl={showAddModal ? null : clipboardUrl}` from `App.tsx`, gated `AddDownloadModal`'s initialization effect on the `open: false -> true` transition via `wasOpenRef` so incoming clipboard URLs never overwrite an open form, and added `resetFormFields` / `handleClose` to clear `url`, `filename`, `sha256`, and `error` on Cancel, close, or submit.

- `[DONE]` **Missing `cancel_rx` / `is_current_run` re-check after `verify_file_sha256` before `finalize_part_file` (`src-tauri/src/engine/mod.rs`)**
  - Re-checked `if *cancel_rx.borrow() || !state.is_current_run(&task.id, run_id)` immediately after `verify_file_sha256` succeeds so cancelled or removed runs return `TransferOutcome::Cancelled` without renaming `.part`.

---

## 6. Full-Repo Audit Issues

- `[DONE]` **Queued downloads show `Resume` instead of `Pause` in context menu and toolbar (`src/utils/keyboardShortcuts.ts`, `src/components/downloads/DownloadRow.tsx`, `src/App.tsx`, `tests/keyboardShortcuts.test.ts`)**
  - Added shared `PAUSABLE_STATUSES` (`DOWNLOADING`, `QUEUED`) and reused it across `resolveWorkbenchShortcut` (`Space`), `App.tsx` (`canPauseSelected`), and `DownloadRow.tsx` (`ContextMenu` shows **Pause** for `Downloading` or `Queued` and enables **Resume** only for `RESUMABLE_STATUSES`). Updated `tests/keyboardShortcuts.test.ts`.

- `[DONE]` **Validate `filename` is a single normal path component in `open_download_folder` / `open_downloaded_file` (`src-tauri/src/commands/downloads.rs`)**
  - Added `resolve_child_file_path` rejecting empty strings, path separators (`/` or `\`), `..`, and drive prefixes (requiring a single `Component::Normal(_)`) and applied it in both commands (with unit test `resolve_child_file_path_rejects_traversal_and_absolute_paths`).

---

## 7. Re-audit Major Issues

- `[TODO]` **`ConnectionQueue::remove_waiter` does not notify `changed_tx`, risking indefinite waiter stalls (`src-tauri/src/engine/host_queue.rs`)**
  - `WaiterGuard::drop` calls `remove_waiter` to remove a cancelled/aborted waiter ticket from `s.waiters` without sending on `self.changed_tx`.
  - If another task yielded its turn in `is_turn_for_waiter` and blocked on `rx.changed()` with `wait_for = None`, cancelling the preferred waiter leaves the remaining waiter stalled with no wakeup signal — permanently deadlocking when `in_flight == 0`.
  - Notify `self.changed_tx` when `remove_waiter` removes a waiter entry.

- `[TODO]` **Missing SQLite migrations for `speed_limit_bps` and `sha256_expected` plus silent startup load failure (`src-tauri/src/db/sqlite.rs`, `src-tauri/src/lib.rs`)**
  - `init_schema` calls `ensure_downloads_column` only for `requested_connections`, not for `speed_limit_bps` or `sha256_expected` (added in later Phase 4 commits). Older databases fail `load_tasks_and_recover()` with `no such column: speed_limit_bps`.
  - In `lib.rs`, `AppState::from_database(Arc::new(db)).unwrap_or_else(|_| AppState::new())` silently discards the error without logging and falls back to an empty in-memory DB, losing all persisted downloads and settings.

- `[TODO]` **`probe_url` drops redirected `final_url`, breaking per-host queue keying and SQLite `final_url` (`src-tauri/src/engine/mod.rs`, `src-tauri/src/db/sqlite.rs`, `src-tauri/src/models/mod.rs`)**
  - `probe_url` follows HTTP redirects transparently without capturing `resp.url()`.
  - As a result, `HostQueueRegistry::register_task(&task.url, ...)` keys the shared `ConnectionQueue` by the pre-redirect host rather than the actual download host/CDN, segment workers re-hit the redirector URL on every request/retry, and `downloads.final_url` in SQLite is always written as `NULL`.

- `[TODO]` **`create_and_enqueue_download` leaves a phantom `Queued` task in memory if SQLite `upsert_task_async` fails (`src-tauri/src/commands/downloads.rs`)**
  - `create_and_enqueue_download` inserts the task into `state.tasks` and calls `state.claim_run_id(&id)` before awaiting `state.db.upsert_task_async(task.clone())`.
  - If the DB write fails (e.g., disk full, read-only directory, locked DB), it returns `Err` without removing the inserted task or clearing its `run_id`, leaving an orphaned `Queued` task in memory that is neither persisted nor ever enqueued.

- `[TODO]` **Closing `AddDownloadModal` during an in-flight `addDownload` probe does not guard completion (`src/components/modals/AddDownloadModal.tsx`)**
  - Clicking **Cancel** or pressing `Escape` while `probe_url` is still in-flight (up to 15 s) closes the modal without cancelling or ignoring the pending `onSubmit` promise.
  - When it later resolves, it still adds/starts the cancelled download and calls `handleClose()`, which can close a newly reopened `AddDownloadModal` and wipe the user's input.
