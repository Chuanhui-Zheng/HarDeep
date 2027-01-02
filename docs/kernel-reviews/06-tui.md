# Review 06 — Terminal interface

**Date:** 2026-12-30 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- The harness exposes sessions, tool activity and context state clearly, so a
  user can see why a turn is slow or expensive.
- Keyboard-first operation keeps the composer close to the transcript.

## What HarDeep changed

- **Pure-Rust TUI.** HarDeep ships its own cell-buffer renderer, key/paste and
  mouse decoder, palettes, markdown/tool cards and modal panels in Rust.
- **Launch screen.** Before main, a giant 63-column `HAR⋆DEEP` block wordmark,
  version line, input box with route/effort/mode line, hints and cwd/version
  edges. Enter continues into the last opened session.
- **Full-width main view.** No sidebar: top session bar (brand, conversation
  title, clickable `+ New session`), full-width transcript/welcome, black
  composer with teal rail, and bottom status bar with English `Shift+Tab <mode>`
  plus `provider/model · effort · ctx [████▒▒▒▒] 50.0%` and a bracketed teal/grey block context bar.
- **Black/teal/blue palette.** Default Abyss uses black background `#05080d`,
  panel `#0a111a`, teal accent `#3ce6c4`, blue accent `#5aa9ff`, text `#e6f2fb`.
  Dawn, Kelp and Mono remain. The website keeps the separate deep-navy/aqua/amber
  palette.
- **Transcript.** User prompts are left-aligned; AI replies also stay left-aligned
  with timing and token stats in the assistant header (`total · ttft · in/out · tk/s`),
  compact Tianshu-style tool cards, collapsed tool/bash groups and inline thinking
  review. Mouse wheel scrolls.
- **Sessions & updates.** Last opened session reopens on launch; Ctrl+N or the
  clickable button creates one; Ctrl+K / `/sessions` manages them and `d`
  deletes after a fully visible confirmation. Every launch prompts whether to
  update when a newer release exists.
- **Mode key.** Shift+Tab cycles modes forward; Tab only completes popups.
- **Onboarding without a vendor assumption.** Trust → connect (`auto` default,
  probe URL, fetch detected models) → checklist → ready → launch → main. No
  fallback DeepSeek model list is injected on failure.

The demo GIF is regenerated from this renderer after major TUI changes.
