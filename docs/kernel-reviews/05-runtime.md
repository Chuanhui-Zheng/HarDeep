# Review 05 — Host, subagents, approvals, rewind, goals and memory

**Date:** 2026-11-23 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- Session lifecycle is explicit: a host owns state, the turn loop is
  observable, and a failed turn does not corrupt the transcript.
- Subagent/workflow work is bounded rather than unlimited recursion.

## Gaps HarDeep's first cut had

- A subagent could inherit a wider approval mode than its parent.
- Interrupted tool loops could leave an assistant tool call without a matching
  tool result, breaking later provider requests.
- Rewind restored files without a rollback journal when a mid-restore failure
  occurred.
- Goal continuation could loop without a turn/token budget.

## Fixes landed in HarDeep

- Subagent roles: `explorer`/`reviewer` are forced read-only plan; `general`
  inherits the parent ceiling and descendants; depth and max-step limits apply.
- Aborted turns write synthetic skipped tool results for orphaned calls.
- Rewind previews affected files/messages, writes transcript and file backups
  first, restores in reverse checkpoint order and rolls back on failure; context
  state resets.
- Goals persist per session with max auto-turns and optional token budget;
  `GOAL_COMPLETE`/`GOAL_BLOCKED` markers close them; repeated auto-continues are
  guarded.
- Memory is append-only JSONL; project memory requires trust; new sessions get a
  bounded snapshot while live spines stay frozen.
- Extensions add lifecycle hooks (`tool_call`, `tool_result`,
  `before_provider_request`, `turn_start`, `turn_end`, `agent_end`, etc.) and
  can register/override tools, commands and TUI surfaces.
- MCP manager lifecycle is owned by the host: connect on reload, register remote
  tools with permission risk, expose resources, and close transports on reload
  or shutdown.
