# Changelog

All notable changes to HarDeep. Dates follow the repository timeline
(2026-09-12 → 2026-12-29). Releases v0.1.0 through v0.9.0 are milestones; the
current release is **v0.9.0**.

## v0.9.0 — 2026-12-29

Current release. The complete pure-Rust rewrite, black/teal/blue TUI, restored
website palette with full-viewport layout, provider/API fixes and packaging
work are consolidated into v0.9.0.

- **Pure Rust core:** CLI, TUI renderer, provider clients and SSE, Context Tide,
  tools, runtime, MCP and tests are implemented in Rust (`Cargo.toml`, `src/`).
  HarDeep no longer runs on Node.js and has zero npm runtime dependencies. The
  only JavaScript in the tree is the thin npm installer/launcher and the static
  website behavior script.
- **Launch & update prompt:** before main, `hardeep` opens a launch screen with
  a giant 63-column × 9-row `HAR⋆DEEP` block wordmark, route/effort/mode input
  panel and shortcut hints. Enter resumes the last opened session; typed text
  continues there. Every launch checks for a newer release and asks whether to
  update now or later (`y`/Enter vs `n`/Esc).
- **Main TUI:** session bar with title and mouse-clickable `+ New session`;
  mouse-wheel scrolling over the transcript; user questions right-aligned;
