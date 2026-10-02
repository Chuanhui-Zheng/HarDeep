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

## Fixes landed in HarDeep

- Symlink-aware `resolveInsideWorkspace` resolves the nearest existing real
  path and rejects escapes; workspace-root mutation is refused for delete.
- Process-group teardown on timeout/abort; checkpoints capture pre-images before
  writes for journaled rewind; background tasks have outputs and stop controls.
- Pure permission matrix across `plan → suggest → auto-edit → full-auto`; rules
  support allow/deny patterns with **deny-over-allow and first-match rules**;
  untrusted workspaces are a hard plan ceiling.
- Seatbelt (macOS) and bubblewrap (Linux) wrappers enforce workspace-write and
  network-off by default; doctor probes the backend.
- `web_fetch` rejects blocked hostnames/private/loopback/link-local addresses
  and re-validates every redirect hop.

## Toolset curation (post-review, Pi reference)

Following the Pi tool model, HarDeep kept focused primitives and removed
redundant wrappers (`git_diff`, `git_status`, `apply_edits`, `delete_file`,
`move_file`); git and bulk file work go through `bash`. Kept DeepSeek context
optimizers (`evidence_recall`, `update_plan`, `memory_write`), sandbox,
approvals and skills. Added `read_image`, `ocr_document`, MCP resource tools,
auto-registered MCP tools, extension tools and Pi-compatible packages.
