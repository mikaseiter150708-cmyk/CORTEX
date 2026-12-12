//! Phase 6 "alive", first half (spec 10, phase 6 items 1–11): consolidation and bridges (05 §14,
//! §15), reinforcement and forgetting (05 §16), the morning brief (05 §15.4, 08 §5.2), looking back
//! (08 §5.18), quick capture with the daily note (04 §15.31, 08 §5.13), the write editor (08 §5.14),
//! the energy, water and CO₂ estimates of Pulse (12 §3) and the evaluation runs (05 §20).
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "counts, days, shares and scores are small"
)]
#![allow(
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::format_push_string,
    reason = "SQL rows read into tuples and formulas written as in the spec, as in the recall module"
)]

pub mod bridges;
pub mod brief;
pub mod capture;
pub mod energy;
pub mod eval;
pub mod hubs;
pub mod lookback;
pub mod sleep;
pub mod strength;
pub mod write;

use rusqlite::Connection;

/// The owner's zone: the ledger zone (`settings.ledger.timezone`), else the system zone.
#[must_use]
pub fn tz_of(conn: &Connection) -> jiff::tz::TimeZone {
    crate::db::get_setting(conn, "ledger.timezone")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::to_string))
        .and_then(|n| jiff::tz::TimeZone::get(&n).ok())
        .unwrap_or_else(jiff::tz::TimeZone::system)
}
