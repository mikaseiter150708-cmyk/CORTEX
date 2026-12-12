# Research API (phase 8, spec 02 §7)

A question answered from the own record first and — only when the person switched the way out on and
chose a search service — from web pages, the two kinds of sources kept apart, every sentence cited
(`[own:rec_…]`, `[web:3]`) and checked against the person's decisions and dead ends. Code:
`crates/cortex-core/src/research/` (`web.rs`: the provider seam), `crates/cortex/src/research_api.rs`,
page `app/src/research/`. Decision: D-078.

## The way out

| Setting | Meaning |
|---|---|
| `research.web` (bool, outbound, default off) | "Research web search" in What can leave this Mac; switching it on needs Touch ID in the app |
| `research.web.provider` (outbound) | `{"kind": "searxng", "url": "https://…"}` — a SearXNG the person runs or trusts (JSON API, no key) |

Only words of the question leave: stop words out, secrets redacted, names of other people the record
knows removed, at most 12 words. Pages are loaded with `ingest::web::fetch` (http(s), 20 s, 10 MiB, no
cookies, no script, never a private address), extracted locally, cached 30 days (`research_web_sources.text`,
purged by the service's minute heartbeat) unless taken into the Reader. Development builds with
`dev-identity` read invented pages from `CORTEX_WEB_FIXTURES` instead (the demo record); release builds
have no such door.

## Routes

| Route | Body | Answer |
|---|---|---|
| `POST /api/research/preview` | `{question}` | `{preview: {queries, search, ai, web_ready, why_not, removed}}` |
| `POST /api/research` | `{question, depth?: quick|deep, selection?, web?: bool}` | `{run: {id, created_at, note_id, answer}}` |
| `GET /api/research` | – | `{runs: [{id, created_at, note_id, question, depth, web_used, own, web, contradictions}]}` |
| `GET /api/research/{id}` | – | `{run}` |
| `POST /api/research/{id}/note` | – | `{note_id}` — a note (`origin = generated`, `created_by = ai`), sealed as a note version by `cortex:research`, provenance for the own entries, web sources as addresses with fetch dates |
| `POST /api/research/{id}/reader` | `{n}` | `{item_id}` — web page `n` into the Reader (kept beyond 30 days) |

`answer`: `{question, depth, mode: extractive|generative, model, web_used, offline, notice, code,
sentences: [{text, cites: [{kind: own|web, ref}], mark: known|new|contradicts_decision|contradicts_dead_end,
against: {kind, id, title, reason}?}], own: [{kind, id, label, date, quote, speaker}], web: [{n, url,
domain, title, fetched_at, quote}], sent_queries, provider, local_only, dropped}`.

Lines: offline → `Web search is offline. Showing what you already know.`; a failing service →
`CX-AI-010`; asked for the web with the way out off → `CX-AI-011` and the record-only answer; no own hit →
`Nothing in your record about this yet.`; with a model, own entries of spaces that do not allow `all`
stay local → `N of your entries were used only locally`.

## MCP and CLI

- `research(question, depth?, selection?, web?)` — read class (it writes its run); own record with the
  **agent's** rights. `web: true` needs the agent's outbound right and the way out on, else
  `FEATURE_DISABLED` (`CX-AI-011: web research is off`) with the hint.
- `cortex research "…" [--depth quick|deep] [--web]` (`--json` for the run).
