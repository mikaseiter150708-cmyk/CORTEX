//! "From another field" (spec 19 §4): when a question lies in field B, relevant entries from other
//! fields with high similarity come along, marked, at most two in the budget — so a model can see
//! the cross-connection.
//!
//! The fields of a record are `record_fields` (filled by the field classifier of phase 5; empty
//! until then, and this hook then does nothing). The query's field is the strongest field of the
//! best record units; a unit whose fields do not include it, and which matches the query well
//! (embedding cosine ≥ 0.6, else at least 60 % of the query's words), is marked with its own
//! strongest field.

use super::channels::Kind;
use super::fuse::Scored;
use crate::error::Result;
use rusqlite::Connection;
use std::collections::HashMap;

/// Most units marked in one answer (19 §4).
pub const MAX_OTHER_FIELD: usize = 2;
/// Units that decide the query's field.
const DECIDE: usize = 5;
/// Units looked at for a mark.
const LOOK: usize = 15;

fn fields_of(conn: &Connection, records: &[String]) -> Result<HashMap<i64, (String, f64)>> {
    let mut out: HashMap<i64, (String, f64)> = HashMap::new();
    let mut st = conn.prepare_cached(
        "SELECT f.id, f.name, rf.weight FROM record_fields rf JOIN fields f ON f.id = rf.field_id WHERE rf.record_id = ?1",
    )?;
    for r in records {
        let rows = st.query_map([r], |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, f64>(2)?,
            ))
        })?;
        for row in rows {
            let (id, name, w) = row?;
            out.entry(id).and_modify(|e| e.1 += w).or_insert((name, w));
        }
    }
    Ok(out)
}

fn records_of(u: &Scored) -> Vec<String> {
    if u.key.0 == Kind::Record {
        let mut v = vec![u.key.1.clone()];
        v.extend(u.joined.iter().cloned());
        v
    } else {
        u.sources.clone()
    }
}

/// Mark at most two units "from another field".
pub fn mark_other_fields(conn: &Connection, ranked: &mut [Scored]) -> Result<()> {
    let any: Option<i64> = conn
        .query_row("SELECT 1 FROM record_fields LIMIT 1", [], |r| r.get(0))
        .ok();
    if any.is_none() || ranked.is_empty() {
        return Ok(());
    }
    // the query's field: the strongest over the best units
    let mut weight: HashMap<i64, (String, f64)> = HashMap::new();
    for u in ranked.iter().take(DECIDE) {
        for (id, (name, w)) in fields_of(conn, &records_of(u))? {
            weight
                .entry(id)
                .and_modify(|e| e.1 += w * u.final_score)
                .or_insert((name, w * u.final_score));
        }
    }
    let Some((&main, _)) = weight
        .iter()
        .max_by(|a, b| a.1 .1.total_cmp(&b.1 .1).then(b.0.cmp(a.0)))
    else {
        return Ok(());
    };
    let mut marked = 0;
    for u in ranked.iter_mut().take(LOOK) {
        if marked >= MAX_OTHER_FIELD {
            break;
        }
        let close = u.cos.map_or(u.coverage >= 0.6, |c| c >= 0.6);
        if !close {
            continue;
        }
        let f = fields_of(conn, &records_of(u))?;
        if f.is_empty() || f.contains_key(&main) {
            continue;
        }
        if let Some((_, (name, _))) = f
            .iter()
            .max_by(|a, b| a.1 .1.total_cmp(&b.1 .1).then(b.0.cmp(a.0)))
        {
            u.other_field = Some(name.clone());
            marked += 1;
        }
    }
    Ok(())
}
