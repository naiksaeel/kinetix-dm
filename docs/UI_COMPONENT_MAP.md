# KinetixDM UI Component Map

This document maps every frontend module, visual zone, and interaction pattern so UI prompts produce consistent, high-density desktop components.

## 1. Desktop Workbench Layout

```text
+-----------------------------------------------------------------------------+
| TitleToolbar: [ + Add URL ] [ ▶ Resume ] [ ⏸ Pause ] [ ⏹ Stop ] [ 🗑 Del ]  |
|               [ Search... ]                          [ ⚙ Settings ] [ Theme ]|
+------------------+----------------------------------------------------------+
| CategorySidebar  | DownloadTable (Virtualizable / Compact Rows)             |
| - All Downloads  | File Name | Size | Progress | Speed | ETA | Status       |
| - Active         |----------------------------------------------------------|
| - Queued         | ubuntu-24.04.iso   4.7 GB [████░░] 42%  48.2 MB/s  58s   |
| - Completed      | sdk-tools.zip      310 MB [██████] 100% --         Done  |
|                  |                                                          |
| Categories       |----------------------------------------------------------|
| - Video          | SegmentInspector (Collapsible Bottom Drawer)             |
| - Programs       | Selected: ubuntu-24.04.iso (8 Connections)               |
| - Documents      | [Seg 1: ████░] [Seg 2: ███░░] [Seg 3: █████] [Seg 4:...] |
| - Compressed     | URL, Save Path, ETag, Speed Graph / Connection Log       |
| - Music          |                                                          |
+------------------+----------------------------------------------------------+
| StatusBar: Active: 1 | Queued: 2 | Total Speed: 48.2 MB/s | Limit: Unlim.   |
+-----------------------------------------------------------------------------+
```

## 2. File-to-Component Map (`src/`)

### Base Primitives (`src/components/ui/` — `shadcn/ui`)
- `button.tsx`, `input.tsx`, `label.tsx`, `badge.tsx`, `dialog.tsx`, `progress.tsx`, `table.tsx`, `tooltip.tsx`, `switch.tsx`, `separator.tsx`, `context-menu.tsx`

### Workspace & Feature Modules
| Path | Component / Module | Responsibility |
| :--- | :--- | :--- |
| [src/styles/tokens.css](../src/styles/tokens.css) | Tailwind v4 + Tokens | `@theme inline` + dark workbench CSS variables |
| [src/lib/utils.ts](../src/lib/utils.ts) | Class Utility | `cn()` Tailwind class merger |
| [src/types/download.ts](../src/types/download.ts) | Domain Types | `DownloadTask`, `DownloadStatus`, `SegmentProgress`, `AppSettings` |
| [src/utils/format.ts](../src/utils/format.ts) | Formatting Helpers | `formatBytes`, `formatSpeed`, `formatEta`, `formatError` |
| [src/utils/downloadFilters.ts](../src/utils/downloadFilters.ts) | Task Helpers | `upsertTask`, `computeFilterCounts`, `filterTasks`, `computeTotalSpeedBps` |
| [src/utils/keyboardShortcuts.ts](../src/utils/keyboardShortcuts.ts) | Shortcut Helpers | `resolveWorkbenchShortcut`, `isAddUrlShortcut` for global workbench keys |
| [src/utils/settingsForm.ts](../src/utils/settingsForm.ts) | Settings Helpers | `createSettingsFormValues`, `parseSettingsForm`, `parseSpeedLimitBps` |
| [src/utils/batchLinks.ts](../src/utils/batchLinks.ts) | Batch Grabber Helpers | `normalizeBatchLinks`, `filterBatchLinks`, `buildBatchDownloadRequests` |
| [src/hooks/useDownloadsWorkbench.ts](../src/hooks/useDownloadsWorkbench.ts) | Workbench Hook | Tauri IPC state, progress subscription, completion queue, and action handlers |
| [src/hooks/useWorkbenchShortcuts.ts](../src/hooks/useWorkbenchShortcuts.ts) | Shortcut Hook | Global `window` keydown listener & modal/selection shortcut dispatch |
| [src/services/tauriApi.ts](../src/services/tauriApi.ts) | IPC Client | Typed wrappers around `@tauri-apps/api/core` |
| [src/components/layout/AppShell.tsx](../src/components/layout/AppShell.tsx) | `AppShell` | Grid shell binding toolbar, sidebar, main pane, drawer, status bar |
| [src/components/layout/ErrorBanner.tsx](../src/components/layout/ErrorBanner.tsx) | `ErrorBanner` | Dismissible inline alert banner for IPC/action errors |
| [src/components/layout/TitleToolbar.tsx](../src/components/layout/TitleToolbar.tsx) | `TitleToolbar` | Primary IDM action bar (`Button`, `Input`, `Tooltip`), settings trigger |
| [src/components/layout/CategorySidebar.tsx](../src/components/layout/CategorySidebar.tsx) | `CategorySidebar` | Status + file-type filters with live item counts |
| [src/components/layout/StatusBar.tsx](../src/components/layout/StatusBar.tsx) | `StatusBar` | Aggregate active count, total speed, global limit indicator |
| [src/components/downloads/DownloadTable.tsx](../src/components/downloads/DownloadTable.tsx) | `DownloadTable` | Compact `shadcn/ui` `Table` download list & empty state |
| [src/components/downloads/DownloadRow.tsx](../src/components/downloads/DownloadRow.tsx) | `DownloadRow` | Row `Progress`, `Badge`, `ContextMenu`, speed, ETA |
| [src/components/downloads/SegmentInspector.tsx](../src/components/downloads/SegmentInspector.tsx) | `SegmentInspector` | Multi-segment `Progress` grid & selected download metadata |
| [src/components/modals/AddDownloadModal.tsx](../src/components/modals/AddDownloadModal.tsx) | `AddDownloadModal` | `Dialog` form for URL, save path, filename, connection count |
| [src/components/modals/BatchGrabberModal.tsx](../src/components/modals/BatchGrabberModal.tsx) | `BatchGrabberModal` | `Dialog` for selecting, filtering, and queueing multi-link browser grabs |
| [src/components/modals/BrowserIntegrationSection.tsx](../src/components/modals/BrowserIntegrationSection.tsx) | `BrowserIntegrationSection` | Chrome/Edge Native Messaging host status & `HKCU` registration controls |
| [src/components/modals/DownloadCompleteModal.tsx](../src/components/modals/DownloadCompleteModal.tsx) | `DownloadCompleteModal` | `Dialog` summary when a download completes with clickable destination folder |
| [src/components/modals/RemoveDownloadModal.tsx](../src/components/modals/RemoveDownloadModal.tsx) | `RemoveDownloadModal` | `Dialog` confirmation to remove a download and optionally delete its disk/part file |
| [src/components/modals/SettingsModal.tsx](../src/components/modals/SettingsModal.tsx) | `SettingsModal` | `Dialog` + `Switch` controls for concurrency, connections, tray/clipboard |

## 3. UI Design Rules (For Prompts)

- **Aesthetic:** Clean, sharp, high-density Windows desktop utility (inspired by modern dark IDM / Linear / VS Code)—never oversized SaaS cards or giant padding.
- **Numbers:** Always apply `font-variant-numeric: tabular-nums` to sizes, speeds, percentages, and ETAs so rows never jitter while updating.
- **Row Height:** Compact (`36px–42px`) so users can scan 15+ downloads at once.
- **Colors:** Dark slate surface (`#0f141b`, `#161d26`, `#1d2633`), subtle 1px borders (`#263242`), crisp blue/cyan progress accent (`#38bdf8`), emerald completed (`#22c55e`), amber paused (`#f59e0b`), rose error (`#ef4444`).
- **Accessibility & Shortcuts:** `Ctrl+N` Add URL, `Delete` remove selected, `Space` pause/resume selected, `Escape` close modal.
