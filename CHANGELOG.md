# Changelog

All notable changes to HarDeep. Dates follow the repository timeline
(2026-09-12 → 2027-01-01). Releases v0.1.0 through v0.9.3 are milestones; the
current release is **v0.9.4**.

## v0.9.4 — 2027-01-01

Current release. DeepSeek-native transport, reasoning, continuation, prefix
caching and cost telemetry improvements. No TUI rendering code changed.

- **DeepSeek capabilities:** `deepseek-flash`, `deepseek-v4.1-flash` and
  `deepseek-v4-pro` now advertise 1M context, 384K output, thinking toggles,
  tool-request reasoning echo, strict/server tools and beta prefix continuation;
  legacy `deepseek-chat`/`deepseek-reasoner` are marked deprecated. Capability
  fields and pricing can be overridden in `modelMeta` or the new `pricing`
  config section.
- **Thinking mode:** DeepSeek chat requests now send explicit
  `thinking: {"type":"enabled"|"disabled"}` and map effort `off`/`none` to
  disabled thinking. Fold summaries, consolidations and configured non-thinking
  subagent roles (default `explorer`, `reviewer`) disable thinking on the same
  model instead of relying on legacy aliases.
- **Reasoning replay & finish states:** with `reasoningEcho: "tool-request"`,
  every historical assistant `reasoning_content` is preserved whenever the
  request carries tools (preventing DeepSeek 400s); no-tool requests still drop
  it. `length` and `insufficient_system_resource` trigger empty-response retries
  and bounded prefix continuation through the beta endpoint; exhausted or
  filtered responses finish as `incomplete`/error instead of silently
  `completed`.
- **Prefix caching & cost:** the system prompt is reordered into a stable prefix
  (contract, context rules, instructions, memory, skills) with workspace, mode
  and role at the tail, shared by parent and subagent sessions; request events
  and ledgers expose full/stable prefix hashes. Real DeepSeek peak/off-peak
  pricing computes per-request, per-turn and cumulative USD cost plus cache
  savings, and the warm-hold break-even hit rate is derived from pricing instead
  of a fixed 0.35 constant.
- **Native DeepSeek tools:** configurable `strictTools` enables strict function
  schemas and automatic beta routing; `deepseekServerTools` adds native
  `deepseek_web_search` and `deepseek_read_url` server tools to chat requests.
- **Tests:** new offline local-HTTP DeepSeek suite covers length/capacity
  continuation, reasoning replay with tools, thinking-disabled summaries,
  non-thinking explorer subagents, strict/server-tool routing, pricing windows
  and cost accounting. TUI source files are unchanged; only version snapshot
  expectations were refreshed.

## v0.9.3 — 2026-12-31

Previous release. Approval prompts, all built-in tools enabled by default and
precision TUI fixes.

- **Approval & TUI:** TUI registers the approval handler so `auto-edit` `bash`
  requests show an APPROVAL REQUIRED modal (allow once / exact / session / deny)
  instead of silently failing; the thin terminal caret bar blinks on launch and
  main input boxes while the left rail stays steady; trailing spaces advance the
  caret; overlay fills clear orphaned wide-glyph halves so CJK background text
  no longer corrupts modal borders; real cursor stays at the input caret for IME.
- **Tools:** default `all` exposes all 19 built-in tools (10 core + 9 extended
  including `web_fetch`, `agent`, OCR and image reading) so the model calls them
  automatically; legacy `schema: 1` configs with `toolPack: core` migrate to
  `all`; `core` and `core+<tool>,<tool>` remain available as explicit minimal or
  selective packs.
- **Tests/runtime:** install rustls crypto provider in the MCP HTTP fixture;
  TUI tests cover approval flow, caret blinking, trailing spaces and wide-glyph
  overlay edges.

## v0.9.2 — 2026-12-30

Previous release. Focused tool-pack trimming, TUI rendering/scrolling fixes and
packaging hardening.

- **Tool packs:** default `core` reduced to 10 essential tools; `extended` has 9
  opt-in tools; added selective packs such as `core+ocr_document,read_image`.
  MCP resource helpers now register only when an MCP server is connected, and
  skills/memory/agent prompt instructions are gated by the active tool pack.
- **TUI:** bracketed block context bar with percentage
  (`ctx [████▒▒▒▒] 50.0%`); modal dim translucent-style backdrop; atomic
  synchronized frame writes with autowrap disabled; cached transcript layout
  and batched wheel events for smooth scrolling; green left bar on thinking and
  tool rows with no blank gaps or intermediate HAR headers; token speed excludes
  TTFT and counts reasoning tokens; explicit 256-color fallback ignores
  `NO_COLOR`/`TERM=dumb` so the full-screen TUI never turns all-white.
- **Packaging:** npm git installs prepare the native binary lazily on first
  launch; removed `postinstall`; download directory/error handling;
  `HARDEEP_NO_DOWNLOAD` for CI.
- **Docs/tests:** README, website, docs and tests updated for the reduced tool
  packs, selective syntax and new status bar.

## v0.9.1 — 2026-12-30

Previous release. The complete pure-Rust rewrite, black/teal/blue TUI, restored
website palette with full-viewport layout, provider/API fixes and packaging
work are consolidated into v0.9.1.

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
  mouse-wheel scrolling over the transcript; user questions and AI replies left-aligned;
  AI replies left-aligned; assistant headers showing time, `ttft`, input/output tokens and `N tk/s`; bottom bar with English
  `Shift+Tab <mode>` and `ctx used/window` beside a longer dot-by-dot context bar that is
  half teal ● / half grey ○ at 50% usage. Main welcome content sits lower.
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
- **History:** 2,517 commits on the 2026-09-12 → 2026-12-30 timeline; releases
  v0.1.0…v0.9.1 published in order with v0.9.1 as latest.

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
