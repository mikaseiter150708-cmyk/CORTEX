//! Cross-check (spec 17 B): independent witnesses of an entry, the nightly consistency checks and
//! the corroboration score 0–5.
//!
//! Score (17 B3): 0 only local (its day block is still open) · 1 sealed locally · 2 publicly stamped
//! · 3 + one independent witness · 4 + witnesses of two kinds · 5 + three kinds, one of them a
//! person's co-signature or a publication. Only valid witnesses count; a witness whose check is
//! still open (`valid IS NULL`) is listed, not counted.
//!
//! Checks (17 B2): a claimed time after the sealing time; the Mac's clock against a reference time
//! (more than two minutes → one warning in the ledger); the same text with contradicting times in
//! two sources (→ Inbox); a switched-on activity source that has not been read for two days without
//! a recorded gap; a provider's export that differs from what was captured live (→ Inbox, and a
//! `provider_export` witness either way).
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::doc_markdown,
    reason = "SQL rows read into tuples, texts built up from parts, file names compared as written"
)]

use crate::error::{Error, Result};
use crate::ledger::{AppendRequest, Ledger};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// Kinds that lift a score to 5.
pub const TOP_KINDS: [&str; 2] = ["person_signature", "publication"];
/// Clock difference that is warned about (17 B2: more than two minutes).
pub const CLOCK_TOLERANCE_MS: i64 = 120_000;
/// A switched-on source unread this long without a gap is reported.
pub const SILENT_AFTER_MS: i64 = 2 * 86_400_000;

/// Add a witness unless the same (entry, kind, evidence) is there; a later check updates `valid`.
/// Returns whether a row was written.
pub fn add(
    conn: &Connection,
    seq: i64,
    kind: &str,
    evidence: &str,
    valid: Option<i64>,
    details: &Value,
    now: i64,
) -> Result<bool> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM witnesses WHERE ledger_seq = ?1 AND kind = ?2 AND evidence_ref = ?3",
            params![seq, kind, evidence],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        conn.execute(
            "UPDATE witnesses SET valid = ?2, verified_at = ?3, details_json = ?4 WHERE id = ?1",
            params![id, valid, valid.map(|_| now), details.to_string()],
        )?;
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO witnesses(id, ledger_seq, kind, evidence_ref, verified_at, valid, details_json) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![crate::ids::new_id("wit"), seq, kind, evidence, valid.map(|_| now), valid, details.to_string()],
    )?;
    Ok(true)
}

/// The state of an entry's day block: `open`, `sealed` or `stamped`.
pub fn block_state(conn: &Connection, seq: i64) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT day, status FROM blocks WHERE first_seq <= ?1 AND (last_seq IS NULL OR last_seq >= ?1)
              ORDER BY first_seq DESC LIMIT 1",
            [seq],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// The score of an entry and the list behind it (for the hover).
pub fn score(conn: &Connection, seq: i64) -> Result<(i64, Vec<Value>)> {
    let state = block_state(conn, seq)?;
    let base = match state.as_ref().map(|s| s.1.as_str()) {
        Some("stamped") => 2,
        Some("sealed") => 1,
        _ => 0,
    };
    let mut list = Vec::new();
    if let Some((day, status)) = &state {
        if status == "stamped" {
            let service: Option<String> = conn
                .query_row(
                    "SELECT timestamp_service FROM blocks WHERE day = ?1",
                    [day],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            list.push(json!({"kind": "public_timestamp", "valid": true, "evidence": format!("block {day}"), "service": service}));
        }
    }
    let mut st = conn.prepare(
        "SELECT kind, evidence_ref, valid, verified_at, details_json FROM witnesses WHERE ledger_seq = ?1 ORDER BY kind, id",
    )?;
    let rows: Vec<(String, String, Option<i64>, Option<i64>, Option<String>)> = st
        .query_map([seq], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut kinds: Vec<String> = Vec::new();
    for (kind, ev, valid, at, details) in rows {
        if valid == Some(1) && kind != "public_timestamp" && !kinds.contains(&kind) {
            kinds.push(kind.clone());
        }
        list.push(json!({
            "kind": kind, "evidence": ev, "valid": valid.map(|v| v == 1), "verified_at": at,
            "details": details.and_then(|d| serde_json::from_str::<Value>(&d).ok()),
        }));
    }
    let top = kinds.iter().any(|k| TOP_KINDS.contains(&k.as_str()));
    let s = if base < 2 {
        base
    } else {
        match kinds.len() {
            0 => 2,
            1 => 3,
            2 => 4,
            _ if top => 5,
            _ => 4,
        }
    };
    Ok((s, list))
}

/// Compute and store the score of an entry.
pub fn compute(conn: &Connection, seq: i64, now: i64) -> Result<i64> {
    let (s, _) = score(conn, seq)?;
    conn.execute(
        "INSERT INTO corroboration(ledger_seq, score, computed_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(ledger_seq) DO UPDATE SET score = excluded.score, computed_at = excluded.computed_at",
        params![seq, s, now],
    )?;
    Ok(s)
}

/// Recompute the scores of every record entry. Returns how many.
pub fn compute_all(conn: &Connection, now: i64) -> Result<usize> {
    let seqs: Vec<i64> = conn
        .prepare("SELECT seq FROM ledger_entries WHERE record_id IS NOT NULL ORDER BY seq")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    for s in &seqs {
        compute(conn, *s, now)?;
    }
    Ok(seqs.len())
}

/// Records whose entry reaches at least `min` (a license that asks for a minimum, 17 B3 / 11).
pub fn at_least(conn: &Connection, records: &[String], min: i64) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for r in records {
        let seq: Option<i64> = conn
            .query_row("SELECT ledger_seq FROM records WHERE id = ?1", [r], |x| {
                x.get(0)
            })
            .optional()?
            .flatten();
        if let Some(seq) = seq {
            if score(conn, seq)?.0 >= min {
                out.push(r.clone());
            }
        }
    }
    Ok(out)
}

/// Register a trusted person's Ed25519 key (hex), verified once in person or over a channel.
pub fn add_person(
    conn: &Connection,
    name: &str,
    public_hex: &str,
    via: &str,
    now: i64,
) -> Result<String> {
    let pk = hex::decode(public_hex.trim()).map_err(|_| Error::Invalid("key: hex".into()))?;
    if pk.len() != 32 {
        return Err(Error::Invalid("key: 32 bytes".into()));
    }
    let id = crate::ids::new_id("wpp");
    conn.execute(
        "INSERT INTO witness_people(id, display_name, public_key, verified_via, added_at) VALUES (?1,?2,?3,?4,?5)",
        params![id, name, hex::encode(&pk), via, now],
    )?;
    Ok(id)
}

/// A person's co-signature over an entry's hash, checked against the key registered for them.
/// Returns whether it is valid (an invalid one is kept as `valid = 0`).
pub fn cosign(conn: &Connection, seq: i64, person: &str, sig_hex: &str, now: i64) -> Result<bool> {
    let (pk, name): (String, String) = conn
        .query_row(
            "SELECT public_key, display_name FROM witness_people WHERE id = ?1",
            [person],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| Error::NotFound(format!("witness {person}")))?;
    let hash: Vec<u8> = conn
        .query_row(
            "SELECT entry_hash FROM ledger_entries WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .map_err(|_| Error::NotFound(format!("entry {seq}")))?;
    let sig = hex::decode(sig_hex.trim()).unwrap_or_default();
    let pkb = hex::decode(&pk).unwrap_or_default();
    let ok = cortex_verify::witness::ed25519::verify(&pkb, &hash, &sig).is_ok();
    add(
        conn,
        seq,
        "person_signature",
        &format!("{person}:{sig_hex}"),
        Some(i64::from(ok)),
        &json!({"person": name, "key": pk, "signed": hex::encode(&hash)}),
        now,
    )?;
    Ok(ok)
}

/// Other witnesses found in the record itself: another own device that has the same entry
/// (`second_device`), a provider's export next to the live capture (`provider_export`; a differing
/// text goes to the Inbox). Returns `(witnesses written, differences)`.
pub fn collect(conn: &Connection, now: i64) -> Result<(usize, usize)> {
    let mut written = 0;
    let mut st = conn.prepare(
        "SELECT r.ledger_seq, e.device_id, e.seq FROM ledger_remote_entries e JOIN records r ON r.id = e.record_id
          WHERE r.ledger_seq IS NOT NULL",
    )?;
    let rows: Vec<(i64, String, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (seq, dev, rseq) in rows {
        if add(
            conn,
            seq,
            "second_device",
            &format!("{dev}#{rseq}"),
            Some(1),
            &json!({"device": dev, "seq": rseq}),
            now,
        )? {
            written += 1;
        }
    }
    // live capture and an export of the same family, same message id
    let mut st = conn.prepare(
        "SELECT l.id, l.ledger_seq, l.text_fp, x.id, x.text_fp, sx.kind
           FROM records l JOIN sources sl ON sl.id = l.source_id JOIN source_kinds kl ON kl.kind = sl.kind
           JOIN records x ON x.id <> l.id AND (x.version_of = l.id OR
                (x.external_id = l.external_id AND x.conversation_id IS l.conversation_id))
           JOIN sources sx ON sx.id = x.source_id JOIN source_kinds kx ON kx.kind = sx.kind
          WHERE kl.live = 1 AND kx.live = 0 AND kl.family = kx.family AND l.external_id IS NOT NULL
            AND l.ledger_seq IS NOT NULL",
    )?;
    let rows: Vec<(String, i64, Vec<u8>, String, Vec<u8>, String)> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut diffs = 0;
    for (live, seq, lfp, export, xfp, kind) in rows {
        let same = lfp == xfp;
        if add(
            conn,
            seq,
            "provider_export",
            &format!("{kind}:{export}"),
            Some(i64::from(same)),
            &json!({"export_record": export, "same_text": same}),
            now,
        )? {
            written += 1;
        }
        if !same {
            diffs += 1;
            let payload = json!({"live": live, "export": export, "source": kind,
                                 "message": "The provider's export differs from what was captured live."});
            crate::inbox::add(
                conn,
                &crate::inbox::NewItem::about("export_differs", "record", &live, &payload),
                now,
            )?;
        }
    }
    Ok((written, diffs))
}

/// The nightly consistency checks (17 B2). Must run in a write transaction.
pub fn nightly(conn: &Connection, ledger: &Ledger<'_>) -> Result<Value> {
    let now = ledger.clock.now_ms();
    // claimed after sealed
    let late: Vec<String> = conn
        .prepare("SELECT id FROM records WHERE claimed_at IS NOT NULL AND claimed_at > sealed_at ORDER BY num LIMIT 100")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    // the clock against reference times
    let mut warnings = Vec::new();
    let checks: Vec<(i64, i64, i64, String)> = conn
        .prepare("SELECT id, local_ms, reference_ms, source FROM clock_checks WHERE warned_seq IS NULL ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (id, local, reference, source) in checks {
        let drift = local - reference;
        if drift.abs() > CLOCK_TOLERANCE_MS {
            let a = ledger.append(
                conn,
                &AppendRequest::system(
                    "clock_skew",
                    &[
                        ("event", "clock_drift_warning".to_string()),
                        ("drift_seconds", (drift / 1000).to_string()),
                        ("reference", source.clone()),
                        ("local_time", crate::clock::rfc3339_ms(local)),
                    ],
                ),
            )?;
            conn.execute(
                "UPDATE clock_checks SET warned_seq = ?2 WHERE id = ?1",
                params![id, i64::try_from(a.seq).unwrap_or(0)],
            )?;
            warnings
                .push(json!({"drift_seconds": drift / 1000, "reference": source, "seq": a.seq}));
        } else {
            conn.execute("UPDATE clock_checks SET warned_seq = 0 WHERE id = ?1", [id])?;
        }
    }
    // same text, contradicting times (more than a day apart, two sources)
    let dupes: Vec<(String, String, i64, i64)> = conn
        .prepare(
            "SELECT a.id, b.id, a.created_at, b.created_at FROM records a JOIN records b
               ON b.text_fp = a.text_fp AND b.num > a.num AND b.source_id <> a.source_id
              WHERE a.is_current = 1 AND b.is_current = 1 AND a.char_count >= 40
                AND abs(a.created_at - b.created_at) > 86400000 LIMIT 100",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (a, b, ta, tb) in &dupes {
        let key = format!("{a}|{b}");
        let payload = json!({"records": [a, b], "times": [ta, tb],
                             "message": "The same text carries two dates more than a day apart."});
        crate::inbox::add(
            conn,
            &crate::inbox::NewItem {
                kind: "duplicate_times",
                object_type: Some("record"),
                object_id: Some(a),
                key: Some(&key),
                payload: &payload,
                priority: 1,
                dedupe: crate::inbox::Dedupe::Ever,
            },
            now,
        )?;
    }
    // switched-on sources that went silent without a gap
    let silent: Vec<Value> = conn
        .prepare(
            "SELECT p.source_kind, (SELECT max(last_import_at) FROM sources s WHERE s.kind = p.source_kind)
               FROM activity_sources_policy p WHERE p.enabled = 1
                AND NOT EXISTS (SELECT 1 FROM activity_gaps g WHERE g.source_kind = p.source_kind AND g.ended_at IS NULL)",
        )?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)))?
        .filter_map(std::result::Result::ok)
        .filter(|(_, last)| last.is_some_and(|l| now - l > SILENT_AFTER_MS))
        .map(|(k, last)| json!({"source": k, "last_read_at": last}))
        .collect();
    let (written, diffs) = collect(conn, now)?;
    let scored = compute_all(conn, now)?;
    Ok(json!({
        "claimed_after_sealed": late, "clock_warnings": warnings, "duplicate_times": dupes.len(),
        "silent_sources": silent, "witnesses_written": written, "export_differences": diffs, "scored": scored,
    }))
}

/// The witness part of one entry's proof package (17 B1, B3; 17 test 9): `witnesses/witnesses.json`
/// and the archived evidence a person can check without CORTEX — the exact bytes of a signed mail
/// (`witnesses/<sha256>.eml`) with the DKIM key record archived for it, a trusted person's
/// co-signature with the key it was checked against. Local paths and repository folders stay out.
/// Empty when the entry has no witness of its own (the public time stamp is the block's part).
pub fn for_proof(conn: &Connection, seq: i64) -> Result<Vec<(String, Vec<u8>)>> {
    let rows: Vec<(String, String, Option<i64>, Option<i64>, Option<String>)> = conn
        .prepare(
            "SELECT kind, evidence_ref, valid, verified_at, details_json FROM witnesses
              WHERE ledger_seq = ?1 ORDER BY kind, id",
        )?
        .query_map([seq], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut list = Vec::new();
    let mut used_keys: Vec<(String, String)> = Vec::new();
    for (kind, ev, valid, at, details) in rows {
        let details: Value = details
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or(Value::Null);
        let mut w = json!({"kind": kind, "valid": valid.map(|v| v == 1), "verified_at": at, "details": details});
        match kind.as_str() {
            "dkim" => {
                if let (Some(d), Some(s)) =
                    (details["domain"].as_str(), details["selector"].as_str())
                {
                    if !used_keys.iter().any(|(a, b)| a == d && b == s) {
                        used_keys.push((d.to_string(), s.to_string()));
                    }
                }
                // the archived mail (a path ending in .eml); `sha256:…` means it was not kept
                let path = std::path::Path::new(&ev);
                if ev.ends_with(".eml") {
                    if let Ok(bytes) = std::fs::read(path) {
                        let name = format!(
                            "witnesses/{}.eml",
                            hex::encode(cortex_verify::hash::sha256(&bytes))
                        );
                        w["file"] = json!(name);
                        if !files.iter().any(|(n, _)| *n == name) {
                            files.push((name, bytes));
                        }
                    }
                }
            }
            "person_signature" => {
                // evidence `<person id>:<signature hex>`
                if let Some((_, sig)) = ev.split_once(':') {
                    w["signature"] = json!(sig);
                }
            }
            _ => {}
        }
        list.push(w);
    }
    let mut keys = Vec::new();
    for (d, s) in &used_keys {
        let k: Option<(String, i64)> = conn
            .query_row(
                "SELECT txt, fetched_at FROM dkim_keys WHERE domain = ?1 AND selector = ?2 ORDER BY fetched_at DESC LIMIT 1",
                params![d, s],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((txt, at)) = k {
            keys.push(json!({"domain": d, "selector": s, "txt": txt, "fetched_at": at}));
        }
    }
    let (score, _) = score(conn, seq)?;
    let doc = json!({
        "format": "cortex-witnesses", "version": 1, "seq": seq, "score": score,
        "witnesses": list, "dkim_keys": keys,
    });
    files.insert(
        0,
        (
            "witnesses/witnesses.json".into(),
            serde_json::to_vec_pretty(&doc)?,
        ),
    );
    Ok(files)
}

/// The witness files for a proof package (17 B3): `witnesses/witnesses.json` with every witness of
/// the entries, plus the archived evidence files (e.g. the exact bytes of a signed mail), so a
/// person without CORTEX can check them.
pub fn bundle(conn: &Connection, seqs: &[i64]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut all = Vec::new();
    for seq in seqs {
        let (s, list) = score(conn, *seq)?;
        for w in &list {
            if let Some(p) = w["evidence"].as_str().filter(|p| p.ends_with(".eml")) {
                if let Ok(bytes) = std::fs::read(p) {
                    let name = std::path::Path::new(p)
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    out.push((format!("witnesses/{name}"), bytes));
                }
            }
        }
        let keys: Vec<Value> = conn
            .prepare("SELECT domain, selector, txt, fetched_at FROM dkim_keys ORDER BY domain, selector, fetched_at")?
            .query_map([], |r| Ok(json!({"domain": r.get::<_, String>(0)?, "selector": r.get::<_, String>(1)?,
                                         "txt": r.get::<_, String>(2)?, "fetched_at": r.get::<_, i64>(3)?})))?
            .collect::<std::result::Result<_, _>>()?;
        all.push(json!({"seq": seq, "score": s, "witnesses": list, "dkim_keys": keys}));
    }
    out.insert(
        0,
        (
            "witnesses/witnesses.json".into(),
            serde_json::to_vec_pretty(&json!({"entries": all}))?,
        ),
    );
    Ok(out)
}
