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
- [DONE] Probe target URL (`HEAD` with fallback `GET Range: bytes=0-0`) for `Content-Length`, `Accept-Ranges`, `Content-Range`, `ETag`, `Last-Modified`, and `Content-Disposition` filename detection (`src-tauri/src/engine/mod.rs`)
- [DONE] Implement single-stream fallback when servers do not support `Range` or `total_bytes` is unknown
- [DONE] Implement multi-connection segmented downloader (`tokio` + `reqwest`) with configurable connections (default `8`) plus `ConnectionQueue` request pacing and `429` cooldown/recovery
- [DONE] Pre-allocate `.part` file, write segment chunks at exact byte offsets, validate `.part` integrity on resume, and atomically finalize to unique filenames
- [DONE] Persist download and segment byte progress in SQLite (`rusqlite`, WAL mode)
- [DONE] Support pause, resume across app restarts (with `If-Range` / `ETag` / `Last-Modified` verification), and clean cancel
- [DONE] Add automated Rust integration tests against a local mock HTTP Range server

**Acceptance Criteria:** Multi-connection downloads saturate local/test bandwidth, pause/resume cleanly without corrupting bytes (verified by SHA-256), and survive app restart.

---

## Phase 4 — Queue, Speed Limiter & Desktop Integration
- [DONE] Concurrent download queue manager (configurable max active downloads)
- [DONE] Token-bucket rate limiter (global bandwidth cap + per-download cap)
- [DONE] Dynamic segment work-stealing (split remaining bytes of slow segments when fast ones finish)
- [DONE] Windows system tray icon (`Hide/Show`, `Pause All`, `Resume All`, `Exit`) with low-RAM background mode
- [DONE] Optional clipboard URL watcher + "Open file" / "Open containing folder" + SHA-256 checksum verifier

**Acceptance Criteria:** Background tray mode idles cleanly; speed limit holds within ±5%; queue promotes pending downloads automatically.

---

## Phase 5 — Browser Integration (Chrome / Edge)
- [DONE] Resolve Section 7 major re-audit bugs in `docs/KNOWN_ISSUES.md` (`ConnectionQueue::remove_waiter` wakeup, SQLite migrations for `speed_limit_bps`/`sha256_expected` + startup error logging, redirected `final_url` persistence/host-queue keying, `upsert_task_async` rollback, `AddDownloadModal` in-flight close guard)
- [DONE] Build Chromium Manifest V3 extension to intercept/send download URLs, headers, and cookies
- [DONE] Build lightweight Rust Native Messaging host binary (`KinetixDM-host.exe`)
- [DONE] Register Native Messaging manifest in Windows Registry (`HKCU\Software\Google\Chrome\NativeMessagingHosts` & Edge)
- [DONE] Support batch/multi-link grabber dialog from browser selection
- [DONE] Configure a restrictive WebView2 CSP in `src-tauri/tauri.conf.json` before release

**Acceptance Criteria:** Clicking a downloadable file in Chrome/Edge can hand off directly to KinetixDM with referrer/auth cookies intact.

---

## Phase 6 — Appearance, Customization & UX Polish
- [TODO] **UI/UX Mockups & Approval Gate:** Create standalone preview/design UI files first (dark & light themes, `regular` vs. `liquid-glass` surface modes, modernized toolbar/sidebar/table/inspector/modal styling, and sample font presets) for user review and approval before modifying production components in `src/`
- [TODO] Extend `AppSettings` and `src/styles/tokens.css` with configurable theme (`dark` / `light` / `system`), surface style (`regular` / `liquid-glass`), accent color, and row selection highlight tokens (with high-contrast fallbacks and subtle translucency/blur/border depth for Liquid Glass)
- [TODO] Add font family selector (e.g., `System UI`, `Segoe UI`, `Inter`, `JetBrains Mono` / monospace option), font size / UI scale controls, and table row density (`compact` / `comfortable`) controls in `SettingsModal` (live preview while adjusting)
- [TODO] Apply a modernized, cohesive desktop utility refresh across `AppShell`, `TitleToolbar`, `CategorySidebar`, `DownloadTable`, `SegmentInspector`, `StatusBar`, and all modals (including `BatchGrabberModal` and `BrowserIntegrationSection`) honoring both `regular` and `liquid-glass` styles
- [TODO] Persist and apply theme, surface style, accent color, font family, font size, and density immediately on startup without flashing defaults (including following OS `prefers-color-scheme` changes live when set to `system`)
- [TODO] Add `Pause All` / `Resume All` toolbar actions and SHA-256 `Verifying` status indicator in `DownloadRow`
- [TODO] Resolve remaining non-blocking UI polish items from `docs/OPEN_ISSUES.md` (semantic status tokens in `DownloadCompleteModal` / `SegmentInspector`, hide native number spinners, `formatError` reuse, `select-text` on copyable fields, `SettingsModal` reset guard, `formatEta` rounding, `clipboardUrl` deferral, optional per-download `speedLimitBps` control)

**Acceptance Criteria:** Standalone UI/UX mockup files are reviewed and approved before production edits; all appearance controls (`dark`/`light`/`system`, `regular`/`liquid-glass`, accent color, font family, font size, density) update the workbench live, persist across restarts without default flash, maintain legible contrast across dark/light and Liquid Glass surfaces, and cover all dialogs including the Phase 5 batch link grabber.
