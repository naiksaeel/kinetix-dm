# KinetixDM — Open Issues & Follow-up Improvements

Tracking non-blocking bugs, edge cases, and technical polish items deferred for future work.

Status tags: `[DONE]` | `[IN PROGRESS]` | `[TODO]`

---

## 1. Download Engine Edge Cases

- `[TODO]` **Reject premature EOF on ranged segments (`src-tauri/src/engine/mod.rs`)**
  - In `attempt_segment_transfer`, if a `206 Partial Content` stream closes cleanly (`None`) while `supports_ranges && *current_offset <= seg.end_byte`, return a retryable `SegmentAttemptError` instead of marking the segment `Completed`, preventing zero-filled holes in pre-allocated `.part` files.

- `[TODO]` **Avoid sending `Range: bytes=0-0` for 0-byte files (`src-tauri/src/engine/mod.rs`)**
  - In `execute_transfer`, compute `supports_ranges` as `task.supports_ranges && task.total_bytes.is_some_and(|t| t > 0)` so 0-byte files do not trigger `416 Range Not Satisfiable`.

---

## 2. Frontend UX & Polish

- `[TODO]` **Clamp out-of-range `AddDownloadModal` connections on Enter submit (`src/components/modals/AddDownloadModal.tsx`)**
  - Add `noValidate` on the `<form>` and validate `http:`/`https:` URLs in `handleSubmit` so pressing **Enter** inside `#dl-conn` with an out-of-range number clamps via `parseBoundedInteger` instead of being blocked by native browser `min`/`max` validation.

- `[TODO]` **Finish UI token/constant cleanup and fractional `MB/s` unit preservation (`src/components/modals/DownloadCompleteModal.tsx`, `src/components/downloads/SegmentInspector.tsx`, `src/utils/settingsForm.ts`)**
  - Replace hardcoded `text-emerald-400` in `DownloadCompleteModal.tsx` with `text-status-done`, and replace raw `"completed"` / `"error"` string literals in `SegmentInspector.tsx` with `DOWNLOAD_STATUS`.
  - Optionally preserve fractional `MB/s` units (e.g., `1.5 MB/s`) in `createSettingsFormValues` instead of reopening as `KB/s`.
