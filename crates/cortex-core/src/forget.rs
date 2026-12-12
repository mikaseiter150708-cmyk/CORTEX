//! Forget (06 §1.1, §1.10, §1.11; 07 §4.3 `cortex forget`): an entry is destroyed for good while the
//! chain stays verifiable. For the entry and every version of it:
//! 1. a `tombstone` entry with reason `forget` is appended (`refers_to_seq` = the version's seq);
//! 2. inside the same transaction a row in `ledger_forget_permit` lets the triggers allow exactly the
//!    two changes Forget may make: the sealed envelope (`ledger_payloads`) is deleted and the entry's
//!    `salt` and `record_id` are cleared while `forgotten_at` / `forgotten_by_seq` are set
//!    (`claimed_at` stays: `entry_hash` binds it, 06 §1.10 clears only the salt);
//! 3. the record row goes (its chunks, vectors, search index rows, provenance and the other rows that
//!    hang on it go with it through `ON DELETE CASCADE` / `SET NULL`).
//!
//! What was derived from it: facts whose only evidence it was are retracted, lessons, preferences and
//! decisions archived; notes citing it are marked stale (written again without it). `content_hash`,
//! `entry_hash`, `sealed_at`, `author` and `op` stay, so every Merkle root and the chain verify as
//! before; without salt and envelope the content cannot be confirmed by guessing either.
//!
//! Forget is the person's own act (07 §4.3: no MCP tool); the service only offers it to the app and
//! an interactive terminal. [`preview`] lists the effects first, [`forget`] does it.

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::{AppendRequest, Ledger};
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// What forgetting an entry would remove (the list the person sees before saying yes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Effects {
    /// The entry (`rec_…`), the first version.
    pub record: String,
    /// Every version of it (the entry first), each with its ledger seq.
    pub versions: Vec<(String, u64)>,
    /// Chunks (and with them their vectors) that go.
    pub chunks: u64,
    /// Vectors of those chunks.
    pub embeddings: u64,
    /// Notes that cite it and will be written again without it.
    pub notes: u64,
    /// Facts, lessons, preferences and decisions whose only evidence it is.
    pub derived_only_evidence: u64,
    /// Other derived objects citing it (they lose this one piece of evidence).
    pub derived_citing: u64,
    /// Files kept for it (attachments) that are deleted.
    pub files: u64,
}

/// What [`forget`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Forgotten {
    /// The effects, as previewed.
    pub effects: Effects,
    /// `frg_…`
    pub forget_id: String,
    /// Seq of each tombstone written (one per version).
    pub tombstones: Vec<u64>,
}

/// Tables whose rows have a state for "no longer believed": (object type, table, that state).
const RETRACTABLE: [(&str, &str, &str); 4] = [
    ("fact", "facts", "retracted"),
    ("lesson", "lessons", "archived"),
    ("preference", "preferences", "archived"),
    ("decision", "decisions", "archived"),
];

fn count(conn: &Connection, sql: &str, ids: &str) -> Result<u64> {
    let n: i64 = conn.query_row(sql, [ids], |r| r.get(0))?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// The versions of the entry `id` (or of the entry `id` is a version of): (id, seq), oldest first.
fn versions(conn: &Connection, id: &str) -> Result<(String, Vec<(String, u64)>)> {
    let root: Option<String> = conn
        .query_row(
            "SELECT COALESCE(version_of, id) FROM records WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let root = root.ok_or_else(|| Error::NotFound(id.to_string()))?;
    let mut st = conn.prepare(
        "SELECT id, ledger_seq FROM records WHERE id = ?1 OR version_of = ?1 ORDER BY ledger_seq",
    )?;
    let rows = st.query_map([&root], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (rid, seq) = row?;
        let seq = seq.and_then(|s| u64::try_from(s).ok()).ok_or_else(|| {
            Error::Invalid(format!("{rid} has no ledger entry; nothing to forget"))
        })?;
        out.push((rid, seq));
    }
    Ok((root, out))
}

/// The effects of forgetting `id` (and its versions), without changing anything.
pub fn preview(conn: &Connection, id: &str) -> Result<Effects> {
    let (root, versions) = versions(conn, id)?;
    // the ids as a JSON array, for `IN (SELECT value FROM json_each(?1))`
    let ids = serde_json::to_string(&versions.iter().map(|v| &v.0).collect::<Vec<_>>())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let set = "(SELECT value FROM json_each(?1))";
    let chunks = count(
        conn,
        &format!("SELECT count(*) FROM chunks WHERE record_id IN {set}"),
        &ids,
    )?;
    let embeddings = count(
        conn,
        &format!(
            "SELECT count(*) FROM chunk_vectors v JOIN chunks c ON c.num = v.chunk_num WHERE c.record_id IN {set}"
        ),
        &ids,
    )?;
    let notes = count(
        conn,
        &format!(
            "SELECT count(DISTINCT object_id) FROM provenance WHERE object_type = 'note' AND record_id IN {set}"
        ),
        &ids,
    )?;
    let only = count(
        conn,
        &format!(
            "SELECT count(*) FROM (SELECT DISTINCT p.object_type, p.object_id FROM provenance p
               WHERE p.record_id IN {set} AND p.object_type IN ('fact','lesson','preference','decision')
                 AND NOT EXISTS (SELECT 1 FROM provenance q WHERE q.object_type = p.object_type
                       AND q.object_id = p.object_id AND q.record_id NOT IN {set}))"
        ),
        &ids,
    )?;
    let citing = count(
        conn,
        &format!(
            "SELECT count(*) FROM (SELECT DISTINCT object_type, object_id FROM provenance
               WHERE record_id IN {set} AND object_type <> 'note')"
        ),
        &ids,
    )?
    .saturating_sub(only);
    let files = count(
        conn,
        &format!("SELECT count(*) FROM files WHERE record_id IN {set}"),
        &ids,
    )
    .unwrap_or(0);
    Ok(Effects {
        record: root,
        versions,
        chunks,
        embeddings,
        notes,
        derived_only_evidence: only,
        derived_citing: citing,
        files,
    })
}

/// Forget `id` and all its versions. Must run inside `BEGIN IMMEDIATE`; the caller commits.
pub fn forget(conn: &Connection, ledger: &Ledger<'_>, id: &str, now: i64) -> Result<Forgotten> {
    let effects = preview(conn, id)?;
    let ids = serde_json::to_string(&effects.versions.iter().map(|v| &v.0).collect::<Vec<_>>())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let set = "(SELECT value FROM json_each(?1))";
    // derived objects first, while their provenance still names the entry
    for (ty, table, state) in RETRACTABLE {
        conn.execute(
            &format!(
                "UPDATE {table} SET status = '{state}' WHERE id IN (
                   SELECT p.object_id FROM provenance p
                    WHERE p.object_type = '{ty}' AND p.record_id IN {set}
                      AND NOT EXISTS (SELECT 1 FROM provenance q WHERE q.object_type = p.object_type
                            AND q.object_id = p.object_id AND q.record_id NOT IN {set}))"
            ),
            [&ids],
        )?;
    }
    conn.execute(
        &format!(
            "UPDATE notes SET stale = 1 WHERE id IN
               (SELECT object_id FROM provenance WHERE object_type = 'note' AND record_id IN {set})"
        ),
        [&ids],
    )?;
    let forget_id = new_id("frg");
    let mut tombstones = Vec::new();
    for (rid, seq) in &effects.versions {
        let seq_i = i64::try_from(*seq).unwrap_or(i64::MAX);
        let entry_id: String = conn.query_row(
            "SELECT entry_id FROM ledger_entries WHERE seq = ?1",
            [seq_i],
            |r| r.get(0),
        )?;
        // a tombstone carries no text (06 §1.4): its reason and target say everything
        let mut env = Envelope::system("forget", &[]);
        env.payload_type = "tombstone".into();
        env.text = String::new();
        env.target_entry_id = Some(entry_id);
        let t = ledger.append(
            conn,
            &AppendRequest {
                envelope: env,
                op: "tombstone".into(),
                author: "system".into(),
                actor: None,
                record_id: None,
                object_id: None,
                refers_to_seq: Some(*seq),
                reaction: None,
                claimed_at_ms: None,
                payload_json: Some(
                    serde_json::json!({"reason": "forget", "forget_id": forget_id}).to_string(),
                ),
            },
        )?;
        conn.execute(
            "INSERT INTO ledger_forget_permit(seq, forget_id, created_at) VALUES (?1, ?2, ?3)",
            params![seq_i, forget_id, now],
        )?;
        conn.execute("DELETE FROM ledger_payloads WHERE seq = ?1", [seq_i])?;
        conn.execute(
            "UPDATE ledger_entries SET salt = NULL, record_id = NULL, object_id = NULL,
                    object_version = NULL, payload_json = NULL,
                    forgotten_at = ?2, forgotten_by_seq = ?3
              WHERE seq = ?1",
            params![seq_i, now, i64::try_from(t.seq).unwrap_or(i64::MAX)],
        )?;
        conn.execute("DELETE FROM ledger_forget_permit WHERE seq = ?1", [seq_i])?;
        tombstones.push(t.seq);
        let _ = rid;
    }
    // newest version first: a version points at the one before it
    for (rid, _) in effects.versions.iter().rev() {
        conn.execute("DELETE FROM records WHERE id = ?1", [rid])?;
    }
    Ok(Forgotten {
        effects,
        forget_id,
        tombstones,
    })
}
