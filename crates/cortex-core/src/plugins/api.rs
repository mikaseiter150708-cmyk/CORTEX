//! The host side of `@cortex/plugin-api` v1 (02 §10.4): one function per API method, each behind
//! the right it needs. Reads see only the plugin's spaces (empty = `Unsorted`), never sealed or
//! hidden entries; writes are ledger entries of `author = machine` with the actor
//! `plugin:<id>@<version>`. Limits (100 calls per second, 1,000 writes per hour) are counted in
//! [`Limits`]; the service switches a plugin off when it passes them (02 §10.3).
#![allow(
    clippy::format_push_string,
    reason = "SQL is put together from fixed pieces and numbered placeholders"
)]

use super::{denied, net_allowed, Plugin};
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::{AppendRequest, Ledger};
use crate::record::{self, NewRecord};
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::VecDeque;

/// Calls per second a plugin may make (02 §10.3).
pub const CALLS_PER_SECOND: usize = 100;
/// Writes per hour a plugin may make (02 §10.3).
pub const WRITES_PER_HOUR: usize = 1_000;
/// Private storage per plugin (02 §10.4).
pub const STORAGE_BYTES: usize = 10 * 1024 * 1024;

/// The sliding windows of one running plugin.
#[derive(Debug, Default)]
pub struct Limits {
    calls: VecDeque<i64>,
    writes: VecDeque<i64>,
}

impl Limits {
    /// Count one call at `now` (ms); `Err` with the limit's name when it is passed.
    pub fn hit(&mut self, now: i64, write: bool) -> std::result::Result<(), &'static str> {
        while self.calls.front().is_some_and(|t| *t <= now - 1_000) {
            self.calls.pop_front();
        }
        self.calls.push_back(now);
        if self.calls.len() > CALLS_PER_SECOND {
            return Err("rate");
        }
        if write {
            while self.writes.front().is_some_and(|t| *t <= now - 3_600_000) {
                self.writes.pop_front();
            }
            self.writes.push_back(now);
            if self.writes.len() > WRITES_PER_HOUR {
                return Err("writes");
            }
        }
        Ok(())
    }
}

/// The right a method needs (`None`: no right, e.g. `ui.notify`, `storage.*`, `log`).
#[must_use]
pub fn right_of(method: &str) -> Option<&'static str> {
    Some(match method {
        "records.get" | "records.search" | "records.list" => "read:records",
        "records.add" => "write:records",
        "notes.get" | "notes.list" => "read:notes",
        "notes.create" | "notes.update" => "write:notes",
        m if m.starts_with("memory.") => "read:memory",
        m if m.starts_with("graph.") => "read:graph",
        "fields.suggest" => "write:fields",
        "commands.register" | "commands.unregister" => "commands",
        "views.register" => "views",
        "importers.register" => "importer",
        "mcp.register" => "mcp",
        "schedule.every" => "schedule",
        "ai.complete" => "ai",
        "net.fetch" => "network",
        _ => return None,
    })
}

/// Whether a method writes to the record (counts against the hourly limit).
#[must_use]
pub fn writes(method: &str) -> bool {
    matches!(
        method,
        "records.add" | "notes.create" | "notes.update" | "fields.suggest"
    )
}

/// An HTTP request of `net.fetch`, after the domain check.
#[derive(Debug, Clone)]
pub struct NetRequest {
    /// `https://…` on a declared domain.
    pub url: String,
    /// `GET` or `POST`.
    pub method: String,
    /// Headers.
    pub headers: Vec<(String, String)>,
    /// Body for `POST`.
    pub body: Option<String>,
}

/// The answer of `net.fetch`: status, headers, body.
pub type NetResponse = (u16, Vec<(String, String)>, String);

/// The way out for `net.fetch` (the service gives the real client; tests a stand-in).
pub trait Net {
    /// Send the request.
    fn fetch(&self, req: &NetRequest) -> Result<NetResponse>;
}

/// Everything a call needs besides the plugin.
pub struct Cx<'a> {
    /// Inside a write transaction.
    pub conn: &'a Connection,
    /// The ledger of that transaction.
    pub ledger: &'a Ledger<'a>,
    /// ms
    pub now: i64,
    /// `net.fetch`'s way out.
    pub net: &'a dyn Net,
}

fn arg(args: &Value, i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Null)
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn iso(ms: Option<i64>) -> Value {
    ms.and_then(|m| jiff::Timestamp::from_millisecond(m).ok())
        .map_or(Value::Null, |t| json!(t.to_string()))
}

fn ms_of(v: &Value) -> Option<i64> {
    v.as_str()
        .and_then(|t| t.parse::<jiff::Timestamp>().ok())
        .map(jiff::Timestamp::as_millisecond)
}

/// The `space_id`s a plugin may see: the named spaces, and `Unsorted` (NULL) always.
fn space_ids(conn: &Connection, p: &Plugin) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for name in &p.manifest.spaces {
        if let Some(id) = conn
            .query_row(
                "SELECT id FROM spaces WHERE name = ?1 AND sealed = 0",
                [name],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            out.push(id);
        }
    }
    Ok(out)
}

fn space_clause(ids: &[String], col: &str) -> String {
    let list: Vec<String> = ids
        .iter()
        .map(|i| format!("'{}'", i.replace('\'', "")))
        .collect();
    if list.is_empty() {
        format!("{col} IS NULL")
    } else {
        format!("({col} IS NULL OR {col} IN ({}))", list.join(","))
    }
}

const RECORD_COLS: &str = "r.id, r.conversation_id, r.source_id, r.speaker, r.author, coalesce(r.kind,'log'), r.text, \
                           r.created_at, r.claimed_at, r.sealed_at, r.verified, r.space_id, r.project_id, r.num";

fn record_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Value, i64)> {
    let verified: i64 = r.get(10)?;
    let sealed: Option<i64> = r.get(9)?;
    Ok((
        json!({
            "id": r.get::<_, String>(0)?, "conversationId": r.get::<_, Option<String>>(1)?,
            "sourceId": r.get::<_, String>(2)?, "speaker": r.get::<_, String>(3)?,
            "author": r.get::<_, String>(4)?, "kind": r.get::<_, String>(5)?, "text": r.get::<_, String>(6)?,
            "createdAt": iso(r.get(7)?), "claimedAt": iso(r.get(8)?), "sealedAt": iso(sealed),
            "seal": if sealed.is_none() { "open" } else if verified == 1 { "verified" } else { "unverified" },
            "spaceId": r.get::<_, Option<String>>(11)?, "projectId": r.get::<_, Option<String>>(12)?,
        }),
        r.get(13)?,
    ))
}

/// Visible to plugins: current, not hidden, not in a sealed category, in an allowed space.
fn visible(ids: &[String]) -> String {
    format!(
        "r.is_current = 1 AND r.hidden = 0 AND r.sealed_category IS NULL AND {}",
        space_clause(ids, "r.space_id")
    )
}

fn records_list(cx: &Cx<'_>, p: &Plugin, f: &Value, cursor: &Value) -> Result<Value> {
    let ids = space_ids(cx.conn, p)?;
    let mut sql = format!(
        "SELECT {RECORD_COLS} FROM records r WHERE {}",
        visible(&ids)
    );
    let mut binds: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(t) = f.get("from").and_then(ms_of) {
        binds.push(t.into());
        sql.push_str(&format!(
            " AND coalesce(r.claimed_at, r.sealed_at) >= ?{}",
            binds.len()
        ));
    }
    if let Some(t) = f.get("to").and_then(ms_of) {
        binds.push(t.into());
        sql.push_str(&format!(
            " AND coalesce(r.claimed_at, r.sealed_at) < ?{}",
            binds.len()
        ));
    }
    for (key, col) in [
        ("authors", "r.author"),
        ("kinds", "r.kind"),
        ("speakers", "r.speaker"),
    ] {
        if let Some(a) = f.get(key).and_then(Value::as_array) {
            let vals: Vec<String> = a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let marks: Vec<String> = vals
                .iter()
                .map(|v| {
                    binds.push(v.clone().into());
                    format!("?{}", binds.len())
                })
                .collect();
            if !marks.is_empty() {
                sql.push_str(&format!(" AND {col} IN ({})", marks.join(",")));
            }
        }
    }
    if let Some(c) = cursor.as_str().and_then(|c| c.parse::<i64>().ok()) {
        binds.push(c.into());
        sql.push_str(&format!(" AND r.num > ?{}", binds.len()));
    }
    sql.push_str(" ORDER BY r.num LIMIT 201");
    let mut st = cx.conn.prepare(&sql)?;
    let mut rows: Vec<(Value, i64)> = st
        .query_map(rusqlite::params_from_iter(binds), record_json)?
        .collect::<rusqlite::Result<_>>()?;
    let next = (rows.len() > 200).then(|| rows[199].1.to_string());
    rows.truncate(200);
    Ok(json!({"items": rows.into_iter().map(|r| r.0).collect::<Vec<_>>(), "nextCursor": next}))
}

fn note_json(conn: &Connection, id: &str) -> Result<Value> {
    conn.query_row(
        "SELECT id, title, slug, body_md, space_id, project_id, created_at, updated_at, origin, file_path FROM notes WHERE id = ?1",
        [id],
        |r| {
            Ok(json!({"id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "slug": r.get::<_, String>(2)?,
              "bodyMd": r.get::<_, String>(3)?, "spaceId": r.get::<_, Option<String>>(4)?,
              "projectId": r.get::<_, Option<String>>(5)?, "createdAt": iso(r.get(6)?), "updatedAt": iso(r.get(7)?),
              "createdBy": if r.get::<_, String>(8)? == "human" { "user" } else { "ai" },
              "filePath": r.get::<_, Option<String>>(9)?}))
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("note {id}")))
}

/// Seal a note version by the plugin (`add` first, `amend` later).
fn seal_note(
    cx: &Cx<'_>,
    p: &Plugin,
    id: &str,
    title: &str,
    body: &str,
    refers: Option<u64>,
) -> Result<u64> {
    let mut env = Envelope {
        payload_type: "note_version".into(),
        text: cortex_verify::hash::normalize(body),
        title: Some(cortex_verify::hash::normalize(title)),
        ..Envelope::default()
    };
    if let Some(seq) = refers {
        env.target_entry_id = cx
            .conn
            .query_row(
                "SELECT entry_id FROM ledger_entries WHERE seq = ?1",
                [i64::try_from(seq).unwrap_or(0)],
                |r| r.get(0),
            )
            .optional()?;
    }
    let a = cx.ledger.append(
        cx.conn,
        &AppendRequest {
            envelope: env,
            op: if refers.is_some() { "amend" } else { "add" }.into(),
            author: "machine".into(),
            actor: Some(p.manifest.actor()),
            record_id: None,
            object_id: Some(id.to_string()),
            refers_to_seq: refers,
            reaction: None,
            claimed_at_ms: None,
            payload_json: None,
        },
    )?;
    Ok(a.seq)
}

fn note_version(
    cx: &Cx<'_>,
    p: &Plugin,
    id: &str,
    v: i64,
    title: &str,
    body: &str,
    seq: u64,
) -> Result<()> {
    cx.conn.execute(
        "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, via, diff_added, \
           diff_removed, ledger_seq, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'machine', ?6, 'pipeline', ?7, 0, ?8, ?9)",
        params![
            id,
            v,
            title,
            body,
            crate::notes::text::body_hash(body).as_slice(),
            p.manifest.actor(),
            i64::try_from(body.lines().count()).unwrap_or(0),
            i64::try_from(seq).unwrap_or(0),
            cx.now
        ],
    )?;
    Ok(())
}

fn notes_create(cx: &Cx<'_>, p: &Plugin, input: &Value) -> Result<Value> {
    let title = s(input, "title").unwrap_or_default();
    let title = if title.trim().is_empty() {
        "Untitled".to_string()
    } else {
        title.trim().to_string()
    };
    let body = crate::notes::text::norm_body(&s(input, "bodyMd").unwrap_or_default());
    let space = match s(input, "spaceId") {
        Some(sp) if space_ids(cx.conn, p)?.contains(&sp) => Some(sp),
        Some(_) => return Err(denied("space")),
        None => None,
    };
    let id = new_id("note");
    let base = crate::notes::text::slug(&title);
    let mut slug = if base.is_empty() {
        "untitled".to_string()
    } else {
        base
    };
    let mut i = 2;
    while cx
        .conn
        .query_row("SELECT 1 FROM notes WHERE slug = ?1", [&slug], |_| Ok(()))
        .optional()?
        .is_some()
    {
        slug = format!("{}-{i}", crate::notes::text::slug(&title));
        i += 1;
    }
    cx.conn.execute(
        "INSERT INTO notes(id, title, slug, body_md, space_id, origin, created_at, updated_at, created_by, current_version) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'generated', ?6, ?6, ?7, 1)",
        params![id, title, slug, body, space, cx.now, p.manifest.actor()],
    )?;
    let seq = seal_note(cx, p, &id, &title, &body, None)?;
    note_version(cx, p, &id, 1, &title, &body, seq)?;
    note_json(cx.conn, &id)
}

fn notes_update(cx: &Cx<'_>, p: &Plugin, id: &str, body: &str) -> Result<Value> {
    let (title, version, created_by): (String, i64, String) = cx
        .conn
        .query_row(
            "SELECT title, current_version, created_by FROM notes WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("note {id}")))?;
    let owned: bool = cx
        .conn
        .query_row(
            "SELECT 1 FROM human_overrides WHERE object_type = 'note' AND object_id = ?1 AND field = 'owner' AND value = 'human'",
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    let body = crate::notes::text::norm_body(body);
    if owned || created_by != p.manifest.actor() && created_by.starts_with("plugin:") {
        // 02 §10.4 rule 3: kept as a suggestion in the Inbox, the note stays as the person wrote it
        cx.conn.execute(
            "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
             VALUES (?1, 'note_update', 'note', ?2, ?3, ?4)",
            params![
                new_id("inb"),
                id,
                json!({"plugin": p.manifest.id, "actor": p.manifest.actor(), "body_md": body})
                    .to_string(),
                cx.now
            ],
        )?;
        return Err(Error::Invalid(
            "CX-PLUGIN-007 note is user-owned; kept as a suggestion in the Inbox".into(),
        ));
    }
    let refers: Option<i64> = cx
        .conn
        .query_row(
            "SELECT ledger_seq FROM note_versions WHERE note_id = ?1 ORDER BY version DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let seq = seal_note(
        cx,
        p,
        id,
        &title,
        &body,
        refers.and_then(|r| u64::try_from(r).ok()),
    )?;
    note_version(cx, p, id, version + 1, &title, &body, seq)?;
    cx.conn.execute(
        "UPDATE notes SET body_md = ?2, updated_at = ?3, current_version = ?4 WHERE id = ?1",
        params![id, body, cx.now, version + 1],
    )?;
    note_json(cx.conn, id)
}

fn records_add(cx: &Cx<'_>, p: &Plugin, input: &Value) -> Result<Value> {
    let raw = s(input, "text").unwrap_or_default();
    let Some((text, _)) = crate::ingest::normalize_text(&raw, "machine") else {
        return Err(Error::Invalid("CX-PLUGIN-004 empty text".into()));
    };
    let red = crate::redact::redact(&text, &std::collections::HashSet::new());
    let source = record::ensure_source(
        cx.conn,
        "plugin",
        &format!("Plugin {}", p.manifest.name),
        Some(&format!("plugin:{}", p.manifest.id)),
        cx.now,
    )?;
    let mut meta = json!({"plugin": p.manifest.id, "plugin_version": p.manifest.version});
    if let Some(m) = input.get("meta").filter(|m| m.is_object()) {
        meta["plugin_meta"] = m.clone();
    }
    let nr = NewRecord {
        source_id: source,
        source_kind: "plugin".into(),
        dedupe_key: format!("plugin:{}:{}", p.manifest.id, new_id("x")),
        speaker: "machine".into(),
        speaker_name: Some(p.manifest.name.clone()),
        author: "machine".into(),
        actor: Some(p.manifest.actor()),
        kind: s(input, "kind").or_else(|| Some("log".into())),
        text: red.text.clone(),
        text_for_fp: text,
        live: true,
        redacted: !red.findings.is_empty(),
        meta,
        ..NewRecord::default()
    };
    let (id, _) = record::write_record(cx.conn, cx.ledger, &nr)?;
    cx.conn
        .query_row(
            &format!("SELECT {RECORD_COLS} FROM records r WHERE r.id = ?1"),
            [&id],
            record_json,
        )
        .map(|r| r.0)
        .map_err(Error::from)
}

fn rows_json(
    conn: &Connection,
    sql: &str,
    p: &[&dyn rusqlite::ToSql],
    keys: &[&str],
) -> Result<Value> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map(p, |r| {
        let mut o = serde_json::Map::new();
        for (i, k) in keys.iter().enumerate() {
            let v: rusqlite::types::Value = r.get(i)?;
            o.insert(
                (*k).to_string(),
                match v {
                    rusqlite::types::Value::Integer(n) => json!(n),
                    rusqlite::types::Value::Real(f) => json!(f),
                    rusqlite::types::Value::Text(t) => json!(t),
                    rusqlite::types::Value::Null | rusqlite::types::Value::Blob(_) => Value::Null,
                },
            );
        }
        Ok(Value::Object(o))
    })?;
    Ok(Value::Array(rows.collect::<rusqlite::Result<_>>()?))
}

fn storage_size(conn: &Connection, p: &Plugin) -> Result<usize> {
    let n: i64 = conn.query_row(
        "SELECT coalesce(sum(length(key) + length(coalesce(value,''))), 0) FROM plugin_state WHERE plugin_id = ?1",
        [&p.id],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(n).unwrap_or(0))
}

/// One call of the plugin API by a running plugin (the right is checked first).
#[allow(clippy::too_many_lines, reason = "one arm per API method")]
pub fn call(cx: &Cx<'_>, p: &Plugin, method: &str, args: &Value) -> Result<Value> {
    if let Some(right) = right_of(method) {
        p.require(right)?;
    }
    if method == "events.on" {
        // 02 §10.4: an event needs the read right of what it is about
        p.require(match arg(args, 0).as_str().unwrap_or("") {
            "note.updated" => "read:notes",
            "lesson.created" => "read:memory",
            "record.added" | "block.sealed" => "read:records",
            _ => return Err(Error::Invalid("CX-PLUGIN-004 unknown event".into())),
        })?;
    }
    let ids = || space_ids(cx.conn, p);
    match method {
        "records.get" => {
            let id = arg(args, 0).as_str().unwrap_or("");
            Ok(cx.conn.query_row(
                &format!("SELECT {RECORD_COLS} FROM records r WHERE r.id = ?1 AND {}", visible(&ids()?)),
                [id],
                record_json,
            ).optional()?.map_or(Value::Null, |r| r.0))
        }
        "records.list" => records_list(cx, p, arg(args, 0), arg(args, 1)),
        "records.search" => {
            let q = arg(args, 0).as_str().unwrap_or("");
            let limit = arg(args, 2).as_u64().unwrap_or(20).clamp(1, 100);
            let fq = crate::search::fts_query(q);
            if fq.is_empty() {
                return Ok(json!([]));
            }
            let sql = format!(
                "SELECT r.id, snippet(fts_records, 0, '', '', '…', 12), bm25(fts_records) FROM fts_records \
                   JOIN records r ON r.num = fts_records.rowid WHERE fts_records MATCH ?1 AND {} ORDER BY 3 LIMIT {limit}",
                visible(&ids()?)
            );
            let mut st = cx.conn.prepare(&sql)?;
            let hits = st.query_map([fq], |r| {
                Ok(json!({"ref": {"type": "record", "id": r.get::<_, String>(0)?},
                          "score": -r.get::<_, f64>(2)?, "snippet": r.get::<_, String>(1)?}))
            })?;
            Ok(Value::Array(hits.collect::<rusqlite::Result<_>>()?))
        }
        "records.add" => records_add(cx, p, arg(args, 0)),
        "notes.get" => {
            let k = arg(args, 0).as_str().unwrap_or("");
            let id: Option<String> = cx.conn.query_row(
                &format!("SELECT id FROM notes WHERE (id = ?1 OR title = ?1) AND {} ORDER BY updated_at DESC LIMIT 1",
                         space_clause(&ids()?, "space_id")),
                [k], |r| r.get(0)).optional()?;
            id.map_or(Ok(Value::Null), |id| note_json(cx.conn, &id))
        }
        "notes.list" => {
            let f = arg(args, 0);
            let mut sql = format!("SELECT id FROM notes WHERE {}", space_clause(&ids()?, "space_id"));
            if let Some(sp) = s(f, "spaceId") {
                sql.push_str(&format!(" AND space_id = '{}'", sp.replace('\'', "")));
            }
            let after = arg(args, 1).as_str().and_then(|c| c.parse::<i64>().ok()).unwrap_or(0);
            sql.push_str(&format!(" AND num > {after} ORDER BY num LIMIT 101"));
            let mut st = cx.conn.prepare(&sql)?;
            let idl: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            let mut items = Vec::new();
            for id in idl.iter().take(100) {
                items.push(note_json(cx.conn, id)?);
            }
            let next = if idl.len() > 100 {
                cx.conn.query_row("SELECT num FROM notes WHERE id = ?1", [&idl[99]], |r| r.get::<_, i64>(0)).ok().map(|n| n.to_string())
            } else {
                None
            };
            Ok(json!({"items": items, "nextCursor": next}))
        }
        "notes.create" => notes_create(cx, p, arg(args, 0)),
        "notes.update" => notes_update(cx, p, arg(args, 0).as_str().unwrap_or(""), arg(args, 1).as_str().unwrap_or("")),
        "memory.lessons" => rows_json(cx.conn,
            "SELECT id, title, rule, coalesce(applies_when,''), coalesce(never_when,''), severity, status FROM lessons WHERE status = 'active' ORDER BY updated_at DESC LIMIT 200",
            &[], &["id", "title", "rule", "appliesWhen", "neverWhen", "severity", "status"]),
        "memory.decisions" => rows_json(cx.conn,
            "SELECT id, title, decision, coalesce(reasoning,''), decided_at FROM decisions ORDER BY decided_at DESC LIMIT 200",
            &[], &["id", "title", "decision", "reasoning", "decidedAt"]),
        "memory.directions" => rows_json(cx.conn,
            &format!("SELECT id, statement, kind, status, created_at FROM directions WHERE {} ORDER BY created_at DESC LIMIT 200", space_clause(&ids()?, "space_id")),
            &[], &["id", "statement", "kind", "status", "createdAt"]),
        "memory.deadEnds" => rows_json(cx.conn,
            &format!("SELECT id, statement, coalesce(reason,''), created_at FROM dead_ends WHERE {} ORDER BY created_at DESC LIMIT 200", space_clause(&ids()?, "space_id")),
            &[], &["id", "statement", "reason", "createdAt"]),
        "graph.entity" => {
            let v = rows_json(cx.conn,
                &format!("SELECT id, type, name, coalesce(aliases,'[]'), summary FROM entities WHERE id = ?1 AND status = 'active' AND {}", space_clause(&ids()?, "space_id")),
                &[&arg(args, 0).as_str().unwrap_or("")], &["id", "type", "name", "aliases", "summary"])?;
            Ok(v.get(0).cloned().unwrap_or(Value::Null))
        }
        "graph.facts" => rows_json(cx.conn,
            "SELECT id, subject_entity_id, predicate, object_text, object_entity_id, valid_from, valid_to, confidence, status FROM facts WHERE subject_entity_id = ?1 ORDER BY created_at DESC LIMIT 200",
            &[&arg(args, 0).as_str().unwrap_or("")],
            &["id", "subjectId", "predicate", "objectText", "objectId", "validFrom", "validTo", "confidence", "status"]),
        "fields.suggest" => {
            cx.conn.execute(
                "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) VALUES (?1, 'field_suggestion', 'entity', ?2, ?3, ?4)",
                params![new_id("inb"), arg(args, 0).as_str().unwrap_or(""),
                        json!({"field": arg(args, 1), "value": arg(args, 2), "sources": arg(args, 3), "plugin": p.manifest.actor()}).to_string(), cx.now],
            )?;
            Ok(Value::Null)
        }
        "schedule.every" => {
            if arg(args, 0).as_u64().unwrap_or(0) < 15 {
                return Err(Error::Invalid("CX-PLUGIN-004 schedule: at least every 15 minutes".into()));
            }
            Ok(Value::Null)
        }
        "commands.register" | "commands.unregister" | "views.register" | "importers.register"
        | "mcp.register" | "events.on" | "ui.notify" | "log" => Ok(Value::Null),
        "ai.complete" => Err(Error::Invalid(
            "CX-PLUGIN-008 ai: plugins cannot reach an AI provider in this version".into(),
        )),
        "net.fetch" => {
            let url = arg(args, 0).as_str().unwrap_or("");
            if !net_allowed(&p.granted_network(), url) {
                // the refusal is noted by `dispatch`, outside this call's transaction
                return Err(Error::Invalid(format!("CX-PLUGIN-005 network: {url} is not a declared domain")));
            }
            let init = arg(args, 1);
            let method = s(init, "method").unwrap_or_else(|| "GET".into());
            if method != "GET" && method != "POST" {
                return Err(Error::Invalid("CX-PLUGIN-004 net.fetch: GET or POST".into()));
            }
            let headers = init.get("headers").and_then(Value::as_object).map(|h| {
                h.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()
            }).unwrap_or_default();
            let req = NetRequest { url: url.to_string(), method, headers, body: s(init, "body") };
            let out = cx.net.fetch(&req);
            cx.conn.execute(
                "INSERT INTO egress_log(route, destination_host, client_id, bytes, outcome, created_at) VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
                params![format!("plugin:{}", p.manifest.id), url.split('/').nth(2).unwrap_or(""),
                        i64::try_from(req.body.as_ref().map_or(0, String::len)).unwrap_or(0),
                        if out.is_ok() { "sent" } else { "failed" }, cx.now],
            )?;
            let (status, headers, body) = out?;
            let headers: serde_json::Map<String, Value> =
                headers.into_iter().map(|(k, v)| (k, json!(v))).collect();
            Ok(json!({"status": status, "headers": headers, "body": body}))
        }
        "storage.get" => Ok(cx.conn.query_row(
            "SELECT value FROM plugin_state WHERE plugin_id = ?1 AND key = ?2",
            params![p.id, arg(args, 0).as_str().unwrap_or("")],
            |r| r.get::<_, Option<String>>(0),
        ).optional()?.flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(Value::Null)),
        "storage.set" => {
            let key = arg(args, 0).as_str().unwrap_or("").to_string();
            let value = arg(args, 1).to_string();
            if key.is_empty() || key.len() > 256 {
                return Err(Error::Invalid("CX-PLUGIN-004 storage: key of 1–256 characters".into()));
            }
            let old: usize = cx.conn.query_row(
                "SELECT coalesce(length(key) + length(coalesce(value,'')), 0) FROM plugin_state WHERE plugin_id = ?1 AND key = ?2",
                params![p.id, key], |r| r.get::<_, i64>(0)).optional()?.map_or(0, |n| usize::try_from(n).unwrap_or(0));
            if storage_size(cx.conn, p)? - old + key.len() + value.len() > STORAGE_BYTES {
                return Err(Error::Invalid("CX-PLUGIN-006 storage is full (10 MB)".into()));
            }
            cx.conn.execute(
                "INSERT INTO plugin_state(plugin_id, key, value) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(plugin_id, key) DO UPDATE SET value = excluded.value",
                params![p.id, key, value],
            )?;
            Ok(Value::Null)
        }
        "storage.delete" => {
            cx.conn.execute("DELETE FROM plugin_state WHERE plugin_id = ?1 AND key = ?2",
                            params![p.id, arg(args, 0).as_str().unwrap_or("")])?;
            Ok(Value::Null)
        }
        "storage.keys" => {
            let mut st = cx.conn.prepare("SELECT key FROM plugin_state WHERE plugin_id = ?1 ORDER BY key")?;
            let keys = st.query_map([&p.id], |r| r.get::<_, String>(0))?;
            Ok(json!(keys.collect::<rusqlite::Result<Vec<_>>>()?))
        }
        "ui.confirm" => Ok(json!(false)),
        other => Err(Error::Invalid(format!("CX-PLUGIN-004 unknown method {other}"))),
    }
}

/// One call of a running plugin in its own write transaction with the ledger (what the service
/// does for every call). A refused `net.fetch` is noted in `egress_log` as `blocked`.
pub fn dispatch(
    db: &crate::db::Db,
    clock: &dyn crate::clock::Clock,
    net: &dyn Net,
    p: &Plugin,
    method: &str,
    args: &Value,
) -> Result<Value> {
    let out = {
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ledger = Ledger::load(&tx, clock)?;
        let v = call(
            &Cx {
                conn: &tx,
                ledger: &ledger,
                now: clock.now_ms(),
                net,
            },
            p,
            method,
            args,
        );
        drop(ledger);
        match v {
            Ok(v) => {
                tx.commit()?;
                Ok(v)
            }
            Err(e) => Err(e),
        }
    };
    if let Err(Error::Invalid(m)) = &out {
        if m.starts_with("CX-PLUGIN-005") {
            let url = arg(args, 0).as_str().unwrap_or("");
            db.writer().execute(
                "INSERT INTO egress_log(route, destination_host, client_id, outcome, created_at) VALUES (?1, ?2, NULL, 'blocked', ?3)",
                params![format!("plugin:{}", p.manifest.id), url.split('/').nth(2).unwrap_or(""), clock.now_ms()],
            )?;
        }
    }
    out
}
