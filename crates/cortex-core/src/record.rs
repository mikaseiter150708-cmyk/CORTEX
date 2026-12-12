//! Writing a record and its ledger entry in one transaction (04 §S8–S9, 06 §1.8): the slot is
//! reserved first so the record row carries its final `ledger_seq` and `sealed_at`.

use crate::db::Cached;
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::{AppendRequest, Appended, Ledger};
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// A record ready to be sealed (text already normalized and redacted).
#[derive(Debug, Clone, Default)]
pub struct NewRecord {
    /// `src_…`
    pub source_id: String,
    /// Source kind (`claude_code`, `manual`, …) for the envelope and the dedupe hash.
    pub source_kind: String,
    /// Per-source dedupe key (04 §6.1).
    pub dedupe_key: String,
    /// `conv_…`
    pub conversation_id: Option<String>,
    /// Message id of the source.
    pub external_id: Option<String>,
    /// Position in the conversation.
    pub position: i64,
    /// `user` | `assistant` | `machine` | `other`.
    pub speaker: String,
    /// Model, tool or person name.
    pub speaker_name: Option<String>,
    /// `human` | `machine` | `quoted`.
    pub author: String,
    /// Actor for machine records (`import:claude_code`, `agent:claude-code`).
    pub actor: Option<String>,
    /// Rule-based kind.
    pub kind: Option<String>,
    /// Final text (normalized, redacted).
    pub text: String,
    /// Text before redaction, for `text_fp` (04 §6.1).
    pub text_for_fp: String,
    /// Date claimed by the source, ms (`None` for live capture within 5 min).
    pub claimed_at_ms: Option<i64>,
    /// Captured live while it happened.
    pub live: bool,
    /// Replaced secrets.
    pub redacted: bool,
    /// Reaction known at sealing time with confidence ≥ 0.8 (also sealed).
    pub reaction: Option<(String, f64, String)>,
    /// Earlier version (`NewVersion`, ledger `amend`).
    pub version_of: Option<(String, u64, i64)>,
    /// `records.meta`
    pub meta: serde_json::Value,
    /// Hidden (exclusion `hide`).
    pub hidden_reason: Option<String>,
}

/// `records.hash = SHA-256(source_kind ‖ "|" ‖ dedupe_key)`.
#[must_use]
pub fn record_hash(source_kind: &str, dedupe_key: &str) -> [u8; 32] {
    Sha256::digest(format!("{source_kind}|{dedupe_key}").as_bytes()).into()
}

/// `text_fp`: first 16 bytes of SHA-256 over the lowercased, whitespace-collapsed text.
#[must_use]
pub fn text_fp(text: &str) -> [u8; 16] {
    let collapsed = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let h = Sha256::digest(collapsed.as_bytes());
    let mut o = [0u8; 16];
    o.copy_from_slice(&h[..16]);
    o
}

/// Local calendar facts of an instant in the device zone (03 §3.1).
pub(crate) fn local_facts(ms: i64) -> (i64, String, i64, i64) {
    let tz = jiff::tz::TimeZone::system();
    let Ok(ts) = jiff::Timestamp::from_millisecond(ms) else {
        return (0, "1970-01-01".into(), 0, 4);
    };
    let off = i64::from(tz.to_offset(ts).seconds()) / 60;
    let dt = tz.to_datetime(ts);
    (
        off,
        dt.date().to_string(),
        i64::from(dt.hour()),
        i64::from(dt.weekday().to_monday_one_offset()),
    )
}

/// Does a record with this dedupe hash exist? (04 §6.3 first branch)
pub fn exists(conn: &Connection, hash: &[u8; 32]) -> Result<Option<String>> {
    Ok(conn
        .row_cached(
            "SELECT id FROM records WHERE hash = ?1",
            [hash.as_slice()],
            |r| r.get(0),
        )
        .optional()?)
}

/// Write the record row and seal it. Must run inside `BEGIN IMMEDIATE`.
#[allow(
    clippy::too_many_lines,
    reason = "one INSERT with all record columns, then the seal"
)]
pub fn write_record(
    conn: &Connection,
    ledger: &Ledger<'_>,
    r: &NewRecord,
) -> Result<(String, Appended)> {
    let hash = record_hash(&r.source_kind, &r.dedupe_key);
    if exists(conn, &hash)?.is_some() {
        return Err(Error::Invalid("duplicate record".into()));
    }
    if let Some((_, seq, _)) = &r.version_of {
        let succ: i64 = conn.row_cached(
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend' AND refers_to_seq = ?1",
            [i64::try_from(*seq).unwrap_or(0)],
            |row| row.get(0),
        )?;
        if succ > 0 {
            return Err(crate::ledger::LedgerError::NotLatestVersion(*seq).into());
        }
    }
    let slot = ledger.reserve(conn)?;
    let sealed = slot.sealed_at_ms;
    // 06 §1.1: a source date less than 5 minutes before sealing counts as live capture.
    let claimed = r
        .claimed_at_ms
        .filter(|c| sealed - *c >= 300_000 || *c > sealed);
    let verified = r.live
        && r.claimed_at_ms
            .is_none_or(|c| (sealed - c).abs() <= 300_000);
    let created = claimed.unwrap_or(sealed);
    let (tz_min, day, hour, weekday) = local_facts(created);
    let id = new_id("rec");
    let (reaction, reaction_conf, reaction_by) = match &r.reaction {
        Some((x, c, by)) => (Some(x.clone()), Some(*c), Some(by.clone())),
        None => (None, None, None),
    };
    let (version_of, version_no, refers) = match &r.version_of {
        Some((rid, seq, no)) => (Some(rid.clone()), no + 1, Some(*seq)),
        None => (None, 1, None),
    };
    if let Some(v) = &version_of {
        conn.exec_cached("UPDATE records SET is_current = 0 WHERE id = ?1", [v])?;
    }
    conn.exec_cached(
        "INSERT INTO records(id, conversation_id, source_id, external_id, position, speaker, speaker_name, author, kind,
           text, claimed_at, sealed_at, created_at, created_tz_min, tz_source, local_day, hour, weekday, verified,
           token_count, char_count, hash, text_fp, redacted, hidden, hidden_reason, version_of, version_no,
           reaction, reaction_conf, reaction_by, ledger_seq, meta)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,'device',?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32)",
        params![
            id,
            r.conversation_id,
            r.source_id,
            r.external_id,
            r.position,
            r.speaker,
            r.speaker_name,
            r.author,
            r.kind,
            r.text,
            claimed,
            sealed,
            created,
            tz_min,
            day,
            hour,
            weekday,
            i64::from(verified),
            i64::try_from(r.text.chars().count().div_ceil(4)).unwrap_or(i64::MAX),
            i64::try_from(r.text.chars().count()).unwrap_or(i64::MAX),
            hash.as_slice(),
            text_fp(&r.text_for_fp).as_slice(),
            i64::from(r.redacted),
            i64::from(r.hidden_reason.is_some()),
            r.hidden_reason,
            version_of,
            version_no,
            reaction,
            reaction_conf,
            reaction_by,
            i64::try_from(slot.seq).unwrap_or(i64::MAX),
            r.meta.to_string(),
        ],
    )?;
    // the echo rule (spec 25 §6, 04 §7.2): a `<cortex_memory>` block in the person's message is
    // machine output that came back; every importer and the extension meet here
    if r.speaker == "user" {
        crate::echo::store_spans(conn, &id, &r.text)?;
    }
    let mut env = Envelope::record(&r.text, &r.speaker);
    env.kind.clone_from(&r.kind);
    env.source_kind = Some(r.source_kind.clone());
    if r.author == "machine" {
        env.client.clone_from(&r.actor);
    }
    if let Some((_, seq, _)) = &r.version_of {
        let target: String = conn.row_cached(
            "SELECT entry_id FROM ledger_entries WHERE seq = ?1",
            [i64::try_from(*seq).unwrap_or(0)],
            |row| row.get(0),
        )?;
        env.target_entry_id = Some(target);
    }
    let sealed_reaction = r
        .reaction
        .as_ref()
        .filter(|(_, c, _)| *c >= 0.8)
        .map(|(x, _, _)| x.clone());
    let req = AppendRequest {
        envelope: env,
        op: if refers.is_some() {
            "amend".into()
        } else {
            "add".into()
        },
        author: r.author.clone(),
        actor: r.actor.clone(),
        record_id: Some(id.clone()),
        object_id: None,
        refers_to_seq: refers,
        reaction: sealed_reaction,
        claimed_at_ms: claimed,
        payload_json: None,
    };
    let a = ledger.write(conn, &slot, &req)?;
    Ok((id, a))
}

/// Create (or find) a source row.
pub fn ensure_source(
    conn: &Connection,
    kind: &str,
    label: &str,
    path: Option<&str>,
    now_ms: i64,
) -> Result<String> {
    if let Some(p) = path {
        if let Some(id) = conn
            .row_cached(
                "SELECT id FROM sources WHERE kind = ?1 AND path_or_url = ?2",
                params![kind, p],
                |r| r.get(0),
            )
            .optional()?
        {
            return Ok(id);
        }
    } else if let Some(id) = conn
        .row_cached(
            "SELECT id FROM sources WHERE kind = ?1 AND path_or_url IS NULL",
            [kind],
            |r| r.get(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let id = new_id("src");
    conn.exec_cached(
        "INSERT INTO sources(id, kind, label, path_or_url, status, created_at) VALUES (?1, ?2, ?3, ?4, 'active', ?5)",
        params![id, kind, label, path, now_ms],
    )?;
    Ok(id)
}
