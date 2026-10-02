# Review 04 — Tool pipeline, permissions and sandbox

**Date:** 2026-10-12 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- Tool execution is bounded by workspace paths and turns risky effects into
  explicit decisions rather than implicit trust.
- Shell execution has a real timeout and output cap.

## Gaps HarDeep's first cut had

- Path checks allowed symlinked parents that escaped the workspace.
- Shell child processes could survive a timeout as orphans.
- Approval rules were allow-only with no clear precedence when allow and deny
  matched the same call.
- `web_fetch` accepted localhost/private addresses through redirects.

