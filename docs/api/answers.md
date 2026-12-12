# Answers API (phase 5, views 6.14, 6.15, 6.17)

Two read routes for the ANSWERS views that need more than the canvas snapshot (`/api/viz/snapshot`
carries records only). Spec: `spec/09_visualisierung_animation.md` §6.14 Strata, §6.15 Seals, §6.17
Directions. Code: `crates/cortex/src/answers_b_api.rs`; page: `app/src/canvas/answers/`.
Columns, Bars, Ranks, Quiet and Origins (6.10–6.13, 6.16) are computed in the layout worker from the
snapshot's columns and need no route.

Both routes are `GET`, read only, and behind the lock guard (423 `CORTEX_LOCKED` while locked). Every
count uses the snapshot's visible records: `is_current = 1`, `hidden = 0`, not in a "Not mine"
conversation. Record references are `records.num` (the snapshot's `ref`). Times are ms since the epoch.

## `GET /api/answers/seals`

```json
{"blocks": [{"day": "2026-06-27", "state": "stamped", "entries": 7, "records": 7, "lo": 1319,
             "hi": 1325, "fp": "4c2986d4…"}],
 "verify": {"result": "ok", "at": 1784192408000, "broken_day": null}}
```

- `blocks`: every day block, oldest first. `state`: `open` (today's block), `sealed`, `pending` (sealed,
  a public stamp requested and not confirmed), `stamped` (confirmed), `broken` (named broken by the
  last chain check). `entries`: ledger entries of the block (as sealed; up to the head for the open
  block). `records`, `lo`, `hi`: its visible records and their lowest and highest `num` (the canvas
  puts each record into the block whose range holds it). `fp`: fingerprint, hex, null while open.
- `verify`: the last finished chain check (`ledger_verifications`), null if none ran; `broken_day`:
  the first day the check named broken (`ledger_verify_days`, else the block holding `first_bad_seq`).

## `GET /api/answers/directions`

```json
{"directions": [{"id": "dir_…", "status": "held", "kind": "idea", "label": "What if …",
                 "first_at": 1766128620000, "first_ref": 553, "attempts": [553, 562],
                 "attempt_at": [1766128620000, 1766131000000], "outcome_at": 1782979200000}],
 "dead_ends": [{"id": "dead_…", "direction": "dir_…", "label": "…", "first_at": 1716000000000, "ref": 200}]}
```

- `directions`, in order of first appearance: `first_at` is the time of the direction's first ledger
  entry (`COALESCE(claimed_at, sealed_at)` of `first_seq`); `first_ref` the visible record that first
  carried it (`first_record_id`, else the record sealed at `first_seq`; null when hidden); `attempts`
  the visible records of its evidence and of its outcomes' evidence (`provenance`), oldest first;
  `outcome_at` the time of its last outcome. `label`: the first 80 characters of the statement.
- `dead_ends`: with their direction, first appearance and first visible evidence record.

## Number tests

`answers_b_api::fixture` (Rust) builds an invented record through the real write path and checks that
`app/src/canvas/answers/fixture/` (snapshot, both routes, SQL reference numbers) is what it produces;
`answersB.test.ts` lays the snapshot out with the worker's code and checks every number of the eight
views against those SQL references. `CORTEX_WRITE_FIXTURES=1 cargo test -p cortex fixture_matches`
writes the files anew. `CORTEX_FIXTURE_HOME=<folder> cargo test -p cortex write_fixture_home --
--ignored` writes the same record as a record folder for a development service (key file `dev.key`).
