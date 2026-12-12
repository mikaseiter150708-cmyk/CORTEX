//! Session Spectrum (14 §3): every event of a session — a message or a tool call, one visible record
//! of the conversation — is one point of a fan; distance from the origin = time since the session's
//! first event, angle = the kind of event. The points are exactly the session's visible records, the
//! same set the canvas snapshot holds (`is_current = 1`, not hidden, conversation not "Not mine"), so
//! the point count is the event count (14 test 12).

use crate::Result;
use rusqlite::{params, Connection};
use serde::Serialize;

/// Kinds of event, the fan's angles in this order (bottom to top).
pub const TYPES: [&str; 7] = ["you", "ai", "read", "edit", "run", "tool", "other"];

/// The tool behind a machine record: its `speaker_name`, or else the word before the first colon of
/// its text when the importer wrote the call as `Edit: src/lib.rs` (as SQL over `records r`).
const TOOL_SQL: &str = "lower(COALESCE(NULLIF(r.speaker_name, ''), \
  CASE WHEN instr(substr(r.text, 1, 24), ':') > 1 \
       THEN substr(r.text, 1, instr(substr(r.text, 1, 24), ':') - 1) ELSE '' END))";

/// The kind of event of a record, as SQL over `records r` (index into [`TYPES`]). Tool output (a
/// machine record that names no tool) counts as `tool`.
#[must_use]
pub fn type_sql() -> String {
    format!(
        "CASE \
  WHEN r.speaker = 'user' THEN 0 \
  WHEN r.speaker = 'assistant' THEN 1 \
  WHEN r.speaker = 'machine' AND {TOOL_SQL} IN \
       ('read','grep','glob','ls','search','webfetch','websearch','notebookread','view') THEN 2 \
  WHEN r.speaker = 'machine' AND {TOOL_SQL} IN \
       ('edit','write','multiedit','notebookedit','apply_patch','str_replace_editor','create') THEN 3 \
  WHEN r.speaker = 'machine' AND {TOOL_SQL} IN \
       ('bash','shell','exec','terminal','run','local_shell','bashoutput') THEN 4 \
  WHEN r.speaker = 'machine' THEN 5 \
  ELSE 6 END"
    )
}

/// The visible events of a conversation, as a WHERE clause over `records r` (`?1` = the conversation).
const VISIBLE: &str = "r.conversation_id = ?1 AND r.is_current = 1 AND r.hidden = 0";

/// Most sessions one request names.
pub const MAX_SESSIONS: usize = 24;
/// Most events one request returns.
pub const MAX_EVENTS: usize = 250_000;
/// Bytes per event in [`events_bin`].
pub const EVENT_BYTES: usize = 12;

/// A session with its counts.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Session {
    /// `conv_…`
    pub id: String,
    /// Title, if any.
    pub title: Option<String>,
    /// The source's kind (`claude_code`, `chatgpt`, …).
    pub source: String,
    /// First event (UTC ms).
    pub start: i64,
    /// Last event − first event, in ms.
    pub duration_ms: i64,
    /// Visible events.
    pub events: i64,
    /// Events per kind, in the order of [`TYPES`].
    pub types: [i64; 7],
}

fn session(conn: &Connection, id: &str) -> Result<Option<Session>> {
    let head: Option<(Option<String>, String, i64)> = {
        let mut st = conn.prepare_cached(
            "SELECT c.title, COALESCE(s.kind, s.id), c.not_mine FROM conversations c \
               JOIN sources s ON s.id = c.source_id WHERE c.id = ?1",
        )?;
        let mut rows = st.query([id])?;
        match rows.next()? {
            Some(r) => Some((r.get(0)?, r.get(1)?, r.get(2)?)),
            None => None,
        }
    };
    let Some((title, source, not_mine)) = head else {
        return Ok(None);
    };
    if not_mine == 1 {
        return Ok(None);
    }
    let mut types = [0i64; 7];
    let mut st = conn.prepare_cached(&format!(
        "SELECT {t}, COUNT(*), MIN(r.created_at), MAX(r.created_at) FROM records r \
          WHERE {VISIBLE} GROUP BY 1",
        t = type_sql()
    ))?;
    let mut lo = i64::MAX;
    let mut hi = i64::MIN;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    for row in rows {
        let (t, n, a, b) = row?;
        if let Some(slot) = usize::try_from(t).ok().and_then(|k| types.get_mut(k)) {
            *slot += n;
        }
        lo = lo.min(a);
        hi = hi.max(b);
    }
    let events: i64 = types.iter().sum();
    if events == 0 {
        return Ok(None);
    }
    Ok(Some(Session {
        id: id.to_string(),
        title,
        source,
        start: lo,
        duration_ms: hi - lo,
        events,
        types,
    }))
}

/// The newest sessions with at least `min_events` events, newest first (at most `limit`).
pub fn sessions(conn: &Connection, limit: usize, min_events: i64) -> Result<Vec<Session>> {
    let limit = limit.clamp(1, MAX_SESSIONS);
    let mut st = conn.prepare(
        "SELECT id FROM conversations WHERE not_mine = 0 ORDER BY ended_at DESC, id LIMIT 4000",
    )?;
    let ids: Vec<String> = st
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        if let Some(s) = session(conn, &id)? {
            if s.events >= min_events {
                out.push(s);
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    Ok(out)
}

/// The named sessions (unknown, empty or "Not mine" ones are left out), in the order given.
pub fn named(conn: &Connection, ids: &[String]) -> Result<Vec<Session>> {
    let mut out = Vec::new();
    for id in ids.iter().take(MAX_SESSIONS) {
        if let Some(s) = session(conn, id)? {
            out.push(s);
        }
    }
    Ok(out)
}

/// The events of `sessions` for the canvas, sorted by record number, [`EVENT_BYTES`] each:
/// `num u32 · session index u16 · kind u8 · 0 u8 · ms since the session's first event u32`
/// (little-endian; the time saturates at about 49 days).
pub fn events_bin(conn: &Connection, sessions: &[Session]) -> Result<Vec<u8>> {
    let mut rows: Vec<(u32, u16, u8, u32)> = Vec::new();
    let mut st = conn.prepare_cached(&format!(
        "SELECT r.num, {t}, r.created_at FROM records r WHERE {VISIBLE}",
        t = type_sql()
    ))?;
    for (k, s) in sessions.iter().enumerate() {
        let k = u16::try_from(k).unwrap_or(u16::MAX);
        let it = st.query_map([s.id.as_str()], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in it {
            let (num, t, at) = row?;
            if rows.len() >= MAX_EVENTS {
                break;
            }
            rows.push((
                u32::try_from(num).unwrap_or(u32::MAX),
                k,
                u8::try_from(t).unwrap_or(6),
                u32::try_from((at - s.start).max(0)).unwrap_or(u32::MAX),
            ));
        }
    }
    rows.sort_unstable_by_key(|r| r.0);
    let mut out = Vec::with_capacity(rows.len() * EVENT_BYTES);
    for (num, k, t, dt) in rows {
        out.extend_from_slice(&num.to_le_bytes());
        out.extend_from_slice(&k.to_le_bytes());
        out.push(t);
        out.push(0);
        out.extend_from_slice(&dt.to_le_bytes());
    }
    Ok(out)
}

/// One line of the event log.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LogLine {
    /// The record's number.
    pub num: i64,
    /// UTC ms.
    pub at: i64,
    /// Kind (index into [`TYPES`]).
    pub kind: u8,
    /// Tool or model name, if the source gave one.
    pub name: Option<String>,
    /// Its first words, on one line (at most 120 characters).
    pub text: String,
}

/// The first `limit` events of a session in the order they happened.
pub fn log(conn: &Connection, id: &str, limit: usize) -> Result<Vec<LogLine>> {
    let mut st = conn.prepare(&format!(
        "SELECT r.num, r.created_at, {t}, r.speaker_name, \
                CASE WHEN r.sealed_category IS NULL THEN substr(r.text, 1, 400) ELSE NULL END \
           FROM records r WHERE {VISIBLE} \
            AND NOT EXISTS (SELECT 1 FROM conversations c WHERE c.id = ?1 AND c.not_mine = 1) \
          ORDER BY r.created_at, r.position, r.num LIMIT ?2",
        t = type_sql()
    ))?;
    let rows = st.query_map(
        params![id, i64::try_from(limit.min(2_000)).unwrap_or(400)],
        |r| {
            let text: Option<String> = r.get(4)?;
            let flat = text.map_or_else(
                || "(sealed words)".to_string(),
                |t| t.split_whitespace().collect::<Vec<_>>().join(" "),
            );
            Ok(LogLine {
                num: r.get(0)?,
                at: r.get(1)?,
                kind: u8::try_from(r.get::<_, i64>(2)?).unwrap_or(6),
                name: r.get(3)?,
                text: flat.chars().take(120).collect(),
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
