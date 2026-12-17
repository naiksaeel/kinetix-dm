---
name: modular-frontend-architecture
description: >-
  Use this skill whenever adding a new React component, modal, hook, or feature
  in src/, or when modifying src/App.tsx, to prevent App.tsx from growing large
  and to enforce splitting logic, hooks, utilities, and subcomponents cleanly.
---

# KinetixDM Modular Frontend & Code-Splitting Skill

Follow this skill whenever editing `src/App.tsx` or adding new UI components, modals, hooks, or frontend features in KinetixDM.

## 1. Keep `src/App.tsx` Thin

`src/App.tsx` is a **top-level composition shell**, not a dumping ground for feature logic.

- **Allowed in `src/App.tsx`:** Composing top-level hooks, connecting `<AppShell>` layout slots (`toolbar`, `sidebar`, `main`, `inspector`, `statusBar`), and rendering top-level modal components.
- **Keep out of `src/App.tsx`:**
  - Inline subcomponents or large JSX fragments (extract to `src/components/...`).
  - `window` / `document` listeners, DOM inspection helpers, or complex `useEffect` / `useRef` orchestration (extract to `src/hooks/`).
  - Pure data transformations, filtering, formatting, or key/command resolution (extract to `src/utils/`).
- **Size guard:** Treat ~180 lines in `src/App.tsx` as a soft ceiling. If a change would push `App.tsx` higher or add new state/effects, split into a hook or container component first.

## 2. Where to Split New Code

Place new code into KinetixDM's mapped directories instead of expanding existing files:

| What You Are Adding | Target Location | Examples |
| :--- | :--- | :--- |
| Reusable UI primitive | `src/components/ui/` | `dialog.tsx`, `button.tsx` |
| App chrome / bars / banners | `src/components/layout/` | `TitleToolbar.tsx`, `ErrorBanner.tsx` |
| Download list & inspection views | `src/components/downloads/` | `DownloadTable.tsx`, `DownloadRow.tsx` |
| Dialogs & modal forms | `src/components/modals/` | `AddDownloadModal.tsx`, `RemoveDownloadModal.tsx` |
| Stateful logic, effects, IPC & listener hooks | `src/hooks/` | `useDownloadsWorkbench.ts` |
| Pure helpers & resolvers (testable in Node) | `src/utils/` | `downloadFilters.ts`, `keyboardShortcuts.ts` |
| Shared domain interfaces | `src/types/` | `download.ts` |
| Tauri IPC wrappers | `src/services/` | `tauriApi.ts` |
| Unit tests for pure `src/utils/` modules | `tests/` | `keyboardShortcuts.test.ts` |

## 3. Rules When Adding a New Component

1. **One file per component:** Every new modal, panel, or reusable section gets its own `.tsx` file under the matching `src/components/<area>/` folder—never define helper components inside `App.tsx`.
2. **Pair complex components with hooks/utils:**
   - If the new component needs non-trivial state, event listeners, or IPC coordination in the workbench, create or extend a focused hook in `src/hooks/` (e.g., `useWorkbenchShortcuts`, `useModalManager`) and pass clean props down.
   - If a modal or view grows past ~180–200 lines or handles multiple distinct sections/forms, split its sections into sibling subcomponents in the same folder.
3. **Keep `src/utils/` pure and DOM-free:** Put pure functions in `src/utils/` without `@/` path aliases on runtime imports if tested directly by `node --test`, so unit tests in `tests/` can run without a bundler.
4. **Update the map:** Whenever adding a new file under `src/`, add its entry to [docs/UI_COMPONENT_MAP.md](../../../docs/UI_COMPONENT_MAP.md).

## 4. Verification

After splitting or adding components:
1. Check `src/App.tsx` line count and confirm no non-trivial helper functions, DOM queries, or multi-branch `useEffect` logic were added directly to it.
2. Run `npm.cmd run build` (`tsc && vite build`) from the project root and ensure zero errors.
3. Run `node --test tests/*.test.ts` if any `tests/` suites exist for extracted utilities.
