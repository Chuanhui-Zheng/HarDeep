# Review 05 — Host, subagents, approvals, rewind, goals and memory

**Date:** 2026-11-23 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- Session lifecycle is explicit: a host owns state, the turn loop is
  observable, and a failed turn does not corrupt the transcript.
- Subagent/workflow work is bounded rather than unlimited recursion.

