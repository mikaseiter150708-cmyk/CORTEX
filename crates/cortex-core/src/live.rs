//! Record Live (04 §12): on/off with a dated gap in the ledger, the heartbeat, the gaps the service
//! finds by itself (`service_down`, `low_disk`), and the read models the daemon and the window share
//! (status, ledger list, blocks, one record).

use crate::db;
use crate::error::{Error, Result};
use crate::ledger::{AppendRequest, Ledger};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// The heartbeat is written every minute; a service that finds it older than this at start was down
/// (04 §12.2).
pub const HEARTBEAT_MS: i64 = 60_000;
/// See [`HEARTBEAT_MS`].
pub const DOWN_AFTER_MS: i64 = 120_000;
/// Below this much free space recording pauses (04 §12.2 `low_disk`).
pub const LOW_DISK_BYTES: u64 = 1024 * 1024 * 1024;

/// Is Record Live on? Default off until the human turns it on.
pub fn is_on(conn: &Connection) -> Result<bool> {
    Ok(db::get_setting(conn, "record_live")?
        .and_then(|v| v.get("on").and_then(Value::as_bool))
        .unwrap_or(false))
}

/// What pauses recording although Record Live is on (`low_disk`), if anything.
pub fn paused_by(conn: &Connection) -> Result<Option<String>> {
    Ok(db::get_setting(conn, "record_live")?.and_then(|v| {
        v.get("paused_by")
            .and_then(Value::as_str)
            .map(str::to_string)
    }))
}

/// Are the watchers to record right now: Record Live is on and nothing pauses it?
pub fn is_recording(conn: &Connection) -> Result<bool> {
    Ok(is_on(conn)? && paused_by(conn)?.is_none())
}

/// The switch as the hub head and `cortex live status` show it.
pub fn state(conn: &Connection) -> Result<Value> {
    let v = db::get_setting(conn, "record_live")?.unwrap_or_else(|| json!({}));
    let on = v.get("on").and_then(Value::as_bool).unwrap_or(false);
    let paused = v.get("paused_by").cloned().unwrap_or(Value::Null);
    let open: Option<(i64, String)> = conn
        .query_row(
            "SELECT started_at, reason FROM live_gaps WHERE ended_at IS NULL ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(json!({
        "on": on,
        "since": v.get("since").cloned().unwrap_or(Value::Null),
        "recording": on && paused.is_null(),
        "paused_by": paused,
        "open_gap": open.map(|(t, reason)| json!({"started_at": t, "reason": reason})),
    }))
}

/// Push doors (proxy, extension) take nothing while Record Live is off or paused: they answer
/// `409 record_live_off` (04 §12.1). Quick capture and `remember` are single acts and do not ask.
pub fn accepts_push(conn: &Connection) -> Result<()> {
    if is_recording(conn)? {
        Ok(())
    } else {
        Err(Error::Invalid("record_live_off".into()))
    }
}

fn open_gap(conn: &Connection) -> Result<Option<(i64, i64)>> {
    Ok(conn
        .query_row(
            "SELECT id, started_at FROM live_gaps WHERE ended_at IS NULL ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Write the "paused" entry and open a `live_gaps` row that started at `started`.
fn begin_gap(conn: &Connection, ledger: &Ledger<'_>, reason: &str, started: i64) -> Result<i64> {
    let mut pairs = vec![
        ("event", "record_live_off".to_string()),
        ("reason", reason.to_string()),
    ];
    if started != ledger.clock.now_ms() && reason == "service_down" {
        pairs.push(("gap_started", crate::clock::rfc3339_ms(started)));
    }
    let a = ledger.append(conn, &AppendRequest::system("capture_paused", &pairs))?;
    conn.execute(
        "INSERT INTO live_gaps(started_at, reason, start_seq) VALUES (?1, ?2, ?3)",
        params![started, reason, i64::try_from(a.seq).unwrap_or(0)],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Write the "resumed" entry with the gap's length and close its row. Returns the seconds.
fn end_gap(conn: &Connection, ledger: &Ledger<'_>, id: i64, started: i64, now: i64) -> Result<i64> {
    let secs = (now - started).max(0) / 1000;
    let a = ledger.append(
        conn,
        &AppendRequest::system(
            "capture_resumed",
            &[
                ("event", "record_live_on".to_string()),
                ("gap_seconds", secs.to_string()),
                ("gap_started", crate::clock::rfc3339_ms(started)),
            ],
        ),
    )?;
    conn.execute(
        "UPDATE live_gaps SET ended_at = ?2, end_seq = ?3 WHERE id = ?1",
        params![id, now, i64::try_from(a.seq).unwrap_or(0)],
    )?;
    Ok(secs)
}

/// Switch Record Live. Off writes `capture_paused` and opens a `live_gaps` row; on writes
/// `capture_resumed` with the gap length and closes it. Must run in a write transaction.
pub fn set(conn: &Connection, ledger: &Ledger<'_>, on: bool, reason: &str) -> Result<Value> {
    let now = ledger.clock.now_ms();
    if is_on(conn)? == on {
        return Ok(json!({"on": on, "changed": false}));
    }
    let mut out = json!({"on": on, "changed": true});
    if on {
        if let Some((id, started)) = open_gap(conn)? {
            out["gap_seconds"] = json!(end_gap(conn, ledger, id, started, now)?);
        } else {
            ledger.append(
                conn,
                &AppendRequest::system(
                    "capture_resumed",
                    &[("event", "record_live_on".to_string())],
                ),
            )?;
        }
    } else {
        if !["user", "service_down", "low_disk"].contains(&reason) {
            return Err(Error::Invalid(format!("unknown gap reason {reason}")));
        }
        // a gap that is already open (recording was paused for low disk space) simply goes on
        if open_gap(conn)?.is_none() {
            begin_gap(conn, ledger, reason, now)?;
        }
    }
    db::set_setting(
        conn,
        "record_live",
        &json!({"on": on, "since": crate::clock::rfc3339_ms(now)}),
        now,
    )?;
    Ok(out)
}

/// The heartbeat: `settings['heartbeat'] = now`, no ledger entry (04 §12.2).
pub fn beat(conn: &Connection, now: i64) -> Result<()> {
    db::set_setting(conn, "heartbeat", &json!(now), now)
}

/// At service start (04 §12.2 `service_down`): if Record Live was on and the last heartbeat is
/// older than [`DOWN_AFTER_MS`], nobody was watching in between. The ledger gets the pair
/// `capture_paused` / `capture_resumed` and `live_gaps` a closed row from the last heartbeat to
/// now. Record Live stays on; the watchers catch the files up, the gap stays. Then the heartbeat is
/// written. Returns the gap's seconds, if there was one. Must run in a write transaction.
pub fn service_started(conn: &Connection, ledger: &Ledger<'_>) -> Result<Option<i64>> {
    let now = ledger.clock.now_ms();
    let last = db::get_setting(conn, "heartbeat")?.and_then(|v| v.as_i64());
    let mut gap = None;
    if let Some(last) = last {
        // a gap that is already open (low disk space) covers the time the service was down
        if is_on(conn)? && now - last > DOWN_AFTER_MS && open_gap(conn)?.is_none() {
            let id = begin_gap(conn, ledger, "service_down", last)?;
            gap = Some(end_gap(conn, ledger, id, last, now)?);
        }
    }
    beat(conn, now)?;
    Ok(gap)
}

/// What [`disk_check`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskChange {
    /// Recording paused: a `low_disk` gap is open.
    Paused,
    /// Space is back: the gap is closed and recording goes on.
    Resumed,
}

/// Low disk space (04 §12.2): with less than [`LOW_DISK_BYTES`] free, recording pauses — a
/// `low_disk` gap opens and the watchers stop until there is room again; then the gap closes.
/// `free = None` (could not be measured) changes nothing. Must run in a write transaction.
pub fn disk_check(
    conn: &Connection,
    ledger: &Ledger<'_>,
    free: Option<u64>,
) -> Result<Option<DiskChange>> {
    let Some(free) = free else { return Ok(None) };
    let now = ledger.clock.now_ms();
    let Some(mut v) = db::get_setting(conn, "record_live")?.filter(|v| v["on"] == json!(true))
    else {
        return Ok(None);
    };
    let paused = v.get("paused_by").and_then(Value::as_str) == Some("low_disk");
    if free < LOW_DISK_BYTES && !paused {
        if open_gap(conn)?.is_none() {
            begin_gap(conn, ledger, "low_disk", now)?;
        }
        v["paused_by"] = json!("low_disk");
        db::set_setting(conn, "record_live", &v, now)?;
        return Ok(Some(DiskChange::Paused));
    }
    if free >= LOW_DISK_BYTES && paused {
        if let Some((id, started)) = open_gap(conn)? {
            end_gap(conn, ledger, id, started, now)?;
        }
        if let Some(m) = v.as_object_mut() {
            m.remove("paused_by");
        }
        db::set_setting(conn, "record_live", &v, now)?;
        return Ok(Some(DiskChange::Resumed));
    }
    Ok(None)
}

/// Free space where `path` lives.
pub trait Disk: Send + Sync {
    /// Bytes free for this user, or `None` when it cannot be told.
    fn free_bytes(&self, path: &std::path::Path) -> Option<u64>;
}

/// Asks `/bin/df -k` (a local system tool; no unsafe system call is needed for it).
#[derive(Debug, Default, Clone, Copy)]
pub struct DfDisk;

/// The "Available" column of `df -k` output, in bytes.
#[must_use]
pub fn parse_df(out: &str) -> Option<u64> {
    let line = out.lines().nth(1)?;
    let kib: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    kib.checked_mul(1024)
}

impl Disk for DfDisk {
    fn free_bytes(&self, path: &std::path::Path) -> Option<u64> {
        // Windows has no `df` (D-104)
        #[cfg(windows)]
        {
            cortex_sys::win::disk_free(path)
        }
        #[cfg(not(windows))]
        {
            let out = std::process::Command::new("/bin/df")
                .arg("-k")
                .arg(path)
                .output()
                .ok()?;
            parse_df(&String::from_utf8_lossy(&out.stdout))
        }
    }
}

/// The gaps of Record Live, newest first: grey bands with their length in the Seals view and the
/// ledger (04 §12.2).
pub fn gaps(conn: &Connection, limit: i64) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT id, started_at, ended_at, reason, start_seq, end_seq FROM live_gaps ORDER BY started_at DESC, id DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit.clamp(1, 1000)], |r| {
        let (started, ended): (i64, Option<i64>) = (r.get(1)?, r.get(2)?);
        Ok(json!({
            "id": r.get::<_, i64>(0)?, "started_at": started, "ended_at": ended,
            "seconds": ended.map(|e| (e - started).max(0) / 1000),
            "reason": r.get::<_, String>(3)?,
            "start_seq": r.get::<_, Option<i64>>(4)?, "end_seq": r.get::<_, Option<i64>>(5)?,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Status for the window and `cortex status`.
pub fn status(conn: &Connection, now_ms: i64) -> Result<Value> {
    let counts = crate::search::counts(conn)?;
    let head: Option<(i64, Vec<u8>, i64)> = conn
        .query_row(
            "SELECT seq, entry_hash, sealed_at FROM ledger_entries ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let last_block: Option<(String, String, Option<i64>)> = conn
        .query_row("SELECT day, status, entry_count FROM blocks WHERE status <> 'open' ORDER BY day DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let open: Option<(String, i64)> = conn
        .query_row("SELECT day, (SELECT count(*) FROM ledger_entries WHERE seq >= first_seq) FROM blocks WHERE status = 'open'", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let running: Vec<Value> = {
        // the minutely Pulse aggregate (12 §6) is bookkeeping, not work to show in the status line
        let mut st = conn.prepare("SELECT id, type, progress, progress_detail FROM jobs WHERE status IN ('running','queued','retry_wait') AND type <> 'pulse_minutely' ORDER BY priority DESC LIMIT 5")?;
        let rows = st.query_map([], |r| {
            Ok(json!({"id": r.get::<_, String>(0)?, "type": r.get::<_, String>(1)?, "progress": r.get::<_, f64>(2)?,
                      "detail": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null)}))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let last_verify: Option<(String, i64)> = conn
        .query_row(
            "SELECT result, finished_at FROM ledger_verifications ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let stamping = crate::stamp::settings(conn)?;
    let demo = is_demo(conn)?;
    Ok(json!({
        "service": "ready",
        "demo": demo,
        "version": crate::VERSION,
        "now": crate::clock::rfc3339_ms(now_ms),
        "counts": counts,
        "head": head.map(|(s, h, t)| json!({"seq": s, "hash": hex::encode(&h)[..12].to_string(), "sealed_at": crate::clock::rfc3339_ms(t)})),
        "open_block": open.map(|(d, n)| json!({"day": d, "entries": n})),
        "last_block": last_block.map(|(d, s, n)| json!({"day": d, "status": s, "entries": n})),
        "jobs": running,
        "record_live": is_on(conn)?,
        "stamping": {"enabled": stamping.enabled, "rfc3161": stamping.rfc3161, "opentimestamps": stamping.ots},
        "last_verify": last_verify.map(|(r, t)| json!({"result": r, "at": crate::clock::rfc3339_ms(t)})),
    }))
}

/// Does the record hold demo material (01 §4.10, T-46): the demo corpus (`demo:` sources) or the
/// invented fixtures of development (`settings.demo.fixture`)? The status line then says DEMO CORPUS.
pub fn is_demo(conn: &Connection) -> Result<bool> {
    let corpus: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sources WHERE path_or_url LIKE 'demo:%')",
        [],
        |r| r.get(0),
    )?;
    let fixture = crate::db::get_setting(conn, "demo.fixture")?
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok(corpus || fixture)
}

/// Ledger entries, newest first.
pub fn ledger_list(conn: &Connection, limit: i64, before: Option<i64>) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT e.seq, e.entry_id, e.op, e.author, e.actor, e.sealed_at, e.claimed_at, e.entry_hash, e.object_type, e.record_id,
                substr(r.text, 1, 140), b.status, r.verified
           FROM ledger_entries e LEFT JOIN records r ON r.id = e.record_id
           LEFT JOIN blocks b ON e.seq BETWEEN b.first_seq AND coalesce(b.last_seq, 9223372036854775807)
          WHERE e.seq < ?1 ORDER BY e.seq DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![before.unwrap_or(i64::MAX), limit.clamp(1, 500)], |r| {
        Ok(json!({
            "seq": r.get::<_, i64>(0)?, "entry_id": r.get::<_, String>(1)?, "op": r.get::<_, String>(2)?,
            "author": r.get::<_, String>(3)?, "actor": r.get::<_, Option<String>>(4)?,
            "sealed_at": r.get::<_, i64>(5)?, "claimed_at": r.get::<_, Option<i64>>(6)?,
            "hash": hex::encode(r.get::<_, Vec<u8>>(7)?), "object": r.get::<_, String>(8)?,
            "record_id": r.get::<_, Option<String>>(9)?, "excerpt": r.get::<_, Option<String>>(10)?,
            "block": r.get::<_, Option<String>>(11)?, "verified": r.get::<_, Option<i64>>(12)?.map(|v| v == 1),
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Day blocks, newest first, with their stamps.
pub fn blocks(conn: &Connection) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT day, first_seq, last_seq, entry_count, status, hex(fingerprint), sealed_at, timestamp_service, timestamped_at,
                (SELECT json_group_array(json_object('service', service, 'provider', provider, 'status', status,
                         'attested_time', attested_time, 'bitcoin_height', bitcoin_height))
                   FROM block_timestamps t WHERE t.day = b.day)
           FROM blocks b ORDER BY day DESC LIMIT 400",
    )?;
    let rows = st.query_map([], |r| {
        Ok(json!({
            "day": r.get::<_, String>(0)?, "first_seq": r.get::<_, i64>(1)?, "last_seq": r.get::<_, Option<i64>>(2)?,
            "entries": r.get::<_, Option<i64>>(3)?, "status": r.get::<_, String>(4)?,
            "fingerprint": r.get::<_, Option<String>>(5)?.map(|s| s.to_lowercase()),
            "sealed_at": r.get::<_, Option<i64>>(6)?, "stamp_service": r.get::<_, Option<String>>(7)?,
            "stamped_at": r.get::<_, Option<i64>>(8)?,
            "stamps": serde_json::from_str::<Value>(&r.get::<_, String>(9)?).unwrap_or(Value::Null),
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One record with its seal (detail column).
pub fn record(conn: &Connection, id: &str) -> Result<Value> {
    let v = conn
        .query_row(
            "SELECT r.id, r.num, r.text, r.speaker, r.speaker_name, r.author, r.kind, r.claimed_at, r.sealed_at, r.created_at,
                    r.verified, r.ledger_seq, r.redacted, r.reaction, c.title, p.name, s.kind, e.entry_id, e.entry_hash, e.op,
                    b.day, b.status, r.version_no, r.conversation_id
               FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id LEFT JOIN projects p ON p.id = r.project_id
               JOIN sources s ON s.id = r.source_id LEFT JOIN ledger_entries e ON e.seq = r.ledger_seq
               LEFT JOIN blocks b ON r.ledger_seq BETWEEN b.first_seq AND coalesce(b.last_seq, 9223372036854775807)
              WHERE r.id = ?1 OR ('rec_' || r.num) = ?1",
            [id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "short": format!("rec_{}", r.get::<_, i64>(1)?), "text": r.get::<_, String>(2)?,
                    "speaker": r.get::<_, String>(3)?, "speaker_name": r.get::<_, Option<String>>(4)?, "author": r.get::<_, String>(5)?,
                    "kind": r.get::<_, Option<String>>(6)?, "claimed_at": r.get::<_, Option<i64>>(7)?, "sealed_at": r.get::<_, i64>(8)?,
                    "created_at": r.get::<_, i64>(9)?, "verified": r.get::<_, i64>(10)? == 1, "seq": r.get::<_, Option<i64>>(11)?,
                    "redacted": r.get::<_, i64>(12)? == 1, "reaction": r.get::<_, Option<String>>(13)?,
                    "conversation": r.get::<_, Option<String>>(14)?, "project": r.get::<_, Option<String>>(15)?,
                    "source": r.get::<_, String>(16)?, "entry_id": r.get::<_, Option<String>>(17)?,
                    "entry_hash": r.get::<_, Option<Vec<u8>>>(18)?.map(hex::encode), "op": r.get::<_, Option<String>>(19)?,
                    "block_day": r.get::<_, Option<String>>(20)?, "block_status": r.get::<_, Option<String>>(21)?,
                    "version": r.get::<_, i64>(22)?,
                    // carry over (spec 25 §5) is chosen at the conversation of an entry
                    "conversation_id": r.get::<_, Option<String>>(23)?,
                }))
            },
        )
        .optional()?;
    let mut v = v.ok_or_else(|| Error::NotFound(id.to_string()))?;
    let rid = v["id"].as_str().unwrap_or_default().to_string();
    v["versions"] = Value::Array(versions(conn, &rid)?);
    v["context"] = Value::Array(context(conn, &rid)?);
    Ok(v)
}

/// HISTORY (08 §5.0): every version of a record, oldest first: walk `version_of` back to the first,
/// then forward through the records that replaced it.
fn versions(conn: &Connection, id: &str) -> Result<Vec<Value>> {
    let mut first = id.to_string();
    for _ in 0..1000 {
        let prev: Option<String> = conn
            .query_row(
                "SELECT version_of FROM records WHERE id = ?1",
                [&first],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        match prev {
            Some(p) => first = p,
            None => break,
        }
    }
    let mut out = Vec::new();
    let mut cur = Some(first);
    while let Some(c) = cur.take() {
        if out.len() >= 1000 {
            break;
        }
        let row = conn
            .query_row(
                "SELECT id, version_no, sealed_at, verified, char_count, is_current, num FROM records WHERE id = ?1",
                [&c],
                |r| {
                    Ok(json!({
                        "id": r.get::<_, String>(0)?, "version": r.get::<_, i64>(1)?, "sealed_at": r.get::<_, i64>(2)?,
                        "verified": r.get::<_, i64>(3)? == 1, "chars": r.get::<_, i64>(4)?, "current": r.get::<_, i64>(5)? == 1,
                        // each version is a record of its own; the entry is named by its first (08 §5.0)
                        "short": format!("rec_{}", r.get::<_, i64>(6)?),
                    }))
                },
            )
            .optional()?;
        let Some(row) = row else { break };
        out.push(row);
        cur = conn
            .query_row(
                "SELECT id FROM records WHERE version_of = ?1 ORDER BY version_no LIMIT 1",
                [&c],
                |r| r.get(0),
            )
            .optional()?;
    }
    Ok(out)
}

/// CONTEXT, the evidence around a record: up to two entries before and after it in the same
/// conversation (current versions only, first 160 characters).
fn context(conn: &Connection, id: &str) -> Result<Vec<Value>> {
    let spot: Option<(Option<String>, Option<i64>)> = conn
        .query_row(
            "SELECT conversation_id, position FROM records WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((Some(conversation), Some(pos))) = spot else {
        return Ok(Vec::new());
    };
    let mut st = conn.prepare(
        "SELECT id, num, position, speaker, author, substr(text, 1, 160), created_at FROM records
          WHERE conversation_id = ?1 AND is_current = 1 AND hidden = 0 AND position BETWEEN ?2 - 2 AND ?2 + 2
          ORDER BY position",
    )?;
    let rows = st.query_map(rusqlite::params![conversation, pos], |r| {
        Ok(json!({
            "id": r.get::<_, String>(0)?, "short": format!("rec_{}", r.get::<_, i64>(1)?), "position": r.get::<_, i64>(2)?,
            "speaker": r.get::<_, String>(3)?, "author": r.get::<_, String>(4)?, "text": r.get::<_, String>(5)?,
            "created_at": r.get::<_, i64>(6)?, "self": r.get::<_, i64>(2)? == pos,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
