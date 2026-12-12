//! Running Claude Code imports: the backlog job (`import_source`, resumable from its checkpoint)
//! and the live tail of one file. Batches of at most 500 records; records, ledger entries, the
//! file cursor and the job checkpoint commit together (04 §S9 "Batch-Grenzen").

use super::claude_code::{self, Chunk};
use super::{store_batch, Capture, NormMessage, Stats};
use crate::clock::Clock;
use crate::db::Db;
use crate::error::Result;
use crate::jobs;
use crate::ledger::{AppendRequest, Ledger};
use crate::record;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

/// Records per transaction.
pub const BATCH: usize = 500;

/// Source row for the Claude Code folder.
pub fn claude_source(conn: &Connection, root: &Path, now: i64) -> Result<String> {
    record::ensure_source(
        conn,
        "claude_code",
        "Claude Code",
        Some(&root.to_string_lossy()),
        now,
    )
}

fn cursor(conn: &Connection, source: &str, file: &Path) -> Result<(u64, Option<i64>)> {
    let r: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT offset, inode FROM ingest_cursors WHERE source_id = ?1 AND locator = ?2",
            params![source, file.to_string_lossy()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(r.map_or((0, None), |(o, i)| (u64::try_from(o).unwrap_or(0), i)))
}

fn set_cursor(conn: &Connection, source: &str, file: &Path, offset: u64, now: i64) -> Result<()> {
    let m = std::fs::metadata(file).ok();
    conn.execute(
        "INSERT INTO ingest_cursors(source_id, locator, inode, offset, mtime_ms, size, last_scan_at) VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(source_id, locator) DO UPDATE SET inode = excluded.inode, offset = excluded.offset, mtime_ms = excluded.mtime_ms,
           size = excluded.size, last_scan_at = excluded.last_scan_at",
        params![
            source,
            file.to_string_lossy(),
            m.as_ref()
                .map(|m| i64::try_from(cortex_sys::file_id(file, m)).unwrap_or(0)),
            i64::try_from(offset).unwrap_or(i64::MAX),
            m.as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| i64::try_from(d.as_secs()).unwrap_or(0) * 1000),
            m.as_ref().map(|m| i64::try_from(m.len()).unwrap_or(0)),
            now
        ],
    )?;
    Ok(())
}

fn read(root: &Path, file: &Path, offset: u64) -> std::io::Result<Chunk> {
    if file.extension().is_some_and(|x| x == "md") {
        claude_code::read_memory(file, root)
    } else {
        claude_code::read_jsonl(file, offset)
    }
}

/// Store a chunk in transactions of at most [`BATCH`] messages; `after` runs in the last one.
fn store_chunk(
    db: &Db,
    clock: &dyn Clock,
    source: &str,
    chunk: &Chunk,
    capture: Capture,
    after: &dyn Fn(&Connection) -> Result<()>,
) -> Result<Stats> {
    let mut total = Stats::default();
    let parts: Vec<&[NormMessage]> = if chunk.messages.is_empty() {
        vec![&[]]
    } else {
        chunk.messages.chunks(BATCH).collect()
    };
    let n = parts.len();
    for (i, part) in parts.into_iter().enumerate() {
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ledger = Ledger::load(&tx, clock)?;
        if !part.is_empty() {
            let s = store_batch(
                &tx,
                &ledger,
                source,
                "claude_code",
                "claude_code",
                &chunk.conversation,
                part,
                capture,
            )?;
            total.add(&s);
            total.ids.extend(s.ids);
        }
        if i + 1 == n {
            after(&tx)?;
        }
        tx.commit()?;
    }
    Ok(total)
}

/// Live tail of one file (Record Live): read from its cursor and seal what is new.
pub fn tail_file(db: &Db, clock: &dyn Clock, root: &Path, file: &Path) -> Result<Stats> {
    let source = {
        let w = db.writer();
        claude_source(&w, root, clock.now_ms())?
    };
    let (mut offset, inode) = {
        let r = db.reader()?;
        cursor(&r, &source, file)?
    };
    let meta = std::fs::metadata(file)?;
    if offset > meta.len()
        || inode.is_some_and(|i| u64::try_from(i).unwrap_or(0) != cortex_sys::file_id(file, &meta))
    {
        offset = 0; // rotated or rewritten: dedupe prevents doubles (04 §3.5 point 3)
    }
    if file.extension().is_some_and(|x| x == "md") && offset == meta.len() {
        return Ok(Stats::default());
    }
    let chunk = read(root, file, offset)?;
    let new_offset = chunk.offset;
    let now = clock.now_ms();
    store_chunk(db, clock, &source, &chunk, Capture::Live, &|tx| {
        set_cursor(tx, &source, file, new_offset, now)
    })
}

/// Run (or resume) an `import_source` job over the whole Claude Code folder.
#[allow(
    clippy::too_many_lines,
    reason = "start entry, files with checkpoints, finish entry"
)]
pub fn run_backlog(db: &Db, clock: &dyn Clock, job_id: &str) -> Result<Stats> {
    let job = {
        let r = db.reader()?;
        jobs::get(&r, job_id)?
    };
    let root = PathBuf::from(
        job.payload
            .get("root")
            .and_then(|v| v.as_str())
            .unwrap_or_default(),
    );
    let files = claude_code::list_files(&root);
    let start = usize::try_from(
        job.checkpoint
            .get("file_index")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
    )
    .unwrap_or(0);
    let source = {
        let w = db.writer();
        let s = claude_source(&w, &root, clock.now_ms())?;
        if start == 0 {
            let tx = w.unchecked_transaction()?;
            let l = Ledger::load(&tx, clock)?;
            l.append(
                &tx,
                &AppendRequest::system(
                    "import_started",
                    &[
                        ("job", job_id.to_string()),
                        ("source", "claude_code".to_string()),
                    ],
                ),
            )?;
            tx.commit()?;
        }
        s
    };
    let mut total = Stats::default();
    let n = files.len().max(1);
    for (i, file) in files.iter().enumerate().skip(start) {
        let status = {
            let r = db.reader()?;
            jobs::status(&r, job_id)?
        };
        if status != "running" {
            return Ok(total); // paused or cancelled between files
        }
        let (offset, _) = {
            let r = db.reader()?;
            cursor(&r, &source, file)?
        };
        let chunk = match read(&root, file, offset) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(event = "ingest.file_unreadable", error = %e);
                continue;
            }
        };
        let new_offset = chunk.offset;
        let now = clock.now_ms();
        #[allow(clippy::cast_precision_loss, reason = "progress fraction")]
        let progress = (i + 1) as f64 / n as f64;
        let done_before = total.new;
        let s = store_chunk(db, clock, &source, &chunk, Capture::Import, &|tx| {
            set_cursor(tx, &source, file, new_offset, now)?;
            jobs::checkpoint(
                tx,
                job_id,
                progress,
                &serde_json::json!({"done": done_before, "files_done": i + 1, "files": files.len(), "unit": "records"}),
                &serde_json::json!({"file_index": i + 1}),
                now,
            )
        })?;
        total.add(&s);
        if std::env::var("CORTEX_TEST_PANIC_AFTER_FILE")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            == Some(i + 1)
        {
            return Err(crate::Error::Invalid("injected crash".into()));
        }
    }
    let w = db.writer();
    let tx = w.unchecked_transaction()?;
    let l = Ledger::load(&tx, clock)?;
    l.append(
        &tx,
        &AppendRequest::system(
            "import_finished",
            &[
                ("job", job_id.to_string()),
                ("records", total.new.to_string()),
            ],
        ),
    )?;
    jobs::done(
        &tx,
        job_id,
        &serde_json::json!({"new": total.new, "duplicates": total.duplicates, "versions": total.versions, "files": files.len()}),
        clock.now_ms(),
    )?;
    tx.execute(
        "UPDATE sources SET status = 'watching', last_import_at = ?2, imported_at = coalesce(imported_at, ?2), stats = ?3 WHERE id = ?1",
        params![source, clock.now_ms(), serde_json::json!({"records": total.new, "duplicates": total.duplicates, "excluded": total.excluded}).to_string()],
    )?;
    tx.commit()?;
    Ok(total)
}
