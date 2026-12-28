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
  <a href="https://github.com/Chuanhui-Zheng/HarDeep/releases/latest"><img alt="Latest release" src="https://img.shields.io/badge/release-v0.9.0-5de4d0"></a>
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
| **TUI** | Original Rust cell-buffer renderer. Launch screen with a giant `HAR⋆DEEP` block logo, input box, route line and shortcut hints. Main view is full-width with modal popups: top session bar (title + clickable **+ New session**), right-aligned user messages, left-aligned AI replies, mouse-wheel scrolling, per-reply token box (`input N tok · output N tok · N tk/s`), and bottom status bar with English `Shift+Tab <mode>`, `ctx 11k/1M` and a teal/grey context bar. Shift+Tab cycles modes; Tab never changes mode. Every launch checks for updates and asks whether to update now or later. |
| **Context Tide** | Frozen spine, reasoning burn, duplicate collapse, evidence capsules + content-addressed vault (`evidence_recall`), warm-prefix hold, append-only chronicle folds, rare consolidation, persistent disk summary cache, deterministic extractive fallback. |
| **Providers** | `auto` (default, probes the URL), `openai-compatible`, `anthropic-compatible`, `deepseek` official protocol, `gemini`. **No provider or model is created by default**; add DeepSeek yourself if you want it. OpenCode gateway URLs automatically receive `x-opencode-session`; stale saved session routes automatically rebind to the configured route. |
| **Tools** | Curated after [Pi](https://github.com/earendil-works/pi): core pack (14 tools), extended pack (5), MCP resource helpers and auto-registered MCP tools. Sandbox, approvals, skills retained. `git_diff`/`git_status` and redundant batch wrappers removed. |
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
cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.9.0 --locked

# or the shell installer (prebuilt binary, Cargo fallback)
curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh

# or from the GitHub release asset
npm install -g ./hardeep-0.9.0.tgz
```

