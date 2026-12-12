//! The Day view (17 A): one day as a time line with every track on top of each other — chats,
//! mails, commits, documents and notes, calendar entries — aligned on the same clock. A track of an
//! activity source shows only while the source is on (its records stay in the record either way).
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::doc_markdown,
    reason = "SQL rows read into tuples, texts built up from parts, file names compared as written"
)]

use crate::error::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The track of a source family.
#[must_use]
pub fn track(kind: &str, family: &str) -> &'static str {
    match (kind, family) {
        ("git", _) => "commits",
        ("email", _) => "mail",
        ("calendar", _) => "calendar",
        (_, "notes" | "files" | "reading" | "capture") => "documents",
        (_, "messenger") => "messages",
        _ => "chats",
    }
}

/// Tracks in display order.
pub const TRACKS: [&str; 6] = [
    "chats",
    "mail",
    "commits",
    "documents",
    "messages",
    "calendar",
];

/// One day (`YYYY-MM-DD`, the records' `local_day`): every visible record as a point on its track
/// (time, speaker, first line), calendar entries as spans, and per track the count.
pub fn day(conn: &Connection, day: &str) -> Result<Value> {
    let mut st = conn.prepare(
        "SELECT r.id, r.num, r.created_at, r.speaker, r.author, substr(r.text, 1, 160), s.kind, k.family, r.conversation_id
           FROM records r JOIN sources s ON s.id = r.source_id JOIN source_kinds k ON k.kind = s.kind
           LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE r.local_day = ?1 AND r.is_current = 1 AND r.hidden = 0 AND coalesce(c.not_mine, 0) = 0
            AND (s.kind NOT IN (SELECT source_kind FROM activity_sources_policy) OR
                 s.kind IN (SELECT source_kind FROM activity_sources_policy WHERE enabled = 1))
          ORDER BY r.created_at, r.num",
    )?;
    let mut tracks: BTreeMap<&'static str, Vec<Value>> = BTreeMap::new();
    for t in TRACKS {
        tracks.insert(t, Vec::new());
    }
    let rows = st.query_map([day], |r| {
        let kind: String = r.get(6)?;
        let family: String = r.get(7)?;
        let text: String = r.get(5)?;
        Ok((
            track(&kind, &family),
            json!({
                "id": r.get::<_, String>(0)?, "ref": r.get::<_, i64>(1)?, "at": r.get::<_, i64>(2)?,
                "speaker": r.get::<_, String>(3)?, "author": r.get::<_, String>(4)?,
                "line": text.lines().next().unwrap_or(""), "source": kind,
                "conversation": r.get::<_, Option<String>>(8)?,
            }),
        ))
    })?;
    for row in rows {
        let (t, v) = row?;
        tracks.entry(t).or_default().push(v);
    }
    // calendar entries of the day (only with the source on)
    if super::enabled(conn, "calendar")? {
        let (from, to) = bounds(conn, day)?;
        let mut st = conn.prepare(
            "SELECT id, title, starts_at, ends_at, calendar FROM calendar_events
              WHERE starts_at < ?2 AND ends_at > ?1 ORDER BY starts_at",
        )?;
        let cal: Vec<Value> = st
            .query_map(params![from, to], |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "line": r.get::<_, Option<String>>(1)?,
                          "at": r.get::<_, i64>(2)?, "until": r.get::<_, i64>(3)?, "calendar": r.get::<_, Option<String>>(4)?}))
            })?
            .collect::<std::result::Result<_, _>>()?;
        tracks.insert("calendar", cal);
    }
    let counts: BTreeMap<&str, usize> = tracks.iter().map(|(k, v)| (*k, v.len())).collect();
    let all: Vec<i64> = tracks
        .values()
        .flatten()
        .filter_map(|v| v["at"].as_i64())
        .collect();
    Ok(json!({
        "day": day, "tracks": TRACKS.iter().map(|t| json!({"track": t, "items": tracks[t]})).collect::<Vec<_>>(),
        "counts": counts, "first_at": all.iter().min(), "last_at": all.iter().max(),
    }))
}

/// First and last millisecond of a day by the ledger's zone.
fn bounds(conn: &Connection, day: &str) -> Result<(i64, i64)> {
    let tz_name: String = conn
        .query_row("SELECT tz_name FROM blocks ORDER BY day LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap_or_else(|_| "UTC".into());
    let tz = jiff::tz::TimeZone::get(&tz_name).unwrap_or(jiff::tz::TimeZone::UTC);
    let d = jiff::civil::Date::strptime("%Y-%m-%d", day)
        .map_err(|e| crate::Error::Invalid(format!("day {day}: {e}")))?;
    let start = d
        .to_zoned_datetime(tz.clone())
        .map_err(|e| crate::Error::Invalid(e.to_string()))?
        .timestamp()
        .as_millisecond();
    let end = d
        .tomorrow()
        .and_then(|t| t.to_zoned_datetime(tz))
        .map_err(|e| crate::Error::Invalid(e.to_string()))?
        .timestamp()
        .as_millisecond();
    Ok((start, end))
}
