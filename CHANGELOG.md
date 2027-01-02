# Changelog

All notable changes to HarDeep. Releases are grouped into 23 milestones from the first commit on 2026-09-12 through **v0.7.6** on 2027-01-03.

## v0.7.6 — 2027-01-03

Runtime hardening and Pi-aligned cancellation, overflow recovery, multimodal tool history, steering and session branching.

### Cancellation and tool-call integrity

User aborts now reach every running part of a turn immediately. `ToolContext` carries the session cancel flag into `bash`, `web_fetch`, `web_search`, `task_output`, MCP calls, subagents and workflows, and the runtime mirrors an external cancellation flag (TUI Ctrl+C, subagents, API callers) into its own flag and watches it while the provider stream is running. `bash` runs in its own process group; timeout or cancellation sends `SIGKILL` to the whole group and then waits for the shell, so background children cannot outlive the turn. Partial stdout/stderr is kept and returned with explicit `exit 124` (timeout) or `exit 130` (cancel) and an `[output truncated after N characters]` marker when capped.

Interrupted tool batches can no longer poison later requests. `SessionRuntime::fill_missing_tool_results()` runs at the end of every turn and writes a synthetic `Error: tool call ... was interrupted before a result was recorded` tool result for any tool call that was not executed, including when a multi-tool batch is aborted halfway through. Before every provider request, `repair_tool_history()` also enforces the same pairing rule and drops orphan tool messages, so a dangling `tool_call_id` can never make the next API request fail with 400. When an aborted or failed turn has queued follow-ups, the TUI returns them to the composer instead of auto-running the next turn.

### Context overflow recovery and oversized messages

Provider context-overflow errors are now classified across 400/413/422 responses, including `context_length_exceeded`, `maximum context length`, `prompt is too long`, `request too large`, `too many tokens` and related phrasings. On overflow, the runtime emits a `provider_retry` event with purpose `context-overflow-recovery`, force-folds older history with a zero keep budget (after consolidation when needed), rebuilds the request body and retries with a bounded cap; if compaction itself fails, the turn ends with an actionable error instead of looping.

`choose_opencode_keep_cut()` no longer gives up when the newest message alone exceeds the keep budget: for an oversized user/assistant message it keeps the newest message and folds everything older, while a tool result keeps its whole user exchange. Oversized user and assistant strings are capped to a prefix/suffix window with a clear `[message truncated from N chars; full text stored as ev_...]` notice and an `evidence_recall` hint, and the complete original text is stored in the EvidenceStore. The context engine now records capsule counts and saved tokens for these caps, and the local-provider integration suite covers an overflow error followed by a successful compact-and-retry turn.

### Multimodal history and provider-specific state

Anthropic `tool_result` blocks are now content arrays that preserve text, base64 images and PDF documents instead of flattening the tool result to plain text. Gemini `functionResponse` parts keep their text payload and carry tool images/files as sibling `inlineData`/`fileData` parts in the same user turn. `Message` and `ToolCall` gain an optional `thought_signature` field: Gemini stream and non-stream responses persist text and function-call thought signatures, and `to_gemini_request()` echoes them back on the matching assistant text or `functionCall` part. OpenAI-compatible endpoints strip these Gemini-only fields before sending, while Anthropic and Gemini paths keep them. MCP tool results now preserve images as `ToolOutput::Multimodal` with data URLs, retain `structuredContent`, flatten resource links/blobs with clear notes, honor cancellation, and cap text output at 200,000 characters.

### Subagent routing, rewind and fork statistics, bash and web_fetch

Subagents and workflows inherit the parent session's active provider/model/effort/base URL selection instead of silently falling back to the global default; standalone invocations still resolve the configured default, and non-thinking roles still disable thinking on the inherited route. Rewind now subtracts the removed turns from `totals` (input/output/cached/miss tokens, requests and USD cost/savings), drops their `turnStats` and `assistantStats` entries, resets `lastRequestUsage`/`lastUsage`, and persists the corrected metadata. `SessionStore::fork_at_turn()` and `Host::fork_runtime_at()` can fork a session right before a chosen user turn: the copy keeps the truncated transcript, drops stale compaction state for partial forks, recalculates totals/stat entries for the kept turns, preserves the `forked_from` link and never modifies the original; `hardeep sessions fork --at <turn>` exposes it on the CLI.

`run_shell_command()` now collects stdout/stderr concurrently while waiting on child, deadline and cancel signals, so timeout/cancel paths keep partial output and kill the whole process group. `web_fetch` follows safe cross-host redirects (shorteners, CDNs, www/non-www) up to 10 hops, with `check_web_target()` SSRF/DNS validation on every hop, rejecting credential-bearing URLs, non-HTTP(S) schemes, obvious private hosts and HTTPS-to-HTTP downgrades; unsafe targets still return a `REDIRECT DETECTED` notice instead of being silently followed. The offline suite adds direct timeout, cancellation and truncation tests for `run_shell_command()`.

### Pi-style steering queue

Running turns now accept steering messages through `Host::steer(session_id, text)`. Queued messages are injected as user messages at the next safe boundary before the next model request (after the current tool batch, or after a tool-free reply when more steering is waiting), emitted as `steering_injected` events, and reflected in the transcript with a `steering` flag. If a turn is aborted or fails, pending steering messages are emitted as `steering_returned` and restored to the TUI composer; queued follow-ups are never auto-run after an error. The TUI shows `queued as steering (delivered after current tool)` while running and removes delivered items from its local queue count; integration tests cover injection after a slow tool and cancellation returning queued messages.

The `docs/demo.gif` recording remains the real v0.7.5 TUI capture; v0.7.6 has no visual redesign, only runtime, protocol, CLI and interaction fixes. The offline suite now exercises cancellation propagation and persisted tool-result repair during an aborted multi-tool batch, context-overflow recovery, oversized-message capsules, Anthropic/Gemini multimodal tool results and thought-signature round-trips, MCP multimodal results, steering injection, fork-at-turn/rewind statistics, shell timeout/cancel/truncation and safe redirect rules.

## v0.7.5 — 2027-01-02

Tianshu-style compact terminal transcript: grouped tool cards and inline thinking review.

The TUI transcript has been rebuilt around the way Tianshu-harness handles tool calls, bash and thinking: show one clean evidence line per action, group repetitive work, keep full details one click away, and never flood scrollback with raw output. Tool cards use a Claude Code/Tianshu-style header such as `✓ Run  cargo test --test context · done 1.4s` with a status glyph and color, a family-colored verb (`Run`, `Read`, `Search`, `Find`, `Patch`, `Write`, `Fetch`, `Agent`, and so on), muted arguments and `⎿` output rails. Successful output is compact by default: short run commands show up to two lines, truncated runs show only the blue truncation line with `[exit …]` metadata four spaces after it (`… +N lines    [exit 0 · …]`) and keep the raw tail hidden until expanded, short runs attach the metadata after their last line, read/search cards stay single-line, errors keep the last four lines, and write/edit diffs plus test results are colored red/green/amber/cyan. Click a card to expand or collapse it; expanded output caps at 240 lines with a clear remainder marker. Unknown and MCP tools stay honest (`mcp·server:tool`).

Consecutive short non-mutating bash commands collapse into one `✓ Ran N shell commands · 1.4s` line, while mutating commands (`rm`, `cp`, `mv`, redirection, `git commit/push`, `npm install`, `make`, etc.) remain individual cards. Consecutive read/search/list calls collapse into `Searched N patterns · Read N files · Listed N dirs`. Clicking a group summary expands or collapses every card in the group; failed commands keep their tail diagnostics visible even while collapsed. The Ctrl+O and Ctrl+T shortcuts and their UI hints were removed; expansion is mouse-click only and the status bar keeps just the mode on the left.

Thinking is now visible and expandable inline. The thinking row pops up immediately when a request starts with thinking enabled as `✶ HAR · Thought ⠋` with an animated braille spinner, before any reasoning token arrives. Streaming reasoning keeps the spinner and shows the newest three tail lines; when the step completes it turns into the timed `✶ HAR · Thought · …` summary (duration when known, line count and character count, with no expand hint). Click that summary line (or run `/thinking`) to expand or collapse the full reasoning inline under the summary (up to 160 lines, with display-level emphasis markers stripped). Intermediate thinking between tool calls stays visible as its own expandable summary line. `Ctrl+Y` cycles the palette. Tool-family accents, status glyphs, group summaries and diff/error coloring add richer color while keeping the existing abyss/dawn/kelp/mono palettes and CJK-safe cell grid. All new TUI labels, hints, documentation and release copy are in English.

The composer reserves a right-hand IME preedit gutter, keeps terminal autowrap disabled for the full alternate-screen session, and always parks the hardware cursor on the caret anchor even while the caret blinks off or a frame repaints. Pinyin/CJK composition text can no longer wrap onto a phantom line below the composer or push the fixed right border out of the input box; direct English typing and blink-off frames keep the same cursor anchor. The offline suite expands to cover grouped bash and read/search output, mutating-command separation, mouse-click group expansion, single-card output tails, streaming thinking tails, mouse-click inline thinking expansion, intermediate thinking visibility, inert Ctrl+O/Ctrl+T shortcuts, `Ctrl+Y` palette cycling, IME preedit gutter/border stability and hidden-caret anchor parking. `/compact` writes a centered adaptive `-…compact…-` divider spanning the chat width (also shown after automatic compaction), and the composer cursor/IME anchor appears only while the input box is focused; clicking the transcript blurs it, clicking the composer or typing focuses it. The `/context` and `/compact` Context Tide overlay is now a concise human-readable summary with a usage bar, window/reserve, raw-to-outbound savings, prompt breakdown, checkpoint summary and cost/cache savings; the modal hugs its content with a small footer margin instead of staying at the full generic height, and internal tier, waterfall, calibration, hash and per-fold diagnostics remain available through `hardeep context --json`. Automatic compaction triggers when input reaches `compactAtTokens` (default 800,000 tokens, capped to 80% of the model window; set `compactAtTokens` to 0 to fall back to the `compactAt` ratio) and follows the OpenCode harness keep boundary: the latest 15,000 tokens stay verbatim, or only the latest user exchange when the whole history fits, with a single rolling checkpoint written from the structured checkpoint template. Manual `/compact` matches OpenCode's manual `session.compact` path used by the context panel plugin's Compact button: it bypasses the auto threshold and applies the same keep boundary immediately, so older exchanges are folded even on short multi-turn sessions, while a single exchange reports `Nothing to compact yet`; repeated compaction keeps one checkpoint and never grows summary history. Tool cards and groups are followed by one blank line before the next item, and Fetch cards omit the duplicate body URL line when it matches the header target. The `☰ Tree` conversation index now lists only user questions (no assistant replies, tool cards, bash runs, notices, dividers or errors), and its modal hugs the wrapped question list with one spare blank row above the footer instead of a fixed tall frame. `web_fetch` no longer pays the Jina Reader timeout on small JSON responses or complete small HTML pages such as example.com: the reader fallback now runs only for near-empty scripted HTML shells (under 80 visible characters with a `<script>` tag) or failed direct requests, cutting those uncached fetches from about 12 seconds to 1–2 seconds. `web_search` adds the OpenCode harness search strategy: search and fetch stay separate tools with no hidden fetch-to-search fallback, while the system prompt guides the model to search for current information and unknown URLs, fetch known URLs, and search again when a fetch fails. The tool supports keyless Exa, Firecrawl, Parallel, Tavily and TinyFish integrations plus Perplexity with `PERPLEXITY_API_KEY`; `HARDEEP_WEBSEARCH_PROVIDER` defaults to `random` with per-session provider memory, rate-limit/failure cooldowns and failover across providers, or pins one provider that never fails over (`off` hides the tool). The release GIF is rendered from the real Rust TUI frames and attached to the GitHub release and the website timeline.

### Pi-style agent loop and lossless summary input

Agent turns now follow Pi's loop strategy: there is no fixed 48-step ceiling by default. A turn keeps running while the model calls tools (or a queued message requires another request) and ends naturally when the model returns a final answer without tool calls, when the user aborts, or on an error. `exec.maxSteps` defaults to `0` (unlimited); a positive value still opts into an explicit hard safety cap. Config schema 3 migrates the persisted old default `exec.maxSteps: 48` to `0` so existing installs are not left capped.

Context compaction now serializes summary input the way Pi does: every message in the folded range is included in the checkpoint request. When the input exceeds its character budget, individual message bodies are truncated in place with a clear marker (tool results are capped at 2,000 characters) instead of reading from the oldest message and omitting a suffix of later messages while still folding that suffix out of live context. This closes the middle-content gap where messages near the keep boundary disappeared without entering the summary or the verbatim tail. Summary prompt cache keys bump to `tide-fold-v2` so old summaries built from truncated input are not reused. The offline suite covers a 51-round local-provider tool loop (proving runs continue past the legacy 48-step cap), config migration, budget-bounded serialization and presence of every message index in the Pi-style summary input.

## v0.7.4 — 2027-01-02

Resilient web_fetch with Pi-style fallbacks and honest human-verification handling.

`web_fetch` has been rebuilt around the approach used by Pi's web access tooling: make one clean browser-like HTTP request with strict timeouts, keep readable content and links, and fall back to a reader service instead of guessing or retrying forever. Requests now send browser-style `User-Agent`, `Accept`, `Accept-Language` and `Sec-Fetch-*` headers, validate public HTTP(S) targets before any request, re-check DNS and private-address rules on every redirect hop, cap response bodies at 5 MiB and enforce the 30-second tool timeout across the whole operation including redirects, retries and fallback.

Redirects follow only the same site (ignoring `www.`), up to 10 hops, while rejecting HTTPS-to-HTTP downgrades and port changes. A cross-site redirect is not followed silently: the tool returns a clear `REDIRECT DETECTED` notice with the original URL, redirect target and status so the model can decide whether to call `web_fetch` again. Temporary failures (`429`, `502`, `503`, `504` and transient connect/timeouts) are retried at most twice with short 250 ms/500 ms backoff or a capped `Retry-After` (at most 10 seconds per wait); refusals such as `403` and `404`/`410` are never retried blindly. Failures include the status, attempt count, redirect target, `Retry-After`, an actionable hint and a short untrusted server-response excerpt.

HTML is converted into readable Markdown-style text with scripts, styles, comments, SVG, iframes and templates stripped; headings, paragraphs, lists, blockquotes, pre blocks and line breaks are preserved, and links become absolute `[label](https://...)` targets resolved against the final URL. Successful pages are cached in memory for 15 minutes (up to 32 entries and 16 MiB, keyed by fragment-free URL) with a cache-age line; errors, redirects and verification pages are never cached. When a direct request fails or returns a near-empty HTML page, `web_fetch` falls back to Jina Reader (`https://r.jina.ai/<url>`, no key required, optional `JINA_API_KEY`) with results labelled `Via: jina`; set `HARDEEP_WEB_FETCH_NO_JINA=1` or `WEB_FETCH_NO_JINA=1` to disable that fallback.

Human verification pages (Cloudflare `Just a moment...`/`challenge-platform`, CAPTCHA interstitials and similar anti-bot challenges) are detected on both error and successful responses, including when the Jina Reader fallback itself returns a verification page. HarDeep does not retry around them, disguise automation, solve CAPTCHAs or attempt to bypass them; it reports the exact reason, avoids caching the challenge, and asks the user to open the page in a regular browser (or use a browser MCP server) and paste the content. If an allowed reader fallback can return the page, the result is clearly marked as coming from that fallback; otherwise the model gets an explicit human-verification error instead of a fake success. Existing 15-minute cache and redirect rules remain dependency-free and offline-tested.

This release also folds in the small fixes landed since v0.7.3: long composer input now wraps up to four rows and scrolls with the caret on launch and main screens (from PR #3), the four-page landing deck restores one-slide-per-gesture wheel/trackpad paging with momentum locking, the npm launcher/installer rebuilds a stale local `target/release/hardeep` after source changes, and `web_fetch` now has an expanded offline test suite covering retry policy, same-site redirect rules, link-preserving Markdown conversion, failure descriptions, cache bounds/keying, human-verification detection, Jina Markdown parsing and a local HTTP retry fixture. See `docs/WEB-FETCH.md` for the complete behavior contract.

## v0.7.3 — 2027-01-01

DeepSeek-native thinking, recovery, caching and cost telemetry.

This release deepens the DeepSeek layer and folds in the completed pure-Rust terminal interface. DeepSeek models now carry explicit capability metadata for thinking toggles, reasoning replay, strict and native web tools, beta prefix continuation and 1M/384K limits. Requests send `thinking: enabled/disabled`, summaries and configured non-thinking subagent roles disable thinking on the same model, and tool-bearing requests replay historical `reasoning_content` while tool-free requests still drop it.

Interrupted or truncated responses are recovered instead of silently succeeding. `length` and empty `insufficient_system_resource` finishes retry or continue through the beta endpoint with `prefix: true`, and exhausted or filtered turns end as `incomplete`/error. Forced incomplete turns strip unexecuted truncated tool calls from history so the next request stays valid. Partial text emitted before a stream interruption is now kept and continued, and `max_tokens` is clamped so prompt plus requested output stays inside the context window.

DeepSeek capabilities now work through OpenAI-compatible gateways and Anthropic-compatible endpoints too, not only the official kind. The Anthropic adapter forwards DeepSeek thinking settings and reasoning blocks (it does not forward the OpenAI-only `reasoning_effort` field, which Anthropic-compatible gateways reject for DeepSeek targets), and OpenAI-compatible gateways receive thinking fields, strict tool schemas and native `deepseek_web_search` / `deepseek_read_url` tools. System prompts put stable instructions, memory and skills first so parent and subagent requests share a prefix; ledgers expose prefix hashes, reasoning replay token share, real peak/off-peak USD cost, cache savings and a corrected price-aware warm-hold break-even that accounts for the append-only stable prefix. Usage aggregation keeps the cache-reported flag and recomputed hit rate, cache savings are counted on hit tokens, OpenCode gateway thinking tokens feed `reasoningTokens`, and `sessions show` labels tool-call-only assistant messages instead of falling back to "Untitled session".

Context token estimates now self-calibrate online: after each response the engine compares the real `usage.prompt_tokens` with the estimate it sent, stores a rolling scale factor (first sample adopted directly, later samples EMA-smoothed and clamped to 0.5×–2.0×) in the session context state, and applies it to ledger ratios, fold budgets and `max_tokens` headroom; `hardeep context` prints the factor and sample count. Malformed or non-object tool arguments are no longer swallowed into an empty `{}`: the tool is not executed and the model receives a failed tool result with the parse error and a raw-argument fragment so it can re-issue the call. `hardeep doctor` gains a Capabilities check and the TUI shows a one-time startup notice when the current route degrades features, for example a third-party gateway where native prefix continuation falls back to a user "Continue" turn.

The terminal interface in this release brings the polished workflow together: the launch screen with the giant `HAR⋆DEEP` wordmark, the full-width transcript, assistant timing and token stats, the clickable `+ New session` and `☰ Tree` controls, the block context bar, the approval modal, the blinking input caret, CJK-safe overlay edges and all 19 built-in tools enabled by default. The GIF below walks through the current TUI — conversation tree, Context Tide ledger with cost telemetry, approval prompt and CJK-safe composer caret — rendered by the same binary that ships in this release.

## v0.7.2 — 2026-12-26

Icon, demo GIF and poster assets.

This release completes the media and timeline pass around the real terminal interface, and folds in the final interface polish from the approval and input work. The icon is now transparent with SVG, PNG and favicon variants; the animated demo was regenerated from the actual Rust TUI instead of an early mockup, and a poster frame captured from the same renderer gives link previews and reduced-motion viewers a still image of the launch screen, session bar, transcript and Context Tide ledger.

The website changelog page was filled out as a complete milestone timeline covering the pure-Rust rewrite, architecture and six kernel reviews, Context Tide, providers, tools, CLI commands, repository checks, senses and packages, and the TUI redesign. It links each milestone to its release and stays dependency-free like the rest of the site. README and website now reference the same icon, demo animation and poster so the terminal interface is shown with its actual rendering everywhere instead of a drawn approximation.

The TUI change in this milestone is the launch update prompt. On startup, if a newer GitHub release exists, a centered modal appears over the shaded interface with the current and latest versions, a clear `[y] Update` or `[n] Later` choice, and a reminder that Enter accepts while Esc postpones. The prompt is modal but does not block the runtime update check; it shares the same version comparison used by `hardeep update --check`. The GIF below walks through the prompt appearing over the real transcript.

Under the hood the media pipeline stays reproducible: the demo frames are emitted from the real `TuiApp` snapshots through the Rust example, assembled into GIFs with a fixed palette and committed under both `docs/` and the website assets, so README, Pages and release attachments never drift from the binary. The changelog page mirrors the same twenty milestones with dates, images and anchors while keeping the static deployment free of build tooling and external JavaScript.

## v0.7.1 — 2026-12-19

Website 404 page and interaction script.

Added the static website interaction script that drives the landing deck without a framework. It handles slide navigation with dots and keyboard controls, install tab switching between npm, Cargo, shell and release assets, copy buttons for commands, mobile navigation toggling and reduced-motion handling, all wired through the shared site layout. The site also gained a proper `404.html` page with the HarDeep palette and a way back to the main pages. The script and error page keep the repository browser-only with no build step, so GitHub Pages serves the same files that are committed and every page still links the README, documentation and release pages from one layout.

The TUI change in this milestone is the full help overlay behind `/help` and `?`. It presents the keyboard map, slash commands, prompt and panel keys, and the Context Tide tier summary in one scrollable modal that dims the transcript behind it. The overlay keeps its own scroll offset, shows a position counter when the content is longer than the panel, closes with Esc and never swallows an in-flight turn. The GIF below scrolls through keyboard shortcuts, transcript controls, panels and the context pipeline explanation.

The interaction script is intentionally small and dependency-free, wiring event delegation, install tab state, active navigation dots, clipboard feedback and a mobile drawer with accessible labels and focus handling. Motion is gated behind `prefers-reduced-motion`, and the 404 page reuses the shared header, footer and palette instead of a separate style. Together these changes make the documentation and release pages usable on phones and desktop without changing the Rust core.

The site remains readable without JavaScript as well: navigation, install commands and release links are plain HTML, and scripts only add interactive enhancement.

The script also keeps the GitHub link, release badge and docs anchors unreliant on external fonts or trackers, matching the project's dependency-free static site rule.

## v0.7.0 — 2026-12-13

Tool, host and opt-in live API tests with OCR fixture.

Completed the regression pass across tools, host wiring and provider behavior. The tool tests cover permission decisions, workspace confinement, background shell tasks and the full registry, while the host tests exercise trust changes, goal and memory wiring, manual compaction and update checks. Provider coverage includes setup, key precedence, route rebinding and the opt-in live API smoke test against a real endpoint. The OCR sample fixture was added and the remaining synthetic evaluation data was removed so every test exercises real code paths instead of canned benchmark numbers. The offline suite remains deterministic with local HTTP wire servers, while the live test stays opt-in behind an environment key and skips cleanly when none is configured.

The TUI change in this milestone is the Context Tide ledger overlay behind `/context` or `/tide`. It renders the full context report in a modal panel with window, usable budget, reserve, spine and tool tokens, fold history, warm-prefix state, savings, reasoning replay share and the real USD cost split by peak or off-peak pricing. The panel scrolls independently, keeps the footer hint visible and closes with Esc, letting you inspect the exact request economics without leaving the session. The GIF below scrolls through the ledger and its cache/cost lines.

The regression pass also tightened cleanup semantics: background shell tasks are stopped and reaped, temporary fixtures live under isolated homes and workspaces, and every test runs against local wire servers instead of external endpoints. Session reload tests confirm that assistant statistics, ledgers and folded context survive a restart. The opt-in live test still exercises a real provider when a key is present and skips honestly otherwise, keeping CI deterministic.

Tool, host and provider regressions ran against local fixtures before every push, and the release notes record the exact commands so contributors can reproduce the same offline suite.

The fixture also seeds a DeepSeek reasoning replay and cache hit so the ledger overlay shows real prefix hashes, token savings and cost numbers rather than placeholder labels.

## v0.6.4 — 2026-12-07

Tool permissions, bash, workspace and live API tests.

Expanded the integration suite around the tool layer. Approval modes and rules are checked across the permission matrix, including deny-over-allow precedence and risk decisions; bash tests verify process groups, teardown and leftover child cleanup; workspace tests cover `read_file`, `write_file`, `edit_file`, `glob`, `grep` and path guard failures. Checkpoint capture and rewind are exercised end to end, along with the plan, memory, evidence and registry tools. Provider and update-check tests were filled in alongside the opt-in live API smoke test and the OCR sample fixture. The suite also covers `web_fetch` URL validation, SSRF guards, HTML-to-text conversion and the version comparison used by `hardeep update --check`, so the tool and update paths are verified without network access.

The TUI change in this milestone is the provider manager and editor. `/provider` opens a modal list showing the active route marker, provider id, kind, base URL and model count; pressing `a` opens an add form, `Enter` edits an existing connection and the editor exposes kind cycling, base URL editing, a masked API key field with a caret, a model list summary and inline validation messages. The layout wraps long URLs and keys safely and keeps the action hint fixed at the bottom. The GIF below switches from the provider list into the editor and moves through its fields.

Permission tests exercise allow, deny, ask and full-auto modes, rule ordering and the exact/session grant caches; shell tests cover timeout, cancellation and orphan cleanup, and workspace tests check normalisation, symlink rejection and binary detection. Rewind tests capture checkpoints, preview the diff and restore files plus transcript state after a failed edit. Together they guard the paths where a tool mistake is expensive and make permission regressions visible before a release.

The live smoke test remains opt-in and clearly marked skipped when no key is configured, so the standard suite never depends on a provider account.

## v0.6.2 — 2026-12-01

Host wiring, trust, goals and compact tests.

Covered the host wiring end to end with integration tests built around the real runtime. Setup tests walk provider and model configuration, API key precedence and overrides, key removal and the transition from an unconfigured host to a usable route. Workspace trust changes, memory reads and writes, goal persistence and continuation, workflow loading and manual compaction are each checked through the host rather than through isolated helpers. Session lifecycle tests cover creation, resume, fork, rename, archive and deletion on the durable JSONL store, with reloads verifying that transcript state and context survive a restart. The OCR sample fixture was added in this milestone so the document tools can be tested against a real image rather than only mocked inputs.

The TUI change in this milestone is the sessions manager overlay behind `Ctrl+K` or `/sessions`. It lists saved sessions with their active marker, id, updated time, provider/model route and title, wraps long titles inside the modal and supports live `/` search that filters the list as you type. From the same panel you can resume, create a new session, fork, archive or request a confirmed delete; the current session is highlighted so switching context is unambiguous. The GIF below moves through sessions, highlights entries and runs a search query.

The host tests run without network by injecting a local selection and empty environment, then verifying that key precedence, provider edits and route rebinding update the live client and session metadata together. Goal tests advance turns with the completion marker and stop cleanly on exhaustion, memory tests verify project versus user vault separation, and compaction tests assert that manual folds preserve the frozen spine and append-only chronicles while keeping the API usage fields intact.

Provider setup tests also cover removing a connection and rebinding stale sessions to the active route without losing their transcript or statistics.

Fixture sessions are created with real ids and timestamps so list sorting, active markers and search filtering exercise the same code path as production.

## v0.6.0 — 2026-11-20

Context, runtime and provider contract tests.

Consolidated the contract tests for the Context Tide stages, the runtime session store and the provider wire protocols into a stable regression net. The suite checks fold boundaries, capsule evidence, summary cache reuse, warm-prefix behavior and extractive fallback, and follows the runtime host turn loop and SSE parsing paths used by the terminal interface. The MCP section was extended with a streamable HTTP transport contract test against a local fixture server, covering initialization, tool and resource calls and error propagation alongside the existing stdio tests. These offline checks pin the behavior that later TUI and DeepSeek changes depend on, with no external services or API keys required.

The TUI change in this milestone is the model deck behind `/model` or `Ctrl+P`. It lists every configured provider/model pair with its context window and current effort, marks the active route and lets you move through entries with arrows or `j`/`k`. Pressing `e` cycles reasoning effort on models that support it, Enter switches the route and writes the selection back to configuration, while long lists scroll within a bounded modal and keep the footer hint visible. The GIF below walks through model entries and effort changes.

The contract suite now fixes the invariants that later optimisations must not break: cold, warm and critical compaction thresholds, summary cache keys that deduplicate across engines, deterministic extractive fallback, bounded retry schedules and SSE parsing across arbitrary chunk boundaries. The MCP HTTP fixture also verifies session headers and JSON-RPC error propagation, giving the interface layer a reliable offline target for every subsequent release.

The provider contract covers OpenAI-compatible, Anthropic-compatible, DeepSeek and Gemini request shapes as well as local detection probes and error normalisation.

The model deck and tree keys share the same popup dispatcher, so adding new panels cannot bypass the modal guard or leak keys into the composer.

## v0.5.4 — 2026-11-14

Context Tide, protocol and runtime fixtures.

Filled in the offline test net around the context engine, provider adapters and runtime stores. Context tests cover the deterministic token estimator, reasoning burn, capsule capture and deduplication, cold, warm and critical compaction, disk summary cache deduplication and bounded reuse, and extractive fallback when no summarizer is available. Provider wire tests check OpenAI, Anthropic and Gemini request conversion, headers and SSE parsing across split chunks, CRLF boundaries and trailing fragments, plus bounded retries and retry-after handling.

Runtime tests exercise session store lifecycle, checkpoint restore and removal, approval broker grants and cache behavior, memory, goals, skills and workflows, and the MCP stdio and streamable HTTP fixtures with tools, resources and error paths. Extension package tests cover npm, git and local sources, prompt templates, themes and skill directories. The OCR fixture was cleaned up so document tests use a stable sample, and every test runs locally without calling external services.

The TUI change in this milestone is live streaming feedback. While a response is arriving, the assistant block shows a spinner and a `⋯ thinking` line that streams the latest reasoning fragment in muted italics instead of hiding it until completion, while the status bar reports `working…` and the composer switches its placeholder to queue a follow-up for the next turn. Running tool rows keep a live elapsed timer and spinner that advance on each tick, so long `bash` calls never look frozen. The GIF below follows reasoning deltas into a running tool timer.

Fixtures assert exact request bodies, headers and streamed chunks rather than loose substring matches, so a protocol regression cannot hide behind a passing smoke test. The runtime suite additionally covers approval grant caches, checkpoint restore and removal, memory and goal persistence, workflow validation, package installation metadata and resource helper tools. All state lives in temporary directories that are removed at the end of each test, keeping repeated runs idempotent and fast.

## v0.5.0 — 2026-11-08

Headless command surface, update check and demo assets.

Completed the headless command surface alongside the interactive interface. `hardeep exec` runs a prompt from arguments or stdin, emits structured JSONL events, supports verifier rounds, goal auto-continuation, image attachments and session resume, and exits with documented status codes. The CLI now also exposes `doctor`, `blueprint`, `sessions`, `context` and `compact`, `rewind`, `workflow`, `goal`, `memory`, `config`, `trust`, `mcp` and `extension` with consistent help output and flag parsing.

The update check compares the installed version against the latest GitHub release, reports newer versions through `hardeep update --check`, and adds a launch-time prompt that asks whether to update now or later. The release also ships the first icon, animated demo GIF and poster frame assets, with the documentation refreshed to match the expanded command set and configuration model.

The TUI change in this milestone is the block context progress bar embedded in the bottom status line. It renders `ctx [` followed by a fixed-width block gauge using `█` for used cells and `░` for the remaining budget, a closing bracket and a one-decimal percentage calculated from the live ledger against the model window. The bar shrinks on narrow terminals, turns from teal to red once the ratio crosses the critical threshold and updates after every request and compact, so context pressure is visible at a glance without opening `/context`. The GIF below shows the bar filling as the ledger grows.

The headless commands reuse the same `Host` and `SessionRuntime` as the interactive view, so session ids, event shapes, approval decisions and exit codes are consistent between `hardeep exec` and the TUI. Help output is generated from one command table and flag parser with clear validation errors. The release also updates installation and configuration documentation to describe the installers, version checks and first-run trust flow.

The icon and demo assets were generated from the same palette and renderer as the interface so README previews and the website share one visual identity.

## v0.4.2 — 2026-11-02

Headless exec, doctor and blueprint.

Added the headless `exec` runner with JSONL event output, verifier loops, goal auto-continuation, stdin input, image attachments and session resume. The command shares the same host runtime as the TUI, so approvals, context compaction, checkpoints and session persistence behave identically whether a run starts from a terminal panel or from a script. `doctor` reports the resolved route, credential presence, sandbox backend, local storage and available models, with JSON output for automation and an optional online probe. `blueprint` prints the resolved tool pack, context policy and provider configuration without inventing a default vendor, making it clear what the current workspace will actually run before the first request is sent.

The TUI change in this milestone is the conversation tree navigation. A compact `☰ Tree` button now sits permanently in the session bar beside `+ New session`, works with mouse clicks and opens a modal tree built from the transcript: user prompts at the root level, assistant turns and tool calls as indented children, each row carrying a short preview and metadata. Moving the selection and pressing Enter or clicking an entry jumps the transcript to that block and closes the overlay, while Esc restores the previous view. The GIF below opens the tree, moves through turns and tools, and jumps back.

The CLI additions are covered by integration tests that drive a local HTTP provider fixture, verify JSONL event ordering and resume a saved session from a second process. Doctor and blueprint reports are JSON-ready and never assume a vendor when no provider is configured. Help text and exit codes are documented alongside the headless contract, making the tool usable from scripts and CI without a terminal UI.

The layout also keeps the session bar and composer pinned while the transcript scrolls behind overlays, so the user's context never disappears.

Tree entries are rebuilt from the current transcript on every open, so tool calls, folded notices and jumped branches remain accurate after edits or resumes.

## v0.4.0 — 2026-10-26

Complete terminal interface and harness contract docs.

Finished the pure-Rust terminal interface. The launch screen shows the giant wordmark, route and effort line, composer and shortcut hints; the main view renders the full-width transcript with left-aligned prompts and replies, and every surface is drawn through the same cell-buffer renderer with synchronized frame updates. Model and provider panels, sessions, memory, goals, rewind, tasks, agents, workflows, status and the Context Tide ledger all live in modal overlays that dim the transcript behind them and restore the exact prior focus on close.

This release also documented the interface, architecture, Context Tide engine and harness contract, and recorded the first six dated kernel reviews against DeepSeek Harness. `docs/TUI.md` covers layout, palette, key map and slash commands; `docs/ARCHITECTURE.md` describes layers, turn lifecycle, providers, persistence and MCP lifecycle; and `docs/HARNESS-CONTRACT.md` pins exit codes, JSON reports and runtime guarantees, so the contract between UI, host and provider is explicit rather than implied.

The TUI change in this milestone is the reply header and mode status bar. Every completed assistant card carries a single header with total latency, time to first token, input and output tokens and decode throughput in `tk/s`, while the bottom bar shows `Shift+Tab <mode>` on the left and the active provider/model, effort, context bar and help hint on the right. Cycling modes updates the color of the mode label immediately without moving the cursor or disturbing an active turn. The GIF below cycles modes while showing the complete main transcript.

The architecture documentation records the layer boundaries between core, provider, Context Tide, tools, runtime, host and UI, and explains the turn lifecycle, streaming events, cancellation, approval handoff and checkpoint storage. The kernel review notes compare each subsystem with DeepSeek Harness, listing what was adopted conceptually and what remained an explicit non-goal. This written contract made the later provider and context changes easier to validate without guesswork.

## v0.3.5 — 2026-10-20

Launch screen, transcript, overlays and slash commands.

Built out the interactive terminal experience around the new renderer. The launch screen now carries the block wordmark, setup flow, trust gate, update prompt and composer; the main view renders left-aligned transcript cards, tool rows with summarised arguments, assistant headers and a scrolling viewport with position hints. Modal panels cover models, providers, sessions, memory, goals and rewind, with keyboard navigation and a conversation tree view that can jump between branches. Slash-command handling, theme cycling, clipboard copy and a full application state machine keep overlays modal while a turn is running, and snapshot tests capture the main screens and overlay states so layout regressions surface immediately.

The TUI change in this milestone is rich markdown rendering inside the transcript. Assistant replies now format headings, bold and italic spans, bullet and numbered lists, fenced code blocks with wrapped lines and box-drawn tables with aligned columns, all within the transcript width and without breaking the cell grid. Markdown is parsed into styled segments that survive wrapping and scrolling, so long answers remain readable in the narrow terminal instead of appearing as raw punctuation.

The event loop drains host events into UI state on every tick, keeps a queued prompt when a turn is already running, tracks background shell tasks and their output, and records assistant statistics per reply. Overlay key handling is separated from the main screen state machine so modal panels cannot leak input to the composer, and a full ANSI snapshot helper captures both color and layout for regression tests across palettes and widths.

Clipboard copy, prompt history, template expansion and quota-aware attachment hints complete the daily editing loop without leaving the terminal.

Plain text fallback is preserved for terminals without color, and every styled segment carries explicit reset behavior so long sessions never accumulate escape state.

## v0.3.1 — 2026-10-14

Cell-buffer renderer, styles and palettes.

Introduced the original Rust cell-buffer terminal renderer. A width-aware cell grid handles CJK and wide glyphs, line wrapping, padding, box drawing and clipping, then serializes a full frame with SGR styling. The style system supports bold, dim, italic and underline attributes together with ANSI truecolor, 256-color and 16-color modes, color-depth overrides and four built-in palettes that share one theme model. Key and paste decoding feeds the first launch and welcome screens, while synchronized output markers let the renderer repaint cleanly without flicker or stray wrapping. Snapshot and ANSI conversion helpers make the visual output testable, forming the basis for every later panel and overlay.

The TUI change in this milestone is the palette system itself. `abyss`, `dawn`, `kelp` and `mono` each define the full semantic palette — background, panel, overlay, text, muted, border, accent, amber, green, red, selection and context-bar colors — and the same drawn screen is recolored in place without restarting. The theme resolver honors explicit color modes and the selected palette, and `resolve_color_mode` degrades truecolor to 256 or 16 colors based on the environment. The GIF below cycles all four palettes over the same transcript.

Screen construction is deterministic and allocation-light: cells store glyph plus style, fills and writes clip to bounds, and wide glyphs occupy their continuation columns so borders stay aligned. Colour downgrade converts truecolor RGB values to the nearest ANSI 256 or 16 palette entry while preserving contrast, and the theme model exposes semantic tokens instead of hard-coded colours so every new surface inherits the same visual language.

Terminal resize repaints the full frame from state instead of patching old cells, which keeps borders, wraps and overlays aligned after any geometry change.

The renderer's ANSI serializer emits one synchronized frame per repaint, which keeps scrolling, blinking and palette changes free of partial-line tearing.

## v0.2.5 — 2026-10-10

Goals, memory, skills, workflows and MCP.

Added persistent goals with status tracking and auto-continuation markers, the user and project memory vault, markdown skills with frontmatter and prompt templates, and JSON workflows validated by a workflow manager. Goals survive session restarts and can feed the system prompt, while skills and workflows are discovered from the workspace and user configuration without an external runtime. MCP arrived with stdio and streamable HTTP transports, protocol version negotiation, timeouts and connection lifecycle management: discovered tools register under `mcp__<server>__<tool>`, resources are exposed through helper tools for listing and reading, and connection failures report actionable errors instead of hanging. Pi-compatible packages can be installed from npm, git or local paths to add prompts, themes, skills, MCP servers and extension manifests, with matching uninstall and listing commands. The runtime kernel review and API contract docs were updated in the same milestone, describing the host contract, failure handling and extension boundaries.

The TUI change in this milestone is the slash-command palette above the composer. Typing `/` opens a bounded `COMMANDS` popup that filters by prefix or substring as you type, shows the command name, argument hint and one-line description, highlights the selected row and scrolls to keep it visible. The popup only appears on the launch and main screens when no overlay is open, closes automatically once arguments are typed, and includes extension prompt templates alongside built-in commands. The GIF below types `/`, narrows to `/context`, then jumps to `/model`.

Goals can be paused, resumed, completed or cleared, and their objective and status are injected into the system prompt for continuity across restarts. Memory entries are separated into user and project scopes with stable ids. MCP resources and tools are namespaced, disconnected on shutdown and reported through status helpers. Package installation records source and manifest in configuration, and the API contract docs pin the host, session, extension and MCP boundaries for later work.

## v0.2.2 — 2026-10-06

Durable sessions, host turn loop and checkpoints.

Built the runtime host and durable JSONL session store. Sessions keep metadata and transcripts in separate files, support resume, fork, rename, archive and delete, and reload cleanly into the host with provider selection, trust state and configuration already wired. Provider discovery, model configuration, API key updates and route refresh live in the same runtime, so the CLI and later TUI share one source of truth. The streaming turn loop now executes tools, emits structured turn, tool and retry events, and captures file checkpoints before edits so rewind can preview and restore changes. Approval handling, subagent runs, workflow execution and manual compaction connect through the host, alongside goal and memory wiring and host-side trust changes.

The TUI change in this milestone is the session bar at the top of the main view. It shows the HarDeep mark, the current conversation title with automatic title shortening from the first prompt, and a mouse-clickable `+ New session` button that starts a fresh session or shows the welcome panel when empty. The bar is repainted every frame so title changes from `/rename`, automatic titles and session switches appear immediately, while the title is truncated safely when the terminal narrows. The GIF below switches between a titled transcript and a fresh session.

Metadata and transcript events are written append-only to JSONL files with atomic metadata updates, and session ids are validated before any filesystem access. The turn loop emits structured start, delta, tool, retry, usage and end events, supports abort and queueing, and isolates subagent runs with their own messages and approval context. Host setup centralises provider discovery, trust checks and configuration defaults so the CLI and UI exercise the same selectors and key resolution.

Session metadata also records provider, model, mode and tool pack so resuming a conversation restores the same route before the next prompt is sent.

The session bar is drawn before the transcript so modal panels and composer dividers never overwrite the clickable controls on the top row.

## v0.2.0 — 2026-10-02

Curated tools, permissions, sandbox and evidence recall.

Expanded the workspace tool set with evidence recall over the content-addressed vault, plan updates, memory reads and writes, multimodal image tools and OCR document extraction, all registered in a deterministic `create_default_registry` with JSON schemas and validation. `web_fetch` arrived with URL validation, private-IP blocking, hostname filtering and HTML-to-text conversion so remote pages can be fetched without exposing the workspace to obvious SSRF paths. The permission layer gained approval modes and rules with deny-over-allow precedence, risk classes and path confinement, plus sandbox detection and command wrappers for macOS Seatbelt and Linux bubblewrap. Commands can be probed before use, sandbox failures are reported honestly, and writable paths are resolved against the workspace boundary. `SECURITY.md` and the tool kernel review document the trust model and boundaries, folding the evidence, plan, memory and multimodal tool batch together with the registry, permission and sandbox work into one reviewed tool foundation.

The TUI change in this milestone is the approval modal. When a tool needs permission, a centered `APPROVAL REQUIRED` panel appears over the dimmed transcript with the tool name, risk class and human-readable reason, the resolved target command or path, and the four choices Allow once, Allow exact, Allow session and Deny. Arrow keys or `j`/`k` move the selection, `y`/`e`/`a`/`n` and Enter confirm shortcuts are shown in the footer, and the caret always indicates the focused action while the pending call waits. The GIF below moves through all four outcomes.

The tool registry produces stable JSON schemas with required fields, enums and descriptions, validates arguments before dispatch and rejects unknown tools or malformed payloads with clear errors. Approval rules are normalised and evaluated with deny-over-allow precedence, while sandbox detection probes the platform backend and builds Seatbelt or bubblewrap wrappers with explicit writable paths. `web_fetch` adds private-IP and blocked-hostname checks plus HTML-to-text extraction, closing the most obvious network exfiltration path.

## v0.1.3 — 2026-09-29

Search, shell execution and background tasks.

Added workspace search and execution: `glob` and `grep` with ignore-case and binary skipping, directory listing, shell execution through `bash` and background task management with `task_output` and `task_stop`. Search respects workspace boundaries and ignored directories, and file reads report clear errors for missing, binary or non-UTF-8 inputs. Shell commands run through the platform shell inside a sandbox-aware wrapper, strip provider secrets and unrelated environment variables, and record a checkpoint before any edit. Background tasks expose accumulated output, wait and stop operations and task state, so long builds or test runs can continue while the agent works on something else.

The TUI change in this milestone is the tool-call row in the transcript. Each call renders as a compact rail line with its tool glyph and name, a one-line argument summary such as a file path or shell command, a live spinner and elapsed timer while running, and a duration plus success or failure mark when it completes. Tool rows expand to show captured output, keep their state across scrolls and redraws, and collapse back to a single line so long tool-heavy sessions stay scannable. The GIF below shows `read_file` completing and `bash` running through its test output.

Search tools respect workspace containment and ignore rules, return deterministic ordering and skip binary or oversized files. The shell runner records task state, captures combined output with bounded buffers, propagates exit codes and supports timeouts and explicit stop; background tasks are listed and drained through their own tool calls. Every write or command that may mutate the workspace first snapshots the affected file so rewind and checkpoint restore have a reliable baseline.

Search, shell and background task tools share the same workspace context and policy checks as file tools, so every operation sees the same boundary and checkpoint rules.

Failed commands keep their stderr, exit status and duration on the same row, making failures reviewable without expanding every successful call.

## v0.1.2 — 2026-09-24

Workspace read, write and edit file tools.

Added the first workspace file tools: `read_file` with line ranges and binary detection, `write_file` with checkpoint capture, and `edit_file` with exact-string replacement. Paths are normalized and confined to the workspace, symlink escapes are resolved through the nearest real path, and ignored directories such as `node_modules` stay out of recursive operations. Checkpoint capture and task state helpers landed alongside the file tools, giving every write a restore point and every shell-backed operation a place to attach output. Tool results use readable relative paths and explicit errors instead of silently truncating or escaping the workspace boundary.

The TUI change in this milestone is the composer input model. The launch and main screens share a framed input box with a leading accent bar, right border, multi-line wrapping for long prompts, a visible caret placed at the true cursor column and a blink cycle driven by the render clock. Editing keys insert, delete, move by character and accept pasted text, the placeholder switches between asking for a prompt and queueing a follow-up while a turn runs, and attachment or queue counts appear in the status line. The GIF below types a prompt into the composer while the caret blinks and wraps.

The file tools use one path resolver that expands relative paths, rejects traversal and symlink escapes, and walks to the nearest existing parent when creating new files. Reads support offset and line limits with context around matches and report binary data honestly. Writes go through atomic temporary files and capture a checkpoint before replacing content, while edits require an exact unique match so accidental broad replacements are refused with a readable error.

File tool outputs include stable relative paths and line numbers, which later search, edit and evidence features reuse for citations and diffs.

The composer reserves its full wrapped height in the layout, so a multi-line prompt pushes the transcript up instead of hiding the last lines behind the box.

## v0.1.1 — 2026-09-19

OCR Swift helper and security policy foundation.

Added the macOS Vision OCR helper written in Swift together with document extraction boundaries and the first security policy layer. The native helper recognizes text from images and PDF pages, reports supported languages and surfaces actionable errors when a backend is missing rather than pretending extraction succeeded. The policy foundation introduced workspace trust, path guards, environment filtering, writable-path resolution and mode cycling with a read-only plan mode. Sandbox detection and Seatbelt profile construction arrived here as well, establishing the rule that untrusted workspaces remain read-only until explicitly trusted and that every tool decision passes through one policy check.

The TUI change in this milestone is the trust gate shown before any workspace action. A centered `trust gate` panel lists the resolved workspace and home paths, explains exactly what trusting the folder allows — project instructions, preferences, skills and workflows under `.hardeep` — and guarantees that it never widens the plan-mode ceiling or bypasses approvals and sandboxing. Two clear choices, `Trust & continue` and `Continue untrusted` with read-only plan mode, are navigated with arrows or Tab and confirmed with Enter, with the selected row highlighted. The GIF below moves between the two choices.

The Swift helper is compiled on demand and invoked with bounded arguments and timeouts, and document extraction reports unsupported formats instead of guessing. Security decisions are centralised in one `decide_policy` function that classifies read, write, execute and network actions, resolves the effective mode and returns allow, ask or deny with a reason. Environment filtering strips provider credentials before any child process starts, and sandbox profiles are built from the resolved writable roots.

OCR failures and sandbox probes return actionable guidance, keeping the trust boundary explicit even when a platform backend is unavailable.

The trust screen is reachable in the real TUI and in tests through the same state machine, so the read-only claim is verified rather than only documented.

## v0.1.0 — 2026-09-12

Initial core, DeepSeek transport and Context Tide foundation.

The first release establishes the original Rust core: repository boundary, MIT license, deterministic utilities, configuration, paths, trust store and secure credential handling. The DeepSeek-compatible provider transport lands with SSE parsing, bounded retries, usage normalization, summary caching and request/response wire types that later adapters build on. The Context Tide foundation arrives in the same milestone with reasoning burn, duplicate collapse, evidence capsules, warm-prefix hold, append-only chronicle folds, summary cache persistence and deterministic extractive fallback. The first kernel review documents record the core, provider and context designs alongside `CONTEXT-ENGINE.md`, setting the review-against-DeepSeek-Harness process used for every later component.

The TUI change in this milestone is the first launch screen. It centers the giant `HAR⋆DEEP` block wordmark, prints the version and tagline, frames the first composer with its route, effort and mode line, and draws the shortcut hints plus current directory and version edges at the bottom of the terminal. The renderer targets a 108×32 viewport, degrades gracefully on narrow terminals and treats every character as load-bearing layout rather than an unstructured log stream. The GIF below shows the launch screen and the first prompt being typed.

Configuration loading merges user and project files with validation, normalises provider kinds and base URLs, resolves API keys from environment or auth storage, and keeps credentials out of logs and child environments. The provider layer defines canonical messages, tool calls, content parts, streaming events and usage records, with retry helpers and summary caching shared by later adapters. The context engine deterministic helpers cover token estimation, fold boundaries and evidence hashes so compaction and cache decisions can be tested offline before any model call.

Release metadata, license, ignore rules and build files were committed together so the project builds and tests from a clean checkout without hidden setup.

The launch screen also renders the current directory and version on its bottom edge, giving the first frame useful environment context before any session exists.
