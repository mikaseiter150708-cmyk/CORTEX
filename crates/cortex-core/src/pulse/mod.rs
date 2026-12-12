//! Pulse (`spec/12_pulse_dashboard.md`): the live instrument panel of how the person and their AI
//! agents work, from local tables only. Pulse sends nothing anywhere (12 §6): it reads.
//!
//! * [`minutely`] — the aggregate `pulse_minutely` and its job.
//! * [`tiles`] — the snapshot behind the page, `cortex pulse` and `GET /api/pulse`.
//! * [`usage`] — `usage_summary(period)` for MCP.

pub mod minutely;
pub mod tiles;
pub mod usage;

pub use tiles::{snapshot, Pulse, TickerLine, Tile};
pub use usage::usage_summary;
