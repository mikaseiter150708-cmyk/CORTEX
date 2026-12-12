//! Read models of the Ledger screen (08 §5.12): the day blocks with their seal state and the
//! entries of one day, filtered by author and op and paged for a virtual table. Read only.

use crate::error::{Error, Result};
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;

const AUTHORS: &[&str] = &["human", "machine", "quoted", "system"];
const OPS: &[&str] = &["add", "amend", "tombstone", "outcome", "note", "gap"];
/// Characters of content a row carries (one line in the table).
const CONTENT_CHARS: usize = 160;
/// Broken sequence numbers reported with the last verification.
const MAX_BROKEN: usize = 1000;
/// Largest page of [`day_entries`].
pub const MAX_PAGE: i64 = 500;

/// The filter row of the Ledger table: `Author` and `Op`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// `human` | `machine` | `quoted` | `system`, or every author.
    pub author: Option<String>,
    /// `add` | `amend` | `tombstone` | `outcome` | `note` | `gap`, or every op.
    pub op: Option<String>,
}

impl Filter {
    /// Check the values; an empty string or `all` means no filter.
    pub fn new(author: Option<String>, op: Option<String>) -> Result<Self> {
        let clean = |v: Option<String>, allowed: &[&str], what: &str| -> Result<Option<String>> {
            match v {
                None => Ok(None),
                Some(s) if s.is_empty() || s == "all" => Ok(None),
                Some(s) if allowed.contains(&s.as_str()) => Ok(Some(s)),
                Some(s) => Err(Error::Invalid(format!("unknown {what} {s}"))),
            }
        };
        Ok(Self {
            author: clean(author, AUTHORS, "author")?,
            op: clean(op, OPS, "op")?,
        })
    }

    /// True when every entry passes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.author.is_none() && self.op.is_none()
    }
}

/// Seal state of a block as the screen shows it (08 §3.18, 06 §2.2): `open`, `sealed` (only on
/// this Mac), `pending` (a stamp is requested, not confirmed) or `stamped`.
fn seal_state(status: &str, pending: i64) -> &'static str {
    match status {
        "stamped" => "stamped",
        "sealed" if pending > 0 => "pending",
        "sealed" => "sealed",
        _ => "open",
    }
}

/// `id, result, finished_at, first_bad_seq, findings` of a `ledger_verifications` row.
type VerifyRow = (
    i64,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

/// The last verification run: result, time, first broken seq and the broken seqs of its red
/// findings (so broken rows can be marked without running verify again).
fn last_verify(conn: &Connection) -> Result<Option<LastVerify>> {
    let row: Option<VerifyRow> = conn
        .query_row(
            "SELECT id, result, finished_at, first_bad_seq, findings FROM ledger_verifications ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((id, result, at, first_bad, findings)) = row else {
        return Ok(None);
    };
    let mut broken: Vec<i64> = findings
        .as_deref()
        .and_then(|f| serde_json::from_str::<Vec<Value>>(f).ok())
        .unwrap_or_default()
        .iter()
        .filter(|f| f["severity"] == "red")
        .filter_map(|f| f["seq"].as_i64())
        .collect();
    broken.sort_unstable();
    broken.dedup();
    broken.truncate(MAX_BROKEN);
    Ok(Some(LastVerify {
        id,
        summary: json!({"result": result, "at": at, "first_bad_seq": first_bad, "broken_seqs": broken}),
        broken,
    }))
}

/// The last verification run as the screen needs it.
struct LastVerify {
    /// Row in `ledger_verifications`.
    id: i64,
    /// `result`, `at`, `first_bad_seq`, `broken_seqs`.
    summary: Value,
    /// Seqs of the red findings, ascending.
    broken: Vec<i64>,
}

/// Day blocks, newest first, each with its seal state and the number of entries that pass the
/// filter. Days without a matching entry are left out. `total` counts every entry of the ledger,
/// `matching` the entries that pass, `has_content` is false while only system entries exist
/// (the empty state of the screen).
pub fn days(conn: &Connection, filter: &Filter) -> Result<Value> {
    // seq is 1, 2, 3 … without gaps (06 V2), so the head is the number of entries
    let head: i64 = conn.query_row(
        "SELECT coalesce(max(seq), 0) FROM ledger_entries",
        [],
        |r| r.get(0),
    )?;
    let has_content: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ledger_entries WHERE author <> 'system')",
        [],
        |r| r.get(0),
    )?;
    let verify = last_verify(conn)?;
    let verify_id = verify.as_ref().map(|v| v.id);
    let broken: &[i64] = verify.as_ref().map_or(&[], |v| v.broken.as_slice());
    let counts: Option<HashMap<String, i64>> = if filter.is_empty() {
        None
    } else {
        let mut st = conn.prepare(
            "SELECT b.day, count(*) FROM blocks b
               JOIN ledger_entries e ON e.seq BETWEEN b.first_seq AND coalesce(b.last_seq, ?3)
              WHERE (?1 IS NULL OR e.author = ?1) AND (?2 IS NULL OR e.op = ?2) GROUP BY b.day",
        )?;
        let rows = st.query_map(params![filter.author, filter.op, head], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        Some(rows.collect::<std::result::Result<_, _>>()?)
    };
    let mut st = conn.prepare(
        "SELECT b.day, b.status, b.first_seq, b.last_seq, hex(b.fingerprint), b.sealed_at, b.timestamped_at,
                (SELECT group_concat(DISTINCT t.service) FROM block_timestamps t WHERE t.day = b.day AND t.status = 'confirmed'),
                (SELECT count(*) FROM block_timestamps t WHERE t.day = b.day AND t.status = 'pending'),
                (SELECT d.status FROM ledger_verify_days d WHERE d.verification_id = ?1 AND d.day = b.day),
                b.timestamp_service
           FROM blocks b ORDER BY b.day DESC",
    )?;
    let rows = st.query_map(params![verify_id], |r| {
        let day: String = r.get(0)?;
        let status: String = r.get(1)?;
        let first: i64 = r.get(2)?;
        let last: i64 = r.get::<_, Option<i64>>(3)?.unwrap_or(head);
        let services: Vec<String> = r
            .get::<_, Option<String>>(7)?
            .or(r.get::<_, Option<String>>(10)?)
            .map(|s| s.split(',').map(str::to_string).collect())
            .unwrap_or_default();
        let entries = (last - first + 1).max(0);
        // a day is broken when its block does not verify or when one of its entries does not
        let day_verify: Option<String> = if broken.iter().any(|s| (first..=last).contains(s)) {
            Some("broken".into())
        } else {
            r.get(9)?
        };
        Ok((
            day.clone(),
            entries,
            json!({
                "day": day, "status": status, "seal": seal_state(&status, r.get(8)?),
                "first_seq": first, "last_seq": last, "entries": entries,
                // hex(NULL) is the empty string: an open block has no fingerprint yet
                "fingerprint": r.get::<_, Option<String>>(4)?.filter(|s| !s.is_empty()).map(|s| s.to_lowercase()),
                "sealed_at": r.get::<_, Option<i64>>(5)?, "stamped_at": r.get::<_, Option<i64>>(6)?,
                "services": services, "verify": day_verify,
            }),
        ))
    })?;
    let mut out = Vec::new();
    let mut matching = 0i64;
    for row in rows {
        let (day, entries, mut v) = row?;
        let n = counts
            .as_ref()
            .map_or(entries, |c| c.get(&day).copied().unwrap_or(0));
        if n == 0 {
            continue;
        }
        matching += n;
        v["matching"] = json!(n);
        out.push(v);
    }
    Ok(json!({
        "total": head, "matching": matching, "has_content": has_content,
        "last_verify": verify.as_ref().map(|v| v.summary.clone()), "days": out,
    }))
}

/// One line of at most [`CONTENT_CHARS`] characters: white space collapsed, the rest cut with `…`.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut n = 0usize;
    for word in text.split_whitespace() {
        if n > 0 {
            out.push(' ');
            n += 1;
        }
        for c in word.chars() {
            if n >= CONTENT_CHARS {
                out.push('…');
                return out;
            }
            out.push(c);
            n += 1;
        }
    }
    out
}

/// The entries of one day block that pass the filter, newest first, `limit` rows from `offset`.
/// Content comes from the sealed envelope itself; it is withheld for forgotten entries (the
/// payload is gone) and for records the owner took out of the record ("Not mine", exclusion).
pub fn day_entries(
    conn: &Connection,
    day: &str,
    filter: &Filter,
    offset: i64,
    limit: i64,
) -> Result<Vec<Value>> {
    let span: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT first_seq, last_seq FROM blocks WHERE day = ?1",
            [day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((first, last)) = span else {
        return Err(Error::NotFound(format!("day {day}")));
    };
    let mut st = conn.prepare(
        "SELECT e.seq, e.entry_id, e.op, e.refers_to_seq, e.author, e.actor, e.sealed_at, e.claimed_at, e.entry_hash,
                e.object_type, e.record_id, e.forgotten_at, p.envelope, r.hidden_reason
           FROM ledger_entries e
           LEFT JOIN ledger_payloads p ON p.seq = e.seq
           LEFT JOIN records r ON r.id = e.record_id
          WHERE e.seq BETWEEN ?1 AND ?2 AND (?3 IS NULL OR e.author = ?3) AND (?4 IS NULL OR e.op = ?4)
          ORDER BY e.seq DESC LIMIT ?5 OFFSET ?6",
    )?;
    let rows = st.query_map(
        params![
            first,
            last.unwrap_or(i64::MAX),
            filter.author,
            filter.op,
            limit.clamp(1, MAX_PAGE),
            offset.max(0)
        ],
        |r| {
            let claimed: Option<i64> = r.get(7)?;
            let forgotten = r.get::<_, Option<i64>>(11)?.is_some();
            let hidden: Option<String> = r.get(13)?;
            let env = r
                .get::<_, Option<Vec<u8>>>(12)?
                .and_then(|b| Envelope::decode(&b).ok());
            let shown = env.as_ref().filter(|_| !forgotten && hidden.is_none());
            Ok(json!({
                "seq": r.get::<_, i64>(0)?, "entry_id": r.get::<_, String>(1)?, "op": r.get::<_, String>(2)?,
                "refers_to": r.get::<_, Option<i64>>(3)?, "author": r.get::<_, String>(4)?,
                "client": env.as_ref().and_then(|e| e.client.clone()).or(r.get::<_, Option<String>>(5)?),
                "sealed_at": r.get::<_, i64>(6)?, "claimed_at": claimed,
                // live entries carry no claimed date: the sealed time is the proven one (06 §1.1)
                "verified": claimed.is_none(),
                "hash": hex::encode(r.get::<_, Vec<u8>>(8)?), "object": r.get::<_, String>(9)?,
                "record_id": r.get::<_, Option<String>>(10)?,
                "forgotten": forgotten, "hidden": hidden,
                "reason": env.as_ref().and_then(|e| e.reason.clone()),
                "content": shown.map(|e| one_line(&e.text)),
            }))
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_accepts_known_values_only() {
        assert!(Filter::new(None, None).is_ok_and(|f| f.is_empty()));
        assert!(Filter::new(Some("all".into()), Some(String::new())).is_ok_and(|f| f.is_empty()));
        assert!(
            Filter::new(Some("human".into()), Some("amend".into())).is_ok_and(|f| !f.is_empty())
        );
        assert!(Filter::new(Some("robot".into()), None).is_err());
        assert!(Filter::new(None, Some("drop".into())).is_err());
    }

    #[test]
    fn one_line_collapses_and_cuts() {
        assert_eq!(one_line("  a\n\n b\tc "), "a b c");
        let long = "x".repeat(400);
        let cut = one_line(&long);
        assert_eq!(cut.chars().count(), CONTENT_CHARS + 1);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn seal_states() {
        assert_eq!(seal_state("open", 0), "open");
        assert_eq!(seal_state("sealed", 0), "sealed");
        assert_eq!(seal_state("sealed", 1), "pending");
        assert_eq!(seal_state("stamped", 1), "stamped");
    }
}
