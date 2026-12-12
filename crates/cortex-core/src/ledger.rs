//! The ledger (06 §1–§2, 03 §7): append-only hash chain with salted envelopes, daily blocks with an
//! RFC 9162 Merkle root and a salted fingerprint. All hashing comes from `cortex_verify`, so the
//! writer and the standalone checker cannot disagree.

use crate::clock::Clock;
use crate::db::Cached;
use crate::ids::new_id;
use cortex_verify::envelope::{Envelope, EnvelopeError};
use cortex_verify::hash::{self, EntryInput, Hash, ZERO};
use cortex_verify::merkle;
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

/// Ledger rule violations (06 §1.8).
#[derive(Debug, Error)]
pub enum LedgerError {
    /// Envelope invalid.
    #[error("invalid field: {0}")]
    InvalidField(#[from] EnvelopeError),
    /// Unknown op/author/reaction.
    #[error("invalid value {0}")]
    InvalidValue(String),
    /// `refers_to_seq` missing, not earlier, or not existing.
    #[error("bad reference to seq {0}")]
    BadReference(u64),
    /// Amend of an entry that already has a successor.
    #[error("seq {0} is not the latest version")]
    NotLatestVersion(u64),
    /// Target was forgotten.
    #[error("seq {0} was forgotten")]
    TargetForgotten(u64),
    /// Second tombstone with the same reason.
    #[error("seq {0} is already tombstoned")]
    AlreadyTombstoned(u64),
    /// Block already sealed (must never happen).
    #[error("day {0} is already sealed")]
    DayAlreadySealed(String),
    /// Entries of a day are not one seq range.
    #[error("entries of {0} are not contiguous")]
    NonContiguous(String),
    /// Random source failed.
    #[error("random source failed")]
    Rng,
    /// Time zone unknown.
    #[error("unknown time zone {0}")]
    TimeZone(String),
    /// SQLite.
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
}

type Result<T> = std::result::Result<T, LedgerError>;

const OPS: &[&str] = &["add", "amend", "tombstone", "outcome"];
const AUTHORS: &[&str] = &["human", "machine", "quoted", "system"];
const REACTIONS: &[&str] = &["kept", "rejected", "revised", "followed"];

/// What to append.
#[derive(Debug, Clone)]
pub struct AppendRequest {
    /// Content.
    pub envelope: Envelope,
    /// `add` | `amend` | `tombstone` | `outcome`.
    pub op: String,
    /// `human` | `machine` | `quoted` | `system`.
    pub author: String,
    /// Writing client for machine entries (`agent:claude-code`, `import:claude_code`).
    pub actor: Option<String>,
    /// Record sealed by this entry.
    pub record_id: Option<String>,
    /// Other sealed object (`note_…`).
    pub object_id: Option<String>,
    /// Referenced earlier entry.
    pub refers_to_seq: Option<u64>,
    /// Reaction known at sealing time.
    pub reaction: Option<String>,
    /// Date claimed by the source (ms).
    pub claimed_at_ms: Option<i64>,
    /// JSON for tombstones (03 CHECK).
    pub payload_json: Option<String>,
}

impl AppendRequest {
    /// A system event.
    #[must_use]
    pub fn system(reason: &str, pairs: &[(&str, String)]) -> Self {
        Self {
            envelope: Envelope::system(reason, pairs),
            op: "add".into(),
            author: "system".into(),
            actor: None,
            record_id: None,
            object_id: None,
            refers_to_seq: None,
            reaction: None,
            claimed_at_ms: None,
            payload_json: None,
        }
    }
}

/// A reserved position in the chain: computed first so a record row can carry its `ledger_seq`
/// and `sealed_at` before the entry is written in the same transaction.
#[derive(Debug, Clone)]
pub struct Slot {
    /// Next seq.
    pub seq: u64,
    /// Sealing time, ms.
    pub sealed_at_ms: i64,
    /// Previous entry hash.
    pub prev_hash: Hash,
    /// Ledger day of `sealed_at`.
    pub day: String,
}

/// The appended entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appended {
    /// Seq.
    pub seq: u64,
    /// `led_…`
    pub entry_id: String,
    /// ms
    pub sealed_at_ms: i64,
    /// Entry hash.
    pub entry_hash: Hash,
    /// Day block.
    pub day: String,
}

/// The ledger: time zone of the day boundary and a clock.
pub struct Ledger<'c> {
    /// IANA zone of day boundaries (fixed at genesis, 06 §2.1).
    pub tz: jiff::tz::TimeZone,
    /// Zone name.
    pub tz_name: String,
    /// Clock.
    pub clock: &'c dyn Clock,
}

/// The device's IANA time zone name.
#[must_use]
pub fn system_tz_name() -> String {
    jiff::tz::TimeZone::system()
        .iana_name()
        .unwrap_or("UTC")
        .to_string()
}

/// Local calendar day of `ms` in `tz`.
#[must_use]
pub fn ledger_day(tz: &jiff::tz::TimeZone, ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| "1970-01-01".to_string(),
        |t| tz.to_datetime(t).date().to_string(),
    )
}

fn random32() -> Result<[u8; 32]> {
    use rand::RngCore;
    let mut s = [0u8; 32];
    rand::rngs::OsRng
        .try_fill_bytes(&mut s)
        .map_err(|_| LedgerError::Rng)?;
    if s == [0u8; 32] {
        return Err(LedgerError::Rng);
    }
    Ok(s)
}

fn blob32(v: &[u8]) -> Hash {
    let mut h = [0u8; 32];
    if v.len() == 32 {
        h.copy_from_slice(v);
    }
    h
}

impl<'c> Ledger<'c> {
    /// Ledger with the zone stored at genesis (`settings.ledger.timezone`), else the system zone.
    pub fn load(conn: &Connection, clock: &'c dyn Clock) -> Result<Self> {
        let stored: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'ledger.timezone'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let name = stored
            .and_then(|s| serde_json::from_str::<String>(&s).ok())
            .unwrap_or_else(system_tz_name);
        Self::with_tz(&name, clock)
    }

    /// Ledger with an explicit zone.
    pub fn with_tz(name: &str, clock: &'c dyn Clock) -> Result<Self> {
        let tz = jiff::tz::TimeZone::get(name).map_err(|_| LedgerError::TimeZone(name.into()))?;
        Ok(Self {
            tz,
            tz_name: name.into(),
            clock,
        })
    }

    /// Day of `ms` in the ledger zone.
    #[must_use]
    pub fn day(&self, ms: i64) -> String {
        ledger_day(&self.tz, ms)
    }

    /// Write the genesis entry if the ledger is empty (06 §1.8). `extra` adds lines such as
    /// `v1_head_hash` for a v1 bridge (then the reason is `v1_bridge`).
    pub fn ensure_genesis(
        &self,
        conn: &Connection,
        device_id: &str,
        bridge: Option<&[(&str, String)]>,
    ) -> Result<Option<Appended>> {
        let n: i64 = conn.query_row("SELECT count(*) FROM ledger_entries", [], |r| r.get(0))?;
        if n > 0 {
            return Ok(None);
        }
        let mut pairs = vec![
            ("app_version", env!("CARGO_PKG_VERSION").to_string()),
            ("device_id", device_id.to_string()),
            ("ledger_format", "2".to_string()),
            ("timezone", self.tz_name.clone()),
        ];
        let reason = if let Some(b) = bridge {
            pairs.extend(b.iter().map(|(k, v)| (*k, v.clone())));
            "v1_bridge"
        } else {
            "genesis"
        };
        conn.execute(
            "INSERT INTO settings(key, value, updated_at) VALUES ('ledger.timezone', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![serde_json::Value::String(self.tz_name.clone()).to_string(), self.clock.now_ms()],
        )?;
        let a = self.append(conn, &AppendRequest::system(reason, &pairs))?;
        Ok(Some(a))
    }

    fn head(conn: &Connection) -> Result<Option<(u64, Hash, i64)>> {
        Ok(conn
            .query_row(
                "SELECT seq, entry_hash, sealed_at FROM ledger_entries ORDER BY seq DESC LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
            .map(|(s, h, t)| (u64::try_from(s).unwrap_or(0), blob32(&h), t)))
    }

    /// Reserve the next position: monotonic `sealed_at`, clock-skew entry, implicit sealing of an
    /// earlier open day, and the open block of the new day. Must run inside `BEGIN IMMEDIATE`.
    pub fn reserve(&self, conn: &Connection) -> Result<Slot> {
        let now = self.clock.now_ms();
        let head = Self::head(conn)?;
        if let Some((_, _, head_at)) = head {
            if now < head_at - 2_000 {
                tracing::warn!(event = "ledger.clock_back", behind_ms = head_at - now);
                self.clock_skew_entry(conn, now, head_at)?;
            }
        }
        let head = Self::head(conn)?;
        let (seq, prev, sealed) = match head {
            Some((s, h, t)) => (s + 1, h, now.max(t)),
            None => (1, ZERO, now),
        };
        let day = self.day(sealed);
        let open: Option<String> = conn
            .row_cached("SELECT day FROM blocks WHERE status = 'open'", [], |r| {
                r.get(0)
            })
            .optional()?;
        match open {
            Some(d) if d == day => {}
            Some(d) if d < day => {
                self.seal_block(conn, &d)?;
                self.open_block(conn, &day, seq)?;
            }
            Some(d) => return Err(LedgerError::DayAlreadySealed(d)),
            None => {
                let sealed_today: Option<String> = conn
                    .row_cached("SELECT day FROM blocks WHERE day = ?1", [&day], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if sealed_today.is_some() {
                    return Err(LedgerError::DayAlreadySealed(day));
                }
                self.open_block(conn, &day, seq)?;
            }
        }
        Ok(Slot {
            seq,
            sealed_at_ms: sealed,
            prev_hash: prev,
            day,
        })
    }

    fn clock_skew_entry(&self, conn: &Connection, now: i64, head_at: i64) -> Result<()> {
        let last: Option<i64> = conn
            .row_cached(
                "SELECT value FROM settings WHERE key = 'ledger.last_clock_skew'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|s| s.parse().ok());
        if last.is_some_and(|l| head_at - l < 3_600_000) {
            return Ok(());
        }
        conn.exec_cached(
            "INSERT INTO settings(key, value, updated_at) VALUES ('ledger.last_clock_skew', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![head_at.to_string(), head_at],
        )?;
        let req = AppendRequest::system(
            "clock_skew",
            &[
                ("head_us", (head_at * 1000).to_string()),
                ("observed_us", (now * 1000).to_string()),
            ],
        );
        // The skew entry itself is sealed at the head time (monotonic clamp).
        let slot = Slot {
            seq: Self::head(conn)?.map_or(1, |h| h.0 + 1),
            sealed_at_ms: head_at,
            prev_hash: Self::head(conn)?.map_or(ZERO, |h| h.1),
            day: self.day(head_at),
        };
        self.write(conn, &slot, &req)?;
        Ok(())
    }

    fn open_block(&self, conn: &Connection, day: &str, first_seq: u64) -> Result<()> {
        conn.exec_cached(
            "INSERT INTO blocks(day, first_seq, tz_name, opened_at, status) VALUES (?1, ?2, ?3, ?4, 'open')",
            params![day, i64::try_from(first_seq).unwrap_or(i64::MAX), self.tz_name, self.clock.now_ms()],
        )?;
        Ok(())
    }

    fn check_reference(conn: &Connection, req: &AppendRequest, seq: u64) -> Result<()> {
        let Some(r) = req.refers_to_seq else {
            if req.op != "add" {
                return Err(LedgerError::BadReference(0));
            }
            return Ok(());
        };
        if req.op == "add" || r >= seq {
            return Err(LedgerError::BadReference(r));
        }
        let target: Option<(Option<i64>, String)> = conn
            .row_cached(
                "SELECT forgotten_at, op FROM ledger_entries WHERE seq = ?1",
                [i64::try_from(r).unwrap_or(0)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((forgotten, _)) = target else {
            return Err(LedgerError::BadReference(r));
        };
        if forgotten.is_some() && req.op != "tombstone" {
            return Err(LedgerError::TargetForgotten(r));
        }
        if req.op == "amend" {
            let succ: i64 = conn.row_cached(
                "SELECT count(*) FROM ledger_entries WHERE op = 'amend' AND refers_to_seq = ?1",
                [i64::try_from(r).unwrap_or(0)],
                |row| row.get(0),
            )?;
            if succ > 0 {
                return Err(LedgerError::NotLatestVersion(r));
            }
        }
        if req.op == "tombstone" {
            let reason = req.envelope.reason.clone().unwrap_or_default();
            let mut st = conn.prepare(
                "SELECT p.envelope FROM ledger_entries e JOIN ledger_payloads p ON p.seq = e.seq
                 WHERE e.op = 'tombstone' AND e.refers_to_seq = ?1",
            )?;
            let envs = st.query_map([i64::try_from(r).unwrap_or(0)], |row| {
                row.get::<_, Vec<u8>>(0)
            })?;
            for e in envs {
                if Envelope::decode(&e?).ok().and_then(|x| x.reason) == Some(reason.clone()) {
                    return Err(LedgerError::AlreadyTombstoned(r));
                }
            }
        }
        Ok(())
    }

    /// Append one entry (reserve + write). Must run inside `BEGIN IMMEDIATE`.
    pub fn append(&self, conn: &Connection, req: &AppendRequest) -> Result<Appended> {
        let slot = self.reserve(conn)?;
        self.write(conn, &slot, req)
    }

    /// Write an entry into a reserved slot.
    pub fn write(&self, conn: &Connection, slot: &Slot, req: &AppendRequest) -> Result<Appended> {
        if !OPS.contains(&req.op.as_str()) {
            return Err(LedgerError::InvalidValue(req.op.clone()));
        }
        if !AUTHORS.contains(&req.author.as_str()) {
            return Err(LedgerError::InvalidValue(req.author.clone()));
        }
        if let Some(r) = &req.reaction {
            if !REACTIONS.contains(&r.as_str()) {
                return Err(LedgerError::InvalidValue(r.clone()));
            }
        }
        Self::check_reference(conn, req, slot.seq)?;
        let object_type = match req.envelope.payload_type.as_str() {
            p @ ("record" | "note_version" | "system" | "tombstone" | "outcome") => p,
            other => return Err(LedgerError::InvalidValue(other.into())),
        };
        let env = req.envelope.encode()?;
        let salt = random32()?;
        let ch = hash::content_hash(&salt, &env);
        let entry_id = new_id("led");
        let eh = hash::entry_hash(&EntryInput {
            prev_hash: &slot.prev_hash,
            seq: slot.seq,
            sealed_at_us: slot.sealed_at_ms * 1000,
            author: &req.author,
            content_hash: &ch,
            op: &req.op,
            refers_to_seq: req.refers_to_seq,
            reaction: req.reaction.as_deref(),
            claimed_at_us: req.claimed_at_ms.map(|c| c * 1000),
            entry_id: &entry_id,
        });
        let seq_i = i64::try_from(slot.seq).unwrap_or(i64::MAX);
        conn.exec_cached(
            "INSERT INTO ledger_entries(seq, entry_id, record_id, object_type, object_id, op, refers_to_seq, author, actor,
               reaction, content_hash, salt, payload_json, sealed_at, claimed_at, prev_hash, entry_hash)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
            params![
                seq_i,
                entry_id,
                req.record_id,
                object_type,
                req.object_id,
                req.op,
                req.refers_to_seq.map(|r| i64::try_from(r).unwrap_or(0)),
                req.author,
                req.actor,
                req.reaction,
                ch.as_slice(),
                salt.as_slice(),
                req.payload_json,
                slot.sealed_at_ms,
                req.claimed_at_ms,
                slot.prev_hash.as_slice(),
                eh.as_slice(),
            ],
        )?;
        conn.exec_cached(
            "INSERT INTO ledger_payloads(seq, envelope) VALUES (?1, ?2)",
            params![seq_i, env],
        )?;
        Ok(Appended {
            seq: slot.seq,
            entry_id,
            sealed_at_ms: slot.sealed_at_ms,
            entry_hash: eh,
            day: slot.day.clone(),
        })
    }

    /// Seal an open block (06 §2.3). Must run inside `BEGIN IMMEDIATE`.
    pub fn seal_block(&self, conn: &Connection, day: &str) -> Result<Hash> {
        let (first, status): (i64, String) = conn.query_row(
            "SELECT first_seq, status FROM blocks WHERE day = ?1",
            [day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if status != "open" {
            return Err(LedgerError::DayAlreadySealed(day.into()));
        }
        let mut st = conn.prepare(
            "SELECT seq, entry_hash, sealed_at FROM ledger_entries WHERE seq >= ?1 ORDER BY seq",
        )?;
        let rows = st.query_map([first], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut leaves = Vec::new();
        let mut last = None;
        for (expect, row) in (first..).zip(rows) {
            let (seq, h, at) = row?;
            if seq != expect {
                return Err(LedgerError::NonContiguous(day.into()));
            }
            let d = self.day(at);
            if d == day {
                if i64::try_from(leaves.len()).unwrap_or(i64::MAX) != seq - first {
                    return Err(LedgerError::NonContiguous(day.into()));
                }
                leaves.push(blob32(&h));
                last = Some(seq);
            } else if d.as_str() < day {
                return Err(LedgerError::NonContiguous(day.into()));
            } else {
                break;
            }
        }
        let Some(last) = last else {
            return Err(LedgerError::NonContiguous(day.into()));
        };
        let root = merkle::mth(&leaves);
        let bsalt = random32()?;
        let fp = hash::fingerprint(&bsalt, &root);
        conn.execute(
            "UPDATE blocks SET status = 'sealed', last_seq = ?2, entry_count = ?3, merkle_root = ?4, block_salt = ?5,
               fingerprint = ?6, sealed_at = ?7 WHERE day = ?1",
            params![day, last, last - first + 1, root.as_slice(), bsalt.as_slice(), fp.as_slice(), self.clock.now_ms()],
        )?;
        tracing::info!(
            event = "ledger.block_sealed",
            day,
            entries = last - first + 1
        );
        Ok(fp)
    }

    /// Seal every open block of a past day (midnight timer, start, wake). Returns sealed days.
    pub fn seal_due(&self, conn: &Connection) -> Result<Vec<String>> {
        let today = self.day(self.clock.now_ms());
        let days: Vec<String> = {
            let mut st = conn.prepare(
                "SELECT day FROM blocks WHERE status = 'open' AND day < ?1 ORDER BY day",
            )?;
            let rows = st.query_map([&today], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for d in &days {
            self.seal_block(conn, d)?;
        }
        Ok(days)
    }
}
