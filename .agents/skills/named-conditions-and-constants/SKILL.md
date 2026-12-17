---
name: named-conditions-and-constants
description: >-
  Use this skill whenever adding or editing conditional logic (if, switch,
  ternary, filter, or guard checks) in TypeScript, React, or Rust, to ensure
  magic strings/values are stored in shared constants and multi-part condition
  checks are extracted into descriptive boolean variables or helpers.
---

# Named Conditions & Constants Skill

Always apply this checklist whenever adding or modifying `if`, `else if`, `switch`, ternary, or filter conditions.

## 1. Never Hardcode Literals in Condition Checks

- **Extract discriminators, statuses, keys, and selectors into `const` objects:**
  - Define shared action types, status values, shortcut keys, and DOM selectors in typed `as const` objects (e.g., `WORKBENCH_SHORTCUT_ACTION.OPEN_ADD_MODAL`, `DOWNLOAD_STATUS.DOWNLOADING`, `SHORTCUT_KEY.ESCAPE`).
  - Derive TypeScript union types from the `const` object rather than duplicating string literals across types, resolvers, `switch` statements, and tests.
- **Bad:**
  ```ts
  if (action.type === "open-add-modal") { ... }
  if (status === "paused" || status === "error") { ... }
  ```
- **Good:**
  ```ts
  const isResumable = RESUMABLE_STATUSES.has(status);
  if (action.type === WORKBENCH_SHORTCUT_ACTION.OPEN_ADD_MODAL) { ... }
  if (isResumable) { ... }
  ```

## 2. Store Condition Checks in Descriptive Variables

- **Extract compound expressions into named booleans:** Any condition combining multiple checks (`&&`, `||`, `!`, comparisons, or membership tests) should be assigned to a descriptive `const` boolean variable (prefixed with `is`, `has`, `can`, or `should`) before branching.
- **Bad:**
  ```ts
  if (ctx.hasOpenModal || ctx.isMenuOpen || event.repeat || event.ctrlKey || event.shiftKey) {
    return null;
  }
  ```
- **Good:**
  ```ts
  const hasModifierKey = event.ctrlKey || event.metaKey || event.altKey || event.shiftKey;
  const isShortcutBlocked =
    ctx.hasOpenModal || ctx.isMenuOpen || Boolean(event.repeat) || hasModifierKey;
  if (isShortcutBlocked) {
    return null;
  }
  ```
- **Reuse sets/predicates for multi-value checks:** Use a `ReadonlySet` (e.g., `RESUMABLE_STATUSES.has(status)`) or predicate function instead of repeating `a === X || a === Y` inline.

## 3. Mandatory Check When Adding Conditions

Before finishing any edit that introduces or modifies conditional logic:
1. Scan every `if`, `switch`/`case`, `&&`, `||`, and ternary for inline string/number literals—replace them with named constants.
2. Scan every multi-part condition—extract it into a clearly named `const` boolean variable or predicate helper.
3. Import those same constants in unit tests so tests and implementation cannot drift.
4. Run `npm.cmd run build` (`tsc && vite build`) and `node --test tests/*.test.ts`.
