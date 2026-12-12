//! The phase-8 superset tools (02 §3.5, §4.7, §5.5): `canvas_create`, `canvas_add`, `canvas_fill`,
//! `collection_query`, `set_field`, `get_block`, `append_block`. Same core as the REST routes; an
//! agent's writes are `author = machine` (cards `created_by = ai`), its field values only
//! suggestions the person accepts, and it sees only what its space rights let it read.

use crate::ctx::{Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use cortex_core::canvas::{self, fill as cfill, By, NewCard};
use cortex_core::collections::{query, types, values};
use cortex_core::ledger::Ledger;
use cortex_core::outline;
use cortex_core::recall::mask::Mask;
use cortex_core::recall::RecallRequest;
use cortex_core::superset::{ObjectRef, Selection};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

fn vault(cx: &Ctx<'_>, conn: &Connection) -> ToolResult<std::path::PathBuf> {
    Ok(cortex_core::notes::vault::configured(conn)?.unwrap_or_else(|| cx.env.home().join("vault")))
}

/// The client's mask: what it may read (spaces, sealed categories, hidden entries).
fn mask(cx: &Ctx<'_>, conn: &Connection) -> ToolResult<Mask> {
    let req = RecallRequest {
        client: cx.client.slug.clone(),
        channel: "mcp".into(),
        tool: "superset".into(),
        ..RecallRequest::default()
    };
    Ok(Mask::load(conn, &req)?)
}

fn space_of(conn: &Connection, r: &ObjectRef) -> ToolResult<Option<String>> {
    let sql = match r.kind.as_str() {
        "record" => "SELECT space_id FROM records WHERE id = ?1",
        "note" => "SELECT space_id FROM notes WHERE id = ?1",
        "entity" => "SELECT space_id FROM entities WHERE id = ?1",
        "lesson" => "SELECT space_id FROM lessons WHERE id = ?1",
        "direction" => "SELECT space_id FROM directions WHERE id = ?1",
        "dead_end" => "SELECT space_id FROM dead_ends WHERE id = ?1",
        _ => "SELECT CASE scope WHEN 'space' THEN scope_id END FROM decisions WHERE id = ?1",
    };
    Ok(conn
        .query_row(sql, [&r.id], |x| x.get::<_, Option<String>>(0))
        .optional()?
        .flatten())
}

fn readable(cx: &Ctx<'_>, conn: &Connection, m: &Mask, r: &ObjectRef) -> ToolResult<bool> {
    let space = space_of(conn, r)?;
    if !cx.access.can_read(space.as_deref()) {
        return Ok(false);
    }
    Ok(match r.kind.as_str() {
        "record" => m.record_visible(conn, &r.id)?,
        "entity" => m.space_ok(space.as_deref()),
        k => m.object_visible(conn, k, &r.id, space.as_deref())?,
    })
}

fn refs_arg(args: &Value) -> ToolResult<Vec<ObjectRef>> {
    let mut out = Vec::new();
    for v in args
        .get("refs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let r = match v {
            Value::String(s) => ObjectRef::from_id(s).ok_or_else(|| {
                ToolError::invalid("/refs", "rec_, note_, ent_, les_, dec_, dir_ or dead_ ids")
            })?,
            o => serde_json::from_value::<ObjectRef>(o.clone())
                .map_err(|_| ToolError::invalid("/refs", "{type, id} or an id"))?,
        };
        ObjectRef::new(&r.kind, &r.id).map_err(|e| ToolError::invalid("/refs", e.to_string()))?;
        out.push(r);
    }
    Ok(out)
}

/// `canvas_create(name)`: a new, empty board (`created_by = ai`).
pub fn canvas_create(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let name = args.s("name").unwrap_or_default().to_string();
    let now = cx.now();
    let i = cx.write(|conn| {
        let v = vault(cx, conn)?;
        Ok(canvas::create(conn, &v, &name, "ai", now)?)
    })?;
    let text = format!("Board \"{}\" made: {} ({}).", i.name, i.id, i.file);
    Ok(Out::new(
        json!({"canvas_id": i.id, "name": i.name, "file": i.file, "text": text}),
        text,
    )
    .links(vec![i.id]))
}

/// `canvas_add(canvas_id, refs[], group?)`: cards for objects the client may read.
pub fn canvas_add(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let id = args.s("canvas_id").unwrap_or_default().to_string();
    let refs = refs_arg(args)?;
    if refs.is_empty() || refs.len() > 200 {
        return Err(ToolError::invalid("/refs", "1 to 200 objects"));
    }
    let group = args.s("group").map(str::to_string);
    let client = cx.client.slug.clone();
    let keys = cx.write(|conn| {
        let m = mask(cx, conn)?;
        for r in &refs {
            if !readable(cx, conn, &m, r)? {
                return Err(ToolError::not_found(&r.id));
            }
        }
        let v = vault(cx, conn)?;
        let l = Ledger::load(conn, cx.env.clock())?;
        let cards: Vec<NewCard> = refs.iter().cloned().map(NewCard::Object).collect();
        Ok(canvas::add_cards(
            conn,
            &l,
            &v,
            &id,
            &cards,
            None,
            group.as_deref(),
            By::Ai(Some(&client)),
        )?)
    })?;
    let text = format!("{} card(s) added to {id}.", keys.len());
    Ok(Out::new(
        json!({"canvas_id": id, "cards": keys, "text": text}),
        text,
    ))
}

/// `canvas_fill(question, selection?)`: a new board with a preview of cards in phase frames. The
/// person keeps or discards it; nothing is drawn before that.
pub fn canvas_fill(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let question = args.s("question").unwrap_or_default().trim().to_string();
    let selection: Option<Selection> = match args.get("selection") {
        Some(v) if !v.is_null() => Some(
            serde_json::from_value(v.clone())
                .map_err(|e| ToolError::invalid("/selection", e.to_string()))?,
        ),
        _ => None,
    };
    let now = cx.now();
    let (board, p) = cx.write(|conn| {
        let v = vault(cx, conn)?;
        let m = mask(cx, conn)?;
        let sel = match selection {
            Some(s) => s,
            None => cfill::selection_for(conn, &question)?,
        };
        // only what this client may read goes onto the board
        let resolved = cortex_core::superset::resolve(conn, &sel)?;
        let mut ok = Vec::new();
        for r in resolved.refs {
            if readable(cx, conn, &m, &r)? {
                ok.push(r);
            }
            if ok.len() >= cfill::MAX_CARDS * 4 {
                break;
            }
        }
        let name: String = question.chars().take(80).collect();
        let board = canvas::create(
            conn,
            &v,
            if name.is_empty() { "Board" } else { &name },
            "ai",
            now,
        )?;
        let p = cfill::preview(
            conn,
            &v,
            &board.id,
            &question,
            Some(Selection::Ids { ids: ok }),
            "ai",
            now,
        )?;
        Ok((board, p))
    })?;
    let text = format!(
        "Board {} holds a preview of {} for the user to keep or discard (fill {}).",
        board.id, p.text, p.fill_id
    );
    Ok(Out::new(
        json!({"canvas_id": board.id, "fill_id": p.fill_id, "cards": p.cards.len(), "groups": p.groups.len(),
               "kept": false, "text": text}),
        text,
    )
    .links(vec![board.id]))
}

/// `collection_query(filter, sort?, limit?)`: entities of the client's readable spaces.
pub fn collection_query(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let q = query::Query {
        q: args.s("filter").unwrap_or_default().to_string(),
        sort: args.list("sort").unwrap_or_default(),
        group: None,
        limit: Some(100_000),
        offset: None,
    };
    let today = jiff::Timestamp::from_millisecond(cx.now())
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
        .unwrap_or_else(|_| jiff::civil::Date::constant(2026, 1, 1));
    let a = query::run(&conn, &q, today).map_err(|e| match e {
        cortex_core::Error::Invalid(m) => ToolError::invalid("/filter", m),
        e => e.into(),
    })?;
    let limit = usize::try_from(args.i("limit", 50)).unwrap_or(50);
    let sensitive: Vec<String> = a
        .columns
        .iter()
        .filter(|f| f.sensitive)
        .map(|f| f.key.clone())
        .collect();
    let mut rows = Vec::new();
    let mut hidden = 0;
    for r in a.rows {
        let space: Option<String> = conn
            .query_row(
                "SELECT space_id FROM entities WHERE id = ?1",
                [&r.id],
                |x| x.get(0),
            )
            .optional()?
            .flatten();
        if !cx.access.can_read(space.as_deref()) {
            hidden += 1;
            continue;
        }
        if rows.len() >= limit {
            continue;
        }
        let mut fields = serde_json::Map::new();
        for (k, c) in &r.cells {
            if sensitive.contains(k) || c.value.is_null() {
                continue; // an e-mail address never goes to an AI (02 §4.3)
            }
            fields.insert(
                k.clone(),
                json!({"value": c.value, "shown": c.display, "source": c.source}),
            );
        }
        rows.push(json!({"id": r.id, "name": r.name, "type": r.kind, "fields": fields}));
    }
    let shown = rows.len();
    let total = a.total - hidden;
    let text = if shown == 0 {
        "No entities match.".to_string()
    } else {
        format!(
            "{total} match{}: {}{}",
            if total == 1 { "es" } else { "" },
            rows.iter()
                .take(8)
                .filter_map(|r| r["name"].as_str())
                .collect::<Vec<_>>()
                .join(" · "),
            if total > 8 { " …" } else { "" }
        )
    };
    Ok(Out::new(
        json!({"total": total, "rows": rows, "hidden": hidden, "text": text}),
        text,
    ))
}

/// `set_field(entity_id, field, value)`: an agent's value is a suggestion (`source = ai`) that waits
/// for the person (02 §4.7).
pub fn set_field(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let id = args.s("entity_id").unwrap_or_default().to_string();
    let field = args.s("field").unwrap_or_default().to_string();
    let value = args.get("value").cloned().unwrap_or(Value::Null);
    let now = cx.now();
    let out = cx.write(|conn| {
        let (space, kind): (Option<String>, String) = conn
            .query_row(
                "SELECT space_id, type FROM entities WHERE id = ?1 AND status = 'active'",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| ToolError::not_found(&id))?;
        if !cx.access.can_read(space.as_deref()) {
            return Err(ToolError::not_found(&id));
        }
        if !cx.access.can_write(space.as_deref()) {
            return Err(ToolError::new(
                "WRITE_FORBIDDEN",
                format!("{} may not write there", cx.client.display_name),
            ));
        }
        let f = types::field(conn, &kind, &field)
            .map_err(|_| ToolError::invalid("/field", format!("{kind} has no field {field}")))?;
        values::suggest(conn, &id, &f.key, &value, 1.0, &[], true, now).map_err(|e| match e {
            cortex_core::Error::Invalid(m) => ToolError::invalid("/value", m),
            e => e.into(),
        })
    })?;
    let text = match &out {
        values::Suggested::Asked { .. } => {
            format!("Suggested {field} for {id}; it waits for the user to accept it.")
        }
        values::Suggested::KeptPersons => {
            format!("The user set {field} of {id} already; it stays.")
        }
        values::Suggested::Same => format!("{field} of {id} has this value already."),
        values::Suggested::Rejected => format!("The user rejected this value for {field} before."),
        _ => format!("Nothing changed for {field}."),
    };
    let mut v = serde_json::to_value(&out).unwrap_or(Value::Null);
    v["accepted"] = json!(false);
    v["text"] = json!(text);
    Ok(Out::new(v, text))
}

fn block_readable(cx: &Ctx<'_>, conn: &Connection, id: &str) -> ToolResult<()> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT n.space_id, b.record_id FROM note_blocks b JOIN notes n ON n.id = b.note_id WHERE b.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (space, record) = row.ok_or_else(|| ToolError::not_found(id))?;
    if !cx.access.can_read(space.as_deref()) {
        return Err(ToolError::not_found(id));
    }
    if let Some(r) = record {
        if !mask(cx, conn)?.record_visible(conn, &r)? {
            return Err(ToolError::not_found(id));
        }
    }
    Ok(())
}

/// `get_block(id, version?)`: a block's words (the current version or an earlier one).
pub fn get_block(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let id = args.s("id").unwrap_or_default().to_string();
    if !outline::is_block_id(&id) {
        return Err(ToolError::invalid("/id", "a block id blk_ + 10 characters"));
    }
    block_readable(cx, &conn, &id)?;
    let version = args.get("version").and_then(Value::as_i64);
    let b = outline::get_block(&conn, &id, version).map_err(|e| match e {
        cortex_core::Error::NotFound(m) => ToolError::not_found(&m),
        e => e.into(),
    })?;
    let text = format!(
        "{} (v{} of {}{}) in \"{}\": {}",
        b.id,
        b.version,
        b.current_version,
        b.edited
            .as_ref()
            .map(|e| format!(", {e}"))
            .unwrap_or_default(),
        b.note_title,
        b.text
    );
    let versions: Vec<Value> = b
        .versions
        .iter()
        .map(|v| json!({"version": v.version, "at": crate::ctx::time(v.at), "author": v.author}))
        .collect();
    Ok(Out::new(
        json!({"id": b.id, "note_id": b.note_id, "note": b.note_title, "text": b.text, "version": b.version,
               "current_version": b.current_version, "edited": b.edited, "versions": versions,
               "referenced_by": b.referenced_by}),
        text,
    ))
}

/// `append_block(note_id, text, parent_id?)`: a new block at the end (`author = machine`).
pub fn append_block(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let note = args.s("note_id").unwrap_or_default().to_string();
    let text = args.s("text").unwrap_or_default().to_string();
    let parent = args.s("parent_id").map(str::to_string);
    let client = cx.client.slug.clone();
    let c = cx.write(|conn| {
        let space: Option<String> = conn
            .query_row("SELECT space_id FROM notes WHERE id = ?1", [&note], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| ToolError::not_found(&note))?;
        if !cx.access.can_read(space.as_deref()) {
            return Err(ToolError::not_found(&note));
        }
        if !cx.access.can_write(space.as_deref()) {
            return Err(ToolError::new(
                "WRITE_FORBIDDEN",
                format!("{} may not write there", cx.client.display_name),
            ));
        }
        if let Some(p) = &parent {
            block_readable(cx, conn, p)?;
        }
        let v = vault(cx, conn)?;
        let l = Ledger::load(conn, cx.env.clock())?;
        let v = v.is_dir().then_some(v);
        Ok(outline::append(
            conn,
            &l,
            v.as_deref(),
            &note,
            &text,
            parent.as_deref(),
            outline::Who::Agent(&client),
        )?)
    })?;
    let text = format!(
        "Block {} appended and sealed (seq {}).",
        c.block_id,
        c.seq.unwrap_or(0)
    );
    Ok(Out::new(
        json!({"id": c.block_id, "record_id": c.record_id, "seq": c.seq, "version": c.version, "text": text}),
        text,
    )
    .links(c.record_id.into_iter().collect()))
}
