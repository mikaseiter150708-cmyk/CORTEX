//! Range detection, phase 6 (spec 19 §1, §3, §4): bridges between fields, transfers, and the three numbers
//! RANGE, BRIDGES and TRANSFERS for the Today screen and Pulse — shown, never graded.
//!
//! * A **bridge** is a note, a direction or a conversation with evidence from two or more fields:
//!   at least one of its records has field A as its strongest field and another has field B. It is
//!   a row of the extended `bridges` table: the two ends are the strongest record of each of the
//!   two strongest fields (`a_*`, `c_*`), the object that connects them (`object_type`,
//!   `object_id`), the fields by name (`fields_json`), the strength and the first date.
//! * A **transfer** is the same idea first in field A and later in field B: two records whose
//!   strongest fields differ, at least a day apart, with embedding similarity above 0.8 (mean of
//!   the records' chunk vectors in the active set). Without vectors the word bags are compared and
//!   the threshold stays the same. Two records with the same words are a repeated sentence, not a
//!   transfer.
//!
//! The fields of a record come from `record_fields` (the field classifier of phase 5, module
//! `range` in its branch); without them nothing is detected and the numbers say so. `fields_json`
//! holds field names, as the MCP tool `bridges` on `main` reads and searches them.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::type_complexity,
    clippy::too_many_lines,
    reason = "counts and day numbers are small; SQL rows read into tuples"
)]

use crate::error::Result;
use crate::recall::index::{bag, bow_cos};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Similarity a transfer needs (19 §1).
pub const TRANSFER_SIMILARITY: f64 = 0.8;
/// Smallest time between the two ends of a transfer.
pub const TRANSFER_MIN_GAP_MS: i64 = 86_400_000;
/// Records looked at per run for transfers (newest first); the pairs grow with the square.
pub const TRANSFER_RECORDS: i64 = 4_000;
/// Share of a period's entries a field needs to count as active (19 §1).
pub const ACTIVE_SHARE: f64 = 0.01;

const DAY: i64 = 86_400_000;

/// The strongest field of each record: `record → (field id, field name, weight)`.
fn top_fields(
    conn: &Connection,
    records: &[String],
) -> Result<HashMap<String, (i64, String, f64)>> {
    let mut st = conn.prepare_cached(
        "SELECT rf.field_id, f.name, rf.weight FROM record_fields rf JOIN fields f ON f.id = rf.field_id
          WHERE rf.record_id = ?1 ORDER BY rf.weight DESC, rf.field_id LIMIT 1",
    )?;
    let mut out = HashMap::new();
    for r in records {
        if let Some(t) = st
            .query_row([r], |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, f64>(2)?,
                ))
            })
            .optional()?
        {
            out.insert(r.clone(), t);
        }
    }
    Ok(out)
}

/// The evidence records of an object.
fn evidence(conn: &Connection, object_type: &str, id: &str) -> Result<Vec<String>> {
    let sql = match object_type {
        "conversation" => {
            "SELECT id FROM records WHERE conversation_id = ?1 AND is_current = 1 AND hidden = 0 ORDER BY position, num"
        }
        _ => "SELECT DISTINCT p.record_id FROM provenance p JOIN records r ON r.id = p.record_id
               WHERE p.object_id = ?1 AND r.is_current = 1 AND r.hidden = 0 ORDER BY p.record_id",
    };
    let v = conn
        .prepare_cached(sql)?
        .query_map([id], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(v)
}

/// A bridge found.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Bridge {
    /// `note`, `direction` or `conversation`.
    pub object_type: String,
    /// Its id.
    pub object_id: String,
    /// Field names, strongest first.
    pub fields: Vec<String>,
    /// Evidence record of the first field.
    pub a: String,
    /// Evidence record of the second field.
    pub c: String,
    /// 0..1: how evenly the two fields carry the object, times their weights.
    pub strength: f64,
    /// Earliest evidence, ms.
    pub first_at: i64,
}

/// Is this object a bridge? Fields count only as a record's strongest field.
pub fn bridge_of(conn: &Connection, object_type: &str, id: &str) -> Result<Option<Bridge>> {
    let recs = evidence(conn, object_type, id)?;
    if recs.len() < 2 {
        return Ok(None);
    }
    let tops = top_fields(conn, &recs)?;
    // per field: summed weight and its strongest record
    let mut per: BTreeMap<i64, (String, f64, String, f64)> = BTreeMap::new();
    for r in &recs {
        if let Some((fid, name, w)) = tops.get(r) {
            let e = per
                .entry(*fid)
                .or_insert_with(|| (name.clone(), 0.0, r.clone(), *w));
            e.1 += w;
            if *w > e.3 {
                e.2.clone_from(r);
                e.3 = *w;
            }
        }
    }
    if per.len() < 2 {
        return Ok(None);
    }
    let mut fields: Vec<(i64, (String, f64, String, f64))> = per.into_iter().collect();
    fields.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1).then(a.0.cmp(&b.0)));
    let (wa, wb) = (fields[0].1 .1, fields[1].1 .1);
    let strength = (wb / wa) * f64::midpoint(fields[0].1 .3, fields[1].1 .3);
    let first_at: i64 = {
        let mut st = conn.prepare_cached("SELECT created_at FROM records WHERE id = ?1")?;
        let mut m = i64::MAX;
        for r in &recs {
            if tops.contains_key(r) {
                m = m.min(st.query_row([r], |x| x.get(0))?);
            }
        }
        m
    };
    Ok(Some(Bridge {
        object_type: object_type.into(),
        object_id: id.into(),
        fields: fields.iter().map(|f| f.1 .0.clone()).collect(),
        a: fields[0].1 .2.clone(),
        c: fields[1].1 .2.clone(),
        strength: strength.clamp(0.0, 1.0),
        first_at,
    }))
}

/// Find the bridges among notes, directions and conversations with classified records and store
/// them (new ones as `candidate`; a known one gets its numbers renewed, its status stays). One row
/// per pair of evidence records (the table's key): the first object found for a pair keeps it. Returns
/// `(objects looked at, bridges stored)`.
pub fn detect_bridges(conn: &Connection, now: i64) -> Result<(usize, usize)> {
    let mut objects: Vec<(String, String)> = Vec::new();
    for (ty, sql) in [
        (
            "conversation",
            "SELECT DISTINCT r.conversation_id FROM record_fields rf JOIN records r ON r.id = rf.record_id
              WHERE r.conversation_id IS NOT NULL",
        ),
        (
            "note",
            "SELECT DISTINCT p.object_id FROM provenance p JOIN record_fields rf ON rf.record_id = p.record_id
              WHERE p.object_type = 'note'",
        ),
        (
            "direction",
            "SELECT DISTINCT p.object_id FROM provenance p JOIN record_fields rf ON rf.record_id = p.record_id
              WHERE p.object_type = 'direction'",
        ),
    ] {
        let ids: Vec<String> = conn
            .prepare(sql)?
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        objects.extend(ids.into_iter().map(|i| (ty.to_string(), i)));
    }
    let mut stored = 0;
    for (ty, id) in &objects {
        let Some(b) = bridge_of(conn, ty, id)? else {
            continue;
        };
        let fields = json!(b.fields).to_string();
        let idea = format!("{} meets {}", b.fields[0], b.fields[1]);
        conn.execute(
            "INSERT INTO bridges(id, a_type, a_id, c_type, c_id, score, idea, status, created_at,
                                 object_type, object_id, fields_json, strength, first_at)
             VALUES (?1, 'record', ?2, 'record', ?3, ?4, ?5, 'candidate', ?6, ?7, ?8, ?9, ?4, ?10)
             ON CONFLICT(a_type, a_id, c_type, c_id) DO UPDATE SET
               object_type = coalesce(bridges.object_type, excluded.object_type),
               object_id = coalesce(bridges.object_id, excluded.object_id), fields_json = excluded.fields_json,
               strength = excluded.strength, first_at = excluded.first_at, idea = coalesce(bridges.idea, excluded.idea)",
            params![crate::ids::new_id("brg"), b.a, b.c, b.strength, idea, now, ty, id, fields, b.first_at],
        )?;
        stored += 1;
    }
    Ok((objects.len(), stored))
}

/// The vector of a record: the mean of its chunk vectors in the active set, normalised.
fn record_vector(conn: &Connection, set: i64, record: &str) -> Result<Option<Vec<f32>>> {
    let mut st = conn.prepare_cached(
        "SELECT v.v_f32, v.v_i8, v.scale FROM chunks c JOIN chunk_vectors v ON v.chunk_num = c.num AND v.set_id = ?1
          WHERE c.record_id = ?2",
    )?;
    let rows: Vec<(Option<Vec<u8>>, Vec<u8>, f64)> = st
        .query_map(params![set, record], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut sum: Vec<f32> = Vec::new();
    for (f, i8b, scale) in rows {
        let v = f
            .and_then(|b| crate::embed::from_le_bytes(&b))
            .unwrap_or_else(|| crate::embed::dequantize(&i8b, scale as f32));
        if sum.is_empty() {
            sum = vec![0.0; v.len()];
        }
        if v.len() == sum.len() {
            for (s, x) in sum.iter_mut().zip(&v) {
                *s += x;
            }
        }
    }
    if sum.is_empty() || !crate::embed::normalize(&mut sum) {
        return Ok(None);
    }
    Ok(Some(sum))
}

/// The same words, apart from case and spacing: a repeated sentence (a template, a pasted copy) is a
/// duplicate (the cross-check lists it under "duplicate times"), not an idea carried into a new field.
fn same_words(a: &str, b: &str) -> bool {
    a.split_whitespace()
        .map(str::to_lowercase)
        .eq(b.split_whitespace().map(str::to_lowercase))
}

/// Find transfers among the newest classified records and store new ones. Returns
/// `(records looked at, transfers stored, method)` — `vectors` or `words`.
pub fn detect_transfers(conn: &Connection, now: i64) -> Result<(usize, usize, &'static str)> {
    // rows an earlier run stored for a repeated sentence go (on the 50,000-entry demo record 60,471 of
    // 60,502 transfers were 23 generated sentences repeated across fields)
    conn.execute(
        "DELETE FROM transfers WHERE id IN (
           SELECT t.id FROM transfers t
             JOIN records a ON a.ledger_seq = t.from_seq
             JOIN records b ON b.ledger_seq = t.to_seq
            WHERE lower(trim(a.text)) = lower(trim(b.text)))",
        [],
    )?;
    let rows: Vec<(String, i64, i64, String)> = conn
        .prepare(
            "SELECT r.id, r.created_at, r.ledger_seq, r.text FROM records r
              WHERE r.is_current = 1 AND r.hidden = 0 AND r.ledger_seq IS NOT NULL
                AND EXISTS (SELECT 1 FROM record_fields rf WHERE rf.record_id = r.id)
              ORDER BY r.created_at DESC LIMIT ?1",
        )?
        .query_map([TRANSFER_RECORDS], |r| {
            // the echo rule (spec 25 §6)
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                crate::echo::blanked(r.get(3)?),
            ))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let tops = top_fields(conn, &ids)?;
    let set: Option<i64> = conn
        .query_row(
            "SELECT id FROM embedding_sets WHERE status = 'active' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut vectors: HashMap<&str, Vec<f32>> = HashMap::new();
    if let Some(set) = set {
        for (id, ..) in &rows {
            if let Some(v) = record_vector(conn, set, id)? {
                vectors.insert(id.as_str(), v);
            }
        }
    }
    let method = if vectors.is_empty() {
        "words"
    } else {
        "vectors"
    };
    let bags: HashMap<&str, std::collections::HashSet<String>> = if method == "words" {
        rows.iter().map(|r| (r.0.as_str(), bag(&r.3))).collect()
    } else {
        HashMap::new()
    };
    let mut stored = 0;
    // oldest first: the earlier end is A
    let mut ordered: Vec<&(String, i64, i64, String)> = rows.iter().collect();
    ordered.sort_by_key(|r| (r.1, r.2));
    let mut taken: BTreeSet<(i64, i64)> = BTreeSet::new();
    for (i, early) in ordered.iter().enumerate() {
        let Some((fa, ..)) = tops.get(&early.0) else {
            continue;
        };
        for late in ordered.iter().skip(i + 1) {
            if late.1 - early.1 < TRANSFER_MIN_GAP_MS {
                continue;
            }
            let Some((fb, ..)) = tops.get(&late.0) else {
                continue;
            };
            if fa == fb || same_words(&early.3, &late.3) {
                continue;
            }
            let sim = if method == "vectors" {
                match (vectors.get(early.0.as_str()), vectors.get(late.0.as_str())) {
                    (Some(a), Some(b)) => f64::from(crate::embed::cosine(a, b)),
                    _ => 0.0,
                }
            } else {
                match (bags.get(early.0.as_str()), bags.get(late.0.as_str())) {
                    (Some(a), Some(b)) => bow_cos(a, b),
                    _ => 0.0,
                }
            };
            if sim <= TRANSFER_SIMILARITY || !taken.insert((early.2, late.2)) {
                continue;
            }
            let n = conn.execute(
                "INSERT OR IGNORE INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![crate::ids::new_id("trf"), fa, fb, early.2, late.2, sim.min(1.0), (late.1 - early.1) / DAY, now],
            )?;
            stored += n;
        }
    }
    Ok((rows.len(), stored, method))
}

/// Spread of a period: active fields (≥ 1 % of the weight) and the normalised Shannon entropy.
pub fn spread(conn: &Connection, from: i64, to: i64) -> Result<(usize, f64, usize)> {
    let rows: Vec<f64> = conn
        .prepare(
            "SELECT sum(rf.weight) FROM record_fields rf JOIN records r ON r.id = rf.record_id
              WHERE r.created_at >= ?1 AND r.created_at < ?2 AND r.is_current = 1 AND r.hidden = 0
              GROUP BY rf.field_id",
        )?
        .query_map(params![from, to], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let total: f64 = rows.iter().sum();
    let mut active = 0;
    let mut h = 0.0;
    for w in &rows {
        let p = if total > 0.0 { w / total } else { 0.0 };
        if p >= ACTIVE_SHARE {
            active += 1;
        }
        if p > 0.0 {
            h -= p * p.ln();
        }
    }
    let entropy = if rows.len() > 1 {
        h / (rows.len() as f64).ln()
    } else {
        0.0
    };
    Ok((active, entropy, rows.len()))
}

/// RANGE, BRIDGES, TRANSFERS (19 §3) at `now`, the month in `tz`.
pub fn metrics(conn: &Connection, now: i64, tz: &jiff::tz::TimeZone) -> Result<Value> {
    let (a30, e30, _) = spread(conn, now - 30 * DAY, now + 1)?;
    let (a12, e12, _) = spread(conn, now - 365 * DAY, now + 1)?;
    let month = crate::llm::budget::period(now, tz)?.month_start_ms;
    let new_bridges: i64 = conn.query_row(
        "SELECT count(*) FROM bridges WHERE object_id IS NOT NULL AND status <> 'not_useful' AND created_at >= ?1 AND created_at <= ?2",
        params![month, now],
        |r| r.get(0),
    )?;
    let strongest: Option<Value> = conn
        .query_row(
            "SELECT id, object_type, object_id, fields_json, strength FROM bridges
              WHERE object_id IS NOT NULL AND status <> 'not_useful' AND created_at >= ?1 AND created_at <= ?2
              ORDER BY strength DESC, id LIMIT 1",
            params![month, now],
            |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "object": {"type": r.get::<_, String>(1)?, "id": r.get::<_, String>(2)?},
                          "fields": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                          "strength": r.get::<_, f64>(4)?}))
            },
        )
        .optional()?;
    let (transfers, mean_gap): (i64, Option<f64>) =
        conn.query_row("SELECT count(*), avg(gap_days) FROM transfers", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let classified: i64 = conn.query_row("SELECT count(*) FROM record_fields", [], |r| r.get(0))?;
    Ok(json!({
        "range": {"active_30d": a30, "entropy_30d": e30, "active_12m": a12, "entropy_12m": e12,
                  "line": format!("{a30} fields in 30 days · {a12} in 12 months")},
        "bridges": {"new_this_month": new_bridges, "strongest": strongest,
                    "line": format!("{new_bridges} new bridge{} this month", if new_bridges == 1 { "" } else { "s" })},
        "transfers": {"count": transfers, "mean_gap_days": mean_gap,
                      "line": mean_gap.map_or_else(|| "no transfers yet".to_string(),
                          |g| format!("{transfers} carried across fields, {g:.0} days apart on average"))},
        "classified": classified > 0,
    }))
}
