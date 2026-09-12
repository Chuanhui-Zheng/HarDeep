# Review 02 — Provider transport, SSE, retries and summary cache

**Date:** 2026-09-21 · **Reference:** DeepSeek Harness only

## What DeepSeek Harness does well

- Streams reasoning, text and tool-call deltas without buffering the whole
  answer, and keeps tool-call assembly deterministic across chunk boundaries.
- Retries transient provider failures with backoff instead of failing a turn on
  the first 429/5xx.

## Gaps HarDeep's first cut had

- SSE parsing split CRLF across chunk boundaries incorrectly and could lose the
  final event without a trailing blank line.
- A retry after partial output could duplicate streamed text.
- An abort during backoff was not observed until the timer fired.
- Idle streams could hang indefinitely without a watchdog.
- OpenAI-compatible gateways that reject `stream_options` failed all streaming
  requests.
- Summary reuse was based on text equality only, not a content-addressed key.

## Fixes landed in HarDeep

- Incremental SSE parser carrying partial CR, LF, `event:` and `data:` lines;
  handles `[DONE]` and multi-line data.
- Retry only before any output event reaches the caller; after first output a
  broken stream fails loudly. Retry-After (seconds or HTTP date) is honored.
- Abort-aware backoff sleeps, 300 s stream idle watchdog, and one-time
  `stream_options` fallback for compatible gateways.
- Summary cache keyed by SHA-256 of model, prompt version, scope and exact input;
  stored on disk with entry/TTL limits and reused across forks and retries.
- **Protocol expansion (post-review):** Anthropic Messages and Gemini
  generateContent adapters in addition to OpenAI-compatible and DeepSeek
  official; kind `auto` traverses candidate protocols via real model-list calls.
  All adapters normalize usage/cache counters into one ledger shape.
