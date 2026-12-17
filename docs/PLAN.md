# KinetixDM Master Implementation Plan

> **Goal:** Build a fast, low-memory, IDM-style Windows download manager using **Tauri v2** (React + TypeScript + Vite UI, Rust engine).

Status tags: `[DONE]` | `[IN PROGRESS]` | `[TODO]` | `[BLOCKED]`

---

## Phase 1 — Environment, Scaffolding & AI Context
- [DONE] Create `KinetixDM` workspace folder and initialize Git
- [DONE] Scaffold Tauri v2 (`react-ts`) template
- [DONE] Install Node.js frontend dependencies (`lucide-react`, `@tauri-apps/api`, Tailwind CSS v4, `shadcn/ui`)
- [DONE] Add `AGENTS.md`, organized `docs/`, and `.agents/skills/` (including `shadcn-ui`)
- [DONE] Create starter `shadcn/ui` primitives (`src/components/ui/`) and mapped feature components
- [DONE] Install Rust (`rustup`) and Microsoft C++ Build Tools (MSVC) on Windows
- [DONE] Verify `cargo build` and frontend TypeScript/Vite build compile cleanly

**Acceptance Criteria:** `npm.cmd run build` passes cleanly, `cargo check` compiles, and the desktop shell launches on Windows.

---

## Phase 2 — UI Workbench Shell & IPC Contract
- [DONE] Implement design tokens (`src/styles/tokens.css`) with dark-first IDM workbench theme
- [DONE] Build `TitleToolbar`, `CategorySidebar`, `DownloadTable`, `SegmentInspector`, and `StatusBar`
- [DONE] Build `AddDownloadModal` and `SettingsModal`
- [DONE] Define Rust IPC commands (`add_download`, `pause_download`, `resume_download`, `remove_download`, `list_downloads`, `get_settings`, `update_settings`)
- [DONE] Emit throttled `download://progress` events (150 ms tick)

**Acceptance Criteria:** Full desktop UI responds to add/pause/resume/filter actions via typed Tauri IPC commands.

---

## Phase 3 — Core Segmented Download Engine (MVP)
- [DONE] Probe target URL (`HEAD` with fallback `GET Range: bytes=0-0`) for `Content-Length`, `Accept-Ranges`, `Content-Range`, and `Content-Disposition` filename detection (`src-tauri/src/engine/mod.rs`)
- [DONE] Implement single-stream fallback when servers do not support `Range` or `total_bytes` is unknown
- [DONE] Implement multi-connection segmented downloader (`tokio` + `reqwest`) with configurable connections (default `8`) plus `ConnectionQueue` request pacing and `429` cooldown/recovery
- [DONE] Pre-allocate `.part` file, write segment chunks at exact byte offsets, validate `.part` integrity on resume, and atomically finalize to unique filenames
- [TODO] Persist download and segment byte progress in SQLite (`rusqlite`, WAL mode)
- [IN PROGRESS] Support pause, resume across app restarts (with `If-Range` / `ETag` / `Last-Modified` verification), and clean cancel *(in-session pause/resume/cancel implemented; SQLite persistence and `ETag`/`If-Range` header validation pending)*
- [TODO] Add automated Rust integration tests against a local mock HTTP Range server

**Acceptance Criteria:** Multi-connection downloads saturate local/test bandwidth, pause/resume cleanly without corrupting bytes (verified by SHA-256), and survive app restart.

---

## Phase 4 — Queue, Speed Limiter & Desktop Integration
- [TODO] Concurrent download queue manager (configurable max active downloads)
- [TODO] Token-bucket rate limiter (global bandwidth cap + per-download cap)
- [TODO] Dynamic segment work-stealing (split remaining bytes of slow segments when fast ones finish)
- [TODO] Windows system tray icon (`Hide/Show`, `Pause All`, `Resume All`, `Exit`) with low-RAM background mode
- [IN PROGRESS] Optional clipboard URL watcher + "Open file" / "Open containing folder" + SHA-256 checksum verifier *(`open_download_folder` and `open_downloaded_file` implemented; clipboard watcher and SHA-256 verifier pending)*

**Acceptance Criteria:** Background tray mode idles cleanly; speed limit holds within ±5%; queue promotes pending downloads automatically.

---

## Phase 5 — Browser Integration (Chrome / Edge)
- [TODO] Build Chromium Manifest V3 extension to intercept/send download URLs, headers, and cookies
- [TODO] Build lightweight Rust Native Messaging host binary (`KinetixDM-host.exe`)
- [TODO] Register Native Messaging manifest in Windows Registry (`HKCU\Software\Google\Chrome\NativeMessagingHosts` & Edge)
- [TODO] Support batch/multi-link grabber dialog from browser selection

**Acceptance Criteria:** Clicking a downloadable file in Chrome/Edge can hand off directly to KinetixDM with referrer/auth cookies intact.
