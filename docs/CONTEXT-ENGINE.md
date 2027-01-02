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
   (page or regex search).
5. **Warm-prefix hold**: compute ratio against usable input. Automatic
   compaction triggers when input reaches `compactAtTokens` (default 800,000
   tokens; capped to 80% of the model window so smaller windows still compact
   before overflow). Setting `compactAtTokens` to 0 falls back to the legacy
   `compactAt` ratio (0.68). When the previous request's cache hit is at or
   above the break-even threshold, cold-cache folding can be held up to
   `compactAt + deferGrowth` (0.76), capped by `criticalAt` (0.86). The threshold
   is 0.35 for models without known pricing; for DeepSeek models it is computed
   from the model's cache-hit/miss/output prices, summary output budget and
   context window (`foldBreakevenHit` in the ledger). If the provider does not
   report cache usage, hold is off.
6. **Rolling checkpoint (OpenCode-style)**: compaction keeps the most recent
   `15,000` tokens verbatim and rewrites one rolling checkpoint instead of
   accumulating chronicles. The keep boundary follows OpenCode: walk backward
   within 15k tokens; when the whole remaining history fits inside that budget,
   keep only the latest user exchange and summarize everything before it. A
   single exchange with nothing older is `Nothing to compact yet`.
   - **Automatic compaction** follows the OpenCode harness strategy: it triggers
     when input reaches `compactAtTokens` (default 800,000, capped to 80% of the
     model window; `0` falls back to the `compactAt` ratio), writes the rolling
     checkpoint once, and restarts from the compacted context.
   - **Manual `/compact`** follows OpenCode's manual `session.compact` path used
     by the context panel plugin's Compact button: it bypasses the automatic
     threshold and applies the same 15k keep boundary immediately, so clicking
     `/compact` on a short multi-turn session still folds older exchanges into
     the checkpoint while keeping only the latest exchange. Repeated compaction
     keeps one checkpoint and never accumulates folds.
   The summary prompt uses a structured checkpoint template (Objective,
   Requirements, Decisions, Work State, Next Move, Relevant Files, Important
   Context) and updates the previous checkpoint when one exists. Summary calls
   are content-addressed via `make_summary_cache_key` (model + prompt version +
   scope + input), stored on disk by `SummaryCache`; failures use deterministic
   `extractive_fold`.
   - **Summary input (Pi-style)**: every message in the fold range is serialized
     into the summary request. When the input is over budget, each message body is
     shortened in place (tool results are capped at 2,000 characters with a
     truncation marker) rather than dropping a suffix of messages. No message
     removed from live context is left out of the checkpoint prompt.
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
| compactAtTokens (auto compact) / compactAt fallback | 800000 (capped to 80% window) / 0.68 |
| deferGrowth / criticalAt / target | 0.08 / 0.86 / 0.32 |
| capsuleChars / duplicateChars | 2600 / 160 |
| foldMinMessages / foldMaxChars | 4 / 64000 |
| summaryMaxTokens / maxFolds / foldBudgetRatio | 1200 / 24 / 0.32 |
| cacheAware | true (recent tail keep budget is fixed at 15,000 tokens; legacy preserveRecentRatio is accepted but not used for the OpenCode keep boundary) |

## Notes

- Token counts are deterministic heuristic estimates (ASCII 0.3 + non-ASCII
  0.62 tokens per char); no tokenizer dependency.
- Multimodal user messages keep their content array in the wire copy; synthetic
  image messages from `read_image` are ordinary messages and estimate by JSON
  content size.
- The bottom status bar shows compact context usage such as `ctx [████▒▒▒▒] 50.0%`; the
  complete ledger is available with `/context` or `hardeep context --json`.
