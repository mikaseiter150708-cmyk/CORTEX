//! What a tool handler gets: the service around it ([`Env`]), the calling client with its rights,
//! and helpers for times, periods and references shared by every handler.

use crate::access::Access;
use crate::clients::Client;
use crate::error::{ToolError, ToolResult};
use crate::recall::RecallEngine;
use cortex_core::clock::Clock;
use cortex_core::db::Db;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::path::Path;

/// The service a handler runs in.
pub trait Env: Send + Sync {
    /// The record's database.
    fn db(&self) -> &Db;
    /// The clock.
    fn clock(&self) -> &dyn Clock;
    /// Now, ms.
    fn now(&self) -> i64 {
        self.clock().now_ms()
    }
    /// Publish an event on the service's bus (07 §1.4).
    fn emit(&self, kind: &'static str, data: Value);
    /// Wake the job worker after a job was queued.
    fn wake_worker(&self);
    /// The record folder.
    fn home(&self) -> &Path;
    /// The recall engine (05).
    fn recall(&self) -> &dyn RecallEngine;
    /// The service's recall caches (05 §18), if it keeps them.
    fn caches(&self) -> Option<&cortex_core::cache::Caches> {
        None
    }
}

/// A call's context.
pub struct Ctx<'a> {
    /// Service.
    pub env: &'a dyn Env,
    /// Calling client.
    pub client: Client,
    /// Its rights.
    pub access: Access,
    /// `mcp` | `api` | `cli` | `hook` | `app`.
    pub surface: &'static str,
    /// MCP session id.
    pub session: Option<String>,
    /// `rcl_…` of this call when it reads the record (07 §2.8: every read tool writes a line in
    /// `recall_log`).
    pub recall_id: Option<String>,
}

/// A tool's successful answer (07 §2.6).
#[derive(Debug, Clone, Default)]
pub struct Out {
    /// `structuredContent`.
    pub structured: Value,
    /// Compact text for models.
    pub text: String,
    /// Objects named (up to 10 become `resource_link`s).
    pub links: Vec<String>,
}

impl Out {
    /// New answer.
    #[must_use]
    pub fn new(structured: Value, text: impl Into<String>) -> Self {
        Self {
            structured,
            text: text.into(),
            links: Vec::new(),
        }
    }
    /// With named objects.
    #[must_use]
    pub fn links(mut self, l: Vec<String>) -> Self {
        self.links = l;
        self
    }
}

impl Ctx<'_> {
    /// Now, ms.
    #[must_use]
    pub fn now(&self) -> i64 {
        self.env.now()
    }
    /// A reader.
    pub fn reader(&self) -> ToolResult<cortex_core::db::Reader<'_>> {
        Ok(self.env.db().reader()?)
    }
    /// Run `f` in an immediate write transaction.
    pub fn write<T>(&self, f: impl FnOnce(&Connection) -> ToolResult<T>) -> ToolResult<T> {
        let mut w = self.env.db().writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(ToolError::from)?;
        let v = f(&tx)?;
        tx.commit().map_err(ToolError::from)?;
        Ok(v)
    }
}

/// RFC 3339 with the Mac's offset (07 §0.1).
#[must_use]
pub fn time(ms: i64) -> String {
    let tz = TimeZone::system();
    let Ok(ts) = Timestamp::from_millisecond(ms) else {
        return String::new();
    };
    let dt = tz.to_datetime(ts);
    let off = tz.to_offset(ts).seconds();
    let (sign, off) = if off < 0 { ('-', -off) } else { ('+', off) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        off / 3600,
        (off % 3600) / 60
    )
}

/// `YYYY-MM-DD` in the Mac's zone.
#[must_use]
pub fn day(ms: i64) -> String {
    Timestamp::from_millisecond(ms).map_or_else(
        |_| String::new(),
        |t| TimeZone::system().to_datetime(t).date().to_string(),
    )
}

fn day_start(d: Date) -> Option<i64> {
    d.to_zoned_datetime(TimeZone::system())
        .ok()
        .map(|z| z.timestamp().as_millisecond())
}

fn range(a: Date, b_excl: Date) -> Option<(i64, i64)> {
    Some((day_start(a)?, day_start(b_excl)?))
}

fn month_range(y: i16, m: i8) -> Option<(i64, i64)> {
    let a = Date::new(y, m, 1).ok()?;
    let b = a.checked_add(1.month()).ok()?;
    range(a, b)
}

const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// One endpoint of a period as `[start, end)` in ms: RFC 3339, date, month, year or a natural
/// phrase (`yesterday`, `last week`, `October`, `last spring`, `last 30 days`), resolved in the
/// Mac's zone.
#[must_use]
pub fn parse_point(s: &str, now_ms: i64) -> Option<(i64, i64)> {
    let t = s.trim().to_lowercase();
    if let Ok(ts) = s.trim().parse::<Timestamp>() {
        let m = ts.as_millisecond();
        return Some((m, m + 1));
    }
    if let Ok(d) = t.parse::<Date>() {
        return range(d, d.checked_add(1.day()).ok()?);
    }
    let today = TimeZone::system()
        .to_datetime(Timestamp::from_millisecond(now_ms).ok()?)
        .date();
    if let Some((y, m)) = t.split_once('-') {
        if let (Ok(y), Ok(m)) = (y.parse::<i16>(), m.parse::<i8>()) {
            return month_range(y, m);
        }
    }
    if t.len() == 4 {
        if let Ok(y) = t.parse::<i16>() {
            return range(Date::new(y, 1, 1).ok()?, Date::new(y + 1, 1, 1).ok()?);
        }
    }
    let week_start = |d: Date| {
        let back = i64::from(d.weekday().to_monday_zero_offset());
        d.checked_sub(back.days()).ok()
    };
    match t.as_str() {
        "today" | "now" => return range(today, today.checked_add(1.day()).ok()?),
        "yesterday" => return range(today.checked_sub(1.day()).ok()?, today),
        "this week" => {
            let a = week_start(today)?;
            return range(a, a.checked_add(7.days()).ok()?);
        }
        "last week" => {
            let a = week_start(today)?.checked_sub(7.days()).ok()?;
            return range(a, a.checked_add(7.days()).ok()?);
        }
        "this month" => return month_range(today.year(), today.month()),
        "last month" => {
            let d = today.checked_sub(1.month()).ok()?;
            return month_range(d.year(), d.month());
        }
        "this year" => {
            return range(
                Date::new(today.year(), 1, 1).ok()?,
                Date::new(today.year() + 1, 1, 1).ok()?,
            )
        }
        "last year" => {
            return range(
                Date::new(today.year() - 1, 1, 1).ok()?,
                Date::new(today.year(), 1, 1).ok()?,
            )
        }
        _ => {}
    }
    if let Some(n) = t
        .strip_prefix("last ")
        .and_then(|r| r.strip_suffix(" days"))
        .and_then(|n| n.parse::<i64>().ok())
    {
        return range(
            today.checked_sub(n.days()).ok()?,
            today.checked_add(1.day()).ok()?,
        );
    }
    let (last, word) = match t.strip_prefix("last ") {
        Some(w) => (true, w),
        None => (false, t.as_str()),
    };
    if let Some(i) = MONTHS
        .iter()
        .position(|m| *m == word || m.get(..3) == Some(word))
    {
        let m = i8::try_from(i + 1).ok()?;
        let y = if m < today.month() || (!last && m == today.month()) {
            today.year()
        } else {
            today.year() - 1
        };
        return month_range(y, m);
    }
    let season = match word {
        "spring" => Some(3),
        "summer" => Some(6),
        "autumn" | "fall" => Some(9),
        "winter" => Some(12),
        _ => None,
    };
    if let Some(sm) = season {
        let mut y = today.year();
        let start = |y: i16| Date::new(y, sm, 1).ok();
        // the latest season that has started (`last` = the one before, if we are inside it)
        while start(y)? > today {
            y -= 1;
        }
        let inside = start(y)?.checked_add(3.months()).ok()? > today;
        if last && inside {
            y -= 1;
        }
        let a = start(y)?;
        return range(a, a.checked_add(3.months()).ok()?);
    }
    let _ = Weekday::Monday;
    None
}

/// A period: `from`/`to` resolved to ms (`to` exclusive). Unknown phrases are an
/// `INVALID_ARGUMENT` at `path`.
pub fn period(
    from: Option<&str>,
    to: Option<&str>,
    now: i64,
    path: &str,
) -> ToolResult<(Option<i64>, Option<i64>, Value)> {
    let f = match from {
        Some(s) => Some(parse_point(s, now).ok_or_else(|| {
            ToolError::invalid(&format!("{path}/from"), "unknown date or period")
        })?),
        None => None,
    };
    let t =
        match to {
            Some(s) => Some(parse_point(s, now).ok_or_else(|| {
                ToolError::invalid(&format!("{path}/to"), "unknown date or period")
            })?),
            None => None,
        };
    // a single natural phrase ("last spring", "yesterday") is the whole range; a date, month or
    // year alone means "since"
    let natural =
        from.is_some_and(|s| s.chars().any(char::is_alphabetic) && s.parse::<Timestamp>().is_err());
    let (a, b) = match (f, t) {
        (Some(f), None) if natural => (Some(f.0), Some(f.1)),
        (f, t) => (f.map(|x| x.0), t.map(|x| x.1)),
    };
    let v = json!({ "from": a.map(time), "to": b.map(time) });
    Ok((a, b, v))
}

/// Input helpers.
pub trait Args {
    /// String field.
    fn s(&self, k: &str) -> Option<&str>;
    /// Integer field with default.
    fn i(&self, k: &str, d: i64) -> i64;
    /// Bool field with default.
    fn b(&self, k: &str, d: bool) -> bool;
    /// List of strings.
    fn list(&self, k: &str) -> Option<Vec<String>>;
}

impl Args for Value {
    fn s(&self, k: &str) -> Option<&str> {
        self.get(k).and_then(Value::as_str)
    }
    fn i(&self, k: &str, d: i64) -> i64 {
        self.get(k).and_then(Value::as_i64).unwrap_or(d)
    }
    fn b(&self, k: &str, d: bool) -> bool {
        self.get(k).and_then(Value::as_bool).unwrap_or(d)
    }
    fn list(&self, k: &str) -> Option<Vec<String>> {
        self.get(k).and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
    }
}

/// The `rec_…` id of a record reference: the full id, the short form `rec_<num>` or a ledger seq
/// (`seq_812`, `812`).
pub fn record_id(conn: &Connection, r: &str) -> ToolResult<String> {
    let r = r.trim();
    let hit: Option<String> = if r.starts_with("rec_") && r.len() == 30 {
        conn.query_row("SELECT id FROM records WHERE id = ?1", [r], |x| x.get(0))
            .optional()?
    } else if let Some(n) = r.strip_prefix("rec_").and_then(|n| n.parse::<i64>().ok()) {
        conn.query_row("SELECT id FROM records WHERE num = ?1", [n], |x| x.get(0))
            .optional()?
    } else if let Ok(n) = r.strip_prefix("seq_").unwrap_or(r).parse::<i64>() {
        conn.query_row("SELECT id FROM records WHERE ledger_seq = ?1", [n], |x| {
            x.get(0)
        })
        .optional()?
    } else {
        None
    };
    hit.ok_or_else(|| ToolError::not_found(r))
}

/// Seal state words of 07 §0.1 for a record.
#[must_use]
pub fn seal_word(verified: bool, stamped: bool, sealed_day_closed: bool) -> &'static str {
    if stamped {
        "stamped"
    } else if !sealed_day_closed {
        "pending"
    } else if verified {
        "verified"
    } else {
        "claimed"
    }
}

/// Authorship prefix of the text form (07 §0.1).
#[must_use]
pub fn who(author: &str, speaker_name: Option<&str>) -> String {
    match author {
        "human" => "[you]".into(),
        "quoted" => "[quoted]".into(),
        "system" => "[system]".into(),
        _ => format!("[ai:{}]", speaker_name.unwrap_or("agent")),
    }
}

/// Cut a string to `n` characters with an ellipsis.
#[must_use]
pub fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n).collect();
        t.push('\u{2026}');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_periods_resolve() {
        let now = "2026-12-02T19:04:11Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_millisecond();
        assert!(parse_point("2026-03-01", now).is_some());
        assert!(parse_point("2026-03", now).is_some());
        let (a, b) = parse_point("last spring", now).unwrap();
        assert!(day(a).starts_with("2026-03"));
        assert!(day(b - 1).starts_with("2026-05"));
        let (a, _) = parse_point("october", now).unwrap();
        assert!(day(a).starts_with("2026-10"));
        let (a, _) = parse_point("december", now).unwrap();
        assert!(day(a).starts_with("2026-12"));
        assert!(parse_point("yesterday", now).is_some());
        assert!(parse_point("last 30 days", now).is_some());
        assert!(parse_point("someday maybe", now).is_none());
        let e = period(Some("whenever"), None, now, "/period").unwrap_err();
        assert_eq!(e.details["path"], "/period/from");
    }
}
