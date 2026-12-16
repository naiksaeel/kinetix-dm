---
name: ui-component-map
description: >-
  Use this skill whenever creating, updating, or styling any React UI component,
  layout, modal, table, or theme in KinetixDM so prompts produce consistent
  IDM-style desktop workbench UI aligned with the mapped workspace structure.
---

# KinetixDM UI Component Map Skill

Follow this runbook before building or modifying any frontend UI in `src/`.

## 1. Read the Canonical Component Map
- Review [UI_COMPONENT_MAP.md](../../../docs/UI_COMPONENT_MAP.md) to locate the exact target component and verify no duplicate component is created.
- Review [design-tokens.md](./references/design-tokens.md) for color variables, spacing, typography, and status badge colors.

## 2. Placement & Naming Rules
- **shadcn/ui primitives:** `src/components/ui/` (managed via `shadcn-ui` skill; use `@/components/ui/*`).
- **Helpers & types:** `src/lib/utils.ts` (`cn`), `src/utils/format.ts`, `src/types/download.ts`.
- **Tauri IPC wrappers:** `src/services/tauriApi.ts` (never call `invoke` directly inside UI components).
- **Layout chrome:** `src/components/layout/` (`AppShell`, `TitleToolbar`, `CategorySidebar`, `StatusBar`).
- **Download views:** `src/components/downloads/` (`DownloadTable`, `DownloadRow`, `SegmentInspector`).
- **Modals:** `src/components/modals/` (`AddDownloadModal`, `SettingsModal`).

## 3. Desktop Workbench UI Standards
1. **High-density layout:** Keep table rows compact (`36px–42px`), sidebar fixed width (`210px`), and modals focused without marketing-style hero whitespace.
2. **Tabular numerals:** Use `font-variant-numeric: tabular-nums` on every size, speed, ETA, and percentage cell.
3. **Non-blocking updates:** Subscribe to throttled `download://progress` events in a top-level hook/state container and avoid re-rendering unrelated rows when updating a single task.
4. **Keyboard & Windows feel:** Support `Ctrl+N` (Add URL), `Delete` (remove selected), `Space` (toggle pause/resume), and `Escape` (close modal).

## 4. Verification
Run `npm.cmd run build` (which runs `tsc && vite build`) from the project root and ensure zero TypeScript or bundle errors.
