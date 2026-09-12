# Review 01 — Core config, sessions and model selection

**Date:** 2026-09-19 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- Session state is durable and survives restarts; a session carries its model
  and workspace context so resuming does not depend on shell history.
- Configuration is explicit and inspectable, with model metadata kept separate
  from credentials.

## Gaps HarDeep's first cut had

- A default vendor was hard-wired into the initial config, which made a fresh
  install appear to have DeepSeek configured even when the user never added it.
- Provider model lists merged built-in presets into user-visible models.
- Configuration keys were not validated consistently between load and save.

## Fixes landed in HarDeep

- **No implicit vendor.** Fresh config has `providers: {}`, `provider: ''`,
  `model: ''`. `resolveSelection` returns `null` until a connection and model
  exist; onboarding and `/provider` ask for a URL, key and kind.
- Provider kinds are `auto` (default), `openai-compatible`,
  `anthropic-compatible`, `deepseek` and `gemini`; `auto` probes the URL.
- Provider/model selection is normalized against what actually exists; a
  removed provider cannot leave a dangling route.
- Validation covers mode, tool pack, context ratios, watermarks, retry count
  and provider references. Secrets are rejected from `config set` and live only
  in `auth.json` (0600).
- Durable JSONL sessions store mode, tool pack, spine, context state, checkpoints
  and totals, supporting resume, fork, rename, archive and delete.
