//! Approval per agent (07 §2.3): `unknown → pending → approved | denied`, `approved → revoked →
//! pending`. The first call of a client that would return record content opens a request
//! (`agent_approvals`, valid 10 min); the person answers in the app with Touch ID (the shell's
//! `LocalAuthentication`, then a socket-only route) or with "Not now" / "Never".

use crate::clients::{self, Client};
use crate::error::{ToolError, ToolResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// How long a request stays open.
pub const REQUEST_MS: i64 = 10 * 60 * 1000;
/// After "Not now" the next request waits this long (no popup storm).
pub const NOT_NOW_MS: i64 = 10 * 60 * 1000;

/// Where a client stands for one call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// May read.
    Approved,
    /// "Never": refused until the person changes it in Settings.
    Denied,
    /// "Not now" less than 10 minutes ago.
    NotNow,
    /// A request is open; `new` when this call opened it.
    Pending {
        /// `apv_…`
        request: String,
        /// Opened by this call.
        new: bool,
    },
}

/// Where `client` stands; opens a request when none is open.
pub fn standing(conn: &Connection, client: &Client, tool: &str, now: i64) -> ToolResult<Standing> {
    let fresh = clients::get(conn, &client.id)?.ok_or_else(|| ToolError::not_found(&client.id))?;
    match fresh.approval.as_str() {
        "approved" => return Ok(Standing::Approved),
        "denied" => return Ok(Standing::Denied),
        _ => {}
    }
    let open: Option<String> = conn
        .query_row(
            "SELECT id FROM agent_approvals WHERE client_id = ?1 AND decision IS NULL AND expires_at > ?2
              ORDER BY requested_at DESC LIMIT 1",
            params![client.id, now],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(request) = open {
        return Ok(Standing::Pending {
            request,
            new: false,
        });
    }
    let not_now: Option<i64> = conn
        .query_row(
            "SELECT decided_at FROM agent_approvals WHERE client_id = ?1 AND decision = 'not_now'
              ORDER BY decided_at DESC LIMIT 1",
            [&client.id],
            |r| r.get(0),
        )
        .optional()?;
    if not_now.is_some_and(|t| now - t < NOT_NOW_MS) {
        return Ok(Standing::NotNow);
    }
    // requests that ran out are marked so, then a new one is opened
    conn.execute(
        "UPDATE agent_approvals SET decision = 'expired', decided_at = ?2 WHERE client_id = ?1 AND decision IS NULL",
        params![client.id, now],
    )?;
    let id = cortex_core::ids::new_id("apv");
    conn.execute(
        "INSERT INTO agent_approvals(id, client_id, tool, service_label, requested_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, client.id, tool, client.vendor, now, now + REQUEST_MS],
    )?;
    conn.execute(
        "UPDATE agent_clients SET approval = 'pending' WHERE id = ?1",
        [&client.id],
    )?;
    Ok(Standing::Pending {
        request: id,
        new: true,
    })
}

/// The requests still waiting for the person (oldest first): the shell shows them when it starts
/// or the record opens, so a request made while the app was closed or locked is not lost.
pub fn open_requests(conn: &Connection, now: i64) -> ToolResult<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT id FROM agent_approvals WHERE decision IS NULL AND expires_at > ?1 ORDER BY requested_at LIMIT 16",
    )?;
    let ids = st
        .query_map([now], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(ids)
}

/// What the approval panel shows (07 §2.3 step 3).
pub fn panel(conn: &Connection, request: &str) -> ToolResult<Value> {
    let (client_id, tool, expires): (String, Option<String>, i64) = conn
        .query_row(
            "SELECT client_id, tool, expires_at FROM agent_approvals WHERE id = ?1",
            [request],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| ToolError::not_found(request))?;
    let c = clients::get(conn, &client_id)?.ok_or_else(|| ToolError::not_found(&client_id))?;
    let access = crate::access::Access::load(conn, &c)?;
    let mut readable: Vec<String> = access
        .read
        .iter()
        .filter_map(|id| access.name(Some(id)))
        .collect();
    readable.sort();
    let mut local: Vec<String> = access
        .spaces
        .values()
        .filter(|(_, ai)| ai == "local_only")
        .map(|(n, _)| n.clone())
        .collect();
    local.sort();
    let vendor = c
        .vendor
        .clone()
        .unwrap_or_else(|| "the service behind this app".into());
    let mut text = format!(
        "{} wants to read from your record. Passages it reads will be sent to {vendor}.",
        c.display_name
    );
    if !readable.is_empty() {
        text.push_str(&format!(" Spaces: {}", readable.join(", ")));
        if !local.is_empty() {
            text.push_str(&format!(" ({} stays local)", local.join(", ")));
        }
        text.push('.');
    }
    Ok(json!({
        "request": request, "client": c.slug, "display_name": c.display_name, "vendor": vendor,
        "tool": tool, "expires_at": expires, "spaces": readable, "local_only": local, "text": text,
        "reason": format!("allow {} to read from your CORTEX record", c.display_name),
    }))
}

/// The person's answer. `allow` is only taken from the shell after its owner check (Touch ID or
/// the login password); `spaces` (names or ids) narrows the readable spaces.
pub fn decide(
    conn: &Connection,
    request: &str,
    decision: &str,
    spaces: Option<&[String]>,
    via: Option<&str>,
    now: i64,
) -> ToolResult<Client> {
    if !matches!(decision, "allow" | "not_now" | "never") {
        return Err(ToolError::invalid(
            "/decision",
            "decision must be allow, not_now or never",
        ));
    }
    let row: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT client_id, decision FROM agent_approvals WHERE id = ?1",
            [request],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (client_id, done) = row.ok_or_else(|| ToolError::not_found(request))?;
    if done.is_some() {
        return Err(ToolError::new(
            "CONFLICT",
            "this request was already answered",
        ));
    }
    let names = spaces.map(|s| serde_json::to_string(s).unwrap_or_else(|_| "[]".into()));
    conn.execute(
        "UPDATE agent_approvals SET decision = ?2, decided_at = ?3, approved_via = ?4, spaces = COALESCE(?5, spaces) WHERE id = ?1",
        params![request, decision, now, via, names],
    )?;
    let state = match decision {
        "allow" => "approved",
        "never" => "denied",
        _ => "pending",
    };
    conn.execute(
        "UPDATE agent_clients SET approval = ?2, approved_at = CASE WHEN ?2 = 'approved' THEN ?3 ELSE approved_at END WHERE id = ?1",
        params![client_id, state, now],
    )?;
    if let (Some(list), "allow") = (spaces, decision) {
        let c = clients::get(conn, &client_id)?.ok_or_else(|| ToolError::not_found(&client_id))?;
        let access = crate::access::Access::load(conn, &c)?;
        let chosen: Vec<String> = list.iter().filter_map(|n| access.resolve(n).ok()).collect();
        for id in access.spaces.keys() {
            let a = if chosen.contains(id) { "read" } else { "none" };
            conn.execute(
                "INSERT INTO agent_space_permissions(client_id, space_key, access) VALUES (?1, ?2, ?3)
                 ON CONFLICT(client_id, space_key) DO UPDATE SET access = excluded.access WHERE access <> 'write'",
                params![client_id, id, a],
            )?;
        }
    }
    clients::get(conn, &client_id)?.ok_or_else(|| ToolError::not_found(&client_id))
}

/// Revoke an approval (Settings → Revoke): the next read asks again, with Touch ID.
pub fn revoke(conn: &Connection, client_id: &str) -> ToolResult<()> {
    conn.execute(
        "UPDATE agent_clients SET approval = 'revoked' WHERE id = ?1 AND approval IN ('approved','pending')",
        [client_id],
    )?;
    Ok(())
}

/// Set a space right of a client (Settings → AI agents → Spaces; `''` = Unsorted).
pub fn set_space(
    conn: &Connection,
    client_id: &str,
    space_key: &str,
    access: &str,
) -> ToolResult<()> {
    if !matches!(access, "read" | "write" | "none") {
        return Err(ToolError::invalid(
            "/access",
            "access must be read, write or none",
        ));
    }
    conn.execute(
        "INSERT INTO agent_space_permissions(client_id, space_key, access) VALUES (?1, ?2, ?3)
         ON CONFLICT(client_id, space_key) DO UPDATE SET access = excluded.access",
        params![client_id, space_key, access],
    )?;
    Ok(())
}
