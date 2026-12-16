---
name: tauri-ipc-and-rust-engine
description: >-
  Use this skill when adding or modifying Tauri v2 commands, Rust backend
  modules, SQLite persistence, HTTP Range segment downloading, rate limiting,
  or system tray behavior in src-tauri/.
---

# Tauri v2 IPC & Rust Engine Skill

Follow this runbook when working on the Rust backend (`src-tauri/src/`) or IPC bridge.

## 1. Architecture & Contract Reference
- Read [ARCHITECTURE.md](../../../docs/ARCHITECTURE.md) before adding commands, events, or DB tables.
- Keep all heavy I/O (HTTP requests, TLS, buffer allocation, file seeking/writing, SHA-256, SQLite) strictly in Rust.

## 2. Adding a New Tauri Command
1. Define or update the Rust DTO in `src-tauri/src/models/mod.rs` with `#[derive(Serialize, Deserialize)]` and `#[serde(rename_all = "camelCase")]`.
2. Update the matching TypeScript interface in `src/types/download.ts`.
3. Implement the `#[tauri::command]` function in `src-tauri/src/commands/` and register it in `tauri::generate_handler![...]` inside `src-tauri/src/lib.rs`.
4. Add a typed wrapper method in `src/services/tauriApi.ts`.

## 3. Download Engine Safety & Performance Rules
- **Probe before splitting:** Use `HEAD` (with fallback `GET Range: bytes=0-0`) to check `Accept-Ranges: bytes`, `Content-Length`, `ETag`, and `Last-Modified`. Fall back to single-stream download when unknown size or no Range support.
- **Buffer pooling:** Reuse fixed buffers (64 KiB–256 KiB) inside segment workers; avoid per-chunk heap allocations.
- **Atomic completion:** Download into `<filename>.part` and rename only after all segments complete and checksum (if provided) matches.
- **Throttled UI events:** Aggregate progress across active tasks and emit `download://progress` on a ~150 ms ticker rather than on every socket read.

## 4. Verification
- Run `cargo check` and `cargo test` inside `src-tauri/`.
- Run `npm.cmd run build` at the workspace root to confirm frontend IPC types match.
