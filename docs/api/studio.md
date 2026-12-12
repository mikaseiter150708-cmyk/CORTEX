# Studio API (phase 8, spec 02 §6)

Studio makes an output from a **selection** (02 §2.1): report and presentation outline (built here),
mind map, timeline, quiz, cards (handed to Learn as proposals) and the audio briefing (needs a model).
Every statement carries footnotes on verbatim words of the record; outputs are kept with the selection,
the hash of its resolved refs and a version. Code: `crates/cortex-core/src/selection.rs`,
`crates/cortex-core/src/studio/`, `crates/cortex/src/studio_api.rs`, page `app/src/studio/`. Conventions
as in `hub.md`; every route is behind the lock. Decision: `docs/DECISIONS.md` D-078.

## Selection (02 §2.1)

```json
{"kind": "search", "query": "sync server"}
{"kind": "space", "spaceId": "spc_…"}          {"kind": "project", "projectId": "prj_…"}
{"kind": "folder", "folderId": "fld_…"}        {"kind": "period", "from": "2026-11-01T00:00:00Z", "to": "2026-12-01T00:00:00Z"}
{"kind": "ids", "ids": [{"type": "record", "id": "rec_…"}, {"type": "note", "id": "note_…"}]}
{"kind": "canvas", "canvasId": "cnv_…"}        {"kind": "collection", "collectionId": "col_…"}
```

Snake case (`space_id`) is accepted too. `ids` types: `record`, `note`, `entity`, `lesson`, `decision`,
`direction`, `dead_end`, `conversation`. Resolution is the person's view (hidden, "Not mine", forgotten
and old versions never appear); at most 5,000 refs (`large` then holds the spec's sentence).

## Routes

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/studio` | – | `{outputs: [{id, format, title, label, refs_count, version, mode, dropped_statements, sources, created_at}], formats: [{key, name, needs_model}], model: null}` |
| `POST /api/studio/resolve` | `{selection}` | `{label, entries, total, large, hash}` |
| `POST /api/studio/estimate` | `{format, selection, options?}` | `{estimate: {format, label, entries, passages, input_tokens, output_tokens, seconds, target, held_back, large, needs_model, line}}` — `line` is 02 §2.2's (`No AI · on this Mac · ~1 s · 214 entries`, with a model `Uses ~38k tokens · ~40 s · Anthropic · 3 entries held back (sealed)`) |
| `POST /api/studio` | `{format, selection, options?}` | `{output: Output}` (made and kept, `created_by = human`) |
| `GET /api/studio/{id}` | – | `{output: Output}` |
| `DELETE /api/studio/{id}` | – | `{deleted: true}` |
| `GET /api/studio/{id}/markdown` | – | `{markdown}` (report: `[^n]` footnotes with the entry id; outline: `---` between slides; audio: the transcript) |
| `GET /api/studio/{id}/print` | – | `text/html`: one printable page, A4/Letter, black on white, no script, no outside resource; "Print / PDF" in the app opens the system print dialog |
| `POST /api/studio/{id}/proof` | – | `{output}`: the report sealed as an entry (`author = machine`, actor `cortex:studio`), its fingerprint in `output.fingerprint` and the footer |
| `POST /api/studio/{id}/notebook` | – | `{notebook}`: a notebook with the selection's sources (≤ 500), for chat, audio overview and quiz grading |
| `POST /api/studio/{id}/grade` | `{answers: [string]}` | `{result: {id, score, total, summary, results: [{i, given, correct, expected, graded_by, source: Footnote}]}}`; kept in `body.attempts` |

`Output`: `{id, format, title, selection, selection_hash, refs_count, options, body, mode, model,
dropped_statements, version, notebook_id, record_id, fingerprint, file_path, created_by, created_at,
live: [{n, state: live|amended|forgotten, note}]}` — `live` is 02 §2.3: a forgotten source is a
tombstone (`Forgotten on 3 December 2026`), never an error.

## Formats and options

| Format | Options | Body |
|---|---|---|
| `report` | `length`: `1 page`, `3 pages` (default), `Full`; `attach_proof`: bool | `{title, length, intro, sections: [{key, heading, items: [{label?, text, refs}]}], footnotes, mode}`; keys `summary, status, decisions, open_points, lessons, timeline, sources` |
| `outline` | `slides`: 5–25 (12) | `{title, slides: [{title, bullets (3–5, ≤ 12 words), notes: [Item]}], footnotes, mode}` |
| `mindmap` | – | the notebook mind map (`{title, root, nodes, footnotes}`) |
| `timeline` | – | the notebook timeline document |
| `quiz` | `count`: 5–50 (10) | the notebook quiz + `replaced_options` (wrong options the record holds true, replaced; 02 test 26) + `attempts` |
| `cards` | `count`: 10–200 (20), `deck` (default `Studio::<selection>`) | `{deck, proposals: [cnt_…], merges, dropped, seen_before, accepted: false, text}` — proposals wait in Learn → Review |
| `audio` | `minutes` 3/8/15, `voices` one/two, `voice` local_macos/local_model/external, `language` auto/en/de, `focus` overview/what_changed/open_questions/decisions | without a model: 400 `Needs an AI model. Choose one in Settings → AI.`; with one: `{title, options, target_words, words, chapters: [{title, start_ms}], lines, footnotes, voice: {engine, external}, duration_ms, deviation, file, transcript, short}`; the file is `Studio/<slug>.m4a` (AAC 128 kbit/s, Nero chapter marks) beside `Studio/<slug>.md` |

An external voice is refused before anything is sent when `studio.voice.external` is off, when an entry
of the selection lies in a space that does not allow `all`, or when it is Medical (`health`).

## MCP and CLI

- `studio_create(format, selection, options?)` — write class; reads the selection with the **agent's**
  rights, `created_by = machine`; answers `{id, status: done, job: null, format, title, mode,
  dropped_statements, version, text}` (the No-AI run is immediate; a model run would be a job).
- `studio_get(id)` — read class; refused (`NOT_FOUND`) when the output quotes entries the agent may not read.
- `cortex studio <format> --selection '<json>' [--options '<json>']` prints the estimate; `--yes` runs
  it (report/outline print the Markdown). `cortex studio list`, `cortex studio <std_…>`.
