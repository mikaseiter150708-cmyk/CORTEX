//! `SQLCipher` database (03 §1, 03 §23): open with the raw key and the pragmas of 03 §1.1, forward-only
//! migrations with checksums (`schema_migrations`, `E_MIGRATION_TAMPERED`), one writer and at most
//! two read connections that are kept open (20 §3.2).
//!
//! Memory (20 §3.2), and where the record's confidentiality decides against the spec's wording:
//!
//! * `cache_size` is 4 MiB per connection ([`CACHE_KIB`]); [`Db::shrink_memory`] gives the caches back.
//! * **No `mmap_size`.** `SQLCipher` never reads through a memory map: with a codec attached the pager
//!   takes the copying path (`setGetterMethod`: `xCodec == 0` is required for `getPageMMap`), because a
//!   mapped page is cipher text and its plain copy has to live on the heap anyway. Setting the pragma
//!   would change nothing (measured: no mapping of the database appears).
//! * **`temp_store` stays `MEMORY`.** `SQLCipher` encrypts the database, its journal and its WAL, not
//!   temporary files: with `temp_store = FILE` the sorter writes record text to disk in the clear
//!   (shown by the test `temp_store_file_would_write_plain_text`). Temporary data is bounded another
//!   way: the read that would sort the whole record (the canvas snapshot) walks an index instead,
//!   the search and ledger lists have a `LIMIT` (a top-N sort keeps only that many rows), and the
//!   memory of a job's sort is given back when the job ends.

// the two C calls of SQLite's counters live under `src/ffi/` (spec 01 §4.3)
#[path = "ffi/sqlite_heap.rs"]
mod sqlite_heap;
use crate::error::{Error, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use sha2::{Digest, Sha256};
use sqlite_heap::sqlite_heap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// Page cache of one connection in KiB (20 §3.2: 4 MB per connection).
pub const CACHE_KIB: u32 = 4096;
/// Page cache of the writer while a job writes, in KiB (see [`Db::work_cache`]).
pub const WORK_CACHE_KIB: u32 = 32 * 1024;
/// Read connections that are kept open (20 §3.2: one writer, at most two readers).
pub const READERS: usize = 2;
/// How long a reader waits for one of the two connections before it gets a temporary one.
const READER_WAIT: Duration = Duration::from_millis(50);

/// The migrations, in order (`include_str!`, 03 §23.3).
pub const MIGRATIONS: &[(u32, &str, &str)] = &[
    (1, "core", include_str!("../migrations/V0001__core.sql")),
    (2, "seed", include_str!("../migrations/V0002__seed.sql")),
    (
        3,
        "operations",
        include_str!("../migrations/V0003__operations.sql"),
    ),
    (
        4,
        "derived_triggers",
        include_str!("../migrations/V0004__derived_triggers.sql"),
    ),
    (
        5,
        "superset",
        include_str!("../migrations/V0005__superset.sql"),
    ),
    (
        6,
        "custody",
        include_str!("../migrations/V0006__custody.sql"),
    ),
    (7, "pulse", include_str!("../migrations/V0007__pulse.sql")),
    (
        8,
        "council",
        include_str!("../migrations/V0008__council.sql"),
    ),
    (
        9,
        "seal_guards",
        include_str!("../migrations/V0009__seal_guards.sql"),
    ),
    (
        10,
        "code_swarm",
        include_str!("../migrations/V0010__code_swarm.sql"),
    ),
    (
        11,
        "learn_notebooks",
        include_str!("../migrations/V0011__learn_notebooks.sql"),
    ),
    (
        12,
        "anatomy_camera",
        include_str!("../migrations/V0012__anatomy_camera.sql"),
    ),
    (
        13,
        "witness_preservation",
        include_str!("../migrations/V0013__witness_preservation.sql"),
    ),
    (
        14,
        "chunk_vectors_f32",
        include_str!("../migrations/V0014__chunk_vectors_f32.sql"),
    ),
    (
        15,
        "llm_usage",
        include_str!("../migrations/V0015__llm_usage.sql"),
    ),
    (
        16,
        "exclusion_not_mine",
        include_str!("../migrations/V0016__exclusion_not_mine.sql"),
    ),
    (17, "range", include_str!("../migrations/V0017__range.sql")),
    (
        18,
        "source_kinds_files",
        include_str!("../migrations/V0018__source_kinds_files.sql"),
    ),
    (
        19,
        "classify",
        include_str!("../migrations/V0019__classify.sql"),
    ),
    (
        20,
        "lesson_candidates",
        include_str!("../migrations/V0020__lesson_candidates.sql"),
    ),
    (22, "facts", include_str!("../migrations/V0022__facts.sql")),
    (
        23,
        "prefs_directions",
        include_str!("../migrations/V0023__prefs_directions.sql"),
    ),
    (24, "notes", include_str!("../migrations/V0024__notes.sql")),
    (
        25,
        "folders_schemas",
        include_str!("../migrations/V0025__folders_schemas.sql"),
    ),
    (
        29,
        "recall_vocab",
        include_str!("../migrations/V0029__recall_vocab.sql"),
    ),
    (
        34,
        "pulse_indexes",
        include_str!("../migrations/V0034__pulse_indexes.sql"),
    ),
    (
        36,
        "range_fields",
        include_str!("../migrations/V0036__range_fields.sql"),
    ),
    (37, "alive", include_str!("../migrations/V0037__alive.sql")),
    (
        40,
        "activity_crosscheck",
        include_str!("../migrations/V0040__activity_crosscheck.sql"),
    ),
    (
        45,
        "learn_review",
        include_str!("../migrations/V0045__learn_review.sql"),
    ),
    (
        46,
        "learn_media",
        include_str!("../migrations/V0046__learn_media.sql"),
    ),
    (
        47,
        "learn_imports",
        include_str!("../migrations/V0047__learn_imports.sql"),
    ),
    (
        48,
        "notebooks",
        include_str!("../migrations/V0048__notebooks.sql"),
    ),
    (
        49,
        "carry_over_echo",
        include_str!("../migrations/V0049__carry_over_echo.sql"),
    ),
    (
        50,
        "builtin_ai",
        include_str!("../migrations/V0050__builtin_ai.sql"),
    ),
    (
        51,
        "prediction_check_date",
        include_str!("../migrations/V0051__prediction_check_date.sql"),
    ),
    (
        52,
        "canvas",
        include_str!("../migrations/V0052__canvas.sql"),
    ),
    (
        53,
        "collections",
        include_str!("../migrations/V0053__collections.sql"),
    ),
    (
        54,
        "outline",
        include_str!("../migrations/V0054__outline.sql"),
    ),
    (
        55,
        "studio_research_reader",
        include_str!("../migrations/V0055__studio_research_reader.sql"),
    ),
    (
        56,
        "forget_keeps_claimed_at",
        include_str!("../migrations/V0056__forget_keeps_claimed_at.sql"),
    ),
    (
        57,
        "import_tools",
        include_str!("../migrations/V0057__import_tools.sql"),
    ),
    (
        58,
        "plugins",
        include_str!("../migrations/V0058__plugins.sql"),
    ),
];

/// Newest schema version this program knows.
#[must_use]
pub fn latest_version() -> u32 {
    MIGRATIONS.last().map_or(0, |m| m.0)
}

fn checksum(sql: &str) -> Vec<u8> {
    Sha256::digest(sql.as_bytes()).to_vec()
}

/// Apply the connection pragmas of 03 §1.1 after keying.
fn configure(conn: &Connection, key: &[u8; 32], read_only: bool) -> Result<()> {
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(key)))?;
    conn.execute_batch("PRAGMA cipher_compatibility = 4; PRAGMA cipher_page_size = 4096; PRAGMA kdf_iter = 256000;")?;
    if conn
        .query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
            r.get::<_, i64>(0)
        })
        .is_err()
    {
        return Err(Error::DbKey);
    }
    if !read_only {
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if mode != "wal" {
            return Err(Error::Invalid(format!("journal_mode is {mode}")));
        }
    }
    // temp_store = MEMORY and no mmap_size: see the module comment (confidentiality of the record)
    conn.execute_batch(&format!(
        "PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON; \
         PRAGMA temp_store = MEMORY; PRAGMA cache_size = -{CACHE_KIB}; PRAGMA busy_timeout = 10000; \
         PRAGMA recursive_triggers = OFF; PRAGMA wal_autocheckpoint = 2000;"
    ))?;
    if read_only {
        conn.execute_batch("PRAGMA query_only = ON;")?;
    }
    conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
    Ok(())
}

/// One read-only connection to a record's database (`query_only`), for tools that must never write
/// (the audit of spec 23 §4). It runs no migration and creates nothing.
pub fn open_read_only(path: &Path, key: &[u8; 32]) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure(&conn, key, true)?;
    Ok(conn)
}

/// The read connections that are kept open, and who holds them.
#[derive(Default)]
struct Pool {
    /// Open and not lent.
    idle: Vec<Connection>,
    /// The thread each lent connection went to.
    lent: Vec<ThreadId>,
    /// Readers that got a temporary connection because both were busy.
    overflow: u64,
}

/// A read-only connection (`query_only = ON`), lent by [`Db::reader`]. It goes back when dropped.
pub struct Reader<'a> {
    conn: Option<Connection>,
    /// The database it goes back to; `None` for a temporary connection, which is closed.
    home: Option<(&'a Db, ThreadId)>,
}

impl std::ops::Deref for Reader<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        // a `Reader` holds its connection until it is dropped
        self.conn.as_ref().unwrap_or_else(|| unreachable!())
    }
}

impl std::ops::DerefMut for Reader<'_> {
    fn deref_mut(&mut self) -> &mut Connection {
        self.conn.as_mut().unwrap_or_else(|| unreachable!())
    }
}

impl std::fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("pooled", &self.home.is_some())
            .finish_non_exhaustive()
    }
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        let (Some(conn), Some((db, thread))) = (self.conn.take(), self.home.take()) else {
            return; // a temporary connection closes here
        };
        let mut pool = db.pool();
        if let Some(i) = pool.lent.iter().position(|t| *t == thread) {
            pool.lent.swap_remove(i);
        }
        // a connection handed back inside a transaction would pin an old state of the record: close it
        if conn.is_autocommit() {
            pool.idle.push(conn);
        }
        drop(pool);
        db.reader_free.notify_one();
    }
}

/// Held while a job writes: the writer has its larger cache. See [`Db::work_cache`].
#[derive(Debug)]
pub struct WorkCache<'a> {
    db: &'a Db,
}

impl Drop for WorkCache<'_> {
    fn drop(&mut self) {
        // the lock of the writer orders the jobs that start and end at the same moment
        let w = self.db.writer();
        let mut jobs = self
            .db
            .working
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *jobs = jobs.saturating_sub(1);
        if *jobs == 0 {
            w.flush_prepared_statement_cache();
            let _ = w.execute_batch(&format!(
                "PRAGMA cache_size = -{CACHE_KIB}; PRAGMA shrink_memory;"
            ));
        }
    }
}

/// What the database holds in memory right now.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Memory {
    /// Heap of `SQLite` in bytes, all connections of this process (`sqlite3_memory_used`).
    pub sqlite_bytes: u64,
    /// Highest heap of `SQLite` since the start of the process.
    pub sqlite_peak_bytes: u64,
    /// Read connections that are open (lent or idle), at most [`READERS`].
    pub readers_open: usize,
    /// Readers that got a temporary connection because both were busy, since the start.
    pub readers_overflow: u64,
    /// Upper limit of one connection's page cache in bytes.
    pub cache_limit_bytes: u64,
}

/// Statements of the hot write paths, prepared once per connection instead of once per call.
/// Importing prepared the same two dozen statements again for every entry — two fifths of the
/// import's time and most of its small allocations (docs/RAM.md). What a statement does is the
/// same either way; [`Db::shrink_memory`] drops the prepared ones again.
pub trait Cached {
    /// Like `Connection::execute`, with the statement kept prepared.
    fn exec_cached<P: rusqlite::Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize>;
    /// Like `Connection::query_row`, with the statement kept prepared.
    fn row_cached<T, P, F>(&self, sql: &str, params: P, f: F) -> rusqlite::Result<T>
    where
        P: rusqlite::Params,
        F: FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>;
}

impl Cached for Connection {
    fn exec_cached<P: rusqlite::Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize> {
        self.prepare_cached(sql)?.execute(params)
    }
    fn row_cached<T, P, F>(&self, sql: &str, params: P, f: F) -> rusqlite::Result<T>
    where
        P: rusqlite::Params,
        F: FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    {
        self.prepare_cached(sql)?.query_row(params, f)
    }
}

/// Prepared statements one connection keeps (the hot write paths use about thirty).
const STATEMENT_CACHE: usize = 64;

/// Open handle on the record database.
pub struct Db {
    path: PathBuf,
    key: [u8; 32],
    writer: Mutex<Connection>,
    readers: Mutex<Pool>,
    reader_free: Condvar,
    /// Jobs that hold a [`WorkCache`] right now.
    working: Mutex<usize>,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Db {
    /// Open (creating if needed), run `quick_check`, apply migrations.
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self> {
        let fresh = !path.exists();
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        if fresh {
            // must be set before the first table exists (03 §1.1)
            conn.execute_batch(&format!("PRAGMA key = \"x'{}'\"; PRAGMA cipher_compatibility = 4; PRAGMA cipher_page_size = 4096;", hex::encode(key)))?;
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
        }
        configure(&conn, key, false)?;
        restrict_files(path);
        let qc: String = conn.query_row("PRAGMA quick_check(50)", [], |r| r.get(0))?;
        if qc != "ok" {
            return Err(Error::Damaged(qc));
        }
        let db = Self {
            path: path.to_path_buf(),
            key: *key,
            writer: Mutex::new(conn),
            readers: Mutex::new(Pool::default()),
            reader_free: Condvar::new(),
            working: Mutex::new(0),
        };
        db.migrate()?;
        restrict_files(path);
        // the check and the migrations filled the page cache: nothing of it is needed at rest
        db.shrink_memory();
        Ok(db)
    }

    /// The database file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A consistent copy of the whole database at `dest` (backup, 06 §6 "Backup"): `VACUUM INTO`
    /// on a connection of its own, so neither the writer nor a reader of the pool waits. The copy
    /// is encrypted with the same key as the record (never plain text on disk).
    pub fn copy_to(&self, dest: &Path) -> Result<()> {
        let c = self.open_reader()?;
        c.execute_batch("PRAGMA query_only = OFF;")?;
        c.execute("VACUUM INTO ?1", [dest.to_string_lossy()])?;
        restrict_files(dest);
        Ok(())
    }

    /// The database key, for the encrypted manifest of a backup only (crate-internal).
    pub(crate) fn key_for_backup(&self) -> &[u8; 32] {
        &self.key
    }

    /// An unencrypted SQLite copy at `dest` (Preservation Package, 17 C1: "Die SQLite-Datenbank
    /// liegt zusätzlich bei"). Only on the person's explicit choice: the copy is plain text.
    pub fn export_plain(&self, dest: &Path) -> Result<()> {
        // the connection was opened without CREATE, and an attached file inherits that
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)?;
        let c = self.open_reader()?;
        c.execute_batch("PRAGMA query_only = OFF;")?;
        c.execute(
            "ATTACH DATABASE ?1 AS plain KEY ''",
            [dest.to_string_lossy()],
        )?;
        let r = c.query_row("SELECT sqlcipher_export('plain')", [], |_| Ok(()));
        let _ = c.execute_batch("DETACH DATABASE plain;");
        r?;
        restrict_files(dest);
        Ok(())
    }

    /// The single writer connection (03 §1.2).
    pub fn writer(&self) -> MutexGuard<'_, Connection> {
        self.writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn pool(&self) -> MutexGuard<'_, Pool> {
        self.readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn open_reader(&self) -> Result<Connection> {
        let c = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        configure(&c, &self.key, true)?;
        Ok(c)
    }

    /// A read-only connection (`query_only = ON`). At most [`READERS`] are kept open and lent in
    /// turn (20 §3.2). A reader never waits for long: when both are busy for 50 ms, or this thread
    /// already holds one (waiting would never end), it gets a temporary connection that is closed
    /// when it comes back — that is counted in [`Memory::readers_overflow`].
    pub fn reader(&self) -> Result<Reader<'_>> {
        let me = std::thread::current().id();
        let started = Instant::now();
        let mut pool = self.pool();
        loop {
            if let Some(conn) = pool.idle.pop() {
                pool.lent.push(me);
                return Ok(Reader {
                    conn: Some(conn),
                    home: Some((self, me)),
                });
            }
            if pool.lent.len() < READERS {
                pool.lent.push(me);
                drop(pool);
                return match self.open_reader() {
                    Ok(conn) => Ok(Reader {
                        conn: Some(conn),
                        home: Some((self, me)),
                    }),
                    Err(e) => {
                        let mut pool = self.pool();
                        if let Some(i) = pool.lent.iter().position(|t| *t == me) {
                            pool.lent.swap_remove(i);
                        }
                        drop(pool);
                        self.reader_free.notify_one();
                        Err(e)
                    }
                };
            }
            let waited = started.elapsed();
            if pool.lent.contains(&me) || waited >= READER_WAIT {
                pool.overflow += 1;
                drop(pool);
                return Ok(Reader {
                    conn: Some(self.open_reader()?),
                    home: None,
                });
            }
            pool = self
                .reader_free
                .wait_timeout(pool, READER_WAIT.saturating_sub(waited))
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }

    /// A larger page cache for the writer while a job writes: [`WORK_CACHE_KIB`] instead of the
    /// 4 MiB of rest, until the returned guard is dropped; then the cache is 4 MiB again and its
    /// memory is given back. An import touches its indexes all over the file; with 4 MiB every
    /// page is read and decrypted again and again, and the import of the 100,000-entry demo record
    /// took a fifth longer (docs/RAM.md). 20 §2 gives an import 200 MB above the rest value; this
    /// takes at most 32 MiB of them, and only while a job runs.
    pub fn work_cache(&self) -> WorkCache<'_> {
        let w = self.writer();
        let mut jobs = self
            .working
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *jobs == 0 {
            let _ = w.execute_batch(&format!("PRAGMA cache_size = -{WORK_CACHE_KIB};"));
        }
        *jobs += 1;
        WorkCache { db: self }
    }

    /// Give memory back (20 §3.2, §3.6): `PRAGMA shrink_memory` on every connection that is free
    /// right now — page caches, prepared statements, lookaside. A connection that is working is
    /// left alone (nothing waits here); it is asked again after the next job.
    pub fn shrink_memory(&self) {
        if let Ok(w) = self.writer.try_lock() {
            w.flush_prepared_statement_cache();
            let _ = w.execute_batch("PRAGMA shrink_memory;");
        }
        for r in &self.pool().idle {
            r.flush_prepared_statement_cache();
            let _ = r.execute_batch("PRAGMA shrink_memory;");
        }
    }

    /// Close the idle read connections (memory pressure, 20 §3.6). They are opened again on demand.
    pub fn close_idle_readers(&self) {
        let idle = std::mem::take(&mut self.pool().idle);
        drop(idle);
    }

    /// What the database holds in memory right now (20 §3.7).
    #[must_use]
    pub fn memory(&self) -> Memory {
        let (used, peak) = sqlite_heap();
        let pool = self.pool();
        Memory {
            sqlite_bytes: used,
            sqlite_peak_bytes: peak,
            readers_open: pool.idle.len() + pool.lent.len(),
            readers_overflow: pool.overflow,
            cache_limit_bytes: u64::from(CACHE_KIB) * 1024,
        }
    }

    fn migrate(&self) -> Result<()> {
        let mut conn = self.writer();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
               version INTEGER PRIMARY KEY, name TEXT NOT NULL, checksum BLOB NOT NULL,
               applied_at INTEGER NOT NULL, duration_ms INTEGER NOT NULL, app_version TEXT NOT NULL) STRICT;",
        )?;
        let applied: Vec<(u32, Vec<u8>)> = {
            let mut st =
                conn.prepare("SELECT version, checksum FROM schema_migrations ORDER BY version")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for (v, sum) in &applied {
            match MIGRATIONS.iter().find(|m| m.0 == *v) {
                Some(m) if checksum(m.2) == *sum => {}
                Some(_) => return Err(Error::MigrationTampered(*v)),
                None => return Err(Error::SchemaNewer(*v)),
            }
        }
        let current = applied.last().map_or(0, |a| a.0);
        let missing = MIGRATIONS
            .iter()
            .any(|m| !applied.iter().any(|a| a.0 == m.0));
        if current > 0 && missing {
            let backup = self
                .path
                .with_file_name(format!("backups/pre-migration-{current}.db"));
            if let Some(dir) = backup.parent() {
                std::fs::create_dir_all(dir)?;
            }
            if !backup.exists() {
                conn.execute("VACUUM INTO ?1", [backup.to_string_lossy()])?;
            }
        }
        // every version that is not applied yet, in order — not only those above the highest applied
        // one: branches built in parallel reserve numbers, and a lower number may arrive after a higher
        // one has already run on a record (D-045)
        let have: std::collections::HashSet<u32> = applied.iter().map(|a| a.0).collect();
        for (v, name, sql) in MIGRATIONS.iter().filter(|m| !have.contains(&m.0)) {
            let t0 = std::time::Instant::now();
            let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations(version, name, checksum, applied_at, duration_ms, app_version) VALUES (?1,?2,?3,?4,?5,?6)",
                rusqlite::params![
                    v,
                    name,
                    checksum(sql),
                    jiff::Timestamp::now().as_millisecond(),
                    i64::try_from(t0.elapsed().as_millis()).unwrap_or(i64::MAX),
                    env!("CARGO_PKG_VERSION")
                ],
            )?;
            tx.execute_batch(&format!("PRAGMA user_version = {v};"))?;
            tx.commit()?;
            tracing::info!(event = "db.migrated", version = v, name);
        }
        Ok(())
    }

    /// Schema version (mirrors `PRAGMA user_version`).
    pub fn schema_version(&self) -> Result<u32> {
        Ok(self.writer().query_row(
            "SELECT coalesce(max(version),0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?)
    }
}

/// Files of the database get mode 600.
fn restrict_files(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let p = PathBuf::from(format!("{}{suffix}", path.display()));
        if p.exists() {
            let _ = cortex_sys::rights::private_file(&p);
        }
    }
}

/// Read a JSON setting.
pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<serde_json::Value>> {
    let v: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(match v {
        Some(s) => Some(serde_json::from_str(&s)?),
        None => None,
    })
}

/// Write a JSON setting.
pub fn set_setting(
    conn: &Connection,
    key: &str,
    value: &serde_json::Value,
    now_ms: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        rusqlite::params![key, value.to_string(), now_ms],
    )?;
    Ok(())
}

/// Re-encrypt a database file that is not open anywhere with a new key (restore from a backup,
/// 06 §6: "Wiederherstellung = Verify + neuer MK"). Fails with [`Error::DbKey`] if `old` does not
/// open it.
pub fn rekey_file(path: &Path, old: &[u8; 32], new: &[u8; 32]) -> Result<()> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure(&conn, old, false)?;
    conn.execute_batch(&format!("PRAGMA rekey = \"x'{}'\";", hex::encode(new)))?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    drop(conn);
    restrict_files(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::{FileExt, MetadataExt};

    const KEY: [u8; 32] = [7u8; 32];

    fn open() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("cortex.db"), &KEY).unwrap();
        (dir, db)
    }

    #[test]
    fn every_connection_has_a_4_mb_cache_and_keeps_temporary_data_in_memory() {
        let (_dir, db) = open();
        let pragma = |c: &Connection, name: &str| -> i64 {
            c.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(pragma(&db.writer(), "cache_size"), -4096);
        assert_eq!(pragma(&db.writer(), "temp_store"), 2);
        assert_eq!(pragma(&db.writer(), "mmap_size"), 0);
        let r = db.reader().unwrap();
        assert_eq!(pragma(&r, "cache_size"), -4096);
        assert_eq!(pragma(&r, "temp_store"), 2);
        assert_eq!(pragma(&r, "mmap_size"), 0);
        assert_eq!(pragma(&r, "query_only"), 1);
        assert!(r.execute("CREATE TABLE nope(x)", []).is_err());
        assert_eq!(db.memory().cache_limit_bytes, 4 * 1024 * 1024);
    }

    #[test]
    fn the_writer_has_a_larger_cache_only_while_a_job_writes() {
        let (_dir, db) = open();
        let cache = |db: &Db| -> i64 {
            db.writer()
                .query_row("PRAGMA cache_size", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(cache(&db), -4096);
        let a = db.work_cache();
        assert_eq!(cache(&db), -32768);
        let b = db.work_cache();
        drop(a);
        // a second job still writes
        assert_eq!(cache(&db), -32768);
        drop(b);
        assert_eq!(cache(&db), -4096);
        // readers never grow
        let r = db.reader().unwrap();
        let _job = db.work_cache();
        assert_eq!(
            r.query_row("PRAGMA cache_size", [], |x| x.get::<_, i64>(0))
                .unwrap(),
            -4096
        );
    }

    #[test]
    fn two_readers_are_kept_and_lent_in_turn() {
        let (_dir, db) = open();
        assert_eq!(db.memory().readers_open, 0);
        {
            let first = db.reader().unwrap();
            let second = db.reader().unwrap();
            assert_eq!(db.memory().readers_open, 2);
            // this thread holds both: a third would wait for itself, so it is a temporary one
            let third = db.reader().unwrap();
            let held = db.memory();
            assert_eq!((held.readers_open, held.readers_overflow), (2, 1));
            for reader in [&first, &second, &third] {
                let count: i64 = reader
                    .query_row("SELECT count(*) FROM schema_migrations", [], |x| x.get(0))
                    .unwrap();
                // one row per known migration (numbers may have gaps: some are reserved for branches)
                assert_eq!(count, i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX));
            }
        }
        // both stay open for the next reader, the temporary one is gone
        assert_eq!(db.memory().readers_open, 2);
        for _ in 0..20 {
            drop(db.reader().unwrap());
        }
        let m = db.memory();
        assert_eq!((m.readers_open, m.readers_overflow), (2, 1));
        db.close_idle_readers();
        assert_eq!(db.memory().readers_open, 0);
        drop(db.reader().unwrap());
        assert_eq!(db.memory().readers_open, 1);
    }

    #[test]
    fn a_reader_waits_briefly_for_a_free_connection_and_never_for_long() {
        let (_dir, db) = open();
        let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let go_rx = std::sync::Mutex::new(go_rx);
        std::thread::scope(|s| {
            for _ in 0..2 {
                let held = held_tx.clone();
                let (db, go) = (&db, &go_rx);
                s.spawn(move || {
                    let r = db.reader().unwrap();
                    held.send(()).unwrap();
                    // hold the connection until the main thread says so
                    let _ = go.lock().unwrap().recv();
                    drop(r);
                });
            }
            held_rx.recv().unwrap();
            held_rx.recv().unwrap();
            // both are busy on other threads: wait the 50 ms, then work on a temporary connection
            let t = Instant::now();
            let r = db.reader().unwrap();
            let waited = t.elapsed();
            assert!(waited >= READER_WAIT, "did not wait: {waited:?}");
            assert!(waited < Duration::from_secs(5), "waited {waited:?}");
            assert_eq!(db.memory().readers_overflow, 1);
            drop(r);
            // one holder lets go while we wait: we get its connection, nothing temporary
            let third = s.spawn(|| {
                let r = db.reader().unwrap();
                drop(r);
            });
            go_tx.send(()).unwrap();
            third.join().unwrap();
            go_tx.send(()).unwrap();
        });
        let m = db.memory();
        assert_eq!(m.readers_open, 2);
        assert!(m.readers_overflow <= 2, "{m:?}");
    }

    #[test]
    fn a_reader_handed_back_inside_a_transaction_is_closed() {
        let (_dir, db) = open();
        let r = db.reader().unwrap();
        r.execute_batch("BEGIN; SELECT count(*) FROM schema_migrations;")
            .unwrap();
        drop(r);
        assert_eq!(db.memory().readers_open, 0);
        // the next reader sees what was written since
        db.writer()
            .execute(
                "INSERT INTO settings(key, value, updated_at) VALUES ('k', '1', 1)",
                [],
            )
            .unwrap();
        let r = db.reader().unwrap();
        assert_eq!(get_setting(&r, "k").unwrap(), Some(serde_json::json!(1)));
    }

    #[test]
    fn pooled_readers_see_every_new_commit() {
        let (_dir, db) = open();
        for i in 0..5 {
            set_setting(&db.writer(), "n", &serde_json::json!(i), 1).unwrap();
            let r = db.reader().unwrap();
            assert_eq!(get_setting(&r, "n").unwrap(), Some(serde_json::json!(i)));
        }
        db.shrink_memory();
        assert_eq!(
            get_setting(&db.reader().unwrap(), "n").unwrap(),
            Some(serde_json::json!(4))
        );
    }

    /// Files this process holds open that have no name any more (how `SQLite` keeps temporary
    /// files) and contain `needle`.
    #[cfg(unix)]
    fn unlinked_files_with(needle: &[u8]) -> usize {
        let mut found = 0;
        for fd in 3..1024 {
            let Ok(f) = std::fs::File::open(format!("/dev/fd/{fd}")) else {
                continue;
            };
            let Ok(meta) = f.metadata() else { continue };
            if !meta.is_file() || meta.nlink() != 0 {
                continue;
            }
            let mut data = vec![0u8; usize::try_from(meta.len()).unwrap_or(0)];
            let mut got = 0;
            while got < data.len() {
                match f.read_at(&mut data[got..], got as u64) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got += n,
                }
            }
            if data[..got].windows(needle.len()).any(|w| w == needle) {
                found += 1;
            }
        }
        found
    }

    /// Why `temp_store` is not `FILE` although 20 §3.2 names it: `SQLCipher` encrypts the
    /// database file, not what `SQLite` puts into temporary files. A sort that does not fit into
    /// memory then writes the text of the record to disk in the clear.
    // reads this process's open files through /dev/fd (Unix only)
    #[cfg(unix)]
    #[test]
    fn temp_store_file_would_write_plain_text() {
        const MARK: &str = "ZQ-PLAIN-TEXT-OF-THE-RECORD-QZ";
        let (dir, db) = open();
        {
            let mut w = db.writer();
            let tx = w.transaction().unwrap();
            tx.execute_batch("CREATE TABLE probe(id INTEGER PRIMARY KEY, body TEXT NOT NULL);")
                .unwrap();
            for i in 0..12_000 {
                // 1 KB per row, 12 MB in all: a sort that may spill keeps one cache size (4 MB)
                // in memory and writes the rest to a temporary file
                let body = format!("{:05} {MARK} {}", (i * 7919) % 12_000, "x".repeat(990));
                tx.execute("INSERT INTO probe(body) VALUES (?1)", [body])
                    .unwrap();
            }
            tx.commit().unwrap();
            w.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
        }
        // the database itself is sealed: the text is nowhere in its file
        let file = std::fs::read(dir.path().join("cortex.db")).unwrap();
        assert!(file.len() > 12_000_000);
        assert!(!file.windows(MARK.len()).any(|w| w == MARK.as_bytes()));

        let sorted = "SELECT body FROM probe ORDER BY body";
        // as the service opens it (temp_store = MEMORY): nothing readable leaves memory
        {
            let r = db.reader().unwrap();
            let mut st = r.prepare(sorted).unwrap();
            let mut rows = st.query([]).unwrap();
            assert!(rows.next().unwrap().is_some());
            assert_eq!(unlinked_files_with(MARK.as_bytes()), 0);
        }
        // the same connection settings with temp_store = FILE: the sort spills to a temporary
        // file, and that file holds the text as it is
        {
            let c = db.open_reader().unwrap();
            c.execute_batch("PRAGMA temp_store = FILE;").unwrap();
            let mut st = c.prepare(sorted).unwrap();
            let mut rows = st.query([]).unwrap();
            assert!(rows.next().unwrap().is_some());
            assert!(
                unlinked_files_with(MARK.as_bytes()) >= 1,
                "expected the sorter's temporary file to hold plain text"
            );
        }
    }
}
