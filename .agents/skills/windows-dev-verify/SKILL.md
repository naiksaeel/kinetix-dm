---
name: windows-dev-verify
description: >-
  Use this skill when building, type-checking, testing, or running the KinetixDM
  Tauri v2 application on Windows, especially when handling PowerShell npm
  execution policy or checking Rust/MSVC prerequisites.
---

# Windows Build & Verification Skill

## 1. PowerShell Notes
- On Windows systems where PowerShell blocks `.ps1` scripts (`npm.ps1`), invoke `npm.cmd` and `npx.cmd` instead of `npm` / `npx`.

## 2. Frontend Checks (Workspace Root)
1. TypeScript check: `npx.cmd tsc --noEmit`
2. Production bundle check: `npm.cmd run build`

## 3. Rust Backend Checks (`src-tauri/`)
1. Verify Rust toolchain is installed: `rustc --version` and `cargo --version`.
2. Compile check: `cargo check`
3. Run unit & Range-server tests: `cargo test`

## 4. Full Desktop App Run
- Start dev mode: `npm.cmd run tauri dev`
- Build Windows installer: `npm.cmd run tauri build`
