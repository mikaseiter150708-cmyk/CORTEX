//! The data behind the Pulse hero band (spec 12 §4): one small object per scene, read from local
//! tables only, plus the events that set off a Burst. The particles themselves are drawn in the
//! window (`app/src/pulse/hero/`); this module only says how bright, how fast, how high.
//!
//! | scene   | numbers                                                             |
//! |---------|---------------------------------------------------------------------|
//! | Core    | tokens per minute (last 5 min), live sessions, recalls in the last minute |
//! | Flow    | ingest rate (records per minute, last hour), memory growth (7 days)  |
//! | Beams   | one beam per active agent, height = its tokens of the last 5 minutes |
//! | Terrain | records per day (90 days) × space, each peak named after the day's most frequent space |
//! | Burst   | new lesson, block stamped, budget reached — since a cursor           |
//!
//! Every number has its SQL here, so a test can check it against a reference query.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::if_not_else,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::map_unwrap_or,
    reason = "SQL rows read into tuples, answers built up from parts, paths compared as the transcript writes them"
)]

use crate::error::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::BTreeMap;

/// Minute in ms.
pub const MINUTE: i64 = 60_000;
/// Day in ms.
pub const DAY: i64 = 86_400_000;
/// Days of the terrain.
pub const TERRAIN_DAYS: i64 = 90;
/// Peaks labelled on the terrain.
pub const PEAKS: usize = 6;
/// A session counts as live while its last message is younger than this (04 §12: at rest after 10 min).
pub const LIVE_WINDOW: i64 = 10 * MINUTE;
/// Seconds between two scenes in "Auto" (12 §4).
pub const AUTO_SECONDS: u32 = 45;

/// Core: a ring around a glowing core.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Core {
    /// Tokens per minute over the last five minutes (agents' records and model usage).
    pub tokens_per_min: f64,
    /// Conversations with a message in the last ten minutes, not yet at rest.
    pub sessions_live: i64,
    /// Recalls in the last minute (points shoot into the core).
    pub recalls_last_min: i64,
}

/// Flow: diagonal bands of particles.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flow {
    /// Records sealed per minute over the last hour.
    pub ingest_per_min: f64,
    /// Records of the last seven days.
    pub growth_7d: i64,
    /// Records of the seven days before.
    pub growth_prev_7d: i64,
}

/// One beam.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Beam {
    /// Source kind of the agent (`claude_code`, `codex_cli`, …).
    pub agent: String,
    /// Its label.
    pub label: String,
    /// Tokens of its records in the last five minutes.
    pub tokens_5m: i64,
}

/// One labelled peak of the terrain.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Peak {
    /// Local day.
    pub day: String,
    /// Records of the day.
    pub total: i64,
    /// The day's most frequent space (`Unsorted` when none).
    pub label: String,
}

/// Terrain: a point grid, x = day, y = space.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Terrain {
    /// The 90 days, oldest first.
    pub days: Vec<String>,
    /// Row names (spaces; `Unsorted` last).
    pub spaces: Vec<String>,
    /// Counts, `cells[space * days.len() + day]`.
    pub cells: Vec<i64>,
    /// Highest days, labelled.
    pub peaks: Vec<Peak>,
}

/// Something that sets off a Burst.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    /// `lesson`, `stamped` or `budget`.
    pub kind: &'static str,
    /// When (ms).
    pub at: i64,
    /// Ticker line.
    pub line: String,
}

/// Everything the hero band needs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hero {
    /// Core.
    pub core: Core,
    /// Flow.
    pub flow: Flow,
    /// Beams.
    pub beams: Vec<Beam>,
    /// Terrain.
    pub terrain: Terrain,
    /// Bursts since the cursor.
    pub events: Vec<Event>,
    /// Pass back as `since` to get only newer events.
    pub cursor: i64,
    /// Seconds per scene in Auto.
    pub auto_seconds: u32,
}

fn as_f64(n: i64) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "counts")]
    let f = n as f64;
    f
}

/// The Core numbers at `now`.
pub fn core(c: &Connection, now: i64) -> Result<Core> {
    let rec_tokens: i64 = c.query_row(
        "SELECT coalesce(sum(r.token_count), 0) FROM records r JOIN conversations v ON v.id = r.conversation_id
          WHERE r.created_at > ?1 AND r.created_at <= ?2 AND r.speaker IN ('assistant','machine')",
        params![now - 5 * MINUTE, now],
        |r| r.get(0),
    )?;
    let ai_tokens: i64 = c.query_row(
        "SELECT coalesce(sum(tokens_in + tokens_out), 0) FROM ai_usage WHERE at > ?1 AND at <= ?2",
        params![now - 5 * MINUTE, now],
        |r| r.get(0),
    )?;
    let sessions_live = c.query_row(
        "SELECT count(*) FROM conversations WHERE ended_at > ?1 AND resting = 0",
        [now - LIVE_WINDOW],
        |r| r.get(0),
    )?;
    let recalls_last_min = c.query_row(
        "SELECT count(*) FROM recall_log WHERE created_at > ?1 AND created_at <= ?2",
        params![now - MINUTE, now],
        |r| r.get(0),
    )?;
    Ok(Core {
        tokens_per_min: as_f64(rec_tokens + ai_tokens) / 5.0,
        sessions_live,
        recalls_last_min,
    })
}

/// The Flow numbers at `now`.
pub fn flow(c: &Connection, now: i64) -> Result<Flow> {
    let count = |from: i64, to: i64| -> Result<i64> {
        Ok(c.query_row(
            "SELECT count(*) FROM records WHERE sealed_at > ?1 AND sealed_at <= ?2",
            params![from, to],
            |r| r.get(0),
        )?)
    };
    let hour = count(now - 60 * MINUTE, now)?;
    Ok(Flow {
        ingest_per_min: as_f64(hour) / 60.0,
        growth_7d: count(now - 7 * DAY, now)?,
        growth_prev_7d: count(now - 14 * DAY, now - 7 * DAY)?,
    })
}

/// One beam per agent with records in the last five minutes (sources of a live coding/chat kind).
pub fn beams(c: &Connection, now: i64) -> Result<Vec<Beam>> {
    let mut st = c.prepare(
        "SELECT s.kind, k.label, sum(r.token_count) FROM records r JOIN sources s ON s.id = r.source_id
           JOIN source_kinds k ON k.kind = s.kind
          WHERE r.created_at > ?1 AND r.created_at <= ?2 AND k.live = 1 AND k.family NOT IN ('notes','files','capture')
          GROUP BY s.kind ORDER BY 3 DESC, s.kind",
    )?;
    let v = st
        .query_map(params![now - 5 * MINUTE, now], |r| {
            Ok(Beam {
                agent: r.get(0)?,
                label: r.get(1)?,
                tokens_5m: r.get(2)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(v)
}

/// The terrain of the 90 days that end on `today` (local day, `YYYY-MM-DD`).
pub fn terrain(c: &Connection, today: &str) -> Result<Terrain> {
    let end = jiff::civil::Date::strptime("%Y-%m-%d", today)
        .map_err(|e| crate::Error::Invalid(format!("day {today}: {e}")))?;
    let mut days = Vec::new();
    for i in (0..TERRAIN_DAYS).rev() {
        let d = end
            .checked_sub(jiff::Span::new().days(i))
            .map_err(|e| crate::Error::Invalid(e.to_string()))?;
        days.push(d.strftime("%Y-%m-%d").to_string());
    }
    let first = days.first().cloned().unwrap_or_default();
    let mut st = c.prepare(
        "SELECT r.local_day, coalesce(s.name, 'Unsorted'), count(*) FROM records r LEFT JOIN spaces s ON s.id = r.space_id
          WHERE r.local_day >= ?1 AND r.local_day <= ?2 AND r.is_current = 1 AND r.hidden = 0
          GROUP BY 1, 2",
    )?;
    let rows: Vec<(String, String, i64)> = st
        .query_map(params![first, today], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut names: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
    names.sort_by(|a, b| (a == "Unsorted").cmp(&(b == "Unsorted")).then(a.cmp(b)));
    names.dedup();
    let di: BTreeMap<&str, usize> = days
        .iter()
        .enumerate()
        .map(|(i, d)| (d.as_str(), i))
        .collect();
    let si: BTreeMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(i, d)| (d.as_str(), i))
        .collect();
    let mut cells = vec![0i64; names.len() * days.len()];
    // per day: total and the most frequent space (ties: the name first in the alphabet)
    let mut per_day: BTreeMap<&str, (i64, String, i64)> = BTreeMap::new();
    for (d, s, n) in &rows {
        if let (Some(&x), Some(&y)) = (di.get(d.as_str()), si.get(s.as_str())) {
            cells[y * days.len() + x] += n;
        }
        let e = per_day.entry(d.as_str()).or_insert((0, String::new(), -1));
        e.0 += n;
        if *n > e.2 || (*n == e.2 && *s < e.1) {
            e.1.clone_from(s);
            e.2 = *n;
        }
    }
    let mut peaks: Vec<Peak> = per_day
        .into_iter()
        .map(|(d, (total, label, _))| Peak {
            day: d.to_string(),
            total,
            label,
        })
        .collect();
    peaks.sort_by(|a, b| b.total.cmp(&a.total).then(a.day.cmp(&b.day)));
    peaks.truncate(PEAKS);
    Ok(Terrain {
        days,
        spaces: names,
        cells,
        peaks,
    })
}

/// Events after `since` (ms), oldest first: new lessons, stamped blocks, a monthly budget reached.
pub fn events(c: &Connection, since: i64, now: i64, tz: &jiff::tz::TimeZone) -> Result<Vec<Event>> {
    let mut out = Vec::new();
    let mut st = c.prepare(
        "SELECT created_at, title FROM lessons WHERE created_at > ?1 AND created_at <= ?2 ORDER BY created_at",
    )?;
    for r in st.query_map(params![since, now], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })? {
        let (at, title) = r?;
        out.push(Event {
            kind: "lesson",
            at,
            line: format!("NEW LESSON · {title}"),
        });
    }
    let mut st = c.prepare(
        "SELECT timestamped_at, day FROM blocks WHERE timestamped_at > ?1 AND timestamped_at <= ?2 ORDER BY timestamped_at",
    )?;
    for r in st.query_map(params![since, now], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })? {
        let (at, day) = r?;
        out.push(Event {
            kind: "stamped",
            at,
            line: format!("BLOCK {day} STAMPED"),
        });
    }
    // budget: the first usage row of a month that takes an account over its cap
    let mut st = c.prepare(
        "SELECT a.id, a.provider, a.monthly_cap, u.at, u.cost_usd FROM ai_accounts a JOIN ai_usage u ON u.account_id = a.id
          WHERE a.monthly_cap IS NOT NULL AND u.at > ?1 AND u.at <= ?2 ORDER BY u.at",
    )?;
    let rows: Vec<(String, String, f64, i64, f64)> = st
        .query_map(params![since, now], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    for (acc, provider, cap, at, cost) in rows {
        let month_start = crate::llm::budget::period(at, tz)?.month_start_ms;
        let before: f64 = c.query_row(
            "SELECT coalesce(sum(cost_usd), 0) FROM ai_usage WHERE account_id = ?1 AND at >= ?2 AND at < ?3",
            params![acc, month_start, at],
            |r| r.get(0),
        )?;
        if before < cap && before + cost >= cap {
            out.push(Event {
                kind: "budget",
                at,
                line: format!("BUDGET REACHED · {provider}"),
            });
        }
    }
    out.sort_by_key(|e| e.at);
    Ok(out)
}

/// All of it.
pub fn hero(c: &Connection, now: i64, tz: &jiff::tz::TimeZone, since: Option<i64>) -> Result<Hero> {
    let since = since.unwrap_or(now - MINUTE);
    let events = events(c, since, now, tz)?;
    let today = crate::ledger::ledger_day(tz, now);
    Ok(Hero {
        core: core(c, now)?,
        flow: flow(c, now)?,
        beams: beams(c, now)?,
        terrain: terrain(c, &today)?,
        cursor: events.last().map_or(now, |e| e.at.max(since)).max(since),
        events,
        auto_seconds: AUTO_SECONDS,
    })
}
