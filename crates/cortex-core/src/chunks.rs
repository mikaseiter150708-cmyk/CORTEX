//! Chunks of records in the store (04 S10, job `chunk`, priority 40): every current, visible record
//! without chunks gets them by the rules of 04 §5. Chunk rows of records keep no text of their own — it is
//! `substr(records.text, start_char + 1, end_char - start_char)`. Records too short to embed get one chunk
//! with `embed_status = 'skipped'`; all others wait as `pending` for the embedding job.
use crate::ids::new_id;
use crate::ingest::chunk::{chunk, Tokens};
use crate::Result;
use rusqlite::{params, Connection};

/// Counters of one run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct ChunkStats {
    /// Records that got chunks in this run.
    pub records: u64,
    /// Chunk rows written.
    pub chunks: u64,
    /// Chunks marked too short to embed.
    pub skipped_short: u64,
    /// Records still without chunks after the run (more work for the next batch).
    pub remaining: u64,
}

/// Write the chunks of one record. Returns how many rows were written; a record that already has chunks
/// is left alone (0).
pub fn chunk_record(
    conn: &Connection,
    record_id: &str,
    text: &str,
    space_id: Option<&str>,
    tok: &dyn Tokens,
) -> Result<(u64, u64)> {
    let has: i64 = conn.query_row(
        "SELECT count(*) FROM chunks WHERE record_id = ?1",
        [record_id],
        |r| r.get(0),
    )?;
    if has > 0 {
        return Ok((0, 0));
    }
    let mut written = 0;
    let mut short = 0;
    for c in chunk(text, tok) {
        conn.execute(
            "INSERT INTO chunks(id, owner_type, owner_id, record_id, idx, start_char, end_char, token_count, \
             embed_status, space_id) VALUES (?1, 'record', ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                new_id("chk"),
                record_id,
                c.idx,
                i64::try_from(c.start_char).unwrap_or(i64::MAX),
                i64::try_from(c.end_char).unwrap_or(i64::MAX),
                i64::try_from(c.token_count).unwrap_or(i64::MAX),
                if c.skipped_short { "skipped" } else { "pending" },
                space_id,
            ],
        )?;
        written += 1;
        if c.skipped_short {
            short += 1;
        }
    }
    Ok((written, short))
}

/// Chunk up to `limit` current, visible records that have no chunks yet (oldest first), in one
/// transaction. Call again while `remaining > 0`.
pub fn chunk_pending(conn: &Connection, tok: &dyn Tokens, limit: usize) -> Result<ChunkStats> {
    let mut stats = ChunkStats::default();
    let rows: Vec<(String, String, Option<String>)> = {
        let mut st = conn.prepare(
            "SELECT r.id, r.text, r.space_id FROM records r \
              WHERE r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
                AND NOT EXISTS (SELECT 1 FROM chunks c WHERE c.record_id = r.id) \
              ORDER BY r.num LIMIT ?1",
        )?;
        let it = st.query_map([i64::try_from(limit).unwrap_or(i64::MAX)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        it.collect::<std::result::Result<_, _>>()?
    };
    let tx = conn.unchecked_transaction()?;
    for (id, text, space) in &rows {
        let (n, short) = chunk_record(&tx, id, text, space.as_deref(), tok)?;
        if n > 0 {
            stats.records += 1;
            stats.chunks += n;
            stats.skipped_short += short;
        }
    }
    tx.commit()?;
    let left: i64 = conn.query_row(
        "SELECT count(*) FROM records r WHERE r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
           AND NOT EXISTS (SELECT 1 FROM chunks c WHERE c.record_id = r.id)",
        [],
        |r| r.get(0),
    )?;
    stats.remaining = u64::try_from(left).unwrap_or(0);
    Ok(stats)
}
