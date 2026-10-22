# Architecture

HarDeep is a pure-Rust Cargo package (`hardeep`, Rust 1.85+). There is no Node.js
runtime dependency and no npm runtime dependency; `npm/` contains only a thin
installer/launcher for the native binary.

## Layers

| Layer | Location | Responsibility |
| --- | --- | --- |
| Core | `src/core.rs` | paths, config/auth/trust, model metadata, glob, errors, utilities. No implicit provider. |
| Provider | `src/provider.rs` | protocol conversion, transport/retry/SSE, usage normalization, content-addressed summary cache, auto-detection, OpenCode session-affinity header. |
| Context | `src/context.rs` | Context Tide: reasoning burn, duplicate collapse, evidence capsules/vault, warm-prefix hold, append-only chronicle folds, summary cache/fallback, token estimation. |
| Tools | `src/tools.rs` | workspace file tools, shell tasks, evidence/plans/memory/web/skills/agents/workflows, multimodal `read_image`, OCR, MCP resource bridge, permissions, sandbox, registry. |
| Runtime | `src/runtime.rs`, `src/host.rs` | host, session runtime turn loop, JSONL session store, checkpoint vault/rewind, approvals, goals, memory, skills, workflows, summary cache. |
| MCP | `src/mcp.rs` | stdio newline JSON-RPC and streamable HTTP MCP manager, tool/resource/prompt discovery and calls. |
| CLI | `src/commands.rs`, `src/main.rs` | TUI launch, `exec`, doctor, blueprint, sessions/rewind/goal/memory/workflow/config/trust, `mcp`, `extension`, `prompt`, `update`. |
| TUI | `src/tui.rs` | cell-buffer screen, key/mouse handling, themes, views, overlays, app state machine, update prompt. |
| Update | `src/update.rs` | GitHub release check and update execution prompt. |
| Website/docs | `site/`, `docs/` | static site, documentation, demo assets. |

## Turn lifecycle

