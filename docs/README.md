# KinetixDM Documentation Index

Welcome to the organized planning and architecture documentation for **KinetixDM**.

## Documents

| Document | Purpose |
| :--- | :--- |
| [PLAN.md](./PLAN.md) | Master phased roadmap, feature checklist, and acceptance criteria |
| [KNOWN_ISSUES.md](./KNOWN_ISSUES.md) | Phase 1 & 2 bugs, spec mismatches, and technical improvements |
| [OPEN_ISSUES.md](./OPEN_ISSUES.md) | Follow-up non-blocking issues and polish items deferred for future work |
| [ARCHITECTURE.md](./ARCHITECTURE.md) | Rust download engine design, SQLite schema, Tauri v2 IPC contract, and performance targets |
| [UI_COMPONENT_MAP.md](./UI_COMPONENT_MAP.md) | Complete map of UI components, layout geometry, design tokens, and state flow |

## Workspace Customizations (AI Context)

- [AGENTS.md](../AGENTS.md) — Always-on project context and boundaries.
- `.agents/skills/` — On-demand runbooks for AI assistants:
  - `ui-component-map` — Component mapping and desktop UI prompt guidelines.
  - `shadcn-ui` — `shadcn/ui` CLI workflow, Tailwind v4 tokens, and `src/components/ui/` rules.
  - `tauri-ipc-and-rust-engine` — Rust backend modules, Range downloader, and IPC wiring.
  - `plan-and-docs-workflow` — How to keep plans, ADRs, and docs synchronized.
  - `windows-dev-verify` — Windows build, test, and verification commands.
