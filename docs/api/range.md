# Range routes (spec 19, phase-5 part)

`crates/cortex/src/range_api.rs`; numbers from `cortex_core::range::view`. All routes sit inside the lock
guard (423 `CORTEX_LOCKED` while locked). An entry counts once, in its strongest field (highest weight, on a
tie the lower field id); entries are those the canvas shows (current, not hidden, not "Not mine").

| Route | Answer |
|---|---|
| `GET /api/range?from=&to=` | `{entries, fielded, fields:[{id,name,count,share,active}], range, entropy, widest_month:{month,start,fields}\|null, taxonomy:[[id,name]]}` — `range` = fields with ≥ 1 % of the period's fielded entries; `entropy` = Shannon entropy over the fields with entries, divided by ln(their number) |
| `GET /api/range/records.bin` | 8 bytes per fielded entry, `num` ascending: `num` u32 LE, strongest field id u8, weight·255, second field id (0 = none), weight·255 |
| `GET /api/range/time?unit=month\|week` | `{unit, buckets, starts, rows:[{field,name,counts,total}], markers:[{id,bucket,fields}]}` (UTC months; weeks from Monday) |
| `GET /api/range/bridges?limit=` (≤ 200, default 60) | `{bridges:[{id, object_type, object_id, label, fields:[a,c], field_names, strength, first_at, evidence:[{record_id,num,field,field_name,text,at}×2]}]}` — only bridges whose two pieces of evidence lie in two different fields; `text` verbatim |
| `GET /api/range/bridges/{id}` | `{bridge}` or 404 |
| `GET /api/range/transfers` | `{transfers:[{id, from_field, from_name, to_field, to_name, from, to, similarity, gap_days, months}]}` — `months` = whole calendar months between the two entries |
| `GET /api/range/lineage?start=record:…\|note:…\|direction:…\|conversation:…` | `{lineage:{root, nodes:[{key,kind,label,text,field,at,num,depth,parents}], depth, fields}\|null}`; without `start` the deepest lineage among the newest bridge objects and transfer targets |
| `PUT /api/range/records/{id}/fields` `{fields:[{field,weight}]}` | the person sets 1–3 fields (app or terminal only, else 409 `NEEDS_CONFIRMATION`); no run overwrites them |
| `POST /api/range/demo-links` | debug builds with `CORTEX_DEV` only: runs `classify_fields` (No AI) and writes invented bridges and transfers (`idea = 'demo: …'`) for the demo films |

Job: `classify_fields` (`cortex_core::range::run_job`), queued after `classify`.
