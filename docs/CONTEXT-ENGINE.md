# Context Engine — Context Tide

`src/context.rs` converts a raw session transcript into provider-ready
messages and a ledger without mutating the stored transcript.

## Pipeline (per request)

1. **Spine**: system prompt/memory/tools are frozen at session creation.
2. **Reasoning burn**: `reasoning_content` on assistant messages before the
   last user message is removed from the outbound copy.
3. **Duplicate collapse**: tool content ≥ `duplicateChars` (160) is hashed
   (SHA-256); a repeat becomes a pointer to the first index + `ev_` id.
4. **Evidence capsule**: tool content > `capsuleChars` (2,600) is replaced by a
   capsule (status, counts, key lines, evidence id). Full bytes are stored in
   the evidence vault (`EvidenceStore`) and retrieved with `evidence_recall`
   (page or regex search).
5. **Warm-prefix hold**: compute ratio against usable input. At `compactAt`
   (0.68) a cold cache folds; with previous cache hit ≥ 0.35 hold to
   `compactAt + deferGrowth` (0.76), capped by `criticalAt` (0.86), then fold to
   `target` (0.32). If the provider does not report cache usage, hold is off.
6. **Append-only chronicle fold**: fold a balanced prefix into a chronicle.
   Earlier chronicles remain unchanged in front of the new one. Summary calls
   are content-addressed via `make_summary_cache_key` (model + prompt version +
   scope + input), stored on disk by `SummaryCache`; failures use deterministic
   `extractive_fold`. Rare meta consolidation merges chronicles when fold budget
   (`foldBudgetRatio` 0.32 or `maxFolds` 24) is exceeded.
7. **Ledger**: exposes used/raw tokens, breakdown, counts, savings, folds,
   summary cache stats, waterfall thresholds, watermark, cache hit rate and
   cumulative totals for `/context`, `context --json`, the TUI bottom status
