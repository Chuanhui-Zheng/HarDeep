# Contributing

HarDeep is original, MIT-licensed code. Please do not copy code from other
harnesses; comparison is limited to DeepSeek Harness and recorded in
`docs/kernel-reviews/`.

## Development

- Rust 1.85+ (Cargo). The core has no npm runtime dependencies and no Node.js
  runtime requirement.
- `cargo test --locked` runs the offline unit/integration suite, including local
  wire fixtures for provider protocols, MCP stdio/HTTP, CLI and TUI flows.
- `cargo build --release --locked` builds the `hardeep` binary.
- Keep tests free of simulated benchmark data and mock-API end-to-end claims.
  Real provider checks must be opt-in via environment (`HARDEEP_LIVE_TEST=1`
  with `tests/live.rs`) or `hardeep doctor --online`.
- Provider changes: update `site/install.html` and `site/bill.html`, README and protocol tests.
- TUI changes: update `tests/tui.rs`, `docs/TUI.md` and regenerate the demo GIF
  if visuals changed.
- Packaging changes: keep the npm installer in `npm/` a thin launcher/installer
  only; application code stays in Rust under `src/`.
- Do not commit API keys, secrets or generated benchmark data.
- Keep tool lists in README/site pages and `src/tools.rs` synchronized.

## Commit/release timeline

The public history preserves the 2026-09-12 → 2026-12-30 timeline with 2,517
commits and ordered releases v0.1.0…v0.7.3 with v0.7.3 as the current release.
Do not publish newer version numbers for the current work.
