# Notebooks API (phase 8, spec 15 Part B)

A notebook is a view on the record: a set of sources (entries, conversations, notes, lessons, files,
folders), each switched on or off. Only activated sources are read; every statement of an answer or a
studio output is a verbatim sentence of one of them, with a footnote. Code:
`crates/cortex-core/src/notebooks/` (core), `crates/cortex/src/notebooks_api.rs` (routes), page
`app/src/notebooks/`. Conventions (token, errors) as in `hub.md`; every route is behind the lock
(423 `CORTEX_LOCKED`). Decision: `docs/DECISIONS.md` D-060.

## Routes

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/notebooks` | – | `{notebooks: [{id, title, description, sources, enabled, outputs, updated_at}]}` |
| `POST /api/notebooks` | `{title, description?}` | `{notebook}` |
| `GET /api/notebooks/{id}` | – | `{notebook: {id, title, description, created_at, updated_at, sources: [{type, id, enabled, added_at, label, units, missing}], outputs: [{id, kind, title, created_at}]}}` |
| `PATCH /api/notebooks/{id}` | `{title?, description?}` (`null` clears) | `{notebook}` |
| `DELETE /api/notebooks/{id}` | – | `{ok}` (the sources stay in the record) |
| `GET /api/notebooks/candidates` | `?q=&limit=` (1–50, 12) | `{candidates: [{type, id, label, detail}]}` |
| `POST /api/notebooks/{id}/sources` | `{id, type?}` (`type` follows from the prefix: `rec_` record, `conv_` conversation, `note_` note, `les_` lesson, `att_` file, `fld_` folder; `audio` for an `att_` with time marks; `web` answers 400 until the Reader exists) | `{notebook}` |
| `PATCH /api/notebooks/{id}/sources/{sid}` | `{enabled}` | `{notebook}` |
| `POST /api/notebooks/{id}/sources/all` | `{enabled}` | `{notebook}` |
| `DELETE /api/notebooks/{id}/sources/{sid}` | – | `{notebook}` |
| `POST /api/notebooks/{id}/chat` | `{question, focus?: [unit ids]}` | `ChatAnswer` (below) |
| `GET /api/notebooks/{id}/units/{unit}` | – | `{unit: Passage}` — the entry / note / lesson behind a footnote, only from an activated source (404 otherwise) |
| `GET /api/notebooks/{id}/guide` | – | `{guides: [{type, id, label, enabled, units, summary: [Item], topics, questions}], footnotes}` |
| `POST /api/notebooks/{id}/studio/{kind}` | `{options?}` | `{output: {id, notebook_id, kind, title, options, body, model, created_at}}` (saved) |
| `GET /api/notebooks/{id}/outputs/{oid}` | – | `{output}` |
| `DELETE /api/notebooks/{id}/outputs/{oid}` | – | `{ok}` |
| `POST /api/notebooks/{id}/outputs/{oid}/interrupt` | `{line, question}` (audio only) | `{answer: ChatAnswer, resume_at}` |
| `POST /api/notebooks/{id}/outputs/{oid}/grade` | `{answers: [string]}` (quiz only) | `{attempt_id, score, total, summary, results: [{i, given, correct, expected, graded_by, source: Footnote}]}` |
| `GET /api/notebooks/{id}/cards` | `?max=` (1–200, 20) | `{cards: [CardSuggestion]}` — nothing is stored |
| `POST /api/notebooks/{id}/research` | `{question, consent}` | without `consent: true` 400; with it `{started: false, sent: 0, reason}` (web research is not built; nothing leaves the Mac) |
| `POST /api/notebooks/{id}/export` | – | `{export: {folder, path, files, bytes}}` — a new folder `exports/cortex-notebook-<slug>-<stamp>/` with `index.html`, `notebook.json`, `audio-script-<n>.txt` |

Studio kinds (`{kind}` → stored `notebook_outputs.kind`): `study_guide` → `guide`, `faq`, `timeline`,
`briefing`, `compare` (`options: {a, b}` two activated source ids), `gaps`, `mindmap`, `slides`,
`audio` (`options: {minutes: 3|8|15, tone: casual|factual|critical, language: en|de}`), `quiz`
(`options: {count: 5..50}`).

## Shapes

- **Footnote** `{n, source_type, source_id, label, unit_type, unit_id, quote, start_char, end_char,
  date, claimed, speaker, page, time_ms}` — `quote` is exactly the unit's text from `start_char` to
  `end_char` (characters); `page` / `time_ms` jump into a PDF page or an audio transcript.
- **ChatAnswer** `{question, answer, mode, found, footnotes, sources_read, passages_read, uncited,
  removed_markers, model, refused, suggested, latency_ms}` — `answer` carries `[n]` markers; when
  the sources do not answer, the first line is "The sources in this notebook don't answer this."
  (`found: false`) followed by the closest passages.
- **Item** `{label?, text, refs}`; **Doc** (study guide, FAQ, timeline, briefing, compare, gaps)
  `{kind, title, intro, sections: [{heading, items}], footnotes, research?, mode}`.
- **MindMap** `{title, root: MindNode, nodes, footnotes}`, `MindNode {id, label, weight, refs,
  question, children}` — a click on a node asks `question` in the chat.
- **Deck** `{title, slides: [{title, bullets: [Item], chart?: {title, bars: [[label, n]]}}], footnotes}`.
- **Script** (audio overview) `{title, options, target_words, words, chapters, lines: [{i, voice
  (VOICE_A|VOICE_B), chapter, text, refs, statement}], footnotes, voice: {engine: "none", options,
  calls_made: 0, note}, short}` — every `statement` line quotes its footnote; no voice is called.
- **Quiz** `{title, questions: [{i, kind (multiple_choice|short_answer), prompt, options, answer,
  refs}], footnotes}`.

## Card suggestions for Learn

`cortex_core::notebooks::card_suggestions(conn, notebook_id, max) -> Vec<CardSuggestion>` (also
`GET /api/notebooks/{id}/cards`). Plain data, nothing is written:

```
CardSuggestion { note_type: "basic" | "cloze", front, back, quote, notebook_id,
                 source_type, source_id, unit_type, unit_id, start_char, end_char }
```

- `basic`: `front` a question ("What is mitochondria?"), `back` the answer (≤ 25 words).
- `cloze`: `front` the sentence with `{{c1::term}}`, `back` the term.
- Every suggestion passed `notebooks::studio::card_ok` (15 A4: one answer ≤ 25 words, no yes/no
  question, the question does not contain the answer; cloze has `{{c1::…}}`) and `quote` is verbatim
  in the unit (15 test 10).
- Learn maps an accepted one to `card_notes`: `note_type_id` `basic` (fields `Front`, `Back`) or
  `cloze` (fields `Text` = `front`, `Back Extra` = `""`), `source_type` = `source_type` (or
  `notebook` with `notebook_id`), `source_id`, `quote`; `created_by = 'ai'` and `accepted_at` NULL
  until the person accepts (15 test 13). Duplicate check against existing cards stays Learn's.

## CLI

`cortex notebook` (list), `cortex notebook <nbk_id>` (sources with on/off), `cortex notebook ask
<nbk_id> <question>`, `cortex notebook export <nbk_id>`; `--json` prints the route's answer.

No MCP tools: spec 07 and 15 name none for notebooks (15 names `make_cards`, `due_cards`,
`review_stats` for Learn).
