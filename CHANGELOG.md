# Changelog

All notable changes to HarDeep. Releases are grouped into 20 milestones from the first commit on 2026-09-12 through **v0.7.3** on 2027-01-01.

## v0.7.3 — 2027-01-01

DeepSeek-native thinking, recovery, caching and cost telemetry.

This release deepens the DeepSeek layer and folds in the completed pure-Rust terminal interface. DeepSeek models now carry explicit capability metadata for thinking toggles, reasoning replay, strict and native web tools, beta prefix continuation and 1M/384K limits. Requests send `thinking: enabled/disabled`, summaries and configured non-thinking subagent roles disable thinking on the same model, and tool-bearing requests replay historical `reasoning_content` while tool-free requests still drop it.

Interrupted or truncated responses are recovered instead of silently succeeding. `length` and empty `insufficient_system_resource` finishes retry or continue through the beta endpoint with `prefix: true`, and exhausted or filtered turns end as `incomplete`/error. Forced incomplete turns strip unexecuted truncated tool calls from history so the next request stays valid. Partial text emitted before a stream interruption is now kept and continued, and `max_tokens` is clamped so prompt plus requested output stays inside the context window.

DeepSeek capabilities now work through OpenAI-compatible gateways and Anthropic-compatible endpoints too, not only the official kind. The Anthropic adapter forwards DeepSeek thinking settings and reasoning blocks, and OpenAI-compatible gateways receive thinking fields, strict tool schemas and native `deepseek_web_search` / `deepseek_read_url` tools. System prompts put stable instructions, memory and skills first so parent and subagent requests share a prefix; ledgers expose prefix hashes, reasoning replay token share, real peak/off-peak USD cost, cache savings and a corrected price-aware warm-hold break-even that accounts for the append-only stable prefix.

The terminal interface now includes the launch screen with the giant `HAR⋆DEEP` wordmark, the full-width transcript, assistant timing and token stats, block context bar, clickable new-session button, approval modal, blinking input caret, CJK-safe overlay edges and all 19 built-in tools enabled by default. TUI rendering source is unchanged by the DeepSeek fixes; version snapshots and event fields were refreshed.

## v0.7.2 — 2026-12-26

Icon, demo GIF and poster assets.

Updated the project media: a transparent icon, a regenerated demo animation and a poster frame captured from the real Rust TUI. The website and README use the same assets so the terminal interface is shown with its actual rendering instead of a mockup.

## v0.7.1 — 2026-12-19

Website 404 page and interaction script.

Added the static website interaction script for deck navigation, install tabs, copy buttons and mobile navigation, plus a proper 404 page. The site remains dependency-free and links the README, docs and release pages from the same layout.

## v0.7.0 — 2026-12-13

Tool, host and opt-in live API tests with OCR fixture.

Completed the tool, host and provider regression pass: permission and workspace behavior, background shell tasks, trust and goal wiring, compaction, update checks and the opt-in live provider test. Added the OCR sample fixture and removed the remaining synthetic evaluation data so tests exercise real code paths only.

## v0.6.4 — 2026-12-07

Tool permissions, bash, workspace and live API tests.

Expanded the integration suite around the tool layer: approval rules and permission decisions, bash process groups and teardown, workspace path guards, checkpoints and rewind. Provider and update-check tests were filled in alongside the opt-in live API smoke test.

## v0.6.2 — 2026-12-01

Host wiring, trust, goals and compact tests.

Covered the host wiring end to end: trust changes, provider setup and key precedence, goals and memory storage, session lifecycle and manual compaction. Added the OCR sample fixture used by the document tests.

## v0.6.0 — 2026-11-20

Context, runtime and provider contract tests.

Added contract tests for the Context Tide stages, runtime session store and provider wire protocols. The suite now checks fold boundaries, capsule evidence, summary cache reuse and extractive fallback, along with the runtime host and SSE parsing paths used by the terminal interface.

## v0.5.4 — 2026-11-14

Context Tide, protocol and runtime fixtures.

Filled in the offline test net around the context engine, OpenAI/Anthropic/Gemini wire conversion fixtures, session persistence and OCR fixture cleanup. These tests keep the runtime behavior deterministic without calling external services.

## v0.5.0 — 2026-11-08

Headless command surface, update check and demo assets.

Completed the headless command set with `exec`, JSONL events, verifier rounds, goal continuation, stdin prompts and resume, plus `doctor`, `blueprint`, `sessions`, `context`/`compact`, `rewind`, `workflow`, `goal`, `memory` and `config`. Added the update check and launch update prompt, then shipped the icon, demo GIF and poster assets with the documentation update.

## v0.4.2 — 2026-11-02

Headless exec, doctor and blueprint.

Added the headless `exec` runner with JSONL output, verifier loops, goal auto-continuation, stdin input, image attachments and session resume. `doctor` checks the configured route, key, sandbox and model list, while `blueprint` reports the resolved tool pack, context policy and provider without inventing a default vendor.

## v0.4.0 — 2026-10-26

Complete terminal interface and harness contract docs.

Finished the pure-Rust terminal interface: the launch screen with its large wordmark and composer, full-width main transcript, model and provider panels, sessions, memory, goals, rewind, tasks, agents, workflows, status and context overlays. Documented the TUI, architecture, Context Tide engine and harness contract, and recorded the first dated kernel reviews against DeepSeek Harness. The palette and modal drawing use one cell-buffer renderer with synchronized frames.

## v0.3.5 — 2026-10-20

Launch screen, transcript, overlays and slash commands.

Built out the interactive terminal experience: launch screen with the block wordmark and setup flow, left-aligned transcript cards, tool rows, assistant timing and token headers, modal panels for models, providers, sessions, memory, goals and rewind, and keyboard, mouse-wheel and slash-command handling. Overlays stay modal while a turn runs and the composer keeps history and prompt templates.

## v0.3.1 — 2026-10-14

Cell-buffer renderer, styles and palettes.

Introduced the original Rust cell-buffer terminal renderer: width-aware cell drawing, ANSI truecolor and 256/16-color modes, four built-in palettes, key and paste decoding, and the first launch and welcome screens. The renderer writes full frames with synchronized output markers so the interface can repaint cleanly without flicker or wrapping.

## v0.2.5 — 2026-10-10

Goals, memory, skills, workflows and MCP.

Added persistent goals, the user and project memory vault, markdown skills, JSON workflows and the MCP client with stdio and streamable HTTP transports. MCP tools register under `mcp__<server>__<tool>` and resources are exposed through helper tools; the runtime review documents the host contract and failure handling.

## v0.2.2 — 2026-10-06

Durable sessions, host turn loop and checkpoints.

Built the runtime host and durable JSONL session store, including resume, fork, rename, archive and delete. The streaming turn loop now executes tools, emits structured events, captures file checkpoints for rewind and wires provider selection, trust and configuration into one host.

## v0.2.0 — 2026-10-02

Curated tools, permissions, sandbox and evidence recall.

Expanded the workspace tool set with evidence recall, plan updates, memory reads and writes, multimodal image tools and a deterministic tool registry. Added approval modes and rules, risk classes, path confinement, Seatbelt and bubblewrap command wrappers, and an SSRF-guarded `web_fetch`.

## v0.1.3 — 2026-09-29

Search, shell execution and background tasks.

Added glob and grep search, directory listing, shell execution through `bash`, and background task management with `task_output` and `task_stop`. Commands run inside the workspace boundary, strip provider secrets from the environment and record checkpoints before edits.

## v0.1.2 — 2026-09-24

Workspace read, write and edit file tools.

Added the first workspace file tools: `read_file` with line ranges, `write_file` with checkpoint capture and `edit_file` with exact-string replacement. Paths are normalized and confined to the workspace, with symlink escape checks and readable error messages.

## v0.1.1 — 2026-09-19

OCR Swift helper and security policy foundation.

Added the macOS Vision OCR helper written in Swift, document extraction boundaries and the first security policy layer: workspace trust, path guards and environment filtering. This release established the rule that untrusted workspaces remain read-only until explicitly trusted.

## v0.1.0 — 2026-09-15

Initial core, DeepSeek transport and Context Tide foundation.

The first release establishes the original Rust core: configuration, paths, trust store, deterministic utilities and the DeepSeek-compatible provider transport with SSE parsing, retries, usage normalization and summary caching. The Context Tide foundation lands with reasoning burn, duplicate collapse, evidence capsules, warm-prefix hold, append-only chronicle folds and deterministic extractive fallback.
