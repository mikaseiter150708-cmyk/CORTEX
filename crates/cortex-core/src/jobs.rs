//! Job queue (04 §3): everything lives in `jobs`; priorities with ageing, leases, pause/resume,
//! cancel, exponential backoff, crash-loop detection after restarts.

use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

/// Priorities of 04 §3.2.
pub mod prio {
    /// Push sources, live tail.
    pub const LIVE: i64 = 100;
    /// Not mine, exclusions.
    pub const PRIVACY: i64 = 90;
    /// Imports started by the human.
    pub const USER_IMPORT: i64 = 80;
    /// Backlog during onboarding / Record Live on.
    pub const BACKLOG: i64 = 60;
    /// Chunking.
    pub const CHUNK: i64 = 40;
}

/// Lease length; renewed while working.
pub const LEASE_MS: i64 = 30_000;

/// A job row.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Job {
    /// `job_…`
    pub id: String,
    /// Type.
    #[serde(rename = "type")]
    pub kind: String,
    /// Payload.
    pub payload: Value,
    /// Status.
    pub status: String,
    /// Priority.
    pub priority: i64,
    /// 0..1
    pub progress: f64,
    /// Detail.
    pub progress_detail: Value,
    /// Checkpoint.
    pub checkpoint: Value,
    /// Attempts so far.
    pub attempts: i64,
    /// Error text.
    pub error: Option<String>,
    /// Error code.
    pub error_code: Option<String>,
    /// Created, ms.
    pub created_at: i64,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Job> {
    let j = |i: usize| -> rusqlite::Result<Value> {
        Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or(Value::Null))
    };
    Ok(Job {
        id: r.get(0)?,
        kind: r.get(1)?,
        payload: j(2)?,
        status: r.get(3)?,
        priority: r.get(4)?,
        progress: r.get(5)?,
        progress_detail: j(6)?,
        checkpoint: j(7)?,
        attempts: r.get(8)?,
        error: r.get(9)?,
        error_code: r.get(10)?,
        created_at: r.get(11)?,
    })
}

const COLS: &str = "id, type, payload, status, priority, progress, progress_detail, checkpoint, attempts, error, error_code, created_at";

/// Enqueue; returns the existing active job if `dedupe_key` is already queued or running.
pub fn enqueue(
    conn: &Connection,
    kind: &str,
    payload: &Value,
    priority: i64,
    dedupe_key: Option<&str>,
    now: i64,
) -> Result<String> {
    if let Some(k) = dedupe_key {
        if let Some(id) = conn
            .query_row(
                "SELECT id FROM jobs WHERE dedupe_key = ?1 AND status NOT IN ('done','failed','cancelled')",
                [k],
                |r| r.get(0),
            )
            .optional()?
        {
            return Ok(id);
        }
    }
    let id = new_id("job");
    conn.execute(
        "INSERT INTO jobs(id, type, payload, priority, dedupe_key, source_id, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![id, kind, payload.to_string(), priority, dedupe_key, payload.get("source_id").and_then(Value::as_str), now],
    )?;
    Ok(id)
}

/// Load one job.
pub fn get(conn: &Connection, id: &str) -> Result<Job> {
    conn.query_row(&format!("SELECT {COLS} FROM jobs WHERE id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| Error::NotFound(id.into()))
}

/// Jobs, newest first.
pub fn list(conn: &Connection, all: bool) -> Result<Vec<Job>> {
    let filter = if all {
        ""
    } else {
        "WHERE status NOT IN ('done','cancelled')"
    };
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM jobs {filter} ORDER BY created_at DESC LIMIT 200"
    ))?;
    let rows = st.query_map([], row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Effective priority with ageing: +5 per 30 min waiting, at most 79 (04 §3.2).
#[must_use]
pub fn effective_priority(priority: i64, created_at: i64, now: i64) -> i64 {
    if priority >= 80 {
        return priority;
    }
    let aged = priority + 5 * ((now - created_at).max(0) / 1_800_000);
    aged.min(79).max(priority)
}

/// Pick the next due job and lease it. Global pause (`jobs.paused`) leaves only priority 100.
pub fn claim(conn: &Connection, owner: &str, now: i64) -> Result<Option<Job>> {
    claim_with(conn, owner, now, false)
}

/// Like [`claim`]; with `hold_background` the background jobs wait as under the global pause
/// (critical memory pressure, 20 §3.6): only priority 100 is picked. Nothing is written for it,
/// so the jobs go on by themselves when the pressure is over.
pub fn claim_with(
    conn: &Connection,
    owner: &str,
    now: i64,
    hold_background: bool,
) -> Result<Option<Job>> {
    let paused = hold_background
        || crate::db::get_setting(conn, "jobs.paused")?
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM jobs WHERE (status = 'queued' OR (status = 'retry_wait' AND next_run_at <= ?1))"
    ))?;
    let rows: Vec<Job> = st
        .query_map([now], row)?
        .collect::<std::result::Result<_, _>>()?;
    let pick = rows
        .into_iter()
        .filter(|j| !paused || j.priority >= prio::LIVE)
        .max_by_key(|j| {
            (
                effective_priority(j.priority, j.created_at, now),
                -j.created_at,
            )
        });
    let Some(job) = pick else { return Ok(None) };
    conn.execute(
        "UPDATE jobs SET status = 'running', lease_owner = ?2, lease_until = ?3, started_at = coalesce(started_at, ?4) WHERE id = ?1",
        params![job.id, owner, now + LEASE_MS, now],
    )?;
    get(conn, &job.id).map(Some)
}

/// Write progress and checkpoint (in the caller's transaction, 04 §S9 batch rule).
pub fn checkpoint(
    conn: &Connection,
    id: &str,
    progress: f64,
    detail: &Value,
    cp: &Value,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET progress = ?2, progress_detail = ?3, checkpoint = ?4, lease_until = ?5 WHERE id = ?1",
        params![id, progress.clamp(0.0, 1.0), detail.to_string(), cp.to_string(), now + LEASE_MS],
    )?;
    Ok(())
}

/// Current status (workers check it between batches).
pub fn status(conn: &Connection, id: &str) -> Result<String> {
    Ok(conn.query_row("SELECT status FROM jobs WHERE id = ?1", [id], |r| r.get(0))?)
}

/// Finish.
pub fn done(conn: &Connection, id: &str, detail: &Value, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status = 'done', progress = 1, progress_detail = ?2, finished_at = ?3, lease_owner = NULL, lease_until = NULL WHERE id = ?1",
        params![id, detail.to_string(), now],
    )?;
    Ok(())
}

/// Let a job wait without using up an attempt (spec 22 §5 "Waiting for memory", 05 §2.4 battery
/// and CPU load): `retry_wait` until `now + retry_ms`, with the reason for Activity.
pub fn defer(
    conn: &Connection,
    id: &str,
    code: &str,
    msg: &str,
    retry_ms: i64,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status = 'retry_wait', next_run_at = ?2, error_kind = 'transient', error_code = ?3, error = ?4,
           lease_owner = NULL, lease_until = NULL WHERE id = ?1",
        params![id, now + retry_ms.max(1_000), code, msg],
    )?;
    Ok(())
}

/// Error class of 04 §3.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Retry with backoff.
    Transient,
    /// Fail now.
    Permanent,
    /// Wait for the human.
    NeedsUser,
}

/// Backoff: `min(30 min, 5 s × 2^(attempts-1)) × (1 ± 0.2)`, or `Retry-After` (≤ 1 h).
#[must_use]
pub fn backoff_ms(attempts: i64, retry_after_ms: Option<i64>, jitter: f64) -> i64 {
    if let Some(r) = retry_after_ms {
        return r.min(3_600_000);
    }
    let base = (5_000i64 << (attempts - 1).clamp(0, 20)).min(1_800_000);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "milliseconds well inside f64"
    )]
    let v = (base as f64 * (1.0 + jitter.clamp(-0.2, 0.2))) as i64;
    v
}

/// Record a failure.
pub fn fail(
    conn: &Connection,
    id: &str,
    kind: ErrorKind,
    code: &str,
    msg: &str,
    retry_after_ms: Option<i64>,
    now: i64,
) -> Result<()> {
    let (attempts, max): (i64, i64) = conn.query_row(
        "SELECT attempts + 1, max_attempts FROM jobs WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let (status, next) = match kind {
        ErrorKind::Transient if attempts < max => {
            use rand::Rng;
            let j: f64 = rand::thread_rng().gen_range(-0.2..=0.2);
            (
                "retry_wait",
                Some(now + backoff_ms(attempts, retry_after_ms, j)),
            )
        }
        ErrorKind::NeedsUser => ("blocked", None),
        _ => ("failed", None),
    };
    let ek = match kind {
        ErrorKind::Transient => "transient",
        ErrorKind::Permanent => "permanent",
        ErrorKind::NeedsUser => "needs_user",
    };
    conn.execute(
        "UPDATE jobs SET status = ?2, attempts = ?3, next_run_at = ?4, error_kind = ?5, error_code = ?6, error = ?7,
           lease_owner = NULL, lease_until = NULL, finished_at = CASE WHEN ?2 = 'failed' THEN ?8 ELSE finished_at END WHERE id = ?1",
        params![id, status, attempts, next, ek, code, msg, now],
    )?;
    Ok(())
}

/// Pause, resume or cancel (04 §3.4).
pub fn set_state(conn: &Connection, id: &str, action: &str) -> Result<()> {
    let (from, to) = match action {
        "pause" => ("('queued','running','retry_wait')", "paused"),
        "resume" => ("('paused','blocked')", "queued"),
        "cancel" => (
            "('queued','running','retry_wait','paused','blocked')",
            "cancelled",
        ),
        a => return Err(Error::Invalid(format!("unknown job action {a}"))),
    };
    let n = conn.execute(&format!("UPDATE jobs SET status = ?2, lease_owner = NULL, lease_until = NULL WHERE id = ?1 AND status IN {from}"), params![id, to])?;
    if n == 0 {
        return Err(Error::Invalid(format!("job {id} cannot {action} now")));
    }
    Ok(())
}

/// Restart safety (04 §3.5): expired running jobs go back to the queue; the third restart without
/// progress (same checkpoint) fails the job with `E_CRASH_LOOP`.
pub fn recover(conn: &Connection, now: i64) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT id, checkpoint, progress_detail FROM jobs WHERE status = 'running' AND (lease_until IS NULL OR lease_until < ?1)")?;
    let rows: Vec<(String, String, String)> = st
        .query_map([now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut failed = Vec::new();
    for (id, cp, detail) in rows {
        let mut d: Value = serde_json::from_str(&detail).unwrap_or_else(|_| serde_json::json!({}));
        let same = d.get("crash_checkpoint").and_then(Value::as_str) == Some(cp.as_str());
        let crashes = if same {
            d.get("crashes").and_then(Value::as_i64).unwrap_or(0) + 1
        } else {
            1
        };
        d["crashes"] = serde_json::json!(crashes);
        d["crash_checkpoint"] = serde_json::json!(cp);
        if crashes >= 3 {
            conn.execute(
                "UPDATE jobs SET status = 'failed', error_kind = 'permanent', error_code = 'E_CRASH_LOOP', progress_detail = ?2,
                   error = 'crashed three times without progress', finished_at = ?3, lease_owner = NULL, lease_until = NULL WHERE id = ?1",
                params![id, d.to_string(), now],
            )?;
            failed.push(id);
        } else {
            conn.execute("UPDATE jobs SET status = 'queued', progress_detail = ?2, lease_owner = NULL, lease_until = NULL WHERE id = ?1", params![id, d.to_string()])?;
        }
    }
    Ok(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t46_backoff_sequence() {
        let seq: Vec<i64> = (1..=6).map(|a| backoff_ms(a, None, 0.0)).collect();
        assert_eq!(seq, [5_000, 10_000, 20_000, 40_000, 80_000, 160_000]);
        assert_eq!(backoff_ms(3, Some(30_000), 0.1), 30_000);
        assert_eq!(backoff_ms(30, None, 0.0), 1_800_000);
        assert!(
            (4_000..=6_000).contains(&backoff_ms(1, None, 0.2))
                && backoff_ms(1, None, -0.2) == 4_000
        );
    }

    #[test]
    fn ageing_caps_below_live() {
        assert_eq!(effective_priority(60, 0, 3 * 1_800_000), 75);
        assert_eq!(effective_priority(60, 0, 100 * 1_800_000), 79);
        assert_eq!(effective_priority(100, 0, 0), 100);
    }
}
