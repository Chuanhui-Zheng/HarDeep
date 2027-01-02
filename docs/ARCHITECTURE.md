# Architecture

HarDeep is a pure-Rust Cargo package (`hardeep`, Rust 1.85+). There is no Node.js
runtime dependency and no npm runtime dependency; `npm/` contains only a thin
installer/launcher for the native binary.

## Layers

| Layer | Location | Responsibility |
| --- | --- | --- |
| Core | `src/core.rs` | paths, config/auth/trust, model metadata, glob, errors, utilities. No implicit provider. |
| Provider | `src/provider.rs` | protocol conversion, transport/retry/SSE, usage normalization, content-addressed summary cache, auto-detection, OpenCode session-affinity header. |
| Context | `src/context.rs` | Context Tide: reasoning burn, duplicate collapse, evidence capsules/vault, warm-prefix hold, rolling checkpoint compaction with a recent verbatim tail, summary cache/fallback, token estimation. |
| Tools | `src/tools.rs` | workspace file tools, shell tasks, evidence/plans/memory/web/skills/agents/workflows, multimodal `read_image`, OCR, MCP resource bridge, permissions, sandbox, registry. |
| Runtime | `src/runtime.rs`, `src/host.rs` | host, session runtime turn loop, JSONL session store, checkpoint vault/rewind, approvals, goals, memory, skills, workflows, summary cache. |
| MCP | `src/mcp.rs` | stdio newline JSON-RPC and streamable HTTP MCP manager, tool/resource/prompt discovery and calls. |
| CLI | `src/commands.rs`, `src/main.rs` | TUI launch, `exec`, doctor, blueprint, sessions/rewind/goal/memory/workflow/config/trust, `mcp`, `extension`, `prompt`, `update`. |
| TUI | `src/tui.rs` | cell-buffer screen, key/mouse handling, themes, views, overlays, app state machine, update prompt. |
| Update | `src/update.rs` | GitHub release check and update execution prompt. |
| Website/docs | `site/`, `docs/` | static site, documentation, demo assets. |

## Turn lifecycle

1. User submits text plus optional image attachments (`/image` or `--image`).
2. Session runtime appends the user message and runs `ContextEngine::prepare`
   against raw transcript + frozen spine + tool specs.
3. Provider client converts the canonical Chat Completions-style body to the
   resolved protocol (OpenAI/DeepSeek, Anthropic, Gemini) and streams deltas.
4. Assistant text/reasoning/tool calls are persisted. Tool calls execute through
   the registry permission matrix, sandbox and approval flow.
5. `read_image` returns multimodal data URLs; the runtime stores them and
   reports tool events to the TUI.
6. Tool loop repeats until a final answer, abort or error; `turn_end` events and
   totals are persisted. Following Pi, the default has no fixed step cap (the
   turn ends naturally when the model stops calling tools); set
   `exec.maxSteps` to a positive value to opt into a hard safety cap.

## Providers

Provider kinds: `auto`, `openai-compatible`, `anthropic-compatible`, `deepseek`,
`gemini`. A clean config has no providers and no model. `auto` calls the model
list endpoint of candidate protocols (hinted by URL first) and saves the first
valid kind. Keys resolve from CLI flag → environment (`HARDEEP_<ID>_API_KEY` or
kind env) → `auth.json`. All protocols normalize usage to
`{inputTokens, outputTokens, cachedTokens, cacheMissTokens, cacheHitRate,
cacheReported, reasoningTokens}`. Endpoints on `opencode.ai` automatically send
`x-opencode-session` from the session id.

## Tool registry

`ToolRegistry` registers core, extended, MCP and dynamic tools. The `all` pack is
the default so extended tools such as `web_fetch` are available out of the box;
`core` and `core+<tool>,...` remain available for minimal/selective setups. MCP-pack tools are always included. MCP wrappers register as
`mcp__<server>__<tool>` with read risk only when the server marks
`readOnlyHint`. Registry execution enforces the enabled set, JSON object args,
permission matrix and denial/approval flow.

## Persistence

`~/.hardeep/` holds config.json, auth.json (0600), sessions (JSONL +
meta/context/evidence/checkpoints), summary cache, goals.json, memory.jsonl,
workflows, skills, packages and trust.json. Project `.hardeep/` resources load
only when trusted (config limited to theme and toolPack). Full storage reference
is in `site/docs.html#storage`.

## MCP lifecycle

On host creation/reload, MCP servers from config and package manifests start
and discover tools/resources/prompts. Remote tools are registered after
`initialize`; server failures are recorded as warnings. Shutdown closes stdio
transports and stops background tasks.
