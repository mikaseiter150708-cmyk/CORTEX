//! The one error format of every door (07 §0.2).

use serde_json::{json, Value};

/// A tool error: code of 07 §0.2, English message, optional hint and details. Messages never carry
/// content of the record, keys or tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolError {
    /// `INVALID_ARGUMENT`, `SPACE_FORBIDDEN`, …
    pub code: &'static str,
    /// One English sentence.
    pub message: String,
    /// What the person or agent can do (boxed: errors stay small, clippy `result_large_err`).
    pub hint: Option<Box<String>>,
    /// Machine-readable details (ids, JSON pointers, counts).
    pub details: Value,
}

/// Every code of 07 §0.2 with its HTTP status and CLI exit code.
pub const CODES: &[(&str, u16, u8)] = &[
    ("INVALID_ARGUMENT", 400, 2),
    ("UNAUTHENTICATED", 401, 5),
    ("AGENT_NOT_APPROVED", 403, 5),
    ("APPROVAL_PENDING", 403, 5),
    ("SPACE_FORBIDDEN", 403, 5),
    ("WRITE_FORBIDDEN", 403, 5),
    ("SEALED_CATEGORY", 403, 5),
    ("FEATURE_DISABLED", 409, 6),
    ("NEEDS_CONFIRMATION", 409, 6),
    ("CONFIRMATION_EXPIRED", 409, 6),
    ("NOT_FOUND", 404, 4),
    ("CONFLICT", 409, 10),
    ("LEDGER_IMMUTABLE", 409, 10),
    ("NOT_UNDOABLE", 409, 10),
    ("BUDGET_EXCEEDED", 402, 8),
    ("PATH_NOT_ALLOWED", 403, 5),
    ("RATE_LIMITED", 429, 11),
    ("APP_NOT_RUNNING", 503, 3),
    ("CORTEX_LOCKED", 423, 9),
    ("CORTEX_UNAVAILABLE", 503, 3),
    ("TIMEOUT", 504, 12),
    ("UPSTREAM_ERROR", 502, 13),
    ("INTERNAL", 500, 1),
];

/// Exactly these codes are retryable (07 §0.2).
pub const RETRYABLE: &[&str] = &[
    "APPROVAL_PENDING",
    "RATE_LIMITED",
    "TIMEOUT",
    "UPSTREAM_ERROR",
    "CORTEX_UNAVAILABLE",
    "BUDGET_EXCEEDED",
];

impl ToolError {
    /// New error.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            details: json!({}),
        }
    }
    /// With a hint.
    #[must_use]
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(Box::new(h.into()));
        self
    }
    /// With details.
    #[must_use]
    pub fn details(mut self, d: Value) -> Self {
        self.details = d;
        self
    }
    /// `INVALID_ARGUMENT` at a JSON pointer.
    pub fn invalid(path: &str, message: impl Into<String>) -> Self {
        Self::new("INVALID_ARGUMENT", message).details(json!({ "path": path }))
    }
    /// `NOT_FOUND` for an object reference.
    #[must_use]
    pub fn not_found(what: &str) -> Self {
        Self::new("NOT_FOUND", format!("{what} does not exist")).details(json!({ "ref": what }))
    }
    /// Unexpected failure; the message names no content.
    pub fn internal(e: &dyn std::fmt::Display) -> Self {
        tracing::warn!(event = "tools.internal", error = %e);
        Self::new("INTERNAL", "unexpected error").details(json!({"log_ref": "cortexd.log"}))
    }
    /// Is it retryable?
    #[must_use]
    pub fn retryable(&self) -> bool {
        RETRYABLE.contains(&self.code)
    }
    /// HTTP status of the code.
    #[must_use]
    pub fn http(&self) -> u16 {
        CODES.iter().find(|c| c.0 == self.code).map_or(500, |c| c.1)
    }
    /// CLI exit code of the code.
    #[must_use]
    pub fn exit(&self) -> u8 {
        CODES.iter().find(|c| c.0 == self.code).map_or(1, |c| c.2)
    }
    /// `{"error": {...}}` (07 §0.2).
    #[must_use]
    pub fn body(&self) -> Value {
        let mut e = json!({
            "code": self.code,
            "message": self.message,
            "retryable": self.retryable(),
            "details": self.details,
        });
        if let Some(h) = &self.hint {
            e["hint"] = json!(h);
        }
        json!({ "error": e })
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl From<cortex_core::Error> for ToolError {
    fn from(e: cortex_core::Error) -> Self {
        match &e {
            cortex_core::Error::NotFound(what) => {
                Self::new("NOT_FOUND", "object does not exist").details(json!({"ref": what}))
            }
            cortex_core::Error::Invalid(m) => Self::new("INVALID_ARGUMENT", m.clone()),
            cortex_core::Error::Locked => Self::new("CORTEX_LOCKED", "cortex is locked"),
            _ => match e.trigger_code().as_deref() {
                Some("CORTEX_LEDGER_IMMUTABLE" | "CORTEX_SEALED" | "CORTEX_RECORD_IMMUTABLE") => {
                    Self::new("LEDGER_IMMUTABLE", "sealed entries cannot be changed")
                        .hint("Use edit_entry to add a new dated version.")
                }
                _ => Self::internal(&e),
            },
        }
    }
}

impl From<cortex_core::ledger::LedgerError> for ToolError {
    fn from(e: cortex_core::ledger::LedgerError) -> Self {
        cortex_core::Error::from(e).into()
    }
}

impl From<rusqlite::Error> for ToolError {
    fn from(e: rusqlite::Error) -> Self {
        cortex_core::Error::from(e).into()
    }
}

/// Result alias.
pub type ToolResult<T> = Result<T, ToolError>;
