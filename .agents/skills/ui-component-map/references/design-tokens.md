# KinetixDM Design Tokens Reference

Use Tailwind v4 semantic utilities mapped in `src/styles/tokens.css` (`@theme inline`):

- **Semantic Surfaces (Dark Workbench Default):**
  - `bg-background` (`--background: #0d1117`) — App shell & inputs
  - `bg-card` (`--card: #131922`) — Toolbar, sidebar, inspector, status bar
  - `bg-secondary` (`--secondary: #1a222e`) — Secondary controls
  - `bg-accent` (`--accent: #1d2736`) — Hover rows & sidebar items
- **Borders & Rings:**
  - `border-border` (`--border: #242f3e`)
  - `border-input` (`--input: #334155`)
  - `ring-ring` / `bg-primary` (`--primary: #38bdf8`)
- **Text:**
  - `text-foreground` (`#e6edf3`)
  - `text-muted-foreground` (`#94a3b8`)
- **Status Tokens:**
  - `--status-done`: `#22c55e` (completed)
  - `--status-paused`: `#f59e0b` (paused / throttled)
  - `--status-error`: `#ef4444` (failed / hash mismatch)
  - `--status-queued`: `#8b5cf6` (queued)
- **Typography:**
  - UI font: `system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`
  - Metrics: `.tabular` (`font-variant-numeric: tabular-nums`) + `font-mono` for URLs/paths
