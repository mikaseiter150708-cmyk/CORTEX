//! Morning brief (05 §15.4, sleep task S13) and the Today screen (08 §5.2). The brief is a JSON
//! payload in `briefs(day, payload)`; the screen renders it. Wording is template + numbers (No AI).
//!
//! Choices where the spec is open (D-063 in `docs/DECISIONS.md`):
//! - "new since yesterday" counts what was recorded in the 24 h before the brief was written and
//!   was also written in them (or the day before); older history an import brought in is counted
//!   apart (`imported`), D-087;
//! - `forgotten_ideas` follows 05 (open directions, importance taken as strength ≥ 0.6 when no
//!   importance column exists, last mention > 60 days, at most 3, not the same one twice within
//!   30 days); 08 says "> 90 days", the stricter 05 wording wins for the brief data;
//! - `mistakes_avoided_estimate` is the conservative count of 05: sessions of yesterday in which a
//!   delivered lesson with violations in its past was not violated again.

use super::bridges::Shown;
use super::tz_of;
use crate::error::Result;
use crate::ledger::ledger_day;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const DAY_MS: i64 = 86_400_000;

fn excerpt(text: &str, max: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return one;
    }
    let cut: String = one.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Reads of the record by AI agents (MCP, hooks, the proxy, scripts) between `since` and `now`;
/// the person's own searches in the window (`ui`) are not an AI reading.
pub fn agent_reads(conn: &Connection, since: i64, now: i64) -> Result<i64> {
    n(
        conn,
        "SELECT count(*) FROM recall_log WHERE created_at > ?1 AND created_at <= ?2 AND channel <> 'ui'",
        params![since, now],
    )
}

fn n(conn: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<i64> {
    Ok(conn.query_row(sql, p, |r| r.get(0))?)
}

/// Directions shown as "forgotten" in the last 30 days (rotation).
fn shown_recently(conn: &Connection, day: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT payload FROM briefs WHERE day < ?1 AND day >= date(?1, '-30 days') ORDER BY day DESC",
    )?;
    let rows = st.query_map([day], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for p in rows {
        let v: Value = serde_json::from_str(&p?).unwrap_or(Value::Null);
        for f in v["forgotten_ideas"].as_array().into_iter().flatten() {
            if let Some(id) = f["direction_id"].as_str() {
                out.push(id.to_string());
            }
        }
    }
    Ok(out)
}

/// The brief of `day` (`YYYY-MM-DD`, local), written at `now`. `bridges`: what S10 showed today;
/// `archived`: rules S7 archived today.
#[allow(
    clippy::too_many_lines,
    reason = "one section after the other, as 05 §15.4 lists them"
)]
pub fn build(
    conn: &Connection,
    day: &str,
    now: i64,
    bridges: &[Shown],
    archived: &[super::strength::Weak],
) -> Result<Value> {
    let tz = tz_of(conn);
    let since = now - DAY_MS;
    // new = recorded in the 24 h AND written in them (or the day before); an import brings older
    // history in at once: it is counted apart, so 50,000 imported entries never read as one day's
    // news (critic A, finding 2; D-087)
    let fresh =
        "sealed_at > ?1 AND sealed_at <= ?2 AND is_current = 1 AND created_at > ?1 - 86400000";
    let records = n(
        conn,
        &format!("SELECT count(*) FROM records WHERE {fresh}"),
        params![since, now],
    )?;
    let sources = n(
        conn,
        &format!("SELECT count(DISTINCT source_id) FROM records WHERE {fresh}"),
        params![since, now],
    )?;
    let imported = n(
        conn,
        "SELECT count(*) FROM records WHERE sealed_at > ?1 AND sealed_at <= ?2 AND is_current = 1 \
           AND created_at <= ?1 - 86400000",
        params![since, now],
    )?;
    let imported_sources = n(
        conn,
        "SELECT count(DISTINCT source_id) FROM records WHERE sealed_at > ?1 AND sealed_at <= ?2 \
           AND is_current = 1 AND created_at <= ?1 - 86400000",
        params![since, now],
    )?;
    let facts = n(
        conn,
        "SELECT count(*) FROM facts WHERE created_at > ?1 AND created_at <= ?2",
        params![since, now],
    )?;
    let notes_updated = n(
        conn,
        "SELECT count(DISTINCT note_id) FROM note_versions WHERE created_at > ?1 AND created_at <= ?2",
        params![since, now],
    )?;
    let new_lessons: Vec<Value> = {
        let mut st = conn.prepare(
            "SELECT l.id, l.rule, l.severity, l.times_corrected, \
                    (SELECT p.record_id FROM provenance p WHERE p.object_type = 'lesson' AND p.object_id = l.id \
                      ORDER BY p.created_at LIMIT 1) \
               FROM lessons l WHERE l.created_at > ?1 AND l.created_at <= ?2 AND l.status = 'active' \
              ORDER BY CASE l.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'med' THEN 2 ELSE 3 END, l.id",
        )?;
        let rows = st.query_map(params![since, now], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "rule": r.get::<_, String>(1)?,
                "severity": r.get::<_, String>(2)?,
                "times_corrected": r.get::<_, i64>(3)?,
                "source_record": r.get::<_, Option<String>>(4)?,
            }))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let violated: Vec<Value> = {
        let mut st = conn.prepare(
            "SELECT e.lesson_id, COALESCE(e.client, ''), e.at, l.rule FROM lesson_events e \
               JOIN lessons l ON l.id = e.lesson_id \
              WHERE e.event = 'violated' AND e.at > ?1 AND e.at <= ?2 ORDER BY e.at",
        )?;
        let rows = st.query_map(params![since, now], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "client": r.get::<_, String>(1)?,
                "at": r.get::<_, i64>(2)?,
                "rule": r.get::<_, String>(3)?,
            }))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let open_conflicts = n(
        conn,
        "SELECT count(*) FROM inbox_items WHERE status = 'open' AND kind IN ('conflict','lesson_conflict')",
        [],
    )?;
    let inbox_open = n(
        conn,
        "SELECT count(*) FROM inbox_items WHERE status = 'open'",
        [],
    )?;
    // on this day: a human record of the same calendar day one or more years ago
    let mut on_this_day = Vec::new();
    for years in 1..=5 {
        let past: Option<(String, String, String)> = conn
            .query_row(
                "SELECT r.id, r.text, r.local_day FROM records r \
                   LEFT JOIN conversations c ON c.id = r.conversation_id \
                  WHERE r.local_day = date(?1, ?2) AND r.author = 'human' AND r.is_current = 1 \
                    AND r.hidden = 0 AND r.sealed_category IS NULL AND COALESCE(c.not_mine, 0) = 0 \
                    AND length(r.text) >= 20 \
                  ORDER BY COALESCE(r.importance, 0) DESC, r.num LIMIT 1",
                params![day, format!("-{years} years")],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((id, text, d)) = past {
            on_this_day.push(json!({"years_ago": years, "record_id": id, "excerpt": excerpt(&text, 240), "day": d}));
        }
    }
    // forgotten ideas: open, strong enough, quiet for more than 60 days, rotating
    let recent = shown_recently(conn, day)?;
    let forgotten: Vec<Value> = {
        let mut st = conn.prepare(
            "SELECT d.id, d.statement, COALESCE(r.local_day, date(d.created_at / 1000, 'unixepoch')), \
                    COALESCE(d.last_seen, d.created_at) \
               FROM directions d LEFT JOIN records r ON r.id = d.first_record_id \
              WHERE d.status = 'open' AND d.strength >= 0.6 AND COALESCE(d.last_seen, d.created_at) < ?1 \
              ORDER BY COALESCE(d.last_seen, d.created_at), d.id",
        )?;
        let rows = st.query_map([now - 60 * DAY_MS], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, statement, first, last) = row?;
            if recent.contains(&id) || out.len() >= 3 {
                continue;
            }
            out.push(json!({
                "direction_id": id, "statement": statement, "first_raised": first,
                "days_quiet": (now - last) / DAY_MS,
            }));
        }
        out
    };
    let unconnected: Vec<Value> = bridges
        .iter()
        .map(|b| json!({"bridge_id": b.id, "idea": b.idea, "a": b.a.1, "a_type": b.a.0, "c": b.c.1, "c_type": b.c.0}))
        .collect();
    // recall statistics of the last 24 hours: reads by the AIs, not the person's own searches in
    // the window (the same number "What can leave this Mac" names, D-100)
    let reads = agent_reads(conn, since, now)?;
    let mut by_client = BTreeMap::new();
    {
        let mut st = conn.prepare(
            "SELECT client, count(*) FROM recall_log WHERE created_at > ?1 AND created_at <= ?2 \
               AND channel <> 'ui' GROUP BY client",
        )?;
        for r in st.query_map(params![since, now], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })? {
            let (c, k) = r?;
            by_client.insert(c, k);
        }
    }
    let lessons_delivered = n(
        conn,
        "SELECT count(*) FROM recall_items i JOIN recall_log l ON l.id = i.recall_id \
          WHERE i.object_type = 'lesson' AND l.created_at > ?1 AND l.created_at <= ?2",
        params![since, now],
    )?;
    // conservative estimate (05 §15.4): sessions of the day in which a delivered lesson that was
    // violated before was not violated again
    let avoided = n(
        conn,
        "SELECT count(DISTINCT COALESCE(l.session_id, l.conv_key, l.id)) FROM recall_log l \
           JOIN recall_items i ON i.recall_id = l.id AND i.object_type = 'lesson' \
           JOIN lessons les ON les.id = i.object_id AND les.times_violated > 0 \
          WHERE l.created_at > ?1 AND l.created_at <= ?2 \
            AND NOT EXISTS (SELECT 1 FROM lesson_events e WHERE e.lesson_id = les.id \
                              AND e.event = 'violated' AND e.at > l.created_at AND e.at <= ?2)",
        params![since, now],
    )?;
    let bench: Option<Value> = conn
        .query_row(
            "SELECT id, metrics, finished_at FROM eval_runs WHERE kind = 'lesson_replay' AND status = 'done' \
              AND metrics IS NOT NULL ORDER BY finished_at DESC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .optional()?
        .map(|(id, m, at)| {
            let m: Value = serde_json::from_str(&m).unwrap_or(Value::Null);
            json!({
                "value": m["metrics"]["mistakes_avoided"],
                "headline": m["headline"],
                "n": m["n_cases"],
                "ci95": m["metrics"]["ci95"],
                "model": m["model_tested"],
                "run_id": id,
                "date": at.map(|t| ledger_day(&tz, t)),
            })
        });
    // yesterday's block
    let yesterday = ledger_day(&tz, now - DAY_MS);
    let sealed: Option<Value> = conn
        .query_row(
            "SELECT day, status, fingerprint FROM blocks WHERE day <= ?1 AND status <> 'open' ORDER BY day DESC LIMIT 1",
            [&yesterday],
            |r| {
                Ok(json!({
                    "day": r.get::<_, String>(0)?,
                    "status": r.get::<_, String>(1)?,
                    "fingerprint": r.get::<_, Option<Vec<u8>>>(2)?.map(hex::encode),
                }))
            },
        )
        .optional()?;
    let mode = crate::db::get_setting(conn, "memory.mode")?
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "no_ai".into());
    Ok(json!({
        "day": day,
        "written_at": now,
        "mode": mode,
        "new_counts": { "records": records, "sources": sources, "facts": facts, "notes_updated": notes_updated,
                        "imported": imported, "imported_sources": imported_sources },
        "new_lessons": new_lessons,
        "violated_lessons": violated,
        "open_conflicts": open_conflicts,
        "inbox_open": inbox_open,
        "on_this_day": on_this_day,
        "forgotten_ideas": forgotten,
        "unconnected_thoughts": unconnected,
        "archived_lessons": archived.iter().map(|w| json!({"id": w.id, "rule": w.rule})).collect::<Vec<_>>(),
        "recall_stats": {
            "reads_today": reads, "by_client": by_client,
            "lessons_delivered": lessons_delivered, "mistakes_avoided_estimate": avoided,
        },
        "mistakes_avoided_benchmark": bench,
        "sealed": sealed,
    }))
}

/// Store the brief of a day (one per day; a later run of the same day replaces it).
pub fn store(conn: &Connection, day: &str, payload: &Value, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO briefs(day, payload, created_at) VALUES (?1, ?2, ?3) \
         ON CONFLICT(day) DO UPDATE SET payload = excluded.payload, created_at = excluded.created_at",
        params![day, payload.to_string(), now],
    )?;
    Ok(())
}

/// The brief of a day, or the newest one (`None` = newest).
pub fn get(conn: &Connection, day: Option<&str>) -> Result<Option<Value>> {
    let row: Option<String> = match day {
        Some(d) => conn
            .query_row("SELECT payload FROM briefs WHERE day = ?1", [d], |r| {
                r.get(0)
            })
            .optional()?,
        None => conn
            .query_row(
                "SELECT payload FROM briefs ORDER BY day DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?,
    };
    Ok(row.and_then(|p| serde_json::from_str(&p).ok()))
}

/// Mark the brief of a day as seen ("Mark all seen").
pub fn mark_seen(conn: &Connection, day: &str, now: i64) -> Result<bool> {
    let n = conn.execute(
        "UPDATE briefs SET payload = json_set(payload, '$.seen_at', ?2) WHERE day = ?1",
        params![day, now],
    )?;
    Ok(n > 0)
}
