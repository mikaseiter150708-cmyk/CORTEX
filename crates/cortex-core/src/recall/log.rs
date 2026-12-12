//! Logging and feedback (05 §18.12): one `recall_log` row per answer (the exact text that went to
//! the AI, so the Recall Log can show "what the AI knew about you"), one `recall_items` row per
//! delivered object, the recall counters of `memory_strength`, and the lessons' "triggered" count
//! (§9.5, `lessons::store::mark_triggered`). Feedback sets `recall_log.helpful` and moves the
//! strength of the delivered objects as §16.2 says.

use super::{RecallAnswer, RecallRequest};
use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;

/// Longest stored query (§18.12).
pub const MAX_QUERY_LOG: usize = 2_000;
/// Longest stored packed text (03: 64 KB).
pub const MAX_PACKED_LOG: usize = 64 * 1024;
/// Doors `recall_log.channel` accepts.
pub const CHANNELS: [&str; 6] = ["mcp", "hook", "proxy", "cli", "ui", "api"];

fn cut_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Write the log of one answer, then count the lessons it handed over as triggered. One
/// transaction; `conn` is the writer.
pub fn write(conn: &Connection, req: &RecallRequest, a: &RecallAnswer, now: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let client_id: Option<String> = tx
        .query_row(
            "SELECT id FROM agent_clients WHERE slug = ?1",
            [&req.client],
            |r| r.get(0),
        )
        .optional()?;
    let query: String = req.query.chars().take(MAX_QUERY_LOG).collect();
    let query = crate::redact::redact(&query, &std::collections::HashSet::new()).text;
    let returned: Vec<serde_json::Value> = a
        .items
        .iter()
        .map(|i| json!({"t": i.object_type, "id": i.object_id, "sec": i.section, "score": i.score, "tok": i.tokens}))
        .collect();
    let channel = if CHANNELS.contains(&req.channel.as_str()) {
        req.channel.as_str()
    } else {
        "api"
    };
    tx.execute(
        "INSERT INTO recall_log(id, client, client_id, channel, tool, query, task, project_id, budget_tokens, returned, \
           packed_text, tokens, withheld_count, latency_ms, created_at, session_id, mode, degraded, cache_hit, conv_key) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        params![
            a.recall_id,
            req.client,
            client_id,
            channel,
            req.tool,
            query,
            a.task,
            a.project_id,
            req.budget_tokens,
            serde_json::Value::Array(returned).to_string(),
            cut_bytes(&a.text, MAX_PACKED_LOG),
            a.tokens,
            a.withheld_count,
            a.latency_ms,
            now,
            req.session_id,
            req.mode.as_str(),
            serde_json::to_string(&a.degraded)?,
            a.cache_hit,
            req.conv_key,
        ],
    )?;
    let month = super::pack::day(now, &jiff::tz::TimeZone::UTC)[..7].to_string();
    for i in &a.items {
        tx.execute(
            "INSERT OR IGNORE INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![a.recall_id, i.rank, i.object_type, i.object_id, i.section, i.score, i.tokens],
        )?;
        tx.execute(
            "INSERT INTO memory_strength(object_type, object_id, recalls_total, monthly, last_recalled_at, last_decay_at) \
             VALUES (?1, ?2, 1, json_object(?3, 1), ?4, ?4) \
             ON CONFLICT(object_type, object_id) DO UPDATE SET recalls_total = recalls_total + 1, \
               monthly = json_set(monthly, ?5, coalesce(json_extract(monthly, ?5), 0) + 1), \
               last_recalled_at = ?4",
            params![i.object_type, i.object_id, month, now, format!("$.\"{month}\"")],
        )?;
    }
    crate::lessons::store::mark_triggered(&tx, &a.recall_id, now)?;
    tx.commit()?;
    Ok(())
}

/// Feedback on one item (MCP `feedback.items`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, Serialize)]
pub struct ItemFeedback {
    /// The object's id.
    #[serde(alias = "ref")]
    pub id: String,
    /// Helped or not.
    pub helpful: bool,
}

/// A strength that moved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StrengthChange {
    /// The object.
    #[serde(rename = "ref")]
    pub id: String,
    /// Before.
    pub from: f64,
    /// After.
    pub to: f64,
}

/// Result of [`feedback`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeedbackResult {
    /// Always true when it returns.
    pub ok: bool,
    /// What changed.
    pub strength_changes: Vec<StrengthChange>,
    /// Lessons marked as violated.
    pub violated: Vec<String>,
}

fn strength_table(object_type: &str) -> Option<&'static str> {
    match object_type {
        "lesson" => Some("lessons"),
        "preference" => Some("preferences"),
        "fact" => Some("facts"),
        "note" => Some("notes"),
        "direction" => Some("directions"),
        _ => None,
    }
}

/// `feedback(recall_id, helpful)` (§18.12, 07 `feedback`): `recall_log.helpful`, the counters of
/// `memory_strength`, the strength of the delivered objects (§16.2: helpful `s + 0.25 · (1 − s)`,
/// not helpful `0.8 · s`) and violated lessons (`times_violated`, event, `s = 1`). A second
/// feedback on the same recall overwrites `helpful` but moves no strength again. `client`, when
/// given, must be the client of the recall (`Error::Invalid("conflict: …")`).
pub fn feedback(
    conn: &Connection,
    recall_id: &str,
    helpful: bool,
    items: &[ItemFeedback],
    violated: &[String],
    client: Option<&str>,
    now: i64,
) -> Result<FeedbackResult> {
    let tx = conn.unchecked_transaction()?;
    let row: Option<(String, Option<i64>)> = tx
        .query_row(
            "SELECT client, helpful FROM recall_log WHERE id = ?1",
            [recall_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((owner, before)) = row else {
        return Err(Error::NotFound(format!("recall {recall_id}")));
    };
    if client.is_some_and(|c| c != owner) {
        return Err(Error::Invalid(
            "conflict: the recall belongs to another client".into(),
        ));
    }
    tx.execute(
        "UPDATE recall_log SET helpful = ?2 WHERE id = ?1",
        params![recall_id, helpful],
    )?;
    let mut out = FeedbackResult {
        ok: true,
        strength_changes: Vec::new(),
        violated: Vec::new(),
    };
    if before.is_none() {
        let delivered: Vec<(String, String)> = {
            let mut st = tx.prepare("SELECT DISTINCT object_type, object_id FROM recall_items WHERE recall_id = ?1 ORDER BY 1, 2")?;
            let rows = st.query_map([recall_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for (ty, id) in delivered {
            let good = items
                .iter()
                .find(|i| i.id == id)
                .map_or(helpful, |i| i.helpful);
            tx.execute(
                &format!(
                    "UPDATE memory_strength SET {} = {} + 1 WHERE object_type = ?1 AND object_id = ?2",
                    if good { "helpful_total" } else { "unhelpful_total" },
                    if good { "helpful_total" } else { "unhelpful_total" }
                ),
                [&ty, &id],
            )?;
            let Some(table) = strength_table(&ty) else {
                continue;
            };
            let s: Option<f64> = tx
                .query_row(
                    &format!("SELECT strength FROM {table} WHERE id = ?1"),
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(s) = s else { continue };
            let to = if good { s + 0.25 * (1.0 - s) } else { 0.8 * s };
            tx.execute(
                &format!("UPDATE {table} SET strength = ?2 WHERE id = ?1"),
                params![id, to],
            )?;
            out.strength_changes
                .push(StrengthChange { id, from: s, to });
        }
    }
    for les in violated {
        let n = tx.execute(
            "UPDATE lessons SET times_violated = times_violated + 1, strength = 1.0 WHERE id = ?1",
            [les],
        )?;
        if n == 0 {
            continue;
        }
        tx.execute(
            "INSERT INTO lesson_events(lesson_id, event, recall_id, client, at) VALUES (?1, 'violated', ?2, ?3, ?4)",
            params![les, recall_id, owner, now],
        )?;
        out.violated.push(les.clone());
    }
    tx.commit()?;
    Ok(out)
}
