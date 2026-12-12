//! Search and ask (07 §2.8.2).

use super::common::{self, hidden, like_any, words};
use crate::ctx::{cut, day, time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use rusqlite::params_from_iter;
use serde_json::{json, Value};

/// `ask`.
pub fn ask(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let v = cx.env.recall().ask(cx, args)?;
    if args.b("show_in_window", false) && cx.client.ui_control {
        let ids: Vec<Value> = v["used"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| c["ref"].clone())
            .collect();
        cx.env.emit(
            "ui.command",
            json!({"command": "answer", "params": {"ids": ids}, "client": cx.client.slug}),
        );
    }
    let links = v["used"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["ref"].as_str().map(str::to_string))
        .collect();
    let mut text = v["answer"].as_str().unwrap_or("").to_string();
    for (i, c) in v["used"]
        .as_array()
        .into_iter()
        .flatten()
        .take(5)
        .enumerate()
    {
        text.push_str(&format!(
            "\n[{}] = {}",
            i + 1,
            c["ref"].as_str().unwrap_or("")
        ));
    }
    Ok(Out::new(v, text).links(links))
}

fn file_type(name: &str, mime: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "pdf" => "pdf",
        "docx" | "doc" => "docx",
        "md" | "markdown" => "md",
        "txt" => "txt",
        "csv" => "csv",
        "png" | "jpg" | "jpeg" | "gif" | "heic" | "webp" => "image",
        "mp3" | "m4a" | "wav" | "aac" => "audio",
        "rs" | "ts" | "tsx" | "js" | "py" | "swift" | "go" | "java" | "c" | "h" | "cpp"
        | "json" | "toml" | "yaml" | "sh" => "code",
        _ if mime.starts_with("image/") => "image",
        _ if mime.starts_with("audio/") => "audio",
        _ => "other",
    }
}

/// `find_files`.
pub fn find_files(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let q = args.s("query").unwrap_or("");
    let limit = usize::try_from(args.i("limit", 20)).unwrap_or(20);
    let types = args.list("types");
    let rights = cx.access.records("r");
    let mut files: Vec<Value> = Vec::new();
    // imported files: attachments of readable records
    let mut st = conn.prepare(&format!(
        "SELECT a.id, coalesce(a.original_name, a.rel_path), a.mime, a.bytes, min(r.created_at), max(r.created_at), count(*),
                group_concat(DISTINCT r.conversation_id)
           FROM attachments a JOIN record_attachments ra ON ra.attachment_id = a.id JOIN records r ON r.id = ra.record_id
          WHERE {rights} AND lower(coalesce(a.original_name, a.rel_path)) LIKE ?1 GROUP BY a.id LIMIT 200"
    ))?;
    let rows = st.query_map([format!("%{}%", q.to_lowercase())], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, Option<String>>(7)?,
        ))
    })?;
    for row in rows {
        let (id, name, mime, bytes, first, last, n, convs) = row?;
        let ty = file_type(&name, &mime);
        files.push(json!({"ref": id, "path": name, "name": name.rsplit('/').next().unwrap_or(&name), "type": ty,
            "bytes": bytes, "exists": true, "first_seen": day(first), "last_seen": day(last), "mentions": n,
            "conversations": convs.unwrap_or_default().split(',').filter(|c| !c.is_empty()).take(5).collect::<Vec<_>>()}));
    }
    // file sources (imported paths)
    let mut st = conn.prepare(
        "SELECT id, path_or_url, created_at FROM sources WHERE path_or_url IS NOT NULL AND lower(path_or_url) LIKE ?1 AND status <> 'removed' LIMIT 100",
    )?;
    let rows = st.query_map([format!("%{}%", q.to_lowercase())], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (id, path, at) = row?;
        let n: i64 = conn.query_row(
            &format!("SELECT count(*) FROM records r WHERE r.source_id = ?1 AND {rights}"),
            [&id],
            |r| r.get(0),
        )?;
        if n == 0 {
            continue;
        }
        files.push(json!({"ref": id, "path": path, "name": path.rsplit('/').next().unwrap_or(&path), "type": file_type(&path, ""),
            "bytes": null, "exists": std::path::Path::new(&path).exists(), "first_seen": day(at), "last_seen": day(at),
            "mentions": n, "conversations": []}));
    }
    // paths only mentioned in conversations
    if args.b("mentioned", true) && !q.trim().is_empty() {
        let found = common::search(
            cx,
            &conn,
            q,
            " AND (r.text LIKE '%/%.%' OR r.text LIKE '%~/%')",
            &[],
            "newest",
            200,
            0,
        )?;
        let re = regex::Regex::new(r"(?:~|/Users|/home|/tmp|\.)?/[\w.\-/ ]*\w\.\w{1,6}")
            .map_err(|e| ToolError::internal(&e))?;
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for h in &found.hits {
            if h.sealed_category.is_some() {
                continue;
            }
            for m in re.find_iter(&h.text) {
                let p = m.as_str().trim().to_string();
                if !p.to_lowercase().contains(&q.to_lowercase()) {
                    continue;
                }
                if let Some(&i) = seen.get(&p) {
                    let f: &mut Value = &mut files[i];
                    f["mentions"] = json!(f["mentions"].as_i64().unwrap_or(0) + 1);
                    f["first_seen"] = json!(day(h.created_at));
                    continue;
                }
                seen.insert(p.clone(), files.len());
                let name = p.rsplit('/').next().unwrap_or(&p).to_string();
                files.push(json!({"ref": h.id, "path": p, "name": name, "type": file_type(&name, ""), "bytes": null,
                    "exists": std::path::Path::new(&p).exists(), "first_seen": day(h.created_at), "last_seen": day(h.created_at),
                    "mentions": 1, "conversations": h.conversation.iter().collect::<Vec<_>>()}));
            }
        }
    }
    if let Some(t) = types.filter(|t| !t.is_empty()) {
        files.retain(|f| t.iter().any(|x| f["type"] == *x.as_str()));
    }
    if args.b("exists_only", false) {
        files.retain(|f| f["exists"] == true);
    }
    files.truncate(limit);
    let text = if files.is_empty() {
        "No files found.".into()
    } else {
        files
            .iter()
            .map(|f| {
                format!(
                    "- {} ({}, {} mentions) [{}]",
                    f["path"].as_str().unwrap_or(""),
                    f["type"].as_str().unwrap_or(""),
                    f["mentions"],
                    f["ref"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Out::new(json!({"files": files}), text))
}

/// `first_mention`.
pub fn first_mention(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let topic = args.s("topic").unwrap_or("");
    let basis = if args.s("basis") == Some("sealed") {
        "sealed"
    } else {
        "claimed"
    };
    let mut extra = String::new();
    if args.s("author").unwrap_or("human") == "human" {
        extra.push_str(" AND r.author = 'human'");
    }
    let n = args.i("candidates", 3);
    let order = if basis == "sealed" {
        "oldest_sealed"
    } else {
        "oldest"
    };
    let found = if order == "oldest" {
        common::search(cx, &conn, topic, &extra, &[], "oldest", n + 1, 0)?
    } else {
        let fq = cortex_core::search::fts_query(topic);
        let access = cx.access.records("r");
        let mut st = conn.prepare(&format!(
            "SELECT {} FROM fts_records f JOIN records r ON r.num = f.rowid JOIN sources s ON s.id = r.source_id
              WHERE fts_records MATCH ?1 AND {access}{extra} ORDER BY r.sealed_at ASC LIMIT {}",
            common::REC_COLS,
            n + 1
        ))?;
        let hits = st.query_map([fq], common::rec)?.collect::<Result<_, _>>()?;
        common::Found {
            hits,
            total: 0,
            hidden: 0,
        }
    };
    let mut withheld = 0;
    let mut cites: Vec<Value> = found
        .hits
        .iter()
        .map(|h| {
            let mut c = h.citation(&cx.access, 300, &mut withheld);
            c["similarity"] = json!(1.0);
            c["provable_since"] = json!(time(h.sealed_at));
            c
        })
        .collect();
    if cites.is_empty() {
        return Ok(Out::new(
            json!({"first": null, "also": [], "note": "Not found in the record."}),
            "Not found in the record.",
        ));
    }
    let first = cites.remove(0);
    let h = &found.hits[0];
    let note = match h.claimed_at {
        Some(c) if (c - h.sealed_at).abs() > 86_400_000 => format!(
            "Claimed date {} comes from {}; provable since {}.",
            day(c),
            h.source,
            day(h.sealed_at)
        ),
        _ => format!("Written and sealed on {}.", day(h.sealed_at)),
    };
    let text = format!(
        "First mention {} ({}): {} [src: {}]\n{note}",
        first["created_at"]
            .as_str()
            .unwrap_or("")
            .get(..10)
            .unwrap_or(""),
        first["seal"].as_str().unwrap_or(""),
        first["excerpt"].as_str().unwrap_or("").replace('\n', " "),
        first["ref"].as_str().unwrap_or("")
    );
    let link = first["ref"].as_str().unwrap_or("").to_string();
    cites.truncate(usize::try_from(n - 1).unwrap_or(2));
    Ok(Out::new(json!({"first": first, "also": cites, "note": note}), text).links(vec![link]))
}

/// `what_next`: open directions, active projects and stale notes, scored without a model:
/// freshness × open evidence × (1 − dead-end similarity).
pub fn what_next(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let now = cx.now();
    let horizon = args.i("horizon_days", 7) * 86_400_000;
    let mut out: Vec<Value> = Vec::new();
    let pfilter = match args.s("project") {
        Some(p) => Some(common::project(&conn, p)?.ok_or_else(|| ToolError::not_found(p))?),
        None => None,
    };
    let pf = |col: &str| {
        pfilter
            .as_ref()
            .map(|p| format!(" AND {col} = '{}'", p.replace('\'', "")))
            .unwrap_or_default()
    };
    let mut st = conn.prepare(&format!(
        "SELECT x.id, x.statement, coalesce(x.last_seen, x.created_at), x.strength,
                (SELECT count(*) FROM provenance p WHERE p.object_type = 'direction' AND p.object_id = x.id)
           FROM directions x WHERE x.status = 'open' AND {}{} LIMIT 200",
        cx.access.derived("x"),
        pf("x.project_id")
    ))?;
    let rows: Vec<(String, String, i64, f64, i64)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, statement, seen, strength, n) in rows {
        let ws = words(&statement);
        let (m, a) = like_any(&["statement"], &ws);
        let dead: i64 = conn.query_row(
            &format!("SELECT count(*) FROM dead_ends WHERE {m}"),
            params_from_iter(a.iter()),
            |r| r.get(0),
        )?;
        #[allow(clippy::cast_precision_loss, reason = "scores")]
        let fresh = 1.0 / (1.0 + ((now - seen).max(0) as f64 / horizon.max(1) as f64));
        #[allow(clippy::cast_precision_loss, reason = "scores")]
        let score =
            fresh * (1.0 + n as f64).ln_1p() * strength.max(0.1) * if dead > 0 { 0.5 } else { 1.0 };
        out.push(json!({"title": cut(&statement, 120), "why": format!("open since {}, {n} pieces of evidence", day(seen)),
                        "score": score, "refs": [id], "kind": "direction"}));
    }
    let mut st = conn.prepare(&format!(
        "SELECT id, name, coalesce(last_active, created_at) FROM projects WHERE status = 'active'{} ORDER BY last_active DESC LIMIT 20",
        pf("id")
    ))?;
    let rows: Vec<(String, String, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, name, at) in rows {
        #[allow(clippy::cast_precision_loss, reason = "scores")]
        let score = 0.6 / (1.0 + ((now - at).max(0) as f64 / horizon.max(1) as f64));
        out.push(json!({"title": format!("Continue {name}"), "why": format!("active project, last activity {}", day(at)),
                        "score": score, "refs": [id], "kind": "project"}));
    }
    let mut st = conn.prepare(&format!(
        "SELECT x.id, x.title FROM notes x WHERE x.stale = 1 AND {}{} LIMIT 20",
        cx.access.derived("x"),
        pf("x.project_id")
    ))?;
    let rows: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, title) in rows {
        out.push(json!({"title": format!("Update the note “{title}”"), "why": "newer material than the note", "score": 0.3, "refs": [id], "kind": "stale_note"}));
    }
    out.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["score"].as_f64().unwrap_or(0.0))
    });
    out.truncate(usize::try_from(args.i("limit", 5)).unwrap_or(5));
    let text = if out.is_empty() {
        "Nothing open right now.".into()
    } else {
        out.iter()
            .enumerate()
            .map(|(i, s)| {
                format!(
                    "{}. {} — {}",
                    i + 1,
                    s["title"].as_str().unwrap_or(""),
                    s["why"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Out::new(json!({"suggestions": out}), text))
}

/// `hidden` helper re-export for other modules.
#[must_use]
pub fn hidden_of(n: i64) -> Value {
    hidden(n)
}
