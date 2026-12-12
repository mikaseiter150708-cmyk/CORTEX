//! Re-exports (04 §6.4): "the newest version counts, the older one stays as a version".
//!
//! An export that brings a conversation in again leaves a dated layer in `conversation_versions`
//! (title, message count, fingerprint, what was new, changed and gone). Messages that are no longer
//! in the export are **not** deleted: they are part of the record and only get the note
//! `meta.absent_since_export`. The same holds for whole conversations.
//!
//! Only kinds that always export a whole account can say that something is gone
//! ([`FULL_ACCOUNT_KINDS`]): a Takeout with a narrower date range, or a folder, proves nothing
//! about what is missing from it.
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// Kinds whose export is always the whole account, so absence means "removed at the source".
pub const FULL_ACCOUNT_KINDS: &[&str] = &["claude_export", "chatgpt_export"];

/// From this share of already known conversations on an export counts as a newer copy.
pub const RE_EXPORT_SHARE: f64 = 0.5;

/// `conversations.fp` (04 §6.1): SHA-256 over the sorted first 20 `text_fp` of the active messages
/// and their number.
pub fn conversation_fp(conn: &Connection, conv_id: &str) -> Result<[u8; 32]> {
    let mut st = conn.prepare_cached(
        "SELECT text_fp FROM records
          WHERE conversation_id = ?1 AND is_current = 1 AND coalesce(branch, '') <> 'alternate'
            AND text_fp IS NOT NULL
          ORDER BY position, num LIMIT 20",
    )?;
    let mut fps: Vec<Vec<u8>> = st
        .query_map([conv_id], |r| r.get::<_, Vec<u8>>(0))?
        .collect::<std::result::Result<_, _>>()?;
    fps.sort();
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM records
          WHERE conversation_id = ?1 AND is_current = 1 AND coalesce(branch, '') <> 'alternate'",
        [conv_id],
        |r| r.get(0),
    )?;
    let mut h = Sha256::new();
    for fp in &fps {
        h.update(fp);
    }
    h.update(n.to_be_bytes());
    Ok(h.finalize().into())
}

/// Id of the conversation with this key (`<family>:<external id>`), if it is in the record.
pub fn conversation_id(conn: &Connection, conv_key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM conversations WHERE conv_key = ?1",
            [conv_key],
            |r| r.get(0),
        )
        .optional()?)
}

/// What one export did to one conversation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Layer {
    /// Number of the layer written, `None` when the export changed nothing.
    pub version: Option<i64>,
    /// Messages that were in the record but are not in this export any more.
    pub absent: u64,
}

/// One export of one conversation, after its messages went through the pipeline.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    /// The conversation.
    pub conv_id: &'a str,
    /// Source the export came in through.
    pub source_id: &'a str,
    /// Kind of that source.
    pub source_kind: &'a str,
    /// The import job, if one drives this.
    pub job_id: Option<&'a str>,
    /// Title as this export has it (already redacted by the pipeline).
    pub title: Option<&'a str>,
    /// `records.external_id` of every message of the export (`<message id>#<part>`).
    pub external_ids: &'a HashSet<String>,
    /// Time of the newest message of this conversation in the export. Only messages up to this
    /// time can be judged gone: an older export imported after a newer one lacks the later
    /// messages without anything having been removed. `None`: nothing is judged.
    pub latest_ms: Option<i64>,
    /// Messages stored as new.
    pub new: u64,
    /// Messages stored as a new version of a known one.
    pub changed: u64,
}

/// Write the layer for one export of one conversation and mark messages that are gone.
///
/// A layer is written for the first import and for every later one that differs (new, changed or
/// absent messages, another title, another fingerprint). An unchanged copy adds nothing, so
/// importing the same file twice leaves no trace beyond the first time.
pub fn note_export(tx: &Connection, seen: &Seen<'_>, now: i64) -> Result<Layer> {
    let mark = seen.job_id.unwrap_or("import");
    let mut absent = 0u64;
    if let (true, Some(latest)) = (
        FULL_ACCOUNT_KINDS.contains(&seen.source_kind),
        seen.latest_ms,
    ) {
        let mut st = tx.prepare_cached(
            "SELECT r.id, r.external_id FROM records r JOIN sources s ON s.id = r.source_id
              WHERE r.conversation_id = ?1 AND r.is_current = 1 AND s.kind = ?2
                AND r.external_id IS NOT NULL
                AND coalesce(r.claimed_at, r.sealed_at) <= ?3
                AND json_extract(r.meta, '$.absent_since_export') IS NULL",
        )?;
        let gone: Vec<String> = st
            .query_map(params![seen.conv_id, seen.source_kind, latest], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .filter_map(std::result::Result::ok)
            .filter(|(_, ext)| !seen.external_ids.contains(ext))
            .map(|(id, _)| id)
            .collect();
        for id in &gone {
            tx.execute(
                "UPDATE records SET meta = json_set(meta, '$.absent_since_export', ?2) WHERE id = ?1",
                params![id, mark],
            )?;
        }
        absent = u64::try_from(gone.len()).unwrap_or(u64::MAX);
    }
    let fp = conversation_fp(tx, seen.conv_id)?;
    let last: Option<(i64, Option<String>, Vec<u8>)> = tx
        .query_row(
            "SELECT version, title, fp FROM conversation_versions
              WHERE conversation_id = ?1 ORDER BY version DESC LIMIT 1",
            [seen.conv_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let differs = match &last {
        None => true,
        Some((_, title, old_fp)) => {
            seen.new + seen.changed + absent > 0
                || old_fp.as_slice() != fp.as_slice()
                || (seen.title.is_some() && title.as_deref() != seen.title)
        }
    };
    if !differs {
        return Ok(Layer {
            version: None,
            absent,
        });
    }
    let version = last.map_or(1, |l| l.0 + 1);
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM records WHERE conversation_id = ?1 AND is_current = 1",
        [seen.conv_id],
        |r| r.get(0),
    )?;
    let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    tx.execute(
        "INSERT INTO conversation_versions(conversation_id, version, source_id, job_id, title, message_count,
                                           fp, new_count, changed_count, absent_count, imported_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            seen.conv_id,
            version,
            seen.source_id,
            seen.job_id,
            seen.title,
            count,
            fp.as_slice(),
            n(seen.new),
            n(seen.changed),
            n(absent),
            now
        ],
    )?;
    tx.execute(
        "UPDATE conversations SET fp = ?2, latest_version = ?3 WHERE id = ?1",
        params![seen.conv_id, fp.as_slice(), version],
    )?;
    Ok(Layer {
        version: Some(version),
        absent,
    })
}

/// Mark the conversations of a whole-account kind that a newer copy of the export does not contain
/// any more. Only conversations that ended before the newest message of the export are judged
/// (`latest_ms`); later ones cannot be in it. Nothing is deleted. Returns how many were marked.
pub fn mark_absent_conversations<S: std::hash::BuildHasher>(
    tx: &Connection,
    source_kind: &str,
    conv_keys_in_export: &HashSet<String, S>,
    latest_ms: Option<i64>,
    job_id: Option<&str>,
) -> Result<u64> {
    let (true, Some(latest)) = (FULL_ACCOUNT_KINDS.contains(&source_kind), latest_ms) else {
        return Ok(0);
    };
    let mut st = tx.prepare(
        "SELECT c.id, c.conv_key FROM conversations c JOIN sources s ON s.id = c.source_id
          WHERE s.kind = ?1 AND c.ended_at <= ?2
            AND json_extract(c.meta, '$.absent_since_export') IS NULL",
    )?;
    let gone: Vec<String> = st
        .query_map(params![source_kind, latest], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .filter_map(std::result::Result::ok)
        .filter(|(_, key)| !conv_keys_in_export.contains(key))
        .map(|(id, _)| id)
        .collect();
    for id in &gone {
        tx.execute(
            "UPDATE conversations SET meta = json_set(meta, '$.absent_since_export', ?2) WHERE id = ?1",
            params![id, job_id.unwrap_or("import")],
        )?;
    }
    Ok(u64::try_from(gone.len()).unwrap_or(u64::MAX))
}
