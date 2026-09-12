# Review 03 — Context compaction and cache economics

**Date:** 2026-09-30 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- Compaction is deterministic and durable: a checkpoint summarizes old history
  so a long session can continue after overflow.
- Tool output pruning is bounded by explicit budgets instead of hoping the model
  notices a giant log.

## Where HarDeep deliberately differs

- A single moving summary baseline sits near the start of history. Rewriting it
  invalidates the cached prefix after it. HarDeep instead **appends** chronicles:
  system spine and earlier chronicles stay byte-identical while the suffix
  changes, preserving DeepSeek's prefix cache across folds.
- Compaction that waits for overflow has already paid for repeated reasoning
  and duplicate tool output. HarDeep removes those at zero model calls first.

