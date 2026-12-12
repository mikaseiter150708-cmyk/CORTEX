//! Invented bridges and transfers on a development record, so the Bridges, Transfers, Fields × Time
//! and Lineage views have something to show before the detectors of phase 6 exist. Debug builds only;
//! every row is marked (`bridges.idea` starts with `demo:`, the transfer ids are kept in the setting
//! [`KEY`]) and a second call replaces the rows of the first. Nothing here is a detection: the pairs
//! are picked by field and date alone.
use crate::ids::new_id;
use crate::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Settings key with the ids of the invented transfers.
pub const KEY: &str = "range.demo_links";

#[derive(Debug, Clone)]
struct Entry {
    id: String,
    seq: i64,
    at: i64,
    field: i64,
    conversation: Option<String>,
}

fn h(i: usize) -> f64 {
    let x = (u64::try_from(i)
        .unwrap_or(0)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15))
        >> 40;
    #[allow(clippy::cast_precision_loss, reason = "24 bits")]
    let f = x as f64 / f64::from(1u32 << 24);
    f
}

/// Replace the invented rows; returns how many bridges and transfers were written.
#[allow(clippy::too_many_lines, reason = "one small script")]
pub fn fill(conn: &Connection, now: i64) -> Result<Value> {
    if let Some(old) = crate::db::get_setting(conn, KEY)? {
        for id in old
            .get("transfers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            conn.execute("DELETE FROM transfers WHERE id = ?1", [id.as_str()])?;
        }
    }
    conn.execute("DELETE FROM bridges WHERE idea LIKE 'demo:%'", [])?;
    // every entry with a field and a ledger position, strongest field, oldest first; longer texts only
    let entries: Vec<Entry> = {
        let mut st = conn.prepare(
            "SELECT r.id, r.ledger_seq, r.created_at, \
               (SELECT f.field_id FROM record_fields f WHERE f.record_id = r.id ORDER BY f.weight DESC, f.field_id LIMIT 1), \
               r.conversation_id \
               FROM records r WHERE r.is_current = 1 AND r.hidden = 0 AND r.ledger_seq IS NOT NULL \
                AND r.speaker = 'user' AND r.char_count BETWEEN 40 AND 400 \
                AND EXISTS (SELECT 1 FROM record_fields f WHERE f.record_id = r.id) ORDER BY r.created_at, r.num",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Entry {
                id: r.get(0)?,
                seq: r.get(1)?,
                at: r.get(2)?,
                field: r.get(3)?,
                conversation: r.get(4)?,
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut by_field: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        by_field.entry(e.field).or_default().push(i);
    }
    let mut top: Vec<(i64, usize)> = by_field.iter().map(|(f, v)| (*f, v.len())).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let top: Vec<i64> = top.into_iter().take(10).map(|t| t.0).collect();
    let pick = |field: i64, after: i64, k: usize| -> Option<usize> {
        let list = by_field.get(&field)?;
        let later: Vec<usize> = list
            .iter()
            .copied()
            .filter(|i| entries[*i].at > after)
            .collect();
        if later.is_empty() {
            return None;
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "an index into a short list"
        )]
        let j = ((h(k) * 0.3) * later.len() as f64) as usize;
        later.get(j).copied()
    };
    let month = 30 * 86_400_000_i64;
    let mut transfers: Vec<String> = Vec::new();
    let mut chain_ends: Vec<usize> = Vec::new();
    let mut insert_transfer = |a: usize, b: usize, k: usize| -> Result<()> {
        let (ea, eb) = (&entries[a], &entries[b]);
        let id = new_id("trf");
        let gap = (eb.at - ea.at) / 86_400_000;
        conn.execute(
            "INSERT OR IGNORE INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, ea.field, eb.field, ea.seq, eb.seq, 0.8 + 0.18 * h(k + 7), gap.max(0), now],
        )?;
        transfers.push(id);
        Ok(())
    };
    // three chains of three steps across four fields (the Lineage demo), then single carries
    for c in 0..3usize {
        let fs: Vec<i64> = (0..4)
            .filter_map(|s| top.get((c * 3 + s) % top.len().max(1)).copied())
            .collect();
        if fs.len() < 4 {
            break;
        }
        let Some(mut cur) = pick(fs[0], i64::MIN, c) else {
            continue;
        };
        let mut ok = true;
        for (s, f) in fs.iter().enumerate().skip(1) {
            let Some(next) = pick(*f, entries[cur].at + month, c * 5 + s) else {
                ok = false;
                break;
            };
            insert_transfer(cur, next, c * 11 + s)?;
            cur = next;
        }
        if ok {
            chain_ends.push(cur);
        }
    }
    for k in 0..top.len().saturating_sub(1) {
        let (fa, fb) = (top[k], top[(k + 3) % top.len()]);
        if fa == fb {
            continue;
        }
        if let Some(a) = pick(fa, i64::MIN, k + 20) {
            if let Some(b) = pick(fb, entries[a].at + 2 * month, k + 40) {
                insert_transfer(a, b, k + 60)?;
            }
        }
    }
    // bridges: conversations whose entries lie in two fields; and one at the end of every chain
    let mut by_conv: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        if let Some(c) = e.conversation.as_deref() {
            by_conv.entry(c).or_default().push(i);
        }
    }
    let mut pairs: Vec<(usize, usize, String)> = Vec::new();
    for end in &chain_ends {
        let e = &entries[*end];
        if let Some(other) = top
            .iter()
            .find(|f| **f != e.field)
            .and_then(|f| pick(*f, e.at - 6 * month, 99))
        {
            if let Some(c) = e.conversation.clone() {
                pairs.push((other, *end, c));
            }
        }
    }
    for (c, list) in &by_conv {
        if pairs.len() >= 40 {
            break;
        }
        let first = list[0];
        if let Some(other) = list
            .iter()
            .find(|i| entries[**i].field != entries[first].field)
        {
            pairs.push((first, *other, (*c).to_string()));
        }
    }
    let mut bridges = 0;
    for (k, (a, c, conv)) in pairs.iter().enumerate() {
        let (ea, ec) = (&entries[*a], &entries[*c]);
        let n = conn.execute(
            "INSERT OR IGNORE INTO bridges(id, a_type, a_id, c_type, c_id, idea, status, created_at, \
               object_type, object_id, fields_json, strength, first_at) \
             VALUES (?1, 'record', ?2, 'record', ?3, ?4, 'candidate', ?5, 'conversation', ?6, ?7, ?8, ?9)",
            params![
                new_id("brg"),
                ea.id,
                ec.id,
                "demo: invented for the Range views",
                now + i64::try_from(k).unwrap_or(0),
                conv,
                json!([ea.field, ec.field]).to_string(),
                0.45 + 0.5 * h(k + 3),
                ea.at.min(ec.at)
            ],
        )?;
        bridges += n;
    }
    crate::db::set_setting(conn, KEY, &json!({ "transfers": transfers }), now)?;
    Ok(json!({ "bridges": bridges, "transfers": transfers.len(), "chains": chain_ends.len() }))
}
