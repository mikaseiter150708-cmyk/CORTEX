//! The budget guard (05 §2.6). Every configured provider access is an account (`ai_accounts`) with one
//! kind of billing:
//!
//! * `metered` — a pay-as-you-go key. A monthly limit is mandatory: without one nothing is sent.
//! * `quota` — a subscription. Own tokens are counted per rolling window against a share of the
//!   window's capacity that the owner set.
//! * `free_local` — a model on this machine: no money, but a limit of busy minutes per day.
//!
//! [`check`] is asked before every single call with the cost the call can have at most; when the rest
//! does not cover it, the call is not sent (the limit is never overrun "by one call"). [`record`]
//! writes what a call really used to `ai_usage`.

use super::provider::Usage;
use crate::ids::new_id;
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// Share of the monthly limit kept for Ask, chat and MCP `ask`.
pub const ASK_RESERVE: f64 = 0.10;
/// From this share of the limit on only priorities up to [`WARN_MAX_PRIORITY`] run.
pub const WARN_AT: f64 = 0.8;
/// Highest priority number that still runs in state `warn` (lessons, classification, facts).
pub const WARN_MAX_PRIORITY: u8 = 4;
/// From this priority number on jobs wait until midnight when the day's allowance is used up.
pub const PACED_MIN_PRIORITY: u8 = 5;
/// Steps paid from the reserve.
pub const ASK_STEPS: [&str; 3] = ["ask", "chat", "mcp_ask"];
/// Pause after a subscription tool reported its limit without a reset time.
pub const QUOTA_PAUSE_MS: i64 = 60 * 60 * 1000;

/// `ai_accounts.billing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Billing {
    /// Pay as you go.
    Metered,
    /// Subscription with a rolling window.
    Quota,
    /// Model on this machine.
    FreeLocal,
}

impl Billing {
    /// Stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Metered => "metered",
            Self::Quota => "quota",
            Self::FreeLocal => "free_local",
        }
    }

    fn parse(s: &str) -> Result<Self> {
        match s {
            "metered" => Ok(Self::Metered),
            "quota" => Ok(Self::Quota),
            "free_local" => Ok(Self::FreeLocal),
            other => Err(Error::Invalid(format!("billing {other}"))),
        }
    }
}

/// One row of `ai_accounts`: a provider the owner chose.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Account {
    /// `acc_…`
    pub id: String,
    /// Provider name (`anthropic`, `openai`, `ollama`, …).
    pub provider: String,
    /// Billing kind.
    pub billing: Billing,
    /// Monthly limit; mandatory for `metered`.
    pub monthly_cap: Option<f64>,
    /// Currency of the limit.
    pub currency: String,
    /// Length of the quota window in hours.
    pub quota_window_hours: i64,
    /// Estimated capacity of one window in tokens, set by the owner.
    pub quota_tokens: Option<i64>,
    /// Share of the window CORTEX may use.
    pub quota_share: f64,
    /// Busy minutes per day for a local model.
    pub max_busy_minutes_per_day: i64,
    /// Paused until this moment (button "Pause AI", or a reported rate limit).
    pub paused_until: Option<i64>,
}

const COLS: &str =
    "id, provider, billing, monthly_cap, currency, quota_window_hours, quota_tokens, \
                    quota_share, max_busy_minutes_per_day, paused_until";

fn account_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Account, String)> {
    let billing: String = r.get(2)?;
    Ok((
        Account {
            id: r.get(0)?,
            provider: r.get(1)?,
            billing: Billing::Metered,
            monthly_cap: r.get(3)?,
            currency: r.get(4)?,
            quota_window_hours: r.get(5)?,
            quota_tokens: r.get(6)?,
            quota_share: r.get(7)?,
            max_busy_minutes_per_day: r.get(8)?,
            paused_until: r.get(9)?,
        },
        billing,
    ))
}

impl Account {
    /// Create an account. This is the owner's act of choosing a provider; nothing else creates one.
    pub fn create(
        conn: &Connection,
        provider: &str,
        billing: Billing,
        monthly_cap: Option<f64>,
        now_ms: i64,
    ) -> Result<Self> {
        if monthly_cap.is_some_and(|c| !c.is_finite() || c < 0.0) {
            return Err(Error::Invalid("monthly limit must be zero or more".into()));
        }
        let id = new_id("acc");
        conn.execute(
            "INSERT INTO ai_accounts(id, provider, billing, monthly_cap, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, provider, billing.as_str(), monthly_cap, now_ms],
        )?;
        Self::load(conn, &id)
    }

    /// Load by id.
    pub fn load(conn: &Connection, id: &str) -> Result<Self> {
        let row = conn
            .query_row(
                &format!("SELECT {COLS} FROM ai_accounts WHERE id = ?1"),
                [id],
                account_row,
            )
            .optional()?;
        let (mut a, billing) = row.ok_or_else(|| Error::NotFound(format!("account {id}")))?;
        a.billing = Billing::parse(&billing)?;
        Ok(a)
    }

    /// The account the owner set up for a provider (the oldest, if there are several); `None` when the
    /// owner has not chosen this provider.
    pub fn for_provider(conn: &Connection, provider: &str) -> Result<Option<Self>> {
        let row = conn
            .query_row(
                &format!(
                    "SELECT {COLS} FROM ai_accounts WHERE provider = ?1 ORDER BY created_at, id LIMIT 1"
                ),
                [provider],
                account_row,
            )
            .optional()?;
        match row {
            Some((mut a, billing)) => {
                a.billing = Billing::parse(&billing)?;
                Ok(Some(a))
            }
            None => Ok(None),
        }
    }

    /// Pause the account until `until_ms` (`None` lifts the pause).
    pub fn pause(conn: &Connection, id: &str, until_ms: Option<i64>) -> Result<()> {
        conn.execute(
            "UPDATE ai_accounts SET paused_until = ?2 WHERE id = ?1",
            params![id, until_ms],
        )?;
        Ok(())
    }
}

/// The calendar month and day around a moment, in the owner's time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// First millisecond of the month.
    pub month_start_ms: i64,
    /// First millisecond of the next month (the reset).
    pub next_month_ms: i64,
    /// First millisecond of today.
    pub day_start_ms: i64,
    /// Days until the end of the month, today included.
    pub days_left: u32,
    /// Days of the month gone, today included.
    pub days_elapsed: u32,
    /// Days of the month.
    pub days_in_month: u32,
}

/// Month and day of `now_ms` in `tz`.
pub fn period(now_ms: i64, tz: &jiff::tz::TimeZone) -> Result<Period> {
    let bad = |e: jiff::Error| Error::Invalid(format!("time: {e}"));
    let ts = jiff::Timestamp::from_millisecond(now_ms).map_err(bad)?;
    let today = tz.to_datetime(ts).date();
    let first = today.first_of_month();
    let next = today.last_of_month().tomorrow().map_err(bad)?;
    let start = |d: jiff::civil::Date| -> Result<i64> {
        Ok(d.to_zoned_datetime(tz.clone())
            .map_err(bad)?
            .timestamp()
            .as_millisecond())
    };
    let days_in_month = u32::try_from(today.days_in_month()).unwrap_or(30);
    let day = u32::try_from(today.day()).unwrap_or(1);
    Ok(Period {
        month_start_ms: start(first)?,
        next_month_ms: start(next)?,
        day_start_ms: start(today)?,
        days_left: days_in_month - day + 1,
        days_elapsed: day,
        days_in_month,
    })
}

/// State of a metered account (table of §2.6), most severe first when several apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetState {
    /// Normal.
    Ok,
    /// The day's allowance is used: priorities from 5 on wait until midnight.
    Paced,
    /// 80 % of the limit used: only priorities up to 4 run.
    Warn,
    /// The pipeline's part is used; Ask continues from the reserve.
    PipelinePaused,
    /// The limit is used; nothing runs until the first of the month.
    Paused,
}

/// The numbers of a metered account for one moment; what "Budgets & costs" shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BudgetView {
    /// State.
    pub state: BudgetState,
    /// Monthly limit.
    pub monthly_cap: f64,
    /// Spent this month, everything.
    pub spent_m: f64,
    /// Spent this month by the pipeline (everything but Ask).
    pub spent_pipeline_m: f64,
    /// Spent today by the pipeline.
    pub spent_pipeline_today: f64,
    /// Reserve for Ask: 10 % of the limit.
    pub reserved_ask: f64,
    /// Limit minus reserve.
    pub pipeline_cap: f64,
    /// Days left in the month, today included.
    pub days_left: u32,
    /// `max(0, (pipeline_cap − spent_pipeline_m) / days_left) · 1.5`.
    pub daily_allow: f64,
    /// Share of the limit used, 0–1 and above.
    pub used: f64,
    /// Forecast for the end of the month: `spent_m / days_elapsed · days_in_month`.
    pub forecast: f64,
    /// When the month resets.
    pub resets_at_ms: i64,
}

/// Why the budget does not allow a call.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum BudgetRefusal {
    /// Metered account without a monthly limit: "Set a monthly limit to start".
    NoMonthlyCap,
    /// The price of the model is unknown, so the cost cannot be bounded.
    NoPrice,
    /// The account is paused.
    AccountPaused {
        /// Until when.
        until_ms: i64,
    },
    /// The monthly limit is used.
    Paused {
        /// Reset.
        resets_at_ms: i64,
    },
    /// The pipeline's part of the limit is used (Ask still runs).
    PipelinePaused,
    /// 80 % used and this priority waits.
    WarnPriority,
    /// The day's allowance is used and this priority waits until midnight.
    Paced,
    /// This call could cost more than what is left.
    WouldExceed {
        /// Most the call can cost.
        call_max: f64,
        /// What is left for it.
        remaining: f64,
    },
    /// Subscription: no window capacity set, so no share of it can be kept.
    QuotaUnknown,
    /// Subscription: the share of the current window is used.
    QuotaWindow {
        /// Tokens used in the window.
        used: u64,
        /// Tokens CORTEX may use per window.
        limit: u64,
    },
    /// Local model: the busy minutes of today are used.
    BusyMinutes {
        /// Minutes used today.
        used: u64,
        /// Minutes per day.
        limit: u64,
    },
}

impl std::fmt::Display for BudgetRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMonthlyCap => f.write_str("Set a monthly limit to start"),
            Self::NoPrice => f.write_str("No price is known for this model"),
            Self::AccountPaused { .. } => f.write_str("AI is paused for this account"),
            Self::Paused { .. } => f.write_str("The monthly AI limit is used up"),
            Self::PipelinePaused => {
                f.write_str("The monthly AI limit for memory building is used up")
            }
            Self::WarnPriority => {
                f.write_str("AI budget above 80 %: only lessons, classification and facts run")
            }
            Self::Paced => f.write_str("Today's AI allowance is used; this waits until midnight"),
            Self::WouldExceed { .. } => {
                f.write_str("This call could cost more than what is left of the AI limit")
            }
            Self::QuotaUnknown => f.write_str("Set the capacity of a subscription window to start"),
            Self::QuotaWindow { .. } => f.write_str("The share of the subscription window is used"),
            Self::BusyMinutes { .. } => {
                f.write_str("The local model has used its minutes for today")
            }
        }
    }
}

/// What a call is for: Ask is paid from the reserve, everything else is the pipeline.
#[must_use]
pub fn is_ask(step: &str) -> bool {
    ASK_STEPS.contains(&step)
}

fn sum_cost(
    conn: &Connection,
    account: &str,
    from_ms: i64,
    to_ms: i64,
    ask: Option<bool>,
) -> Result<f64> {
    let list = ASK_STEPS.map(|s| format!("'{s}'")).join(",");
    let filter = match ask {
        None => String::new(),
        Some(true) => format!(" AND step IN ({list})"),
        Some(false) => format!(" AND step NOT IN ({list})"),
    };
    Ok(conn.query_row(
        &format!(
            "SELECT coalesce(sum(cost_usd), 0.0) FROM ai_usage WHERE account_id = ?1 AND at >= ?2 AND at < ?3{filter}"
        ),
        params![account, from_ms, to_ms],
        |r| r.get(0),
    )?)
}

/// The numbers of a metered account. `Err(NoMonthlyCap)` inside `Ok` when no limit is set.
pub fn view(
    conn: &Connection,
    account: &Account,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> Result<std::result::Result<BudgetView, BudgetRefusal>> {
    let Some(cap) = account.monthly_cap else {
        return Ok(Err(BudgetRefusal::NoMonthlyCap));
    };
    let p = period(now_ms, tz)?;
    let spent_m = sum_cost(conn, &account.id, p.month_start_ms, p.next_month_ms, None)?;
    let spent_pipeline_m = sum_cost(
        conn,
        &account.id,
        p.month_start_ms,
        p.next_month_ms,
        Some(false),
    )?;
    let spent_pipeline_today = sum_cost(
        conn,
        &account.id,
        p.day_start_ms,
        p.next_month_ms,
        Some(false),
    )?;
    let reserved_ask = ASK_RESERVE * cap;
    let pipeline_cap = cap - reserved_ask;
    let daily_allow = ((pipeline_cap - spent_pipeline_m) / f64::from(p.days_left)).max(0.0) * 1.5;
    let used = if cap > 0.0 { spent_m / cap } else { 1.0 };
    let state = if spent_m >= cap {
        BudgetState::Paused
    } else if spent_pipeline_m >= pipeline_cap {
        BudgetState::PipelinePaused
    } else if used >= WARN_AT {
        BudgetState::Warn
    } else if spent_pipeline_today >= daily_allow {
        BudgetState::Paced
    } else {
        BudgetState::Ok
    };
    Ok(Ok(BudgetView {
        state,
        monthly_cap: cap,
        spent_m,
        spent_pipeline_m,
        spent_pipeline_today,
        reserved_ask,
        pipeline_cap,
        days_left: p.days_left,
        daily_allow,
        used,
        forecast: spent_m / f64::from(p.days_elapsed) * f64::from(p.days_in_month),
        resets_at_ms: p.next_month_ms,
    }))
}

/// One call that wants to be sent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ask<'a> {
    /// Step (`ai_usage.step`).
    pub step: &'a str,
    /// Priority in the job graph (0 = highest).
    pub priority: u8,
    /// Most the call can cost: input as counted, output at `max_tokens`. `None`: no price known.
    pub call_max_cost: Option<f64>,
    /// Most tokens the call can use (input + `max_tokens`).
    pub call_max_tokens: u64,
}

fn non_negative(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// May this call be sent now? `Ok(Ok(()))` yes; `Ok(Err(why))` no, and nothing was sent or spent.
pub fn check(
    conn: &Connection,
    account: &Account,
    ask: &Ask<'_>,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> Result<std::result::Result<(), BudgetRefusal>> {
    if let Some(until_ms) = account.paused_until.filter(|u| *u > now_ms) {
        return Ok(Err(BudgetRefusal::AccountPaused { until_ms }));
    }
    Ok(match account.billing {
        Billing::Metered => {
            let v = match view(conn, account, now_ms, tz)? {
                Ok(v) => v,
                Err(why) => return Ok(Err(why)),
            };
            let Some(call_max) = ask.call_max_cost else {
                return Ok(Err(BudgetRefusal::NoPrice));
            };
            let from_reserve = is_ask(ask.step);
            if v.spent_m >= v.monthly_cap {
                Err(BudgetRefusal::Paused {
                    resets_at_ms: v.resets_at_ms,
                })
            } else if !from_reserve && v.spent_pipeline_m >= v.pipeline_cap {
                Err(BudgetRefusal::PipelinePaused)
            } else if !from_reserve && v.used >= WARN_AT && ask.priority > WARN_MAX_PRIORITY {
                Err(BudgetRefusal::WarnPriority)
            } else if !from_reserve
                && v.spent_pipeline_today >= v.daily_allow
                && ask.priority >= PACED_MIN_PRIORITY
            {
                Err(BudgetRefusal::Paced)
            } else {
                let total_left = v.monthly_cap - v.spent_m;
                let remaining = if from_reserve {
                    total_left
                } else {
                    total_left.min(v.pipeline_cap - v.spent_pipeline_m)
                };
                if call_max > remaining {
                    Err(BudgetRefusal::WouldExceed {
                        call_max,
                        remaining,
                    })
                } else {
                    Ok(())
                }
            }
        }
        Billing::Quota => {
            let Some(capacity) = account.quota_tokens.filter(|t| *t > 0) else {
                return Ok(Err(BudgetRefusal::QuotaUnknown));
            };
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "token counts far below 2^53, share within 0..=1"
            )]
            let limit = (capacity as f64 * account.quota_share.clamp(0.0, 1.0)).floor() as u64;
            let from = now_ms - account.quota_window_hours.max(1) * 3_600_000;
            let used: i64 = conn.query_row(
                "SELECT coalesce(sum(tokens_in + tokens_cache_write + tokens_out), 0) FROM ai_usage \
                  WHERE account_id = ?1 AND at > ?2",
                params![account.id, from],
                |r| r.get(0),
            )?;
            let used = non_negative(used);
            if used + ask.call_max_tokens > limit {
                Err(BudgetRefusal::QuotaWindow { used, limit })
            } else {
                Ok(())
            }
        }
        Billing::FreeLocal => {
            let p = period(now_ms, tz)?;
            let busy_ms: i64 = conn.query_row(
                "SELECT coalesce(sum(duration_ms), 0) FROM ai_usage WHERE account_id = ?1 AND at >= ?2",
                params![account.id, p.day_start_ms],
                |r| r.get(0),
            )?;
            let used = non_negative(busy_ms) / 60_000;
            let limit = non_negative(account.max_busy_minutes_per_day);
            if used >= limit {
                Err(BudgetRefusal::BusyMinutes { used, limit })
            } else {
                Ok(())
            }
        }
    })
}

/// What one call used.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageRow<'a> {
    /// Account.
    pub account_id: &'a str,
    /// Derivation run, if any.
    pub run_id: Option<&'a str>,
    /// Job, if any.
    pub job_id: Option<&'a str>,
    /// Step.
    pub step: &'a str,
    /// Model.
    pub model: &'a str,
    /// Tokens.
    pub usage: Usage,
    /// Sent over a batch API.
    pub batch_api: bool,
    /// Cost by the price list.
    pub cost_usd: f64,
    /// How long the call took.
    pub duration_ms: i64,
    /// When.
    pub at_ms: i64,
}

fn as_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Write one row of `ai_usage`.
pub fn record(conn: &Connection, row: &UsageRow<'_>) -> Result<()> {
    conn.execute(
        "INSERT INTO ai_usage(account_id, run_id, job_id, step, model, tokens_in, tokens_cached, \
         tokens_cache_write, tokens_out, batch_api, cost_usd, at, duration_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            row.account_id,
            row.run_id,
            row.job_id,
            row.step,
            row.model,
            as_i64(row.usage.tokens_in),
            as_i64(row.usage.tokens_cached),
            as_i64(row.usage.tokens_cache_write),
            as_i64(row.usage.tokens_out),
            row.batch_api,
            row.cost_usd,
            row.at_ms,
            row.duration_ms.max(0),
        ],
    )?;
    Ok(())
}

/// The steps that cost most this month, highest first (for the table of the top 5).
pub fn top_steps(
    conn: &Connection,
    account_id: &str,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
    limit: u32,
) -> Result<Vec<(String, f64)>> {
    let p = period(now_ms, tz)?;
    let mut st = conn.prepare(
        "SELECT step, sum(cost_usd) AS c FROM ai_usage WHERE account_id = ?1 AND at >= ?2 AND at < ?3 \
          GROUP BY step ORDER BY c DESC, step LIMIT ?4",
    )?;
    let rows = st.query_map(
        params![account_id, p.month_start_ms, p.next_month_ms, limit],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Busy time of one model call for the day's minutes (05 §2.6). `wall_ms` is the record clock's
/// difference, `awake_ms` the monotonic clock's, which stands still while the Mac sleeps. When the
/// two differ by more than a minute the Mac slept during the call, and only the awake time counts:
/// a call that was cut by a night's sleep must not use up the day's minutes. Otherwise the record
/// clock counts (tests drive it).
#[must_use]
pub fn busy_ms(wall_ms: i64, awake_ms: i64) -> i64 {
    if wall_ms > awake_ms.saturating_add(60_000) {
        awake_ms.max(0)
    } else {
        wall_ms.max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_during_a_call_does_not_count_as_busy() {
        // a 5.8 s call over which the Mac slept 17 minutes
        assert_eq!(busy_ms(1_009_360, 5_800), 5_800);
        // awake: the record clock counts
        assert_eq!(busy_ms(5_215, 5_214), 5_215);
        // a test clock that steps more than the real time, under a minute
        assert_eq!(busy_ms(30_000, 1), 30_000);
        assert_eq!(busy_ms(-5, 0), 0);
    }

    fn zurich() -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get("Europe/Zurich").unwrap()
    }

    fn ms(s: &str) -> i64 {
        s.parse::<jiff::Timestamp>().unwrap().as_millisecond()
    }

    #[test]
    fn month_and_day_follow_the_local_zone() {
        // 30 Nov 2026 23:30 UTC is already 1 Dec 00:30 in Zurich
        let p = period(ms("2026-11-30T23:30:00Z"), &zurich()).unwrap();
        assert_eq!(p.month_start_ms, ms("2026-11-30T23:00:00Z"));
        assert_eq!(p.day_start_ms, ms("2026-11-30T23:00:00Z"));
        assert_eq!(p.next_month_ms, ms("2026-12-31T23:00:00Z"));
        assert_eq!((p.days_left, p.days_elapsed, p.days_in_month), (31, 1, 31));
        // mid-month, and a month with a clock change (March, 31 days)
        let p = period(ms("2026-03-20T12:00:00Z"), &zurich()).unwrap();
        assert_eq!(p.month_start_ms, ms("2026-02-28T23:00:00Z"));
        assert_eq!(p.next_month_ms, ms("2026-03-31T22:00:00Z"));
        assert_eq!((p.days_left, p.days_elapsed, p.days_in_month), (12, 20, 31));
        // February
        let p = period(ms("2027-02-28T12:00:00Z"), &zurich()).unwrap();
        assert_eq!((p.days_left, p.days_elapsed, p.days_in_month), (1, 28, 28));
    }

    #[test]
    fn ask_steps() {
        assert!(is_ask("ask") && is_ask("chat") && is_ask("mcp_ask"));
        assert!(!is_ask("classify") && !is_ask("detect_lessons"));
    }
}
