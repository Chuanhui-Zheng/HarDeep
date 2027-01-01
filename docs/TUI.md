# HarDeep TUI

Original Rust cell-buffer renderer in `src/tui.rs` (crossterm only for terminal
raw mode/events; no third-party UI framework).

## Layout

Launch screen (before main): giant 63-column × 9-row `HAR⋆DEEP` block logo,
version/tagline, input box with route/effort/mode line, shortcut hints and
cwd/version edges. Enter continues to the last opened session; typed text is
sent after entering main.

Main screen (full-width, no sidebar):

- **Session bar (top, one row + rule):** `◉ HAR⋆DEEP`, current conversation
  title, and a mouse-clickable `+ New session` button on the right. `Ctrl+N`
  creates a new session; `Ctrl+K` or `/sessions` opens the session manager
  (search `/`, `n` new, `f` fork, `a` archive, `d` delete with confirmation).
  The last opened session is resumed on every launch.
- **Welcome (empty session):** giant `HAR⋆DEEP` block wordmark, version,
  route (provider/model · effort · mode), workspace, tips and key hints. The
  block sits slightly lower than the old top-centre placement.
- **Transcript:** user messages are left-aligned with a blue `▌` bar on the left aligned with the
  `YOU` header; AI replies also stay left-aligned (`● HAR`, `⋯ thinking`, markdown text).
  The assistant header shows total time, `ttft`, `N in / N out` tokens and `N tk/s`;
  there is no separate stats box below the reply. Tool
  cards use `│` rails and collapse after 5 lines (`Ctrl+O` expands). The mouse wheel and PgUp/PgDn scroll the conversation.
- **Composer:** panel input box with up to 4 visible wrapped lines (longer input
  scrolls with the cursor, also on the launch screen), history and slash-command
  popup.
- **Status bar (bottom row):** left `Shift+Tab <mode>` in English (plus
  running/toast/queue/attachments state), right
  `provider/model · effort · ctx [████▒▒▒▒] 50.0% · ? help`. The bracketed context
  bar uses solid teal/red `█` blocks for used context, dithered grey `░` blocks
  for free context, and a one-decimal percentage (half filled at 50.0%). Shift+Tab cycles modes forward
  `plan → suggest → auto-edit → full-auto`; Tab is not a mode key.
- **Updates:** each launch checks for a newer release asynchronously; when one
  exists a modal asks `Update now? [y] Update / [n] Later` before the normal
  flow continues.

Popups (slash commands) open above the composer; overlays such as `/provider`,
`/model`, sessions, context, memory, goals, rewind, tasks, agents, workflows, MCP
and extensions remain modal panels with shadows over the transcript.

## Palette

`abyss` (default) is a black background with teal-green and blue accents:
bg `#05080d`, panel `#0a111a`, accent `#3ce6c4`, accent2 `#5aa9ff`, text
`#e6f2fb`, muted `#8aa6bd`, faint `#587389`, user bubble `#0d2238` with
`#7bc4ff` label. Dawn, Kelp and Mono ship too; custom themes can be supplied by
JSON theme files. Cycle with `Ctrl+T` / `/theme`.

## Onboarding

Trust gate → Connect (provider kind defaults to `auto`, URL and key fields,
`←→` cycles auto/openai-compatible/anthropic-compatible/deepseek/gemini,
`Enter` probes + fetches models, no fallback vendor models) → model checklist
(DeepSeek models preferred, embedding/media models not selected by default) →
Ready → launch screen → main.

## Surfaces

Model Deck, Providers (add/edit/fetch/delete with fully visible confirmation),
Context Tide ledger, Sessions, Memory Vault, Goal, Rewind, Tasks, Agents,
Workflows, Status, Help, MCP panel and extension/prompt lists.

## Slash commands

All commands listed in `site/install.html` and `src/commands.rs`, plus prompt templates and
statically indexed package commands.

## Demo

`docs/demo.gif` is rendered from real TUI snapshots (launch, welcome,
transcript with header stats/tk/s and context bar, Context Tide overlay). Dev-only
rendering helpers live outside the runtime crate.
