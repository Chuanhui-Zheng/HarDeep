# web_search

`web_search` is HarDeep's read-only web discovery tool. It follows the OpenCode
harness's search strategy: search and fetch are separate tools exposed to the
model, the model chooses the next step after seeing each result, and there is
no hidden automatic fallback from a failed fetch to a search.

## Strategy

- `web_search` finds sources for current information beyond the model's
  knowledge cutoff, recent releases/events, and URLs the model does not know.
- `web_fetch` reads one known URL as readable Markdown/text.
- Both tools are independent: `web_search` returns titles, URLs, publication
  dates and snippets; `web_fetch` retrieves page content. A search result is
  not fetched automatically; the model decides whether to call `web_fetch`.
- Failures are returned honestly to the model instead of being hidden. If
  `web_fetch` fails or is blocked, the model can call `web_search` again to
  find another source, but the runtime does not silently substitute one tool
  for the other.
- The system prompt includes a short `## Web research` section with this
  strategy when the active tool pack exposes the web tools.

## Providers and selection

HarDeep mirrors OpenCode's search provider set and selection rules:

| Provider | ID | Credential |
| --- | --- | --- |
| Exa | `exa` | optional `EXA_API_KEY`; keyless mode works without a key |
| Firecrawl | `firecrawl` | optional `FIRECRAWL_API_KEY`; keyless mode works without a key |
| Parallel | `parallel` | optional `PARALLEL_API_KEY`; keyless mode works without a key |
| Tavily | `tavily` | optional `TAVILY_API_KEY`; keyless mode works without a key |
| TinyFish | `tinyfish` | optional `TINYFISH_API_KEY`; keyless mode works without a key |
| Perplexity | `perplexity` | requires `PERPLEXITY_API_KEY` |

Selection is configured with `HARDEEP_WEBSEARCH_PROVIDER` (or
`WEBSEARCH_PROVIDER`):

- unset / `random` (default): choose available providers randomly and remember
  the chosen provider for the session. If a provider fails, retry with another
  available provider and remember the new one for the session.
- `exa`, `firecrawl`, `parallel`, `tavily`, `tinyfish`, `perplexity`: pin that
  provider. A pinned provider never fails over automatically.
- `off`, `false`, `disabled`, `none` or `0`: do not expose `web_search`.

Mirroring OpenCode's failover limits:

- `429` rate limits put the provider in cooldown for its `Retry-After` value
  (60 seconds when absent).
- `402`/`432` quota/payment responses and MCP search-tool errors put the
  provider in cooldown for 15 minutes.
- Other failures are skipped for the current call in random mode.
- If every provider is cooling down, the search fails immediately with
  `All web search providers are cooling down; try again later.`
- A pinned provider is always attempted and its errors are returned directly.

## Output and errors

Each successful response is Markdown with a provider header and up to eight
results:

```text
Web search results via Exa (exa):

## [Title](https://example.com/)
Published: 2026-01-02
Snippet text...
```

- Empty result sets return `No search results found. Please try a different
  query.` (the same guidance as OpenCode).
- `429` returns `Web search rate limited (HTTP 429)`; `401` returns `Web search
  authentication failed (HTTP 401)`; other HTTP failures report the status.
- MCP protocol/tool errors are surfaced as `Web search failed: <reason>`.
- Requests time out after 25 seconds per provider attempt.

## Relationship to web_fetch

`web_fetch` (see `docs/WEB-FETCH.md`) keeps its own content-extraction reader
fallback (Jina Reader) for pages that cannot be read directly. That is a
page-reading fallback, not a search: it never calls `web_search`, and
`web_search` never calls `web_fetch`. The model sees both tools and chooses the
strategy described above.

## Verification

Offline tests cover Exa/Firecrawl/Parallel/Tavily/Perplexity result parsing,
MCP SSE/JSON response parsing, Markdown rendering, no-result text, provider
availability, per-session selection, cooldown calculation and registry exposure.
Live keyless checks during development covered Exa, Firecrawl and Parallel.
