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

## Context Tide order in HarDeep

1. **Frozen spine** — system, instructions, memory snapshot, skills index and
   tool manifest are fixed at session creation.
2. **Reasoning burn** — `reasoning_content` before the latest user message is
   dropped; active-turn reasoning stays for tool continuity.
3. **Duplicate collapse** — repeated tool output ≥160 chars becomes a pointer +
   content-addressed evidence id.
4. **Evidence capsule** — tool results over 2,600 chars become status/counts/key
   lines + an evidence id; `evidence_recall` pages or searches full bytes.
5. **Warm-prefix hold** — cold fold at 68% usable input; with previous cache hit
   ≥35% hold to 76% (critical 86%), target 32% after fold.
6. **Append-only chronicle fold** — old messages become a new chronicle;
   content-addressed summary cache + deterministic extractive fallback; rare
   bounded consolidation when the fold budget is reached.

## Post-review tuning

- Watermarks tuned to cold fold 68 / hold 76 / critical 86 / target 32 with a
  2,600-char capsule threshold and 160-char duplicate threshold.
- Evidence vault stores full bytes under the session; capsule key-line
  extraction prioritizes failures, assertions, verdicts and edges.
- Earlier synthetic benchmark tables and comparison metrics were removed. Real
  DeepSeek Harness runs are pending the harness being supplied; no simulated
  scores are published.

## v0.7.5 update

Append-only chronicle accumulation was replaced with an OpenCode-style rolling
checkpoint. Automatic compaction follows the OpenCode harness keep boundary:
the most recent 15,000 tokens stay verbatim, or only the latest user exchange
when the whole history fits, and one checkpoint is updated from the structured
checkpoint template. Manual `/compact` matches OpenCode's manual
`session.compact` path used by the context panel plugin's Compact button: it
bypasses the automatic threshold and applies the same keep boundary
immediately, so older exchanges fold on short multi-turn sessions while a
single exchange reports `Nothing to compact yet`. Repeated compaction keeps one
checkpoint instead of growing summary history. The 2026-09-30 notes above
remain as the original review record.
