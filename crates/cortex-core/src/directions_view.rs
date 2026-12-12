//! Lab → Directions (08 §5.11, 05 §13): read models of directions, dead ends and outcomes over
//! what the step `directions` stores, and the things a person does there — add a direction in
//! their own words, record what became of one, and remove a row that is no idea of theirs. An
//! outcome is a new sealed ledger entry (`op = outcome`, written by `directions::store`); the idea
//! itself is never rewritten. What a person decided is marked in `human_overrides`
//! (`object_type = 'direction'` / `'dead_end'`, `field = 'status'` / `'statement'` / `'deleted'`) and by
//! `created_by = 'user'`, so that a later run leaves it alone.

use crate::directions::predict::{self, NewPrediction};
use crate::directions::store::{self, OutcomeDraft, Recorded, STATEMENT_CHARS};
use crate::directions::{Evidence, LEXICON_CONFIDENCE};
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ingest::{self, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::sync::LazyLock;

/// `directions.status`.
pub const STATUSES: &[&str] = &["open", "tested", "held", "failed", "dropped"];
/// The status segment: the statuses and `due` (spec 24 §6: a committed hypothesis whose check date
/// is at most 14 days away or past, still without the person's result).
pub const STATUS_FILTERS: &[&str] = &["open", "tested", "held", "failed", "dropped", "due"];
/// `directions.kind`.
pub const KINDS: &[&str] = &["hypothesis", "idea", "question", "plan"];
/// The results a person chooses in "Record outcome" (08 §5.11) with the word of 05 §13.2 each one
/// is recorded as.
pub const PERSON_RESULTS: &[(&str, &str)] = &[
    ("held", "confirmed"),
    ("failed", "disproved"),
    ("tested", "implemented"),
    ("dropped", "dropped"),
];
/// Characters of a record shown as evidence when the provenance row carries no quote offsets.
const EXCERPT_CHARS: usize = 280;
/// Most evidence records one outcome names.
const MAX_EVIDENCE: usize = 20;
/// Rows of each column the page gets when it does not say.
pub const DEFAULT_LIMIT: i64 = 200;
/// Most rows of each column in one answer.
pub const MAX_LIMIT: i64 = 500;

/// The filter row of the page: status segment, kind, project, space and a search text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// One of [`STATUSES`], or every status. Applies to directions only.
    pub status: Option<String>,
    /// One of [`KINDS`], or every kind. Applies to directions only.
    pub kind: Option<String>,
    /// `prj_…`, or every project.
    pub project: Option<String>,
    /// `spc_…`, or every space.
    pub space: Option<String>,
    /// Words that must appear in the statement (or the reason of a dead end).
    pub q: Option<String>,
    /// Rows of each column, 1 to [`MAX_LIMIT`]; [`DEFAULT_LIMIT`] when not given.
    pub limit: Option<i64>,
    /// Today in the ledger time zone (`YYYY-MM-DD`) for the filter `Due`; read from the system
    /// clock when not given.
    pub today: Option<String>,
}

impl Filter {
    /// Check the values; an empty string or `all` means no filter.
    pub fn new(
        status: Option<String>,
        kind: Option<String>,
        project: Option<String>,
        space: Option<String>,
        q: Option<String>,
        limit: Option<i64>,
    ) -> Result<Self> {
        let clean = |v: Option<String>| v.filter(|s| !s.is_empty() && s != "all");
        let listed = |v: Option<String>, allowed: &[&str], what: &str| match clean(v) {
            Some(s) if !allowed.contains(&s.as_str()) => {
                Err(Error::Invalid(format!("unknown {what} {s}")))
            }
            other => Ok(other),
        };
        Ok(Self {
            status: listed(status, STATUS_FILTERS, "status")?,
            kind: listed(kind, KINDS, "kind")?,
            project: clean(project),
            space: clean(space),
            q: clean(q.map(|s| s.trim().to_string())),
            limit: limit.map(|l| l.clamp(1, MAX_LIMIT)),
            today: None,
        })
    }

    /// The same filter with today's date of the ledger (`YYYY-MM-DD`).
    #[must_use]
    pub fn on(mut self, today: impl Into<String>) -> Self {
        self.today = Some(today.into());
        self
    }
}

/// Today in the ledger time zone, from the system clock.
fn today_now(conn: &Connection) -> Result<String> {
    let clock = crate::clock::SystemClock;
    let ledger = Ledger::load(conn, &clock)?;
    Ok(ledger.day(crate::clock::Clock::now_ms(&clock)))
}

/// `LIKE` pattern for a search text: every word must appear, in any order.
fn like_words(q: &str) -> Vec<String> {
    q.split_whitespace()
        .take(8)
        .map(|w| {
            let esc = w
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{esc}%")
        })
        .collect()
}

/// The columns of a direction row; the last seven are the check date of spec 24 (`resolved`: the
/// bucket of the count — `held`, `failed`, `void` or `open`).
static DIRECTION_COLS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "d.id, d.statement, d.kind, d.status, d.author, d.space_id, s.name, s.color, d.project_id, p.name,
        d.first_seq, e.sealed_at, coalesce(r.verified, e.claimed_at IS NULL), d.last_seen, d.created_by,
        (SELECT count(DISTINCT v.record_id) FROM provenance v WHERE v.object_type = 'direction' AND v.object_id = d.id),
        EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = 'direction' AND h.object_id = d.id),
        d.first_record_id, d.created_at, d.outcome_seq, d.confidence,
        d.commit_seq, d.resolve_by, d.criterion, d.probability,
        (SELECT c.sealed_at FROM ledger_entries c WHERE c.seq = d.commit_seq),
        EXISTS (SELECT 1 FROM records c1 JOIN records c2 ON c2.version_of = c1.id WHERE c1.ledger_seq = d.commit_seq),
        CASE WHEN d.commit_seq IS NULL THEN NULL WHEN {open} THEN 'open'
             WHEN d.status = 'dropped' THEN 'void' ELSE d.status END
   FROM directions d LEFT JOIN spaces s ON s.id = d.space_id LEFT JOIN projects p ON p.id = d.project_id
        LEFT JOIN ledger_entries e ON e.seq = d.first_seq LEFT JOIN records r ON r.id = d.first_record_id",
        open = predict::OPEN
    )
});

fn group(id: Option<String>, name: Option<String>, color: Option<&str>) -> Value {
    match (id, name) {
        (Some(id), Some(name)) => json!({"id": id, "name": name, "color": color}),
        _ => Value::Null,
    }
}

/// Found by the word lists alone and not looked at by a model or the person (05 §2.2).
fn unconfirmed(confidence: Option<f64>, by_person: bool) -> bool {
    !by_person && confidence.is_some_and(|c| c <= f64::from(LEXICON_CONFIDENCE) + 1e-6)
}

fn direction_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let created_at: i64 = r.get(18)?;
    let by_person = r.get::<_, String>(14)? == "user" || r.get::<_, i64>(16)? == 1;
    let confidence: Option<f64> = r.get(20)?;
    // the check date (spec 24): every value parsed from the sealed commitment record
    let prediction = match r.get::<_, Option<i64>>(21)? {
        Some(seq) => json!({
            "commit_seq": seq,
            "check_by": r.get::<_, Option<String>>(22)?,
            "criterion": r.get::<_, Option<String>>(23)?,
            "probability": r.get::<_, Option<f64>>(24)?,
            "committed_at": r.get::<_, Option<i64>>(25)?,
            // the entry was amended later; the first sealed version still counts (§2)
            "amended": r.get::<_, i64>(26)? == 1,
            "result": r.get::<_, Option<String>>(27)?,
        }),
        None => Value::Null,
    };
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "statement": r.get::<_, String>(1)?,
        "kind": r.get::<_, String>(2)?,
        "status": r.get::<_, String>(3)?,
        "author": r.get::<_, Option<String>>(4)?,
        "space": group(r.get(5)?, r.get(6)?, r.get::<_, Option<String>>(7)?.as_deref()),
        "project": group(r.get(8)?, r.get(9)?, None),
        "first_seq": r.get::<_, i64>(10)?,
        // when the first entry was sealed; `first_claimed_at` (from the lifeline) is the date the
        // source claims, which is earlier for an import of older conversations (05 §13.4)
        "sealed_at": r.get::<_, Option<i64>>(11)?.unwrap_or(created_at),
        "verified": r.get::<_, Option<i64>>(12)?.unwrap_or(0) == 1,
        "last_seen": r.get::<_, Option<i64>>(13)?,
        "by_person": by_person,
        "sources": r.get::<_, i64>(15)?,
        "first_record_id": r.get::<_, Option<String>>(17)?,
        "outcome_seq": r.get::<_, Option<i64>>(19)?,
        "confidence": confidence,
        "unconfirmed": unconfirmed(confidence, by_person),
        "prediction": prediction,
    }))
}

/// Add the lifeline of `directions::store` to a row: `first_claimed_at`, the points in the order
/// of time (`raised`, `mentioned`, `dead_end`, or the status an outcome led to) and `attempts`,
/// the number of points that are an outcome or a dead end.
fn with_lifeline(conn: &Connection, mut row: Value) -> Result<Value> {
    let id = row["id"].as_str().unwrap_or_default().to_string();
    let line = store::lifeline(conn, &id)?;
    let events = line
        .as_ref()
        .map(|l| l.events.as_slice())
        .unwrap_or_default();
    let attempts = events
        .iter()
        .filter(|e| !matches!(e.what.as_str(), "raised" | "mentioned"))
        .count();
    row["first_claimed_at"] = json!(line.as_ref().and_then(|l| l.first_claimed_at));
    row["attempts"] = json!(attempts);
    row["lifeline"] = serde_json::to_value(events)?;
    Ok(row)
}

const DEAD_END_COLS: &str = "d.id, d.statement, d.reason, d.kind, d.direction_id, x.statement, d.space_id, s.name, s.color,
        d.project_id, p.name, d.first_seq, e.sealed_at, e.claimed_at, e.claimed_at IS NULL, d.created_by, d.created_at,
        (SELECT count(DISTINCT v.record_id) FROM provenance v WHERE v.object_type = 'dead_end' AND v.object_id = d.id),
        x.status, d.confidence,
        EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = 'dead_end' AND h.object_id = d.id)
   FROM dead_ends d LEFT JOIN spaces s ON s.id = d.space_id LEFT JOIN projects p ON p.id = d.project_id
        LEFT JOIN directions x ON x.id = d.direction_id LEFT JOIN ledger_entries e ON e.seq = d.first_seq";

fn dead_end_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let created_at: i64 = r.get(16)?;
    let by_person = r.get::<_, String>(15)? == "user" || r.get::<_, i64>(20)? == 1;
    let confidence: Option<f64> = r.get(19)?;
    let direction = match (
        r.get::<_, Option<String>>(4)?,
        r.get::<_, Option<String>>(5)?,
    ) {
        (Some(id), Some(statement)) => {
            json!({"id": id, "statement": statement, "status": r.get::<_, Option<String>>(18)?})
        }
        _ => Value::Null,
    };
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "statement": r.get::<_, String>(1)?,
        "reason": r.get::<_, String>(2)?,
        "kind": r.get::<_, Option<String>>(3)?,
        "direction": direction,
        "space": group(r.get(6)?, r.get(7)?, r.get::<_, Option<String>>(8)?.as_deref()),
        "project": group(r.get(9)?, r.get(10)?, None),
        "first_seq": r.get::<_, i64>(11)?,
        "sealed_at": r.get::<_, Option<i64>>(12)?.unwrap_or(created_at),
        "claimed_at": r.get::<_, Option<i64>>(13)?,
        "verified": r.get::<_, Option<i64>>(14)?.unwrap_or(0) == 1,
        "by_person": by_person,
        "sources": r.get::<_, i64>(17)?,
        "confidence": confidence,
        "unconfirmed": unconfirmed(confidence, by_person),
    }))
}

/// `WHERE` of the shared filters (project, space, search) with its parameters. `reason` names the
/// second text column that is searched, if the table has one.
fn shared_where(f: &Filter, reason: Option<&str>) -> (String, Vec<Sql>) {
    let mut sql = String::from("1 = 1");
    let mut args: Vec<Sql> = Vec::new();
    if let Some(p) = &f.project {
        args.push(Sql::Text(p.clone()));
        let _ = write!(sql, " AND d.project_id = ?{}", args.len());
    }
    if let Some(s) = &f.space {
        args.push(Sql::Text(s.clone()));
        let _ = write!(sql, " AND d.space_id = ?{}", args.len());
    }
    for w in f.q.as_deref().map(like_words).unwrap_or_default() {
        args.push(Sql::Text(w));
        let n = args.len();
        match reason {
            Some(col) => {
                let _ = write!(
                    sql,
                    " AND (d.statement LIKE ?{n} ESCAPE '\\' OR {col} LIKE ?{n} ESCAPE '\\')"
                );
            }
            None => {
                let _ = write!(sql, " AND d.statement LIKE ?{n} ESCAPE '\\'");
            }
        }
    }
    (sql, args)
}

/// The page: directions (newest idea first) and dead ends that pass the filter, at most `limit`
/// of each, the count per status for the segment (every filter but the status itself applied),
/// and the projects that appear, for the project menu.
#[allow(
    clippy::too_many_lines,
    reason = "both columns, the counts of the segment and the count of spec 24"
)]
pub fn list(conn: &Connection, f: &Filter) -> Result<Value> {
    let limit = f.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let today = match &f.today {
        Some(t) => t.clone(),
        None => today_now(conn)?,
    };
    let due_until = predict::due_until(&today);
    // the count of spec 24 §6: every committed hypothesis in the place and search of the filter
    let predictions = {
        let (pwh, pargs) = shared_where(f, None);
        predict::counts(conn, &pwh, &pargs)?
    };
    let (mut wh, mut args) = shared_where(f, None);
    if let Some(k) = &f.kind {
        args.push(Sql::Text(k.clone()));
        let _ = write!(wh, " AND d.kind = ?{}", args.len());
    }
    let mut counts = serde_json::Map::new();
    let mut all = 0i64;
    for s in STATUSES {
        counts.insert((*s).to_string(), json!(0));
    }
    {
        let mut st = conn.prepare(&format!(
            "SELECT d.status, count(*) FROM directions d WHERE {wh} GROUP BY d.status"
        ))?;
        let mut rows = st.query(params_from_iter(args.iter()))?;
        while let Some(r) = rows.next()? {
            let n: i64 = r.get(1)?;
            all += n;
            counts.insert(r.get(0)?, json!(n));
        }
    }
    counts.insert("all".into(), json!(all));
    let due_where = format!(
        "d.commit_seq IS NOT NULL AND {} AND d.resolve_by <= ?{}",
        predict::OPEN,
        args.len() + 1
    );
    let due: i64 = {
        let mut a = args.clone();
        a.push(Sql::Text(due_until.clone()));
        conn.query_row(
            &format!("SELECT count(*) FROM directions d WHERE {wh} AND {due_where}"),
            params_from_iter(a.iter()),
            |r| r.get(0),
        )?
    };
    counts.insert("due".into(), json!(due));
    let mut order = "d.first_seq DESC, d.id DESC";
    match f.status.as_deref() {
        Some("due") => {
            args.push(Sql::Text(due_until.clone()));
            let _ = write!(wh, " AND {due_where}");
            order = "d.resolve_by, d.first_seq, d.id";
        }
        Some(s) => {
            args.push(Sql::Text(s.to_string()));
            let _ = write!(wh, " AND d.status = ?{}", args.len());
        }
        None => {}
    }
    let rows: Vec<Value> = conn
        .prepare(&format!(
            "SELECT {} WHERE {wh} ORDER BY {order} LIMIT {limit}",
            *DIRECTION_COLS
        ))?
        .query_map(params_from_iter(args.iter()), direction_row)?
        .collect::<rusqlite::Result<_>>()?;
    let mut directions = Vec::with_capacity(rows.len());
    for row in rows {
        directions.push(with_lifeline(conn, row)?);
    }
    let (dead_where, dead_args) = shared_where(f, Some("d.reason"));
    let dead_total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM dead_ends d WHERE {dead_where}"),
        params_from_iter(dead_args.iter()),
        |r| r.get(0),
    )?;
    let dead_ends: Vec<Value> = conn
        .prepare(&format!(
            "SELECT {DEAD_END_COLS} WHERE {dead_where} ORDER BY d.first_seq DESC, d.id DESC LIMIT {limit}"
        ))?
        .query_map(params_from_iter(dead_args.iter()), dead_end_row)?
        .collect::<rusqlite::Result<_>>()?;
    counts.insert("dead_ends".into(), json!(dead_total));
    let projects: Vec<Value> = conn
        .prepare(
            "SELECT p.id, p.name FROM projects p WHERE p.id IN (SELECT project_id FROM directions)
                OR p.id IN (SELECT project_id FROM dead_ends) ORDER BY p.name COLLATE NOCASE, p.id",
        )?
        .query_map([], |r| {
            Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?}))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(json!({
        "counts": counts,
        "directions": directions,
        "dead_ends": dead_ends,
        "projects": projects,
        "limit": limit,
        "today": today,
        "due_until": due_until,
        "predictions": predictions,
    }))
}

/// The slice `[start, end)` of `text` counted in characters (provenance offsets, 03 §12).
fn char_slice(text: &str, start: i64, end: i64) -> Option<String> {
    let start = usize::try_from(start).ok()?;
    let end = usize::try_from(end).ok()?;
    if end <= start {
        return None;
    }
    let out: String = text.chars().skip(start).take(end - start).collect();
    (out.chars().count() == end - start).then_some(out)
}

/// The original words behind an object: one row per provenance entry, oldest record first. A
/// record that is hidden or was replaced by a newer version gives its id but not its words.
fn evidence(conn: &Connection, object_type: &str, object_id: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT r.id, r.num, r.text, r.speaker, r.author, r.created_at, r.claimed_at, r.verified, r.ledger_seq,
                r.hidden = 1 OR r.is_current = 0, c.title, v.quote_start, v.quote_end
           FROM provenance v JOIN records r ON r.id = v.record_id LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE v.object_type = ?1 AND v.object_id = ?2 ORDER BY r.created_at, r.num, v.quote_start",
    )?;
    let rows = st.query_map(params![object_type, object_id], |r| {
        let text: String = r.get(2)?;
        let withheld = r.get::<_, i64>(9)? == 1;
        let start: Option<i64> = r.get(11)?;
        let end: Option<i64> = r.get(12)?;
        let cut = start.zip(end).and_then(|(a, b)| char_slice(&text, a, b));
        let (quote, whole) = match cut {
            _ if withheld => (None, false),
            Some(q) => (Some(q), false),
            None => (
                Some(text.chars().take(EXCERPT_CHARS).collect::<String>()),
                true,
            ),
        };
        Ok(json!({
            "record_id": r.get::<_, String>(0)?,
            "short": format!("rec_{}", r.get::<_, i64>(1)?),
            "speaker": r.get::<_, String>(3)?,
            "author": r.get::<_, String>(4)?,
            "created_at": r.get::<_, i64>(5)?,
            "claimed_at": r.get::<_, Option<i64>>(6)?,
            "verified": r.get::<_, i64>(7)? == 1,
            "seq": r.get::<_, Option<i64>>(8)?,
            "withheld": withheld,
            "conversation": r.get::<_, Option<String>>(10)?,
            "quote_start": start,
            "quote_end": end,
            "quote": quote,
            // true when the row has no usable offsets and `quote` is the start of the record
            "whole": whole,
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn outcomes(conn: &Connection, direction: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT o.id, o.result, o.note, o.ledger_seq, coalesce(e.sealed_at, o.created_at), o.detected_by, o.evidence,
                o.detail, o.confidence
           FROM outcomes o LEFT JOIN ledger_entries e ON e.seq = o.ledger_seq
          WHERE o.direction_id = ?1 ORDER BY o.ledger_seq, o.id",
    )?;
    let rows = st.query_map([direction], |r| {
        let result: String = r.get(1)?;
        let detail: Option<String> = r.get(7)?;
        let ev: String = r.get(6)?;
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "status": store::transition(&result).map_or("tested", |t| t.0),
            // the word of 05 §13.2 (`partially` is kept in `detail`)
            "result": detail.unwrap_or(result),
            "note": r.get::<_, Option<String>>(2)?.filter(|n| !n.is_empty()),
            "seq": r.get::<_, i64>(3)?,
            "at": r.get::<_, i64>(4)?,
            "detected_by": r.get::<_, String>(5)?,
            "evidence": serde_json::from_str::<Value>(&ev).unwrap_or_else(|_| json!([])),
            "confidence": r.get::<_, Option<f64>>(8)?,
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One direction (`dir_…`) with its evidence, lifeline, outcomes and the dead ends that ended it,
/// or one dead end (`dead_…`) with its evidence and the direction it belongs to.
pub fn get(conn: &Connection, id: &str) -> Result<Value> {
    if id.starts_with("dead_") {
        let dead = conn
            .prepare(&format!("SELECT {DEAD_END_COLS} WHERE d.id = ?1"))?
            .query_row([id], dead_end_row)
            .optional()?
            .ok_or_else(|| Error::NotFound(id.to_string()))?;
        return Ok(json!({"dead_end": dead, "evidence": evidence(conn, "dead_end", id)?}));
    }
    let direction = conn
        .prepare(&format!("SELECT {} WHERE d.id = ?1", *DIRECTION_COLS))?
        .query_row([id], direction_row)
        .optional()?
        .ok_or_else(|| Error::NotFound(id.to_string()))?;
    let direction = with_lifeline(conn, direction)?;
    let dead_ends: Vec<Value> = conn
        .prepare(&format!(
            "SELECT {DEAD_END_COLS} WHERE d.direction_id = ?1 ORDER BY d.first_seq, d.id"
        ))?
        .query_map([id], dead_end_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(json!({
        "direction": direction,
        "evidence": evidence(conn, "direction", id)?,
        "outcomes": outcomes(conn, id)?,
        "dead_ends": dead_ends,
    }))
}

/// A direction a person adds in their own words ("Add a direction").
#[derive(Debug, Clone, Default)]
pub struct NewDirection {
    /// The idea, at most 240 characters (05 §13.2).
    pub statement: String,
    /// One of [`KINDS`]; `idea` when not given.
    pub kind: Option<String>,
    /// `spc_…`
    pub space: Option<String>,
    /// `prj_…`
    pub project: Option<String>,
    /// "Holds if" (spec 24 §4.1): with `check_by` the sentence is sealed as a prediction.
    pub holds_if: Option<String>,
    /// "Check by", `YYYY-MM-DD`.
    pub check_by: Option<String>,
    /// "Probability", whole percent 1–99.
    pub probability: Option<u8>,
}

fn must_exist(conn: &Connection, table: &str, id: &str) -> Result<()> {
    let found: bool = conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
        [id],
        |r| r.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::NotFound(id.to_string()))
    }
}

/// Replace the mark of a person on one field of an object.
pub(crate) fn mark(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    field: &str,
    value: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = ?1 AND object_id = ?2 AND field = ?3",
        params![object_type, object_id, field],
    )?;
    conn.execute(
        "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![object_type, object_id, field, value, now],
    )?;
    Ok(())
}

/// Add a direction: the person's sentence is sealed as their own record (live, like a quick
/// capture), the direction points to that ledger entry as its first appearance. Must run inside
/// `BEGIN IMMEDIATE`. Returns the direction as [`get`] does.
#[allow(
    clippy::too_many_lines,
    reason = "a plain direction or, with a check date, a prediction"
)]
pub fn add(conn: &Connection, ledger: &Ledger<'_>, new: &NewDirection) -> Result<Value> {
    let now = ledger.clock.now_ms();
    let filled = |v: &Option<String>| v.as_deref().is_some_and(|t| !t.trim().is_empty());
    if filled(&new.check_by) || filled(&new.holds_if) || new.probability.is_some() {
        // a hypothesis with a check date: sealed in the fixed lines of spec 24 §2
        if new.kind.as_deref().is_some_and(|k| k != "hypothesis") {
            return Err(Error::Invalid(
                "only a hypothesis takes a check date".into(),
            ));
        }
        if !filled(&new.check_by) || !filled(&new.holds_if) {
            return Err(Error::Invalid(
                "a check date needs both Holds if and Check by".into(),
            ));
        }
        let (id, _) = predict::commit(
            conn,
            ledger,
            &NewPrediction {
                prediction: new.statement.clone(),
                criterion: new.holds_if.clone().unwrap_or_default(),
                check_by: new.check_by.clone().unwrap_or_default(),
                percent: new.probability,
                space: new.space.clone(),
                project: new.project.clone(),
                direction: None,
            },
        )?;
        return get(conn, &id);
    }
    let statement = new.statement.trim();
    if statement.is_empty() {
        return Err(Error::Invalid("statement is empty".into()));
    }
    if statement.chars().count() > STATEMENT_CHARS {
        return Err(Error::Invalid(format!(
            "statement is longer than {STATEMENT_CHARS} characters"
        )));
    }
    let kind = new.kind.as_deref().unwrap_or("idea");
    if !KINDS.contains(&kind) {
        return Err(Error::Invalid(format!("unknown kind {kind}")));
    }
    if let Some(s) = &new.space {
        must_exist(conn, "spaces", s)?;
    }
    if let Some(p) = &new.project {
        must_exist(conn, "projects", p)?;
    }
    let src = crate::record::ensure_source(conn, "quick_capture", "Quick capture", None, now)?;
    let msg = NormMessage {
        external_id: new_id("cap"),
        speaker: "user".into(),
        author: "human".into(),
        text: statement.to_string(),
        // the record kinds of 03 know idea, plan and question; a hypothesis is sealed as an idea
        kind_hint: Some(if kind == "hypothesis" { "idea" } else { kind }.to_string()),
        meta: json!({"client": "app", "via": "add_direction"}),
        ..Default::default()
    };
    let conversation = NormConversation {
        external_id: "quick-capture".into(),
        title: Some("Quick capture".into()),
        ..Default::default()
    };
    let stored = ingest::store_batch(
        conn,
        ledger,
        &src,
        "quick_capture",
        "capture",
        &conversation,
        &[msg],
        Capture::Live,
    )?;
    let record = stored.ids.first().cloned().ok_or_else(|| {
        Error::Invalid("this text is kept out of your record by one of your rules".into())
    })?;
    // the statement is what was sealed (secrets already replaced), never the raw input
    let (text, seq): (String, i64) = conn.query_row(
        "SELECT text, ledger_seq FROM records WHERE id = ?1",
        [&record],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let id = new_id("dir");
    conn.execute(
        "INSERT INTO directions(id, statement, kind, space_id, project_id, first_seq, first_record_id, status, last_seen,
                                strength, created_at, updated_at, created_by, author, confidence)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, 0.5, ?8, ?8, 'user', 'human', 1.0)",
        params![id, text, kind, new.space, new.project, seq, record, now],
    )?;
    conn.execute(
        "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, weight, created_at)
         VALUES ('direction', ?1, ?2, 0, ?3, 1, ?4)",
        params![id, record, i64::try_from(text.chars().count()).unwrap_or(i64::MAX), now],
    )?;
    if let Some(space) = &new.space {
        // a new entry goes into a space: never to a more open place than Unsorted
        crate::spaces_view::move_to(
            conn,
            now,
            "record",
            &record,
            Some(space),
            crate::spaces_view::Opening::Refused,
        )?;
    }
    get(conn, &id)
}

/// What became of a direction ("Record outcome").
#[derive(Debug, Clone, Default)]
pub struct NewOutcome {
    /// `held` | `failed` | `tested` | `dropped`.
    pub status: String,
    /// What happened, in the person's words (may be empty), at most 240 characters.
    pub text: String,
    /// Records that show it (`rec_…`).
    pub evidence: Vec<String>,
}

/// Record an outcome the person gives: `directions::store::record_outcome` seals a new ledger
/// entry `op = outcome` that refers to the first appearance of the idea, writes the `outcomes` row
/// and the new status; here the person's mark on the status is added. The statement is not
/// touched. Must run inside `BEGIN IMMEDIATE`. Returns what [`get`] returns plus `outcome_seq`.
pub fn record_outcome(
    conn: &Connection,
    ledger: &Ledger<'_>,
    id: &str,
    new: &NewOutcome,
) -> Result<Value> {
    let now = ledger.clock.now_ms();
    let Some((status, result)) = PERSON_RESULTS.iter().find(|(s, _)| *s == new.status) else {
        return Err(Error::Invalid(format!("unknown result {}", new.status)));
    };
    let text = new.text.trim();
    if text.chars().count() > STATEMENT_CHARS {
        return Err(Error::Invalid(format!(
            "text is longer than {STATEMENT_CHARS} characters"
        )));
    }
    let mut evidence: Vec<Evidence> = Vec::new();
    for e in new.evidence.iter().take(MAX_EVIDENCE) {
        let found: Option<(String, i64)> = conn
            .query_row(
                "SELECT id, char_count FROM records WHERE id = ?1 OR ('rec_' || num) = ?1",
                [e],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (record_id, chars) = found.ok_or_else(|| Error::NotFound(e.clone()))?;
        if !evidence.iter().any(|x| x.record_id == record_id) {
            // the person points at a whole record
            evidence.push(Evidence {
                record_id,
                quote_start: 0,
                quote_end: usize::try_from(chars).unwrap_or(0).max(1),
            });
        }
    }
    let draft = OutcomeDraft {
        direction_id: id.to_string(),
        result: (*result).to_string(),
        summary: text.to_string(),
        confidence: 1.0,
        evidence,
    };
    let seq = match store::record_outcome(conn, ledger, &draft, "user", "app", None, now)? {
        Recorded::Sealed { seq, .. } => seq,
        Recorded::Skipped {
            why: "unknown_direction",
        } => return Err(Error::NotFound(id.to_string())),
        Recorded::Skipped { why: "known" } => {
            return Err(Error::Invalid(
                "an outcome with this evidence is already recorded".into(),
            ))
        }
        Recorded::Skipped { why } => {
            return Err(Error::Invalid(format!(
                "the outcome was not recorded: {why}"
            )))
        }
    };
    mark(conn, "direction", id, "status", Some(status), now)?;
    let mut out = get(conn, id)?;
    out["outcome_seq"] = json!(seq);
    Ok(out)
}

/// What a person changes on a direction or a dead end by hand.
#[derive(Debug, Clone, Default)]
pub struct DirectionPatch {
    /// New words for the statement. The sealed record of its first appearance stays as it is;
    /// the old row is kept by the versions trigger.
    pub statement: Option<String>,
    /// `open` reopens a direction that has an outcome. The outcomes stay as dated entries.
    pub status: Option<String>,
}

/// Edit the statement of a direction or a dead end, or reopen a direction (08 §5.11). Each change
/// is the person's: marked in `human_overrides` (`field = 'statement'` / `'status'`), so a later
/// run neither rewrites the words nor moves the status. Returns what [`get`] returns.
pub fn update(conn: &Connection, now: i64, id: &str, patch: &DirectionPatch) -> Result<Value> {
    let (object_type, table) = if id.starts_with("dead_") {
        ("dead_end", "dead_ends")
    } else {
        ("direction", "directions")
    };
    must_exist(conn, table, id)?;
    if patch.statement.is_some() && object_type == "direction" && predict::committed(conn, id)? {
        return Err(Error::Invalid(
            "a prediction keeps its sealed words; amend the entry to change your estimate".into(),
        ));
    }
    if let Some(text) = &patch.statement {
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("the statement is empty".into()));
        }
        if text.chars().count() > STATEMENT_CHARS {
            return Err(Error::Invalid(format!(
                "the statement is longer than {STATEMENT_CHARS} characters"
            )));
        }
        conn.execute(
            &format!("UPDATE {table} SET statement = ?2, updated_at = ?3 WHERE id = ?1"),
            params![id, text, now],
        )?;
        mark(conn, object_type, id, "statement", Some(text), now)?;
    }
    if let Some(status) = &patch.status {
        if object_type != "direction" {
            return Err(Error::Invalid("a dead end has no status".into()));
        }
        if status != "open" {
            return Err(Error::Invalid(format!(
                "status {status} is set by recording an outcome; only open is set here"
            )));
        }
        conn.execute(
            "UPDATE directions SET status = 'open', outcome_seq = NULL, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        mark(conn, "direction", id, "status", Some("open"), now)?;
    }
    get(conn, id)
}

/// Remove a direction or a dead end that is not the person's ("Not an idea"). The derived row
/// goes; its evidence rows stay with a `human_overrides` mark (`field = 'deleted'`), so a later run
/// that finds the same words does not bring it back. Records and ledger entries are untouched.
pub fn remove(conn: &Connection, now: i64, id: &str) -> Result<Value> {
    let (object_type, table) = if id.starts_with("dead_") {
        ("dead_end", "dead_ends")
    } else {
        ("direction", "directions")
    };
    must_exist(conn, table, id)?;
    mark(conn, object_type, id, "deleted", None, now)?;
    conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
    Ok(json!({"removed": id}))
}
