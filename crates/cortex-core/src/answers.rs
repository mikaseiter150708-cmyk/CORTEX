//! What the ANSWERS views (09 §6) need beyond the canvas snapshot (`viz.rs`).
//!
//! The snapshot carries time as days since the first entry, counted in UTC; a calendar day of the
//! person is the record's `local_day` (the day where it was written). Calendar, Waves, Returns and
//! the month of Clock count by that day, so the canvas asks for it once as a column: [`local_days`].
//! Returns needs the topics a person comes back to — entities with at least five mentions
//! (09 §6.6) — and which entries mention them: [`returns`]. Both read only visible records (the
//! snapshot's rule: current, not hidden, not in a "Not mine" conversation), never their text.

use crate::error::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Visible records, the snapshot's rule (`viz::snapshot`).
pub const VISIBLE: &str = "r.is_current = 1 AND r.hidden = 0 AND COALESCE(c.not_mine, 0) = 0";

/// Magic of the local-day column.
pub const DAYS_MAGIC: &[u8; 4] = b"CXD1";

/// A topic must be mentioned at least this often (09 §6.6).
pub const MIN_MENTIONS: usize = 5;
/// A return is a mention after a pause of at least this many days (09 §6.6).
pub const GAP_DAYS: i64 = 14;
/// Rows of the Returns view (09 §6.6).
pub const TOP_TOPICS: usize = 24;

/// The local day of every visible record, as days since 1970-01-01:
/// `"CXD1" | u32 LE count | count × (u32 LE records.num, i32 LE day)`, ordered by `num`.
///
/// # Errors
/// A failed query.
pub fn local_days(c: &Connection) -> Result<Vec<u8>> {
    let mut st = c.prepare(&format!(
        "SELECT r.num, CAST(julianday(r.local_day) - 2440587.5 AS INTEGER)
           FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE {VISIBLE} ORDER BY r.num"
    ))?;
    let mut out = Vec::with_capacity(8 + 8 * 1024);
    out.extend_from_slice(DAYS_MAGIC);
    out.extend_from_slice(&[0; 4]);
    let mut n: u32 = 0;
    let mut q = st.query([])?;
    while let Some(r) = q.next()? {
        let num = u32::try_from(r.get::<_, i64>(0)?).unwrap_or(u32::MAX);
        let day = i32::try_from(r.get::<_, i64>(1)?).unwrap_or(0);
        out.extend_from_slice(&num.to_le_bytes());
        out.extend_from_slice(&day.to_le_bytes());
        n += 1;
    }
    out[4..8].copy_from_slice(&n.to_le_bytes());
    Ok(out)
}

/// Returns of a topic over its mention days (sorted, distinct): how many, and the longest pause.
#[must_use]
pub fn count_returns(days: &[i64]) -> (usize, i64) {
    let mut k = 0;
    let mut longest = 0;
    for w in days.windows(2) {
        let gap = w[1] - w[0];
        if gap >= GAP_DAYS {
            k += 1;
            longest = longest.max(gap);
        }
    }
    (k, longest)
}

/// One entity while the Returns topics are collected.
struct Topic {
    name: String,
    nums: Vec<i64>,
    days: Vec<i64>,
}

/// The topics of the Returns view: active entities with at least [`MIN_MENTIONS`] mentioning
/// entries, the [`TOP_TOPICS`] with the most returns (then most mentions, then by name), each with
/// the `num` of every entry that mentions it in time order. `source` is `"entities"`, or `"none"`
/// when no entity qualifies (the view then falls back to projects).
///
/// # Errors
/// A failed query.
pub fn returns(c: &Connection) -> Result<Value> {
    let mut st = c.prepare(&format!(
        "SELECT e.num, e.name, r.num, CAST(julianday(r.local_day) - 2440587.5 AS INTEGER)
           FROM entity_mentions m
           JOIN entities e ON e.id = m.entity_id AND e.status = 'active' AND e.is_self = 0
           JOIN records r ON r.id = m.record_id
           LEFT JOIN conversations c ON c.id = r.conversation_id
          WHERE {VISIBLE}
          GROUP BY e.num, r.num
          ORDER BY e.num, r.created_at, r.num"
    ))?;
    let mut topics: HashMap<i64, Topic> = HashMap::new();
    let mut q = st.query([])?;
    while let Some(r) = q.next()? {
        let e: i64 = r.get(0)?;
        let t = topics.entry(e).or_insert_with(|| Topic {
            name: String::new(),
            nums: Vec::new(),
            days: Vec::new(),
        });
        if t.name.is_empty() {
            t.name = r.get(1)?;
        }
        t.nums.push(r.get(2)?);
        t.days.push(r.get(3)?);
    }
    drop(q);
    let mut ranked: Vec<(usize, usize, Topic)> = topics
        .into_values()
        .filter(|t| t.nums.len() >= MIN_MENTIONS)
        .map(|mut t| {
            let mut d = t.days.clone();
            d.sort_unstable();
            d.dedup();
            let (k, _) = count_returns(&d);
            t.days = Vec::new();
            (k, t.nums.len(), t)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.cmp(&a.1))
            .then_with(|| a.2.name.cmp(&b.2.name))
    });
    ranked.truncate(TOP_TOPICS);
    let list: Vec<Value> = ranked
        .into_iter()
        .map(|(_, _, t)| json!({"name": t.name, "nums": t.nums}))
        .collect();
    Ok(json!({
        "source": if list.is_empty() { "none" } else { "entities" },
        "gap_days": GAP_DAYS,
        "min_mentions": MIN_MENTIONS,
        "topics": list,
    }))
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` day, by SQLite's calendar (as [`local_days`] counts).
///
/// # Errors
/// A failed query.
pub fn day_number(c: &Connection, day: &str) -> Result<i64> {
    Ok(c.query_row(
        "SELECT CAST(julianday(?1) - 2440587.5 AS INTEGER)",
        params![day],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_count_pauses_of_fourteen_days_or_more() {
        assert_eq!(count_returns(&[]), (0, 0));
        assert_eq!(count_returns(&[1, 2, 3]), (0, 0));
        assert_eq!(count_returns(&[1, 15]), (1, 14));
        assert_eq!(count_returns(&[1, 14, 40, 41, 100]), (2, 59));
    }
}
