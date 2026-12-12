//! What the Pipeline and Constellation views show (13 §2.1, §2.2), and a scripted member for the
//! demo (`cortex demo pipeline`) and the tests.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::if_not_else,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::map_unwrap_or,
    reason = "SQL rows read into tuples, answers built up from parts, paths compared as the transcript writes them"
)]

use super::{Member, Reply, Task};
use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// The eight stages, in order (the Pipeline's columns).
pub const STAGES: [&str; 8] = [
    "arrive",
    "recall",
    "decompose",
    "solve",
    "verify",
    "compose",
    "answer",
    "learn",
];

fn origin_label(conn: &Connection, origin: &str) -> Result<String> {
    Ok(match origin {
        "ui" => "THE WINDOW".into(),
        "cli" => "CLI".into(),
        o => {
            let slug = o.strip_prefix("mcp:").unwrap_or(o);
            conn.query_row(
                "SELECT display_name FROM agent_clients WHERE slug = ?1",
                [slug],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_else(|| slug.replace('-', " "))
            .to_uppercase()
        }
    })
}

/// One run for the Pipeline (and `cortex council --json`): the header line, every stage as a
/// column with its cells (grey "not yet reached" for stages without rows), the answer.
pub fn run_view(conn: &Connection, id: &str) -> Result<Value> {
    type RunRow = (
        String,
        String,
        String,
        String,
        String,
        i64,
        i64,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<Vec<u8>>,
    );
    let row: Option<RunRow> = conn
        .query_row(
            "SELECT question, origin, task_kind, models_json, status, cost_minor, started_at, finished_at, answer_md, agreement, recall_hash
               FROM council_runs WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;
    let Some((
        question,
        origin,
        kind,
        models,
        status,
        cost,
        started,
        finished,
        answer,
        agreement,
        hash,
    )) = row
    else {
        return Err(Error::NotFound(format!("council run {id}")));
    };
    let models: Vec<String> = serde_json::from_str(&models).unwrap_or_default();
    let mut st = conn.prepare(
        "SELECT stage, model, subquestion_idx, content, verdict, reason, tokens_in, tokens_out, cost_minor, created_at
           FROM council_steps WHERE run_id = ?1 ORDER BY created_at, rowid",
    )?;
    let steps: Vec<Value> = st
        .query_map([id], |r| {
            Ok(json!({
                "stage": r.get::<_, String>(0)?, "model": r.get::<_, Option<String>>(1)?,
                "sub": r.get::<_, Option<i64>>(2)?, "content": r.get::<_, Option<String>>(3)?,
                "verdict": r.get::<_, Option<String>>(4)?, "reason": r.get::<_, Option<String>>(5)?,
                "tokens_in": r.get::<_, Option<i64>>(6)?, "tokens_out": r.get::<_, Option<i64>>(7)?,
                "cost_minor": r.get::<_, Option<i64>>(8)?, "at": r.get::<_, i64>(9)?,
            }))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let streams = steps.iter().filter(|s| s["stage"] == "solve").count();
    let kept = steps
        .iter()
        .filter(|s| s["stage"] == "verify" && s["verdict"] == "kept")
        .count();
    let declined = steps
        .iter()
        .filter(|s| s["stage"] == "verify" && s["verdict"] == "declined")
        .count();
    let took = duration_label((finished.unwrap_or(started) - started).max(0));
    let call = id
        .get(id.len().saturating_sub(4)..)
        .unwrap_or("")
        .to_uppercase();
    #[allow(clippy::cast_precision_loss, reason = "cents")]
    let usd = cost as f64 / 100.0;
    let header = format!(
        "COUNCIL · CALL {call} · FROM {} · {streams} STREAMS · {} MODELS · {kept} KEPT · {declined} DECLINED · {took} · ${usd:.2}",
        origin_label(conn, &origin)?,
        models.len()
    );
    let mut steps = steps;
    for c in &mut steps {
        let text = cell_text(conn, c)?;
        c["text"] = json!(text);
    }
    let columns: Vec<Value> = STAGES
        .iter()
        .map(|stage| {
            let cells: Vec<Value> = steps
                .iter()
                .filter(|s| s["stage"] == *stage)
                .cloned()
                .collect();
            json!({"stage": stage.to_uppercase(), "reached": !cells.is_empty(), "cells": cells})
        })
        .collect();
    Ok(json!({
        "id": id, "header": header, "question": question, "origin": origin, "task_kind": kind,
        "models": models, "status": status, "agreement": agreement, "cost_usd": usd,
        "started_at": started, "finished_at": finished, "answer_md": answer,
        "recall_hash": hash.map(hex::encode), "columns": columns,
    }))
}

/// A run's real duration as the header says it: `380 MS`, `2.4 S`, `41 S`, `3 MIN 05 S`.
#[must_use]
pub fn duration_label(ms: i64) -> String {
    if ms < 1000 {
        format!("{ms} MS")
    } else if ms < 10_000 {
        #[allow(clippy::cast_precision_loss, reason = "under ten seconds")]
        let s = ms as f64 / 1000.0;
        format!("{s:.1} S")
    } else if ms < 60_000 {
        format!("{} S", ms / 1000)
    } else {
        format!("{} MIN {:02} S", ms / 60_000, (ms / 1000) % 60)
    }
}

/// The title of a memory item for the RECALL column: what a person reads, not its id.
fn item_title(conn: &Connection, id: &str) -> Result<Option<(String, String)>> {
    let one = |sql: &str| -> Result<Option<String>> {
        Ok(conn
            .query_row(sql, [id], |r| r.get::<_, String>(0))
            .optional()?)
    };
    let (kind, title) = match id.split('_').next().unwrap_or("") {
        "les" => ("LESSON", one("SELECT title FROM lessons WHERE id = ?1")?),
        "dec" => (
            "DECISION",
            one("SELECT title || ': ' || decision FROM decisions WHERE id = ?1")?,
        ),
        "dead" => (
            "DEAD END",
            one("SELECT statement FROM dead_ends WHERE id = ?1")?,
        ),
        "pref" => (
            "PREFERENCE",
            one("SELECT statement FROM preferences WHERE id = ?1")?,
        ),
        "note" => ("NOTE", one("SELECT title FROM notes WHERE id = ?1")?),
        "fact" => ("FACT", one("SELECT object_text FROM facts WHERE id = ?1")?),
        "rec" => ("ENTRY", one("SELECT text FROM records WHERE id = ?1")?),
        _ => return Ok(None),
    };
    Ok(title.map(|t| {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = t.chars().take(90).collect();
        let short = if short.len() < t.len() {
            format!("{}…", short.trim_end())
        } else {
            short
        };
        (kind.to_string(), short)
    }))
}

/// Markdown as plain lines: no asterisks, no underscores, the origin tags shortened to the model.
#[must_use]
pub fn plain_md(md: &str) -> String {
    let mut out = String::new();
    for line in md.lines() {
        let mut l = line.trim().to_string();
        if let Some(r) = l.strip_prefix("> ") {
            l = format!("Note: {r}");
        }
        if let Some(r) = l.strip_prefix("- ") {
            l = format!("· {r}");
        }
        l = l.replace("**", "");
        if l.starts_with('_') && l.ends_with('_') && l.len() > 1 {
            l = l[1..l.len() - 1].to_string();
        }
        // "[claude · rec_…, rec_…]" → "[claude · 2 sources]"
        let mut t = String::new();
        let mut rest = l.as_str();
        while let Some(i) = rest.find('[') {
            t.push_str(&rest[..i]);
            let Some(j) = rest[i..].find(']') else {
                t.push_str(&rest[i..]);
                rest = "";
                break;
            };
            let tag = &rest[i + 1..i + j];
            let (who, src) = tag.split_once(" · ").unwrap_or((tag, ""));
            let n = src.split(',').filter(|x| !x.trim().is_empty()).count();
            t.push('[');
            t.push_str(who);
            if n > 0 {
                t.push_str(&format!(" · {n} source{}", if n == 1 { "" } else { "s" }));
            }
            t.push(']');
            rest = &rest[i + j + 1..];
        }
        t.push_str(rest);
        out.push_str(t.trim_end());
        out.push('\n');
    }
    out.trim().to_string()
}

/// What a Pipeline cell says, in words (the column shows this; `content` keeps the raw value).
fn cell_text(conn: &Connection, c: &Value) -> Result<String> {
    let content = c["content"].as_str().unwrap_or("");
    let model = c["model"].as_str().map(str::to_uppercase);
    Ok(match c["stage"].as_str().unwrap_or("") {
        "recall" => {
            let v: Value = serde_json::from_str(content).unwrap_or(Value::Null);
            let items: Vec<&str> = v["items"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let mut lines = vec![format!(
                "{} entr{} from the record, the same block for every model",
                items.len(),
                if items.len() == 1 { "y" } else { "ies" }
            )];
            for it in items.iter().take(6) {
                let id = it.rsplit(' ').next().unwrap_or(it);
                match item_title(conn, id)? {
                    Some((k, t)) => lines.push(format!("{k} · {t}")),
                    None => lines.push(format!("{} · {id}", it.split(' ').next().unwrap_or(""))),
                }
            }
            if items.len() > 6 {
                lines.push(format!("and {} more", items.len() - 6));
            }
            for n in v["notes"].as_array().into_iter().flatten() {
                if let Some(n) = n.as_str() {
                    lines.push(format!("Note: {n}"));
                }
            }
            lines.join("\n")
        }
        "verify" => {
            let (author, said) = content.split_once(": ").unwrap_or(("", content));
            let reason = c["reason"].as_str();
            if c["verdict"].is_string() {
                format!("Final check · {} {said}", author.to_uppercase())
            } else {
                let who = model.unwrap_or_default();
                match (said, reason) {
                    ("rejected", Some(r)) => {
                        format!("{who} checks {}: rejected, {r}", author.to_uppercase())
                    }
                    _ => format!("{who} checks {}: {said}", author.to_uppercase()),
                }
            }
        }
        "compose" => plain_md(content),
        "arrive" => format!(
            "{content}\nfrom {}",
            c["reason"].as_str().map_or_else(
                || "the window".to_string(),
                |o| origin_label(conn, o)
                    .map(|x| x.to_lowercase())
                    .unwrap_or_default()
            )
        ),
        _ => content.to_string(),
    })
}

/// The latest runs, newest first.
pub fn runs(conn: &Connection, limit: i64) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT id, question, status, agreement, cost_minor, started_at FROM council_runs ORDER BY started_at DESC LIMIT ?1",
    )?;
    let v = st
        .query_map([limit], |r| {
            Ok(
                json!({"id": r.get::<_, String>(0)?, "question": r.get::<_, String>(1)?,
                "status": r.get::<_, String>(2)?, "agreement": r.get::<_, Option<String>>(3)?,
                "cost_minor": r.get::<_, i64>(4)?, "started_at": r.get::<_, i64>(5)?}),
            )
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(v)
}

/// Start of the local day of `now` in `tz`.
fn day_start(now: i64, tz: &jiff::tz::TimeZone) -> i64 {
    crate::llm::budget::period(now, tz).map_or(now - now.rem_euclid(86_400_000), |p| p.day_start_ms)
}

/// The Constellation (13 §2.1): every connected client (active = seen in the last 10 minutes),
/// the calls after `since` (each one a light point, latency at least 600 ms visible), the open
/// calls (`SERVING · N CALLS OPEN`, the `tool_calls` rows still `running`), the certified answers
/// of today (answers with evidence: recalls delivered) and cost to close / cost to check per day
/// of the last 30 days (Council solve + compose vs. verify).
pub fn constellation(
    conn: &Connection,
    now: i64,
    since: i64,
    tz: &jiff::tz::TimeZone,
) -> Result<Value> {
    let today = day_start(now, tz);
    let mut st = conn.prepare(
        "SELECT a.id, a.slug, a.display_name, a.kind, a.locality, a.last_seen,
                (SELECT count(*) FROM tool_calls t WHERE t.client_id = a.id),
                (SELECT count(*) FROM tool_calls t WHERE t.client_id = a.id AND t.created_at >= ?1),
                (SELECT count(*) FROM tool_calls t WHERE t.client_id = a.id AND t.status = 'running')
           FROM agent_clients a WHERE a.approval <> 'revoked' ORDER BY a.display_name",
    )?;
    let clients: Vec<Value> = st
        .query_map([today], |r| {
            let last: Option<i64> = r.get(5)?;
            let kind: String = r.get(3)?;
            let name: String = r.get(2)?;
            let open: i64 = r.get(8)?;
            Ok(json!({
                "id": r.get::<_, String>(0)?, "slug": r.get::<_, String>(1)?,
                "label": format!("{} · {}", name.to_uppercase(), kind.to_uppercase()),
                "locality": r.get::<_, String>(4)?, "last_seen": last,
                "active": open > 0 || last.is_some_and(|l| now - l <= 600_000), "calls": r.get::<_, i64>(6)?,
                "today": r.get::<_, i64>(7)?, "open": open,
            }))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut st = conn.prepare(
        "SELECT t.id, t.client_id, t.tool, t.status, t.latency_ms, t.created_at FROM tool_calls t
          WHERE t.created_at > ?1 OR t.status = 'running' ORDER BY t.created_at LIMIT 500",
    )?;
    let calls: Vec<Value> = st
        .query_map([since], |r| {
            let lat: Option<i64> = r.get(4)?;
            Ok(json!({"id": r.get::<_, i64>(0)?, "client": r.get::<_, Option<String>>(1)?,
                "tool": r.get::<_, String>(2)?, "status": r.get::<_, String>(3)?,
                "latency_ms": lat, "visible_ms": lat.unwrap_or(0).max(600), "at": r.get::<_, i64>(5)?}))
        })?
        .collect::<std::result::Result<_, _>>()?;
    // SERVING · N CALLS OPEN: exactly the calls in `tool_calls` that have no answer yet (13 test 13)
    let open: Vec<Value> = calls
        .iter()
        .filter(|c| c["status"] == "running")
        .cloned()
        .collect();
    let open_n = i64::try_from(open.len()).unwrap_or(0);
    let certified: i64 = conn.query_row(
        "SELECT count(*) FROM tool_calls WHERE status = 'ok' AND recall_id IS NOT NULL AND created_at >= ?1 AND created_at <= ?2",
        params![today, now],
        |r| r.get(0),
    )?;
    let mut st = conn.prepare(
        "SELECT (s.created_at - ?1) / 86400000 AS d,
                sum(CASE WHEN s.stage IN ('solve','compose','decompose') THEN coalesce(s.cost_minor,0) ELSE 0 END),
                sum(CASE WHEN s.stage = 'verify' THEN coalesce(s.cost_minor,0) ELSE 0 END)
           FROM council_steps s WHERE s.created_at >= ?1 AND s.created_at <= ?2 GROUP BY d ORDER BY d",
    )?;
    let from = today - 29 * 86_400_000;
    let costs: Vec<Value> = st
        .query_map(params![from, now], |r| {
            Ok(json!({"day": r.get::<_, i64>(0)?, "close_minor": r.get::<_, i64>(1)?, "check_minor": r.get::<_, i64>(2)?}))
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(json!({
        "core": {"serving": open_n, "line": format!("SERVING · {open_n} CALL{} OPEN", if open_n == 1 { "" } else { "S" }),
                 "certified": certified, "certified_line": format!("CERTIFIED · {certified}")},
        "clients": clients, "calls": calls, "open": open, "costs": costs,
        "cursor": calls.last().map_or(since, |c| c["at"].as_i64().unwrap_or(since)),
    }))
}

/// A member that answers from a script: for the demo and the tests (13 Tests use three of them).
pub struct Scripted {
    /// Name.
    pub name: String,
    /// On this Mac.
    pub local: bool,
    /// USD per 1,000 tokens (in and out).
    pub per_k: f64,
    /// `(contains, reply)` for SOLVE, first match wins; else `solve`.
    pub answers: Vec<(String, String)>,
    /// Default SOLVE answer.
    pub solve: String,
    /// Lines for DECOMPOSE.
    pub parts: Vec<String>,
    /// Authors this member rejects at VERIFY, with the reason.
    pub rejects: Vec<(String, String)>,
    /// Every block it was given (to compare the bytes).
    pub seen: std::sync::Mutex<Vec<String>>,
    /// Number of SOLVE calls before an abort flag is set (for the abort test).
    pub abort_after: Option<(usize, &'static std::sync::atomic::AtomicBool)>,
    /// A fixed pause per answer (ms), so a demo run takes the time a real one would; 0 in tests.
    pub pause_ms: u64,
    calls: std::sync::atomic::AtomicUsize,
}

impl std::fmt::Debug for Scripted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scripted")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Scripted {
    /// A member that answers `solve` to everything and accepts every other answer.
    #[must_use]
    pub fn new(name: &str, local: bool, solve: &str) -> Self {
        Self {
            name: name.into(),
            local,
            per_k: 0.002,
            answers: Vec::new(),
            solve: solve.into(),
            parts: Vec::new(),
            rejects: Vec::new(),
            seen: std::sync::Mutex::new(Vec::new()),
            abort_after: None,
            pause_ms: 0,
            calls: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn tokens(s: &str) -> u64 {
        u64::try_from(s.split_whitespace().count()).unwrap_or(0)
    }
}

impl Member for Scripted {
    fn name(&self) -> &str {
        &self.name
    }
    fn is_local(&self) -> bool {
        self.local
    }
    fn price(&self, tokens_in: u64, tokens_out: u64) -> f64 {
        #[allow(clippy::cast_precision_loss, reason = "token counts")]
        let t = (tokens_in + tokens_out) as f64;
        t / 1000.0 * self.per_k
    }
    fn ask(&self, task: Task<'_>) -> std::result::Result<Reply, String> {
        if let Ok(mut s) = self.seen.lock() {
            s.push(task.block().to_string());
        }
        if self.pause_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(self.pause_ms));
        }
        let text = match task {
            Task::Decompose { .. } => self.parts.join("\n"),
            Task::Solve { sub, .. } => {
                let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                if let Some((after, flag)) = self.abort_after {
                    if n >= after {
                        flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                self.answers
                    .iter()
                    .find(|(k, _)| sub.contains(k.as_str()))
                    .map_or_else(|| self.solve.clone(), |(_, a)| a.clone())
            }
            Task::Verify { author, .. } => self
                .rejects
                .iter()
                .find(|(a, _)| a == author)
                .map_or_else(|| "OK".to_string(), |(_, why)| format!("REJECT: {why}")),
        };
        let tin = Self::tokens(task.block()) + 20;
        let tout = Self::tokens(&text);
        Ok(Reply {
            cost_usd: self.price(tin, tout),
            text,
            tokens_in: tin,
            tokens_out: tout,
        })
    }
}
