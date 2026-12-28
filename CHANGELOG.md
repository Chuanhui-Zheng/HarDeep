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
  AI replies left-aligned; a visible dark stats box at the end of every reply
  showing `input N tok · output N tok · N tk/s`; bottom bar with English
  `Shift+Tab <mode>` and `ctx used/window` beside a 10-cell context bar that is
  half teal / half grey at 50% usage. Main welcome content sits lower.
- **Sessions & modes:** default resume-last; Ctrl+N new session; Ctrl+K or
  `/sessions` manager supports `d` delete with confirmation; Shift+Tab cycles
  `plan → suggest → auto-edit → full-auto`; Tab never switches modes.
- **Palette:** terminal and icon use a black background with teal-green and blue
  accents (`#05080d`, `#3ce6c4`, `#5aa9ff`). The website and icon return to the
  previously preferred deep-navy, aqua and amber palette (`#06111f`, `#5de4d0`,
  `#2bb8c4`, `#ffb454`, `#ffd27a`). Every website slide fills one viewport with
  larger type/UI; the install command is highlighted; repo README carries
  centred Website/Docs/Changelog/Releases links.
- **Providers / API configuration:** five provider kinds (`auto`,
  `openai-compatible`, `anthropic-compatible`, `deepseek`, `gemini`) with no
  default vendor; onboarding model discovery prefers DeepSeek chat models and
  skips embedding/media models; OpenCode gateway URLs attach
  `x-opencode-session`; stale sessions whose saved provider/model disappeared
  rebind to the current configured route instead of crashing `/model` or send;
  `/provider` add/edit/fetch/delete works with a fully visible delete
  confirmation. Verified with the real OpenCode Go API and full local HTTP TUI
  configuration flow.
- **Tooling & runtime:** Context Tide (frozen spine, reasoning burn, duplicate
  collapse, evidence capsules, warm-prefix hold, append-only chronicles, summary
  cache, extractive fallback), curated tools, sandbox/approvals, image
  attachments, OCR, MCP stdio + streamable HTTP, Pi-compatible packages,
  workflows, goals, memory, skills, rewind and headless `exec --jsonl`.
- **Installer:** `npm install` shows a styled HarDeep installer/progress UI,
  fetches a release binary or builds with Cargo, and installs `hardeep`/`hd`;
  Cargo and shell install paths are documented.
- **History:** 2,500 commits on the 2026-09-12 → 2026-12-29 timeline; releases
  v0.1.0…v0.9.0 published in order with v0.9.0 as latest.

## v0.9.0 — 2026-12-20

TUI chrome redesign, early website palette alignment, regenerated real-TUI demo
animation, README rewrite.

## v0.8.0 — 2026-12-15

Website compressed into full-viewport slides; docs rewritten for providers,
tools, multimodal, MCP and packages; removed remaining synthetic metrics.

## v0.7.0 — 2026-12-08

Removed simulated benchmark data and mock-API end-to-end fixtures. Evaluation
policy now requires real harness runs.

## v0.6.0 — 2026-11-26

Architecture, context engine, TUI and harness-contract docs; six dated kernel
reviews against DeepSeek Harness.

## v0.5.0 — 2026-11-18

`exec` (JSONL, verifier, goal, stdin, resume), `doctor`, `blueprint`, `sessions`,
`context`/`compact`, `rewind`, `workflow`, `goal`, `memory`, `config`, `trust`.

## v0.4.0 — 2026-11-09

Original terminal interface: cell-buffer renderer, key parser, palettes,
transcript cards, composer, streaming, approvals,
model/provider/session/memory/goal/rewind/tasks/agents/workflows/status/context/
help overlays and onboarding.

## v0.3.0 — 2026-10-29

Runtime host: streaming turn loop, durable session store, checkpoints,
subagents, workflows, goals, memory, skills, approvals, rewind.

## v0.2.0 — 2026-10-05

Workspace tools, shell tasks, permission matrix, approval rules, OS sandbox
(Seatbelt/bubblewrap), `web_fetch` SSRF guard.

## v0.1.0 — 2026-09-21

Foundation: config/trust/paths, DeepSeek-native provider transport with SSE,
retries and summary cache, Context Tide engine (burn, dedupe, capsules,
warm-prefix hold, append-only chronicle folds, extractive fallback).
