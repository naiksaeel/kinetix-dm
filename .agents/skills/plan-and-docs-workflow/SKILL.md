---
name: plan-and-docs-workflow
description: >-
  Use this skill when planning a new feature, checking current project milestones,
  recording architectural decisions, or updating documentation in docs/ after
  completing work.
---

# Planning & Documentation Workflow Skill

Use this workflow to keep KinetixDM planning and documentation synchronized as the project evolves.

## 1. Documentation Map
- [docs/README.md](../../../docs/README.md) — Entry index.
- [docs/PLAN.md](../../../docs/PLAN.md) — Phased implementation checklist (`[DONE]`, `[IN PROGRESS]`, `[TODO]`, `[BLOCKED]`).
- [docs/ARCHITECTURE.md](../../../docs/ARCHITECTURE.md) — Backend modules, SQLite schema, IPC contract, and performance invariants.
- [docs/UI_COMPONENT_MAP.md](../../../docs/UI_COMPONENT_MAP.md) — Frontend file-to-component map and UI design rules.

## 2. Steps Before Starting a Feature
1. Read `docs/PLAN.md` to confirm which phase and checklist item is next.
2. Mark the active item `[IN PROGRESS]` in `docs/PLAN.md`.
3. Check `docs/ARCHITECTURE.md` and `docs/UI_COMPONENT_MAP.md` for existing contracts and file locations.

## 3. Steps After Finishing a Feature
1. Update `docs/PLAN.md` checklist status to `[DONE]` once verified.
2. If you added a new UI component, Tauri IPC command, or DB column, update `docs/UI_COMPONENT_MAP.md` or `docs/ARCHITECTURE.md` in the same change.
3. Keep `AGENTS.md` concise—only update it if top-level directory conventions or architecture boundaries change.
