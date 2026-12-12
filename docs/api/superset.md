# Canvas board, Collections & types, Outliner — routes for the app

Phase 8 (spec 02 §3–§5, D-077). Code: `crates/cortex/src/superset_api.rs` (routes),
`crates/cortex-core/src/{canvas,collections,outline,superset}` (logic), MCP tools in
`crates/cortex-tools/src/tools/superset.rs`, the app in `app/src/{board,collections,outline,superset}`.

All routes sit behind the lock guard (`423 CORTEX_LOCKED` while locked) and need the service token.
Errors are `{"error": {"code", "message", "hint"}}`. Routes that write the person's record (marked
**P**) answer `409 NEEDS_CONFIRMATION` to any client that is not the person (the app's window or an
interactive terminal); agents use the MCP tools, where their writes are `author = machine`, cards
`created_by = ai`, and field values only suggestions.

The spec names the board routes `/v1/canvas…`; every other route of the service is `/api/…`, so these
are too (D-077).

## Canvas board (02 §3)

Boards are open JSON Canvas files at `<vault>/Canvas/<slug>.canvas` (the vault is `vault.path`, else
`<home>/vault`). The file is the truth for positions; `canvases` / `canvas_cards` are its index.
CORTEX data stays in the sub-object `cortex` of a node or edge: `ref {type, id}` (a window on an
object), `record_id` + `seq` (a text card's own entry), `link_id` (an arrow that is a link),
`created_by: "ai"` and `fill` (cards of a fill). Other programs ignore it; fields CORTEX does not know
stay as they are.

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/canvas` | | `{boards: [Info]}` newest first; `Info = {id, name, file, cards, created_by, updated_at}` |
| `POST /api/canvas` **P** | `{name}` | `{board: Info}` — an empty file |
| `GET /api/canvas/{id}` | | `{board: Board}` (below); reads the file now and indexes it again when it changed outside |
| `PATCH /api/canvas/{id}` **P** | `{name}` | `{board: Info}` |
| `GET /api/canvas/{id}/hash` | | `{hash}` — the app looks every 2 s; a hash it did not write means the file changed in another app |
| `PUT /api/canvas/{id}/layout` **P** | `{doc, base}` | `{hash, conflict, inbox}` — the board after a move (layout, no ledger entry). `base` is the hash it was opened with; when the file changed outside since, this version wins and the other is kept as `conflict` (`Canvas/<slug>.conflict-YYYY-MM-DD-HHMMSS.canvas`) with an Inbox card `canvas_conflict`. Words of text cards must be their entries' words (they change through the card route) |
| `POST /api/canvas/{id}/cards` **P** | `{refs?: [{type, id}], text?, url?, file?, x?, y?, group?}` | `{cards: [node ids]}` — `text` is sealed as an entry (`author = human`); `group` frames the new cards |
| `DELETE /api/canvas/{id}/cards` **P** | `{keys}` | `{removed}` — the cards leave this board; notes and entries stay, the arrows touching them go (their links stay) |
| `PUT /api/canvas/{id}/cards/{key}` **P** | `{text}` | note card: the note's new version (`amend`); text card: a new version of its entry; group: its label |
| `POST /api/canvas/{id}/groups` **P** | `{keys, label}` | `{group}` (`⌘G`) |
| `POST /api/canvas/{id}/arrows` **P** | `{from, to, from_side?, to_side?}` | `{arrow, toast}` — between two objects a link `relates_to` (`origin = canvas`), toast `Linked` |
| `PATCH /api/canvas/{id}/arrows/{edge}` **P** | `{rel}` | `{arrow}` — `relates_to`, `mentions`, `contradicts`, `caused`, `fixed_by`, `part_of`, `supersedes` |
| `DELETE /api/canvas/{id}/arrows/{edge}?everywhere=true` **P** | | `{removed}` — without `everywhere`: `Remove arrow only`; with it: `Remove link everywhere` (the link and every arrow for it on every board) |
| `POST /api/canvas/{id}/arrange` **P** | `{by: time\|phase\|cluster\|grid}` | `{doc}` — positions only; the app morphs in 800 ms |
| `POST /api/canvas/{id}/fill` **P** | `{question, selection?}` | `{proposal}` — a preview, nothing drawn |
| `POST /api/canvas/{id}/fill/{fid}/keep` **P** | `{keys: null \| [keys]}` | `{kept, groups, arrows, text}` — `Keep all` / `Keep selected` |
| `POST /api/canvas/{id}/fill/{fid}/discard` **P** | | `{discarded}` |
| `POST /api/canvas/{id}/fill/{fid}/undo` **P** | | `{removed}` — every card, frame and arrow of the fill |
| `GET /api/canvas/{id}/export` | | `{file, text}` — the open file itself |

`Board = {info, hash, cards: [Card], arrows: [Arrow], doc, damage, problems, banner}`

* `Card = {id, kind: text|file|link|group, x, y, width, height, label, ref, live, created_by, fill, color}`;
  `live = {type, id, title, excerpt, at, author, verified, tombstone, version}` is the object **now**
  (02 §2.3); a forgotten entry has `tombstone: "Forgotten on 3 Dec 2026"`.
* `Arrow = {id, from, to, from_side, to_side, label, link_id, rel, created_by}`.
* `damage = {line, column, message, text}` when the file does not parse (02 §3.4); then `cards` is
  empty and every change is refused with the line and column.
* `problems`: what another program would trip over (JSON Canvas 1.0: duplicate ids, missing fields,
  edges to missing nodes).
* `banner = {fill_id, cards, groups, text: "Your AI laid out 48 cards in 4 phases"}` while the newest
  kept fill is on the board.

`proposal = {fill_id, question, selection, selection_hash, found, cards: [{key, ref, live, x, y, width,
height, group}], groups: [{key, label, x, y, width, height}], arrows: [{key, from, to, rel}], text,
model: {would_send, held_back, wired}}`. At most 60 cards; phases split where nothing happened for
more than 14 days. `model` says what a model would be given (titles and excerpts of objects visible
to a cloud destination; `held_back` were kept back: sealed category or a space whose AI access is
not `all`). No model is wired in this build (`wired: false`): the life line decides the phases.

`selection` (02 §2.1): `{kind: folder, folderId}`, `{kind: space, spaceId}`, `{kind: project, projectId}`
(id or name), `{kind: period, from, to}`, `{kind: search, query}`, `{kind: ids, ids: [{type, id}]}`,
`{kind: collection, collectionId}`, `{kind: canvas, canvasId}`; resolved to at most 5,000 objects
(`Selection is large (12,480 entries). Narrow it or let CORTEX pick the 5,000 most relevant.`) with a
SHA-256 over the sorted references.

## Types and values (02 §4.1–§4.4)

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/types` | | `{types: [TypeInfo]}` — the twelve standard types first (02 §4.3), then own ones |
| `GET /api/types/{key}` | | `{type}` (key, name or plural) |
| `POST /api/types` **P** | `{label, plural?, mark?, color?}` | `{type}` — key `typ_…`; `mark` one letter, `color` `palette:0`…`palette:11` |
| `PATCH /api/types/{key}` **P** | `{label?, plural?, mark?, color?, template?}` | `{type}`; `template = {fields: {key: value}, body}` (a date `today` is the day the entity is made) |
| `DELETE /api/types/{key}` **P** | | only an own type no entity uses |
| `POST /api/types/{key}/fields` **P** | `{label, field_type, key?, options?, required?, sensitive?}` | `{field}` |
| `PATCH /api/types/{key}/fields/{field}` **P** | `{label?, options?, sort?, required?}` | `{field}` |
| `DELETE /api/types/{key}/fields/{field}` **P** | | own fields only |
| `POST /api/entities` **P** | `{type, name}` | `{entity: {id, type, name, record_id, ledger_seq}}` — sealed `New Book: Dune`; the template's values come with it |
| `PUT /api/entities/{id}/fields/{field}` **P** | `{value, valid_from?}` | `{value_id, record_id, ledger_seq, changed}` — the person's value, sealed (`add`, later `amend`); the one before is closed at `valid_from` (or now); `null` clears; the same value again changes nothing. A Board card moved to another column comes here |
| `GET /api/entities/{id}/fields/{field}` | | `{history: [{id, value, display, source, status, confidence, valid_from, valid_to, recorded_at, record_id, current, evidence}]}` |
| `POST /api/values/{vid}/accept` **P** | | the suggestion becomes the person's value (sealed), its evidence stays |
| `POST /api/values/{vid}/reject` **P** | | remembered: never suggested again |

`TypeInfo = {key, label, plural, mark, color, standard, builtin, count, template, fields: [Field]}`;
`Field = {id, type_key, key, label, field_type, options, choices, ref_type, multiple, max, storage,
sort, required, sensitive, ai_fill, builtin}`.

Field types (02 §4.2): `text`, `number`, `date` (also `today`, `next friday`, `in 3 days`), `datetime`,
`select`, `multi_select`, `entity_ref` (`{"entity_id"}` or a list), `url`, `checkbox`, `rating`
(0–5), `duration` (seconds; `1h 20m`), `file` (`{"path": "Attachments/…"}` inside the vault),
`rollup` (counted, never set): `{"rollup": {"of": mentions|notes|decisions|directions|refs|links|
highlights|mention_days, "agg": count|sum|min|max|latest, …}}` — `refs` with `type`, `field` and,
for `sum`/`min`/`max`, `value` (a number field of the referring entities).

Suggestions (02 §4.4): ≥ 0.8 set (`source = ai`), 0.6–0.8 a ghost value and an Inbox card
`field_suggestion`, below dropped. A value with `source = user` is never replaced; sensitive fields
(Person `email`) take no suggestion and never go to a model or into the vault file.

## Collections (02 §4.5)

| Route | Body | Answer |
|---|---|---|
| `POST /api/collections/query` | `{q, sort?: ["rating:desc", "name"], group?, limit?, offset?}` | `{types, columns, rows, total, groups, suggestions, view_hint, terms}` |
| `POST /api/collections/export` | the query + `format: csv\|md\|json` | `{text}` |
| `POST /api/collections/fill` **P** | `{type, scope?: [ent ids]}` | `{entities, proposed, set, asked, skipped, kept_persons}` — the job `fill_fields` (rules, no model) |
| `POST /api/collections/vault` **P** | `{type?}` | `{written, read_back}` — typed entities as notes with frontmatter in `Cortex/Collections/<plural>/`, after reading back what was changed there |
| `GET /api/collections` | | `{collections: [Saved]}` |
| `POST /api/collections` **P** | `{name, query, view, view_config}` | `{collection}` |
| `GET\|PATCH\|DELETE /api/collections/{cid}` | | `{collection}` |

Filter syntax: `type:Book status:reading rating>=4 author:"Ursula" -tag:essay since:2026-01-01`;
`key:value`, `key>=n`, `key<=n`, `key>n`, `key<n`, `key!=v`, a leading `-` negates, `type:` (several are
OR), `tag:`, `since:`/`until:` (first seen), `name:`, `is:suggested`, `has:key`; bare words must be
in the name. `Row = {id, name, type, cells: {key: Cell}, first_seen, last_seen, mentions, tags, cover}`;
`Cell = {field, value, display, source: user|ai|import|rollup, confidence, value_id, valid_from,
has_history, ghost: {id, value, display, confidence, evidence: [{record_id, quote, at}]} | null}`.
`view_hint` is `list` above 2,000 rows.

## Outliner (02 §5)

| Route | Body / query | Answer |
|---|---|---|
| `GET /api/outline/{note}` | | `{outline: {note_id, title, mode, version, blocks: [Block]}}` blocks in document order |
| `POST /api/outline/{note}/mode` **P** | `{mode: document\|outline}` | `{outline}` — `⌘⇧O`; the first switch takes the note's text over as blocks |
| `POST /api/outline/{note}/blocks` **P** | `{after?, parent_id?, text?}` | `{block, committed}` — `Enter`; with `text` and no `after`: appended at the end and sealed (`cortex block append`) |
| `PUT /api/blocks/{id}` **P** | `{text}` | `{block_id, changed, record_id, seq, version}` — one sealed entry (`add`, then `amend`), none for the same words |
| `POST /api/blocks/{id}/move` **P** | `{op: indent\|outdent\|up\|down\|to, parent_id?, index?}` | `{outline}` — structure, never a ledger entry |
| `POST /api/blocks/{id}/collapse` **P** | `{collapsed}` | `⌘.` |
| `DELETE /api/blocks/{id}` **P** | | `{outline}` — out of the note; its sealed versions stay |
| `GET /api/blocks/{id}?version=n` | | `{block: {id, note_id, note_title, text, version, current_version, edited, versions, referenced_by, missing}}` |
| `GET /api/blocks/search?q=` | | `{blocks: [{id, text, note_title, note_id}]}` (the `((` search) |

`Block = {id, parent_id, sort, depth, text, record_id, seq, version, verified, collapsed, has_children,
referenced_by, edited_at}`. Block ids are `blk_` + 10 lower-case base32 characters; in the file they
are ` ^blk-…` once a block is dated or referenced; `((blk_…))` becomes `[[Note#^blk-…]]` and
`!((blk_…))` `![[Note#^blk-…]]`.

The app commits a block after 2 s without a change, when the cursor leaves it and when the note
closes (02 §5.2) — `app/src/outline/model.ts` `makeWriter`.

## MCP tools and CLI

| MCP | CLI | Same as |
|---|---|---|
| `canvas_create(name)` | `cortex canvas new <name>` | `POST /api/canvas` (`created_by = ai` from MCP) |
| `canvas_add(canvas_id, refs[], group?)` | `cortex canvas add <cnv> <id>…` | `POST /api/canvas/{id}/cards` (refs the client may read only) |
| `canvas_fill(question, selection?)` | `cortex canvas fill <cnv> <question> [--keep]` | MCP: a new board with a preview the person keeps; CLI (the person): preview, `--keep` keeps it |
| — | `cortex canvas`, `cortex canvas export <cnv>` | list, the file |
| `collection_query(filter, sort?, limit?)` | `cortex collection query '<filter>' [--sort]` | `POST /api/collections/query` (MCP: readable spaces only, sensitive fields left out) |
| `set_field(entity_id, field, value)` | — | a suggestion (`source = ai`) for the person to accept |
| — | `cortex types list`, `cortex types add-field <type> <label> <field_type> [--options]` | `GET /api/types`, `POST /api/types/{key}/fields` |
| `get_block(id, version?)` | `cortex block show <blk> [--version n]` | `GET /api/blocks/{id}` |
| `append_block(note_id, text, parent_id?)` | `cortex block append <note> <text> [--parent]` | MCP: `author = machine`; CLI (the person): `author = human` |
