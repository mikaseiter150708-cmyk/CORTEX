//! Window tools (07 §2.8.6): they steer the running app through the event `ui.command`; each action
//! shows a thin banner with Undo. The window's state comes from the app (`ui.view`).

use super::common::{self, hidden};
use super::undo;
use crate::ctx::{time, Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use rusqlite::params_from_iter;
use serde_json::{json, Value};

fn view_state(cx: &Ctx<'_>) -> ToolResult<Value> {
    let conn = cx.reader()?;
    Ok(cortex_core::db::get_setting(&conn, "ui.view")?.unwrap_or_else(|| json!({})))
}

/// Change the window: store the new state, send the command, log the way back.
fn command(cx: &Ctx<'_>, tool: &str, patch: &Value, banner: &str) -> ToolResult<String> {
    let prev = view_state(cx)?;
    let mut next = prev.clone();
    if let (Value::Object(n), Value::Object(p)) = (&mut next, patch) {
        for (k, v) in p {
            n.insert(k.clone(), v.clone());
        }
    }
    next["banner"] = json!(banner);
    next["updated_at"] = json!(cx.now());
    let action = cx.write(|tx| {
        cortex_core::db::set_setting(tx, "ui.view", &next, cx.now())?;
        undo::log(
            cx,
            tx,
            tool,
            patch,
            &json!({"kind": "ui", "previous": prev}),
            Some(banner),
            None,
            None,
        )
    })?;
    cx.env.emit(
        "ui.command",
        json!({"command": tool, "params": patch, "action": action, "client": cx.client.slug, "banner": banner}),
    );
    Ok(action)
}

/// `show_view`.
pub fn show_view(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let name = args.s("name").unwrap_or("");
    let banner = args.s("banner").map_or_else(
        || format!("{} is showing {name}", cx.client.display_name),
        str::to_string,
    );
    let patch =
        json!({"view": name, "params": args.get("params").cloned().unwrap_or_else(|| json!({}))});
    let action = command(cx, "show_view", &patch, &banner)?;
    Ok(Out::new(
        json!({"shown": name, "undo": action, "banner": banner}),
        format!("Showing {name}. Banner: “{banner}”. Undo: {action}."),
    ))
}

fn axis(a: &str) -> ToolResult<String> {
    Ok(match a {
        "time:month" => "substr(r.local_day, 1, 7)".into(),
        "time:week" => "strftime('%Y-W%W', r.local_day)".into(),
        "time:day" => "r.local_day".into(),
        "project" => "coalesce((SELECT name FROM projects p WHERE p.id = r.project_id), '(no project)')".into(),
        "space" => "coalesce((SELECT name FROM spaces sp WHERE sp.id = r.space_id), 'Unsorted')".into(),
        "source" => "s.kind".into(),
        "speaker" => "r.speaker".into(),
        "kind" => "coalesce(r.kind, 'other')".into(),
        "author" => "r.author".into(),
        "folder" => "coalesce((SELECT f.name FROM folder_membership m JOIN folders f ON f.id = m.folder_id WHERE m.object_type = 'record' AND m.object_id = r.id LIMIT 1), '(no folder)')".into(),
        "hub" => "CASE WHEN r.importance >= 0.66 THEN 'high' WHEN r.importance >= 0.33 THEN 'mid' ELSE 'low' END".into(),
        _ => {
            if let Some(schema) = a.strip_prefix("tag:") {
                format!(
                    "coalesce((SELECT g.name FROM taggings t JOIN tags g ON g.id = t.tag_id JOIN derivation_runs d ON d.id = t.run_id
                       JOIN schemas sc ON sc.id = d.schema_id WHERE t.object_id = r.id AND (sc.name = '{0}' OR sc.id = '{0}') LIMIT 1), '(untagged)')",
                    schema.replace('\'', "")
                )
            } else {
                return Err(ToolError::invalid("/across", format!("unknown axis {a}")));
            }
        }
    })
}

/// `build_table`: counts on two axes (max 60 × 60); works with the window closed.
pub fn build_table(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let (x, y) = (
        axis(args.s("across").unwrap_or(""))?,
        axis(args.s("down").unwrap_or(""))?,
    );
    let (extra, a) = common::filter_sql(cx, args.get("filter"), cx.now(), "/filter")?;
    let mut st = conn.prepare(&format!(
        "SELECT {x}, {y}, count(*) FROM records r JOIN sources s ON s.id = r.source_id WHERE {}{extra} GROUP BY 1, 2",
        cx.access.records("r")
    ))?;
    let rows: Vec<(String, String, i64)> = st
        .query_map(params_from_iter(a.iter()), |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get(2)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut cols: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let mut lines: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
    cols.sort();
    cols.dedup();
    lines.sort();
    lines.dedup();
    cols.truncate(60);
    lines.truncate(60);
    let mut cells = vec![vec![0i64; cols.len()]; lines.len()];
    for (c, l, n) in &rows {
        if let (Some(ci), Some(li)) = (
            cols.iter().position(|x| x == c),
            lines.iter().position(|x| x == l),
        ) {
            cells[li][ci] = *n;
        }
    }
    let mut v = json!({"shown": null, "cells": cells, "rows": lines, "columns": cols, "saved_table": null, "undo": null});
    if cx.client.ui_control {
        let patch = json!({"view": "table_builder", "params": {"across": args.s("across"), "down": args.s("down"), "form": args.s("form").unwrap_or("table")}});
        let action = command(
            cx,
            "build_table",
            &patch,
            &format!("{} built a table", cx.client.display_name),
        )?;
        v["shown"] = json!("table_builder");
        v["undo"] = json!(action);
    }
    if let Some(name) = args.s("save_as") {
        let id = cortex_core::ids::new_id("tbl");
        let def = json!({"across": args.s("across"), "down": args.s("down"), "filter": args.get("filter"), "form": args.s("form")});
        let saved = cx.write(|tx| {
            Ok(tx
                .execute(
                    "INSERT INTO saved_tables(id, name, view_config, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                    rusqlite::params![id, name, def.to_string(), cx.now()],
                )
                .is_ok())
        })?;
        if saved {
            v["saved_table"] = json!(id);
        }
    }
    let mut text = format!(
        "{} × {}\n",
        args.s("down").unwrap_or(""),
        args.s("across").unwrap_or("")
    );
    text.push_str(&format!(
        "| | {} |\n",
        v["columns"]
            .as_array()
            .map(|c| c
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" | "))
            .unwrap_or_default()
    ));
    for (i, l) in v["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let row = &v["cells"][i];
        text.push_str(&format!(
            "| {} | {} |\n",
            l.as_str().unwrap_or(""),
            row.as_array()
                .map(|r| r
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join(" | "))
                .unwrap_or_default()
        ));
    }
    Ok(Out::new(v, text))
}

/// `highlight`.
pub fn highlight(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let mode = args.s("mode").unwrap_or("replace");
    let conn = cx.reader()?;
    let (n, hid, ids) = if mode == "clear" {
        (0, 0, Vec::new())
    } else if let Some(q) = args.s("query") {
        let f = common::search(cx, &conn, q, "", &[], "relevance", 5000, 0)?;
        (
            f.total,
            f.hidden,
            f.hits.iter().map(|h| h.num).collect::<Vec<_>>(),
        )
    } else if let Some(list) = args.list("ids") {
        let mut nums = Vec::new();
        let mut hid = 0;
        for r in &list {
            let Ok(id) = crate::ctx::record_id(&conn, r) else {
                continue;
            };
            let num: Option<i64> = conn
                .query_row(
                    &format!(
                        "SELECT r.num FROM records r WHERE r.id = ?1 AND {}",
                        cx.access.records("r")
                    ),
                    [&id],
                    |x| x.get(0),
                )
                .ok();
            match num {
                Some(n) => nums.push(n),
                None => hid += 1,
            }
        }
        (i64::try_from(nums.len()).unwrap_or(0), hid, nums)
    } else {
        return Err(ToolError::invalid("/", "give query or ids (or mode clear)"));
    };
    drop(conn);
    let banner = format!("{} highlighted {n} entries", cx.client.display_name);
    let action = command(
        cx,
        "highlight",
        &json!({"highlight": {"mode": mode, "nums": ids, "searchlight": args.b("searchlight", true)}}),
        &banner,
    )?;
    Ok(Out::new(
        json!({"highlighted": n, "hidden": hid, "undo": action}),
        format!("{n} entries highlighted ({hid} hidden). Undo: {action}."),
    ))
}

/// `set_period`.
pub fn set_period(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let (a, b, resolved) = crate::ctx::period(args.s("from"), args.s("to"), cx.now(), "")?;
    let n: i64 = {
        let conn = cx.reader()?;
        let col = if args.s("basis") == Some("sealed") {
            "r.sealed_at"
        } else {
            "r.created_at"
        };
        conn.query_row(
            &format!(
                "SELECT count(*) FROM records r WHERE {} AND {col} >= ?1 AND {col} < ?2",
                cx.access.records("r")
            ),
            [a.unwrap_or(i64::MIN), b.unwrap_or(i64::MAX)],
            |r| r.get(0),
        )?
    };
    let banner = format!("{} set the period", cx.client.display_name);
    let action = command(
        cx,
        "set_period",
        &json!({"period": {"from": a, "to": b, "basis": args.s("basis").unwrap_or("claimed")}}),
        &banner,
    )?;
    Ok(Out::new(
        json!({"resolved_period": resolved, "entries_in_period": n, "undo": action}),
        format!("Period set: {n} entries. Undo: {action}."),
    ))
}

/// `open_timeline`.
pub fn open_timeline(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let d = args.s("date").unwrap_or("");
    let (a, _) = crate::ctx::parse_point(d, cx.now())
        .ok_or_else(|| ToolError::invalid("/date", "unknown date"))?;
    let resolved = crate::ctx::day(a);
    let banner = format!(
        "{} opened the timeline at {resolved}",
        cx.client.display_name
    );
    let action = command(
        cx,
        "open_timeline",
        &json!({"view": "timeline", "params": {"date": resolved, "zoom": args.s("zoom").unwrap_or("day"), "project": args.s("project")}}),
        &banner,
    )?;
    Ok(Out::new(
        json!({"shown": "timeline", "resolved_date": resolved, "undo": action}),
        format!("Timeline at {resolved}. Undo: {action}."),
    ))
}

/// `read_window`: titles and excerpts only after the client's approval (07 §2.8.6, test 30).
pub fn read_window(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let s = view_state(cx)?;
    // the caller's profile as its door made it (MCP refreshes it from the table on every call; the
    // person's own profiles get their rights from the caller's class, spec 23 §3 rule 6)
    let approved = cx.client.approval == "approved";
    let window = s
        .s("window")
        .unwrap_or(if s.as_object().is_some_and(|o| !o.is_empty()) {
            "open"
        } else {
            "closed"
        });
    let mut detail = s.get("detail").cloned().unwrap_or(Value::Null);
    if !approved {
        if let Some(o) = detail.as_object_mut() {
            o.retain(|k, _| k == "ref");
        }
    }
    let mut v = json!({
        "window": window, "view": s.get("view"), "params": s.get("params"), "period": s.get("period"),
        "selection": s.get("selection").cloned().unwrap_or_else(|| json!([])), "highlighted": s.get("highlighted").cloned().unwrap_or(json!(0)),
        "panel": s.s("panel").unwrap_or("none"), "detail": detail, "banner": if approved { s.get("banner").cloned() } else { None },
        "updated_at": s.get("updated_at").and_then(Value::as_i64).map(time),
    });
    if args.b("include_visible_ids", false) && approved {
        v["visible_ids"] = s.get("visible_ids").cloned().unwrap_or_else(|| json!([]));
    }
    let text = format!(
        "Window {window}, view {}.",
        v["view"].as_str().unwrap_or("none")
    );
    Ok(Out::new(v, text))
}

/// `hidden` re-export.
#[must_use]
pub fn hidden_count(n: i64) -> Value {
    hidden(n)
}
