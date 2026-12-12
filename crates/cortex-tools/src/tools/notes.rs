//! Notes, folders and tagging (07 §2.8.5). Every change is a derived layer: the person's words
//! stay untouched, rows carry `created_by = agent:<client>`.

use super::common::{self, Rec};
use super::undo;
use crate::confirm;
use crate::ctx::{cut, time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{json, Value};

/// Large runs wait for yes from this many entries (07 §2.5).
pub const CONFIRM_FROM: usize = 500;

/// Keep `folders.entry_count` right after memberships moved.
pub fn recount(tx: &Connection) -> ToolResult<()> {
    tx.execute(
        "UPDATE folders SET entry_count = (SELECT count(*) FROM folder_membership m WHERE m.folder_id = folders.id)",
        [],
    )?;
    Ok(())
}

fn vault(cx: &Ctx<'_>, conn: &Connection) -> ToolResult<std::path::PathBuf> {
    let set = cortex_core::db::get_setting(conn, "vault.path")?;
    Ok(set
        .and_then(|v| v.as_str().map(std::path::PathBuf::from))
        .unwrap_or_else(|| cx.env.home().join("vault")))
}

fn frontmatter(text: &str) -> (Value, String) {
    let Some(rest) = text.strip_prefix("---\n") else {
        return (json!({}), text.to_string());
    };
    let Some((head, body)) = rest.split_once("\n---") else {
        return (json!({}), text.to_string());
    };
    let mut m = serde_json::Map::new();
    for line in head.lines() {
        if let Some((k, v)) = line.split_once(':') {
            m.insert(k.trim().to_string(), json!(v.trim().trim_matches('"')));
        }
    }
    (Value::Object(m), body.trim_start_matches('\n').to_string())
}

/// `read_note`: the Markdown file word for word.
pub fn read_note(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let root = vault(cx, &conn)?;
    let row: Option<(String, Option<String>, Option<String>, String)> = if let Some(id) =
        args.s("id")
    {
        conn.query_row(
            "SELECT id, file_path, space_id, body_md FROM notes WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
    } else if let Some(t) = args.s("title") {
        conn.query_row("SELECT id, file_path, space_id, body_md FROM notes WHERE title = ?1 COLLATE NOCASE LIMIT 1", [t], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?
    } else {
        None
    };
    if let Some((_, _, space, _)) = &row {
        if space.is_some() && !cx.access.can_read(space.as_deref()) {
            return Err(ToolError::new(
                "SPACE_FORBIDDEN",
                format!("{} may not read this note's space", cx.client.display_name),
            ));
        }
    }
    let rel = match (args.s("path"), &row) {
        (Some(p), _) => Some(p.to_string()),
        (None, Some((_, fp, _, _))) => fp.clone(),
        (None, None) => {
            return Err(ToolError::not_found(
                args.s("id").or(args.s("title")).unwrap_or(""),
            ))
        }
    };
    let (text, path, modified) = match rel {
        Some(rel) => {
            let p = root.join(&rel);
            let real_root = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
            let real = std::fs::canonicalize(&p).map_err(|_| ToolError::not_found(&rel))?;
            if !real.starts_with(&real_root) || rel.contains("..") {
                return Err(
                    ToolError::new("PATH_NOT_ALLOWED", "the path is outside the vault")
                        .details(json!({"path": rel})),
                );
            }
            let t = std::fs::read_to_string(&real).map_err(|_| ToolError::not_found(&rel))?;
            let m = std::fs::metadata(&real)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| i64::try_from(d.as_millis()).unwrap_or(0));
            (t, rel, m)
        }
        None => {
            let (_, _, _, body) = row.clone().ok_or_else(|| ToolError::not_found(""))?;
            (body, String::new(), None)
        }
    };
    let (fm, body) = frontmatter(&text);
    let by = fm
        .get("created_by")
        .and_then(Value::as_str)
        .map_or("mixed", |c| {
            if c == "human" || c == "user" {
                "human"
            } else {
                "machine"
            }
        });
    let reff = row.as_ref().map(|r| r.0.clone());
    let v = json!({"path": path, "frontmatter": fm, "body_md": body, "modified_at": modified.map(time), "ref": reff, "authored_by": by});
    Ok(Out::new(v, text))
}

fn scope_records(
    cx: &Ctx<'_>,
    conn: &Connection,
    scope: Option<&Value>,
    path: &str,
) -> ToolResult<(String, Vec<rusqlite::types::Value>)> {
    let (extra, args) = common::filter_sql(cx, scope, cx.now(), path)?;
    Ok((
        format!(
            "FROM records r JOIN sources s ON s.id = r.source_id WHERE {}{extra}",
            cx.access.records("r")
        ),
        args,
    ))
    .map(|(a, b)| {
        let _ = conn;
        (a, b)
    })
}

/// `propose_folders` (No AI: by project, or by kind for `themes`). Nothing is created.
pub fn propose_folders(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let (from, a) = scope_records(cx, &conn, args.get("scope"), "/scope")?;
    let max = args.i("max_folders", 20);
    let (key, label) = if args.s("style") == Some("themes") {
        ("coalesce(r.kind, 'other')", "coalesce(r.kind, 'other')")
    } else {
        (
            "r.project_id",
            "(SELECT name FROM projects p WHERE p.id = r.project_id)",
        )
    };
    let mut st = conn.prepare(&format!(
        "SELECT {key}, {label}, count(*) {from} AND {key} IS NOT NULL GROUP BY {key} ORDER BY count(*) DESC LIMIT {max}"
    ))?;
    let groups: Vec<(String, Option<String>, i64)> = st
        .query_map(params_from_iter(a.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) {from}"),
        params_from_iter(a.iter()),
        |r| r.get(0),
    )?;
    let mut folders = Vec::new();
    let mut filed = 0;
    let mut withheld = 0;
    for (k, name, n) in groups {
        let mut st = conn.prepare(&format!(
            "SELECT {} {from} AND {key} = ? ORDER BY r.created_at DESC LIMIT 3",
            common::REC_COLS
        ))?;
        let mut args2 = a.clone();
        args2.push(k.clone().into());
        let ex: Vec<Rec> = st
            .query_map(params_from_iter(args2.iter()), common::rec)?
            .collect::<Result<_, _>>()?;
        filed += n;
        let fname = name.unwrap_or_else(|| k.clone());
        let existing: Vec<String> = {
            let mut st = conn.prepare(
                "SELECT id FROM folders WHERE name = ?1 COLLATE NOCASE AND merged_into IS NULL",
            )?;
            let v = st
                .query_map([&fname], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            v
        };
        folders.push(json!({"name": fname, "description": format!("{n} entries"), "entries": n, "key": k,
            "examples": ex.iter().map(|r| r.citation(&cx.access, 160, &mut withheld)).collect::<Vec<_>>(),
            "merges_existing": existing}));
    }
    let run = cortex_core::ids::new_id("run");
    let now = cx.now();
    cx.write(|tx| {
        tx.execute(
            "INSERT INTO derivation_runs(id, step, agent, mode, scope_json, started_at, finished_at, output_count, status)
             VALUES (?1, 'propose_folders', ?2, 'no_ai', ?3, ?4, ?4, ?5, 'ok')",
            params![run, cx.client.actor(), json!({"style": args.s("style").unwrap_or("projects"), "folders": folders.iter().map(|f| json!({"name": f["name"], "key": f["key"]})).collect::<Vec<_>>(), "scope": args.get("scope")}).to_string(), now, i64::try_from(folders.len()).unwrap_or(0)],
        )?;
        Ok(())
    })?;
    let text = folders
        .iter()
        .enumerate()
        .map(|(i, f)| {
            format!(
                "{i}. {} ({} entries)",
                f["name"].as_str().unwrap_or(""),
                f["entries"]
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Out::new(
        json!({"proposal": run, "folders": folders, "unfiled_after": total - filed}),
        if text.is_empty() {
            "No folders to propose.".into()
        } else {
            text
        },
    ))
}

fn folder_id(conn: &Connection, f: &str) -> ToolResult<String> {
    conn.query_row(
        "SELECT id FROM folders WHERE (id = ?1 OR name = ?1 COLLATE NOCASE) AND merged_into IS NULL ORDER BY created_at LIMIT 1",
        [f],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| ToolError::not_found(f))
}

/// File records into a folder inside a transaction; returns (filed, skipped, moves for undo).
fn file_into(
    cx: &Ctx<'_>,
    tx: &Connection,
    folder: &str,
    ids: &[String],
    mode: &str,
) -> ToolResult<(usize, Vec<Value>, Vec<Value>)> {
    let mut filed = 0;
    let mut skipped = Vec::new();
    let mut moves = Vec::new();
    let now = cx.now();
    for raw in ids {
        let Ok(id) = crate::ctx::record_id(tx, raw) else {
            skipped.push(json!({"ref": raw, "reason": "not_found"}));
            continue;
        };
        let ok = tx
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
        if !ok {
            skipped.push(json!({"ref": raw, "reason": "space_not_allowed"}));
            continue;
        }
        let from: Vec<String> = {
            let mut st = tx.prepare("SELECT folder_id FROM folder_membership WHERE object_type = 'record' AND object_id = ?1 AND folder_id <> ?2")?;
            let v = st
                .query_map(params![id, folder], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            v
        };
        if mode == "move" {
            tx.execute("DELETE FROM folder_membership WHERE object_type = 'record' AND object_id = ?1 AND folder_id <> ?2", params![id, folder])?;
        }
        let n = tx.execute(
            "INSERT OR IGNORE INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) VALUES (?1, 'record', ?2, CASE WHEN EXISTS (SELECT 1 FROM folder_membership x WHERE x.object_type = 'record' AND x.object_id = ?2 AND x.is_primary = 1) THEN 0 ELSE 1 END, ?3, ?4)",
            params![folder, id, cx.client.actor(), now],
        )?;
        filed += n;
        moves.push(json!({"id": id, "type": "record", "to": folder, "from": if mode == "move" { from } else { Vec::new() }}));
    }
    recount(tx)?;
    Ok((filed, skipped, moves))
}

/// `make_folder`.
pub fn make_folder(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let name = args.s("name").unwrap_or("").trim().to_string();
    let now = cx.now();
    let (id, filed, undo_id) = cx.write(|tx| {
        let parent = match args.s("parent") {
            Some(p) => Some(folder_id(tx, p)?),
            None => None,
        };
        let exists: Option<String> = tx
            .query_row(
                "SELECT id FROM folders WHERE name = ?1 COLLATE NOCASE AND merged_into IS NULL AND coalesce(parent_id, '') = coalesce(?2, '')",
                params![name, parent],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Err(ToolError::new("CONFLICT", "a folder with this name exists").details(json!({"folder": exists})));
        }
        let id = cortex_core::ids::new_id("fld");
        tx.execute(
            "INSERT INTO folders(id, name, parent_id, origin, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, 'ai', ?4, ?5, ?5)",
            params![id, name, parent, cx.client.actor(), now],
        )?;
        let mut filed = 0;
        if let (Some(p), true) = (args.get("from_proposal"), args.b("file_now", true)) {
            let run = p.s("proposal").unwrap_or("");
            let idx = usize::try_from(p.i("index", 0)).unwrap_or(0);
            let scope: Option<String> = tx
                .query_row("SELECT scope_json FROM derivation_runs WHERE id = ?1 AND step = 'propose_folders'", [run], |r| r.get(0))
                .optional()?;
            let scope: Value = serde_json::from_str(&scope.ok_or_else(|| ToolError::not_found(run))?).unwrap_or_default();
            let f = scope["folders"].get(idx).cloned().ok_or_else(|| ToolError::invalid("/from_proposal/index", "no such folder in the proposal"))?;
            let key = f.s("key").unwrap_or("").to_string();
            let col = if scope.s("style") == Some("themes") { "coalesce(r.kind, 'other')" } else { "r.project_id" };
            let ids: Vec<String> = {
                let mut st = tx.prepare(&format!("SELECT r.id FROM records r WHERE {} AND {col} = ?1 LIMIT 5000", cx.access.records("r")))?;
                let v = st.query_map([key], |r| r.get(0))?.collect::<Result<_, _>>()?;
                v
            };
            filed = file_into(cx, tx, &id, &ids, "add")?.0;
        }
        let u = undo::log(cx, tx, "make_folder", &json!({"name": name}), &json!({"kind": "folder_created", "folder": id}), None, None, None)?;
        Ok((id, filed, u))
    })?;
    Ok(Out::new(
        json!({"folder": id, "filed": filed, "undo": undo_id}),
        format!("Folder {name} ({id}) made, {filed} entries filed."),
    ))
}

/// `file_entries`.
pub fn file_entries(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let ids = args.list("ids").unwrap_or_default();
    let mode = args.s("mode").unwrap_or("move").to_string();
    if ids.len() >= CONFIRM_FROM {
        if let Some(t) = args.s("confirm_token") {
            cx.write(|tx| confirm::redeem(tx, t, "file_entries", args, cx.now()))?;
        } else {
            let est = json!({"entries": ids.len(), "tokens_in": 0, "tokens_out": 0, "cost": {"amount": 0, "currency": "USD"}, "duration_s": 1});
            let v = cx.write(|tx| {
                confirm::ask(
                    tx,
                    Some(&cx.client.id),
                    "file_entries",
                    args,
                    &est,
                    false,
                    &format!(
                        "This files {} entries. The user must approve it in CORTEX.",
                        ids.len()
                    ),
                    cx.now(),
                )
            })?;
            let msg = v["message"].as_str().unwrap_or("").to_string();
            return Ok(Out::new(v, msg));
        }
    }
    let (filed, skipped, undo_id) = cx.write(|tx| {
        let folder = folder_id(tx, args.s("folder").unwrap_or(""))?;
        let (filed, skipped, moves) = file_into(cx, tx, &folder, &ids, &mode)?;
        let u = undo::log(
            cx,
            tx,
            "file_entries",
            &json!({"folder": folder, "count": filed}),
            &json!({"kind": "filed", "moves": moves}),
            None,
            None,
            None,
        )?;
        Ok((filed, skipped, u))
    })?;
    Ok(Out::new(
        json!({"filed": filed, "skipped": skipped, "undo": undo_id}),
        format!("{filed} entries filed, {} skipped.", skipped.len()),
    ))
}

/// The folders the window shows, in order (`window:first`, `window:second` of the app's own AI,
/// 07 §2.8.6): folder ids from the selection, then from the visible ids and the view's parameters.
fn window_folders(cx: &Ctx<'_>) -> ToolResult<Vec<String>> {
    fn take(out: &mut Vec<String>, v: &Value) {
        let mut push = |x: &Value| {
            let id = x.as_str().or_else(|| x.get("id").and_then(Value::as_str));
            if let Some(id) = id.filter(|i| i.starts_with("fld_")) {
                if !out.iter().any(|o| o == id) {
                    out.push(id.to_string());
                }
            }
        };
        match v {
            Value::Array(a) => a.iter().for_each(&mut push),
            x => push(x),
        }
    }
    let view = cortex_core::db::get_setting(&*cx.reader()?, "ui.view")?.unwrap_or(Value::Null);
    let mut out: Vec<String> = Vec::new();
    for p in [
        "/selection",
        "/visible_ids",
        "/params/folders",
        "/params/folder",
        "/params/a",
        "/params/b",
    ] {
        if let Some(v) = view.pointer(p) {
            take(&mut out, v);
        }
    }
    // the folders a view or the tutorial put in front (`ui.focus_folders`), when the window state
    // itself names fewer than two
    if out.len() < 2 {
        if let Some(v) = cortex_core::db::get_setting(&*cx.reader()?, "ui.focus_folders")? {
            take(&mut out, &v);
        }
    }
    Ok(out)
}

/// `window:first` / `window:second` → the folder the window shows there.
fn window_ref(cx: &Ctx<'_>, v: &str) -> ToolResult<String> {
    let i = match v {
        "window:first" => 0,
        "window:second" => 1,
        _ => return Ok(v.to_string()),
    };
    window_folders(cx)?.into_iter().nth(i).ok_or_else(|| {
        ToolError::invalid(
            "/a",
            "the window does not show two folders; select the two folders first, then say it again",
        )
    })
}

/// `merge_folders`: b goes into a; only assignments move. `window:first` / `window:second` name
/// the folders the window shows.
pub fn merge_folders(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let now = cx.now();
    let mut resolved = args.clone();
    for k in ["a", "b"] {
        if let Some(v) = args.s(k).filter(|v| v.starts_with("window:")) {
            resolved[k] = Value::String(window_ref(cx, v)?);
        }
    }
    let args = &resolved;
    let (a, b, n) = {
        let conn = cx.reader()?;
        let get = |f: &str| -> ToolResult<(String, Option<String>)> {
            conn.query_row(
                "SELECT id, merged_into FROM folders WHERE id = ?1 OR name = ?1 COLLATE NOCASE ORDER BY merged_into IS NULL DESC LIMIT 1",
                [f],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| ToolError::not_found(f))
        };
        let (a, am) = get(args.s("a").unwrap_or(""))?;
        let (b, bm) = get(args.s("b").unwrap_or(""))?;
        if am.is_some() || bm.is_some() || a == b {
            return Err(ToolError::new(
                "CONFLICT",
                "these folders were already merged",
            ));
        }
        let n: i64 = conn.query_row(
            "SELECT count(*) FROM folder_membership WHERE folder_id = ?1",
            [&b],
            |r| r.get(0),
        )?;
        (a, b, n)
    };
    if usize::try_from(n).unwrap_or(0) >= CONFIRM_FROM {
        if let Some(t) = args.s("confirm_token") {
            cx.write(|tx| confirm::redeem(tx, t, "merge_folders", args, now))?;
        } else {
            let est = json!({"entries": n, "tokens_in": 0, "tokens_out": 0, "cost": {"amount": 0, "currency": "USD"}, "duration_s": 1});
            let v = cx.write(|tx| confirm::ask(tx, Some(&cx.client.id), "merge_folders", args, &est, false,
                &format!("This moves {n} entries into one folder. The user must approve it in CORTEX."), now))?;
            let msg = v["message"].as_str().unwrap_or("").to_string();
            return Ok(Out::new(v, msg));
        }
    }
    let (moved, undo_id, from_name, into_name) = cx.write(|tx| {
        let items: Vec<(String, String)> = {
            let mut st = tx.prepare("SELECT object_type, object_id FROM folder_membership WHERE folder_id = ?1")?;
            let v = st.query_map([&b], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            v
        };
        let mut moved = Vec::new();
        for (ty, id) in &items {
            tx.execute("DELETE FROM folder_membership WHERE folder_id = ?1 AND object_type = ?2 AND object_id = ?3", params![b, ty, id])?;
            let ins = tx.execute(
                "INSERT OR IGNORE INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) VALUES (?1, ?2, ?3, CASE WHEN EXISTS (SELECT 1 FROM folder_membership x WHERE x.object_type = ?2 AND x.object_id = ?3 AND x.is_primary = 1) THEN 0 ELSE 1 END, ?4, ?5)",
                params![a, ty, id, cx.client.actor(), now],
            )?;
            tx.execute("DELETE FROM folder_membership WHERE folder_id = ?1 AND object_type = ?2 AND object_id = ?3", params![b, ty, id])?;
            if ins > 0 {
                moved.push(json!({"type": ty, "id": id}));
            }
        }
        let old_name: String = tx.query_row("SELECT name FROM folders WHERE id = ?1", [&a], |r| r.get(0))?;
        let b_name: String = tx.query_row("SELECT name FROM folders WHERE id = ?1", [&b], |r| r.get(0))?;
        match args.s("keep_name") {
            Some("b") => {
                tx.execute("UPDATE folders SET name = (SELECT name FROM folders WHERE id = ?2) WHERE id = ?1", params![a, b])?;
            }
            Some("a") | None => {}
            Some(other) => {
                tx.execute("UPDATE folders SET name = ?2 WHERE id = ?1", params![a, other])?;
            }
        }
        tx.execute("UPDATE folders SET merged_into = ?2, updated_at = ?3 WHERE id = ?1", params![b, a, now])?;
        recount(tx)?;
        let u = undo::log(cx, tx, "merge_folders", &json!({"a": a, "b": b}), &json!({"kind": "merged", "from": b, "into": a, "moved": moved, "name": old_name}), None, None, None)?;
        let new_name: String = tx.query_row("SELECT name FROM folders WHERE id = ?1", [&a], |r| r.get(0))?;
        Ok((moved.len(), u, b_name, new_name))
    })?;
    cx.env.emit(
        "folders.merged",
        json!({"folder": a, "from": b, "moved": moved, "client": cx.client.slug}),
    );
    // the banner names both folders (critic round 2: "merged the two folders" named neither)
    let banner = cut(
        &format!("Your AI merged “{from_name}” into “{into_name}”"),
        120,
    );
    Ok(Out::new(
        json!({"folder": a, "moved": moved, "undo": undo_id, "banner": banner, "from_name": from_name, "into_name": into_name}),
        format!("Merged: {moved} entries of “{from_name}” now in “{into_name}”; nothing was filed anew."),
    ))
}

/// Is the built-in model to write notes (spec 22 §6: its notes task measured good enough)? Else the
/// No-AI note of 05 §12.8 ("extraktive Note") is built here and now.
fn notes_on_model(conn: &Connection) -> bool {
    cortex_core::db::get_setting(conn, "memory.builtin.quality")
        .ok()
        .flatten()
        .and_then(|v| {
            v.get("notes")
                .and_then(|n| n.get("quality"))
                .and_then(Value::as_str)
                .map(|q| q != "no_ai")
        })
        .unwrap_or(false)
}

/// `refresh_stale_notes` (07 §2.8.5, 05 §12.8): always two-stage (it may cost model time). After the
/// yes every stale note with a subject is brought up to date by the note writer of 05 §12: when the
/// built-in model is to write notes, a `write_notes` job is queued for them (the worker runs it under
/// the model's gates); otherwise — the built-in model's notes task is "waiting", or no model — the
/// No-AI note (§12.8 "No AI: extraktive Note") is rebuilt here, at once. Each updated note names the
/// records its new version came from; the whole refresh is one action with Undo.
#[allow(
    clippy::too_many_lines,
    reason = "estimate, yes, run and report of one tool"
)]
pub fn refresh_stale_notes(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let mut st = conn.prepare(&format!(
        "SELECT x.id FROM notes x WHERE x.stale = 1 AND {} ORDER BY x.updated_at, x.id LIMIT {}",
        cx.access.derived("x"),
        args.i("limit", 25)
    ))?;
    let mut stale: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if let Some(only) = args.list("notes") {
        stale.retain(|n| only.contains(n));
    }
    drop(st);
    let on_model = notes_on_model(&conn);
    drop(conn);
    let est = json!({"entries": stale.len(), "tokens_in": 0, "tokens_out": 0, "cost": {"amount": 0, "currency": "USD"}, "duration_s": stale.len()});
    if args.b("dry_run", false) {
        return Ok(Out::new(
            json!({"updated": [], "skipped": [], "estimate": est}),
            format!("{} notes would be refreshed.", stale.len()),
        ));
    }
    let Some(t) = args.s("confirm_token") else {
        let v = cx.write(|tx| {
            confirm::ask(
                tx,
                Some(&cx.client.id),
                "refresh_stale_notes",
                args,
                &est,
                false,
                &format!(
                    "This refreshes {} notes. The user must approve it in CORTEX.",
                    stale.len()
                ),
                cx.now(),
            )
        })?;
        let msg = v["message"].as_str().unwrap_or("").to_string();
        return Ok(Out::new(v, msg));
    };
    cx.write(|tx| confirm::redeem(tx, t, "refresh_stale_notes", args, cx.now()))?;
    // the subjects of the stale notes; a note without one (a person's, an import) is not a run's
    let conn = cx.reader()?;
    let mut targets: Vec<(String, cortex_core::notes::Target)> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    for n in &stale {
        let row = cortex_core::notes::store::get(&conn, n)?;
        match row.as_ref().and_then(|r| {
            r.target
                .as_ref()
                .and_then(|(ty, id)| cortex_core::notes::Target::from_parts(ty, id))
                .filter(|_| !r.human)
        }) {
            Some(t) => targets.push((n.clone(), t)),
            None => skipped.push(json!({"ref": n, "reason": if row.is_some_and(|r| r.human) { "yours" } else { "no_subject" }})),
        }
    }
    let payload = json!({"targets": targets.iter().map(|(_, t)| json!({"type": t.target_type(), "id": t.id})).collect::<Vec<_>>()});
    let vault = cortex_core::notes::vault::configured(&conn)?
        .unwrap_or_else(|| cx.env.home().join("vault"));
    drop(conn);
    if targets.is_empty() {
        return Ok(Out::new(
            json!({"updated": [], "skipped": skipped}),
            if skipped.is_empty() {
                "Every note is up to date.".to_string()
            } else {
                format!(
                    "{} notes are out of date but have no subject a run may write for.",
                    skipped.len()
                )
            },
        ));
    }
    if on_model {
        // the worker writes them through the built-in model, under its gates (spec 22 §5)
        let job = cx.write(|tx| {
            Ok(cortex_core::jobs::enqueue(
                tx,
                cortex_core::notes::STEP,
                &payload,
                cortex_core::notes::PRIORITY,
                None,
                cx.now(),
            )?)
        })?;
        cx.env.wake_worker();
        return Ok(Out::new(
            json!({"updated": [], "skipped": skipped, "queued": job}),
            format!(
                "{} notes are being refreshed by the built-in AI (job {job}).",
                targets.len()
            ),
        ));
    }
    // No AI: the run happens now, as a job of its own that no worker picks up
    let job = cx.write(|tx| {
        let id = cortex_core::jobs::enqueue(
            tx,
            cortex_core::notes::STEP,
            &payload,
            cortex_core::notes::PRIORITY,
            None,
            cx.now(),
        )?;
        tx.execute(
            "UPDATE jobs SET status = 'running', lease_owner = 'tool:refresh_stale_notes', lease_until = ?2, started_at = ?3 WHERE id = ?1",
            params![id, cx.now() + 600_000, cx.now()],
        )?;
        Ok(id)
    })?;
    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
    let deps = cortex_core::notes::Deps {
        tokens: &tok,
        ai: None,
        vault: Some(&vault),
    };
    let stats = cortex_core::notes::run_job(cx.env.db(), cx.env.clock(), &job, &deps)?;
    let written: Vec<String> = stats["notes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let conn = cx.reader()?;
    let mut updated: Vec<Value> = Vec::new();
    let mut undo_notes: Vec<Value> = Vec::new();
    let mut titles: Vec<String> = Vec::new();
    for (n, _) in &targets {
        if !written.contains(n) {
            skipped.push(json!({"ref": n, "reason": "nothing_new"}));
            continue;
        }
        let (title, version, added, removed, from): (String, i64, i64, i64, Option<String>) = conn.query_row(
            "SELECT x.title, x.current_version, v.diff_added, v.diff_removed, v.from_records_json \
               FROM notes x JOIN note_versions v ON v.note_id = x.id AND v.version = x.current_version WHERE x.id = ?1",
            [n],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let sources: Vec<String> = from
            .as_deref()
            .and_then(|f| serde_json::from_str(f).ok())
            .unwrap_or_default();
        // the entries the new version came from, as the chat shows them (date, words, who)
        let tz = cortex_core::recall::owner_tz(&conn);
        let mut items: Vec<Value> = Vec::new();
        for id in sources.iter().take(5) {
            let row: Option<(String, i64, bool, Option<String>)> = conn
                .query_row(
                    "SELECT text, coalesce(claimed_at, created_at), claimed_at IS NOT NULL, speaker FROM records WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((text, at, claimed, speaker)) = row {
                items.push(json!({
                    "id": id,
                    "quote": cortex_core::recall::ask::excerpt(&text, &[], cortex_core::recall::ask::SOURCE_EXCERPT),
                    "date": cortex_core::recall::pack::day(at, &tz),
                    "claimed": claimed,
                    "speaker": speaker,
                }));
            }
        }
        updated.push(json!({
            "ref": n, "title": title, "version": version, "new_sources": sources.len(),
            "diff_lines": added + removed, "sources": sources.iter().take(10).collect::<Vec<_>>(),
            "source_items": items,
        }));
        undo_notes.push(json!({"note": n, "version": version}));
        titles.push(title);
    }
    drop(conn);
    // notes whose new material changed nothing are up to date now as well
    let banner = match titles.as_slice() {
        [] => None,
        [one] => Some(cut(
            &format!("Your AI brought the note “{one}” up to date"),
            120,
        )),
        many => Some(format!("Your AI brought {} notes up to date", many.len())),
    };
    let undo_id = if undo_notes.is_empty() {
        None
    } else {
        Some(cx.write(|tx| {
            undo::log(
                cx,
                tx,
                "refresh_stale_notes",
                &json!({"notes": stale}),
                &json!({"kind": "notes_refreshed", "notes": undo_notes, "vault": vault.to_string_lossy()}),
                banner.as_deref(),
                None,
                None,
            )
        })?)
    };
    let text = if updated.is_empty() {
        "Every note is up to date.".to_string()
    } else {
        updated
            .iter()
            .map(|u| {
                format!(
                    "Refreshed {} (version {}, from {} entries).",
                    u["title"].as_str().unwrap_or(""),
                    u["version"],
                    u["new_sources"]
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut v = json!({"updated": updated, "skipped": skipped, "undo": undo_id});
    if let Some(b) = banner {
        v["banner"] = json!(b);
    }
    Ok(Out::new(v, text))
}

/// `propose_schemas` (No AI: existing schemas and the kinds present in the scope).
pub fn propose_schemas(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let (from, a) = scope_records(cx, &conn, args.get("scope"), "/scope")?;
    let mut st = conn.prepare(&format!(
        "SELECT coalesce(r.kind, 'other'), count(*) {from} GROUP BY 1 ORDER BY 2 DESC LIMIT 12"
    ))?;
    let kinds: Vec<(String, i64)> = st
        .query_map(params_from_iter(a.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let total: i64 = kinds.iter().map(|k| k.1).sum();
    let mut schemas = vec![json!({
        "name": "Kind of entry",
        "labels": kinds.iter().map(|(k, n)| json!({"label": k, "description": format!("{n} entries")})).collect::<Vec<_>>(),
        "why": "the kinds already found by the rules, as a starting schema",
        "sample_fit": if total > 0 { 1.0 } else { 0.0 },
    })];
    let mut st = conn.prepare("SELECT s.name, s.description, (SELECT json_group_array(label) FROM schema_labels l WHERE l.schema_id = s.id) FROM schemas s ORDER BY s.updated_at DESC LIMIT 9")?;
    let rows: Vec<(String, Option<String>, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (name, desc, labels) in rows {
        let ls: Vec<String> = serde_json::from_str(&labels).unwrap_or_default();
        schemas.push(json!({"name": name, "labels": ls.iter().map(|l| json!({"label": l, "description": ""})).collect::<Vec<_>>(),
                            "why": desc.unwrap_or_else(|| "an existing schema".into()), "sample_fit": 0.5}));
    }
    schemas.truncate(usize::try_from(args.i("max", 5)).unwrap_or(5));
    let text = schemas
        .iter()
        .map(|s| {
            format!(
                "- {} ({} labels)",
                s["name"].as_str().unwrap_or(""),
                s["labels"].as_array().map_or(0, Vec::len)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Out::new(json!({"schemas": schemas}), text))
}

/// `run_schema`: estimate first, after the yes a tagging run and a job. Tagging needs a language
/// model, none is wired in the service yet: the job waits as `blocked` (`NEEDS_MODEL`).
pub fn run_schema(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let schema = args.get("schema").cloned().unwrap_or(Value::Null);
    let (schema_id, tested) = match &schema {
        Value::String(s) => {
            let row: Option<(String, i64)> = conn
                .query_row(
                    "SELECT id, (SELECT count(*) FROM derivation_runs d WHERE d.schema_id = s.id) FROM schemas s WHERE id = ?1 OR name = ?1 COLLATE NOCASE LIMIT 1",
                    [s],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (id, runs) = row.ok_or_else(|| ToolError::not_found(s))?;
            (Some(id), runs > 0)
        }
        Value::Object(_) => (None, false),
        _ => {
            return Err(ToolError::invalid(
                "/schema",
                "give a schema id, name or {name, labels}",
            ))
        }
    };
    let sample = args.get("sample").and_then(Value::as_i64);
    if !tested && sample.is_none() {
        return Err(
            ToolError::invalid("/sample", "this schema never ran on a sample")
                .hint("test it on a sample first"),
        );
    }
    let (from, a) = scope_records(cx, &conn, args.get("scope"), "/scope")?;
    let n: i64 = conn.query_row(
        &format!("SELECT count(*) {from}"),
        params_from_iter(a.iter()),
        |r| r.get(0),
    )?;
    let entries = sample.map_or(n, |s| s.min(n));
    drop(conn);
    let est = json!({"entries": entries, "tokens_in": entries * 300, "tokens_out": entries * 10,
                     "cost": {"amount": 0, "currency": "USD", "provider": null, "model": args.s("model")}, "duration_s": entries / 10 + 1});
    let Some(token) = args.s("confirm_token") else {
        let v = cx.write(|tx| {
            confirm::ask(
                tx,
                Some(&cx.client.id),
                "run_schema",
                args,
                &est,
                false,
                &format!("This run tags {entries} entries. The user must approve it in CORTEX."),
                cx.now(),
            )
        })?;
        let msg = v["message"].as_str().unwrap_or("").to_string();
        return Ok(Out::new(v, msg));
    };
    let now = cx.now();
    let (run, job) = cx.write(|tx| {
        confirm::redeem(tx, token, "run_schema", args, now)?;
        let run = cortex_core::ids::new_id("run");
        tx.execute(
            "INSERT INTO derivation_runs(id, step, agent, mode, schema_id, scope_json, estimate_json, approved_at, started_at, status)
             VALUES (?1, 'tagging', ?2, 'no_ai', ?3, ?4, ?5, ?6, ?6, 'running')",
            params![run, cx.client.actor(), schema_id, json!({"scope": args.get("scope"), "sample": sample, "schema": schema}).to_string(), est.to_string(), now],
        )?;
        let job = cortex_core::jobs::enqueue(tx, "run_schema", &json!({"run": run}), 20, None, now)?;
        tx.execute(
            "UPDATE jobs SET status = 'blocked', error_code = 'NEEDS_MODEL', error = 'tagging needs a language model' WHERE id = ?1",
            [&job],
        )?;
        tx.execute("UPDATE derivation_runs SET job_id = ?2 WHERE id = ?1", params![run, job])?;
        undo::log(cx, tx, "run_schema", &json!({"run": run}), &json!({"kind": "none"}), None, None, None)?;
        Ok((run, job))
    })?;
    Ok(Out::new(
        json!({"run": run, "job": job, "status": "blocked"}),
        format!("Run {run} approved; job {job} waits for a language model (none is set up)."),
    ))
}

/// `compare_runs`.
pub fn compare_runs(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let get = |r: &str| -> ToolResult<Option<String>> {
        let row: Option<Option<String>> = conn
            .query_row(
                "SELECT schema_id FROM derivation_runs WHERE id = ?1",
                [r],
                |x| x.get(0),
            )
            .optional()?;
        row.ok_or_else(|| ToolError::not_found(r))
    };
    let (a, b) = (args.s("a").unwrap_or(""), args.s("b").unwrap_or(""));
    let (sa, sb) = (get(a)?, get(b)?);
    let mut warnings = Vec::new();
    if sa != sb {
        warnings.push("different_schemas");
    }
    let labels = |run: &str| -> ToolResult<std::collections::HashMap<String, String>> {
        let mut st = conn.prepare("SELECT t.object_id, g.name FROM taggings t JOIN tags g ON g.id = t.tag_id WHERE t.run_id = ?1")?;
        let rows = st.query_map([run], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    };
    let (la, lb) = (labels(a)?, labels(b)?);
    let both: Vec<&String> = la.keys().filter(|k| lb.contains_key(*k)).collect();
    let agree = both.iter().filter(|k| la[**k] == lb[**k]).count();
    #[allow(clippy::cast_precision_loss, reason = "shares")]
    let agreement = if both.is_empty() {
        0.0
    } else {
        agree as f64 / both.len() as f64
    };
    let mut per: std::collections::BTreeMap<String, (i64, i64, i64)> =
        std::collections::BTreeMap::new();
    for v in la.values() {
        per.entry(v.clone()).or_default().0 += 1;
    }
    for v in lb.values() {
        per.entry(v.clone()).or_default().1 += 1;
    }
    for k in &both {
        if la[*k] == lb[*k] {
            per.entry(la[*k].clone()).or_default().2 += 1;
        }
    }
    let disagreements: Vec<Value> = both
        .iter()
        .filter(|k| la[**k] != lb[**k])
        .take(usize::try_from(args.i("limit", 50)).unwrap_or(50))
        .map(|k| json!({"ref": k, "a_label": la[*k], "b_label": lb[*k], "excerpt": ""}))
        .collect();
    let v = json!({"agreement": agreement, "cohen_kappa": Value::Null,
        "per_label": per.into_iter().map(|(l, (x, y, z))| json!({"label": l, "a": x, "b": y, "both": z})).collect::<Vec<_>>(),
        "disagreements": disagreements, "warnings": warnings});
    Ok(Out::new(
        v,
        format!(
            "Agreement {:.0} % on {} entries.",
            agreement * 100.0,
            both.len()
        ),
    ))
}

/// `coverage`.
pub fn coverage(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let s = args.s("schema").unwrap_or("");
    let schema: String = conn
        .query_row(
            "SELECT id FROM schemas WHERE id = ?1 OR name = ?1 COLLATE NOCASE LIMIT 1",
            [s],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| ToolError::not_found(s))?;
    let (from, a) = scope_records(cx, &conn, args.get("scope"), "/scope")?;
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) {from}"),
        params_from_iter(a.iter()),
        |r| r.get(0),
    )?;
    let tagged_sql = "EXISTS (SELECT 1 FROM taggings t JOIN derivation_runs d ON d.id = t.run_id WHERE t.object_id = r.id AND d.schema_id = '{S}')".replace("{S}", &schema.replace('\'', ""));
    let tagged: i64 = conn.query_row(
        &format!("SELECT count(*) {from} AND {tagged_sql}"),
        params_from_iter(a.iter()),
        |r| r.get(0),
    )?;
    let mut st = conn.prepare(
        "SELECT g.name, count(*) FROM taggings t JOIN tags g ON g.id = t.tag_id JOIN derivation_runs d ON d.id = t.run_id WHERE d.schema_id = ?1 GROUP BY g.name ORDER BY 2 DESC",
    )?;
    let by: Vec<Value> = st
        .query_map([&schema], |r| {
            Ok(json!({"label": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?}))
        })?
        .collect::<Result<_, _>>()?;
    let mut st = conn.prepare(&format!(
        "SELECT {} {from} AND NOT {tagged_sql} LIMIT 5",
        common::REC_COLS
    ))?;
    let ex: Vec<Rec> = st
        .query_map(params_from_iter(a.iter()), common::rec)?
        .collect::<Result<_, _>>()?;
    let mut w = 0;
    #[allow(clippy::cast_precision_loss, reason = "a percentage")]
    let pct = if total > 0 {
        (tagged as f64 * 1000.0 / total as f64).round() / 10.0
    } else {
        0.0
    };
    let v = json!({"schema": schema, "total": total, "tagged": tagged, "percent": pct, "by_label": by,
                   "untagged_examples": ex.iter().map(|r| r.citation(&cx.access, 160, &mut w)).collect::<Vec<_>>()});
    Ok(Out::new(v, format!("{pct} % tagged ({tagged} of {total})")))
}

/// Excerpt helper used by `preview` of proposals.
#[must_use]
pub fn short(s: &str) -> String {
    cut(s, 80)
}
