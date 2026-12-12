# Table builder, Saved Tables, exports (`/api/tables/*`)

Routes of `crates/cortex/src/tables_api.rs`, logic in `cortex_core::tables` (08 §5.15, §5.1 items 9–10).
All are record routes: behind the lock guard (423 `CORTEX_LOCKED` while locked), the page calls them only
after the sign-in.

## Counting

`GET /api/tables/dimensions` → `{"dimensions": [{"dim": "month", "label": "Month", "time": true}, …]}`

Properties: `month week day year weekday hour` (time) and `space project folder source speaker kind author tag`.
`kind` is labelled "What it is" (the "Intent" of the START FROM template). Folder = primary membership;
an entry with two tags counts under both.

`GET /api/tables/values?dim=space&limit=200` → `{"dim", "values": [{"key", "label", "count"}]}` (largest first).

`POST /api/tables/count` with a `Config`:

```json
{ "across": {"dim": "month", "order": "date", "hide": [], "merge": [{"keys": ["a", "b"], "label": null}], "largest": 0},
  "down":   {"dim": "project"},
  "filter": {"dim": "space", "keys": ["spc_…", ""]},
  "from": "2026-03-01", "to": "2026-11-30" }
```

`down`, `filter`, `from`, `to`, and every axis field but `dim` are optional. `order`: `date` (time axes by
date, others by first appearance), `count` (default of non-time axes), `name`. Key `""` = "none" (Not in a
space, No project, …). `largest: n` keeps the largest n values and folds the rest into `~other`
("Other"); merged values get keys `~m0`, `~m1`, …. More than 400 values on an axis fold into "Other".

Answer:

```json
{ "across": {"dim": "month", "label": "Month", "values": [{"key": "2026-03", "label": "Mar 2026", "count": 812}], "hidden": []},
  "down":   {"dim": "project", "label": "Project", "values": […], "hidden": […]},
  "cells": [[…]],            // cells[i][j]: down value i × across value j
  "total": 4210, "entries": 4210, "max": 812,
  "question": "How many entries by project and month?",
  "answer": "4,210 in all over 9 months and 6 projects. The largest cell is Atlas sync engine in May 2026, with 812." }
```

Counted entries: current, not hidden, not in a conversation marked "Not mine" (the canvas' set). Each entry
counts once per cell (`COUNT(DISTINCT)` where a property is multi-valued; merges and "Other" are mapped
before counting, so they are exact too). Every cell is checked against an independent SQL reference in
`crates/cortex-core/tests/tables.rs`.

## Saved Tables (`saved_tables`)

| Route | Body | Answer |
|---|---|---|
| `GET /api/tables/saved` | | `{"tables": [Saved]}`, last changed first |
| `POST /api/tables/saved` | `{"name", "view_config"}` | `{"table": Saved}` |
| `GET /api/tables/saved/{id}` | | `{"table": Saved}` |
| `PATCH /api/tables/saved/{id}` | `{"name"?, "view_config"?}` | `{"table": Saved}` |
| `POST /api/tables/saved/{id}/duplicate` | | `{"table": Saved}` ("{name} copy") |
| `DELETE /api/tables/saved/{id}` | | `{"deleted": id}` |

`Saved = {id: "tbl_…", name, view_config, created_at, updated_at}`. Names 1–80 characters. `view_config`
is an object of at most 16 KB: `{"kind": "table", "table": Config, "form", "scale", "smoothing"}` (checked
like `/count`) or `{"kind": "view", "form", "spec"}` (a view of the lens).

## Exports (into the record's `exports/` folder only)

- `POST /api/tables/export` `{"name", "table": Config}` (counted by the service) or `{"name", "rows": [[…]]}`
  (the counts a view shows; ≤ 20,000 rows × 200 columns) → CSV (RFC 4180, UTF-8 with BOM, CRLF).
- `POST /api/tables/export/picture?format=png|svg&name=…`, body = the picture (≤ 32 MB). PNG by its
  signature; SVG only without scripts, event handlers, external links, `foreignObject` or entities.
- Both answer `{"file": "cortex-projects-by-month-20261204-101500.csv", "path": "/…/exports/…", "bytes"}`.
  Names are made by the service (`cortex-<slug>-<local time>[-n].<ext>`), never overwrite, never take a path.
- `GET /api/tables/exports/{file}` → the file as an attachment (only names of that form; SVG with a
  sandboxing CSP).
