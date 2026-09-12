# Kernel reviews — HarDeep vs DeepSeek Harness

HarDeep is original code. After each kernel component was implemented, it was
reviewed against **DeepSeek Harness** and the findings were fixed. No other
harness is used as a comparison baseline. No synthetic benchmark scores are
published; real DeepSeek Harness evaluation runs will be added when the harness
is supplied for testing.

| # | Date | Component | Review |
| --- | --- | --- | --- |
| 01 | 2026-09-19 | Core config, sessions, message/model selection | [01-core.md](kernel-reviews/01-core.md) |
| 02 | 2026-09-21 | Provider transport, SSE, retries, summary cache | [02-provider.md](kernel-reviews/02-provider.md) |
| 03 | 2026-09-30 | Context compaction and cache economics | [03-context.md](kernel-reviews/03-context.md) |
| 04 | 2026-10-12 | Tool pipeline, permissions, sandbox | [04-tools.md](kernel-reviews/04-tools.md) |
| 05 | 2026-11-23 | Host, subagents, approvals, rewind, goals, memory | [05-runtime.md](kernel-reviews/05-runtime.md) |
| 06 | 2026-11-26 | Terminal interface | [06-tui.md](kernel-reviews/06-tui.md) |

Later updates (provider protocols/auto-detection, multimodal/OCR/MCP,
extensions, and the TUI/website redesign) are documented in the site docs and
CHANGELOG; the reviews below record the kernel review rounds.
