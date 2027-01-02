# HarDeep

<p align="center">
  <img src="docs/icon.png" alt="HarDeep mark" width="112" height="112">
</p>

<p align="center">
  <a href="https://chuanhui-zheng.github.io/HarDeep/"><b>Website</b></a> ·
  <a href="https://chuanhui-zheng.github.io/HarDeep/docs.html"><b>Docs</b></a> ·
  <a href="https://chuanhui-zheng.github.io/HarDeep/changelog.html"><b>Changelog</b></a> ·
  <a href="https://github.com/Chuanhui-Zheng/HarDeep/releases"><b>Releases</b></a> ·
  <a href="https://github.com/Chuanhui-Zheng/HarDeep/tree/main/docs/kernel-reviews"><b>Kernel Reviews</b></a>
</p>

<p align="center">
  <a href="https://github.com/Chuanhui-Zheng/HarDeep/releases/latest"><img alt="Latest release" src="https://img.shields.io/badge/release-v0.7.6-5de4d0"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-ffb454"></a>
  <a href="#install"><img alt="written in Rust" src="https://img.shields.io/badge/core-pure%20Rust-b7410e"></a>
  <a href="#install"><img alt="install with npm" src="https://img.shields.io/badge/install-npm%20installer-cb3837"></a>
</p>

**HarDeep is an original, from-scratch, pure-Rust DeepSeek-native terminal coding harness** — a full-screen TUI, a headless `exec` runner, a tide-staged context economy, sandboxed tools, approvals, multimodal vision, document OCR, MCP tools/resources and Pi-compatible packages. Every runtime feature is implemented in Rust with **zero npm runtime dependencies** and **no Node.js runtime requirement**; the npm package is only a thin styled installer/launcher for the native binary. MIT licensed.

![HarDeep terminal demo: the real Rust TUI launch and main view with session bar, transcript and Context Tide ledger](docs/demo.gif)

## Inside HarDeep

| Area | What it does |
| --- | --- |
| **Pure Rust core** | CLI, TUI renderer, provider client, Context Tide, tools, runtime, MCP and tests are Rust crates under `src/` (Cargo package `hardeep`). The only JavaScript in the repository is the thin npm installer/launcher and the static website script. |
| **TUI** | Original Rust cell-buffer renderer. Launch screen with a giant `HAR⋆DEEP` block logo, input box, route line and shortcut hints. Main view is full-width with modal popups: top session bar (title + clickable **+ New session**), left-aligned user messages and AI replies, mouse-wheel scrolling, per-reply timing and token stats in the assistant header (`total · ttft · in/out · tk/s`), and bottom status bar with English `Shift+Tab <mode>` and a bracketed block context bar with percentage (`ctx [████▒▒▒▒] 50.0%`). Shift+Tab cycles modes; Tab never changes mode. Every launch checks for updates and asks whether to update now or later. |
| **Context Tide** | Frozen spine, model-aware reasoning burn, duplicate collapse, evidence capsules + content-addressed vault (`evidence_recall`), pricing-aware warm-prefix hold, automatic compaction at 800k tokens by default, OpenCode-style rolling checkpoint compaction that keeps the recent 15,000 tokens verbatim (or only the latest exchange when the whole history fits) and updates one structured summary instead of growing history, with manual `/compact` matching OpenCode manual `session.compact` below the auto threshold, persistent disk summary cache, deterministic extractive fallback, and real cache-hit/USD cost reporting (off-peak and peak DeepSeek pricing). |
| **Providers** | `auto` (default, probes the URL), `openai-compatible`, `anthropic-compatible`, `deepseek` official protocol, `gemini`. **No provider or model is created by default**; add DeepSeek yourself if you want it. DeepSeek requests get explicit thinking on/off, non-thinking summaries/subagents, `reasoning_content` replay whenever tools are present, `length`/`insufficient_system_resource` retry and beta prefix continuation, strict tools, native web search/read-URL tools, stable parent/subagent prompt prefixes and true peak/off-peak USD cost telemetry. OpenCode gateway URLs automatically receive `x-opencode-session`; stale saved session routes automatically rebind to the configured route. |
| **Tools** | All 20 built-in tools are enabled by default (10 core + 10 extended such as `web_search`, `web_fetch`, `agent`, OCR and image reading) so the model calls them whenever needed. `--tool-pack core` keeps a minimal 10-tool pack; `core+<tool>,<tool>` adds selected extended tools. MCP tools/helpers register only when servers are configured. Sandbox, approvals, skills retained. `git_diff`/`git_status` and redundant batch wrappers removed. |
| **Senses** | Image attachments via `/image` or `exec --image`; `read_image` sends real vision parts to all supported protocols. `ocr_document` extracts PDFs/scans via text layer, tesseract or macOS Vision. |
| **MCP** | Stdio and streamable HTTP servers; tools discovered as `mcp__<server>__<tool>`; resources via `mcp_list_resources` / `mcp_read_resource`; `/mcp` panel and CLI. |
| **Pi-compatible packages** | npm, git and local packages add prompts, themes, skills, MCP servers and extension manifests; static extension commands/prompts are indexed without adding a JS runtime dependency to the core. |
| **Runtime** | Durable JSONL sessions (reopens the last opened session on launch), resume/fork/rename/archive/delete, subagents, JSON workflows, journaled rewind, persistent goals, memory, skills, headless `exec --jsonl` + verifier loops. |
| **Website** | https://chuanhui-zheng.github.io/HarDeep/ — returns to the deep-navy, aqua and amber palette the project liked. Each slide fills one viewport with larger typography/UI, a fixed header, GitHub button, centered repo links and a highlighted install command. |

## Install

```sh
# npm installer (styled terminal UI; fetches or builds the native Rust binary)
npm install -g github:Chuanhui-Zheng/HarDeep

# or pure Cargo
cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.6 --locked

# or the shell installer (prebuilt binary, Cargo fallback)
curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh

# or from the GitHub release asset
npm install -g ./hardeep-0.7.6.tgz
```

The npm installer shows its own HarDeep banner, progress steps and coloured status panel (similar in spirit to Pi's installer, with an original black/teal/blue design). The Git install avoids npm lifecycle-script races: on the first `hardeep` launch it fetches the release binary or builds it with Cargo, then caches it in the installed package. It is only a launcher/installer; after installation `hardeep` is a single native binary. Start inside a project:

```sh
cd ~/src/your-app
hardeep
```

First run: **trust gate → connect (kind `auto`, fetch detected models) → choose models → ready → launch screen → main**. The launch screen shows the giant logo and input box; press Enter to resume the last opened session or type a prompt to continue it. Keys live only in `~/.hardeep/auth.json` (0600).

## Terminal UI

- **Launch screen:** giant 63-column × 9-row `HAR⋆DEEP` block wordmark, version/tagline, panel input box with route/effort/mode line, shortcut hints and cwd/version edges.
- **Session bar (top):** `◉ HAR⋆DEEP`, conversation title and a mouse-clickable `+ New session` button. `Ctrl+N` creates a session; `Ctrl+K` or `/sessions` opens the manager to search, switch, fork, archive or delete (press `d` for confirmed deletion). The last opened session is reopened on the next launch.
- **Main area:** welcome with the giant logo, route, workspace, tips and keys when empty (lowered slightly from the top-centre), full-width transcript otherwise. Your prompts and AI replies are both left-aligned. Each assistant reply header shows total time, `ttft`, `N in / N out` tokens and `N tk/s`; there is no separate stats box below the reply. The mouse wheel scrolls the conversation.
- **Bottom status bar:** `Shift+Tab <mode>` written in English on the left; `provider/model · effort · ctx [████▒▒▒▒] 50.0% · ? help` on the right, with a bracketed block progress bar (`█` filled teal/red blocks, `░` dithered grey remainder and a one-decimal percentage). `Shift+Tab` cycles `plan → suggest → auto-edit → full-auto`; Tab is not a mode key.
- **Popups:** `/provider`, `/model`, `/context`, sessions, memory, goals, rewind, tasks, agents, workflows, MCP, extensions and prompt templates stay modal panels.
- **Updates:** every launch checks for a newer GitHub release; when available a modal asks `Update now? [y] Update / [n] Later`. CLI: `hardeep update --check`.
- **Palette:** default `abyss` is a black background with teal-green and blue accents: background `#05080d`, panel `#0a111a`, teal `#3ce6c4`, blue `#5aa9ff`, text `#e6f2fb`; user bubbles use dark blue `#0d2238`.

## Providers

| Kind | Protocol | Notes |
| --- | --- | --- |
| `auto` | probes candidates | Default. Tries URL-hinted protocols, then OpenAI-compatible, Anthropic-compatible and Gemini model-list endpoints; saves the first valid answer. |
| `openai-compatible` | Chat Completions | Streaming deltas, tool calls, usage; optional `stream_options` fallback. |
| `anthropic-compatible` | Messages API | `/v1/messages`, `x-api-key`, `anthropic-version`, content blocks, tool_use/tool_result, thinking and cache usage. |
| `deepseek` | DeepSeek official | Chat Completions with explicit thinking toggle, tool-loop `reasoning_content` replay, length/capacity prefix continuation, strict and native web tools, tool deltas, cache hit/miss telemetry and real peak/off-peak USD cost. Appears only after you add it. |
| `gemini` | generateContent | `:generateContent` / `:streamGenerateContent?alt=sse`, inline images, function declarations, usage metadata. |

Add connections with `/provider` in the TUI, onboarding, or `hardeep config`; `hardeep doctor --online` tests the configured route. Onboarding sorts DeepSeek models first and skips embedding/media models by default. Endpoints on `opencode.ai` automatically send `x-opencode-session` from the session id. Resumed sessions whose saved provider/model was removed automatically rebind to the current configured route instead of leaving `/model` or sending broken.

## Tools

**Default pack (`all`, 20):** all core and extended tools are exposed to the model, which invokes them automatically when a task needs them.

**Core (10):** `read_file`, `write_file`, `edit_file`, `glob`, `grep`, `bash`, `task_output`, `task_stop`, `evidence_recall`, `update_plan`

**Extended (10):** `list_dir`, `memory_read`, `memory_write`, `web_search`, `web_fetch`, `skill_read`, `workflow_run`, `agent`, `read_image`, `ocr_document`

The TUI transcript uses compact Tianshu-style tool cards: `✓ Run  cargo test · done 1.4s` headers with `⎿` output bodies, family-colored verbs, colored diff/error lines, collapsed bash and read/search groups (`Ran 3 shell commands`, `Searched 2 patterns · Read 2 files`), and mouse-click expansion for cards and groups. Tool cards are separated by one blank line; the Fetch card hides the duplicate body URL line when it matches the header target. When thinking is enabled the thought row appears immediately as `✶ HAR · Thought ⠋` with an animated spinner and newest reasoning lines, then turns into the completed `✶ HAR · Thought · … · N lines · N chars` summary; thinking summaries expand and collapse inline when clicked (or via `/thinking`), with no click hint printed on the summary line. `Ctrl+Y` cycles the palette. The composer reserves an IME preedit gutter and keeps the hardware cursor parked on the caret (even during blink-off repaints) with terminal autowrap off, so Chinese composition text cannot wrap to an extra line or push the input box border. The composer cursor/IME anchor is shown only while the input box is focused (click it or type to focus; clicking the transcript blurs it); `/compact` and automatic compaction write a centered adaptive `-…compact…-` divider spanning the chat width. The `☰ Tree` conversation index lists only user questions and hugs its wrapped content with one spare row above the footer. The `/context` and `/compact` panel is a concise summary of usage, savings, prompt breakdown, fold count and cost; full diagnostics remain in `hardeep context --json`.

`web_fetch` (v0.7.4) follows Pi's web-access approach: browser-style request headers, per-hop SSRF checks on same-site redirects, bounded retries with capped `Retry-After`, readable Markdown with absolute links, a 15-minute bounded cache, Jina Reader fallback only for failed requests or near-empty scripted HTML shells (small JSON responses and complete small static pages return directly), and explicit human-verification detection without attempting to bypass CAPTCHA/anti-bot checks. See `docs/WEB-FETCH.md`.

`web_search` follows the OpenCode harness search strategy: search and fetch stay separate tools and the model chooses the next step instead of an automatic fetch-to-search fallback. It supports keyless Exa, Firecrawl, Parallel, Tavily and TinyFish integrations (plus Perplexity with `PERPLEXITY_API_KEY`), default `random` selection remembered per session with provider failover and cooldowns, or a pinned provider via `HARDEEP_WEBSEARCH_PROVIDER` (`off` removes the tool). The system prompt teaches the model to search for current information or unknown URLs, fetch known URLs, and search again if a fetch fails. See `docs/WEB-SEARCH.md`.

**Minimal / selective packs:** `--tool-pack core` keeps only the 10 core tools; `--tool-pack core+ocr_document,read_image` enables the core pack plus only the named extended tools (for example to use OCR without paying for all 20 tools).

**MCP (registered only when at least one MCP server is connected):** `mcp_list_resources`, `mcp_read_resource`, plus `mcp__<server>__<tool>` for each discovered remote tool. With no MCP servers configured they cost 0 schema tokens.

Removed as redundant: `git_diff`, `git_status`, `apply_edits`, `delete_file`, `move_file` (use `bash` or the focused file tools). Sandbox, approval modes, deny-over-allow rules and skills remain.

## Pi-compatible packages

```sh
hardeep extension install npm:@example/pack@1.0.0
hardeep extension install git:github.com/example/pack@v1
hardeep extension install ./local-pack
hardeep extension list
hardeep prompt list
```

Packages install under `~/.hardeep/packages` and record in `config.extensions.packages`. A `pi` (or `hardeep`) manifest may declare `extensions`, `prompts`, `themes`, `skills` and `mcpServers`, or conventional directories are discovered. Prompt templates support `$1…$9`, `$ARGUMENTS` and `$@`; themes/JSON overlays and skill dirs load dynamically. See `site/docs.html#extensions`.

## MCP and OCR

```sh
hardeep mcp add docs --command npx --args "-y @example/mcp-server"
hardeep mcp add remote --url https://example.com/mcp
hardeep mcp list
hardeep mcp resources
```

`ocr_document` reads PDFs/images with the PDF text layer (`pdftotext`), native macOS Vision (`PDFKit` + `Vision` via the Swift helper), Linux `pdftoppm` + `tesseract`, or plain text. Missing backends return actionable guidance instead of pretending to work.

## Verification and evaluation

- No simulated benchmark numbers, tables or mock-API end-to-end fixtures are shipped.
- `cargo test --locked` runs the Rust unit, integration and wire tests entirely offline against real code paths: context folds/cache/fallback, protocol conversions + local HTTP provider fixtures, tools/sandbox/tasks, runtime stores/approvals/MCP stdio+HTTP, CLI integration, and full TUI API-configuration flows (auto-detect → fetch models → save → send → persist → resume).
- Real OpenCode Go API was verified during development with the configured key: streaming `deepseek-v4.1-flash` returned `OK` through the Anthropic-compatible adapter with session affinity. No key is stored in this repository.
- DeepSeek-specific optimizations are covered by offline local-HTTP wire tests (`tests/deepseek.rs`): thinking toggles and summary routing, tool-loop `reasoning_content` replay, length continuation on `/beta` with `prefix: true`, capacity retries, incomplete/error finish states, strict/native tools, non-thinking subagents, pricing/cache cost fields and shared stable prefix hashes.
- `web_fetch` has offline coverage for retry policy, redirect rules, Markdown link conversion, cache bounds, human-verification detection, Jina parsing, the thin-HTML fallback guard and a local HTTP retry fixture.
- `web_search` has offline coverage for Exa/Firecrawl/Parallel/Tavily/Perplexity result parsing, MCP SSE/JSON handling, Markdown rendering, provider availability, per-session selection and cooldown policy; live keyless checks verified Exa, Firecrawl and Parallel.
- Real **DeepSeek Harness** comparison runs are still pending the harness being supplied; HarDeep compares itself with DeepSeek Harness only.

## Docs and reviews

- Website: https://chuanhui-zheng.github.io/HarDeep/
- Docs: https://chuanhui-zheng.github.io/HarDeep/docs.html
- Changelog: https://chuanhui-zheng.github.io/HarDeep/changelog.html
- Architecture: `docs/ARCHITECTURE.md` · DeepSeek optimizations: `docs/DEEPSEEK.md` · Web search: `docs/WEB-SEARCH.md` · Web fetch: `docs/WEB-FETCH.md` · Context engine: `docs/CONTEXT-ENGINE.md` · TUI: `docs/TUI.md` · Harness contract: `docs/HARNESS-CONTRACT.md`
- Six dated kernel reviews against DeepSeek Harness: `docs/KERNEL-REVIEWS.md`

## Known limitations

- Public npm registry publication under `hardeep` still needs npm maintainer credentials; GitHub npm install and the release tarball are supported.
- Windows has approval rules but no OS-enforced sandbox backend; Linux sandbox needs `bwrap`; macOS uses Seatbelt.
- OCR needs system backends (`pdftotext`/`tesseract` or macOS Swift toolchain); images can alternatively be inspected with `read_image` on a vision model.
- Pi package extension scripts are discovered and statically indexed for prompts/commands; arbitrary script execution is not embedded in the Rust core.
- No MCP sampling/elicitation, no ACP/app-server daemon, no async subagents yet.

MIT © 2026–2027 Chuanhui Zheng. HarDeep is independent and not affiliated with or endorsed by DeepSeek AI.
