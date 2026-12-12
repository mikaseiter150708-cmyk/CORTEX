//! Phase 6 tools of p6-b: `council` and `best_model` (13 §1.4), `session_swarm` (14 §5).

use crate::ctx::{Args, Ctx, Out};
use crate::error::{ToolError, ToolResult};
use serde_json::{json, Value};

/// `council(question, models?, max_cost_usd?, decompose?)`: a hard question to several models with
/// one memory block, cross-checked. The service has no model provider yet (05 §2.3): the run is
/// recorded and the answer says that no members are set up — no fake answer.
pub fn council(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let question = args
        .s("question")
        .filter(|q| !q.trim().is_empty())
        .ok_or_else(|| ToolError::invalid("/question", "a question is needed"))?
        .to_string();
    let origin = format!("mcp:{}", cx.client.slug);
    // on the writer, not in one transaction: the recall keeps its log in a transaction of its own
    let v = (|| -> ToolResult<Value> {
        let w = cx.env.db().writer();
        let tx: &rusqlite::Connection = &w;
        let abort = std::sync::atomic::AtomicBool::new(false);
        let enc = cortex_core::recall::tokens::shared().get()?;
        let counter = cortex_core::recall::tokens::Counter(enc);
        let env = cortex_core::council::Env {
            conn: tx,
            clock: cx.env.clock(),
            tokens: &counter,
            abort: &abort,
        };
        let mut req = cortex_core::council::Request::new(&question, &origin);
        req.max_cost_usd = args.get("max_cost_usd").and_then(Value::as_f64);
        req.decompose = args.get("decompose").and_then(Value::as_bool);
        let ran = cortex_core::council::run(&env, &req, &[])?;
        let view = cortex_core::council::views::run_view(tx, &ran.run_id)?;
        Ok(
            json!({"run": ran.run_id, "outcome": ran.outcome, "cost_usd": ran.cost_usd,
                  "task_kind": ran.task_kind, "notes": ran.notes, "header": view["header"],
                  "steps": view["columns"]}),
        )
    })()?;
    let text = match v["outcome"]["status"].as_str() {
        Some("done") => v["outcome"]["answer_md"].as_str().unwrap_or("").to_string(),
        _ => v["outcome"]["message"]
            .as_str()
            .unwrap_or("The council did not answer.")
            .to_string(),
    };
    Ok(Out::new(v, text))
}

/// `best_model(task_kind)`: the best-scored model for a task kind, or "too few" below 20
/// observations.
pub fn best_model(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let kind = args.s("task_kind").unwrap_or("other");
    if !cortex_core::council::check::TASK_KINDS.contains(&kind) {
        return Err(ToolError::invalid("/task_kind", "unknown task kind"));
    }
    let conn = cx.reader()?;
    let cells = cortex_core::council::router::cells(&conn, kind)?;
    let best = cells.iter().find(|c| c.score.is_some());
    let text = best.map_or_else(
        || format!("No model has 20 observations for {kind} yet (too few)."),
        |b| {
            format!(
                "{} for {kind}: score {:.2} over {} observations",
                b.model,
                b.score.unwrap_or(0.0),
                b.trials
            )
        },
    );
    Ok(Out::new(
        json!({"task_kind": kind, "model": best.map(|b| b.model.clone()), "score": best.and_then(|b| b.score),
               "observations": best.map_or(0, |b| b.trials), "cells": cells.iter().map(|c| json!({"model": c.model,
               "score": c.score, "observations": c.trials, "label": c.label})).collect::<Vec<_>>()}),
        text,
    ))
}

/// `session_swarm(session_id)`: the files a coding session read, changed, created, with their
/// links — the same data as the Code Swarm view. A session in a space the client may not read is
/// not found.
pub fn session_swarm(cx: &Ctx<'_>, args: &Value) -> ToolResult<Out> {
    let conn = cx.reader()?;
    let id = match args.s("session_id") {
        Some("live" | "latest") | None => cortex_core::codeswarm::latest(&conn)?
            .ok_or_else(|| ToolError::not_found("coding session"))?,
        Some(s) => s.to_string(),
    };
    let visible: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM records r WHERE r.conversation_id = ?1 AND {}",
            cx.access.records("r")
        ),
        [&id],
        |r| r.get(0),
    )?;
    if visible == 0 {
        return Err(ToolError::not_found(&id));
    }
    let until = args.get("until").and_then(Value::as_i64);
    let v = cortex_core::codeswarm::swarm::view(&conn, &id, until)?;
    let files: Vec<String> = v["files"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|f| {
                    format!(
                        "{} r{} e{} c{} d{}",
                        f["path"].as_str().unwrap_or(""),
                        f["reads"],
                        f["edits"],
                        f["creates"],
                        f["deletes"]
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let text = format!(
        "{}\n{}",
        v["header"].as_str().unwrap_or(""),
        files.join("\n")
    );
    Ok(Out::new(
        json!({"session": v["session"], "header": v["header"], "files": v["files"], "edges": v["edges"], "timeline": v["timeline"]}),
        text,
    ))
}
