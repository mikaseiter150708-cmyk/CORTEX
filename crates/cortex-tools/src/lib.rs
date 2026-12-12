//! The tool registry shared by REST, MCP, CLI and the app (07 §0 rule 1, §2).
//!
//! * [`registry`] — every tool with class, annotations and schema (07 §2.8, 19 §4);
//! * [`tools`] — the handlers and the one call path ([`tools::invoke`]);
//! * [`clients`] — who the client is, its profile and tokens, and the config writers (§2.2, §2.12);
//! * [`access`], [`approval`], [`confirm`], [`rate`] — rights per space, approval per agent,
//!   "waits for yes" and rate limits (§2.3–§2.5);
//! * [`recall`] — the seam to the recall engine (05).

#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::doc_markdown,
    clippy::map_unwrap_or,
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::single_match_else,
    clippy::many_single_char_names,
    clippy::items_after_statements,
    reason = "SQL and JSON glue of many small handlers; logic lints stay on"
)]

pub mod access;
pub mod approval;
pub mod clients;
pub mod confirm;
pub mod ctx;
pub mod error;
pub mod paths;
pub mod rate;
pub mod recall;
pub mod registry;
pub mod resources;
pub mod schema;
pub mod tools;

pub use ctx::{Ctx, Env, Out};
pub use error::{ToolError, ToolResult};

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
