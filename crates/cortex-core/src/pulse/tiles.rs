//! The Pulse tiles (`spec/12_pulse_dashboard.md` §2, spec/19 §3): every number from a local table,
//! each tile naming its source and how its number is made. The app, `cortex pulse [--json]` and
//! the MCP tool read this one snapshot, so they always show the same numbers (12 test 18).
//!
//! Everything here reads aggregates or indexed ranges (`activity_buckets`, `space_stats`,
//! `pulse_minutely`, `ai_usage` by time, `recall_log` by time, `ledger_entries` by time): a record of
//! a million entries and 13 months opens as fast as an empty one (12 test 1).
#![allow(
    clippy::many_single_char_names,
    reason = "short names for the columns of one query row (a, n, s, t, w)"
)]

use super::minutely::{minute_of, nearest_rank, MINUTE_MS};
use crate::llm::budget::{self, Account, BudgetRefusal, BudgetState};
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt::Write as _;

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;
/// A conversation is resting after ten quiet minutes (03 `conversations.resting`).
pub const LIVE_QUIET_MS: i64 = 10 * MINUTE_MS;
/// Weeks of the activity heatmap.
pub const HEATMAP_WEEKS: i64 = 12;
/// Steps of brightness of a dot-matrix cell (12 §5).
pub const LEVELS: i64 = 6;
/// Weekdays of the heatmap note, Monday first (as `records.weekday`).
const DAYS: [&str; 7] = [
    "Mondays",
    "Tuesdays",
    "Wednesdays",
    "Thursdays",
    "Fridays",
    "Saturdays",
    "Sundays",
];
/// Recall latency histogram bounds in ms (the last bucket is open).
pub const LATENCY_BUCKETS: [i64; 6] = [25, 50, 100, 200, 400, 800];

/// One tile.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tile {
    /// `TOKENS_TODAY` …: the tile's stable key (12 §2; `cortex pulse` prints it).
    pub id: &'static str,
    /// The title people read on the tile, in plain English (D-062): "Tokens today".
    pub title: &'static str,
    /// Grid units: `1x1`, `2x1`, `2x2` (12 §1).
    pub size: &'static str,
    /// The main number; `None` when there is nothing to count yet.
    pub value: Option<f64>,
    /// The main number as shown.
    pub display: String,
    /// Small line under the number.
    pub note: String,
    /// The number is an estimate ("≈ estimate", 12 §3).
    pub estimate: bool,
    /// What the tile says instead of a number when its source is empty.
    pub empty: Option<String>,
    /// The table(s) the number comes from.
    pub source: &'static str,
    /// How the number is made.
    pub calc: String,
    /// The view a click opens.
    pub open: &'static str,
    /// What `VoiceOver` reads: title, value, "estimate" where it applies (12 test 20).
    pub spoken: String,
    /// The tile's chart data.
    pub data: Value,
}

impl Tile {
    fn new(id: &'static str, size: &'static str, source: &'static str, open: &'static str) -> Self {
        Self {
            id,
            title: title_of(id),
            size,
            value: None,
            display: "—".into(),
            note: String::new(),
            estimate: false,
            empty: None,
            source,
            calc: String::new(),
            open,
            spoken: String::new(),
            data: json!({}),
        }
    }
    fn set(mut self, value: f64, display: String) -> Self {
        self.value = Some(value);
        self.display = display;
        self
    }
    fn empty(mut self, why: &str) -> Self {
        self.value = None;
        self.display = "—".into();
        self.empty = Some(why.into());
        self
    }
    fn calc(mut self, c: impl Into<String>) -> Self {
        self.calc = c.into();
        self
    }
    fn note(mut self, n: impl Into<String>) -> Self {
        self.note = n.into();
        self
    }
    fn data(mut self, d: Value) -> Self {
        self.data = d;
        self
    }
    fn finish(mut self) -> Self {
        let title = self.title;
        self.spoken = if let Some(why) = &self.empty {
            format!("{title}: {why}")
        } else {
            {
                let mut s = format!("{title}: {}", self.display);
                if !self.note.is_empty() {
                    s.push_str(", ");
                    s.push_str(&self.note);
                }
                if self.estimate {
                    s.push_str(", estimate");
                }
                s
            }
        };
        self
    }
}

/// One line of the ticker (12 §1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TickerLine {
    /// When (UTC ms).
    pub at: i64,
    /// `recall`, `lesson`, `block`, `job`.
    pub kind: &'static str,
    /// "16:58:12 · Claude Code · recall · 214 entries · 182 ms".
    pub text: String,
}

/// The whole of Pulse at one moment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pulse {
    /// When it was taken.
    pub at: i64,
    /// The time zone days and months are counted in.
    pub tz: String,
    /// Local midnight today.
    pub day_start: i64,
    /// First of this month.
    pub month_start: i64,
    /// The big numbers of the hero band.
    pub hero: Value,
    /// The tiles in grid order.
    pub tiles: Vec<Tile>,
    /// Newest events first.
    pub ticker: Vec<TickerLine>,
    /// The AI numbers come from invented demo rows (an account of provider `demo`): the page says
    /// so in a caption, so a picture of a demo day never passes for a real one.
    pub demo: bool,
}

/// `2026-12-10` → `10 Dec 2026`, the house format of 09 §6.0 (anything else stays as it is).
#[must_use]
pub fn ymd_label(ymd: &str) -> String {
    ymd.parse::<jiff::civil::Date>()
        .map_or_else(|_| ymd.to_string(), crate::directions::predict::day_label)
}

/// Times of the snapshot.
#[derive(Debug, Clone, Copy)]
pub struct Span {
    /// Now.
    pub now: i64,
    /// Local midnight today.
    pub day: i64,
    /// First of the month.
    pub month: i64,
    /// First of next month.
    pub next_month: i64,
}

#[allow(clippy::needless_pass_by_value, reason = "used as a map_err function")]
fn bad(e: jiff::Error) -> Error {
    Error::Invalid(format!("time: {e}"))
}

/// Local midnight of `days_back` days before today.
pub fn day_start(now: i64, tz: &jiff::tz::TimeZone, days_back: i64) -> Result<i64> {
    let ts = jiff::Timestamp::from_millisecond(now).map_err(bad)?;
    let d = tz.to_datetime(ts).date();
    let d = d
        .checked_sub(jiff::Span::new().days(days_back))
        .map_err(bad)?;
    Ok(d.to_zoned_datetime(tz.clone())
        .map_err(bad)?
        .timestamp()
        .as_millisecond())
}

/// "YYYY-MM-DD" of the local day `days_back` before today.
pub fn local_day(now: i64, tz: &jiff::tz::TimeZone, days_back: i64) -> Result<String> {
    let ts = jiff::Timestamp::from_millisecond(now).map_err(bad)?;
    let d = tz
        .to_datetime(ts)
        .date()
        .checked_sub(jiff::Span::new().days(days_back))
        .map_err(bad)?;
    Ok(d.to_string())
}

/// The times of a snapshot.
pub fn span(now: i64, tz: &jiff::tz::TimeZone) -> Result<Span> {
    let p = budget::period(now, tz)?;
    Ok(Span {
        now,
        day: p.day_start_ms,
        month: p.month_start_ms,
        next_month: p.next_month_ms,
    })
}

/// "HH:MM:SS" in `tz`.
#[must_use]
pub fn clock(ms: i64, tz: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| "--:--:--".into(),
        |t| tz.to_datetime(t).strftime("%H:%M:%S").to_string(),
    )
}

/// 1204 → "1,204".
#[must_use]
pub fn group(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// Tokens as shown (08 §3.13): up to 99,999 in full, then "312.4k", from a million "1.73M".
#[must_use]
#[allow(clippy::cast_precision_loss, reason = "display only")]
pub fn tokens(n: i64) -> String {
    if n.abs() < 100_000 {
        group(n)
    } else if n.abs() < 999_950 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        format!("{:.2}M", n as f64 / 1e6)
    }
}

/// The plain-English title of a tile (D-062: people read titles, not keys). Unknown keys read as
/// their words in sentence case.
#[must_use]
pub fn title_of(id: &str) -> &'static str {
    match id {
        "TOKENS_TODAY" => "Tokens today",
        "SPEND_MONTH" => "Spend this month",
        "SPEND_BY_AGENT" => "Spend by agent",
        "CONTEXT_SAVED" => "Context saved",
        "MISTAKES_AVOIDED" => "Mistakes avoided",
        "RECALL_LATENCY" => "Recall time",
        "CACHE_HIT" => "Cache hits",
        "INGEST_RATE" => "Entries per minute",
        "ACTIVITY_HEATMAP" => "When you work",
        "SESSIONS_LIVE" => "Live sessions",
        "TOOLS_TOP" => "Top tools today",
        "MODELS" => "Models",
        "ENERGY_EST" => "Energy",
        "WATER_EST" => "Water",
        "CO2_EST" => "CO2",
        "LEDGER" => "Ledger",
        "MEMORY_GROWTH" => "Memory growth",
        "BRAIN_HEALTH" => "Brain health",
        "RANGE" => "Range",
        "BRIDGES" => "Bridges",
        "TRANSFERS" => "Transfers",
        _ => "Tile",
    }
}

/// Cents as money: 4288 → "$42.88".
#[must_use]
pub fn dollars(cents: i64) -> String {
    format!("${}.{:02}", group(cents / 100), (cents % 100).abs())
}

#[allow(clippy::cast_precision_loss, reason = "shares of counts")]
fn pct(part: i64, whole: i64) -> Option<f64> {
    (whole > 0).then(|| part as f64 / whole as f64 * 100.0)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Display label of a client name in `recall_log.client`.
#[must_use]
pub fn client_label(c: &str) -> String {
    match c {
        "claude-code" => "Claude Code".into(),
        "claude-desktop" => "Claude Desktop".into(),
        "cortex-ui" => "CORTEX".into(),
        "cli" => "CLI".into(),
        "codex" => "Codex".into(),
        "cursor" => "Cursor".into(),
        other => other
            .strip_prefix("proxy:")
            .map_or_else(|| other.to_string(), |a| format!("{a} (proxy)")),
    }
}

/// The agent an `ai_usage` row is spent for (12 §2 `SPEND_BY_AGENT`). Today every row is a call
/// CORTEX itself makes; Ask through MCP is the agent's, a proxied app (phase 6) writes `proxy:<app>`.
#[must_use]
pub fn agent_of_step(step: &str) -> String {
    if step == "mcp_ask" {
        "MCP clients".into()
    } else if let Some(app) = step.strip_prefix("proxy:") {
        format!("{app} (proxy)")
    } else {
        "CORTEX".into()
    }
}

// ---------------------------------------------------------------------------------------------
// the tiles

fn tokens_today(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new(
        "TOKENS_TODAY",
        "2x1",
        "ai_usage · pulse_minutely",
        "settings:budget",
    );
    let mut st = c.prepare(
        "SELECT a.provider, sum(u.tokens_in + u.tokens_cache_write), sum(u.tokens_out)
           FROM ai_usage u JOIN ai_accounts a ON a.id = u.account_id
          WHERE u.at >= ?1 AND u.at <= ?2 GROUP BY a.provider ORDER BY 2 + 3 DESC, a.provider",
    )?;
    let rows: Vec<(String, i64, i64)> = st
        .query_map(params![s.day, s.now], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let tin: i64 = rows.iter().map(|r| r.1).sum();
    let tout: i64 = rows.iter().map(|r| r.2).sum();
    // the line of the last 24 hours, by the hour, from the minutely aggregate
    let end = minute_of(s.now);
    let from = end - 24 * HOUR_MS;
    let mut line = vec![0i64; 24];
    let mut st = c.prepare(
        "SELECT minute_at, tokens_in + tokens_out FROM pulse_minutely WHERE minute_at >= ?1 AND minute_at < ?2",
    )?;
    let mut q = st.query(params![from, end])?;
    while let Some(r) = q.next()? {
        let m: i64 = r.get(0)?;
        if let Ok(i) = usize::try_from((m - from) / HOUR_MS) {
            if let Some(v) = line.get_mut(i) {
                *v += r.get::<_, i64>(1)?;
            }
        }
    }
    let t = t
        .calc("sum(tokens_in + tokens_cache_write) in and sum(tokens_out) out of ai_usage since local midnight, by provider; the line: tokens per hour of the last 24 hours from pulse_minutely, up to the last full minute")
        .data(json!({
            "in": tin, "out": tout,
            "by_provider": rows.iter().map(|r| json!({"provider": r.0, "in": r.1, "out": r.2})).collect::<Vec<_>>(),
            "hours": line,
        }));
    if rows.is_empty() {
        return Ok(t
            .empty("No AI calls today. No language model is connected yet.")
            .finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set((tin + tout) as f64, tokens(tin + tout))
        .note(format!("{} in · {} out", tokens(tin), tokens(tout)))
        .finish())
}

/// The budget of the metered accounts, the worst state first.
fn budget_line(
    c: &Connection,
    s: Span,
    tz: &jiff::tz::TimeZone,
) -> Result<(f64, Option<BudgetState>, Option<String>)> {
    let mut st = c.prepare("SELECT id FROM ai_accounts WHERE billing = 'metered' ORDER BY id")?;
    let ids: Vec<String> = st
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut cap = 0.0;
    let mut worst: Option<BudgetState> = None;
    let mut line = None;
    let rank = |b: BudgetState| match b {
        BudgetState::Ok => 0,
        BudgetState::Paced => 1,
        BudgetState::Warn => 2,
        BudgetState::PipelinePaused => 3,
        BudgetState::Paused => 4,
    };
    for id in ids {
        let a = Account::load(c, &id)?;
        if let Ok(v) = budget::view(c, &a, s.now, tz)? {
            cap += v.monthly_cap;
            if worst.is_none_or(|w| rank(v.state) > rank(w)) {
                worst = Some(v.state);
                let resets = jiff::Timestamp::from_millisecond(v.resets_at_ms)
                    .map(|t| tz.to_datetime(t).strftime("%-d %b").to_string())
                    .unwrap_or_default();
                line = match v.state {
                    BudgetState::Paused => Some(format!(
                        "{}. AI work is paused until {resets}.",
                        BudgetRefusal::Paused {
                            resets_at_ms: v.resets_at_ms
                        }
                    )),
                    BudgetState::PipelinePaused => Some(format!(
                        "{}. Ask goes on from the reserve until {resets}.",
                        BudgetRefusal::PipelinePaused
                    )),
                    BudgetState::Warn => Some(BudgetRefusal::WarnPriority.to_string()),
                    BudgetState::Paced => Some(BudgetRefusal::Paced.to_string()),
                    BudgetState::Ok => None,
                };
            }
        }
    }
    Ok((cap, worst, line))
}

fn spend_month(c: &Connection, s: Span, tz: &jiff::tz::TimeZone) -> Result<Tile> {
    let t = Tile::new(
        "SPEND_MONTH",
        "2x1",
        "ai_usage · ai_accounts",
        "settings:budget",
    );
    let (sum, n): (f64, i64) = c.query_row(
        "SELECT coalesce(sum(cost_usd), 0.0), count(*) FROM ai_usage WHERE at >= ?1 AND at < ?2",
        params![s.month, s.next_month],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    #[allow(clippy::cast_possible_truncation, reason = "cents of a month")]
    let cents = (sum * 100.0).round() as i64;
    let (cap, state, line) = budget_line(c, s, tz)?;
    #[allow(clippy::cast_precision_loss, reason = "share of a limit")]
    let used = (cap > 0.0).then(|| (cents as f64 / 100.0 / cap).min(1.0));
    let paused = matches!(state, Some(BudgetState::Paused));
    let t = t
        .calc("sum(cost_usd) of ai_usage since the first of the month, rounded to the cent; the bar: that sum over the monthly limits of the metered accounts")
        .data(json!({
            "cents": cents, "currency": "USD", "calls": n,
            "cap": cap, "used": used.map(|u| if paused { 1.0 } else { u }),
            "state": state, "status": line,
        }));
    if n == 0 {
        let t = t.empty(if cap > 0.0 {
            "Nothing spent this month."
        } else {
            "Nothing spent this month. No paid AI account is set up."
        });
        return Ok(t.finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    let t = t.set(cents as f64 / 100.0, dollars(cents));
    let note = if cap > 0.0 {
        format!("of ${cap:.2} limit")
    } else {
        "no monthly limit set".into()
    };
    Ok(t.note(line.unwrap_or(note)).finish())
}

fn spend_by_agent(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("SPEND_BY_AGENT", "2x1", "ai_usage", "settings:budget");
    let mut st = c.prepare(
        "SELECT step, sum(cost_usd), count(*) FROM ai_usage WHERE at >= ?1 AND at < ?2 GROUP BY step",
    )?;
    let mut by: std::collections::BTreeMap<String, (f64, i64)> = std::collections::BTreeMap::new();
    let mut q = st.query(params![s.month, s.next_month])?;
    while let Some(r) = q.next()? {
        let e = by
            .entry(agent_of_step(&r.get::<_, String>(0)?))
            .or_default();
        e.0 += r.get::<_, f64>(1)?;
        e.1 += r.get::<_, i64>(2)?;
    }
    let mut rows: Vec<(String, i64, i64)> = by
        .into_iter()
        .map(|(a, (usd, n))| {
            #[allow(clippy::cast_possible_truncation, reason = "cents")]
            let cents = (usd * 100.0).round() as i64;
            (a, cents, n)
        })
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let t = t
        .calc("sum(cost_usd) of ai_usage this month by agent: steps of CORTEX itself, mcp_ask = MCP clients, proxy:<app> = a proxied app")
        .note("CORTEX, MCP clients and apps through the proxy")
        .data(json!({"rows": rows.iter().map(|r| json!({"agent": r.0, "cents": r.1, "display": dollars(r.1), "calls": r.2})).collect::<Vec<_>>()}));
    if rows.is_empty() {
        return Ok(t.empty("No AI costs this month.").finish());
    }
    let total: i64 = rows.iter().map(|r| r.1).sum();
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(
        total as f64 / 100.0,
        format!(
            "{} agent{}",
            rows.len(),
            if rows.len() == 1 { "" } else { "s" }
        ),
    )
    .finish())
}

fn context_saved(c: &Connection, s: Span) -> Result<Tile> {
    let mut t = Tile::new("CONTEXT_SAVED", "1x1", "recall_log", "recall_log");
    t.estimate = true;
    let from = s.now - 30 * DAY_MS;
    let (month, today, n): (i64, i64, i64) = c.query_row(
        "SELECT coalesce(sum(tokens), 0), coalesce(sum(CASE WHEN created_at >= ?2 THEN tokens ELSE 0 END), 0), count(*)
           FROM recall_log WHERE created_at >= ?1 AND created_at <= ?3 AND tokens > 0",
        params![from, s.day, s.now],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let t = t
        .calc("≈ estimate: sum(recall_log.tokens) of the last 30 days, the memory recall handed to your AI. It assumes each of those tokens would otherwise have been explained again once by you; repeats are not counted twice and typing is not timed.")
        .data(json!({"tokens_30d": month, "tokens_today": today, "recalls": n}));
    if n == 0 {
        return Ok(t.empty("No recall has handed over memory yet.").finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(month as f64, tokens(month))
        .note(format!("30 days · {} today", tokens(today)))
        .finish())
}

fn mistakes_avoided(c: &Connection, s: Span, tz: &jiff::tz::TimeZone) -> Result<Tile> {
    let t = Tile::new(
        "MISTAKES_AVOIDED",
        "1x1",
        "eval_runs · recall_items",
        "settings:evaluation",
    );
    let last: Option<(String, Option<f64>, Option<f64>, i64)> = c
        .query_row(
            "SELECT id, coalesce(json_extract(metrics, '$.metrics.mistakes_avoided'), json_extract(metrics, '$.mistakes_avoided')),
                    coalesce(json_extract(metrics, '$.metrics.F_without'), json_extract(metrics, '$.F_without')),
                    coalesce(finished_at, started_at, 0)
               FROM eval_runs WHERE kind = 'lesson_replay' AND metrics IS NOT NULL
              ORDER BY coalesce(finished_at, started_at, 0) DESC, id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let lessons_today: i64 = c.query_row(
        "SELECT count(*) FROM recall_items i JOIN recall_log l ON l.id = i.recall_id
          WHERE l.created_at >= ?1 AND l.created_at <= ?2 AND i.object_type = 'lesson'",
        params![s.day, s.now],
        |r| r.get(0),
    )?;
    let date = last.as_ref().and_then(|l| {
        jiff::Timestamp::from_millisecond(l.3)
            .ok()
            .map(|t| tz.to_datetime(t).date().to_string())
    });
    let t = t
        .calc("mistakes_avoided of the newest lesson_replay run in eval_runs ((F_without − F_with) / F_without, 05 §20.1); lessons handed over today: recall_items of type lesson in today's recalls")
        .data(json!({"run": last.as_ref().map(|l| l.0.clone()), "date": date, "lessons_today": lessons_today,
            "ratio": last.as_ref().and_then(|l| l.1)}));
    match last {
        Some((_, _, Some(fw), _)) if fw < 0.1 => Ok(t
            .empty("Too few mistakes to measure.")
            .note(format!("{lessons_today} lessons handed over today"))
            .finish()),
        Some((_, Some(r), _, _)) => Ok(t
            .set(round1(r * 100.0), format!("{:.0}%", r * 100.0))
            .note(format!(
                "{lessons_today} lessons today · run of {}",
                date.as_deref().map(ymd_label).unwrap_or_default()
            ))
            .finish()),
        _ => Ok(t
            .empty("No lesson replay run yet.")
            .note(format!("{lessons_today} lessons handed over today"))
            .finish()),
    }
}

fn recall_latency(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("RECALL_LATENCY", "2x2", "recall_log", "recall_log");
    let mut st = c.prepare(
        "SELECT latency_ms FROM recall_log WHERE created_at > ?1 AND created_at <= ?2 ORDER BY latency_ms LIMIT 200000",
    )?;
    let v: Vec<i64> = st
        .query_map(params![s.now - DAY_MS, s.now], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut hist = vec![0i64; LATENCY_BUCKETS.len() + 1];
    for &ms in &v {
        let i = LATENCY_BUCKETS
            .iter()
            .position(|&b| ms < b)
            .unwrap_or(LATENCY_BUCKETS.len());
        hist[i] += 1;
    }
    let p50 = nearest_rank(&v, 0.5);
    let p95 = nearest_rank(&v, 0.95);
    let t = t
        .calc("p50 and p95 of recall_log.latency_ms over the last 24 hours, nearest rank; bars: recalls per latency band")
        .data(json!({"p50": p50, "p95": p95, "count": v.len(), "bounds": LATENCY_BUCKETS, "hist": hist}));
    match (p50, p95) {
        (Some(a), Some(b)) =>
        {
            #[allow(clippy::cast_precision_loss, reason = "ms")]
            Ok(t.set(b as f64, format!("{b} ms"))
                .note(format!(
                    "p95 · p50 {a} ms · {} recall{}",
                    group(i64::try_from(v.len()).unwrap_or(0)),
                    if v.len() == 1 { "" } else { "s" }
                ))
                .finish())
        }
        _ => Ok(t.empty("No recalls in the last 24 hours.").finish()),
    }
}

fn cache_hit(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("CACHE_HIT", "1x1", "ai_usage", "settings:budget");
    let (cached, prompt): (i64, i64) = c.query_row(
        "SELECT coalesce(sum(tokens_cached), 0), coalesce(sum(tokens_in + tokens_cache_write), 0)
           FROM ai_usage WHERE at > ?1 AND at <= ?2",
        params![s.now - 30 * DAY_MS, s.now],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let t = t
        .calc("sum(tokens_cached) / sum(tokens_in + tokens_cache_write) of ai_usage over the last 30 days: the share of prompt tokens the provider served from its cache")
        .data(json!({"cached": cached, "prompt": prompt}));
    match pct(cached, prompt) {
        Some(p) => Ok(t
            .set(round1(p), format!("{p:.0}%"))
            .note("of prompt tokens · 30 days")
            .finish()),
        None => Ok(t.empty("No prompt tokens in 30 days.").finish()),
    }
}

fn ingest_rate(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("INGEST_RATE", "2x1", "pulse_minutely", "files:sources");
    let end = minute_of(s.now);
    let from = end - 60 * MINUTE_MS;
    let mut bars = vec![0i64; 60];
    let mut st = c.prepare(
        "SELECT minute_at, records_ingested FROM pulse_minutely WHERE minute_at >= ?1 AND minute_at < ?2",
    )?;
    let mut q = st.query(params![from, end])?;
    while let Some(r) = q.next()? {
        if let Ok(i) = usize::try_from((r.get::<_, i64>(0)? - from) / MINUTE_MS) {
            if let Some(b) = bars.get_mut(i) {
                *b = r.get(1)?;
            }
        }
    }
    let total: i64 = bars.iter().sum();
    let last = bars[59];
    let imported = imported_in(c, total, from, end)?;
    let fresh = total - imported;
    // an import brings old conversations in at once: it is not an hour of new entries (D-089)
    let note = if imported == 0 {
        format!("per min · {} in 60 min", group(total))
    } else if fresh == 0 {
        format!("per min · {} imported, 0 new in 60 min", group(imported))
    } else {
        format!(
            "per min · {} new, {} imported in 60 min",
            group(fresh),
            group(imported)
        )
    };
    let t = t
        .calc("records sealed per minute (records.sealed_at) from pulse_minutely, the last 60 full minutes; the number: the last full minute. Imported: entries written more than an hour before they were sealed (old conversations brought in at once), counted over the newest 200,000 of the hour")
        .data(json!({"bars": bars, "total": total, "imported": imported, "new": fresh, "until": end}));
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(last as f64, group(last)).note(note).finish())
}

/// Most records of one hour read to tell imported from new ones (newest first, by `num`).
const IMPORT_SAMPLE: i64 = 200_000;

/// How many of the `total` records sealed in `[from, end)` were written more than an hour before
/// they were sealed: history an import brought in, not new work. Reads the newest records by their
/// primary key only; above [`IMPORT_SAMPLE`] the share of the sample stands for the rest.
fn imported_in(c: &Connection, total: i64, from: i64, end: i64) -> Result<i64> {
    if total <= 0 {
        return Ok(0);
    }
    let (seen, old): (i64, i64) = c.query_row(
        "SELECT count(*), coalesce(sum(claimed_at IS NOT NULL AND claimed_at < sealed_at - ?1), 0)
           FROM (SELECT claimed_at, sealed_at FROM records ORDER BY num DESC LIMIT ?2)
          WHERE sealed_at >= ?3 AND sealed_at < ?4",
        // room for the records of the running minute, which are newer than the window
        params![HOUR_MS, (total * 2 + 1_000).min(IMPORT_SAMPLE), from, end],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if seen == 0 {
        return Ok(0);
    }
    if seen >= total {
        return Ok(old.min(total));
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a share of a count"
    )]
    Ok(((old as f64 / seen as f64) * total as f64).round() as i64)
}

fn heatmap(c: &Connection, s: Span, tz: &jiff::tz::TimeZone) -> Result<Tile> {
    let t = Tile::new("ACTIVITY_HEATMAP", "2x2", "activity_buckets", "brain:clock");
    let since = local_day(s.now, tz, HEATMAP_WEEKS * 7 - 1)?;
    // weekday 1 = Monday … 7 = Sunday, as records.weekday
    let mut st = c.prepare(
        "SELECT ((CAST(strftime('%w', local_day) AS INTEGER) + 6) % 7) + 1 AS wd, hour, sum(n)
           FROM activity_buckets WHERE local_day >= ?1 GROUP BY wd, hour",
    )?;
    let mut cells = vec![vec![0i64; 24]; 7];
    let mut q = st.query([&since])?;
    while let Some(r) = q.next()? {
        let wd: i64 = r.get(0)?;
        let h: i64 = r.get(1)?;
        if let (Ok(w), Ok(h)) = (usize::try_from(wd - 1), usize::try_from(h)) {
            if w < 7 && h < 24 {
                cells[w][h] = r.get(2)?;
            }
        }
    }
    let max = cells.iter().flatten().copied().max().unwrap_or(0);
    let total: i64 = cells.iter().flatten().sum();
    // brightness in six steps (12 §5): 0 = nothing, 1–5 by share of the busiest hour
    let levels: Vec<Vec<i64>> = cells
        .iter()
        .map(|row| {
            row.iter()
                .map(|&n| {
                    if n <= 0 || max == 0 {
                        0
                    } else {
                        (n * (LEVELS - 1) + max - 1) / max
                    }
                })
                .collect()
        })
        .collect();
    let (bw, bh) = (0..7)
        .flat_map(|w| (0..24).map(move |h| (w, h)))
        .max_by_key(|&(w, h)| (cells[w][h], -(i64::try_from(w * 24 + h).unwrap_or(0))))
        .unwrap_or((0, 0));
    let t = t
        .calc(format!("entries per weekday × hour of the last {HEATMAP_WEEKS} weeks (activity_buckets, kept by the record's own triggers: current, not hidden), local time; six steps of brightness by share of the busiest hour"))
        .data(json!({"cells": cells, "levels": levels, "max": max, "since": since}));
    if total == 0 {
        return Ok(t.empty("No entries in the last 12 weeks.").finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(total as f64, group(total))
        .note(format!(
            "entries in {HEATMAP_WEEKS} weeks · busiest: {} {:02}:00",
            DAYS[bw], bh
        ))
        .finish())
}

fn sessions_live(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("SESSIONS_LIVE", "2x1", "conversations · sources", "brain");
    let mut st = c.prepare(
        "SELECT c.id, k.label, p.name, c.started_at, c.ended_at, c.message_count
           FROM conversations c JOIN sources s ON s.id = c.source_id JOIN source_kinds k ON k.kind = s.kind
           LEFT JOIN projects p ON p.id = c.project_id
          WHERE c.resting = 0 AND c.ended_at >= ?1 AND c.ended_at <= ?2 + 60000 AND k.live = 1
          ORDER BY c.ended_at DESC, c.id LIMIT 8",
    )?;
    let rows: Vec<Value> = st
        .query_map(params![s.now - LIVE_QUIET_MS, s.now], |r| {
            let started: i64 = r.get(3)?;
            Ok(json!({
                "id": r.get::<_, String>(0)?, "agent": r.get::<_, String>(1)?,
                "project": r.get::<_, Option<String>>(2)?, "started_at": started,
                "last_at": r.get::<_, i64>(4)?, "duration_ms": (s.now - started).max(0),
                "messages": r.get::<_, i64>(5)?,
            }))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let n = i64::try_from(rows.len()).unwrap_or(0);
    let t = t
        .calc("conversations of live sources (Claude Code, Codex CLI, …) that are not resting and had a message in the last 10 minutes")
        .data(json!({"sessions": rows}));
    #[allow(clippy::cast_precision_loss, reason = "display")]
    let t = t.set(n as f64, group(n));
    Ok(if n == 0 {
        t.note("no agent session running").finish()
    } else {
        t.note(if n == 1 {
            "session running"
        } else {
            "sessions running"
        })
        .finish()
    })
}

fn tools_top(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("TOOLS_TOP", "2x1", "tool_calls", "settings:agents");
    let mut st = c.prepare(
        "SELECT tool, count(*) FROM tool_calls WHERE surface = 'mcp' AND created_at >= ?1 AND created_at <= ?2
          GROUP BY tool ORDER BY 2 DESC, tool LIMIT 6",
    )?;
    let rows: Vec<(String, i64)> = st
        .query_map(params![s.day, s.now], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let total: i64 = c.query_row(
        "SELECT count(*) FROM tool_calls WHERE surface = 'mcp' AND created_at >= ?1 AND created_at <= ?2",
        params![s.day, s.now],
        |r| r.get(0),
    )?;
    let t = t
        .calc("MCP tool calls today from tool_calls (surface mcp), by tool, the six most used")
        .data(json!({"rows": rows.iter().map(|r| json!({"tool": r.0, "calls": r.1})).collect::<Vec<_>>(), "total": total}));
    if total == 0 {
        return Ok(t.empty("No MCP tool calls today.").finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(total as f64, group(total))
        .note("MCP calls today")
        .finish())
}

fn models(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("MODELS", "2x1", "ai_usage", "settings:budget");
    let mut st = c.prepare(
        "SELECT model, sum(tokens_in + tokens_cache_write + tokens_out) FROM ai_usage
          WHERE at > ?1 AND at <= ?2 GROUP BY model ORDER BY 2 DESC, model",
    )?;
    let rows: Vec<(String, i64)> = st
        .query_map(params![s.now - 30 * DAY_MS, s.now], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let total: i64 = rows.iter().map(|r| r.1).sum();
    let t = t
        .calc("share of tokens (in + cache write + out) by model in ai_usage over the last 30 days")
        .data(json!({"rows": rows.iter().map(|r| json!({"model": r.0, "tokens": r.1, "share": pct(r.1, total).map(round1)})).collect::<Vec<_>>(), "total": total}));
    if total == 0 {
        return Ok(t.empty("No model used in 30 days.").finish());
    }
    let n = i64::try_from(rows.len()).unwrap_or(0);
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(
        n as f64,
        format!("{n} model{}", if n == 1 { "" } else { "s" }),
    )
    .note(format!("{} tokens · 30 days", tokens(total)))
    .finish())
}

fn ledger(c: &Connection, s: Span, tz: &jiff::tz::TimeZone) -> Result<Tile> {
    let t = Tile::new("LEDGER", "2x1", "ledger_entries · blocks", "files:ledger");
    let today: i64 = c.query_row(
        "SELECT count(*) FROM ledger_entries WHERE sealed_at >= ?1 AND sealed_at <= ?2",
        params![s.day, s.now],
        |r| r.get(0),
    )?;
    let last: Option<(i64, i64)> = c
        .query_row(
            "SELECT seq, sealed_at FROM ledger_entries ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let open: Option<String> = c
        .query_row("SELECT day FROM blocks WHERE status = 'open'", [], |r| {
            r.get(0)
        })
        .optional()?;
    let block: Option<(String, String)> = c
        .query_row(
            "SELECT day, status FROM blocks WHERE status <> 'open' ORDER BY day DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let block_word = block.as_ref().map(|b| {
        if b.1 == "stamped" {
            "STAMPED"
        } else {
            "SEALED"
        }
    });
    let t = t
        .calc("ledger_entries sealed since local midnight; the last entry's seq and time; the newest closed day block and its state (blocks)")
        .data(json!({
            "today": today, "last_seq": last.map(|l| l.0), "last_at": last.map(|l| l.1),
            "last_time": last.map(|l| clock(l.1, tz)), "open_day": open,
            "block_day": block.as_ref().map(|b| b.0.clone()), "block": block_word,
        }));
    let Some((seq, at)) = last else {
        return Ok(t.empty("The ledger has no entries yet.").finish());
    };
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(today as f64, group(today))
        .note(format!(
            "today · #{} at {} · {}",
            group(seq),
            clock(at, tz),
            block.map_or_else(
                || "no day sealed yet".into(),
                |b| format!(
                    "{} {}",
                    ymd_label(&b.0),
                    block_word.unwrap_or("SEALED").to_lowercase()
                )
            )
        ))
        .finish())
}

fn memory_growth(c: &Connection, s: Span, tz: &jiff::tz::TimeZone) -> Result<Tile> {
    let t = Tile::new("MEMORY_GROWTH", "2x2", "notes · lessons · facts", "you");
    // day d of the line ends at the next local midnight; the last point is now
    let mut ends = Vec::with_capacity(30);
    for back in (0..30).rev() {
        ends.push(if back == 0 {
            s.now
        } else {
            day_start(s.now, tz, back - 1)?
        });
    }
    let first = day_start(s.now, tz, 29)?;
    let series = |sql_total: &str, sql_since: &str| -> Result<Vec<i64>> {
        let total: i64 = c.query_row(sql_total, [s.now], |r| r.get(0))?;
        let mut st = c.prepare(sql_since)?;
        let times: Vec<i64> = st
            .query_map(params![first, s.now], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let before = total - i64::try_from(times.len()).unwrap_or(0);
        Ok(ends
            .iter()
            .map(|&e| {
                // the last point is now and holds everything up to now
                let n = if e == s.now {
                    times.len()
                } else {
                    times.iter().filter(|&&t| t < e).count()
                };
                before + i64::try_from(n).unwrap_or(0)
            })
            .collect())
    };
    let notes = series(
        "SELECT count(*) FROM notes WHERE created_at <= ?1",
        "SELECT created_at FROM notes WHERE created_at >= ?1 AND created_at <= ?2",
    )?;
    let lessons = series(
        "SELECT count(*) FROM lessons WHERE merged_into IS NULL AND created_at <= ?1",
        "SELECT created_at FROM lessons WHERE merged_into IS NULL AND created_at >= ?1 AND created_at <= ?2",
    )?;
    let facts = series(
        "SELECT count(*) FROM facts WHERE status <> 'retracted' AND created_at <= ?1",
        "SELECT created_at FROM facts WHERE status <> 'retracted' AND created_at >= ?1 AND created_at <= ?2",
    )?;
    let now_total = notes[29] + lessons[29] + facts[29];
    let added = now_total - (notes[0] + lessons[0] + facts[0]);
    let t = t
        .calc("notes, lessons (not merged) and facts (not retracted) existing at the end of each of the last 30 local days, by created_at")
        .data(json!({"notes": notes, "lessons": lessons, "facts": facts}));
    if now_total == 0 {
        return Ok(t.empty("No notes, lessons or facts yet.").finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(now_total as f64, group(now_total))
        .note(format!(
            "{} notes · {} lessons · {} facts · +{} in 30 days",
            group(notes[29]),
            group(lessons[29]),
            group(facts[29]),
            group(added)
        ))
        .finish())
}

fn brain_health(c: &Connection) -> Result<Tile> {
    let t = Tile::new(
        "BRAIN_HEALTH",
        "2x1",
        "taggings · lessons · inbox_items · space_stats",
        "review",
    );
    let visible: i64 = c.query_row(
        "SELECT coalesce(sum(record_count), 0) FROM space_stats",
        [],
        |r| r.get(0),
    )?;
    let tagged: i64 = c.query_row(
        "SELECT count(DISTINCT g.object_id) FROM taggings g JOIN records r ON r.id = g.object_id
          WHERE g.object_type = 'record' AND r.is_current = 1 AND r.hidden = 0",
        [],
        |r| r.get(0),
    )?;
    let (active, reviewed): (i64, i64) = c.query_row(
        "SELECT count(*), coalesce(sum(reviewed), 0) FROM lessons WHERE status = 'active'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let inbox: i64 = c.query_row(
        "SELECT count(*) FROM inbox_items WHERE status = 'open'",
        [],
        |r| r.get(0),
    )?;
    let tags = pct(tagged, visible);
    let review = pct(reviewed, active);
    let t = t
        .calc("tags: entries with at least one tag / all current, visible entries (taggings, space_stats); review: active lessons you have looked at / all active lessons; inbox: open inbox items")
        .data(json!({
            "tags_pct": tags.map(round1), "tagged": tagged, "entries": visible,
            "review_pct": review.map(round1), "reviewed": reviewed, "lessons": active,
            "inbox_open": inbox,
        }));
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(inbox as f64, group(inbox))
        .note(format!(
            "open in the inbox · tags {} · review {}",
            tags.map_or_else(|| "–".into(), |p| format!("{p:.0}%")),
            review.map_or_else(|| "–".into(), |p| format!("{p:.0}%"))
        ))
        .finish())
}

fn range(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("RANGE", "1x1", "record_fields · fields", "brain:range");
    let mut st = c.prepare(
        "SELECT rf.field_id, sum(rf.weight) FROM record_fields rf JOIN records r ON r.id = rf.record_id
          WHERE r.is_current = 1 AND r.hidden = 0 AND r.created_at > ?1 AND r.created_at <= ?2 GROUP BY rf.field_id",
    )?;
    let w: Vec<f64> = st
        .query_map(params![s.now - 30 * DAY_MS, s.now], |r| r.get(1))?
        .collect::<std::result::Result<_, _>>()?;
    let total: f64 = w.iter().sum();
    let active = w
        .iter()
        .filter(|&&x| total > 0.0 && x / total >= 0.01)
        .count();
    let h: f64 = w
        .iter()
        .filter(|&&x| x > 0.0)
        .map(|&x| {
            let p = x / total;
            -p * p.ln()
        })
        .sum();
    #[allow(clippy::cast_precision_loss, reason = "number of fields")]
    let entropy = (w.len() > 1).then(|| h / (w.len() as f64).ln());
    let t = t
        .calc("fields with at least 1 % of the weight of the last 30 days' entries (record_fields); spread: Shannon entropy over the fields, normalised 0–1 (19 §1)")
        .data(json!({"active": active, "fields": w.len(), "entropy": entropy}));
    if w.is_empty() {
        return Ok(t
            .empty("No data yet: entries get their fields with the Range views.")
            .finish());
    }
    let n = i64::try_from(active).unwrap_or(0);
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(n as f64, group(n))
        .note(format!(
            "fields · 30 days · spread {}",
            entropy.map_or_else(|| "–".into(), |e| format!("{e:.2}"))
        ))
        .finish())
}

fn bridges(c: &Connection, s: Span) -> Result<Tile> {
    let t = Tile::new("BRIDGES", "1x1", "bridges", "brain:bridges");
    let n: i64 = c.query_row(
        "SELECT count(*) FROM bridges WHERE object_id IS NOT NULL AND created_at >= ?1 AND created_at < ?2",
        params![s.month, s.next_month],
        |r| r.get(0),
    )?;
    let best: Option<(String, String, String, f64)> = c
        .query_row(
            "SELECT id, object_type, object_id, coalesce(strength, 0) FROM bridges
              WHERE object_id IS NOT NULL AND created_at >= ?1 AND created_at < ?2
              ORDER BY coalesce(strength, 0) DESC, id LIMIT 1",
            params![s.month, s.next_month],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let t = t
        .calc("new bridges between fields this month (bridges with an object, created since the first of the month); the strongest by strength (19 §3)")
        .data(json!({"month": n, "strongest": best.as_ref().map(|b| json!({"id": b.0, "type": b.1, "object": b.2, "strength": b.3}))}));
    if n == 0 {
        return Ok(t
            .empty("No data yet: no bridge between fields this month.")
            .finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(n as f64, group(n)).note("new this month").finish())
}

fn transfers(c: &Connection) -> Result<Tile> {
    let t = Tile::new("TRANSFERS", "1x1", "transfers", "brain:transfers");
    let (n, gap): (i64, Option<f64>) =
        c.query_row("SELECT count(*), avg(gap_days) FROM transfers", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let t = t
        .calc("transfers found between fields (transfers) and their mean gap in days (19 §3)")
        .data(json!({"count": n, "mean_gap_days": gap.map(round1)}));
    if n == 0 {
        return Ok(t
            .empty("No data yet: no idea carried between fields found.")
            .finish());
    }
    #[allow(clippy::cast_precision_loss, reason = "display")]
    Ok(t.set(n as f64, group(n))
        .note(format!("mean gap {:.0} days", gap.unwrap_or(0.0)))
        .finish())
}

// ---------------------------------------------------------------------------------------------
// ticker and hero

/// The newest events, newest first (12 §1.3).
#[allow(
    clippy::too_many_lines,
    reason = "four sources of events, one query each"
)]
pub fn ticker(
    c: &Connection,
    now: i64,
    tz: &jiff::tz::TimeZone,
    limit: usize,
) -> Result<Vec<TickerLine>> {
    let lim = i64::try_from(limit).unwrap_or(20);
    let mut out: Vec<TickerLine> = Vec::new();
    {
        let mut st = c.prepare(
            "SELECT created_at, client, tool, json_array_length(returned), latency_ms FROM recall_log
              WHERE created_at <= ?1 ORDER BY created_at DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![now, lim], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for r in rows {
            let (at, client, tool, n, ms) = r?;
            out.push(TickerLine {
                at,
                kind: "recall",
                text: format!(
                    "{} · {} · {} · {} {} · {} ms",
                    clock(at, tz),
                    client_label(&client),
                    tool.strip_prefix("hook:")
                        .map_or(tool.as_str(), |_| "recall"),
                    group(n),
                    if n == 1 { "entry" } else { "entries" },
                    ms
                ),
            });
        }
    }
    {
        let mut st = c.prepare(
            "SELECT created_at, severity FROM lessons WHERE created_at <= ?1 ORDER BY created_at DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![now, lim], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (at, sev) = r?;
            out.push(TickerLine {
                at,
                kind: "lesson",
                text: format!("{} · CORTEX · new lesson · {sev}", clock(at, tz)),
            });
        }
    }
    {
        let mut st = c.prepare(
            "SELECT sealed_at, day, entry_count, status FROM blocks WHERE sealed_at IS NOT NULL AND sealed_at <= ?1
              ORDER BY sealed_at DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![now, lim], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for r in rows {
            let (at, day, n, status) = r?;
            out.push(TickerLine {
                at,
                kind: "block",
                text: format!(
                    "{} · ledger · day {day} {} · {} entries",
                    clock(at, tz),
                    if status == "stamped" {
                        "stamped"
                    } else {
                        "sealed"
                    },
                    group(n.unwrap_or(0))
                ),
            });
        }
    }
    {
        let mut st = c.prepare(
            "SELECT finished_at, type, progress_detail FROM jobs WHERE status = 'done' AND type <> 'pulse_minutely'
               AND finished_at IS NOT NULL AND finished_at <= ?1 ORDER BY finished_at DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![now, lim], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (at, kind) = r?;
            out.push(TickerLine {
                at,
                kind: "job",
                text: format!(
                    "{} · CORTEX · {} · done",
                    clock(at, tz),
                    kind.replace('_', " ")
                ),
            });
        }
    }
    out.sort_by(|a, b| b.at.cmp(&a.at).then(a.text.cmp(&b.text)));
    out.truncate(limit);
    Ok(out)
}

fn hero(c: &Connection, s: Span, tiles: &[Tile]) -> Result<Value> {
    let get = |id: &str| tiles.iter().find(|t| t.id == id);
    let records: i64 = c.query_row(
        "SELECT coalesce(sum(record_count), 0) FROM space_stats",
        [],
        |r| r.get(0),
    )?;
    let recalls_today: i64 = c.query_row(
        "SELECT count(*) FROM recall_log WHERE created_at >= ?1 AND created_at <= ?2",
        params![s.day, s.now],
        |r| r.get(0),
    )?;
    let tok = get("TOKENS_TODAY")
        .and_then(|t| {
            t.data
                .get("in")
                .and_then(Value::as_i64)
                .zip(t.data.get("out").and_then(Value::as_i64))
        })
        .map_or(0, |(a, b)| a + b);
    let sessions = get("SESSIONS_LIVE").and_then(|t| t.value).unwrap_or(0.0);
    Ok(json!({
        "records": records, "records_display": group(records),
        "tokens_today": tok, "tokens_display": tokens(tok),
        "recalls_today": recalls_today, "recalls_display": group(recalls_today),
        "sessions_live": sessions,
    }))
}

/// The whole of Pulse now.
pub fn snapshot(c: &Connection, now: i64, tz: &jiff::tz::TimeZone) -> Result<Pulse> {
    let s = span(now, tz)?;
    // grid order (12 §1): packed by rows of 12 units with the three 2×2 tiles side by side, so the
    // grid has no holes at 12 columns (36 units: three rows)
    let tiles = vec![
        tokens_today(c, s)?,
        spend_month(c, s, tz)?,
        recall_latency(c, s)?,
        heatmap(c, s, tz)?,
        memory_growth(c, s, tz)?,
        context_saved(c, s)?,
        mistakes_avoided(c, s, tz)?,
        spend_by_agent(c, s)?,
        ingest_rate(c, s)?,
        ledger(c, s, tz)?,
        sessions_live(c, s)?,
        tools_top(c, s)?,
        models(c, s)?,
        brain_health(c)?,
        cache_hit(c, s)?,
        range(c, s)?,
        bridges(c, s)?,
        transfers(c)?,
    ];
    Ok(Pulse {
        at: now,
        tz: tz.iana_name().unwrap_or("UTC").to_string(),
        day_start: s.day,
        month_start: s.month,
        hero: hero(c, s, &tiles)?,
        tiles,
        ticker: ticker(c, now, tz, 20)?,
        demo: c.query_row(
            "SELECT EXISTS (SELECT 1 FROM ai_accounts a WHERE a.provider = 'demo'
                               AND EXISTS (SELECT 1 FROM ai_usage u WHERE u.account_id = a.id))",
            [],
            |r| r.get(0),
        )?,
    })
}

/// `cortex pulse` as text, from the JSON of [`snapshot`]: one line per tile, then the newest
/// ticker line. The CLI prints exactly the numbers the tiles show (12 test 18).
#[must_use]
pub fn text(v: &Value) -> String {
    let mut out = String::new();
    let tiles = v
        .get("tiles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for t in &tiles {
        let id = t.get("id").and_then(Value::as_str).unwrap_or("");
        let line = if let Some(why) = t.get("empty").and_then(Value::as_str) {
            why.to_string()
        } else {
            {
                let mut s = t
                    .get("display")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let note = t.get("note").and_then(Value::as_str).unwrap_or("");
                if !note.is_empty() {
                    s.push_str("  ");
                    s.push_str(note);
                }
                if t.get("estimate").and_then(Value::as_bool) == Some(true) {
                    s.push_str("  ≈ estimate");
                }
                s
            }
        };
        let _ = writeln!(out, "{id:<17} {line}");
    }
    if let Some(l) = v
        .get("ticker")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|l| l.get("text"))
        .and_then(Value::as_str)
    {
        let _ = writeln!(out, "{:<17} {l}", "LAST");
    }
    out
}
