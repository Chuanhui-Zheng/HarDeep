# DeepSeek-native optimizations

HarDeep treats the DeepSeek protocol as more than an OpenAI-compatible base URL.
This document describes the model-aware request, reasoning, continuation,
prefix-cache and cost behaviour shipped in v0.7.4. DeepSeek capabilities follow
model metadata and protocol adaptation, so they work through the official
`deepseek` provider kind as well as OpenAI-compatible and Anthropic-compatible
gateways that carry DeepSeek models.

## Model capabilities

`src/core.rs` carries per-model capability metadata in addition to context and
output limits:

| Field | Meaning |
| --- | --- |
| `contextWindow`, `maxOutput` | Current DeepSeek models use 1,000,000 context and up to 384,000 output tokens. |
| `reasoning`, `supportsEffort`, `efforts` | Thinking models expose `low`, `high`, `max` and `off`; `off` disables thinking. |
| `supportsThinkingToggle` | Request-level `thinking` object is supported. |
| `reasoningEcho` | `tool-request` (DeepSeek V4), `never` (legacy reasoner/chat) or `always`. |
| `supportsStrictTools` | Strict function schema support on the beta endpoint. |
| `supportsServerTools` | Native `deepseek_web_search` and `deepseek_read_url` tools. |
| `supportsPrefixContinuation` | Beta prefix continuation for interrupted or length-limited responses. |
| `vision`, `deprecated` | Flash models accept images; legacy `deepseek-chat` and `deepseek-reasoner` aliases are marked deprecated. |

Every field can be overridden under `providers.<id>.modelMeta.<model>` or
`models.<model>`. The legacy aliases remain usable for old endpoints but are
not used internally for routing.

## Thinking control and summary routing

DeepSeek thinking is enabled by default, so simply omitting request fields is
not enough to turn it off. DeepSeek chat bodies now include an explicit
`thinking: {"type": "enabled"}` or `{"type": "disabled"}` field when the model
supports the toggle, and `reasoning_effort` is sent only when thinking is on.

Fold summaries, meta-chronicle consolidation and the summarizer client use the
same model with `thinking: {"type": "disabled"}`. Roles listed in
`subagents.nonThinkingRoles` (default: `explorer`, `reviewer`) also route to
thinking-disabled subagent sessions when the model supports it. No legacy model
alias is required.

The Anthropic-compatible adapter forwards DeepSeek `thinking` settings
(`enabled`/`disabled`) and deliberately does **not** forward the OpenAI-shaped
`reasoning_effort` field: Anthropic-compatible gateways reject it for DeepSeek
targets (OpenCode Go answers `400 reasoning_effort: requires a native Anthropic
Messages target`; the same request with only `thinking` returns 200). Historical
`reasoning_content` is converted to `thinking` content blocks and native
`deepseek_web_search` / `deepseek_read_url` tools are mapped to their Anthropic
tool entries. OpenAI-compatible gateways receive the same DeepSeek thinking,
effort, strict tool schemas and native server tools as the official endpoint.
The Gemini-compatible adapter forwards assistant `reasoning_content` as
`thought: true` parts for DeepSeek models.

```json
{
  "subagents": {
    "nonThinkingRoles": ["explorer", "reviewer"]
  }
}
```

## Reasoning replay with tools

DeepSeek requires historical assistant `reasoning_content` to be sent back on
requests that include `tools`. HarDeep's `reasoningEcho: "tool-request"` policy
preserves every assistant reasoning block in the outbound history whenever the
request has tools, and drops it only on tool-free requests (or for legacy
models with `reasoningEcho: "never"`). Generic providers keep the previous
current-turn-only behaviour.

## Finish states and continuation

`finish_reason` is treated as a state machine rather than an informational
field:

- `insufficient_system_resource` before any output is retried with backoff and
  emits a `provider_retry` event with purpose `chat-capacity`.
- `length` and partial `insufficient_system_resource` responses are continued
  for at most two rounds. On routes that support DeepSeek beta features
  (official `deepseek` kind, or an `openai-compatible` connection pointing at
  `api.deepseek.com` / `*.deepseek.com` with a DeepSeek model), continuation
  uses the beta endpoint with `"prefix": true` on the trailing assistant message.
  Third-party OpenAI-compatible gateways, Anthropic-compatible endpoints and
  Gemini fall back to a user `Continue…` turn with no `prefix` field.
- Exhausted continuation or capacity failures finish with status `incomplete`
  and an explicit error instead of silently reporting `completed`.
- `content_filter` finishes with an error.

## Native tools, strict schemas and beta routing

Two provider-level options extend DeepSeek requests:

```json
{
  "providers": {
    "deepseek": {
      "kind": "deepseek",
      "baseUrl": "https://api.deepseek.com",
      "strictTools": true,
      "deepseekServerTools": ["deepseek_web_search", "deepseek_read_url"]
    }
  }
}
```

- `strictTools: true` sets `"strict": true` on function tools, makes every
  object property required and wraps optional properties in an `anyOf` with
  `null` so existing tool schemas stay valid. When the route supports beta
  features, requests that use strict tools or prefix continuation are routed to
  the beta endpoint (`https://api.deepseek.com/beta/chat/completions` for the
  official base, or `<base>/beta/chat/completions` when the configured base is
  not already `/beta`). Third-party OpenAI-compatible gateways keep their
  configured endpoint; prefix continuation there uses the user-turn fallback
  above instead of sending the beta-only `prefix` field.
- `deepseekServerTools` accepts `true` (both tools) or a list of
  `"deepseek_web_search"` / `"deepseek_read_url"` entries. The native tools are
  appended to the request `tools` array; the client does not execute them.

## Tool argument errors and route capabilities

Tool call arguments that fail to parse as JSON, or parse to something other
than an object, are never replaced with `{}`. The tool is not executed: the
call ends as a failed `tool_end` (`argsError` on `tool_start`), and the tool
result sent back to the model reads
`Invalid arguments for tool \`name\`: ... Raw arguments received: <fragment>
The tool was not executed; re-issue the call with a complete, valid JSON object
matching the tool schema.` so the model can repair the call. Empty argument
strings still mean `{}` for tools without parameters.

`route_capabilities(model, protocol, config)` (in `hardeep doctor` as the
**Capabilities** check, and as a one-time warning in the TUI transcript when a
session starts) reports what the current route actually enables:
`thinkingToggle`, `reasoningReplay`, `strictTools`, `serverTools`,
`prefixContinuation` (`native`, `user-turn` or `none`) and a `degraded` list.
On a first-party DeepSeek route it is clean; on a third-party gateway the
typical entry is `prefix continuation falls back to a user "Continue" turn
(native prefix needs the first-party DeepSeek beta endpoint)`. Configured
`strictTools` on a non-beta endpoint, configured server tools that the
protocol drops, and a thinking toggle the protocol cannot encode are reported
the same way.

## Prefix-cache-friendly prompts

DeepSeek's prefix cache only helps when the serialized request prefix matches
from token zero. `build_system_prompt` therefore places the stable material
first — operating contract, context-economy rules, project instructions,
memory snapshot and skill index — and puts workspace path, trust state, approval
mode and role/subagent identity at the end. Tool schemas come from a sorted
`BTreeMap`, so their byte order is deterministic.

`request_start` events and Context Tide ledgers include `prefixHash` and
`stablePrefixHash`. Parent and subagent sessions share the stable prefix hash
when they use the same workspace, instructions, memory and tool pack.

## Pricing and cost-aware Context Tide

Built-in DeepSeek pricing is per million tokens in USD with separate off-peak
and peak tiers (UTC Monday–Friday, 01:00–04:00 and 06:00–10:00):

| Model | Off-peak hit / miss / output | Peak hit / miss / output |
| --- | --- | --- |
| `deepseek-flash`, `deepseek-v4.1-flash` | $0.003 / $0.15 / $0.60 | $0.006 / $0.30 / $1.20 |
| `deepseek-v4-pro` | $0.022 / $0.66 / $1.98 | $0.044 / $1.32 / $3.96 |

Override or add pricing in config:

```json
{
  "pricing": {
    "models": {
      "deepseek-flash": {
        "inputHit": 0.003,
        "inputMiss": 0.15,
        "output": 0.60,
        "peak": { "inputHit": 0.006, "inputMiss": 0.30, "output": 1.20 },
        "currency": "USD"
      }
    }
  }
}
```

Every response computes a cost breakdown from real usage fields
(`prompt_cache_hit_tokens` / `prompt_cache_miss_tokens` on DeepSeek,
`prompt_tokens_details.cached_tokens` on OpenAI-compatible, and
`cache_read_input_tokens` / `cache_creation_input_tokens` on
Anthropic-compatible, where everything outside the cache read is counted as a
miss), the active peak/off-peak tier, and the configured price. Cache savings
are `hit_tokens × (miss − hit)` — what the hit tokens would have cost as
misses. Totals persist under `meta.totals` (`costUsd`, `cacheSavedUsd`),
per-reply stats include `costUsd` and `cacheSavedUsd`, `assistant_message`
carries a `cost` object, and `turn_end` carries turn totals. Aggregated usage
keeps `cacheReported` and recomputes `cacheHitRate` from summed cached/input
tokens; Anthropic-compatible gateways that report
`usage.opencode.tokens.reasoning` (OpenCode Go) surface it as `reasoningTokens`.
The Context Tide ledger includes `lastRequestCostUsd`,
`lastCacheSavedUsd`, `pricingPeriod`, `foldBreakevenHit`, `prefixHash` and
`stablePrefixHash`.

Token estimates self-calibrate online. After each response the engine compares
the real `usage.prompt_tokens` with the estimate that was sent for that request
(continuation and capacity-retry rounds are skipped because their body adds a
prefill the estimate does not count), adopts the first sample directly and
smooths later samples with an EMA (35% weight, clamped to 0.5×–2.0×). The
rolling factor lives in the session context state (`tokenScale`,
`tokenScaleSamples`) and is applied to every component estimate, so ratios, fold
budgets, warm-hold break-even inputs and `safe_max_tokens` headroom follow the
provider's real tokenizer. `hardeep context` prints it as
`token calibration: 0.982× estimate from N usage sample(s)` and the ledger
exposes `tokenScale` / `tokenScaleSamples` once a sample exists.

The warm-prefix hold gate uses `foldBreakevenHit`: the cache hit rate at which
holding the current prefix is no cheaper than folding to the target ratio plus
a summary call. The calculation uses the model's real cache-hit and miss prices,
summary output budget and context window. Models without known pricing keep the
legacy 0.35 default.

## Verification

`tests/deepseek.rs` runs local HTTP wire fixtures that assert request bodies and
URLs: thinking enabled/disabled, summary routing, reasoning replay with tool
calls, length continuation through `/beta` with `prefix: true`, capacity retry
and incomplete states, strict schemas, native server tools and non-thinking
explorer subagents. Gateway tests cover DeepSeek capabilities through
OpenAI-compatible gateways, including the user-turn continuation fallback with
no `prefix` field on non-beta routes. `tests/provider_wire.rs` covers the
Anthropic adapter forwarding `thinking`, reasoning blocks and native tools
while never forwarding the OpenAI-only `reasoning_effort` field, and the Gemini
adapter forwarding DeepSeek reasoning parts.
Pricing, peak windows, capability metadata, break-even thresholds and
prompt-prefix sharing have dedicated tests. `tests/core_context.rs` covers the
token calibration factor (direct first sample, EMA smoothing, implausible
readings ignored, state round-trip and 1.0 default for old files);
`tests/deepseek.rs` covers malformed and non-object tool arguments being
returned to the model as repairable tool errors; and `tests/host.rs` /
`tests/tui.rs` cover the route capability report, the doctor check and the
one-time TUI degradation notice.

No live DeepSeek API comparison benchmark is published here; real runs remain
opt-in through `HARDEEP_LIVE_TEST=1` with a configured key.
