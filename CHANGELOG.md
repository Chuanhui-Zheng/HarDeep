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

Updated the project media and the public timeline around real captures of the Rust terminal interface. The icon suite now includes a transparent mark with SVG, PNG and favicon variants, while the animated demo was regenerated from the actual TUI renderer instead of an early mockup. A matching poster frame captured from the same session gives reduced-motion viewers and link previews a still image of the launch screen, session bar, transcript and Context Tide ledger.

The website changelog page was filled out as a complete milestone timeline covering the pure-Rust rewrite, architecture and six kernel reviews, Context Tide, providers, tools, CLI commands, repository checks, senses and packages, and the TUI redesign. It links each milestone to its release and stays dependency-free like the rest of the site. README and website now reference the same icon, demo animation and poster so the terminal interface is shown with its actual rendering everywhere.

## v0.7.1 — 2026-12-19

Website 404 page and interaction script.

Added the static website interaction script that drives the landing deck without a framework. It handles slide navigation with dots and keyboard controls, install tab switching between npm, Cargo, shell and release assets, copy buttons for commands, mobile navigation toggling and reduced-motion handling, all wired through the shared site layout.

The site also gained a proper `404.html` page with the HarDeep palette and a way back to the main pages. The script and error page keep the repository browser-only with no build step, so GitHub Pages serves the same files that are committed and every page still links the README, documentation and release pages from one layout.

## v0.7.0 — 2026-12-13

Tool, host and opt-in live API tests with OCR fixture.

Completed the regression pass across tools, host wiring and provider behavior. The tool tests cover permission decisions, workspace confinement, background shell tasks and the full registry, while the host tests exercise trust changes, goal and memory wiring, manual compaction and update checks. Provider coverage includes setup, key precedence, route rebinding and the opt-in live API smoke test against a real endpoint.

The OCR sample fixture was added and the remaining synthetic evaluation data was removed so every test exercises real code paths instead of canned benchmark numbers. The offline suite remains deterministic with local HTTP wire servers, while the live test stays opt-in behind an environment key and skips cleanly when none is configured.

## v0.6.4 — 2026-12-07

Tool permissions, bash, workspace and live API tests.

Expanded the integration suite around the tool layer. Approval modes and rules are checked across the permission matrix, including deny-over-allow precedence and risk decisions; bash tests verify process groups, teardown and leftover child cleanup; workspace tests cover `read_file`, `write_file`, `edit_file`, `glob`, `grep` and path guard failures. Checkpoint capture and rewind are exercised end to end, along with the plan, memory, evidence and registry tools.

Provider and update-check tests were filled in alongside the opt-in live API smoke test and the OCR sample fixture. The suite also covers `web_fetch` URL validation, SSRF guards, HTML-to-text conversion and the version comparison used by `hardeep update --check`, so the tool and update paths are verified without network access.

## v0.6.2 — 2026-12-01

Host wiring, trust, goals and compact tests.

Covered the host wiring end to end with integration tests built around the real runtime. Setup tests walk provider and model configuration, API key precedence and overrides, key removal and the transition from an unconfigured host to a usable route. Workspace trust changes, memory reads and writes, goal persistence and continuation, workflow loading and manual compaction are each checked through the host rather than through isolated helpers.

Session lifecycle tests cover creation, resume, fork, rename, archive and deletion on the durable JSONL store, with reloads verifying that transcript state and context survive a restart. The OCR sample fixture was added in this milestone so the document tools can be tested against a real image rather than only mocked inputs.

## v0.6.0 — 2026-11-20

Context, runtime and provider contract tests.

Consolidated the contract tests for the Context Tide stages, the runtime session store and the provider wire protocols into a stable regression net. The suite checks fold boundaries, capsule evidence, summary cache reuse, warm-prefix behavior and extractive fallback, and follows the runtime host turn loop and SSE parsing paths used by the terminal interface.

The MCP section was extended with a streamable HTTP transport contract test against a local fixture server, covering initialization, tool and resource calls and error propagation alongside the existing stdio tests. These offline checks pin the behavior that later TUI and DeepSeek changes depend on, with no external services or API keys required.

## v0.5.4 — 2026-11-14

Context Tide, protocol and runtime fixtures.

Filled in the offline test net around the context engine, provider adapters and runtime stores. Context tests cover the deterministic token estimator, reasoning burn, capsule capture and deduplication, cold, warm and critical compaction, disk summary cache deduplication and bounded reuse, and extractive fallback when no summarizer is available. Provider wire tests check OpenAI, Anthropic and Gemini request conversion, headers and SSE parsing across split chunks, CRLF boundaries and trailing fragments, plus bounded retries and retry-after handling.

Runtime tests exercise session store lifecycle, checkpoint restore and removal, approval broker grants and cache behavior, memory, goals, skills and workflows, and the MCP stdio and streamable HTTP fixtures with tools, resources and error paths. Extension package tests cover npm, git and local sources, prompt templates, themes and skill directories. The OCR fixture was cleaned up so document tests use a stable sample, and every test runs locally without calling external services.

## v0.5.0 — 2026-11-08

Headless command surface, update check and demo assets.

Completed the headless command surface alongside the interactive interface. `hardeep exec` runs a prompt from arguments or stdin, emits structured JSONL events, supports verifier rounds, goal auto-continuation, image attachments and session resume, and exits with documented status codes. The CLI now also exposes `doctor`, `blueprint`, `sessions`, `context` and `compact`, `rewind`, `workflow`, `goal`, `memory`, `config`, `trust`, `mcp` and `extension` with consistent help output and flag parsing.

The update check compares the installed version against the latest GitHub release, reports newer versions through `hardeep update --check`, and adds a launch-time prompt that asks whether to update now or later. The release also ships the first icon, animated demo GIF and poster frame assets, with the documentation refreshed to match the expanded command set and configuration model.

## v0.4.2 — 2026-11-02

Headless exec, doctor and blueprint.

Added the headless `exec` runner with JSONL event output, verifier loops, goal auto-continuation, stdin input, image attachments and session resume. The command shares the same host runtime as the TUI, so approvals, context compaction, checkpoints and session persistence behave identically whether a run starts from a terminal panel or from a script.

`doctor` reports the resolved route, credential presence, sandbox backend, local storage and available models, with JSON output for automation and an optional online probe. `blueprint` prints the resolved tool pack, context policy and provider configuration without inventing a default vendor, making it clear what the current workspace will actually run before the first request is sent.

## v0.4.0 — 2026-10-26

Complete terminal interface and harness contract docs.

Finished the pure-Rust terminal interface. The launch screen shows the giant wordmark, route and effort line, composer and shortcut hints; the main view renders the full-width transcript with left-aligned prompts and replies, assistant timing and token headers, and mouse-wheel scrolling. Model and provider panels, sessions, memory, goals, rewind, tasks, agents, workflows, status and the Context Tide ledger all live in modal overlays, and every surface is drawn through the same cell-buffer renderer with synchronized frame updates.

This release also documented the interface, architecture, Context Tide engine and harness contract, and recorded the first six dated kernel reviews against DeepSeek Harness. `docs/TUI.md` covers layout, palette, key map and slash commands; `docs/ARCHITECTURE.md` describes layers, turn lifecycle, providers, persistence and MCP lifecycle; and `docs/HARNESS-CONTRACT.md` pins exit codes, JSON reports and runtime guarantees.

## v0.3.5 — 2026-10-20

Launch screen, transcript, overlays and slash commands.

Built out the interactive terminal experience around the new renderer. The launch screen now carries the block wordmark, setup flow, trust gate, update prompt and composer; the main view renders left-aligned transcript cards, markdown formatting for code blocks and tables, tool rows with summarised arguments, and assistant headers with total time, time to first token, input and output tokens and throughput. Mouse-wheel scrolling, input history and prompt templates make longer sessions workable.

Modal panels cover models, providers, sessions, memory, goals and rewind, with keyboard navigation and a conversation tree view that can jump between branches. Slash-command handling, theme cycling, clipboard copy and a full application state machine keep overlays modal while a turn is running. Snapshot tests capture the main screens and overlay states so layout regressions surface immediately.

## v0.3.1 — 2026-10-14

Cell-buffer renderer, styles and palettes.

Introduced the original Rust cell-buffer terminal renderer. A width-aware cell grid handles CJK and wide glyphs, line wrapping, padding, box drawing and clipping, then serializes a full frame with SGR styling. The style system supports bold, dim, italic and underline attributes together with ANSI truecolor, 256-color and 16-color modes, color-depth overrides and four built-in palettes that share one theme model.

Key and paste decoding feeds the first launch and welcome screens, while synchronized output markers let the renderer repaint cleanly without flicker or stray wrapping. Snapshot and ANSI conversion helpers make the visual output testable, forming the basis for every later panel and overlay.

## v0.2.5 — 2026-10-10

Goals, memory, skills, workflows and MCP.

Added persistent goals with status tracking and auto-continuation markers, the user and project memory vault, markdown skills with frontmatter and prompt templates, and JSON workflows validated by a workflow manager. Goals survive session restarts and can feed the system prompt, while skills and workflows are discovered from the workspace and user configuration without an external runtime.

The MCP client arrived with stdio and streamable HTTP transports, protocol version negotiation, timeouts and connection lifecycle management. Discovered tools register under `mcp__<server>__<tool>`, resources are exposed through helper tools for listing and reading, and connection failures report actionable errors instead of hanging. Pi-compatible packages can be installed from npm, git or local paths to add prompts, themes, skills, MCP servers and extension manifests, with matching uninstall and listing commands.

The runtime kernel review and API contract docs were updated in the same milestone, describing the host contract, failure handling and extension boundaries.

## v0.2.2 — 2026-10-06

Durable sessions, host turn loop and checkpoints.

Built the runtime host and durable JSONL session store. Sessions keep metadata and transcripts in separate files, support resume, fork, rename, archive and delete, and reload cleanly into the host with provider selection, trust state and configuration already wired. Provider discovery, model configuration, API key updates and route refresh live in the same runtime, so the CLI and later TUI share one source of truth.

The streaming turn loop now executes tools, emits structured turn, tool and retry events, and captures file checkpoints before edits so rewind can preview and restore changes. Approval handling, subagent runs, workflow execution and manual compaction connect through the host, alongside goal and memory wiring and host-side trust changes.

## v0.2.0 — 2026-10-02

Curated tools, permissions, sandbox and evidence recall.

Expanded the workspace tool set with evidence recall over the content-addressed vault, plan updates, memory reads and writes, multimodal image tools and OCR document extraction, all registered in a deterministic `create_default_registry` with JSON schemas and validation. `web_fetch` arrived with URL validation, private-IP blocking, hostname filtering and HTML-to-text conversion so remote pages can be fetched without exposing the workspace to obvious SSRF paths.

The permission layer gained approval modes and rules with deny-over-allow precedence, risk classes and path confinement, plus sandbox detection and command wrappers for macOS Seatbelt and Linux bubblewrap. Commands can be probed before use, sandbox failures are reported honestly, and writable paths are resolved against the workspace boundary. `SECURITY.md` and the tool kernel review document the trust model and boundaries.

This release folds the evidence, plan, memory and multimodal tool batch together with the registry, permission and sandbox work into one reviewed tool foundation.

## v0.1.3 — 2026-09-29

Search, shell execution and background tasks.

Added workspace search and execution: `glob` and `grep` with ignore-case and binary skipping, directory listing, shell execution through `bash` and background task management with `task_output` and `task_stop`. Search respects workspace boundaries and ignored directories, and file reads report clear errors for missing, binary or non-UTF-8 inputs.

Shell commands run through the platform shell inside a sandbox-aware wrapper, strip provider secrets and unrelated environment variables, and record a checkpoint before any edit. Background tasks expose accumulated output, wait and stop operations and task state, so long builds or test runs can continue while the agent works on something else.

## v0.1.2 — 2026-09-24

Workspace read, write and edit file tools.

Added the first workspace file tools: `read_file` with line ranges and binary detection, `write_file` with checkpoint capture, and `edit_file` with exact-string replacement. Paths are normalized and confined to the workspace, symlink escapes are resolved through the nearest real path, and ignored directories such as `node_modules` stay out of recursive operations.

Checkpoint capture and task state helpers landed alongside the file tools, giving every write a restore point and every shell-backed operation a place to attach output. Tool results use readable relative paths and explicit errors instead of silently truncating or escaping the workspace boundary.

## v0.1.1 — 2026-09-19

OCR Swift helper and security policy foundation.

Added the macOS Vision OCR helper written in Swift together with document extraction boundaries and the first security policy layer. The native helper recognizes text from images and PDF pages, reports supported languages and surfaces actionable errors when a backend is missing rather than pretending extraction succeeded.

The policy foundation introduced workspace trust, path guards, environment filtering, writable-path resolution and mode cycling with a read-only plan mode. Sandbox detection and Seatbelt profile construction arrived here as well, establishing the rule that untrusted workspaces remain read-only until explicitly trusted and that every tool decision passes through one policy check.

## v0.1.0 — 2026-09-15

Initial core, DeepSeek transport and Context Tide foundation.

The first release establishes the original Rust core: repository boundary, MIT license, deterministic utilities, configuration, paths, trust store and secure credential handling. The DeepSeek-compatible provider transport lands with SSE parsing, bounded retries, usage normalization, summary caching and request/response wire types that later adapters build on.

The Context Tide foundation arrives in the same milestone with reasoning burn, duplicate collapse, evidence capsules, warm-prefix hold, append-only chronicle folds, summary cache persistence and deterministic extractive fallback. The first kernel review documents record the core, provider and context designs alongside `CONTEXT-ENGINE.md`, setting the review-against-DeepSeek-Harness process used for every later component.
