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

---

## 2. Frontend UX & Polish

- `[TODO]` **Clamp out-of-range `AddDownloadModal` connections on Enter submit (`src/components/modals/AddDownloadModal.tsx`)**
  - Add `noValidate` on the `<form>` and validate `http:`/`https:` URLs in `handleSubmit` so pressing **Enter** inside `#dl-conn` with an out-of-range number clamps via `parseBoundedInteger` instead of being blocked by native browser `min`/`max` validation.

- `[TODO]` **Finish UI token/constant cleanup and fractional `MB/s` unit preservation (`src/components/modals/DownloadCompleteModal.tsx`, `src/components/downloads/SegmentInspector.tsx`, `src/utils/settingsForm.ts`)**
  - Replace hardcoded `text-emerald-400` in `DownloadCompleteModal.tsx` with `text-status-done`, and replace raw `"completed"` / `"error"` string literals in `SegmentInspector.tsx` with `DOWNLOAD_STATUS`.
  - Optionally preserve fractional `MB/s` units (e.g., `1.5 MB/s`) in `createSettingsFormValues` instead of reopening as `KB/s`.

- `[TODO]` **Hide native spinner arrows on `type="number"` input fields (`src/components/ui/input.tsx`, `src/components/modals/AddDownloadModal.tsx`, `src/components/modals/SettingsModal.tsx`)**
  - Remove the browser/WebView2 up/down spinner arrows on numeric `Input` fields (such as connections, concurrent downloads, and speed limit inputs) using CSS (`::-webkit-inner-spin-button`, `::-webkit-outer-spin-button`, and `appearance: textfield`).

---

## 3. Documentation Sync

- `[TODO]` **Document `requested_connections` column in `docs/ARCHITECTURE.md` (`docs/ARCHITECTURE.md`)**
  - Add `requested_connections` to the `downloads` table schema list in Section 4 to match `src-tauri/src/db/sqlite.rs`.
