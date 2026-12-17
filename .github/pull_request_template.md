## Summary
<!-- Briefly describe what this PR changes and why. -->

## Type of Change
- [ ] Bug fix (`fix/...`)
- [ ] New feature (`feat/...`)
- [ ] Documentation / config (`docs/...`, `chore/...`)
- [ ] Refactor / performance improvement

## Related Docs / Issues
<!-- Reference items in docs/PLAN.md, docs/KNOWN_ISSUES.md, or GitHub Issues (e.g. Fixes #12). -->

## Verification
Run all applicable checks on Windows before marking ready for review:
- [ ] `npx.cmd tsc --noEmit` passes
- [ ] `npm.cmd run build` passes
- [ ] `cargo check` (`src-tauri/`) passes
- [ ] `cargo test` (`src-tauri/`) passes
- [ ] Manually tested in `npm.cmd run tauri dev` (if UI or download engine changed)

## Checklist
- [ ] Branch created from up-to-date `main` (`feat/...`, `fix/...`, `docs/...`, `chore/...`)
- [ ] No large binaries, `.part` files, or test downloads (`src-tauri/Downloads/`) committed
- [ ] Updated `docs/PLAN.md` / `docs/KNOWN_ISSUES.md` / `docs/ARCHITECTURE.md` / `docs/UI_COMPONENT_MAP.md` if applicable
