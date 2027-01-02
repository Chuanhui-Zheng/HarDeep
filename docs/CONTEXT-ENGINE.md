# Context Engine — Context Tide

`src/context.rs` converts a raw session transcript into provider-ready
messages and a ledger without mutating the stored transcript.

## Pipeline (per request)

1. **Spine**: system prompt/memory/tools are frozen at session creation.
2. **Reasoning burn**: `reasoning_content` on assistant messages before the
   last user message is removed from the outbound copy. DeepSeek V4 models set
   `reasoningEcho: "tool-request"`, which preserves every historical assistant
   reasoning block whenever the request carries tools (DeepSeek requires it) and
   drops it on tool-free requests. Legacy DeepSeek aliases use `never`.
3. **Duplicate collapse**: tool content ≥ `duplicateChars` (160) is hashed
   (SHA-256); a repeat becomes a pointer to the first index + `ev_` id.
4. **Evidence capsule**: tool content > `capsuleChars` (2,600) is replaced by a
   capsule (status, counts, key lines, evidence id). Full bytes are stored in
   the evidence vault (`EvidenceStore`) and retrieved with `evidence_recall`
   (page or regex search). `evidence_recall` results are not replaced.
5. **Warm-prefix hold**: compute ratio against usable input. At `compactAt`
   (0.68) a cold cache folds; when the previous request's cache hit is at or
   above the break-even threshold, hold up to `compactAt + deferGrowth` (0.76),
   capped by `criticalAt` (0.86), then fold to `target` (0.32). The threshold
   is 0.35 for models without known pricing; for DeepSeek models it is computed
   from the model's cache-hit/miss/output prices, summary output budget and
   context window (`foldBreakevenHit` in the ledger). If the provider does not
   report cache usage, hold is off.
6. **Append-only chronicle fold**: fold a balanced prefix into a chronicle.
   Earlier chronicles remain unchanged in front of the new one. Summary calls
   are content-addressed via `make_summary_cache_key` (model + prompt version +
   scope + input), stored on disk by `SummaryCache`; failures use deterministic
   `extractive_fold`. Rare meta consolidation merges chronicles when fold budget
   (`foldBudgetRatio` 0.32 or `maxFolds` 24) is exceeded.
7. **Ledger**: exposes used/raw tokens, breakdown, counts, savings, folds,
   summary cache stats, waterfall thresholds, watermark, cache hit rate,
   `foldBreakevenHit`, prefix hashes and cumulative totals for `/context`,
   `context --json`, the TUI bottom status bar (`ctx [████▒▒▒▒] 50.0%`) and
   transcript notices. When pricing is known it also records
   `lastRequestCostUsd`, `lastCacheSavedUsd` and `pricingPeriod` from the real
   usage and peak/off-peak tier (`src/provider.rs`).

## Defaults (`src/core.rs`)

| Setting | Default |
| --- | --- |
| compactAt / deferGrowth / criticalAt / target | 0.68 / 0.08 / 0.86 / 0.32 |
| capsuleChars / duplicateChars | 2600 / 160 |
| foldMinMessages / foldMaxChars | 4 / 64000 |
| summaryMaxTokens / maxFolds / foldBudgetRatio | 1200 / 24 / 0.32 |
| cacheAware / preserveRecentRatio | true / 0.16 |

## Notes

- Token counts are deterministic heuristic estimates (ASCII 0.3 + non-ASCII
  0.62 tokens per char); no tokenizer dependency.
- Multimodal user messages keep their content array in the wire copy; synthetic
  image messages from `read_image` are ordinary messages and estimate by JSON
  content size.
- The bottom status bar shows compact context usage such as `ctx [████▒▒▒▒] 50.0%`; the
  complete ledger is available with `/context` or `hardeep context --json`.
