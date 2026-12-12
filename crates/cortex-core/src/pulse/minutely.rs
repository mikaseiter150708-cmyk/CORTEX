//! The minutely aggregate of Pulse (`spec/12_pulse_dashboard.md` §6): `pulse_minutely` holds one row
//! per UTC minute with something in it, kept 13 months, so tiles over long spans never scan the
//! record.
//!
//! The service queues the job [`JOB`] once a minute ([`enqueue`]); one run brings the table up to
//! the last complete minute:
//!
//! * **AI usage, recalls, live sessions** are recomputed per minute for the window from the last
//!   finished minute (minus [`OVERLAP_MS`], so rows written a little late still count) to the start
//!   of the current minute. The window is walked one UTC day at a time with fixed arrays of 1,440
//!   minutes: memory stays the same whether one minute or 13 months are filled (spec 20).
//! * **Records ingested** are counted once each by `records.num` (a cursor), in batches of
//!   [`RECORD_BATCH`], by the minute they were sealed in; the record has no index on `sealed_at`
//!   and needs none.
//! * Rows older than 13 calendar months are deleted; done rows of this job older than an hour go
//!   too (a job a minute would otherwise leave half a million rows a year in `jobs`).
//!
//! Energy, water and CO₂ stay `NULL` ("no reliable estimate"): their factors with sources
//! (`pricing_energy.json`) belong to phase 6, and 12 §3 allows no number without a source. Token
//! counts come from the providers' usage fields, so `tokens_estimated` stays 0.
#![allow(
    clippy::many_single_char_names,
    reason = "short names for the columns of one query row and the window bounds"
)]

use crate::db::{get_setting, set_setting, Db};
use crate::{jobs, Error, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;

/// Job type.
pub const JOB: &str = "pulse_minutely";
/// Queue priority: background, below imports and the memory pipeline.
pub const PRIORITY: i64 = 30;
/// Months kept (12 §6).
pub const RETENTION_MONTHS: i64 = 13;
/// Minutes recomputed again on every run.
pub const OVERLAP_MS: i64 = 5 * MINUTE_MS;
/// Records counted per batch.
pub const RECORD_BATCH: i64 = 20_000;
/// One minute.
pub const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;
const PER_DAY: usize = 1_440;
/// Latency samples kept for one minute's p95 (bounded; a minute with more is sampled evenly).
const MAX_SAMPLES: usize = 4_096;
/// Where the job keeps its place.
pub const CURSOR_KEY: &str = "pulse.cursor";

/// What one run did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MinutelyRun {
    /// First minute (UTC ms) recomputed.
    pub from: i64,
    /// End of the window (UTC ms, exclusive): the start of the current minute.
    pub until: i64,
    /// Minute rows written or updated.
    pub minutes: u64,
    /// Records counted into `records_ingested`.
    pub records: u64,
    /// Rows deleted for being older than 13 months.
    pub pruned: u64,
}

/// The start of the minute of `ms`.
#[must_use]
pub fn minute_of(ms: i64) -> i64 {
    ms.div_euclid(MINUTE_MS) * MINUTE_MS
}

/// First minute kept: 13 calendar months (UTC) before `now`.
pub fn retention_start(now: i64) -> Result<i64> {
    let bad = |e: jiff::Error| Error::Invalid(format!("time: {e}"));
    let ts = jiff::Timestamp::from_millisecond(now).map_err(bad)?;
    let utc = jiff::tz::TimeZone::UTC;
    let back = utc
        .to_datetime(ts)
        .checked_sub(jiff::Span::new().months(RETENTION_MONTHS))
        .map_err(bad)?
        .to_zoned_datetime(utc)
        .map_err(bad)?;
    Ok(minute_of(back.timestamp().as_millisecond()))
}

/// Queue a run unless one is already waiting.
pub fn enqueue(conn: &Connection, now: i64) -> Result<String> {
    jobs::enqueue(conn, JOB, &json!({}), PRIORITY, Some(JOB), now)
}

#[derive(Debug, Clone, Copy, Default)]
struct Cursor {
    /// Minutes before this one are finished.
    done_until: Option<i64>,
    /// Records with a `num` up to this one are counted.
    record_num: i64,
    /// `ai_usage` rows up to this id are in the table (a row written later for a finished minute,
    /// such as an imported history, makes its day be recomputed).
    usage_id: i64,
}

fn load_cursor(conn: &Connection) -> Result<Cursor> {
    let v = get_setting(conn, CURSOR_KEY)?.unwrap_or_default();
    Ok(Cursor {
        done_until: v.get("done_until").and_then(serde_json::Value::as_i64),
        record_num: v
            .get("record_num")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0),
        usage_id: v
            .get("usage_id")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0),
    })
}

fn save_cursor(conn: &Connection, c: Cursor, now: i64) -> Result<()> {
    set_setting(
        conn,
        CURSOR_KEY,
        &json!({"done_until": c.done_until, "record_num": c.record_num, "usage_id": c.usage_id}),
        now,
    )
}

/// One UTC day of minutes in fixed arrays.
struct Day {
    start: i64,
    tokens_in: Vec<i64>,
    tokens_out: Vec<i64>,
    cost_usd: Vec<f64>,
    recalls: Vec<i64>,
    samples: Vec<Vec<i64>>,
    sessions: Vec<i64>,
}

impl Day {
    fn new(start: i64) -> Self {
        Self {
            start,
            tokens_in: vec![0; PER_DAY],
            tokens_out: vec![0; PER_DAY],
            cost_usd: vec![0.0; PER_DAY],
            recalls: vec![0; PER_DAY],
            samples: vec![Vec::new(); PER_DAY],
            sessions: vec![0; PER_DAY],
        }
    }
    fn slot(&self, ms: i64) -> Option<usize> {
        let i = (ms - self.start).div_euclid(MINUTE_MS);
        usize::try_from(i).ok().filter(|&i| i < PER_DAY)
    }
}

/// p95 by nearest rank (the same rule as the `RECALL_LATENCY` tile).
#[must_use]
pub fn nearest_rank(sorted: &[i64], p: f64) -> Option<i64> {
    if sorted.is_empty() {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a rank inside a bounded list"
    )]
    let rank = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted.get(rank - 1).copied()
}

/// Recompute `[from, until)` (both minute starts) and write the rows.
fn recompute(conn: &Connection, from: i64, until: i64) -> Result<u64> {
    let mut written = 0u64;
    let mut day_start = from.div_euclid(DAY_MS) * DAY_MS;
    while day_start < until {
        let a = from.max(day_start);
        let b = until.min(day_start + DAY_MS);
        let mut d = Day::new(day_start);
        {
            let mut st = conn.prepare_cached(
                "SELECT at, tokens_in + tokens_cache_write, tokens_out, cost_usd FROM ai_usage WHERE at >= ?1 AND at < ?2",
            )?;
            let mut rows = st.query(params![a, b])?;
            while let Some(r) = rows.next()? {
                if let Some(i) = d.slot(r.get(0)?) {
                    d.tokens_in[i] += r.get::<_, i64>(1)?;
                    d.tokens_out[i] += r.get::<_, i64>(2)?;
                    d.cost_usd[i] += r.get::<_, f64>(3)?;
                }
            }
        }
        {
            let mut st = conn.prepare_cached(
                "SELECT created_at, latency_ms FROM recall_log WHERE created_at >= ?1 AND created_at < ?2",
            )?;
            let mut rows = st.query(params![a, b])?;
            while let Some(r) = rows.next()? {
                if let Some(i) = d.slot(r.get(0)?) {
                    d.recalls[i] += 1;
                    // a minute with more recalls than this takes its p95 from the first ones
                    if d.samples[i].len() < MAX_SAMPLES {
                        d.samples[i].push(r.get(1)?);
                    }
                }
            }
        }
        {
            // a session of a live source is live in every minute from its first to its last
            // message; sessions longer than a day count from the day before the window on
            let mut st = conn.prepare_cached(
                "SELECT c.started_at, c.ended_at FROM conversations c
                   JOIN sources s ON s.id = c.source_id JOIN source_kinds k ON k.kind = s.kind
                  WHERE k.live = 1 AND c.started_at < ?2 AND c.started_at >= ?1 - 86400000 AND c.ended_at >= ?1",
            )?;
            let mut rows = st.query(params![a, b])?;
            while let Some(r) = rows.next()? {
                let s: i64 = r.get(0)?;
                let e: i64 = r.get(1)?;
                let (Some(i0), Some(i1)) = (d.slot(s.max(a)), d.slot(e.min(b - 1))) else {
                    continue;
                };
                for v in &mut d.sessions[i0..=i1] {
                    *v += 1;
                }
            }
        }
        // the recomputed columns of the window start from zero; records_ingested is the cursor's
        conn.execute(
            "UPDATE pulse_minutely SET tokens_in = 0, tokens_out = 0, cost_minor = 0, recalls = 0,
                    recall_p95_ms = NULL, sessions_live = 0 WHERE minute_at >= ?1 AND minute_at < ?2",
            params![a, b],
        )?;
        let mut up = conn.prepare_cached(
            "INSERT INTO pulse_minutely(minute_at, tokens_in, tokens_out, cost_minor, recalls, recall_p95_ms, sessions_live)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(minute_at) DO UPDATE SET tokens_in = excluded.tokens_in, tokens_out = excluded.tokens_out,
               cost_minor = excluded.cost_minor, recalls = excluded.recalls, recall_p95_ms = excluded.recall_p95_ms,
               sessions_live = excluded.sessions_live",
        )?;
        for i in 0..PER_DAY {
            let empty = d.tokens_in[i] == 0
                && d.tokens_out[i] == 0
                && d.cost_usd[i] == 0.0
                && d.recalls[i] == 0
                && d.sessions[i] == 0;
            if empty {
                continue;
            }
            let s = &mut d.samples[i];
            s.sort_unstable();
            #[allow(
                clippy::cast_possible_truncation,
                reason = "cents of one minute fit in i64"
            )]
            let cents = (d.cost_usd[i] * 100.0).round() as i64;
            let m = day_start + i64::try_from(i).unwrap_or(0) * MINUTE_MS;
            up.execute(params![
                m,
                d.tokens_in[i],
                d.tokens_out[i],
                cents,
                d.recalls[i],
                nearest_rank(s, 0.95),
                d.sessions[i]
            ])?;
            written += 1;
        }
        conn.execute(
            "DELETE FROM pulse_minutely WHERE minute_at >= ?1 AND minute_at < ?2 AND tokens_in = 0 AND tokens_out = 0
               AND cost_minor = 0 AND recalls = 0 AND records_ingested = 0 AND sessions_live = 0",
            params![a, b],
        )?;
        day_start += DAY_MS;
    }
    Ok(written)
}

/// Count the records after the cursor into the minutes they were sealed in; one batch per call.
/// Returns (records seen, last `num`).
fn count_records(conn: &Connection, after: i64, keep_from: i64, batch: i64) -> Result<(u64, i64)> {
    let mut st = conn.prepare_cached(
        "SELECT num, sealed_at FROM records WHERE num > ?1 ORDER BY num LIMIT ?2",
    )?;
    let mut rows = st.query(params![after, batch])?;
    let mut by_minute: BTreeMap<i64, i64> = BTreeMap::new();
    let mut last = after;
    let mut n = 0u64;
    while let Some(r) = rows.next()? {
        last = r.get(0)?;
        n += 1;
        let m = minute_of(r.get(1)?);
        if m >= keep_from {
            *by_minute.entry(m).or_insert(0) += 1;
        }
    }
    let mut up = conn.prepare_cached(
        "INSERT INTO pulse_minutely(minute_at, records_ingested) VALUES (?1, ?2)
         ON CONFLICT(minute_at) DO UPDATE SET records_ingested = records_ingested + excluded.records_ingested",
    )?;
    for (m, c) in by_minute {
        up.execute(params![m, c])?;
    }
    Ok((n, last))
}

/// Bring `pulse_minutely` up to the start of the current minute. Each step is its own short
/// transaction on the writer, so other writers wait at most one day of minutes or one batch.
pub fn run(db: &Db, now: i64) -> Result<MinutelyRun> {
    run_batched(db, now, RECORD_BATCH)
}

/// [`run`] with another batch size for the records (tests).
pub fn run_batched(db: &Db, now: i64, batch: i64) -> Result<MinutelyRun> {
    let until = minute_of(now);
    let keep_from = retention_start(now)?;
    let mut cursor = load_cursor(&db.writer())?;
    let from = cursor
        .done_until
        .map_or(keep_from, |d| (d - OVERLAP_MS).max(keep_from))
        .min(until);
    let mut out = MinutelyRun {
        from,
        until,
        ..MinutelyRun::default()
    };
    // usage rows that arrived after their minutes were finished: their days again, one at a time
    {
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let newest: i64 = tx.query_row("SELECT coalesce(max(id), 0) FROM ai_usage", [], |r| {
            r.get(0)
        })?;
        let days: Vec<i64> = {
            let mut st = tx.prepare(
                "SELECT DISTINCT (at / 86400000) * 86400000 FROM ai_usage WHERE id > ?1 AND id <= ?2 AND at < ?3 AND at >= ?4",
            )?;
            let rows = st.query_map(params![cursor.usage_id, newest, from, keep_from], |r| {
                r.get(0)
            })?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for d in days {
            out.minutes += recompute(&tx, d.max(keep_from), (d + DAY_MS).min(from))?;
        }
        cursor.usage_id = newest;
        save_cursor(&tx, cursor, now)?;
        tx.commit()?;
    }
    // a day of minutes per transaction
    let mut a = from;
    while a < until {
        let b = until.min((a.div_euclid(DAY_MS) + 1) * DAY_MS);
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        out.minutes += recompute(&tx, a, b)?;
        cursor.done_until = Some(b);
        save_cursor(&tx, cursor, now)?;
        tx.commit()?;
        a = b;
    }
    if cursor.done_until.is_none() {
        cursor.done_until = Some(until);
    }
    loop {
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (n, last) = count_records(&tx, cursor.record_num, keep_from, batch)?;
        cursor.record_num = last;
        save_cursor(&tx, cursor, now)?;
        tx.commit()?;
        out.records += n;
        if n < u64::try_from(batch).unwrap_or(u64::MAX) {
            break;
        }
    }
    let w = db.writer();
    let pruned = w.execute(
        "DELETE FROM pulse_minutely WHERE minute_at < ?1",
        [keep_from],
    )?;
    out.pruned = u64::try_from(pruned).unwrap_or(0);
    // earlier runs of this job: done rows older than an hour are of no use to anyone
    w.execute(
        "DELETE FROM jobs WHERE type = ?1 AND status = 'done' AND finished_at < ?2",
        params![JOB, now - 3_600_000],
    )?;
    Ok(out)
}
