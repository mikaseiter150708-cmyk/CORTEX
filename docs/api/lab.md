# Phase-8 view routes (D-065)

`crates/cortex/src/p8views_api.rs`; numbers from `cortex_core::labviews`. All routes sit inside the lock
guard (423 `CORTEX_LOCKED` while locked) and only read, except the two debug routes.

| Route | Answer |
|---|---|
| `GET /api/lab/run` | one bridge search (05 §14) with everything it looked at: `{method, at, items:[{ty,id,num,at,space,label}], anchors:[item], threads:[{a,c,anchor,cos,stage,score,rank,idea}], examined, kept, cut_pct, cuts:{band,near,graph,blocked,duplicate}, best, shots}` — `stage` is `kept` or why the pair was cut; `best` = the thread with rank 0 (highest score); `shots` = the best eight |
| `GET /api/lab/scoreboard` | `{demo, runs, lines:[{model,connected,points:[{month,x,wins,trials,share}],last}], cells:[{model,task_kind,trials,score,too_few}], costs:[{task_kind,runs,close_minor,check_minor}], spaces:[{space,name,asked,closed}]}` — `share`/`score` null under 20 questions |
| `GET /api/spectrum?limit=&min=` | `{sessions:[{id,title,source,start,duration_ms,events,types:[7]}], types}` — newest conversations with ≥ `min` (default 3) visible records; `types` = you, ai, read, edit, run, tool, other |
| `GET /api/spectrum/events.bin?ids=conv_…,conv_…` | 12 bytes per event, `num` ascending: `num` u32, session index u16, kind u8, 0, ms since the session's first event u32 (LE) |
| `GET /api/spectrum/log?id=&limit=` | `{log:[{num,at,kind,name,text}]}` in order; `text` the first 120 characters on one line, `(sealed words)` for sealed categories |
| `GET /api/crt/day?from=&to=` | `{from,to,new_entries,new_lessons,total_entries,total_lessons,open_block:[day,entries]\|null,last_block:{day,status,entries}\|null,last_verify:[result,at]\|null,head_seq}` — `[from,to)` is the person's local day (≤ 2 days) |
| `POST /api/lab/demo-council` `{clear?}` | debug builds with `CORTEX_DEV` only: writes (or removes) the marked demo council rows of the Scoreboard's film |
| `POST /api/lab/demo-classify` | debug builds with `CORTEX_DEV` only: queues the No-AI classification on a record from `cortex demo install` |
