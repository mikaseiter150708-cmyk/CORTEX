//! The numbers of the CRT retro start (14 §4.2, test 16): the letter "Dear Archive, …" is written from
//! these and nothing else — entries that came into the record today, lessons learned today, and where
//! the seal stands (today's open block, the last closed block, the last check of the chain).

use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// A closed day block.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Block {
    /// `YYYY-MM-DD`.
    pub day: String,
    /// `sealed`, `stamped`, … (anything but `open`).
    pub status: String,
    /// Entries in it.
    pub entries: Option<i64>,
}

/// The day's numbers.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Day {
    /// Start of the person's day (UTC ms, from the app).
    pub from: i64,
    /// End of it (exclusive).
    pub to: i64,
    /// Entries sealed into the record in `[from, to)` (visible, current).
    pub new_entries: i64,
    /// Lessons created in `[from, to)`.
    pub new_lessons: i64,
    /// Entries in the whole record (visible, current).
    pub total_entries: i64,
    /// Active lessons in all.
    pub total_lessons: i64,
    /// Today's open block: its day and the ledger entries in it.
    pub open_block: Option<(String, i64)>,
    /// The newest closed block.
    pub last_block: Option<Block>,
    /// The newest check of the chain: result and when.
    pub last_verify: Option<(String, i64)>,
    /// Newest ledger position.
    pub head_seq: Option<i64>,
}

/// The numbers of `[from, to)`.
pub fn read(conn: &Connection, from: i64, to: i64) -> Result<Day> {
    let count =
        |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, params![from, to], |r| r.get(0))?) };
    let new_entries = count(
        "SELECT COUNT(*) FROM records WHERE is_current = 1 AND hidden = 0 \
           AND sealed_at >= ?1 AND sealed_at < ?2",
    )?;
    let new_lessons =
        count("SELECT COUNT(*) FROM lessons WHERE created_at >= ?1 AND created_at < ?2")?;
    let total_entries: i64 = conn.query_row(
        "SELECT COUNT(*) FROM records WHERE is_current = 1 AND hidden = 0",
        [],
        |r| r.get(0),
    )?;
    let total_lessons: i64 = conn.query_row(
        "SELECT COUNT(*) FROM lessons WHERE status = 'active'",
        [],
        |r| r.get(0),
    )?;
    let open_block = conn
        .query_row(
            "SELECT day, (SELECT COUNT(*) FROM ledger_entries WHERE seq >= first_seq) \
               FROM blocks WHERE status = 'open' ORDER BY day DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let last_block = conn
        .query_row(
            "SELECT day, status, entry_count FROM blocks WHERE status <> 'open' ORDER BY day DESC LIMIT 1",
            [],
            |r| {
                Ok(Block {
                    day: r.get(0)?,
                    status: r.get(1)?,
                    entries: r.get(2)?,
                })
            },
        )
        .optional()?;
    let last_verify = conn
        .query_row(
            "SELECT result, finished_at FROM ledger_verifications ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let head_seq: Option<i64> =
        conn.query_row("SELECT MAX(seq) FROM ledger_entries", [], |r| r.get(0))?;
    Ok(Day {
        from,
        to,
        new_entries,
        new_lessons,
        total_entries,
        total_lessons,
        open_block,
        last_block,
        last_verify,
        head_seq,
    })
}
