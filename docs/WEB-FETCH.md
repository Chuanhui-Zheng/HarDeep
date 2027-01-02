# web_fetch

`web_fetch` is HarDeep's read-only network tool. It fetches a public HTTP(S)
URL and returns readable Markdown/text with source metadata. The design follows
the Pi web-access approach: behave like a normal browser for a single request,
keep the useful content, keep failures explicit, and fall back to a reader
service for pages the direct request cannot read.

## Direct fetch

- Accepts public `http`/`https` URLs only; rejects embedded credentials,
  localhost/private hostnames, private/loopback/link-local addresses and URLs
  longer than 2,048 characters.
- Resolves the hostname and refuses the request when any resolved address is
  private. The same check runs again on every redirect hop.
- Sends normal browser-style headers (`User-Agent`, `Accept`,
  `Accept-Language`, `Sec-Fetch-*`) without cookies or credentials.
- Uses a per-call total timeout (30s from the tool) with cancellation of the
  whole operation, including redirects, retries and fallback.
- Limits response bodies to 5 MiB and rejects unsupported binary content types.

## Redirects, retries, and cache

- Follows same-site redirects only, up to 10 hops, with `www.` normalization
  and same effective port. `http` to `https` on the same host is allowed;
  `https` to `http`, cross-host and cross-port redirects are not followed.
- Cross-site redirects return a clear `REDIRECT DETECTED` notice with the
  original URL, redirect URL and status so the model can decide whether to call
  `web_fetch` again. Redirect targets are never followed implicitly.
- Retries `429`, `502`, `503` and `504` at most twice with short bounded
  backoff (250ms then 500ms, or a capped `Retry-After`, maximum 10s per wait).
  A refusal such as `403` or `404` is not retried. Transport connect/timeout
  errors get the same two-attempt cap. The whole call still obeys the total
  timeout, so a bad URL cannot block for minutes.
- Caches successful pages in memory for 15 minutes (up to 32 entries / 16 MiB),
  keyed by URL without the fragment. Cache hits need no network request and
  report their age. Errors, redirects and verification pages are never cached.

## Readable content

- HTML is converted to Markdown-ish text: scripts, styles, comments, SVG,
  templates and iframes are removed; headings, paragraphs, lists, blockquotes,
  pre blocks and line breaks are preserved.
- Links become absolute Markdown links `[label](https://...)` resolved against
  the final URL, so the model can follow real targets instead of guessing paths.
- Every response starts with `URL`, `Status`, `Content-Type`, `Via` and
  `Cache` metadata; output is truncated to the requested `max_chars` (default
  12,000, range 1,000-30,000).

## Fallback and human verification

When the direct request fails (transport error, HTTP 4xx/5xx other than 404/410,
binary content) or returns a near-empty scripted HTML shell (under 80 visible
characters and containing a `<script>` tag), `web_fetch` can fall back to
Jina Reader (`https://r.jina.ai/<url>`, no API key required). Small JSON
responses and complete small HTML pages such as example.com are returned
directly without a reader round-trip, so uncached fetches of those pages stay
in the 1-2 second range instead of waiting on a reader timeout. Set
`HARDEEP_WEB_FETCH_NO_JINA=1` (or the Pi-compatible `WEB_FETCH_NO_JINA=1`) to
disable the fallback; `JINA_API_KEY` is forwarded as a bearer token when set.

A **human verification** page is an anti-bot interstitial such as Cloudflare's
`Just a moment...` / `challenge-platform` check or a CAPTCHA. HarDeep detects
these pages on direct responses and on Jina Reader fallback results, and never
retries or tries to bypass them: retrying or disguising automation would not be
honest, and solving CAPTCHAs needs a real person.
Instead it reports why the page could not be read, avoids caching the
challenge, and asks the user to open the URL in a regular browser (or use a
browser MCP server) and paste the content. If an allowed reader fallback such
as Jina Reader can still return the page, that result is labelled `Via: jina`;
otherwise the model gets an explicit human-verification error instead of
pretending the page is intact.

## Relationship to web_search

`web_fetch` does not automatically fall back to `web_search` when a request
fails. The failure is returned to the model, which can decide to call
`web_search` to find an alternative source. The Jina Reader fallback above is a
page-content extraction fallback for `web_fetch` itself, not a search. See
`docs/WEB-SEARCH.md` for the search tool and its OpenCode-style strategy.

## Verification

Offline tests cover the retry policy, redirect rules, Markdown link
conversion, failure hints, cache bounds/keying, verification detection, Jina
Markdown parsing, the thin-HTML fallback guard and a local HTTP retry fixture. `web_fetch` never needs a
real network call during `cargo test --locked`.
