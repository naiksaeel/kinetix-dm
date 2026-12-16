---
name: shadcn-ui
description: >-
  Use this skill whenever adding, customizing, or composing shadcn/ui primitives
  in src/components/ui/ or styling components with Tailwind CSS v4 in KinetixDM.
---

# KinetixDM shadcn/ui Skill

KinetixDM uses **shadcn/ui** (`new-york` style, `lucide-react` icons, Tailwind CSS v4) with all base UI primitives stored inside [src/components/ui/](../../../src/components/ui/).

## 1. Key Configuration Files
- [components.json](../../../components.json) — shadcn CLI config (`@/components/ui`, `@/lib/utils`, `src/styles/tokens.css`).
- [src/lib/utils.ts](../../../src/lib/utils.ts) — `cn(...)` class-merge helper.
- [src/styles/tokens.css](../../../src/styles/tokens.css) — Tailwind v4 `@theme inline` + dark workbench semantic CSS variables (`--background`, `--card`, `--primary`, `--border`, etc.).

## 2. Adding New shadcn/ui Components
1. Run from the project root on Windows:
   ```powershell
   npx.cmd --yes shadcn@latest add <component-name> --yes
   ```
2. **Important import check:** After adding new components, inspect `src/components/ui/*.tsx` and verify `cn` is imported from `@/lib/utils` (if the CLI emitted `from "cn"`, replace it with `from "@/lib/utils"`).
3. Keep `src/components/ui/` strictly for reusable shadcn primitives—put feature/domain components in `src/components/layout/`, `src/components/downloads/`, or `src/components/modals/`.

## 3. Desktop Workbench Usage Rules
- Always wrap the root app with `<TooltipProvider>` (already set in `src/App.tsx`).
- Prefer `size="sm"` / `size="xs"` on `Button`, `h-8 text-xs` on `Input`, and compact row heights (`h-9`) in `TableRow` to preserve high-density IDM usability.
- Never replace `tabular` (`font-variant-numeric: tabular-nums`) on sizes, percentages, speeds, or ETAs.

## 4. Verification
Run `npx.cmd tsc --noEmit` and `npm.cmd run build` after adding or modifying any UI primitive.
