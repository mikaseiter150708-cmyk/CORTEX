# Hub API (stage 3.2)

The routes behind the Bring-in hub: sources and their actions, discovery, Record Live, export
requests, the Downloads watcher, exclusion rules and "Not mine". Spec: `spec/04_import.md` §10–§14,
`spec/07_mcp_cli_proxy_technik.md` §7. Code: `crates/cortex/src/hub_api.rs` (routes),
`crates/cortex-core/src/{hub,discover,downloads,live,exclude,not_mine}.rs` (logic).

## Conventions

- Base `http://127.0.0.1:<port>` with header `x-cortex-token`, or the Unix socket. JSON in, JSON out.
- Times are milliseconds since the epoch (UTC) unless a field says otherwise.
- Errors: `{"error": {"code", "message", "retryable", "hint"?}}`.

| HTTP | `code` | When |
|---|---|---|
| 400 | `INVALID_ARGUMENT` | bad body, unknown action or service, rule syntax error, unknown file format (`E_FORMAT_…` in the message) |
| 404 | `NOT_FOUND` | unknown id, path that does not exist |
| 409 | `CONFLICT` | the action is not possible in the source's or request's state (`action_not_allowed: …`) |
| 409 | `FEATURE_DISABLED` | scan on a service that has no places to look at |
| 409 | `NEEDS_CONFIRMATION` | a rule or a "Not mine" mark sent by someone who is not the person (see below) |

**Who is the person.** Requests with the app token, and CLI calls from an interactive terminal, count
as the person. Writing exclusion rules and "Not mine" marks is theirs alone; every other caller gets
`NEEDS_CONFIRMATION`. All other routes here are open to every caller of the API.

**Events** (`GET /api/events`, server-sent): the hub adds

| Event | Data |
|---|---|
| `source.state` | `{source_id, status, failed?}` — after every action, scan, job start and job end |
| `live.state` | `{on}` after the switch changed, `{low_disk: "paused" \| "resumed"}` |
| `export.arrived` | an export with an open request was found; its import is queued (`Arrival`, `what = "imported"`) |
| `export.found` | an export nobody asked for is offered in the hub (`what = "offered"`) |
| `export.needs_user` | a file needs the person, e.g. a password-protected ZIP (`what = "needs_user"`) |
| `export.expired` | `{request}` |
| `exclusion.changed` | `{rule}` |
| `not_mine.changed` | `{id, marked}` |

Job progress comes with the existing `job.progress`, `job.done`, `job.failed`.

## The source object

```json
{
  "id": "src_…", "kind": "claude_code", "label": "Claude Code",
  "group": "ai_agents",
  "path": "/…/.claude/projects",
  "status": "discovered",
  "actions": ["bring-in", "keep-out", "later"],
  "live_capable": true, "watch": false,
  "whose_words": "mine", "asks_whose": false,
  "estimate": {"files": 1140, "bytes": 114285714, "unit": "sessions", "records": 48000,
               "seconds": 360, "capped": false, "label": "1,140 sessions · ~48k entries · 6 min"},
  "stats": {"records": 0},
  "records": 0,
  "later_until": null,
  "error_code": null, "error": null,
  "job": {"id": "job_…", "type": "import_path", "status": "done", "progress": 1.0, "detail": {}},
  "discovered_at": 1796115600000, "last_scan_at": 1796115600000, "last_import_at": null
}
```

- `group`: `ai_agents` · `notes` · `exports` · `files` (04 §13.1).
- `path` is `null` for a row that only stands for an export request.
- `actions` is what the state allows right now — show exactly these buttons.
- `estimate` is `null` for sources that were not found by a scan. `records` and `seconds` are `null`
  when no factor is known for the kind yet; `label` is ready to show.
- `stats` after an import: `records`, `new`, `duplicates`, `versions`, `excluded`, `conversations`,
  `empty`, `skipped`, `unknown_types`, `warnings` (count per code), `cancelled`.
- `records`: entries of this source in the record now.
- `error_code` / `error`: code of 04 §18 and the sentence to show (`E_FORMAT_EMPTY`, `E_NOT_READABLE`,
  `E_NOT_FOUND`, `E_JOB`).

### States and actions (04 §13.2)

| `status` | `actions` | Notes |
|---|---|---|
| `discovered` | `bring-in`, `keep-out`, `later` | |
| `awaiting_authorship` | `whose` | only for `obsidian`, `markdown`, `docx`, `pdf`, `csv` |
| `later` | `bring-in`, `keep-out` | back to `discovered` when `later_until` has passed, at most twice |
| `kept_out` | `bring-in` | "Bring it in after all" removes the keep-out rule |
| `queued`, `importing` | `pause`, `cancel` | |
| `paused` | `resume`, `cancel` | |
| `watching` | `stop-watching`, `import-again`, `pause` | |
| `up_to_date` | `import-again`, `watch` | `watch` only when `live_capable` |
| `partial`, `error` | `import-again` | "Try again" |
| `not_readable` | `remove` | |
| `missing` | `locate`, `remove` | |
| `request_expired` | `remove` | "Dismiss"; "Request again" is `POST /api/exports/{id}/again` |
| `export_requested` | — | see export requests |
| `needs_identity`, `needs_permission`, `removed` | — | not reached by phase 3 sources |

## Sources

| Method | Path | Body | Answer | Errors |
|---|---|---|---|---|
| GET | `/api/sources` | – | `{sources: [Source], record_live: Live, downloads: {watch, armed}, places: {known, invented}}` | – |
| POST | `/api/sources/scan` | – | the same as GET plus `scan: {found: [id], updated: [id], missing: [id], back: [id]}` | 409 `FEATURE_DISABLED` |
| POST | `/api/sources` | `{path, kind?}` | `Source` (status `discovered`) | 404 path, 400 `E_FORMAT_UNKNOWN` / `E_FORMAT_AMBIGUOUS` |
| GET | `/api/sources/{id}` | – | `Source` | 404 |
| PATCH | `/api/sources/{id}` | `{watch?: bool, whose_words?: "mine" \| "mixed" \| "others"}` | `Source` | 400, 404, 409 |
| POST | `/api/sources/{id}/{action}` | see below (optional) | `{source: Source, job: "job_…" \| null, rule: "exc_…" \| null}` | 400 unknown action or bad body, 404, 409 `CONFLICT` |

- **scan** is S0: it looks at the known places, counts files and bytes, and writes what it finds as
  `discovered`. It reads no content and imports nothing. Call it when the app starts and on "Scan
  again". `places.known = false` means this service has no places (a development service without an
  invented home); scan then answers 409.
- **POST /api/sources** is "Add anything": a file or folder the person chose becomes a source.
  Without `kind` the path must be recognised with certainty; otherwise ask the person (candidates:
  `POST /api/import/detect`) and pass `kind`.
- **PATCH** `whose_words` counts for what is imported from now on; entries already sealed keep their
  author. `watch: true/false` is the same as the actions `watch` / `stop-watching`.
- `places.invented = true`: the service looks at an invented home (`CORTEX_DISCOVERY_HOME`), not the
  person's. Worth a small "demo data" mark in development.

### Actions

| `action` | Body | Effect |
|---|---|---|
| `bring-in` | `{whose?}` | queues the import (`job`). A kind that asks whose words goes to `awaiting_authorship` first unless `whose` is given |
| `whose` | `{whose: "mine" \| "mixed" \| "others"}` | answers "Whose words are these?" and queues the import |
| `keep-out` | – | writes the keep-out rule (`rule`), status `kept_out`; entries already there are hidden by a job (`job`) |
| `later` | `{later_until?: ms}` | default: seven days from now |
| `pause` | – | the source's jobs pause; a watched source is no longer read |
| `resume` | – | paused jobs continue; a paused watch catches up with a job first |
| `cancel` | `{hide?: bool}` | jobs are cancelled. Sealed entries stay: status `partial` (or `discovered` if there are none, `up_to_date` for a paused watch). `hide: true` hides the entries already brought in (`job`, can be undone under "Not mine") |
| `stop-watching` | – | `up_to_date`, not read live any more |
| `watch` | – | `watching` |
| `import-again` | – | queues the import again; what is already there is recognised, nothing doubles |
| `locate` | `{path}` | a `missing` source gets its new path |
| `remove` | – | off the list (`removed`); entries stay |

`whose`: `mine` → entries are `user` / `human`; `mixed` → `user` / `human`, sections that name a
source (`Source:`, `Quelle:`, `via …`, a lone URL line) are `other` / `quoted`; `others` → `other` /
`quoted`.

Only Claude Code is `live_capable` today. Every other source is read once per import; "Import
again" brings in what is new.

## Record Live

| Method | Path | Body | Answer |
|---|---|---|---|
| GET | `/api/live` | – | `Live` |
| POST | `/api/live` | `{on: bool}` | `{on, changed, gap_seconds?}` |
| GET | `/api/live/gaps?limit=100` | – | `{gaps: [{id, started_at, ended_at, seconds, reason, start_seq, end_seq}]}` newest first |

`Live` = `{on, since, recording, paused_by, open_gap}`:

- `on` — the switch (off until the person switches it on); `since` is RFC 3339.
- `recording` — false while off, and while `paused_by = "low_disk"` (less than 1 GiB free: recording
  pauses by itself and continues when there is room).
- `open_gap` — `{started_at, reason}` while a gap is open.
- Gap `reason`: `user` (switched off), `service_down` (the service was not running; the gap reaches
  back to its last heartbeat), `low_disk`. `ended_at` / `seconds` are `null` while it is open.

Switching Record Live on does not read a source the hub still asks about: a source is watched only
once it was brought in (`watching`).

## Export requests and Downloads

| Method | Path | Body | Answer | Errors |
|---|---|---|---|---|
| GET | `/api/exports/services` | – | `{services: [Service]}` | – |
| GET | `/api/exports` | – | `{requests: [Request], watch_downloads, armed}` | – |
| POST | `/api/exports` | `{service: "chatgpt" \| "claude" \| "gemini"}` | `{request: Request, source_id, service: Service, already}` | 400 unknown service |
| POST | `/api/exports/{id}/cancel` | – | `{request: Request}` | 404, 409 not waiting |
| POST | `/api/exports/{id}/again` | – | like `POST /api/exports` | 404, 409 still waiting |
| POST | `/api/exports/{id}/file` | `{path}` | `{request: Request, source_id, job}` | 400 no path / not an export of that service, 404, 409 not waiting |
| GET | `/api/downloads` | – | `{watch, armed, folder_known, seen: [{fingerprint, path, kind, seen_at}]}` | – |
| PUT | `/api/downloads` | `{watch: bool}` | like GET | – |
| POST | `/api/downloads/scan` | – | `{arrivals: [Arrival]}` | – |

- `Service` = `{service, label, kind, url, steps: [string], typical_wait, file}`. Open `url` in the
  browser and show `steps` next to it; the service itself opens nothing.
- `Request` = `{id, service, requested_at, expires_at, status, matched_path, matched_at, job_id}` with
  `status` `waiting` · `matched` · `expired` (after 14 days) · `cancelled`.
- A request creates a source in state `export_requested` (`source_id`). When the file arrives the
  same source gets the path and goes `queued` → `importing` → `up_to_date`. Cancelling takes the
  source off the list.
- `armed`: the Downloads watcher runs only while a request waits or `watch` is on (default off).
- `Arrival` = `{what: "imported", request, service, source_id, job, path}` ·
  `{what: "offered", kind, source_id, path}` (the source is `discovered`; nothing happens without
  "Bring it in") · `{what: "needs_user", code, message, path}`.
- `POST /api/downloads/scan` is one look now. A file is taken on the first look after its size stood
  still for three seconds, so a fresh file needs two looks; the watcher looks every three seconds by
  itself while armed.

## Exclusion rules (04 §10)

| Method | Path | Body | Answer | Errors |
|---|---|---|---|---|
| GET | `/api/exclusions` | – | `{rules: [Rule]}` oldest first | – |
| POST | `/api/exclusions/preview` | `{rule}` or `{type, value, action?}` | `{rule, action, kind, parsed, records, conversations, approximate, sentence}` | 400 syntax (message names the column) |
| POST | `/api/exclusions` | `{rule}` or `{type, value, action?}`, plus `existing?: "hide" \| "leave"` | `{rule: Rule, preview, job: "job_…" \| null}` | 400 syntax / exists already, 409 `NEEDS_CONFIRMATION` |
| PATCH | `/api/exclusions/{id}` | `{rule?, enabled?}` | `{rule: Rule}` | 400, 404, 409 `NEEDS_CONFIRMATION` |
| DELETE | `/api/exclusions/{id}?restore=1` | – | `{deleted: true, brought_back: Back}` | 404, 409 `NEEDS_CONFIRMATION` |
| POST | `/api/exclusions/{id}/bring-back` | – | `Back` | 404, 409 `CONFLICT` (rule still on), 409 `NEEDS_CONFIRMATION` |

- `Rule` = `{id, kind, rule, parsed, action, enabled, retroactive, hits, affected, ledger_seq,
  created_by, created_at}`; `action` is `keep-out` · `hide` · `seal-only`; `affected` is the number
  for "Bring these N entries back".
- `{type, value, action?}` is the form without syntax: `type` is a field of the rule language
  (`source`, `path`, `project`, `conversation`, `title`, `speaker`, `sender`, `chat`, `folder`, `tag`,
  `app`, `before`, `after`, `lang`) or `keyword` / `regex`; `action` defaults to `keep-out`.
- `sentence` is the preview line ("This rule matches 1,204 existing entries in 37 conversations and
  will apply to everything new."); `approximate` means it was counted on a sample.
- `existing`: `hide` (default, 04 §10.3 "Hide them") applies the rule to what is already there
  through a job; `leave` only counts for what arrives.
- `DELETE` brings back what the rule hid unless `restore=0`.
- `Back` = `{restored, ai_restored, still_hidden, remaining}`; `remaining > 0` means call
  `bring-back` again (5,000 entries per call).

## "Not mine" (04 §11)

| Method | Path | Body | Answer | Errors |
|---|---|---|---|---|
| GET | `/api/not-mine?all=1` | – | `{marks: [Mark]}`; with `all=1` also the ones that were undone | – |
| POST | `/api/not-mine` | `{id}` — `conv_…`, `rec_…`, `src_…` or `prj_…` | `{mark: Mark, already, conversations, records, hidden_records, chunks_removed, retracted, notes_affected, rederive, ledger_seq}` | 400 other id, 404, 409 `NEEDS_CONFIRMATION` |
| DELETE | `/api/not-mine/{id}` | – (`id` = the mark `nmm_…` or what was marked) | `{mark: Mark, restored_records, still_hidden, conversations, restored_derived, notes_affected}` | 404 not marked, 409 `NEEDS_CONFIRMATION` |

`Mark` = `{id, scope, scope_id, records, marked_at, undone_at, ledger_seq, undo_seq, created_by}` with
`scope` `conversation` · `record` · `source` · `project`.

## Command line

| Command | Route |
|---|---|
| `cortex sources` / `cortex sources scan` | `GET /api/sources` / `POST /api/sources/scan` |
| `cortex live on\|off\|status` | `/api/live` |
| `cortex exclude list` | `GET /api/exclusions` |
| `cortex exclude add "<rule>"` (or `--type T --value V`), `--past` to also hide what is there | `POST /api/exclusions` |
| `cortex exclude remove <id>` | `DELETE /api/exclusions/{id}` |
| `cortex not-mine <id>` / `--undo` | `POST /api/not-mine` / `DELETE /api/not-mine/{id}` |

All take `--json`. `exclude add|remove` and `not-mine` work from the person's own terminal only.

## Not here yet

- Changing `whose_words` does not re-mark entries that are already sealed (04 §13.3
  `author_override`).
- "Delete the export file from Downloads?" (04 §14.1 step 5) has no route.
- Services of 04 §14.2 other than ChatGPT, Claude and Gemini.
- Live watching for sources other than Claude Code.
