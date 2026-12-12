//! Activity sources I (spec 17 A, phase 6): Git and e-mail beside the AI chats, each switched on
//! on its own and off by default (`activity_sources_policy`). Switching a source on is an entry in
//! the ledger (`capture_resumed`, event `activity_source_on`); pausing it is a dated gap — the entry
//! `capture_paused` (event `activity_source_paused`), as Record Live writes its gaps (04 §12.2) — and an open row in `activity_gaps`, closed when it is
//! switched on again. Each source keeps its own retention (`retention_days`, `NULL` = forever).
//!
//! * [`git`] — own commits of chosen repositories (message, time, files, diff numbers, signature).
//! * [`mail`] — Apple Mail `.emlx` files and mbox exports: sent mail = human, received = quoted, the
//!   body of received mail only with the switch on.
//! * [`imap`] — IMAP, read only (`EXAMINE`, `BODY.PEEK[]`), password in the keychain; the mails go
//!   through the same import as the files.
//! * [`day`] — the Day view: every track of one day.
//!
//! Calendar (EventKit) needs the macOS permission prompt and a signed app; it moves to phase 7
//! (D-087). The Day view shows git and mail without it.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::doc_markdown,
    reason = "SQL rows read into tuples, texts built up from parts, file names compared as written"
)]

pub mod day;
pub mod git;
pub mod imap;
pub mod mail;

use crate::error::{Error, Result};
use crate::ledger::{AppendRequest, Ledger};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// The sources of `activity_sources_policy`.
pub const KINDS: [&str; 7] = [
    "email",
    "calendar",
    "git",
    "doc_versions",
    "shell",
    "browser",
    "media",
];

/// Is a source on?
pub fn enabled(conn: &Connection, kind: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT enabled FROM activity_sources_policy WHERE source_kind = ?1",
            [kind],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        == Some(1))
}

/// Switch a source on or off. On: a ledger entry `activity_source_on` (with the length of the gap
/// it closes, if it was paused). Off: a `gap` entry `activity_source_paused` and an open gap row.
/// Must run in a write transaction.
pub fn set_enabled(conn: &Connection, ledger: &Ledger<'_>, kind: &str, on: bool) -> Result<Value> {
    if !KINDS.contains(&kind) {
        return Err(Error::Invalid(format!("unknown activity source {kind}")));
    }
    if enabled(conn, kind)? == on {
        return Ok(json!({"source": kind, "enabled": on, "changed": false}));
    }
    let now = ledger.clock.now_ms();
    let mut out = json!({"source": kind, "enabled": on, "changed": true});
    if on {
        let open: Option<(i64, i64)> = conn
            .query_row(
                "SELECT id, started_at FROM activity_gaps WHERE source_kind = ?1 AND ended_at IS NULL",
                [kind],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let mut pairs = vec![
            ("event", "activity_source_on".to_string()),
            ("source", kind.to_string()),
        ];
        if let Some((_, started)) = open {
            pairs.push(("gap_seconds", ((now - started).max(0) / 1000).to_string()));
            pairs.push(("gap_started", crate::clock::rfc3339_ms(started)));
        }
        let a = ledger.append(conn, &AppendRequest::system("capture_resumed", &pairs))?;
        if let Some((id, started)) = open {
            conn.execute(
                "UPDATE activity_gaps SET ended_at = ?2, end_seq = ?3 WHERE id = ?1",
                params![id, now, i64::try_from(a.seq).unwrap_or(0)],
            )?;
            out["gap_seconds"] = json!((now - started).max(0) / 1000);
        }
        out["seq"] = json!(a.seq);
    } else {
        let req = AppendRequest::system(
            "capture_paused",
            &[
                ("event", "activity_source_paused".to_string()),
                ("source", kind.to_string()),
            ],
        );
        let a = ledger.append(conn, &req)?;
        conn.execute(
            "INSERT INTO activity_gaps(source_kind, started_at, start_seq) VALUES (?1, ?2, ?3)",
            params![kind, now, i64::try_from(a.seq).unwrap_or(0)],
        )?;
        out["seq"] = json!(a.seq);
    }
    conn.execute(
        "UPDATE activity_sources_policy SET enabled = ?2 WHERE source_kind = ?1",
        params![kind, i64::from(on)],
    )?;
    Ok(out)
}

/// Retention and raw stream of a source.
pub fn set_retention(
    conn: &Connection,
    kind: &str,
    retention_days: Option<i64>,
    keep_raw: bool,
) -> Result<()> {
    if retention_days.is_some_and(|d| d <= 0) {
        return Err(Error::Invalid("retention must be at least one day".into()));
    }
    let n = conn.execute(
        "UPDATE activity_sources_policy SET retention_days = ?2, keep_raw = ?3 WHERE source_kind = ?1",
        params![kind, retention_days, i64::from(keep_raw)],
    )?;
    if n == 0 {
        return Err(Error::Invalid(format!("unknown activity source {kind}")));
    }
    Ok(())
}

/// Records of a source older than its retention: what the retention job hands to Forget (the
/// forget path writes the tombstones; nothing is deleted here).
pub fn past_retention(conn: &Connection, kind: &str, now: i64, limit: i64) -> Result<Vec<String>> {
    let days: Option<i64> = conn
        .query_row(
            "SELECT retention_days FROM activity_sources_policy WHERE source_kind = ?1",
            [kind],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Some(days) = days else {
        return Ok(Vec::new());
    };
    let mut st = conn.prepare(
        "SELECT r.id FROM records r JOIN sources s ON s.id = r.source_id
          WHERE s.kind = ?1 AND r.created_at < ?2 ORDER BY r.created_at LIMIT ?3",
    )?;
    let v = st
        .query_map(params![kind, now - days * 86_400_000, limit], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(v)
}

/// The sources for the Bring-in hub: state, retention, open gap, records, last read.
pub fn list(conn: &Connection) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT p.source_kind, p.enabled, p.keep_raw, p.retention_days,
                (SELECT started_at FROM activity_gaps g WHERE g.source_kind = p.source_kind AND g.ended_at IS NULL),
                (SELECT count(*) FROM records r JOIN sources s ON s.id = r.source_id WHERE s.kind = p.source_kind),
                (SELECT max(last_import_at) FROM sources s WHERE s.kind = p.source_kind)
           FROM activity_sources_policy p ORDER BY p.source_kind",
    )?;
    let built = ["git", "email"];
    let v = st
        .query_map([], |r| {
            let kind: String = r.get(0)?;
            Ok(json!({
                "source": kind, "enabled": r.get::<_, i64>(1)? == 1, "keep_raw": r.get::<_, i64>(2)? == 1,
                "retention_days": r.get::<_, Option<i64>>(3)?, "paused_since": r.get::<_, Option<i64>>(4)?,
                "records": r.get::<_, i64>(5)?, "last_read_at": r.get::<_, Option<i64>>(6)?,
                "available": built.contains(&kind.as_str()),
            }))
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(v)
}
