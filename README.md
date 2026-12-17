# KinetixDM

High-performance Windows desktop download manager built with **Tauri v2**, **Rust**, and **React + TypeScript**.

## Overview

KinetixDM pairs a compact, dark-first desktop workbench UI with a native Rust download engine. All HTTP requests and disk I/O stay inside the Rust backend, while compact progress snapshots stream to the React WebView over Tauri v2 IPC.

## Features

### Implemented
- **Multi-Segment HTTP Range Engine:** Probes servers (`HEAD` with `GET Range: bytes=0-0` fallback), splits supported downloads across configurable connections (1–16 segments, single-stream fallback when `Range` is unsupported), and writes segments via Tokio + Reqwest.
- **Desktop Workbench UI:**
  - Category & status filtering (`CategorySidebar`) and search (`TitleToolbar`)
  - Download queue table (`DownloadTable`) with pause, resume, and remove actions
  - Live per-segment byte progress view (`SegmentInspector`) driven by `download://progress` events
  - Add download (`Ctrl+N`) and settings dialogs (`AddDownloadModal`, `SettingsModal`)
- **Typed Tauri v2 IPC:** Rust commands for `list_downloads`, `add_download`, `pause_download`, `resume_download`, `remove_download`, `get_settings`, and `update_settings`.

### Planned Roadmap
- SQLite (WAL) persistence and `If-Range` / `ETag` resume validation across restarts
- Concurrent download queue scheduler, token-bucket bandwidth limiter, and dynamic segment work-stealing
- Windows system tray background mode, clipboard URL monitor, and SHA-256 verification
- Chromium (Chrome / Edge) Manifest V3 extension + Native Messaging host

See [docs/PLAN.md](./docs/PLAN.md) for the full phased roadmap.

## Tech Stack

- **Backend:** Rust (Edition 2024), Tauri v2, Tokio, Reqwest, Serde
- **Frontend:** React 19, TypeScript, Vite, Tailwind CSS v4, Radix UI / `shadcn/ui`, Lucide Icons

## Project Structure

```text
KinetixDM/
├── src/                  # React + TypeScript desktop UI
│   ├── components/       # Layout, download table, modals, and shadcn/ui primitives
│   ├── services/         # Typed Tauri IPC wrappers (tauriApi.ts)
│   ├── styles/           # Tailwind v4 design tokens (tokens.css)
│   ├── types/            # Shared TypeScript interfaces
│   └── utils/            # Formatting helpers
├── src-tauri/            # Rust backend & Tauri configuration
│   └── src/
│       ├── commands/     # IPC command handlers (downloads, settings)
│       ├── engine/       # HTTP Range probing & segmented downloader
│       └── models/       # Shared state, task, and settings models
└── docs/                 # Roadmap, system architecture, and UI component map
```

## Getting Started (Windows)

### Prerequisites
- [Node.js](https://nodejs.org/) (with `npm`)
- [Rust toolchain](https://rustup.rs/) (`rustc`, `cargo`)
- Microsoft C++ Build Tools (MSVC) and Edge WebView2 (included on Windows 10/11)

### Recommended VS Code Extensions
VS Code will prompt you to install these automatically via [`.vscode/extensions.json`](./.vscode/extensions.json):
- **Tauri** (`tauri-apps.tauri-vscode`)
- **rust-analyzer** (`rust-lang.rust-analyzer`)
- **Even Better TOML** (`tamasfe.even-better-toml`)
- **CodeLLDB** (`vadimcn.vscode-lldb`)
- **Tailwind CSS IntelliSense** (`bradlc.vscode-tailwindcss`)

### Run & Build

> **PowerShell tip:** If `.ps1` script execution is restricted, use `npm.cmd` and `npx.cmd`.

```powershell
# Install frontend dependencies
npm.cmd install

# Run the desktop app in development mode
npm.cmd run tauri dev

# Build production installer
npm.cmd run tauri build
```

### Verification Checks

```powershell
# Frontend type-check and bundle
npx.cmd tsc --noEmit
npm.cmd run build

# Rust backend check and tests (from src-tauri/)
cd src-tauri
cargo check
cargo test
```

## Documentation

- [Documentation Index](./docs/README.md)
- [Master Implementation Plan](./docs/PLAN.md)
- [System Architecture](./docs/ARCHITECTURE.md)
- [UI Component Map](./docs/UI_COMPONENT_MAP.md)
- [Agent & Project Guidelines](./AGENTS.md)
