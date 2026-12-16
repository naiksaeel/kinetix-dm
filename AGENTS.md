# KinetixDM — Project Context & Agent Guidelines

**KinetixDM** is a high-performance Windows desktop download manager (similar to IDM) built with **Tauri v2**, **React + TypeScript + Vite** (frontend), and **Rust** (backend download engine, queue scheduler, SQLite persistence, and system tray).

> **Why this file exists:** Any AI assistant working in this repository reads this file automatically so you do not have to re-explain the project, architecture, or component locations.

## Core Architecture Rules

1. **Performance-First Split (Rust vs. React)**
   - **Rust (`src-tauri/src/`)** owns ALL heavy work: HTTP/HTTPS connections, TLS, segmented `Range` transfers, buffer pooling, disk random-access writes, bandwidth rate limiting, SHA-256 hashing, SQLite persistence, and system tray lifecycle.
   - **React (`src/`)** is a thin, responsive desktop UI layer. Never stream file bytes through JS or perform file I/O in the frontend.
   - **IPC Throttling:** Emit progress updates from Rust to React on a bounded tick (e.g., every 100–200 ms) rather than per-chunk.
   - **Low Tray Footprint:** When minimized to the Windows system tray, destroy/hide the WebView2 window appropriately so background idle RAM stays minimal.

2. **UI & Component Map (`shadcn/ui` + Tailwind CSS v4)**
   - Always consult [UI_COMPONENT_MAP.md](./docs/UI_COMPONENT_MAP.md) and activate the `ui-component-map` and `shadcn-ui` skills before creating or editing UI components.
   - This is a **desktop utility workbench** (compact, high-density, `tabular-nums`, keyboard-friendly, dark-first)—not a marketing webpage or SaaS dashboard.
   - Frontend source structure:
     - `src/components/ui/` — Reusable `shadcn/ui` primitives (`button`, `input`, `label`, `badge`, `dialog`, `progress`, `table`, `tooltip`, `switch`, `separator`, `context-menu`).
     - `src/components/layout/` — `AppShell`, `TitleToolbar`, `CategorySidebar`, `StatusBar`.
     - `src/components/downloads/` — `DownloadTable`, `DownloadRow`, `SegmentInspector`.
     - `src/components/modals/` — `AddDownloadModal`, `SettingsModal`.
     - `src/lib/` — Utilities (`utils.ts` with `cn`).
     - `src/types/` — Shared TypeScript interfaces matching Rust `serde` payloads (`download.ts`).
     - `src/utils/` — Pure formatting helpers (`format.ts`).
     - `src/services/` — Typed Tauri `invoke` and `listen` wrappers (`tauriApi.ts`).
     - `src/styles/` — Tailwind v4 theme & semantic tokens (`tokens.css`).

3. **Planning & Documentation**
   - All planning and design docs live in [docs/README.md](./docs/README.md):
     - Roadmap & milestones: [docs/PLAN.md](./docs/PLAN.md)
     - System architecture & IPC contract: [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)
     - UI component & token map: [docs/UI_COMPONENT_MAP.md](./docs/UI_COMPONENT_MAP.md)
   - Keep `docs/PLAN.md` updated as tasks move from `TODO` -> `IN PROGRESS` -> `DONE`.

4. **Windows Development Notes**
   - If PowerShell blocks `.ps1` scripts (`npm`), use `npm.cmd` / `npx.cmd` or set `CurrentUser` execution policy to `RemoteSigned`.
   - Always verify frontend changes with `npm.cmd run build` (`tsc && vite build`), and Rust changes with `cargo check` / `cargo test` in `src-tauri/`.
