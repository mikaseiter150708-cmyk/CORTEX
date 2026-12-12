//! Read routes for the ANSWERS views Seals and Directions (and the inclusions of Strata), spec 09
//! §6.14, §6.15, §6.17. The canvas snapshot (09 §1.3) carries records only; what these views need
//! beyond it — the day blocks of the ledger with their seal state and the last chain check, the
//! directions with their attempts, outcomes and dead ends — comes from here, as numbers and record
//! references (`records.num`, the snapshot's `ref`). Columns, Bars, Ranks, Quiet and Origins are
//! computed in the layout worker from the snapshot's columns alone.
//!
//! Both routes are read only and sit behind the lock guard of `api::router` (423 while locked).
//! Every count uses the snapshot's notion of a visible record: current, not hidden, not in a
//! conversation marked "Not mine".

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::State as AxState;
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// The visible-record filter of the canvas snapshot (`viz::snapshot`), for `records r` joined to
/// `conversations c`.
pub const VISIBLE: &str = "r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0";

/// The routes of this file.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/answers/seals", get(seals))
        .route("/api/answers/directions", get(directions))
}

async fn run<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

async fn seals(AxState(s): AxState<Arc<State>>) -> ApiResult<Json<Value>> {
    let v = run(move || seals_data(&*s.db().reader()?)).await?;
    Ok(Json(v))
}

async fn directions(AxState(s): AxState<Arc<State>>) -> ApiResult<Json<Value>> {
    let v = run(move || directions_data(&*s.db().reader()?)).await?;
    Ok(Json(v))
}

/// The last finished chain check: id, result, finished at, first bad entry.
type LastCheck = (i64, Option<String>, Option<i64>, Option<i64>);

/// Seals (09 §6.15): one entry per day block, oldest first, with its state for the glyph —
/// `open` (today), `sealed`, `pending` (sealed, a public stamp requested and not yet confirmed),
/// `stamped` (confirmed) or `broken` (named broken by the last chain check) — the ledger entries it
/// holds, its visible records (`records`, and the lowest and highest `records.num` among them, so
/// the canvas can put each record into its block) and the fingerprint. `verify` is the last
/// finished chain check: its result, when it finished and the first broken day.
pub fn seals_data(c: &Connection) -> cortex_core::Result<Value> {
    let last: Option<LastCheck> = c
        .query_row(
            "SELECT id, result, finished_at, first_bad_seq FROM ledger_verifications
              WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let mut broken: HashSet<String> = HashSet::new();
    if let Some((id, result, _, bad_seq)) = &last {
        if result.as_deref() == Some("broken") {
            let mut st = c.prepare(
                "SELECT day FROM ledger_verify_days WHERE verification_id = ?1 AND status = 'broken'",
            )?;
            for d in st.query_map([id], |r| r.get::<_, String>(0))? {
                broken.insert(d?);
            }
            // a check that names only the first bad entry: the block that holds it
            if broken.is_empty() {
                if let Some(seq) = bad_seq {
                    let d: Option<String> = c
                        .query_row(
                            "SELECT day FROM blocks WHERE first_seq <= ?1
                               AND (last_seq IS NULL OR last_seq >= ?1) ORDER BY first_seq DESC LIMIT 1",
                            [seq],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if let Some(d) = d {
                        broken.insert(d);
                    }
                }
            }
        }
    }
    let mut counts = c.prepare(&format!(
        "SELECT count(*), min(r.num), max(r.num) FROM records r
           LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE {VISIBLE} AND r.ledger_seq BETWEEN ?1 AND ?2"
    ))?;
    let mut st = c.prepare(
        "SELECT b.day, b.status, b.first_seq, b.last_seq, b.entry_count, lower(hex(b.fingerprint)),
                EXISTS (SELECT 1 FROM block_timestamps t WHERE t.day = b.day AND t.status = 'pending')
           FROM blocks b ORDER BY b.day",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, bool>(6)?,
        ))
    })?;
    let head: i64 = c.query_row(
        "SELECT COALESCE(max(seq), 0) FROM ledger_entries",
        [],
        |r| r.get(0),
    )?;
    let mut out = Vec::new();
    let mut broken_first: Option<String> = None;
    for row in rows {
        let (day, status, first, last_seq, entry_count, fp, pending) = row?;
        let to = last_seq.unwrap_or(i64::MAX);
        let (records, lo, hi): (i64, Option<i64>, Option<i64>) = counts
            .query_row(params![first, to], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        let state = if broken.contains(&day) {
            if broken_first.is_none() {
                broken_first = Some(day.clone());
            }
            "broken"
        } else if status == "stamped" {
            "stamped"
        } else if status == "sealed" && pending {
            "pending"
        } else if status == "sealed" {
            "sealed"
        } else {
            "open"
        };
        // ledger entries of the block: as sealed, or up to the head for the open block
        let entries = entry_count.unwrap_or_else(|| (head - first + 1).max(0));
        out.push(json!({
            "day": day, "state": state, "entries": entries, "records": records,
            "lo": lo, "hi": hi, "fp": fp.filter(|f| !f.is_empty()),
        }));
    }
    let verify = last
        .map(|(_, result, at, _)| json!({"result": result, "at": at, "broken_day": broken_first}));
    Ok(json!({ "blocks": out, "verify": verify }))
}

/// Directions (09 §6.17) and the inclusions of Strata (09 §6.14): every direction with its status,
/// kind, a short label, the date it first appeared (the time of its first ledger entry), the record
/// that first carried it, its attempts (visible records of its evidence and of its outcomes' evidence,
/// oldest first) and the time of its last outcome; every dead end with its direction, first
/// appearance and first evidence record. Record references are `records.num`. A hypothesis with a
/// check date (spec 24) carries it as `check_by`.
#[allow(clippy::too_many_lines, reason = "three reads that belong together")]
pub fn directions_data(c: &Connection) -> cortex_core::Result<Value> {
    // attempts: evidence of the direction and of its outcomes, visible records only
    let mut attempts: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
    {
        let mut st = c.prepare(&format!(
            "SELECT p.object_id, r.num, r.created_at FROM provenance p
               JOIN records r ON r.id = p.record_id LEFT JOIN conversations c ON c.id = r.conversation_id
              WHERE p.object_type = 'direction' AND {VISIBLE}
             UNION
             SELECT o.direction_id, r.num, r.created_at FROM outcomes o
               JOIN provenance p ON p.object_type = 'outcome' AND p.object_id = o.id
               JOIN records r ON r.id = p.record_id LEFT JOIN conversations c ON c.id = r.conversation_id
              WHERE {VISIBLE}"
        ))?;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (id, num, at) = row?;
            attempts.entry(id).or_default().push((at, num));
        }
    }
    for list in attempts.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    // the record that first carried an object: its first_record_id, else the record sealed at its
    // first_seq; only when it is visible
    let first_ref = |rid: Option<&str>, seq: i64| -> cortex_core::Result<Option<i64>> {
        let v: Option<i64> = c
            .query_row(
                &format!(
                    "SELECT r.num FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
                      WHERE {VISIBLE} AND (r.id = ?1 OR (?1 IS NULL AND r.ledger_seq = ?2))
                      ORDER BY r.num LIMIT 1"
                ),
                params![rid, seq],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v)
    };
    let mut dirs = Vec::new();
    {
        let mut st = c.prepare(
            "SELECT d.id, d.status, d.kind, substr(d.statement, 1, 80), d.first_seq, d.first_record_id,
                    COALESCE(l.claimed_at, l.sealed_at, d.created_at),
                    (SELECT max(o.created_at) FROM outcomes o WHERE o.direction_id = d.id),
                    d.resolve_by
               FROM directions d LEFT JOIN ledger_entries l ON l.seq = d.first_seq
              ORDER BY 7, d.id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        for row in rows {
            let (id, status, kind, label, seq, rid, first_at, outcome_at, check_by) = row?;
            let list = attempts.get(&id).cloned().unwrap_or_default();
            dirs.push(json!({
                "id": id, "status": status, "kind": kind, "label": label, "first_at": first_at,
                "first_ref": first_ref(rid.as_deref(), seq)?,
                "attempts": list.iter().map(|x| x.1).collect::<Vec<_>>(),
                "attempt_at": list.iter().map(|x| x.0).collect::<Vec<_>>(),
                "outcome_at": outcome_at,
                // spec 24 §6: the check date of a committed hypothesis ("{d} are due this month")
                "check_by": check_by,
            }));
        }
    }
    let mut dead = Vec::new();
    {
        let mut st = c.prepare(&format!(
            "SELECT e.id, e.direction_id, substr(e.statement, 1, 80),
                    COALESCE(l.claimed_at, l.sealed_at, e.created_at),
                    (SELECT r.num FROM provenance p JOIN records r ON r.id = p.record_id
                       LEFT JOIN conversations c ON c.id = r.conversation_id
                      WHERE p.object_type = 'dead_end' AND p.object_id = e.id AND {VISIBLE}
                      ORDER BY r.created_at, r.num LIMIT 1),
                    e.first_seq
               FROM dead_ends e LEFT JOIN ledger_entries l ON l.seq = e.first_seq
              ORDER BY 4, e.id"
        ))?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        for row in rows {
            let (id, direction, label, first_at, evidence, seq) = row?;
            let reference = match evidence {
                Some(n) => Some(n),
                None => first_ref(None, seq)?,
            };
            dead.push(json!({
                "id": id, "direction": direction, "label": label, "first_at": first_at, "ref": reference,
            }));
        }
    }
    Ok(json!({ "directions": dirs, "dead_ends": dead }))
}

#[cfg(test)]
#[path = "tests/answers_b_fixture.rs"]
mod fixture;
