//! MCP server: stdio bridge and Streamable HTTP (07 §2).
//!
//! JSON-RPC 2.0 is implemented here by hand: the official SDK `rmcp` named in 07 §2.1 is not among
//! the crates this build may use, and the protocol surface CORTEX needs is small.
//!
//! * [`server`] — sessions and every method (initialize, tools, resources, prompts, completions,
//!   logging, ping, cancellation, progress, approval wait, elicitation);
//! * [`http`] — `POST/GET/DELETE /mcp` (Streamable HTTP) and `POST /mcp/bridge` (stdio bridge
//!   upgrade, Unix socket only);
//! * [`bridge`] — `cortex mcp`, the thin stdio ⇄ socket copier (20 §3.1).

#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::doc_markdown,
    clippy::similar_names,
    clippy::items_after_statements,
    clippy::unnecessary_wraps,
    reason = "protocol glue; logic lints stay on"
)]

pub mod bridge;
pub mod http;
pub mod server;

pub use server::Mcp;

use serde_json::Value;

/// What the MCP server needs from the service around it.
pub trait Host: cortex_tools::Env + 'static {
    /// The record is locked (06 §6).
    fn locked(&self) -> bool;
    /// Strict lock mode.
    fn strict(&self) -> bool;
    /// `security.agents_read_while_locked` (standard mode only).
    fn agents_read_while_locked(&self) -> bool;
    /// `agents.approval_wait_s` (default 45).
    fn approval_wait_s(&self) -> u64;
    /// Looks at the client's process chain.
    fn inspector(&self) -> &dyn cortex_tools::clients::Inspector;
    /// Show the approval panel (the app; started in the background when it is closed).
    fn ask_person(&self, panel: &Value);
    /// Is this the app's API token (not a client token)?
    fn is_app_token(&self, token: &str) -> bool;
    /// Did this request come through the Unix socket (same user)?
    fn on_socket(&self, req: &axum::extract::Request) -> bool;
    /// The client the service found behind a socket connection (spec 23 §2): a known agent or
    /// "Scripts". `None` for the person, whose bridge is identified as before.
    fn detected_client(
        &self,
        _req: &axum::extract::Request,
    ) -> Option<cortex_tools::clients::Identity> {
        None
    }
    /// May the client a token belongs to use it from this HTTP connection (D-069): the service
    /// found that very agent behind the connection. `true` when the service does not look.
    fn http_client_ok(
        &self,
        _client: &cortex_tools::clients::Client,
        _ext: &axum::http::Extensions,
    ) -> bool {
        true
    }
}

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
