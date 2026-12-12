//! Looking after the record (07 §2.8.7). Admin tools need the client's admin switch; rules and
//! "Not mine" are the person's decision (D-049), so an agent's call waits for the person's yes.

use super::undo;
use crate::confirm;
use crate::ctx::{time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use cortex_core::ledger::Ledger;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

/// Imports wait for yes from this many entries (07 §2.5).
pub const IMPORT_CONFIRM_FROM: u64 = 5000;

fn needs_yes(
    cx: &Ctx<'_>,
    tool: &str,
    args: &Value,
    est: &Value,
    msg: &str,
) -> ToolResult<Option<Out>> {
    match args.s("confirm_token") {
        Some(t) => {
            cx.write(|tx| confirm::redeem(tx, t, tool, args, cx.now()))?;
            Ok(None)
        }
        None => {
            let v = cx.write(|tx| {
                confirm::ask(
                    tx,
                    Some(&cx.client.id),
                    tool,
                    args,
                    est,
                    false,
                    msg,
                    cx.now(),
                )
            })?;
            Ok(Some(Out::new(v, msg)))
        }
    }
}

/// `import`.
pub fn import(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let tmp;
    let path = if let Some(p) = args.s("path") {
        crate::paths::allowed(p, cx.env.home())?
    } else if let (Some(b64), Some(name)) = (args.s("content_base64"), args.s("filename")) {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|_| ToolError::invalid("/content_base64", "not base64"))?;
        if bytes.len() > 25 * 1024 * 1024 {
            return Err(ToolError::invalid("/content_base64", "at most 25 MB"));
        }
        let safe: String = name
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        let dir = cx.env.home().join("inbox");
        std::fs::create_dir_all(&dir).map_err(|e| ToolError::internal(&e))?;
        tmp = dir.join(format!("{}-{safe}", cortex_core::ids::new_id("upl")));
        std::fs::write(&tmp, bytes).map_err(|e| ToolError::internal(&e))?;
        tmp.clone()
    } else if args.s("url").is_some() || args.s("source") == Some("url") {
        return Err(ToolError::new(
            "FEATURE_DISABLED",
            "importing web pages through an agent is off",
        )
        .hint("Import the page from the app."));
    } else {
        return Err(ToolError::invalid(
            "/path",
            "give path, or content_base64 with filename",
        ));
    };
    if !path.exists() {
        return Err(ToolError::not_found(&path.to_string_lossy()));
    }
    let source = args.s("source").unwrap_or("auto");
    let kind = if source == "auto" {
        cortex_core::ingest::registry::sure_kind(&path)
            .map_err(|e| {
                let tried: Vec<&str> = cortex_core::ingest::registry::detect(&path)
                    .map(|d| d.iter().map(|x| x.kind).collect())
                    .unwrap_or_default();
                ToolError::invalid("/source", e.to_string()).details(json!({"tried": tried}))
            })?
            .to_string()
    } else {
        let k = source.to_string();
        if !cortex_core::ingest::registry::importers()
            .iter()
            .any(|i| i.kind == k)
        {
            return Err(
                ToolError::invalid("/source", format!("source {k} is not available yet"))
                    .details(json!({"tried": [k]})),
            );
        }
        k
    };
    let bytes = if path.is_file() {
        std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
    } else {
        walk_bytes(&path)
    };
    let records = bytes / 400 + 1;
    let est = json!({"files": 1, "records": records, "duration_s": records / 8000 * 60 + 1, "ai_cost": null});
    if records >= IMPORT_CONFIRM_FROM {
        if let Some(o) = needs_yes(
            cx,
            "import",
            args,
            &est,
            &format!("This imports about {records} entries. The user must approve it in CORTEX."),
        )? {
            let mut v = o.structured.clone();
            v["detected_source"] = json!(kind);
            return Ok(Out::new(v, o.text));
        }
    }
    let p = path.to_string_lossy().to_string();
    let job = cx.write(|tx| {
        let j = cortex_core::jobs::enqueue(
            tx,
            "import_path",
            &json!({"path": p, "kind": kind}),
            cortex_core::jobs::prio::USER_IMPORT,
            Some(&format!("import:{p}")),
            cx.now(),
        )?;
        undo::log(
            cx,
            tx,
            "import",
            &json!({"job": j}),
            &json!({"kind": "none"}),
            None,
            None,
            None,
        )?;
        Ok(j)
    })?;
    cx.env.wake_worker();
    Ok(Out::new(
        json!({"job": job, "detected_source": kind, "estimate": est, "status": "queued"}),
        format!("Import queued as {job} ({kind}, about {records} entries)."),
    ))
}

fn walk_bytes(dir: &std::path::Path) -> u64 {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            if seen > 100_000 {
                return n;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => n += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    n
}

/// `import_status` (class meta: names and numbers only).
pub fn import_status(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let mut sql = String::from(
        "SELECT id, type, status, progress, progress_detail, error, created_at, started_at, finished_at FROM jobs WHERE 1",
    );
    let mut a: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(j) = args.s("job") {
        sql.push_str(" AND id = ?");
        a.push(j.to_string().into());
    } else if args.b("active_only", true) {
        sql.push_str(" AND status NOT IN ('done','failed','cancelled')");
    }
    if let Some(t) = args.s("type") {
        sql.push_str(" AND type = ?");
        a.push(t.to_string().into());
    }
    sql.push_str(&format!(
        " ORDER BY created_at DESC LIMIT {}",
        args.i("limit", 20)
    ));
    let mut st = conn.prepare(&sql)?;
    let jobs: Vec<Value> = st
        .query_map(rusqlite::params_from_iter(a.iter()), |r| {
            let d: String = r.get(4)?;
            let d: Value = serde_json::from_str(&d).unwrap_or_else(|_| json!({}));
            let status: String = r.get(2)?;
            Ok(json!({"job": r.get::<_, String>(0)?, "type": r.get::<_, String>(1)?, "status": status,
                "progress": r.get::<_, f64>(3)?, "label": d.get("label").cloned().unwrap_or(Value::Null),
                "done": d.get("done").cloned().unwrap_or(json!(0)), "total": d.get("total").cloned().unwrap_or(json!(0)),
                "eta_s": d.get("eta_s").cloned().unwrap_or(Value::Null), "error": r.get::<_, Option<String>>(5)?,
                "created_at": time(r.get(6)?), "started_at": r.get::<_, Option<i64>>(7)?.map(time),
                "finished_at": r.get::<_, Option<i64>>(8)?.map(time)}))
        })?
        .collect::<Result<_, _>>()?;
    if let Some(j) = args.s("job") {
        if jobs.is_empty() {
            return Err(ToolError::not_found(j));
        }
    }
    let text = if jobs.is_empty() {
        "No jobs running.".into()
    } else {
        jobs.iter()
            .map(|j| {
                format!(
                    "- {} {} {} {:.0} %",
                    j["job"].as_str().unwrap_or(""),
                    j["type"].as_str().unwrap_or(""),
                    j["status"].as_str().unwrap_or(""),
                    j["progress"].as_f64().unwrap_or(0.0) * 100.0
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Out::new(json!({"jobs": jobs}), text))
}

fn quote(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `add_exclusion`.
pub fn add_exclusion(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let rule = args.get("rule").cloned().unwrap_or_default();
    let v = rule.s("value").unwrap_or("").trim();
    if v.is_empty() {
        return Err(ToolError::invalid("/rule/value", "the value is empty"));
    }
    let line = match rule.s("type").unwrap_or("") {
        "source" => format!("source:{v}"),
        "folder" => format!("folder:{}", quote(v)),
        "project" => format!("project:{}", quote(v)),
        "keyword" => format!("text:{}", quote(v)),
        "conversation" => format!("conversation:{}", quote(v)),
        "app" => format!("app:{}", quote(v)),
        "regex" => format!("text~/{}/", v.replace('/', "\\/")),
        _ => return Err(ToolError::invalid("/rule/type", "unknown rule type")),
    };
    let past = rule.s("scope") == Some("future_and_past");
    if let Some(o) = needs_yes(
        cx,
        "add_exclusion",
        args,
        &json!({"rule": line, "past": past}),
        &format!(
            "{} asks to keep out “{line}”. The user must approve it in CORTEX.",
            cx.client.display_name
        ),
    )? {
        return Ok(o);
    }
    let (id, affected, undo_id) = cx.write(|tx| {
        let ledger = Ledger::load(tx, cx.env.clock())?;
        let r = cortex_core::exclude::add_rule(tx, &ledger, &line, "ai", past)?;
        let affected = if past {
            cortex_core::exclude::enqueue_apply(tx, &r.id, cx.now())?;
            let parsed = cortex_core::exclude::parse(&r.rule).ok();
            parsed
                .and_then(|p| cortex_core::exclude::preview(tx, &p).ok())
                .map_or(0, |p| p.records)
        } else {
            0
        };
        let u = undo::log(
            cx,
            tx,
            "add_exclusion",
            &json!({"rule": r.id}),
            &json!({"kind": "exclusion", "rule": r.id}),
            None,
            r.ledger_seq,
            None,
        )?;
        Ok((r.id, affected, u))
    })?;
    cx.env.wake_worker();
    Ok(Out::new(
        json!({"exclusion": id, "affected_existing": affected, "undo": undo_id}),
        format!("Exclusion {id} added: {line}."),
    ))
}

/// `mark_not_mine`.
pub fn mark_not_mine(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let raw = args.s("conversation").unwrap_or("");
    let conv: String = {
        let conn = cx.reader()?;
        if raw.starts_with("conv_") {
            raw.to_string()
        } else {
            let id = crate::ctx::record_id(&conn, raw)?;
            conn.query_row(
                "SELECT conversation_id FROM records WHERE id = ?1",
                [&id],
                |r| r.get::<_, Option<String>>(0),
            )?
            .ok_or_else(|| ToolError::not_found(raw))?
        }
    };
    if let Some(o) = needs_yes(
        cx,
        "mark_not_mine",
        args,
        &json!({"conversation": conv}),
        &format!(
            "{} asks to mark a conversation as not yours. The user must approve it in CORTEX.",
            cx.client.display_name
        ),
    )? {
        return Ok(o);
    }
    let (m, undo_id) = cx.write(|tx| {
        let exists: Option<String> = tx
            .query_row("SELECT id FROM conversations WHERE id = ?1", [&conv], |r| {
                r.get(0)
            })
            .optional()?;
        exists.ok_or_else(|| ToolError::not_found(&conv))?;
        let ledger = Ledger::load(tx, cx.env.clock())?;
        let scope = cortex_core::not_mine::Scope::Conversation(conv.clone());
        let m = cortex_core::not_mine::mark(tx, &ledger, &scope, "ai")?;
        cortex_core::not_mine::enqueue(tx, &scope, false, cx.now())?;
        let u = undo::log(
            cx,
            tx,
            "mark_not_mine",
            &json!({"conversation": conv}),
            &json!({"kind": "not_mine", "conversation": conv}),
            None,
            Some(m.ledger_seq),
            None,
        )?;
        Ok((m, u))
    })?;
    cx.env.wake_worker();
    let v = json!({"conversation": conv, "hidden_records": m.hidden_records, "notes_affected": m.notes_affected, "ledger_seq": m.ledger_seq, "undo": undo_id});
    Ok(Out::new(
        v,
        format!("Marked as not yours: {} records hidden.", m.hidden_records),
    ))
}

/// `backup`: listed only when backups are on; this version has no backup writer yet.
pub fn backup(cx: &Ctx<'_>, _args: &Value) -> ToolResult<Out> {
    let on = cortex_core::db::get_setting(&*cx.reader()?, "backup.enabled")?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !on {
        return Err(ToolError::new("FEATURE_DISABLED", "backup is off")
            .hint("Turn it on in CORTEX → Settings → Backup."));
    }
    Err(ToolError::new(
        "FEATURE_DISABLED",
        "backups are not available in this version",
    ))
}

/// `timestamp`: sends only the fingerprints of sealed blocks (06), when stamping is on.
pub fn timestamp(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    if !cortex_core::stamp::settings(&conn)?.enabled {
        return Err(ToolError::new("FEATURE_DISABLED", "timestamps are off")
            .hint("Turn them on in CORTEX → Settings → Seal."));
    }
    let days: Vec<String> = match args.s("block") {
        Some(b) => vec![b.strip_prefix("blk_").unwrap_or(b).to_string()],
        None => {
            let mut st =
                conn.prepare("SELECT day FROM blocks WHERE status = 'sealed' ORDER BY day")?;
            let v = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
            v
        }
    };
    drop(conn);
    let services = args
        .list("services")
        .unwrap_or_else(|| vec!["opentimestamps".into(), "rfc3161".into()]);
    let submitted = cx.write(|tx| {
        let mut out = Vec::new();
        for d in &days {
            let status: Option<String> = tx
                .query_row("SELECT status FROM blocks WHERE day = ?1", [d], |r| {
                    r.get(0)
                })
                .optional()?;
            match status.as_deref() {
                Some("sealed" | "stamped") => {}
                Some(_) => {
                    return Err(ToolError::new(
                        "CONFLICT",
                        format!("the day {d} is not sealed yet"),
                    ))
                }
                None => return Err(ToolError::not_found(d)),
            }
            cortex_core::jobs::enqueue(
                tx,
                "stamp_block",
                &json!({"day": d}),
                30,
                Some(&format!("stamp:{d}")),
                cx.now(),
            )?;
            for s in &services {
                out.push(json!({"block": format!("blk_{d}"), "service": s, "status": "pending"}));
            }
        }
        undo::log(
            cx,
            tx,
            "timestamp",
            &json!({"days": days}),
            &json!({"kind": "none"}),
            None,
            None,
            None,
        )?;
        Ok(out)
    })?;
    cx.env.wake_worker();
    let _ = params![1];
    Ok(Out::new(
        json!({"submitted": submitted}),
        format!("{} blocks queued for timestamps.", days.len()),
    ))
}
