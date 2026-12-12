//! The one error format of every door (07 §0.2): code, HTTP status, CLI exit code.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// A door error.
#[derive(Debug, Clone)]
pub struct ApiError {
    /// Code of 07 §0.2.
    pub code: &'static str,
    /// English message, never content of the record.
    pub message: String,
    /// Optional hint.
    pub hint: Option<String>,
    /// Optional machine-readable details (`{until}` of a cool-down).
    pub details: Option<Box<serde_json::Value>>,
}

impl ApiError {
    /// New error.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            details: None,
        }
    }
    /// With a hint.
    #[must_use]
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
    /// With details.
    #[must_use]
    pub fn details(mut self, d: serde_json::Value) -> Self {
        self.details = Some(Box::new(d));
        self
    }
    /// HTTP status.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        Self::status_of(self.code)
    }
    /// HTTP status of a code.
    #[must_use]
    pub fn status_of(code: &str) -> StatusCode {
        match code {
            "INVALID_ARGUMENT" => StatusCode::BAD_REQUEST,
            "UNAUTHENTICATED" | "BAD_CREDENTIALS" => StatusCode::UNAUTHORIZED,
            "COOLDOWN" | "RATE_LIMITED" => StatusCode::TOO_MANY_REQUESTS,
            "FEATURE_DISABLED"
            | "NEEDS_CONFIRMATION"
            | "CONFIRMATION_EXPIRED"
            | "CONFLICT"
            | "LEDGER_IMMUTABLE"
            | "NOT_UNDOABLE" => StatusCode::CONFLICT,
            "NOT_FOUND" => StatusCode::NOT_FOUND,
            "CORTEX_LOCKED" => StatusCode::LOCKED,
            "CORTEX_UNAVAILABLE" | "APP_NOT_RUNNING" => StatusCode::SERVICE_UNAVAILABLE,
            "UPSTREAM_ERROR" => StatusCode::BAD_GATEWAY,
            "TIMEOUT" => StatusCode::GATEWAY_TIMEOUT,
            "BUDGET_EXCEEDED" => StatusCode::PAYMENT_REQUIRED,
            "SPACE_FORBIDDEN"
            | "WRITE_FORBIDDEN"
            | "PATH_NOT_ALLOWED"
            | "AGENT_NOT_APPROVED"
            | "APPROVAL_PENDING"
            | "SEALED_CATEGORY"
            | "TERMINAL_NOT_CONFIRMED" => StatusCode::FORBIDDEN,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
    /// CLI exit code (07 §4.2).
    #[must_use]
    pub fn exit_code(code: &str) -> u8 {
        match code {
            "INVALID_ARGUMENT" => 2,
            "CORTEX_UNAVAILABLE" | "APP_NOT_RUNNING" => 3,
            "NOT_FOUND" => 4,
            "UNAUTHENTICATED"
            | "BAD_CREDENTIALS"
            | "AGENT_NOT_APPROVED"
            | "APPROVAL_PENDING"
            | "SPACE_FORBIDDEN"
            | "WRITE_FORBIDDEN"
            | "SEALED_CATEGORY"
            | "PATH_NOT_ALLOWED"
            | "TERMINAL_NOT_CONFIRMED" => 5,
            "FEATURE_DISABLED" | "NEEDS_CONFIRMATION" | "CONFIRMATION_EXPIRED" => 6,
            "VERIFY_RED" => 7,
            "BUDGET_EXCEEDED" => 8,
            "CORTEX_LOCKED" => 9,
            "CONFLICT" | "LEDGER_IMMUTABLE" | "NOT_UNDOABLE" => 10,
            "TIMEOUT" => 12,
            "COOLDOWN" | "RATE_LIMITED" => 11,
            "UPSTREAM_ERROR" => 13,
            _ => 1,
        }
    }
    /// The JSON body.
    #[must_use]
    pub fn body(&self) -> serde_json::Value {
        let retryable = matches!(
            self.code,
            "RATE_LIMITED"
                | "TIMEOUT"
                | "UPSTREAM_ERROR"
                | "CORTEX_UNAVAILABLE"
                | "APPROVAL_PENDING"
                | "BUDGET_EXCEEDED"
        );
        let mut e = json!({"code": self.code, "message": self.message, "retryable": retryable});
        if let Some(h) = &self.hint {
            e["hint"] = json!(h);
        }
        // details stand in the error object itself (`{"error": {"code": "COOLDOWN", …, "until"}}`)
        if let Some(serde_json::Value::Object(d)) = self.details.as_deref() {
            for (k, v) in d {
                e[k.as_str()] = v.clone();
            }
        }
        json!({ "error": e })
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status(), axum::Json(self.body())).into_response()
    }
}

impl From<cortex_core::Error> for ApiError {
    fn from(e: cortex_core::Error) -> Self {
        use cortex_core::Error as E;
        match &e {
            E::NotFound(x) => Self::new("NOT_FOUND", format!("{x} does not exist")),
            E::Invalid(m) if m.starts_with("proof_not_ready") => Self::new("CONFLICT", m.clone()),
            E::Invalid(m) => Self::new("INVALID_ARGUMENT", m.clone()),
            E::Ledger(l) => Self::new("LEDGER_IMMUTABLE", l.to_string()),
            E::DbKey => Self::new("CORTEX_LOCKED", "the key does not open this record"),
            E::Locked => Self::new("CORTEX_LOCKED", "cortex is locked"),
            // a move that lets more agents read (D-072): the page asks the shell for Touch ID
            E::NeedsConfirmation(m) => Self::new(
                "NEEDS_CONFIRMATION",
                format!("This needs your Touch ID in the CORTEX app ({m})."),
            )
            .hint("Do it in the CORTEX app; it asks for Touch ID.")
            .details(serde_json::json!({"touch_id": true})),
            _ => {
                tracing::error!(event = "api.internal", error_kind = %error_kind(&e));
                Self::new("INTERNAL", "unexpected error, see the log")
            }
        }
    }
}

fn error_kind(e: &cortex_core::Error) -> &'static str {
    use cortex_core::Error as E;
    match e {
        E::Db(_) => "db",
        E::Io(_) => "io",
        E::Json(_) => "json",
        E::Keychain(_) => "keychain",
        _ => "other",
    }
}

/// Result alias for handlers.
pub type ApiResult<T> = Result<T, ApiError>;
