# Reader API (phase 8, spec 02 §8)

Saved articles, read in the CORTEX look, highlighted and annotated; a Daily Review brings a few
highlights back each day and turns any into a Learn cloze card. Code: `crates/cortex-core/src/reader/`,
`crates/cortex/src/reader_api.rs`, pages `app/src/reader/` (Files → Reader, Review → Daily Review).
Decision: D-078.

- A page is loaded **once, when the person clicks Save** (or names it in `cortex reader save`); an agent
  only through MCP `reader_save`, and only with `reader.agent_fetch` on (outbound, default off).
- Every paragraph is a record: `speaker = other`, `author = quoted`, source `reader`; the article is an
  entity of type `article` with its `reader_items` row; the cleaned original stays in the encrypted database.
- A highlight is the person's act: a record `author = human` sealed with the marked words in quotation
  marks and their source (`“…” — Title · address`); the `highlights` row anchors it to the paragraph and
  character range (characters = Unicode scalar values). A margin note is the person's own record linked
  `relates_to` to the highlight. Reading progress is layout (no ledger entry).
- CONNECTED: up to five own entries (not Reader text) that match the paragraph, lexical cosine ≥ 0.2
  until an embedder is wired (02 says 0.7 on embeddings).

## Routes

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/reader` | – | `{items: [Item]}` newest first; `Item = {id, title, url, site, kind, saved_at, progress, position, paragraphs, highlights, conversation_id}` |
| `POST /api/reader/save` | `{url}` \| `{html, url?}` \| `{text, title?}` \| `{path}` (`.html`, `.txt`, `.md`, `.pdf`) | `{item}`; a known address loads nothing again |
| `GET /api/reader/{id}` | – | `{article: {item, paragraphs: [{i, record_id, text, heading, highlights: [Highlight]}]}}` |
| `POST /api/reader/{id}/progress` | `{progress: 0–1, position}` | `{ok}` |
| `POST /api/reader/{id}/highlights` | `{paragraph, start, end}` | `{highlight}` |
| `POST /api/reader/highlights/{hl}/note` | `{text}` | `{highlight}` with `notes` |
| `GET /api/reader/highlights` | `?q=&since=&limit=` | `{highlights: [Highlight]}` |
| `GET /api/reader/connected/{rec}` | – | `{connected: [{record_id, text, created_at, conversation, score}]}` |
| `GET /api/reader/review` | – | `{review: {day, cards: [{highlight, since: [Connected]}], drawn, done, total, empty}}` |
| `POST /api/reader/review/{hl}` | `{action: keep|less|card|done}` | `{highlight, card_note_id, action}` |

`Highlight = {id, item_id, title, url, paragraph_id, start, end, text, record_id, ledger_seq, strength,
notes: [{record_id, text, created_at}], card_note_id, created_at}`.

## Daily Review

From 04:00 (local) `reader.review.count` highlights (5, 3–15) are drawn without replacement by weight
`age × (1 + connected_new) × strength` (age = days since last shown / 30, at most 1; connected_new = own
entries after the highlight that match it, at most 5) with the day as seed (Efraimidis–Spirakis keys
from SHA-256), and the day's draw is kept (`reader.review.session`), so acting on one does not change
the others. Keep ×1.25, Less often ×0.8 (strength 0.25–4); Turn into card makes a cloze card (the
longest content word of the highlight is the gap, deck `Reader`, source the highlight, accepted at
once). Nothing due: `Nothing to review today. 214 highlights rest until they matter again.`

## MCP and CLI

- `reader_save(url)` — write class, `FEATURE_DISABLED` until the person allows it.
- `highlights(query?, since?)` — read class; only highlights the agent may read.
- `cortex reader [list]`, `cortex reader save <url|file>`, `cortex reader review`, `cortex reader highlights [query]`.
