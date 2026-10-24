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

