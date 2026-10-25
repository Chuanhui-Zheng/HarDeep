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
- **Transcript:** user messages are right-aligned in a blue-tinted bubble with
  `YOU`; AI replies stay left-aligned (`● HAR`, `⋯ thinking`, markdown text).
  Every assistant reply ends with a bordered token stats box showing
  `input N tok · output N tok · N tk/s` in light text on a dark panel. Tool
  cards use `│` rails and collapse after 5 lines (`Ctrl+O` expands). The mouse wheel and PgUp/PgDn scroll the conversation.
- **Composer:** panel input box with up to 4 visible wrapped lines, history and
  slash-command popup.
- **Status bar (bottom row):** left `Shift+Tab <mode>` in English (plus
  running/toast/queue/attachments state), right
  `provider/model · effort · ctx 11k/1M · bar · ? help`. The 10-cell context
  bar uses teal blocks for used context and grey blocks for free context
  (half teal / half grey at 50%). Shift+Tab cycles modes forward
  `plan → suggest → auto-edit → full-auto`; Tab is not a mode key.
- **Updates:** each launch checks for a newer release asynchronously; when one
