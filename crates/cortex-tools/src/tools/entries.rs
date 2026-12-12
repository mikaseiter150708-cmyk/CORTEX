//! Reading and changing entries (07 §2.8.3, §2.8.4).

use super::common::{self, Rec};
use super::{undo, write};
use crate::access::guard_text;
use crate::ctx::{cut, record_id, time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// A readable record, or the right error.
fn readable(cx: &Ctx<'_>, conn: &Connection, raw: &str) -> ToolResult<Rec> {
    let id = record_id(conn, raw)?;
    let rec = common::load(conn, &id)?.ok_or_else(|| ToolError::not_found(raw))?;
    let visible: bool = conn
        .query_row(
            &format!(
                "SELECT 1 FROM records r WHERE r.id = ?1 AND {}",
                cx.access.records("r")
            ),
            [&id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !visible {
        if !cx.access.can_read(rec.space.as_deref()) {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!("{} may not read this entry's space", cx.client.display_name),
            )
            .details(json!({"client": cx.client.slug})));
        }
        return Err(ToolError::not_found(raw));
    }
    Ok(rec)
}

fn neighbours(
    cx: &Ctx<'_>,
    conn: &Connection,
    rec: &Rec,
    before: bool,
    n: i64,
) -> ToolResult<Vec<Value>> {
    let Some(conv) = &rec.conversation else {
        return Ok(Vec::new());
    };
    let (cmp, order) = if before { ("<", "DESC") } else { (">", "ASC") };
    let mut st = conn.prepare(&format!(
        "SELECT {} FROM records r JOIN sources s ON s.id = r.source_id WHERE r.conversation_id = ?1 AND {}
           AND r.position {cmp} (SELECT position FROM records WHERE id = ?2) ORDER BY r.position {order} LIMIT {n}",
        common::REC_COLS,
        cx.access.records("r")
    ))?;
    let mut rows: Vec<Rec> = st
        .query_map(params![conv, rec.id], common::rec)?
        .collect::<Result<_, _>>()?;
    if before {
        rows.reverse();
    }
    let mut w = 0;
    Ok(rows
        .iter()
        .map(|r| r.citation(&cx.access, 600, &mut w))
        .collect())
}

/// `open_entry`.
pub fn open_entry(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let rec = readable(cx, &conn, args.s("id").unwrap_or(""))?;
    let mut withheld = 0;
    let text = guard_text(&rec.text, rec.sealed_category.as_deref(), &mut withheld);
    let mut st = conn.prepare(
        "SELECT secret_type, count(*) FROM redactions WHERE record_id = ?1 GROUP BY secret_type",
    )?;
    let red: Vec<Value> = st
        .query_map([&rec.id], |r| {
            Ok(json!({"type": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?}))
        })?
        .collect::<Result<_, _>>()?;
    let project: Option<String> = match &rec.project {
        Some(p) => conn
            .query_row("SELECT name FROM projects WHERE id = ?1", [p], |r| r.get(0))
            .optional()?,
        None => None,
    };
    let n = args.i("context", 2);
    let entry = json!({
        "ref": rec.id, "seq": rec.seq, "speaker": rec.speaker, "author": rec.author, "reaction": rec.reaction,
        "kind": rec.kind, "text": text, "created_at": time(rec.created_at), "claimed_at": rec.claimed_at.map(time),
        "sealed_at": time(rec.sealed_at), "seal": rec.seal, "space": cx.access.name(rec.space.as_deref()),
        "project": project, "conversation": rec.conversation, "source": rec.source, "redactions": red,
    });
    let before = if n > 0 {
        neighbours(cx, &conn, &rec, true, n)?
    } else {
        Vec::new()
    };
    let after = if n > 0 {
        neighbours(cx, &conn, &rec, false, n)?
    } else {
        Vec::new()
    };
    let mut v = json!({"entry": entry, "before": before, "after": after});
    if args.b("versions", false) {
        let mut st = conn.prepare(
            "SELECT ledger_seq, version_no, created_at, author FROM records
              WHERE coalesce(version_of, id) = (SELECT coalesce(version_of, id) FROM records WHERE id = ?1) ORDER BY version_no",
        )?;
        let vs: Vec<Value> = st
            .query_map([&rec.id], |r| {
                let no: i64 = r.get(1)?;
                Ok(json!({"seq": r.get::<_, Option<i64>>(0)?, "op": if no == 1 { "add" } else { "amend" }, "at": time(r.get(2)?), "author": r.get::<_, String>(3)?}))
            })?
            .collect::<Result<_, _>>()?;
        v["versions"] = json!(vs);
    }
    if args.b("show_in_window", false) && cx.client.ui_control {
        cx.env.emit(
            "ui.command",
            json!({"command": "select", "params": {"select": rec.id}, "client": cx.client.slug}),
        );
    }
    let tag = crate::ctx::who(&rec.author, rec.speaker_name.as_deref());
    let text_out = format!(
        "{tag} {} ({}, seq {}): {}",
        time(rec.created_at),
        rec.seal,
        rec.seq.unwrap_or(0),
        v["entry"]["text"].as_str().unwrap_or("")
    );
    Ok(Out::new(v, text_out).links(vec![rec.id]))
}

/// `thread`.
pub fn thread(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let raw = args.s("id").unwrap_or("");
    let conv: String = if raw.starts_with("conv_") {
        raw.to_string()
    } else {
        readable(cx, &conn, raw)?
            .conversation
            .ok_or_else(|| ToolError::not_found(raw))?
    };
    let head: Option<Value> = conn
        .query_row(
            "SELECT c.id, c.title, s.kind, c.started_at, c.model, (SELECT name FROM projects p WHERE p.id = c.project_id)
               FROM conversations c JOIN sources s ON s.id = c.source_id WHERE c.id = ?1",
            [&conv],
            |r| {
                Ok(json!({"ref": r.get::<_, String>(0)?, "title": r.get::<_, Option<String>>(1)?, "source": r.get::<_, String>(2)?,
                          "started_at": time(r.get(3)?), "model": r.get::<_, Option<String>>(4)?, "project": r.get::<_, Option<String>>(5)?}))
            },
        )
        .optional()?;
    let head = head.ok_or_else(|| ToolError::not_found(raw))?;
    let mode = args.s("machine_output").unwrap_or("short");
    let limit = args.i("limit", 200);
    let off = common::offset("thread", args.s("cursor"))?;
    let omit = if mode == "omit" {
        " AND r.speaker <> 'machine'"
    } else {
        ""
    };
    let total: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM records r WHERE r.conversation_id = ?1 AND {}{omit}",
            cx.access.records("r")
        ),
        [&conv],
        |r| r.get(0),
    )?;
    if total == 0 {
        let any: i64 = conn.query_row(
            "SELECT count(*) FROM records r WHERE r.conversation_id = ?1 AND r.hidden = 0",
            [&conv],
            |r| r.get(0),
        )?;
        if any > 0 {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!(
                    "{} may not read this conversation's space",
                    cx.client.display_name
                ),
            ));
        }
    }
    let mut st = conn.prepare(&format!(
        "SELECT {} FROM records r JOIN sources s ON s.id = r.source_id WHERE r.conversation_id = ?1 AND {}{omit}
          ORDER BY r.position, r.num LIMIT {limit} OFFSET {off}",
        common::REC_COLS,
        cx.access.records("r")
    ))?;
    let rows: Vec<Rec> = st
        .query_map([&conv], common::rec)?
        .collect::<Result<_, _>>()?;
    let mut withheld = 0;
    let mut lines = Vec::new();
    let msgs: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut t = guard_text(&r.text, r.sealed_category.as_deref(), &mut withheld);
            if mode == "short" && r.speaker == "machine" {
                t = cut(&t, 300);
            }
            let hm = time(r.created_at).get(11..16).unwrap_or("").to_string();
            let tag = match (r.author.as_str(), r.speaker.as_str()) {
                ("human", _) => format!("[you {hm}]"),
                (_, "machine") => "[tool]".to_string(),
                ("quoted", _) => format!("[quoted {hm}]"),
                _ => format!(
                    "[ai:{}{}]",
                    r.speaker_name.as_deref().unwrap_or("model"),
                    r.reaction.as_ref().map(|x| format!(" · {x}")).unwrap_or_default()
                ),
            };
            lines.push(format!("{tag} {}", t.replace('\n', " ")));
            json!({"ref": r.id, "speaker": r.speaker, "author": r.author, "reaction": r.reaction, "text": t, "created_at": time(r.created_at)})
        })
        .collect();
    let next = (off + limit < total).then(|| common::cursor("thread", off + limit));
    Ok(Out::new(
        json!({"conversation": head, "messages": msgs, "next_cursor": next}),
        lines.join("\n"),
    )
    .links(vec![conv]))
}

/// `replies`.
pub fn replies(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let rec = readable(cx, &conn, args.s("id").unwrap_or(""))?;
    let limit = args.i("limit", 20);
    let mut out = Vec::new();
    let mut withheld = 0;
    for c in neighbours(cx, &conn, &rec, false, limit)? {
        let mut c = c;
        c["relation"] = json!("next_in_thread");
        out.push(c);
    }
    if args.s("scope") == Some("everywhere") {
        let mut st = conn.prepare(&format!(
            "SELECT {} FROM links l JOIN records r ON r.id = l.from_id JOIN sources s ON s.id = r.source_id
              WHERE l.to_id = ?1 AND l.from_type = 'record' AND {} LIMIT {limit}",
            common::REC_COLS,
            cx.access.records("r")
        ))?;
        let rows: Vec<Rec> = st
            .query_map([&rec.id], common::rec)?
            .collect::<Result<_, _>>()?;
        for r in rows {
            let mut c = r.citation(&cx.access, 300, &mut withheld);
            c["relation"] = json!("links_to");
            out.push(c);
        }
        let mut st = conn.prepare("SELECT object_type, object_id, created_at FROM provenance WHERE record_id = ?1 LIMIT 50")?;
        let rows: Vec<(String, String, i64)> = st
            .query_map([&rec.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (ty, id, at) in rows {
            out.push(json!({"ref": id, "conversation": null, "author": "machine", "reaction": null, "excerpt": format!("{ty} derived from this entry"),
                            "created_at": time(at), "seal": "claimed", "space": null, "score": 0.5, "relation": "derived"}));
        }
    }
    out.truncate(usize::try_from(limit).unwrap_or(20));
    let text = out
        .iter()
        .map(|c| {
            format!(
                "- {} {} [{}]",
                c["relation"].as_str().unwrap_or(""),
                c["excerpt"].as_str().unwrap_or("").replace('\n', " "),
                c["ref"].as_str().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Out::new(
        json!({"replies": out}),
        if text.is_empty() {
            "No replies.".into()
        } else {
            text
        },
    ))
}

/// `preview_file`.
pub fn preview_file(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let raw = args.s("id").unwrap_or("");
    let max = usize::try_from(args.i("max_chars", 4000)).unwrap_or(4000);
    let (path, recs): (String, Vec<Rec>) = if raw.starts_with("rec_") {
        let rec = readable(cx, &conn, raw)?;
        let path: Option<String> = conn
            .query_row("SELECT coalesce(json_extract(r.meta, '$.path'), s.path_or_url, c.title) FROM records r JOIN sources s ON s.id = r.source_id LEFT JOIN conversations c ON c.id = r.conversation_id WHERE r.id = ?1", [&rec.id], |r| r.get(0))
            .optional()?
            .flatten();
        let conv = rec.conversation.clone();
        let all = match conv {
            Some(c) => {
                let mut st = conn.prepare(&format!(
                    "SELECT {} FROM records r JOIN sources s ON s.id = r.source_id WHERE r.conversation_id = ?1 AND {} ORDER BY r.position",
                    common::REC_COLS,
                    cx.access.records("r")
                ))?;
                let v = st.query_map([c], common::rec)?.collect::<Result<_, _>>()?;
                v
            }
            None => vec![rec],
        };
        (path.unwrap_or_else(|| raw.to_string()), all)
    } else {
        let mut st = conn.prepare(&format!(
            "SELECT {} FROM records r JOIN sources s ON s.id = r.source_id JOIN conversations c ON c.id = r.conversation_id
              WHERE (s.path_or_url = ?1 OR json_extract(c.meta, '$.path') = ?1) AND {} ORDER BY r.position LIMIT 2000",
            common::REC_COLS,
            cx.access.records("r")
        ))?;
        let rows: Vec<Rec> = st
            .query_map([raw], common::rec)?
            .collect::<Result<_, _>>()?;
        if rows.is_empty() {
            return Err(ToolError::not_found(raw));
        }
        (raw.to_string(), rows)
    };
    let pages: Option<(usize, usize)> = args.s("pages").and_then(|p| {
        let (a, b) = p.split_once('-').unwrap_or((p, p));
        Some((a.parse().ok()?, b.parse().ok()?))
    });
    let mut withheld = 0;
    let mut text = String::new();
    for (i, r) in recs.iter().enumerate() {
        if let Some((a, b)) = pages {
            if i + 1 < a || i + 1 > b {
                continue;
            }
        }
        text.push_str(&guard_text(
            &r.text,
            r.sealed_category.as_deref(),
            &mut withheld,
        ));
        text.push_str("\n\n");
    }
    let truncated = text.chars().count() > max;
    let excerpt = cut(text.trim_end(), max);
    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
    let ty = name.rsplit('.').next().unwrap_or("").to_lowercase();
    let v = json!({"file": {"path": path, "type": ty, "bytes": text.len(), "pages": recs.len()}, "excerpt": excerpt, "truncated": truncated});
    Ok(Out::new(v, excerpt))
}

/// `edit_entry`: an agent changes only its own machine entries (new `amend`); on a human entry it
/// leaves a correction proposal in the Inbox, and the original stays unchanged.
pub fn edit_entry(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let text = args.s("text").unwrap_or("").to_string();
    let reason = args.s("reason").map(str::to_string);
    let now = cx.now();
    let (v, msg, link) = cx.write(|tx| {
        let rec = readable(cx, tx, args.s("id").unwrap_or(""))?;
        let current: Option<i64> = tx
            .query_row("SELECT ledger_seq FROM records WHERE id = ?1 AND is_current = 1", [&rec.id], |r| r.get(0))
            .optional()?
            .flatten();
        let tomb: bool = rec.seq.is_some_and(|s| {
            tx.query_row("SELECT forgotten_at IS NOT NULL FROM ledger_entries WHERE seq = ?1", [s], |r| r.get::<_, bool>(0))
                .unwrap_or(false)
        });
        if tomb {
            return Err(ToolError::new("LEDGER_IMMUTABLE", "this entry was forgotten and cannot be changed"));
        }
        if let Some(exp) = args.get("expected_seq").and_then(Value::as_i64) {
            if current != Some(exp) {
                return Err(ToolError::new("CONFLICT", "the entry changed since you read it")
                    .details(json!({"expected_seq": exp, "current_seq": current})));
            }
        }
        let person = write::by_the_person(cx);
        if person && rec.author == "human" {
            // Talk to it in the window, or the person at her terminal: she corrects her own words
            // herself, at once (07 §2.8.4, 06 §2): a new dated version, the first wording stays
            if !cx.access.can_write(rec.space.as_deref()) {
                return Err(ToolError::new("WRITE_FORBIDDEN", "this entry's space may not be written"));
            }
            let (new_id, new_seq, prev) = write::amend_record(cx, tx, &rec.id, &text, reason.as_deref(), true)?;
            let undo_id = undo::log(cx, tx, "edit_entry", &json!({"ref": new_id}), &json!({"kind": "amend", "record": new_id, "text": rec.text, "person": true}), None, new_seq, None)?;
            let v = json!({"status": "amended", "new_seq": new_seq, "previous_seq": prev, "inbox_item": null, "undo": undo_id, "ref": new_id});
            return Ok((v, format!("Corrected: {new_id} is the new dated version (seq {}); the first wording stays in the history.", new_seq.unwrap_or(0)), new_id));
        }
        if rec.author == "human" || rec.author == "quoted" {
            let id = cortex_core::ids::new_id("inb");
            tx.execute(
                "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, status, priority, created_at)
                 VALUES (?1, 'correction_proposal', 'record', ?2, ?3, 'open', 1, ?4)",
                params![id, rec.id, json!({"text": text, "reason": reason, "client": cx.client.slug, "via": cx.surface}).to_string(), now],
            )?;
            let v = json!({"status": "proposed", "new_seq": null, "previous_seq": rec.seq, "inbox_item": id, "undo": null, "ref": rec.id});
            return Ok((v, format!("The user's own words are not changed; a correction proposal waits in the Inbox ({id})."), rec.id));
        }
        let own: Option<String> = tx.query_row("SELECT client_id FROM records WHERE id = ?1", [&rec.id], |r| r.get(0))?;
        if own.as_deref() != Some(cx.client.id.as_str()) {
            return Err(ToolError::new("WRITE_FORBIDDEN", "an agent may only change entries it wrote itself"));
        }
        if !cx.access.can_write(rec.space.as_deref()) {
            return Err(ToolError::new("WRITE_FORBIDDEN", format!("{} may not write in this entry's space", cx.client.display_name)));
        }
        let (new_id, new_seq, prev) = write::amend_own(cx, tx, &rec.id, &text, reason.as_deref())?;
        let undo_id = undo::log(cx, tx, "edit_entry", &json!({"ref": new_id}), &json!({"kind": "amend", "record": new_id, "text": rec.text}), None, new_seq, None)?;
        let v = json!({"status": "amended", "new_seq": new_seq, "previous_seq": prev, "inbox_item": null, "undo": undo_id, "ref": new_id});
        Ok((v, format!("Amended: {new_id} is the new dated version (seq {}); the original stays.", new_seq.unwrap_or(0)), new_id))
    })?;
    Ok(Out::new(v, msg).links(vec![link]))
}
