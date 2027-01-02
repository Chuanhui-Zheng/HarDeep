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
  `YOU` header; AI replies also stay left-aligned (`● HAR`, `✶ HAR · Thought`, markdown text).
  The assistant header shows total time, `ttft`, `N in / N out` tokens and `N tk/s`;
  there is no separate stats box below the reply.
- **Tool cards (Tianshu-style):** compact cards show a status glyph and family-colored verb
  (`✓ Run  cargo test · done 1.4s`, `✓ Read  src/context.rs · done 3ms`, `✗ Patch … · failed`),
  with `⎿` output rails. Output is compact by default: short run commands show up to
  two lines, truncated runs show only the blue truncation line with the bash metadata
  four spaces after it (`… +N lines    [exit 0 · …]`) and hide the raw tail until
  expanded, read/search headers stay single-line, errors keep the last 4 lines, and
  write/edit diffs and test lines are colored red/green/amber. Every tool card or
  group is followed by one blank line before the next item. Fetch cards omit the
  duplicate body URL line when it equals the header target. Click a card to
  expand/collapse it; expanded output caps at 240 lines. Consecutive short
  non-mutating bash commands collapse into `Ran N shell commands`; mutating commands (`rm`, `cp`,
  `git push`, redirects, `npm install`, `make`, etc.) always stay real cards. Consecutive
  read/search/list calls collapse into `Searched N patterns · Read N files · Listed N dirs`.
  Click a group summary to reveal or hide every card in the group; failed commands keep their tail
  diagnostics visible even when collapsed.
- **Thinking:** as soon as a request starts with thinking enabled, the thought row pops up
  immediately as `✶ HAR · Thought ⠋` with an animated braille spinner, before the first reasoning
  token arrives. Streaming reasoning keeps the spinner and shows the newest three tail lines.
  When the step completes, the row turns into `✶ HAR · Thought · …` (duration when known, line
  count and character count, with no expand hint); click the summary line (or use `/thinking`
  for the latest block) to expand or collapse the full reasoning inline under the summary
  (up to 160 lines, emphasis markers stripped for readability). Intermediate thinking
  between tool calls stays visible as its own expandable summary line. The mouse wheel and PgUp/PgDn
  scroll the conversation.
- **Conversation tree:** the `☰ Tree` button and `/tree` open a modal index of
  user questions only (no assistant replies, tool cards, bash runs, notices,
  compact dividers or errors). Each row shows the question preview with clock
  and image metadata; Enter or click jumps the transcript to that block and
  closes the overlay. The modal hugs the wrapped questions with one spare blank
  row above its footer instead of using a fixed tall frame.
- **Composer:** panel input box with up to 4 visible wrapped lines (longer input
  scrolls with the cursor, also on the launch screen), history and slash-command
  popup. The composer starts unfocused and shows its cursor/IME anchor only while
  focused: click the input box or type to focus it; clicking the transcript or
  elsewhere blurs it. `/compact` (and automatic compaction) writes a centered,
  adaptive `-----------------compact------------------` divider that spans the
  chat width and re-centers when the terminal resizes. A right-hand IME preedit gutter keeps composition text away from the fixed
  right border; terminal autowrap stays disabled for the full session and the
  hardware cursor stays parked on the caret anchor even while the caret blinks off
  or a frame repaints, so CJK composition never wraps onto an extra line or pushes
  the border out of the box.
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
and extensions remain modal panels with shadows over the transcript. The
`/context` and `/compact` Context Tide panel is a concise summary with a colored
usage bar, window/reserve, raw-to-outbound savings, prompt breakdown, fold count
and cost/cache savings; internal tier, waterfall, calibration, hash and per-fold
diagnostics remain in `hardeep context --json`.

## Palette

`abyss` (default) is a black background with teal-green and blue accents:
bg `#05080d`, panel `#0a111a`, accent `#3ce6c4`, accent2 `#5aa9ff`, text
`#e6f2fb`, muted `#8aa6bd`, faint `#587389`, user bubble `#0d2238` with
`#7bc4ff` label. Dawn, Kelp and Mono ship too; custom themes can be supplied by
JSON theme files. Cycle with `Ctrl+Y` / `/theme`.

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

All commands listed in `site/docs.html#tui-commands`, plus prompt templates and
statically indexed package commands.

## Demo

`docs/demo.gif` is rendered from real TUI snapshots (v0.7.5 recording reused for v0.7.6: compact tool cards,
grouped bash and read/search calls, streaming thinking tail and inline thinking review). Dev-only rendering helpers live outside the runtime crate.
