//! Ledger health (06 §3): checks V1–V15, never heals a red finding by itself. Trigger integrity
//! (V1) compares the SQL of every protecting trigger byte for byte with the compiled-in text and
//! restores it (R9) with a `triggers_restored` entry.

use crate::db::MIGRATIONS;
use crate::ledger::{ledger_day, AppendRequest, Ledger};
use cortex_verify::envelope::Envelope;
use cortex_verify::hash::{self, EntryInput, Hash, ZERO};
use cortex_verify::{merkle, ots, tsa};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;

/// Triggers that protect the record (06 §1.11, 03 §7.3).
pub const PROTECTED_TRIGGERS: &[&str] = &[
    "ledger_bi_chain",
    "ledger_bd_never",
    "ledger_bu_forget_only",
    "blocks_bd_never",
    "blocks_bu_write_once",
    "blocks_bu_no_skip",
    "payload_no_update",
    "payload_delete_only_forget",
    "records_bu_immutable",
    "records_bd_forget_order",
];

/// The expected `CREATE TRIGGER` text of a protected trigger, as SQLite stores it: the newest
/// migration that defines it (V0056 redefines `ledger_bu_forget_only`).
#[must_use]
pub fn expected_trigger_sql(name: &str) -> Option<String> {
    let head = format!("CREATE TRIGGER {name} ");
    for (_, _, sql) in MIGRATIONS.iter().rev() {
        if let Some(start) = sql.find(&head) {
            let rest = &sql[start..];
            let end = rest.find("END;")?;
            return Some(rest[..end + 3].to_string());
        }
    }
    None
}

/// Severity of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Chain or block broken.
    Red,
    /// Hint, not a break.
    Yellow,
}

/// One finding (hashes in hex, never content).
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// `V1` … `V15`.
    pub check: &'static str,
    /// Severity.
    pub severity: Severity,
    /// Seq, if about one entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// Day, if about a block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    /// Expected value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    /// Found value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    /// Plain English.
    pub message: String,
}

/// Per-day result.
#[derive(Debug, Clone, Serialize)]
pub struct DayResult {
    /// Day.
    pub day: String,
    /// `ok` | `warning` | `broken` | `unsealed`.
    pub status: String,
    /// Entries in the block.
    pub entries: u64,
    /// `open` | `sealed` | `stamped`.
    pub block_status: String,
}

/// The report of 06 §3.2.
#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    /// Start, ms.
    pub started_at: i64,
    /// End, ms.
    pub finished_at: i64,
    /// Entries checked.
    pub entries_checked: u64,
    /// Blocks checked.
    pub blocks_checked: u64,
    /// First red seq.
    pub first_bad_seq: Option<u64>,
    /// Days.
    pub days: Vec<DayResult>,
    /// Findings.
    pub findings: Vec<Finding>,
    /// Triggers were restored during this run.
    pub triggers_restored: bool,
}

impl VerifyReport {
    /// `ok` | `warning` | `broken`.
    #[must_use]
    pub fn result(&self) -> &'static str {
        if self.findings.iter().any(|f| f.severity == Severity::Red) {
            "broken"
        } else if self.findings.is_empty() {
            "ok"
        } else {
            "warning"
        }
    }
    /// `cortex verify` exit code (06 §3.3): 0 green, 1 red, 2 yellow only.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self.result() {
            "broken" => 1,
            "warning" => 2,
            _ => 0,
        }
    }
    /// True if a check id is red.
    #[must_use]
    pub fn red(&self, check: &str) -> bool {
        self.findings
            .iter()
            .any(|f| f.check == check && f.severity == Severity::Red)
    }
}

struct Run {
    findings: Vec<Finding>,
}

impl Run {
    fn red(&mut self, check: &'static str, seq: Option<u64>, message: impl Into<String>) {
        self.findings.push(Finding {
            check,
            severity: Severity::Red,
            seq,
            day: None,
            expected: None,
            found: None,
            message: message.into(),
        });
    }
    fn red_hash(
        &mut self,
        check: &'static str,
        seq: u64,
        expected: &[u8],
        found: &[u8],
        message: &str,
    ) {
        self.findings.push(Finding {
            check,
            severity: Severity::Red,
            seq: Some(seq),
            day: None,
            expected: Some(hex::encode(expected)),
            found: Some(hex::encode(found)),
            message: message.into(),
        });
    }
    fn day(
        &mut self,
        check: &'static str,
        severity: Severity,
        day: &str,
        message: impl Into<String>,
    ) {
        self.findings.push(Finding {
            check,
            severity,
            seq: None,
            day: Some(day.into()),
            expected: None,
            found: None,
            message: message.into(),
        });
    }
}

/// V1: compare trigger texts; restore and log when they differ.
pub fn check_triggers(conn: &Connection, ledger: &Ledger<'_>) -> crate::Result<Vec<String>> {
    let mut bad = Vec::new();
    for name in PROTECTED_TRIGGERS {
        let Some(want) = expected_trigger_sql(name) else {
            continue;
        };
        let got: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'trigger' AND name = ?1",
                [name],
                |r| r.get(0),
            )
            .optional()?;
        if got.as_deref() != Some(want.as_str()) {
            bad.push((*name).to_string());
            conn.execute_batch(&format!("DROP TRIGGER IF EXISTS {name}; {want};"))?;
        }
    }
    if !bad.is_empty() {
        tracing::error!(event = "ledger.triggers_restored", count = bad.len());
        let req = AppendRequest::system("triggers_restored", &[("triggers", bad.join(","))]);
        ledger.append(conn, &req)?;
    }
    Ok(bad)
}

/// day, first, last, root, salt, fingerprint, status
type BlockRow = (
    String,
    i64,
    Option<i64>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    String,
);

struct Row {
    seq: u64,
    entry_id: String,
    record_id: Option<String>,
    op: String,
    refers: Option<u64>,
    author: String,
    reaction: Option<String>,
    content_hash: Hash,
    salt: Option<Vec<u8>>,
    sealed_at: i64,
    claimed_at: Option<i64>,
    prev_hash: Hash,
    entry_hash: Hash,
    envelope: Option<Vec<u8>>,
}

fn h32(v: &[u8]) -> Hash {
    let mut h = [0u8; 32];
    if v.len() == 32 {
        h.copy_from_slice(v);
    }
    h
}

/// Run all checks over the whole ledger. `triggers` = run V1 (and restore).
#[allow(
    clippy::too_many_lines,
    reason = "one pass over the chain, the checks follow 06 §3.1 in order"
)]
pub fn verify(
    conn: &Connection,
    ledger: &Ledger<'_>,
    triggers: bool,
) -> crate::Result<VerifyReport> {
    let started_at = ledger.clock.now_ms();
    let mut run = Run {
        findings: Vec::new(),
    };
    let mut restored = false;
    if triggers {
        let bad = check_triggers(conn, ledger)?;
        if !bad.is_empty() {
            restored = true;
            run.red(
                "V1",
                None,
                format!("Integrity triggers were changed: {}", bad.join(", ")),
            );
        }
    }
    let today = ledger.day(ledger.clock.now_ms());
    // tombstones by target and their reasons
    let mut st = conn.prepare(
        "SELECT e.seq, e.entry_id, e.record_id, e.op, e.refers_to_seq, e.author, e.reaction, e.content_hash, e.salt,
                e.sealed_at, e.claimed_at, e.prev_hash, e.entry_hash, p.envelope
           FROM ledger_entries e LEFT JOIN ledger_payloads p ON p.seq = e.seq ORDER BY e.seq",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Row {
            seq: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
            entry_id: r.get(1)?,
            record_id: r.get(2)?,
            op: r.get(3)?,
            refers: r
                .get::<_, Option<i64>>(4)?
                .map(|v| u64::try_from(v).unwrap_or(0)),
            author: r.get(5)?,
            reaction: r.get(6)?,
            content_hash: h32(&r.get::<_, Vec<u8>>(7)?),
            salt: r.get(8)?,
            sealed_at: r.get(9)?,
            claimed_at: r.get(10)?,
            prev_hash: h32(&r.get::<_, Vec<u8>>(11)?),
            entry_hash: h32(&r.get::<_, Vec<u8>>(12)?),
            envelope: r.get(13)?,
        })
    })?;
    let mut prev_hash = ZERO;
    let mut prev_at = i64::MIN;
    let mut expect_seq = 1u64;
    let mut checked = 0u64;
    let mut by_seq: BTreeMap<u64, (Hash, i64)> = BTreeMap::new();
    let mut tomb: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    let mut amended: BTreeMap<u64, u64> = BTreeMap::new();
    let mut record_text: Vec<(String, u64, Option<String>)> = Vec::new();
    for row in rows {
        let e = row?;
        checked += 1;
        if e.seq != expect_seq {
            run.red(
                "V2",
                Some(e.seq),
                format!("Sequence gap: expected #{expect_seq}, found #{}", e.seq),
            );
            expect_seq = e.seq;
        }
        expect_seq += 1;
        if e.seq == 1 {
            let reason = e
                .envelope
                .as_deref()
                .and_then(|b| Envelope::decode(b).ok())
                .and_then(|x| x.reason);
            if e.author != "system"
                || !matches!(reason.as_deref(), Some("genesis" | "v1_bridge"))
                || e.prev_hash != ZERO
            {
                run.red("V3", Some(1), "The first entry is not a genesis entry");
            }
        }
        if e.prev_hash != prev_hash {
            run.red_hash(
                "V4",
                e.seq,
                &prev_hash,
                &e.prev_hash,
                "Chain broken: previous hash does not match",
            );
        }
        let eh = hash::entry_hash(&EntryInput {
            prev_hash: &e.prev_hash,
            seq: e.seq,
            sealed_at_us: e.sealed_at * 1000,
            author: &e.author,
            content_hash: &e.content_hash,
            op: &e.op,
            refers_to_seq: e.refers,
            reaction: e.reaction.as_deref(),
            claimed_at_us: e.claimed_at.map(|c| c * 1000),
            entry_id: &e.entry_id,
        });
        if eh != e.entry_hash {
            run.red_hash(
                "V5",
                e.seq,
                &eh,
                &e.entry_hash,
                "Entry hash does not recompute",
            );
        }
        match (&e.salt, &e.envelope) {
            (Some(s), Some(env)) => {
                let ch = hash::content_hash(&h32(s), env);
                if ch != e.content_hash {
                    run.red_hash(
                        "V6",
                        e.seq,
                        &e.content_hash,
                        &ch,
                        "Content hash does not match the stored content",
                    );
                }
                match Envelope::decode(env) {
                    Ok(dec) => {
                        if e.op == "tombstone" {
                            if let (Some(t), Some(r)) = (e.refers, dec.reason.clone()) {
                                tomb.entry(t).or_default().push(r);
                            }
                        }
                        if let Some(rid) = &e.record_id {
                            record_text.push((rid.clone(), e.seq, Some(dec.text)));
                        }
                    }
                    Err(err) => run.red("V7", Some(e.seq), format!("Envelope invalid: {err}")),
                }
            }
            (None, None) => {}
            _ => run.red(
                "V8",
                Some(e.seq),
                "Salt and content must both exist or both be gone",
            ),
        }
        if let Some(r) = e.refers {
            if r >= e.seq || !by_seq.contains_key(&r) {
                run.red(
                    "V9",
                    Some(e.seq),
                    format!("Reference to #{r} is not an earlier entry"),
                );
            }
            if e.op == "amend" && amended.insert(r, e.seq).is_some() {
                run.red(
                    "V9",
                    Some(e.seq),
                    format!("Second amend of #{r}: versions must form a line"),
                );
            }
        }
        if e.sealed_at < prev_at {
            run.red("V10", Some(e.seq), "Time went backwards");
        }
        prev_at = e.sealed_at;
        prev_hash = e.entry_hash;
        by_seq.insert(e.seq, (e.entry_hash, e.sealed_at));
    }
    drop(st);
    // V8: salt NULL / payload missing needs a forget tombstone
    let mut st = conn.prepare("SELECT e.seq FROM ledger_entries e LEFT JOIN ledger_payloads p ON p.seq = e.seq WHERE e.salt IS NULL OR p.seq IS NULL")?;
    let gone: Vec<i64> = st
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    for s in gone {
        let s = u64::try_from(s).unwrap_or(0);
        if !tomb
            .get(&s)
            .is_some_and(|rs| rs.iter().any(|r| r == "forget"))
        {
            run.red("V8", Some(s), "Content removed without a forget tombstone");
        }
    }
    for (t, reasons) in &tomb {
        let mut rs = reasons.clone();
        rs.sort();
        rs.dedup();
        if rs.len() != reasons.len() {
            run.red("V9", Some(*t), "Two tombstones with the same reason");
        }
    }
    // V11/V12/V13/V15: blocks
    let blocks: Vec<BlockRow> = {
        let mut st = conn.prepare("SELECT day, first_seq, last_seq, merkle_root, block_salt, fingerprint, status FROM blocks ORDER BY day")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut anchors = tsa::pinned_anchors();
    if let Some(pem) = crate::db::get_setting(conn, "stamping.custom")?
        .as_ref()
        .and_then(|c| c.get("anchor_pem"))
        .and_then(|p| p.as_str())
    {
        if let Ok(mut extra) = tsa::anchors_from_pem(pem, "custom") {
            anchors.append(&mut extra);
        }
    }
    let mut days = Vec::new();
    let mut next_first = 1u64;
    let mut covered_until = 0u64;
    for (day, first, last, root, bsalt, fp, status) in &blocks {
        let first = u64::try_from(*first).unwrap_or(0);
        let mut day_red = false;
        let mut day_yellow = false;
        if first != next_first {
            run.day(
                "V11",
                Severity::Red,
                day,
                format!("Block starts at #{first}, expected #{next_first}"),
            );
            day_red = true;
        }
        let last_u = match last {
            Some(l) => u64::try_from(*l).unwrap_or(0),
            None => by_seq.keys().next_back().copied().unwrap_or(first),
        };
        for s in first..=last_u {
            match by_seq.get(&s) {
                Some((_, at)) if ledger_day(&ledger.tz, *at) == *day => {}
                Some(_) => {
                    run.day(
                        "V11",
                        Severity::Red,
                        day,
                        format!("Entry #{s} does not belong to this day"),
                    );
                    day_red = true;
                    break;
                }
                None => {
                    run.day(
                        "V11",
                        Severity::Red,
                        day,
                        format!("Entry #{s} is missing from the block"),
                    );
                    day_red = true;
                    break;
                }
            }
        }
        next_first = last_u + 1;
        covered_until = last_u;
        if status == "open" {
            if day.as_str() < today.as_str() {
                run.day("V15", Severity::Yellow, day, "Not sealed yet");
                day_yellow = true;
            }
        } else {
            let leaves: Vec<Hash> = (first..=last_u)
                .filter_map(|s| by_seq.get(&s).map(|x| x.0))
                .collect();
            let got = merkle::mth(&leaves);
            let root_ok = root.as_deref() == Some(got.as_slice());
            let fp_calc = hash::fingerprint(
                &h32(bsalt.as_deref().unwrap_or(&[])),
                &h32(root.as_deref().unwrap_or(&[])),
            );
            let fp_ok = fp.as_deref() == Some(fp_calc.as_slice());
            if !root_ok || !fp_ok {
                run.findings.push(Finding {
                    check: "V12",
                    severity: Severity::Red,
                    seq: None,
                    day: Some(day.clone()),
                    expected: Some(hex::encode(if root_ok { fp_calc } else { got })),
                    found: Some(hex::encode(if root_ok {
                        fp.clone().unwrap_or_default()
                    } else {
                        root.clone().unwrap_or_default()
                    })),
                    message: if root_ok {
                        "Fingerprint does not recompute".into()
                    } else {
                        "Merkle root does not recompute".into()
                    },
                });
                day_red = true;
            }
            if fp_ok {
                day_red |= check_stamps(
                    conn,
                    &mut run,
                    day,
                    &hash::stamped_digest(&fp_calc),
                    &anchors,
                )?;
            }
        }
        let st = if day_red {
            "broken"
        } else if status == "open" && day.as_str() >= today.as_str() {
            "unsealed"
        } else if day_yellow {
            "warning"
        } else {
            "ok"
        };
        days.push(DayResult {
            day: day.clone(),
            status: st.into(),
            entries: last_u.saturating_sub(first) + 1,
            block_status: status.clone(),
        });
    }
    if let Some(max) = by_seq.keys().next_back() {
        if covered_until < *max {
            run.red(
                "V11",
                Some(covered_until + 1),
                "Entries after the last block are not in any block",
            );
        }
    }
    // V14: records.text against the sealed text
    for (rid, seq, text) in record_text {
        let cur: Option<(String, i64, i64)> = conn
            .query_row(
                "SELECT text, is_current, coalesce(ledger_seq, -1) FROM records WHERE id = ?1",
                [&rid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((t, _, ls)) = cur {
            if ls == i64::try_from(seq).unwrap_or(-2) && Some(t) != text {
                run.red("V14", Some(seq), "Record diverges from ledger");
            }
        }
    }
    let first_bad_seq = run
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Red)
        .filter_map(|f| f.seq)
        .min();
    let report = VerifyReport {
        started_at,
        finished_at: ledger.clock.now_ms(),
        entries_checked: checked,
        blocks_checked: blocks.len() as u64,
        first_bad_seq,
        days,
        findings: run.findings,
        triggers_restored: restored,
    };
    store(conn, &report)?;
    Ok(report)
}

fn check_stamps(
    conn: &Connection,
    run: &mut Run,
    day: &str,
    digest: &Hash,
    anchors: &[tsa::Anchor],
) -> crate::Result<bool> {
    let mut st = conn.prepare("SELECT service, token, bitcoin_height, bitcoin_header FROM block_timestamps WHERE day = ?1 AND status = 'confirmed'")?;
    let rows = st.query_map([day], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<Vec<u8>>>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<Vec<u8>>>(3)?,
        ))
    })?;
    let mut red = false;
    for row in rows {
        let (service, token, _height, header) = row?;
        let ok = match (service.as_str(), token) {
            ("rfc3161", Some(t)) => tsa::verify_response(&t, digest, None, anchors).is_ok(),
            ("opentimestamps", Some(t)) => ots::DetachedFile::parse(&t).is_ok_and(|f| {
                f.digest == *digest
                    && header
                        .as_deref()
                        .and_then(|h| ots::parse_header(h).ok())
                        .is_some_and(|hd| {
                            hd.pow_ok
                                && f.timestamp.all_attestations().iter().any(|(m, a)| {
                                    matches!(a, ots::Attestation::Bitcoin { .. })
                                        && m.as_slice() == hd.merkle_root.as_slice()
                                })
                        })
            }),
            _ => false,
        };
        if !ok {
            run.day(
                "V13",
                Severity::Red,
                day,
                format!("Time stamp ({service}) does not hold for this block"),
            );
            red = true;
        }
    }
    Ok(red)
}

fn store(conn: &Connection, r: &VerifyReport) -> crate::Result<()> {
    conn.execute(
        "INSERT INTO ledger_verifications(started_at, finished_at, scope, result, first_bad_seq, entries_checked, findings)
         VALUES (?1, ?2, 'all', ?3, ?4, ?5, ?6)",
        params![
            r.started_at,
            r.finished_at,
            r.result(),
            r.first_bad_seq.map(|s| i64::try_from(s).unwrap_or(-1)),
            i64::try_from(r.entries_checked).unwrap_or(i64::MAX),
            serde_json::to_string(&r.findings).unwrap_or_else(|_| "[]".into())
        ],
    )?;
    let id = conn.last_insert_rowid();
    for d in &r.days {
        conn.execute(
            "INSERT INTO ledger_verify_days(verification_id, day, status, detail) VALUES (?1, ?2, ?3, ?4)",
            params![id, d.day, d.status, serde_json::json!({"entries": d.entries, "block": d.block_status}).to_string()],
        )?;
    }
    Ok(())
}
