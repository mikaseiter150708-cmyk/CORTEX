//! Confirmations, "waits for yes" (07 §2.5): a costly or large run is first only estimated; the
//! answer carries a `confirm_token` that becomes active after the person said yes in the app (or in
//! the agent through MCP elicitation). Tokens live 15 minutes and fit exactly one input.

use crate::error::{ToolError, ToolResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// Lifetime of a token.
pub const TTL_MS: i64 = 15 * 60 * 1000;

fn canonical(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for k in keys {
                if k == "confirm_token" || k == "wait_for_confirmation" {
                    continue;
                }
                out.insert(k.clone(), canonical(&m[k]));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// Hash over the canonical input without `confirm_token`.
#[must_use]
pub fn input_hash(tool: &str, args: &Value) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(tool.as_bytes());
    h.update([0]);
    h.update(canonical(args).to_string().as_bytes());
    h.finalize().to_vec()
}

/// `confirm.policy`: `human` (default; always when the run costs money) or `agent`.
pub fn policy(conn: &Connection, costs: bool) -> ToolResult<&'static str> {
    if costs {
        return Ok("human");
    }
    let p = cortex_core::db::get_setting(conn, "confirm.policy")?;
    Ok(if p.as_ref().and_then(Value::as_str) == Some("agent") {
        "agent"
    } else {
        "human"
    })
}

/// Open a confirmation and give the "needs confirmation" answer (no error, `isError: false`).
#[allow(clippy::too_many_arguments, reason = "one row with its estimate")]
pub fn ask(
    conn: &Connection,
    client_id: Option<&str>,
    tool: &str,
    args: &Value,
    estimate: &Value,
    costs: bool,
    message: &str,
    now: i64,
) -> ToolResult<Value> {
    let policy = policy(conn, costs)?;
    conn.execute(
        "INSERT INTO confirmations(client_id, tool, input_hash, estimate, policy, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![client_id, tool, input_hash(tool, args), estimate.to_string(), policy, now, now + TTL_MS],
    )?;
    let id = conn.last_insert_rowid();
    Ok(json!({
        "status": "needs_confirmation",
        "confirm": format!("cfm_{id}"),
        "estimate": estimate,
        "confirm_by": policy,
        "expires_at": crate::ctx::time(now + TTL_MS),
        "message": message,
    }))
}

fn parse(token: &str) -> Option<i64> {
    token.strip_prefix("cfm_").and_then(|n| n.parse().ok())
}

/// Check a token for this exact input. `Ok(())` once: the token is used up.
pub fn redeem(
    conn: &Connection,
    token: &str,
    tool: &str,
    args: &Value,
    now: i64,
) -> ToolResult<()> {
    let expired = || {
        ToolError::new(
            "CONFIRMATION_EXPIRED",
            "the confirm_token has expired or belongs to another input",
        )
        .hint("Call the tool again without confirm_token to get a new estimate.")
    };
    let id = parse(token).ok_or_else(expired)?;
    let row: Option<(String, Vec<u8>, String, String, i64)> = conn
        .query_row(
            "SELECT tool, input_hash, policy, status, expires_at FROM confirmations WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let (t, hash, policy, status, expires) = row.ok_or_else(expired)?;
    if t != tool || hash != input_hash(tool, args) || expires <= now {
        if expires <= now && status == "pending" {
            conn.execute(
                "UPDATE confirmations SET status = 'expired' WHERE id = ?1",
                [id],
            )?;
        }
        return Err(expired());
    }
    match (status.as_str(), policy.as_str()) {
        ("approved", _) | ("pending", "agent") => {
            conn.execute(
                "UPDATE confirmations SET status = 'used', decided_at = COALESCE(decided_at, ?2) WHERE id = ?1",
                params![id, now],
            )?;
            Ok(())
        }
        ("pending", _) => Err(ToolError::new(
            "NEEDS_CONFIRMATION",
            "the user has not approved this run yet",
        )
        .hint("Ask the user to click Run in CORTEX, then call again with the same confirm_token.")
        .details(json!({"confirm": token}))),
        ("rejected", _) => Err(ToolError::new(
            "CONFIRMATION_EXPIRED",
            "the user cancelled this run",
        )),
        _ => Err(expired()),
    }
}

/// Status of a token (`pending`, `approved`, …), for waiting.
pub fn status(conn: &Connection, token: &str) -> ToolResult<Option<String>> {
    let Some(id) = parse(token) else {
        return Ok(None);
    };
    Ok(conn
        .query_row(
            "SELECT status FROM confirmations WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

/// The person's answer in the app (Run / Cancel) or through elicitation.
pub fn decide(conn: &Connection, token: &str, yes: bool, now: i64) -> ToolResult<()> {
    let id = parse(token).ok_or_else(|| ToolError::not_found(token))?;
    let n = conn.execute(
        "UPDATE confirmations SET status = ?2, decided_at = ?3 WHERE id = ?1 AND status = 'pending' AND expires_at > ?3",
        params![id, if yes { "approved" } else { "rejected" }, now],
    )?;
    if n == 0 {
        return Err(ToolError::new("CONFLICT", "this confirmation is not open"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_ignores_token_and_key_order() {
        let a = input_hash(
            "run_schema",
            &json!({"a": 1, "b": [1, {"y": 2, "x": 1}], "confirm_token": "cfm_1"}),
        );
        let b = input_hash("run_schema", &json!({"b": [1, {"x": 1, "y": 2}], "a": 1}));
        assert_eq!(a, b);
        assert_ne!(a, input_hash("run_schema", &json!({"a": 2})));
    }
}
