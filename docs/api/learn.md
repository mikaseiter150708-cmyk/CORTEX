# Learn API (phase 8, spec/15 Part A)

Spaced repetition of Anki class inside the record: decks, note types, cards, the study queue,
cards made from the record (proposals only), statistics and the forgetting map, Anki packages, CSV,
the AnkiConnect-compatible local API and three MCP tools. Spec: `spec/15_lernen_notebooks.md` A1–A7.
Code: `crates/cortex-core/src/learn/` (logic), `crates/cortex/src/learn_api.rs` (routes),
`crates/cortex-tools/src/tools/special.rs` (MCP tools), `app/src/learn/` (pages). Decision: D-059.

## Conventions

- Base `http://127.0.0.1:<port>` with `x-cortex-token`, or the Unix socket. JSON in, JSON out; times in
  ms UTC. Errors `{"error": {"code", "message"}}` (`INVALID_ARGUMENT` 400, `NOT_FOUND` 404).
- Every route is a record route: while the record is locked it answers `423 CORTEX_LOCKED`.
- Days change at the rollover hour (setting `learn.rollover_hour`, default 4) in the Mac's time zone:
  a review card falls due at 04:00 of its day.
- Writes emit `learn.changed`; an answer also `learn.answered {card, rating}`; AnkiConnect's
  `guiBrowse`/`guiDeckReview` emit `learn.browse {query}` / `learn.review {deck}`.

## Routes

| Method | Path | Body / query | Answer |
|---|---|---|---|
| GET | `/api/learn/decks` | | `{decks: [{id, name, parent_id, filtered, new_count, learn_count, review_count, total}], proposals, due}` |
| POST | `/api/learn/decks` | `{name}` (`A::B` makes parents) | `{id}` |
| POST | `/api/learn/decks/{id}/rename` | `{name}` | `{ok}` |
| DELETE | `/api/learn/decks/{id}` | | `{notes_deleted}` (subdecks and cards go too) |
| GET / PUT | `/api/learn/decks/{id}/options` | PUT `{options?, algo?: fsrs\|sm2, retention?: 0.70–0.97, params?: [17\|19\|21]}` | `{options, algo, retention, params, filtered, optimize: {reviews, needed, optimized_at, log_loss_before, log_loss_after}}` |
| POST | `/api/learn/decks/{id}/optimize` | | `{reviews, log_loss_before, log_loss_after, rmse_before, rmse_after, kept, params}`; `INVALID_ARGUMENT` below 1,000 reviews |
| GET | `/api/learn/decks/{id}/export` | | the `.apkg` (bytes, `Content-Disposition`) |
| POST | `/api/learn/filtered` | `{name, search, limit?, reschedule?}` | `{id}` (a saved search shown as a temporary stack; `reschedule: false` = cram) |
| GET / POST | `/api/learn/note-types` | POST `{name, fields, templates: [{name, qfmt, afmt}], css?, kind?}` | `{note_types}` / `{id}` |
| POST | `/api/learn/notes` | `{note_type, deck_id, fields, tags?}` | `{id, cards}` (the person's own note: accepted at once) |
| PUT / DELETE | `/api/learn/notes/{id}` | PUT `{fields, tags?}` | `{new_cards}` / `{deleted}` |
| GET | `/api/learn/study/{deck}` | `?cram=1` | `{card: Rendered\|null, counts: {new, learn, review, total}, cram}` |
| POST | `/api/learn/answer` | `{card, rating: 1–4, duration_ms?, cram?}` | `{review_id, card, leech, suggestion, buried}` |
| POST | `/api/learn/undo` | | `{card}` (the last answer undone exactly; `null` when there is none) |
| GET | `/api/learn/cards/{id}` | | `Rendered` |
| POST | `/api/learn/cards/{id}/{bury\|suspend\|unsuspend\|flag\|comment\|reset}` | `{flag?: 0–7, comment?}` | `{ok}` |
| GET | `/api/learn/search` | `?q=<Anki search>&limit=` | `{cards: [{id, note_id, deck, front, state, due_at, interval_days, stability, lapses, reps, suspended, flag, leech}], total}` |
| GET | `/api/learn/proposals` | | `{proposals: [{id, note_type, deck, fields, front, back, source, quote, duplicate_of, similarity, quality, created_at}]}` |
| PUT | `/api/learn/proposals/{id}` | `{fields}` | `{ok}` (edit, `E`) |
| POST | `/api/learn/proposals/{id}/{accept\|reject\|merge}` | | `{cards}` / `{ok}` / `{into}` |
| POST | `/api/learn/make-cards` | `{source, deck, count?}` | `{proposals, merges, dropped: [{rule, text}], seen_before, refused}` |
| GET | `/api/learn/stats` | `?period=7\|30\|365` | `{period_days, today: {studied, seconds, retention, new}, retention, reviews, forecast[30], calendar{date: n}, intervals, decks: [{deck, reviews, retention}], minutes[30], streak, states, text}` |
| GET | `/api/learn/stability` | | `{num: [], stability: [], retrievability: []}` — the forgetting map, by `records.num` |
| POST | `/api/learn/import` | `?name=deck.apkg`, body = the package | `{import_id, decks, note_types, notes, cards, reviews, media, duplicates}` |
| POST | `/api/learn/import/csv` | `{text, name?, options?: {note_type, deck, fields: [col\|null], tags_column, tags, header, html}}` | `{import_id, notes, cards, skipped, separator}` |
| GET / PUT | `/api/learn/settings` | PUT `{rollover_hour?, lessons_to_cards?, ankiconnect?: {enabled, port}}` | `{rollover_hour, lessons_to_cards, ankiconnect, ankiconnect_key, ankiconnect_actions}` |
| POST | `/api/learn/ankiconnect` | an AnkiConnect request | an AnkiConnect answer |

`Rendered` = `{card_id, note_id, deck, note_type, kind, question, answer, css, type_answer, intervals: [4],
source: {kind, id, label, title, at}|null, card: {state, due_at, step, stability, difficulty,
interval_days, ease, reps, lapses, last_review_at, leech}, flag, comment, tags, fields: [[name, value]]}`.
Question and answer are sanitized HTML (no scripts, frames, handlers, `javascript:`), media inline as
`data:` URLs; Image Occlusion cards carry an SVG overlay (`io-active` = this card's mask, `io-covered` =
another mask in "hide all").

## Search syntax

`deck:Bio` (with subdecks) · `tag:exam` (with `tag::child`) · `is:due|new|learn|review|suspended|buried|leech|flagged|proposal`
· `flag:0–7` · `prop:ivl|due|reps|lapses|ease|s|d` with `= != < <= > >=` · `note:Basic` · `card:1` / `card:Name`
· `rated:n[:rating]` · `added:n` · `cid:`/`nid:` lists · `source:note|lesson|highlight|entity|record|conversation`
· `created:user|ai|import` · `Field:value` · plain words and `"quoted phrases"` in any field · `-` (not),
`or`, parentheses, `*` and `_` wildcards. Not built: semantic search over CORTEX inside the card search.

## AnkiConnect-compatible API

Off by default. Settings → Learn (or `PUT /api/learn/settings {"ankiconnect": {"enabled": true}}`)
switches on a listener on `127.0.0.1:8765` (AnkiConnect's port; `port` changes it) and makes a key once
(`learn.ankiconnect.key`, shown in the settings answer). Every request must carry it as `"key"`; while
the record is locked the listener answers `{"result": null, "error": "CORTEX is locked"}`. Requests and
answers are AnkiConnect's (`{"action", "version", "params", "key"}` → `{"result", "error"}`; version ≤ 4:
the bare result). Card and note ids are integers: imported cards and notes keep Anki's, others get one on
first use. The same handler answers `POST /api/learn/ankiconnect` on the main API.

Supported actions: `version`, `requestPermission`, `deckNames`, `deckNamesAndIds`, `createDeck`,
`deleteDecks` (with `cardsToo: true`), `modelNames`, `modelNamesAndIds`, `modelFieldNames`, `addNote`,
`addNotes`, `canAddNotes` (duplicate rule: same note type and first field), `updateNoteFields`,
`findNotes`, `findCards`, `cardsInfo`, `notesInfo`, `cardsToNotes`, `getTags`, `addTags`, `removeTags`,
`suspend`, `unsuspend`, `suspended`, `areSuspended`, `areDue`, `getIntervals`, `answerCards`, `guiBrowse`
(answers the card ids and opens the browser with the search), `guiDeckReview`, `guiCurrentCard` (always
`null`), `sync` (refused: CORTEX does not talk to AnkiWeb), `multi`. Anything else answers
`unsupported action …`.

## MCP tools (`POST /api/tools/{name}` gives the same answer)

- `make_cards(source, deck, count?)` — write class. Proposals from `note:…`, `lesson:…` (needs the switch
  "learn my lessons"), `highlight:…`, `entity:…`, `record:…`, `conversation:…`; each with an evidence quote
  that stands verbatim in the source. `accepted` is always `false`: nothing is due before the person
  accepts it in Review.
- `due_cards(deck?)` — read class. Due per deck and the due cards (front, stability, recall now).
- `review_stats(period: today|week|month|year)` — read class. Retention, answers, streak, weakest deck,
  the plain-text answer.

## Anki packages

Import: `.apkg` and `.colpkg` with `collection.anki21` or `collection.anki2` (schema 11), notes, note
types (built-ins reused when identical), decks with their options, cards with their scheduling state
(due days converted from Anki's `col.crt` day count to our day starts, so "due today" agrees), the
review log, the media; FSRS memory from `cards.data` (`s`, `d`) or, when absent, replayed from the review
log. Re-importing skips notes whose guid is already here. Not readable: `collection.anki21b` (Anki ≥ 2.1.50's
default, zstd-compressed schema 18 — this build carries no zstd decoder); export such a deck in Anki with
**"Support older Anki versions"** ticked. Export: one deck with subdecks as schema 11 (`collection.anki2`,
`media`, numbered media files), with scheduling, FSRS memory (`cards.data`) and review log.

## Manual acceptance test 2 (the owner): export from CORTEX, import into current Anki

Spec 15 test 2 is a documented manual import. Steps:

1. In CORTEX, Learn → Cards: make a deck `Test::Export` with at least one Basic, one Basic (and reversed),
   one Cloze with c1 and c2, one card with an image (import a small `.apkg` with a picture, or use
   AnkiConnect `addNote` with `<img src="…">` after adding the file), and study two of them (Good, Good).
2. Click **Export** on the deck row; save `Test - Export.apkg`.
3. Open the current Anki desktop (Help → About shows the version; note it), File → Import…, choose the
   file, keep the defaults, Import.
4. Check and note: no error dialog; the deck `Test::Export` exists with the same number of notes and
   cards (Browse, `deck:Test::Export`); the cloze note shows two cards; the image shows on its card; the two
   studied cards are not new (Browse → Card Info shows the review history with two entries each); with FSRS
   on in Anki, Card Info shows a stability.
5. Record the Anki version, the date and the outcome in `docs/PROGRESS.md` (phase 8, Learn, test 2).
