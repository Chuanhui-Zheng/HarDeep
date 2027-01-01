# Harness contract

Stable surfaces other tools can rely on.

## CLI exit codes

`0` success/completed · `1` run failure, verifier failure or doctor blocking
failure · `2` CLI usage/config error · `3` goal still active after auto limits ·
`130` interrupted.

## `hardeep exec --jsonl`

One JSON object per line. Core event types:

- `session_created`, `session_resumed`
- `turn_start`, `user_message` (includes `text`, `images`), `turn_end`
- `context` (ledger), `request_start`
- `reasoning_delta`, `text_delta`, `tool_call_preview`
- `assistant_message`, `usage`
- `tool_start`, `tool_result`
- `compaction`, `compaction_start`, `provider_retry`, `warning`, `error`, `aborted`
- `goal_update`, `verifier`
- final `exec_result` with `sessionId`, `status`, `exitCode`, `text`, `error`,
  `note`, `goal`, `verifier`, `usage`.

Additional events: `files_changed`, `plan_update`, `image_attached` via message
stores, `mcp_connected`, `subagent_start`/`subagent_end`, `rewind`.

## `hardeep blueprint --json`

Deterministic, read-only: provider route (or `configured: false`), context
thresholds/caps/tiers, tool pack names/counts/schema token estimates, approval
mode/rules, sandbox backend availability, enabled models, subagent/goal limits.

## `hardeep doctor [--online] [--json]`

Checks: runtime (Rust), harness, storage, workspace, trust, config, provider/endpoint,
api-key (masked+source), model route/window, extensions, mcp, sandbox probe,
summary cache, workflows, tool packs, mode; `--online` calls `/models` through
the resolved protocol. Exit 1 if any check fails.

## Config keys (dotted)

`provider`, `model`, `reasoningEffort`, `mode`, `theme`, `toolPack`, `providers.*`,
`context.*`, `providerRuntime.*`, `sandbox.*`, `approval.rules`, `exec.*`,
`goals.*`, `subagents.maxDepth`, `cache.*`, `tui.reduceMotion`, `mcp.servers.*`,
`extensions.enabled`, `extensions.packages`, `multimodal.*`. Secrets are refused
by `config set`.

## Extension / package API

Pi-compatible packages are installed under `~/.hardeep/packages` and indexed from `pi`/`hardeep` manifests or conventional `extensions/ prompts/ themes/ skills/` directories. Extension contract names stay compatible (`registerTool`/`overrideTool`, `registerCommand`, `registerPrompt`, `registerTheme`, `registerMcpServer`, hooks); in this Rust release static command/prompt declarations and manifests are indexed without executing arbitrary scripts. Prompt templates support `$1…$9`, `$ARGUMENTS` and `$@`; themes JSON overlays are loaded into the theme map; skill directories load on demand; static extension command/prompt declarations are indexed. See `site/install.html and docs/HARNESS-CONTRACT.md`.

## MCP

Stdio JSON-RPC (newline-delimited, also parses Content-Length frames) and
streamable HTTP. Methods used: `initialize`, `notifications/initialized`,
`tools/list`, `tools/call`, `resources/list`, `resources/read`,
`resources/templates/list`, `prompts/list`. Remote tools register as
`mcp__<server>__<tool>`; resources use `mcp_list_resources` /
`mcp_read_resource`.
