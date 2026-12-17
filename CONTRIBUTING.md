# Contributing & Pull Request Policy

Thanks for contributing to **KinetixDM**! Follow these guidelines so changes stay clean, testable, and aligned with the project architecture.

## 1. Branch Policy
- **`main` is protected:** Do not commit directly to `main`. All changes go through Pull Requests.
- **Branch naming:**
  - `feat/<short-name>` — new features (e.g., `feat/sqlite-persistence`)
  - `fix/<short-name>` — bug fixes (e.g., `fix/phase1-2-bugs`)
  - `docs/<short-name>` — documentation updates
  - `chore/<short-name>` — tooling, dependencies, or CI config

## 2. Pull Request Requirements
1. **Focused scope:** Keep each PR scoped to one feature, bug fix, or cleanup.
2. **Complete the PR template:** Fill out [`.github/pull_request_template.md`](./.github/pull_request_template.md).
3. **Code quality & architecture:**
   - Keep heavy I/O, HTTP `Range` transfers, and disk writes in Rust (`src-tauri/src/`), never in React.
   - Follow [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) and [docs/UI_COMPONENT_MAP.md](./docs/UI_COMPONENT_MAP.md).
4. **Verification required before merge:**
   - Frontend: `npx.cmd tsc --noEmit` and `npm.cmd run build`
   - Rust backend (`src-tauri/`): `cargo check` and `cargo test`
5. **Keep docs synchronized:** Update [docs/PLAN.md](./docs/PLAN.md), [docs/KNOWN_ISSUES.md](./docs/KNOWN_ISSUES.md), or architecture/UI docs when adding commands, components, or completing tracked items.
6. **Keep local artifacts out of Git:** Never commit test downloads (`src-tauri/Downloads/`), `.part` files, or secrets.

## 3. Commit Message Convention
Use Conventional Commits:
- `feat(engine): ...` / `feat(ui): ...`
- `fix(commands): ...` / `fix(ui): ...`
- `docs: ...` / `chore(vscode): ...`
