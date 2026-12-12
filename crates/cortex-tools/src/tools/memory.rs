//! Memory tools (07 §2.8.1).

use super::common::{self, hidden, like_any, words};
use super::{undo, write};
use crate::ctx::{cut, day, time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde_json::{json, Value};

/// `recall`.
pub fn recall(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let v = cx.env.recall().recall(cx, args)?;
    let mut links: Vec<String> = Vec::new();
    for k in ["lessons", "decisions", "context"] {
        for x in v[k].as_array().into_iter().flatten() {
            if let Some(r) = x["ref"].as_str() {
                links.push(r.to_string());
            }
        }
    }
    let text = match args.s("format") {
        Some("json") => v.to_string(),
        _ => v["packed"].as_str().unwrap_or("").to_string(),
    };
    Ok(Out::new(v, text).links(links))
}

/// `lessons_for`.
pub fn lessons_for(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let task = format!(
        "{} {}",
        args.s("task").unwrap_or(""),
        args.s("tool").unwrap_or("")
    );
    let min = match args.s("min_severity") {
        Some("critical") => 4,
        Some("high") => 3,
        Some("med") => 2,
        _ => 1,
    };
    let project = match args.s("project") {
        Some(p) => common::project(&conn, p)?,
        None => None,
    };
    let lessons = crate::recall::lessons(
        cx,
        &conn,
        &task,
        project.as_deref(),
        min,
        args.i("limit", 12),
    )?;
    let prefs = crate::recall::preferences(cx, &conn, 0.7, 12)?;
    let mut text = String::new();
    for l in &lessons {
        let mut line = format!(
            "- [{}] {}",
            l["severity"].as_str().unwrap_or(""),
            l["rule"].as_str().unwrap_or("")
        );
        let (w, n) = (
            l["applies_when"].as_str().unwrap_or(""),
            l["never_when"].as_str().unwrap_or(""),
        );
        if !w.is_empty() || !n.is_empty() {
            line.push_str(&format!(" (when: {w}; not when: {n})"));
        }
        text.push_str(&format!("{line} [{}]\n", l["ref"].as_str().unwrap_or("")));
    }
    for p in &prefs {
        text.push_str(&format!(
            "- [preference] {} [{}]\n",
            p["statement"].as_str().unwrap_or(""),
            p["ref"].as_str().unwrap_or("")
        ));
    }
    if text.is_empty() {
        text = "No lessons apply.".into();
    }
    let links = lessons
        .iter()
        .filter_map(|l| l["ref"].as_str().map(str::to_string))
        .collect();
    Ok(Out::new(
        json!({"lessons": lessons, "preferences": prefs}),
        text.trim_end(),
    )
    .links(links))
}

/// `search`.
pub fn search(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let q = args.s("query").unwrap_or("");
    let limit = args.i("limit", 20);
    let off = common::offset("search", args.s("cursor"))?;
    let targets = args
        .list("targets")
        .unwrap_or_else(|| vec!["records".into(), "notes".into()]);
    let mut warnings: Vec<&str> = Vec::new();
    if args.s("mode") == Some("semantic") {
        warnings.push("semantic_unavailable_fulltext_used");
    }
    let mut withheld = 0u64;
    let mut hits: Vec<Value> = Vec::new();
    let mut total = 0;
    let mut hidden_n = 0;
    if targets.iter().any(|t| t == "records") {
        let (extra, eargs) = common::filter_sql(cx, args.get("filters"), cx.now(), "/filters")?;
        let found = common::search(
            cx,
            &conn,
            q,
            &extra,
            &eargs,
            args.s("sort").unwrap_or("relevance"),
            limit,
            off,
        )?;
        total += found.total;
        hidden_n += found.hidden;
        for h in &found.hits {
            let mut c = h.citation(&cx.access, 300, &mut withheld);
            c["type"] = json!("record");
            hits.push(c);
        }
    }
    let ws = words(q);
    let mut derived = |ty: &str,
                       table: &str,
                       title: &str,
                       body: &str,
                       extra_where: &str|
     -> ToolResult<()> {
        if !targets.iter().any(|t| t == ty) || ws.is_empty() {
            return Ok(());
        }
        let (m, a) = like_any(&[title, body], &ws);
        let rights = if table == "decisions" {
            cx.access.derived_scope("x")
        } else {
            cx.access.derived("x")
        };
        let sql = format!(
            "SELECT id, {title}, {body}, created_at FROM {table} x WHERE {m} AND {rights}{extra_where} ORDER BY updated_at DESC LIMIT {limit}"
        );
        let mut st = conn.prepare(&sql)?;
        let rows = st.query_map(params_from_iter(a.iter()), |r| {
            Ok(json!({"type": ty, "ref": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                      "excerpt": cut(&r.get::<_, String>(2)?, 300), "author": "machine", "reaction": null,
                      "created_at": time(r.get(3)?), "seal": "claimed", "space": null, "score": 0.5, "conversation": null}))
        })?;
        for h in rows {
            hits.push(h?);
            total += 1;
        }
        Ok(())
    };
    derived("notes", "notes", "title", "body_md", "")?;
    derived(
        "lessons",
        "lessons",
        "title",
        "rule",
        " AND status = 'active'",
    )?;
    derived(
        "decisions",
        "decisions",
        "title",
        "decision",
        " AND status = 'active'",
    )?;
    derived("directions", "directions", "statement", "statement", "")?;
    derived("dead_ends", "dead_ends", "statement", "reason", "")?;
    if targets.iter().any(|t| t == "entities") && !ws.is_empty() {
        let (m, a) = like_any(&["name", "aliases"], &ws);
        let mut st = conn.prepare(&format!(
            "SELECT id, name, coalesce(summary, ''), created_at FROM entities x WHERE status = 'active' AND {m} AND {} LIMIT {limit}",
            cx.access.derived("x")
        ))?;
        let rows = st.query_map(params_from_iter(a.iter()), |r| {
            Ok(json!({"type": "entity", "ref": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
                      "excerpt": r.get::<_, String>(2)?, "author": "machine", "reaction": null,
                      "created_at": time(r.get(3)?), "seal": "claimed", "space": null, "score": 0.5, "conversation": null}))
        })?;
        for h in rows {
            hits.push(h?);
            total += 1;
        }
    }
    let next = (off + limit < total).then(|| common::cursor("search", off + limit));
    if args.b("highlight_in_window", false) {
        if cx.client.ui_control {
            let ids: Vec<&Value> = hits.iter().map(|h| &h["ref"]).collect();
            cx.env.emit("ui.command", json!({"command": "highlight", "params": {"ids": ids, "mode": "replace"}, "client": cx.client.slug}));
        } else {
            warnings.push("highlight_needs_ui_control");
        }
    }
    let text = if hits.is_empty() {
        "No matches.".to_string()
    } else {
        hits.iter()
            .map(|h| {
                format!(
                    "- [{}] {} [src: {}]",
                    h["created_at"]
                        .as_str()
                        .unwrap_or("")
                        .get(..10)
                        .unwrap_or(""),
                    h["excerpt"].as_str().unwrap_or("").replace('\n', " "),
                    h["ref"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let links = hits
        .iter()
        .filter_map(|h| h["ref"].as_str().map(str::to_string))
        .collect();
    Ok(Out::new(
        json!({"total": total, "hits": hits, "next_cursor": next, "hidden": hidden(hidden_n), "withheld_count": withheld, "warnings": warnings}),
        text,
    )
    .links(links))
}

fn note_row(
    conn: &rusqlite::Connection,
    cx: &Ctx<'_>,
    id: Option<&str>,
    title: Option<&str>,
) -> ToolResult<String> {
    let rights = cx.access.derived("x");
    if let Some(id) = id {
        let row: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT id, space_id FROM notes x WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (nid, space) = row.ok_or_else(|| ToolError::not_found(id))?;
        if space.is_some() && !cx.access.can_read(space.as_deref()) {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!("{} may not read this note's space", cx.client.display_name),
            ));
        }
        return Ok(nid);
    }
    let t = title.unwrap_or("");
    let exact: Vec<String> = {
        let mut st = conn.prepare(&format!(
            "SELECT id FROM notes x WHERE title = ?1 COLLATE NOCASE AND {rights} LIMIT 10"
        ))?;
        let v = st.query_map([t], |r| r.get(0))?.collect::<Result<_, _>>()?;
        v
    };
    let cands = if exact.is_empty() {
        let mut st = conn.prepare(&format!(
            "SELECT id FROM notes x WHERE title LIKE ?1 AND {rights} LIMIT 10"
        ))?;
        let v = st
            .query_map([format!("%{t}%")], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        v
    } else {
        exact
    };
    match cands.len() {
        0 => Err(ToolError::not_found(t)),
        1 => Ok(cands[0].clone()),
        _ => Err(ToolError::new("CONFLICT", "several notes have this title")
            .details(json!({"candidates": cands}))),
    }
}

/// `get_note`.
pub fn get_note(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let id = note_row(&conn, cx, args.s("id"), args.s("title"))?;
    let include = args
        .list("include")
        .unwrap_or_else(|| vec!["body".into(), "sources".into(), "backlinks".into()]);
    let has = |k: &str| include.iter().any(|i| i == k);
    let mut v = conn.query_row(
        "SELECT id, title, slug, space_id, (SELECT name FROM projects p WHERE p.id = n.project_id), created_at, updated_at,
                created_by, summary, body_md, file_path, current_version FROM notes n WHERE id = ?1",
        [&id],
        |r| {
            Ok(json!({"ref": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "slug": r.get::<_, String>(2)?,
                "space": r.get::<_, Option<String>>(3)?, "project": r.get::<_, Option<String>>(4)?,
                "created_at": time(r.get(5)?), "updated_at": time(r.get(6)?), "created_by": r.get::<_, String>(7)?,
                "summary": r.get::<_, Option<String>>(8)?, "body_md": r.get::<_, String>(9)?, "file_path": r.get::<_, Option<String>>(10)?,
                "version": r.get::<_, i64>(11)?}))
        },
    )?;
    v["space"] = json!(cx.access.name(v["space"].as_str()));
    if let Some(ver) = args.get("version").and_then(Value::as_i64) {
        let body: Option<String> = conn
            .query_row(
                "SELECT body_md FROM note_versions WHERE note_id = ?1 AND version = ?2",
                params![id, ver],
                |r| r.get(0),
            )
            .optional()?;
        v["body_md"] =
            json!(body.ok_or_else(|| ToolError::not_found(&format!("{id} version {ver}")))?);
    }
    if !has("body") {
        v["body_md"] = Value::Null;
    }
    let mut withheld = 0;
    if has("sources") {
        let mut st = conn.prepare(&format!(
            "SELECT {} FROM provenance p JOIN records r ON r.id = p.record_id JOIN sources s ON s.id = r.source_id
              WHERE p.object_type = 'note' AND p.object_id = ?1 AND {} LIMIT 50",
            common::REC_COLS,
            cx.access.records("r")
        ))?;
        let recs: Vec<common::Rec> = st
            .query_map([&id], common::rec)?
            .collect::<Result<_, _>>()?;
        v["sources"] = json!(recs
            .iter()
            .map(|r| r.citation(&cx.access, 200, &mut withheld))
            .collect::<Vec<_>>());
    }
    if has("backlinks") {
        let mut st = conn.prepare(
            "SELECT l.from_id, coalesce(n.title, l.from_id) FROM links l LEFT JOIN notes n ON n.id = l.from_id
              WHERE l.to_type = 'note' AND l.to_id = ?1 LIMIT 50",
        )?;
        let b: Vec<Value> = st
            .query_map([&id], |r| {
                Ok(json!({"ref": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?}))
            })?
            .collect::<Result<_, _>>()?;
        v["backlinks"] = json!(b);
    }
    if has("versions") {
        let mut st = conn.prepare("SELECT version, ledger_seq, created_at, coalesce(actor, author) FROM note_versions WHERE note_id = ?1 ORDER BY version")?;
        let b: Vec<Value> = st
            .query_map([&id], |r| Ok(json!({"version": r.get::<_, i64>(0)?, "seq": r.get::<_, Option<i64>>(1)?, "at": time(r.get(2)?), "by": r.get::<_, String>(3)?})))?
            .collect::<Result<_, _>>()?;
        v["versions"] = json!(b);
    }
    if has("lessons") {
        v["lessons"] = json!(crate::recall::lessons(
            cx,
            &conn,
            v["title"].as_str().unwrap_or(""),
            None,
            1,
            5
        )?);
    }
    if has("related") {
        let mut st = conn.prepare("SELECT to_id FROM links WHERE from_type = 'note' AND from_id = ?1 AND to_type = 'note' LIMIT 20")?;
        let r: Vec<String> = st
            .query_map([&id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        v["related"] = json!(r);
    }
    let text = format!(
        "# {} [{}]\n{}",
        v["title"].as_str().unwrap_or(""),
        id,
        v["body_md"]
            .as_str()
            .or(v["summary"].as_str())
            .unwrap_or("")
    );
    Ok(Out::new(v, text).links(vec![id]))
}

/// `list_notes`.
pub fn list_notes(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let limit = args.i("limit", 50);
    let off = common::offset("list_notes", args.s("cursor"))?;
    let mut sql = format!("FROM notes x WHERE {}", cx.access.derived("x"));
    let mut a: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(s) = args.s("space") {
        let id = cx.access.resolve(s)?;
        if !cx.access.can_read(Some(&id)) {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!("{} may not read the space '{s}'", cx.client.display_name),
            ));
        }
        sql.push_str(" AND x.space_id = ?");
        a.push(id.into());
    }
    if let Some(p) = args.s("project") {
        let id = common::project(&conn, p)?.ok_or_else(|| ToolError::not_found(p))?;
        sql.push_str(" AND x.project_id = ?");
        a.push(id.into());
    }
    if let Some(f) = args.s("folder") {
        sql.push_str(" AND x.id IN (SELECT object_id FROM folder_membership m JOIN folders f ON f.id = m.folder_id WHERE m.object_type = 'note' AND (f.id = ? OR f.name = ? COLLATE NOCASE))");
        a.push(f.to_string().into());
        a.push(f.to_string().into());
    }
    if let Some(q) = args.s("query") {
        sql.push_str(" AND x.title LIKE ?");
        a.push(format!("{q}%").into());
    }
    if args.b("pinned_only", false) {
        sql.push_str(" AND x.pinned = 1");
    }
    if args.b("stale_only", false) {
        sql.push_str(" AND x.stale = 1");
    }
    let order = match args.s("sort") {
        Some("created") => "x.created_at DESC",
        Some("title") => "x.title COLLATE NOCASE",
        Some("hub_score") => "x.hub_score DESC",
        _ => "x.updated_at DESC",
    };
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) {sql}"),
        params_from_iter(a.iter()),
        |r| r.get(0),
    )?;
    let mut st = conn.prepare(&format!(
        "SELECT x.id, x.title, x.space_id, (SELECT name FROM projects p WHERE p.id = x.project_id), x.updated_at, x.summary,
                x.hub_score, x.pinned, x.stale,
                (SELECT count(*) FROM provenance pv WHERE pv.object_type = 'note' AND pv.object_id = x.id AND pv.created_at > x.updated_at)
           {sql} ORDER BY {order} LIMIT {limit} OFFSET {off}"
    ))?;
    let notes: Vec<Value> = st
        .query_map(params_from_iter(a.iter()), |r| {
            Ok(json!({"ref": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "space": r.get::<_, Option<String>>(2)?,
                "project": r.get::<_, Option<String>>(3)?, "updated_at": time(r.get(4)?), "summary": r.get::<_, Option<String>>(5)?,
                "hub_score": r.get::<_, f64>(6)?, "pinned": r.get::<_, i64>(7)? == 1, "stale": r.get::<_, i64>(8)? == 1,
                "new_sources": r.get::<_, i64>(9)?}))
        })?
        .collect::<Result<_, _>>()?;
    let notes: Vec<Value> = notes
        .into_iter()
        .map(|mut n| {
            n["space"] = json!(cx.access.name(n["space"].as_str()));
            n
        })
        .collect();
    let text = if notes.is_empty() {
        "No notes.".to_string()
    } else {
        notes
            .iter()
            .map(|n| {
                format!(
                    "- {} [{}]",
                    n["title"].as_str().unwrap_or(""),
                    n["ref"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let next = (off + limit < total).then(|| common::cursor("list_notes", off + limit));
    Ok(Out::new(json!({"notes": notes, "next_cursor": next}), text))
}

/// Space for a write: named and writable, or Unsorted.
pub(crate) fn write_space(cx: &Ctx<'_>, name: Option<&str>) -> ToolResult<Option<String>> {
    match name {
        Some(n) => {
            let id = cx.access.resolve(n)?;
            if !cx.access.can_write(Some(&id)) {
                return Err(ToolError::new(
                    "SPACE_FORBIDDEN",
                    format!(
                        "{} may not write into the space '{n}'",
                        cx.client.display_name
                    ),
                )
                .hint(format!(
                    "Allow it in CORTEX → Settings → AI agents → {} → Spaces.",
                    cx.client.display_name
                ))
                .details(json!({"space": id, "client": cx.client.slug})));
            }
            Ok(Some(id))
        }
        None => {
            if !cx.access.can_write(None) {
                return Err(ToolError::new(
                    "WRITE_FORBIDDEN",
                    format!("{} may only read", cx.client.display_name),
                ));
            }
            Ok(None)
        }
    }
}

/// `remember`.
pub fn remember(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let space = write_space(cx, args.s("space"))?;
    let text = args.s("text").unwrap_or("");
    let out = cx.write(|tx| {
        let project = match args.s("project") {
            Some(p) => common::project(tx, p)?,
            None => None,
        };
        let st = write::store(
            cx,
            tx,
            text,
            args.s("kind"),
            space.as_deref(),
            project.as_deref(),
            args.b("dedupe", true),
            &json!({}),
        )?;
        if st.duplicate_of.is_none() {
            if let Some(about) = args.list("about") {
                write::link_about(cx, tx, &st.id, &about)?;
            }
        }
        let undo = if st.duplicate_of.is_none() {
            Some(undo::log(
                cx,
                tx,
                "remember",
                &json!({"ref": st.id}),
                &json!({"kind": "retract", "object_type": "record", "id": st.id}),
                None,
                st.seq,
                Some(undo::RETRACT_MS),
            )?)
        } else {
            None
        };
        Ok((st, undo))
    })?;
    let (st, undo_id) = out;
    if st.duplicate_of.is_none() {
        cx.env.emit(
            "records.added",
            json!({"ids": [st.id], "source": "mcp", "live": true}),
        );
        cx.env.wake_worker();
    }
    let v = json!({
        "ref": st.id, "seq": st.seq, "sealed_at": time(st.sealed_at), "seal": "verified",
        "space": cx.access.name(space.as_deref()), "duplicate_of": st.duplicate_of, "undo": undo_id, "redacted": st.redacted,
    });
    let hm = time(st.sealed_at).get(11..16).unwrap_or("").to_string();
    let text = if st.duplicate_of.is_some() {
        format!(
            "Already stored as {} in the last 24 h; nothing new was written.",
            st.id
        )
    } else {
        format!(
            "Stored as {} (by AI, sealed {hm}). The user sees it under Inbox → From AI.",
            st.id
        )
    };
    Ok(Out::new(v, text).links(vec![st.id]))
}

/// `correct`.
pub fn correct(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let space = write_space(cx, None)?;
    let mistake = args.s("mistake").unwrap_or("").trim().to_string();
    let fix = args.s("fix").unwrap_or("").trim().to_string();
    let rule = args
        .s("rule")
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map_or_else(
            || format!("Do not: {mistake}. Instead: {fix}."),
            str::to_string,
        );
    let sev = args.s("severity").unwrap_or("med").to_string();
    let now = cx.now();
    let (lesson, created, merged, severity, rec, seq, undo_id) = cx.write(|tx| {
        let project = match args.s("project") {
            Some(p) => common::project(tx, p)?,
            None => None,
        };
        let st = write::store(cx, tx, &format!("Correction. Mistake: {mistake}\nFix: {fix}\nRule: {rule}"), Some("correction"), space.as_deref(), project.as_deref(), false, &json!({"tool": "correct"}))?;
        let twin: Option<(String, i64, String)> = tx
            .query_row(
                "SELECT id, times_corrected, severity FROM lessons WHERE status = 'active' AND lower(trim(rule)) = lower(trim(?1)) LIMIT 1",
                [&rule],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (id, created, merged, severity) = match twin {
            Some((id, n, old_sev)) => {
                let n = n + 1;
                let rank = |s: &str| ["low", "med", "high", "critical"].iter().position(|x| *x == s).unwrap_or(1);
                let mut s = if rank(&sev) > rank(&old_sev) { sev.clone() } else { old_sev };
                if n >= 3 {
                    s = "critical".into();
                }
                tx.execute(
                    "UPDATE lessons SET times_corrected = ?2, last_corrected_at = ?3, severity = ?4,
                       confidence = min(1.0, confidence + 0.1), updated_at = ?3 WHERE id = ?1",
                    params![id, n, now, s],
                )?;
                (id.clone(), false, Some(id), s)
            }
            None => {
                let id = cortex_core::ids::new_id("les");
                tx.execute(
                    "INSERT INTO lessons(id, title, kind, mistake, correction, rule, applies_when, never_when, severity, confidence,
                        times_corrected, last_corrected_at, project_id, status, created_at, updated_at, created_by, ledger_seq, scope)
                     VALUES (?1, ?2, 'avoid', ?3, ?4, ?5, ?6, ?7, ?8, 0.7, 1, ?9, ?10, 'active', ?9, ?9, ?11, ?12, ?13)",
                    params![
                        id, cut(&rule, 80), mistake, fix, rule, args.s("applies_when").unwrap_or(""), args.s("never_when").unwrap_or(""),
                        sev, now, project, cx.client.actor(), st.seq, if project.is_some() { "project" } else { "global" }
                    ],
                )?;
                (id, true, None, sev.clone())
            }
        };
        let mut evidence = vec![st.id.clone()];
        evidence.extend(args.list("evidence").unwrap_or_default());
        for e in &evidence {
            if let Ok(rid) = crate::ctx::record_id(tx, e) {
                tx.execute(
                    "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, created_at) VALUES ('lesson', ?1, ?2, ?3)",
                    params![id, rid, now],
                )?;
            }
        }
        let inverse = if created {
            json!({"kind": "retract", "object_type": "lesson", "id": id, "record": st.id})
        } else {
            json!({"kind": "retract", "object_type": "record", "id": st.id})
        };
        let undo_id = undo::log(cx, tx, "correct", &json!({"lesson": id}), &inverse, None, st.seq, Some(undo::RETRACT_MS))?;
        Ok((id, created, merged, severity, st.id, st.seq, undo_id))
    })?;
    cx.env.emit(
        "lesson.created",
        json!({"lesson": lesson, "from_record": rec}),
    );
    cx.env.emit(
        "records.added",
        json!({"ids": [rec], "source": "mcp", "live": true}),
    );
    let v = json!({"lesson": lesson, "created": created, "merged_into": merged, "severity": severity, "rule": rule,
                   "record": rec, "seq": seq, "undo": undo_id});
    let text = if created {
        format!("Lesson {lesson} created [{severity}]: {rule}")
    } else {
        format!("Merged into lesson {lesson} [{severity}]: {rule}")
    };
    Ok(Out::new(v, text).links(vec![lesson]))
}

/// `decide`.
pub fn decide(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let space = write_space(cx, args.s("space"))?;
    let now = cx.now();
    let decided_at = match args.s("decided_at") {
        Some(d) => crate::ctx::parse_point(d, now)
            .map(|p| p.0)
            .ok_or_else(|| ToolError::invalid("/decided_at", "unknown date"))?,
        None => now,
    };
    let title = args.s("title").unwrap_or("").to_string();
    let decision = args.s("decision").unwrap_or("").to_string();
    let reasoning = args.s("reasoning").unwrap_or("").to_string();
    let alts = args
        .get("alternatives")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let (id, rec, seq, superseded, undo_id) = cx.write(|tx| {
        let old = match args.s("supersedes") {
            Some(s) => {
                let row: Option<(String, Option<String>)> = tx
                    .query_row("SELECT status, superseded_by FROM decisions WHERE id = ?1", [s], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                let (status, by) = row.ok_or_else(|| ToolError::not_found(s))?;
                if by.is_some() || status != "active" {
                    return Err(ToolError::new("CONFLICT", "that decision was already superseded"));
                }
                Some(s.to_string())
            }
            None => None,
        };
        let project = match args.s("project") {
            Some(p) => common::project(tx, p)?,
            None => None,
        };
        let st = write::store(cx, tx, &format!("Decision: {title}\n{decision}\nReasoning: {reasoning}"), Some("decision"), space.as_deref(), project.as_deref(), false, &json!({"tool": "decide"}))?;
        let id = cortex_core::ids::new_id("dec");
        let (scope, scope_id) = match (&project, &space) {
            (Some(p), _) => ("project", Some(p.clone())),
            (None, Some(s)) => ("space", Some(s.clone())),
            _ => ("global", None),
        };
        tx.execute(
            "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, decided_at_precision, scope, scope_id,
                status, created_at, updated_at, created_by, ledger_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'instant', ?7, ?8, 'active', ?9, ?9, ?10, ?11)",
            params![id, title, decision, reasoning, alts.to_string(), decided_at, scope, scope_id, now, cx.client.actor(), st.seq],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, created_at) VALUES ('decision', ?1, ?2, ?3)",
            params![id, st.id, now],
        )?;
        if let Some(o) = &old {
            tx.execute(
                "UPDATE decisions SET status = 'archived', superseded_by = ?2, updated_at = ?3 WHERE id = ?1",
                params![o, id, now],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, origin, created_at, created_by)
                 VALUES (?1, 'decision', ?2, 'decision', ?3, 'supersedes', 'derived', ?4, ?5)",
                params![cortex_core::ids::new_id("link"), id, o, now, cx.client.actor()],
            )?;
        }
        let undo_id = undo::log(cx, tx, "decide", &json!({"decision": id}), &json!({"kind": "retract", "object_type": "decision", "id": id, "record": st.id}), None, st.seq, Some(undo::RETRACT_MS))?;
        Ok((id, st.id, st.seq, old, undo_id))
    })?;
    cx.env.emit(
        "records.added",
        json!({"ids": [rec], "source": "mcp", "live": true}),
    );
    let v = json!({"decision": id, "record": rec, "seq": seq, "superseded": superseded, "undo": undo_id});
    Ok(Out::new(v, format!("Decision {id} stored: {title}.")).links(vec![id]))
}

/// `graph_neighbors`.
pub fn graph_neighbors(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let raw = args.s("id").unwrap_or("");
    let root = if write::type_of(raw).is_some() {
        raw.to_string()
    } else {
        conn.query_row(
            "SELECT id FROM entities WHERE status = 'active' AND (name = ?1 COLLATE NOCASE OR name_norm = lower(?1)) ORDER BY mention_count DESC LIMIT 1",
            [raw],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .ok_or_else(|| ToolError::not_found(raw))?
    };
    let depth = args.i("depth", 1);
    let limit = args.i("limit", 60);
    let rels = args.list("rels");
    let dir = args.s("direction").unwrap_or("both");
    let per = (limit / depth).max(1);
    let mut nodes: Vec<String> = vec![root.clone()];
    let mut edges: Vec<Value> = Vec::new();
    let mut frontier = vec![root.clone()];
    let mut truncated = false;
    let rel_sql = rels
        .as_ref()
        .filter(|r| !r.is_empty())
        .map(|r| {
            format!(
                " AND rel IN ({})",
                r.iter()
                    .map(|x| format!("'{}'", x.replace('\'', "")))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .unwrap_or_default();
    for _ in 0..depth {
        let mut next = Vec::new();
        for f in &frontier {
            let mut q = Vec::new();
            if dir != "in" {
                q.push(format!(
                    "SELECT from_id, to_id, rel, weight FROM links WHERE from_id = ?1{rel_sql}"
                ));
            }
            if dir != "out" {
                q.push(format!(
                    "SELECT from_id, to_id, rel, weight FROM links WHERE to_id = ?1{rel_sql}"
                ));
            }
            let sql = format!(
                "{} ORDER BY weight DESC LIMIT {}",
                q.join(" UNION ALL "),
                per + 1
            );
            let mut st = conn.prepare(&sql)?;
            let rows: Vec<(String, String, String, f64)> = st
                .query_map([f], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<Result<_, _>>()?;
            if i64::try_from(rows.len()).unwrap_or(i64::MAX) > per {
                truncated = true;
            }
            for (a, b, rel, w) in rows.into_iter().take(usize::try_from(per).unwrap_or(60)) {
                let other = if a == *f { b.clone() } else { a.clone() };
                edges.push(json!({"from": a, "to": b, "rel": rel, "weight": w}));
                if !nodes.contains(&other) {
                    nodes.push(other.clone());
                    next.push(other);
                }
            }
        }
        frontier = next;
    }
    let label = |id: &str| -> Option<String> {
        let (table, col) = match write::type_of(id)? {
            "entity" => ("entities", "name"),
            "note" => ("notes", "title"),
            "lesson" => ("lessons", "title"),
            "decision" => ("decisions", "title"),
            "direction" | "dead_end" => (
                if id.starts_with("dir_") {
                    "directions"
                } else {
                    "dead_ends"
                },
                "statement",
            ),
            "record" => ("records", "substr(text, 1, 60)"),
            _ => return None,
        };
        conn.query_row(
            &format!("SELECT {col} FROM {table} WHERE id = ?1"),
            [id],
            |r| r.get::<_, String>(0),
        )
        .ok()
    };
    // a record node in a space the client may not read is left out with its edges
    let readable = |id: &str| -> bool {
        if !id.starts_with("rec_") {
            return true;
        }
        conn.query_row(
            &format!(
                "SELECT 1 FROM records r WHERE r.id = ?1 AND {}",
                cx.access.records("r")
            ),
            [id],
            |_| Ok(()),
        )
        .is_ok()
    };
    let keep: Vec<String> = nodes.iter().filter(|n| readable(n)).cloned().collect();
    edges.retain(|e| {
        keep.iter().any(|k| e["from"] == *k.as_str()) && keep.iter().any(|k| e["to"] == *k.as_str())
    });
    let ns: Vec<Value> = keep
        .iter()
        .map(|n| json!({"ref": n, "type": write::type_of(n), "label": label(n), "hub_score": null, "space": null}))
        .collect();
    let text = edges
        .iter()
        .map(|e| {
            format!(
                "{} —{}→ {}",
                e["from"].as_str().unwrap_or(""),
                e["rel"].as_str().unwrap_or(""),
                e["to"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let v = json!({"root": {"ref": root, "type": write::type_of(&root), "label": label(&root)}, "nodes": ns, "edges": edges, "truncated": truncated});
    Ok(Out::new(
        v,
        if text.is_empty() {
            "No links.".into()
        } else {
            text
        },
    )
    .links(keep))
}

/// `timeline`.
pub fn timeline(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let (from, to, resolved) = crate::ctx::period(args.s("from"), args.s("to"), cx.now(), "")?;
    let include = args.list("include").unwrap_or_else(|| {
        [
            "decisions",
            "lessons",
            "directions",
            "outcomes",
            "dead_ends",
            "notes",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect()
    });
    let limit = args.i("limit", 100);
    let off = common::offset("timeline", args.s("cursor"))?;
    let project = match args.s("project") {
        Some(p) => Some(common::project(&conn, p)?.ok_or_else(|| ToolError::not_found(p))?),
        None => None,
    };
    let entity = match args.s("entity") {
        Some(e) => Some(
            conn.query_row(
                "SELECT id FROM entities WHERE id = ?1 OR name = ?1 COLLATE NOCASE LIMIT 1",
                [e],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| ToolError::not_found(e))?,
        ),
        None => None,
    };
    let (a, b) = (from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX));
    let mut events: Vec<(i64, Value)> = Vec::new();
    let pfilter = |col: &str| {
        project
            .as_ref()
            .map(|p| format!(" AND {col} = '{}'", p.replace('\'', "")))
            .unwrap_or_default()
    };
    let efilter = |ty: &str| {
        entity.as_ref().map(|e| format!(" AND x.id IN (SELECT object_id FROM links WHERE object_type_dummy = '{ty}' AND to_id = '{}')", e.replace('\'', ""))).unwrap_or_default()
    };
    let _ = efilter;
    let ent_rec = entity
        .as_ref()
        .map(|e| {
            format!(
                " AND r.id IN (SELECT record_id FROM entity_mentions WHERE entity_id = '{}')",
                e.replace('\'', "")
            )
        })
        .unwrap_or_default();
    let mut add = |sql: &str, ty: &str| -> ToolResult<()> {
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map(params![a, b], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        for row in rows {
            let (at, id, title, author) = row?;
            events.push((at, json!({"at": time(at), "type": ty, "ref": id, "title": cut(&title, 120), "author": author.unwrap_or_else(|| "machine".into()), "seal": "claimed"})));
        }
        Ok(())
    };
    let has = |k: &str| include.iter().any(|i| i == k);
    if has("records") {
        add(&format!("SELECT r.created_at, r.id, r.text, r.author FROM records r WHERE {} AND r.created_at >= ?1 AND r.created_at < ?2{}{ent_rec} ORDER BY r.created_at LIMIT 2000", cx.access.records("r"), pfilter("r.project_id")), "record")?;
    }
    if has("decisions") {
        add(&format!("SELECT decided_at, id, title, NULL FROM decisions x WHERE {} AND decided_at >= ?1 AND decided_at < ?2", cx.access.derived_scope("x")), "decision")?;
    }
    if has("lessons") {
        add(&format!("SELECT created_at, id, rule, NULL FROM lessons x WHERE {} AND created_at >= ?1 AND created_at < ?2{}", cx.access.derived("x"), pfilter("x.project_id")), "lesson")?;
    }
    if has("directions") {
        add(&format!("SELECT created_at, id, statement, author FROM directions x WHERE {} AND created_at >= ?1 AND created_at < ?2{}", cx.access.derived("x"), pfilter("x.project_id")), "direction")?;
    }
    if has("dead_ends") {
        add(&format!("SELECT created_at, id, statement, NULL FROM dead_ends x WHERE {} AND created_at >= ?1 AND created_at < ?2{}", cx.access.derived("x"), pfilter("x.project_id")), "dead_end")?;
    }
    if has("outcomes") {
        add("SELECT o.created_at, o.id, o.result || ': ' || coalesce(o.note, ''), NULL FROM outcomes o WHERE o.created_at >= ?1 AND o.created_at < ?2", "outcome")?;
    }
    if has("notes") {
        add(&format!("SELECT updated_at, id, title, NULL FROM notes x WHERE {} AND updated_at >= ?1 AND updated_at < ?2{}", cx.access.derived("x"), pfilter("x.project_id")), "note")?;
    }
    if has("seals") {
        add("SELECT sealed_at, 'blk_' || day, 'Day ' || day || ' sealed', 'system' FROM blocks WHERE sealed_at IS NOT NULL AND sealed_at >= ?1 AND sealed_at < ?2", "seal")?;
    }
    events.sort_by_key(|e| e.0);
    let total = i64::try_from(events.len()).unwrap_or(0);
    let gran = args.s("granularity").unwrap_or("event");
    let buckets = if gran == "event" {
        Value::Null
    } else {
        let mut m: std::collections::BTreeMap<String, (i64, serde_json::Map<String, Value>)> =
            std::collections::BTreeMap::new();
        for (at, e) in &events {
            let d = day(*at);
            let key = match gran {
                "month" => d.get(..7).unwrap_or("").to_string(),
                "week" => {
                    let dt: Option<jiff::civil::Date> = d.parse().ok();
                    dt.and_then(|x| {
                        x.checked_sub(
                            jiff::Span::new().days(i64::from(x.weekday().to_monday_zero_offset())),
                        )
                        .ok()
                    })
                    .map_or(d.clone(), |x| x.to_string())
                }
                _ => d,
            };
            let ent = m.entry(key).or_insert((0, serde_json::Map::new()));
            ent.0 += 1;
            let ty = e["type"].as_str().unwrap_or("").to_string();
            let c = ent.1.get(&ty).and_then(Value::as_i64).unwrap_or(0) + 1;
            ent.1.insert(ty, json!(c));
        }
        json!(m
            .into_iter()
            .map(|(k, (n, by))| json!({"start": k, "count": n, "by_kind": by}))
            .collect::<Vec<_>>())
    };
    let page: Vec<Value> = events
        .into_iter()
        .skip(usize::try_from(off).unwrap_or(0))
        .take(usize::try_from(limit).unwrap_or(100))
        .map(|e| e.1)
        .collect();
    let next = (off + limit < total).then(|| common::cursor("timeline", off + limit));
    let text = page
        .iter()
        .map(|e| {
            format!(
                "{} {} {} [{}]",
                e["at"].as_str().unwrap_or("").get(..10).unwrap_or(""),
                e["type"].as_str().unwrap_or(""),
                e["title"].as_str().unwrap_or("").replace('\n', " "),
                e["ref"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Out::new(
        json!({"resolved_period": resolved, "events": page, "buckets": buckets, "next_cursor": next}),
        if text.is_empty() {
            "Nothing in this period.".into()
        } else {
            text
        },
    ))
}

/// `feedback`.
pub fn feedback(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let rid = args.s("recall_id").unwrap_or("").to_string();
    let now = cx.now();
    let changes = cx.write(|tx| {
        let owner: Option<Option<String>> = tx
            .query_row("SELECT client_id FROM recall_log WHERE id = ?1", [&rid], |r| r.get(0))
            .optional()?;
        let owner = owner.ok_or_else(|| ToolError::not_found(&rid))?;
        if owner.as_deref() != Some(cx.client.id.as_str()) {
            return Err(ToolError::new("CONFLICT", "this recall belongs to another client"));
        }
        tx.execute("UPDATE recall_log SET helpful = ?2 WHERE id = ?1", params![rid, i64::from(args.b("helpful", true))])?;
        let mut changes = Vec::new();
        let mut bump = |table: &str, id: &str, d: f64| -> ToolResult<()> {
            let from: Option<f64> = tx
                .query_row(&format!("SELECT strength FROM {table} WHERE id = ?1"), [id], |r| r.get(0))
                .optional()?;
            if let Some(f) = from {
                let to = (f + d).clamp(0.0, 1.0);
                tx.execute(&format!("UPDATE {table} SET strength = ?2 WHERE id = ?1"), params![id, to])?;
                changes.push(json!({"ref": id, "from": f, "to": to}));
            }
            Ok(())
        };
        for it in args.get("items").and_then(Value::as_array).cloned().unwrap_or_default() {
            let r = it.s("ref").unwrap_or("");
            let d = if it.b("helpful", true) { 0.05 } else { -0.05 };
            let table = match r.split('_').next() {
                Some("les") => "lessons",
                Some("pref") => "preferences",
                Some("note") => "notes",
                Some("dir") => "directions",
                _ => continue,
            };
            bump(table, r, d)?;
        }
        for l in args.list("violated").unwrap_or_default() {
            tx.execute(
                "UPDATE lessons SET times_violated = times_violated + 1, updated_at = ?2 WHERE id = ?1",
                params![l, now],
            )?;
        }
        if args.b("helpful", true) {
            // lessons that were delivered count as triggered once the agent says they helped (05)
            let _ = cortex_core::lessons::store::mark_triggered(tx, &rid, now);
        }
        Ok(changes)
    })?;
    Ok(Out::new(
        json!({"ok": true, "strength_changes": changes}),
        "Thanks, feedback stored.",
    ))
}

/// `directions`.
pub fn directions(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let status = args.list("status").unwrap_or_else(|| vec!["open".into()]);
    let st_in = status
        .iter()
        .map(|s| format!("'{}'", s.replace('\'', "")))
        .collect::<Vec<_>>()
        .join(",");
    let mut sql = format!(
        "FROM directions x WHERE x.status IN ({st_in}) AND {}",
        cx.access.derived("x")
    );
    let mut a: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(k) = args.list("kind").filter(|k| !k.is_empty()) {
        sql.push_str(&format!(
            " AND x.kind IN ({})",
            k.iter()
                .map(|s| format!("'{}'", s.replace('\'', "")))
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if let Some(p) = args.s("project") {
        sql.push_str(" AND x.project_id = ?");
        a.push(
            common::project(&conn, p)?
                .ok_or_else(|| ToolError::not_found(p))?
                .into(),
        );
    }
    if let Some(s) = args.s("space") {
        let id = cx.access.resolve(s)?;
        if !cx.access.can_read(Some(&id)) {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!("{} may not read the space '{s}'", cx.client.display_name),
            ));
        }
        sql.push_str(" AND x.space_id = ?");
        a.push(id.into());
    }
    let ws = words(args.s("topic").unwrap_or(""));
    if !ws.is_empty() {
        let (m, ma) = like_any(&["x.statement"], &ws);
        sql.push_str(&format!(" AND {m}"));
        a.extend(ma);
    }
    let order = match args.s("sort") {
        Some("oldest") => "x.first_seq ASC",
        Some("newest") => "x.first_seq DESC",
        _ => "x.strength DESC, x.first_seq DESC",
    };
    let q = format!(
        "SELECT x.id, x.statement, x.kind, x.status, x.created_at, x.first_seq, x.first_record_id {sql} ORDER BY {order} LIMIT {}",
        args.i("limit", 20)
    );
    let params_all = a;
    let mut st = conn.prepare(&q)?;
    let rows: Vec<(String, String, String, String, i64, i64, Option<String>)> = st
        .query_map(params_from_iter(params_all.iter()), |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    let mut withheld = 0;
    let mut text = Vec::new();
    for (id, statement, kind, status, created, first_seq, first_rec) in rows {
        let mut sources = Vec::new();
        if let Some(r) = first_rec.as_deref() {
            if let Some(rec) = common::load(&conn, r)? {
                if cx.access.can_read(rec.space.as_deref()) {
                    sources.push(rec.citation(&cx.access, 200, &mut withheld));
                }
            }
        }
        let mut st2 = conn.prepare_cached("SELECT ledger_seq, result, created_at FROM outcomes WHERE direction_id = ?1 ORDER BY created_at")?;
        let outcomes: Vec<Value> = st2
            .query_map([&id], |r| Ok(json!({"seq": r.get::<_, i64>(0)?, "result": r.get::<_, String>(1)?, "at": time(r.get(2)?)})))?
            .collect::<Result<_, _>>()?;
        text.push(format!(
            "- [{status} · since {} · sealed] {} [{id}]",
            day(created),
            cut(&statement, 200)
        ));
        out.push(json!({"ref": id, "statement": statement, "kind": kind, "status": status, "first_seen": day(created),
                        "first_seq": first_seq, "seal": "verified", "sources": sources, "outcomes": outcomes}));
    }
    let links = out
        .iter()
        .filter_map(|d| d["ref"].as_str().map(str::to_string))
        .collect();
    Ok(Out::new(
        json!({"directions": out}),
        if text.is_empty() {
            "No directions.".into()
        } else {
            text.join("\n")
        },
    )
    .links(links))
}

/// `dead_ends`.
pub fn dead_ends(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let ws = words(args.s("topic").unwrap_or(""));
    let (m, a) = like_any(&["x.statement", "x.reason"], &ws);
    let mut sql = format!("SELECT x.id, x.statement, x.reason, x.created_at, ({m}) AS hit FROM dead_ends x WHERE {m} AND {}", cx.access.derived("x"));
    let mut all = a.clone();
    all.extend(a);
    if let Some(p) = args.s("project") {
        sql.push_str(" AND x.project_id = ?");
        all.push(
            common::project(&conn, p)?
                .ok_or_else(|| ToolError::not_found(p))?
                .into(),
        );
    }
    sql.push_str(&format!(
        " ORDER BY hit DESC, x.updated_at DESC LIMIT {}",
        args.i("limit", 10)
    ));
    let mut st = conn.prepare(&sql)?;
    let rows: Vec<(String, String, String, i64)> = st
        .query_map(params_from_iter(all.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut withheld = 0;
    let mut out = Vec::new();
    for (id, statement, reason, created) in rows {
        let mut st2 = conn.prepare_cached(&format!(
            "SELECT {} FROM provenance p JOIN records r ON r.id = p.record_id JOIN sources s ON s.id = r.source_id
              WHERE p.object_type = 'dead_end' AND p.object_id = ?1 AND {} LIMIT 3",
            common::REC_COLS,
            cx.access.records("r")
        ))?;
        let recs: Vec<common::Rec> = st2
            .query_map([&id], common::rec)?
            .collect::<Result<_, _>>()?;
        let hits = ws
            .iter()
            .filter(|w| {
                statement.to_lowercase().contains(w.as_str())
                    || reason.to_lowercase().contains(w.as_str())
            })
            .count();
        #[allow(clippy::cast_precision_loss, reason = "share of matching words")]
        let sim = hits as f64 / ws.len().max(1) as f64;
        out.push(json!({"ref": id, "statement": statement, "reason": reason, "first_seen": day(created),
                        "sources": recs.iter().map(|r| r.citation(&cx.access, 200, &mut withheld)).collect::<Vec<_>>(), "similarity": sim}));
    }
    let mut text =
        String::from("Already tried and failed – do not suggest again without a new reason:");
    for d in &out {
        text.push_str(&format!(
            "\n- {} — {} [{}]",
            d["statement"].as_str().unwrap_or(""),
            d["reason"].as_str().unwrap_or(""),
            d["ref"].as_str().unwrap_or("")
        ));
    }
    if out.is_empty() {
        text.push_str("\n(nothing found)");
    }
    Ok(Out::new(json!({"dead_ends": out}), text))
}

/// What `record_outcome` did: stored an outcome, or (a prediction) asked the person.
enum Asked {
    Stored(i64, String, Option<String>, String),
    Card(Option<String>),
}

/// `record_outcome`.
pub fn record_outcome(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let _ = write_space(cx, None)?;
    let did = args.s("direction_id").unwrap_or("").to_string();
    let result = args.s("result").unwrap_or("").to_string();
    let summary = args.s("summary").unwrap_or("").to_string();
    let now = cx.now();
    let done = cx.write(|tx| {
        let space: Option<Option<String>> = tx
            .query_row("SELECT space_id FROM directions WHERE id = ?1", [&did], |r| r.get(0))
            .optional()?;
        let space = space.ok_or_else(|| ToolError::not_found(&did))?;
        if space.is_some() && !cx.access.can_read(space.as_deref()) {
            return Err(ToolError::new("SPACE_FORBIDDEN", format!("{} may not use this direction's space", cx.client.display_name)));
        }
        let st = write::store(cx, tx, &format!("Outcome of {did}: {result}. {summary}"), Some("log"), None, None, false, &json!({"tool": "record_outcome"}))?;
        let mut ids = vec![st.id.clone()];
        for e in args.list("evidence").unwrap_or_default() {
            ids.push(crate::ctx::record_id(tx, &e)?);
        }
        let mut evidence = Vec::new();
        for id in ids {
            let n: i64 = tx.query_row("SELECT char_count FROM records WHERE id = ?1", [&id], |r| r.get(0))?;
            evidence.push(cortex_core::prefs::Evidence {
                record_id: id,
                quote_start: 0,
                quote_end: usize::try_from(n.max(1)).unwrap_or(1),
            });
        }
        let ledger = cortex_core::ledger::Ledger::load(tx, cx.env.clock())?;
        let draft = cortex_core::directions::store::OutcomeDraft {
            direction_id: did.clone(),
            result: if result == "partly" { "partially".into() } else { result.clone() },
            summary: summary.clone(),
            confidence: 1.0,
            evidence,
        };
        // spec 24 §4.3 / §5: a hypothesis with a check date is resolved by the person only; an
        // agent puts the question "Did it hold?" into their Inbox, nothing is recorded
        if cortex_core::directions::predict::committed(tx, &did)? {
            let card = cortex_core::directions::predict::ask_early(tx, &did, &draft.evidence[0], Some(&draft.result), None, now)?;
            return Ok(Asked::Card(card));
        }
        let rec = cortex_core::directions::store::record_outcome(tx, &ledger, &draft, "agent", &cx.client.actor(), None, now)?;
        let (outcome_id, seq) = match rec {
            cortex_core::directions::store::Recorded::Sealed { id, seq, .. } => (id, i64::try_from(seq).unwrap_or(0)),
            cortex_core::directions::store::Recorded::Skipped { why } => {
                return Err(ToolError::new("CONFLICT", format!("the outcome was not stored ({why})")));
            }
        };
        let status: String = tx.query_row("SELECT status FROM directions WHERE id = ?1", [&did], |r| r.get(0))?;
        let mut dead = None;
        if matches!(result.as_str(), "refuted" | "dropped") {
            if let Some(reason) = args.get("dead_end").and_then(|d| d.s("reason")) {
                let id = cortex_core::ids::new_id("dead");
                let statement: String = tx.query_row("SELECT statement FROM directions WHERE id = ?1", [&did], |r| r.get(0))?;
                tx.execute(
                    "INSERT INTO dead_ends(id, statement, reason, direction_id, space_id, project_id, first_seq, created_at, updated_at, created_by)
                     SELECT ?1, ?2, ?3, id, space_id, project_id, first_seq, ?4, ?4, ?5 FROM directions WHERE id = ?6",
                    params![id, statement, reason, now, cx.client.actor(), did],
                )?;
                dead = Some(id);
            }
        }
        let undo_id = undo::log(cx, tx, "record_outcome", &json!({"direction": did}), &json!({"kind": "retract", "object_type": "outcome", "id": outcome_id, "record": st.id}), None, Some(seq), Some(undo::RETRACT_MS))?;
        Ok(Asked::Stored(seq, status, dead, undo_id))
    })?;
    let (seq, status, dead, undo_id) = match done {
        Asked::Stored(seq, status, dead, undo_id) => (seq, status, dead, undo_id),
        Asked::Card(card) => {
            return Ok(Out::new(
                json!({"outcome_seq": null, "direction": {"ref": did, "status": "open"}, "asked": card}),
                format!("{did} is a prediction with a check date: only the person records its result. The question \"Did it hold?\" is in their Inbox."),
            )
            .links(vec![did]));
        }
    };
    let v = json!({"outcome_seq": seq, "direction": {"ref": did, "status": status}, "dead_end": dead, "undo": undo_id});
    Ok(Out::new(
        v,
        format!("Outcome stored (seq {seq}); {did} is now {status}."),
    )
    .links(vec![did]))
}

/// `prove`.
pub fn prove(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let raw = args.s("entry_id").unwrap_or("");
    let conn = cx.reader()?;
    let seq: i64 = if raw.starts_with("rec_") {
        let id = crate::ctx::record_id(&conn, raw)?;
        let rec = common::load(&conn, &id)?.ok_or_else(|| ToolError::not_found(raw))?;
        if !cx.access.can_read(rec.space.as_deref()) {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!("{} may not read this entry's space", cx.client.display_name),
            ));
        }
        rec.seq.ok_or_else(|| ToolError::not_found(raw))?
    } else {
        raw.strip_prefix("seq_")
            .unwrap_or(raw)
            .parse::<i64>()
            .map_err(|_| ToolError::invalid("/entry_id", "give seq_, rec_ or a number"))?
    };
    let forgotten: Option<Option<i64>> = conn
        .query_row(
            "SELECT forgotten_at FROM ledger_entries WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .optional()?;
    match forgotten {
        None => return Err(ToolError::not_found(&format!("seq_{seq}"))),
        Some(Some(at)) => {
            return Err(ToolError::new("NOT_FOUND", "this entry was forgotten")
                .details(json!({"forgotten": true, "forgotten_at": time(at)})));
        }
        Some(None) => {}
    }
    let dir = match args.s("out_dir") {
        Some(d) => crate::paths::allowed(d, cx.env.home())?,
        None => {
            let home = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .ok_or_else(|| ToolError::invalid("/out_dir", "no home folder"))?;
            home.join("Downloads")
        }
    };
    let reveal = args.b("reveal_content", false);
    let variant = if reveal {
        cortex_core::proof_export::Variant::Reveal
    } else {
        cortex_core::proof_export::Variant::Sealed
    };
    let (day_s, block): (String, Option<String>) = conn.query_row(
        "SELECT (SELECT b.day FROM blocks b WHERE ?1 >= b.first_seq AND (b.last_seq IS NULL OR ?1 <= b.last_seq) ORDER BY b.first_seq DESC LIMIT 1),
                (SELECT b.status FROM blocks b WHERE ?1 >= b.first_seq AND (b.last_seq IS NULL OR ?1 <= b.last_seq) ORDER BY b.first_seq DESC LIMIT 1)",
        [seq],
        |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get(1)?)),
    )?;
    let state = match block.as_deref() {
        Some("stamped") => "stamped",
        Some("sealed") => "sealed",
        _ => "open",
    };
    if state == "open" {
        // the day is not sealed yet: nothing to export before tonight's seal (06)
        let v = json!({"path": null, "bytes": 0, "seq": seq, "day": day_s, "state": "open", "stamps": [],
                       "reveals_content": reveal, "hint": "proof will be complete after tonight's seal; run again tomorrow"});
        cx.write(|tx| {
            undo::log(
                cx,
                tx,
                "prove",
                &json!({"seq": seq}),
                &json!({"kind": "none"}),
                None,
                Some(seq),
                None,
            )
        })?;
        return Ok(Out::new(v, format!("Entry {seq} is in today's open block: the proof will be complete after tonight's seal; run again tomorrow.")));
    }
    let ex = cortex_core::proof_export::export(
        &conn,
        u64::try_from(seq).unwrap_or(0),
        variant,
        cx.now(),
    )?;
    let mut st = conn.prepare("SELECT service, status FROM block_timestamps WHERE day = ?1")?;
    let stamps: Vec<Value> = st
        .query_map([&day_s], |r| {
            Ok(json!({"service": r.get::<_, String>(0)?, "status": r.get::<_, String>(1)?}))
        })?
        .collect::<Result<_, _>>()
        .unwrap_or_default();
    std::fs::create_dir_all(&dir).map_err(|e| ToolError::internal(&e))?;
    let path = dir.join(&ex.file_name);
    std::fs::write(&path, &ex.bytes).map_err(|e| ToolError::internal(&e))?;
    let hint = (state == "open")
        .then_some("proof will be complete after tonight's seal; run again tomorrow");
    let v = json!({"path": path.to_string_lossy(), "bytes": ex.bytes.len(), "seq": seq, "day": day_s, "state": state,
                   "stamps": stamps, "reveals_content": reveal, "hint": hint});
    let undo_id = cx.write(|tx| {
        undo::log(
            cx,
            tx,
            "prove",
            &json!({"seq": seq}),
            &json!({"kind": "none"}),
            None,
            Some(seq),
            None,
        )
    })?;
    let _ = undo_id;
    Ok(Out::new(
        v,
        format!(
            "Proof written to {} ({} bytes, {state}).",
            path.to_string_lossy(),
            ex.bytes.len()
        ),
    ))
}
