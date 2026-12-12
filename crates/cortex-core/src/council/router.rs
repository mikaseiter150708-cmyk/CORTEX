//! The model router (13 §1.3): a score per model × task kind as a Bayes mean of wins over trials,
//! with the number of observations; under 20 observations the score is "too few" (`NULL` in
//! `model_scores`) and the router does not choose by it.
//!
//! Wins come from cross-checks (an answer kept counts 1, declined 0), the person's feedback (👍 1,
//! 👎 0), lesson violations (0) and later outcomes (worked 1, failed 0) — each is one trial.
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

use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// Observations a cell needs before its score counts.
pub const MIN_TRIALS: i64 = 20;
/// Prior of the Bayes mean: an unknown model wins half of the time …
pub const PRIOR: f64 = 0.5;
/// … with the weight of this many observations.
pub const PRIOR_WEIGHT: f64 = 10.0;

/// Bayes mean of `wins` over `trials`, `None` under [`MIN_TRIALS`].
#[must_use]
pub fn bayes(wins: f64, trials: i64) -> Option<f64> {
    if trials < MIN_TRIALS {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "observation counts")]
    let t = trials as f64;
    Some(((wins + PRIOR * PRIOR_WEIGHT) / (t + PRIOR_WEIGHT)).clamp(0.0, 1.0))
}

/// One observation: a model on a task kind won (`1.0`), lost (`0.0`) or something between.
pub fn observe(conn: &Connection, model: &str, task_kind: &str, win: f64, now: i64) -> Result<()> {
    if !super::check::TASK_KINDS.contains(&task_kind) {
        return Err(Error::Invalid(format!("unknown task kind {task_kind}")));
    }
    let win = win.clamp(0.0, 1.0);
    let (wins, trials): (f64, i64) = conn
        .query_row(
            "SELECT wins, trials FROM model_scores WHERE model = ?1 AND task_kind = ?2",
            params![model, task_kind],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or((0.0, 0));
    let (wins, trials) = (wins + win, trials + 1);
    conn.execute(
        "INSERT INTO model_scores(model, task_kind, wins, trials, score, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(model, task_kind) DO UPDATE SET wins = excluded.wins, trials = excluded.trials,
           score = excluded.score, updated_at = excluded.updated_at",
        params![model, task_kind, wins, trials, bayes(wins, trials), now],
    )?;
    // the month's snapshot for the Scoreboard lines (D-011)
    let month = jiff::Timestamp::from_millisecond(now)
        .map(|t| {
            jiff::tz::TimeZone::UTC
                .to_datetime(t)
                .strftime("%Y-%m")
                .to_string()
        })
        .unwrap_or_else(|_| "1970-01".into());
    conn.execute(
        "INSERT INTO model_score_snapshots(model, task_kind, month, wins, trials, score) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(model, task_kind, month) DO UPDATE SET wins = excluded.wins, trials = excluded.trials, score = excluded.score",
        params![model, task_kind, month, wins, trials, bayes(wins, trials)],
    )?;
    Ok(())
}

/// One cell of the score table.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cell {
    /// Model.
    pub model: String,
    /// Task kind.
    pub task_kind: String,
    /// Bayes mean, `None` = "too few".
    pub score: Option<f64>,
    /// Observations.
    pub trials: i64,
    /// Wins.
    pub wins: f64,
    /// `"too few"` under 20 observations.
    pub label: String,
}

/// All cells of a task kind, best first (cells with "too few" last).
pub fn cells(conn: &Connection, task_kind: &str) -> Result<Vec<Cell>> {
    let mut st = conn.prepare(
        "SELECT model, task_kind, score, trials, wins FROM model_scores WHERE task_kind = ?1
          ORDER BY score IS NULL, score DESC, trials DESC, model",
    )?;
    let v = st
        .query_map([task_kind], |r| {
            let score: Option<f64> = r.get(2)?;
            Ok(Cell {
                model: r.get(0)?,
                task_kind: r.get(1)?,
                score,
                trials: r.get(3)?,
                wins: r.get(4)?,
                label: score.map_or_else(|| "too few".to_string(), |s| format!("{s:.2}")),
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(v)
}

/// `best_model(task_kind)` (13 §1.4): the model with the best score that has enough observations.
pub fn best(conn: &Connection, task_kind: &str) -> Result<Option<Cell>> {
    Ok(cells(conn, task_kind)?
        .into_iter()
        .find(|c| c.score.is_some()))
}

/// Router mode (`settings['council.router_mode']`): `off`, `suggest` or `auto`.
pub fn mode(conn: &Connection) -> Result<String> {
    Ok(crate::db::get_setting(conn, "council.router_mode")?
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|m| ["off", "suggest", "auto"].contains(&m.as_str()))
        .unwrap_or_else(|| "off".into()))
}

/// What the router does with a normal question (not a Council) or a proxy request.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Routed {
    /// The model the request goes to.
    pub model: String,
    /// A better model, shown as a suggestion (mode `suggest`).
    pub suggestion: Option<String>,
    /// `default`, `score` or `suggest`.
    pub by: &'static str,
    /// The task kind found.
    pub task_kind: &'static str,
}

/// Route a request: in `auto` mode to the best-scored model of the task kind (only one of
/// `available`), in `suggest` mode the request keeps its model and the better one is suggested;
/// without enough observations nothing changes.
pub fn route(
    conn: &Connection,
    question: &str,
    requested: &str,
    available: &[String],
) -> Result<Routed> {
    let kind = super::check::task_kind(question);
    let m = mode(conn)?;
    let best = cells(conn, kind)?
        .into_iter()
        .find(|c| c.score.is_some() && available.iter().any(|a| a == &c.model));
    let mut out = Routed {
        model: requested.to_string(),
        suggestion: None,
        by: "default",
        task_kind: kind,
    };
    if let Some(b) = best {
        if b.model != requested {
            match m.as_str() {
                "auto" => {
                    out.model = b.model;
                    out.by = "score";
                }
                "suggest" => {
                    out.suggestion = Some(b.model);
                    out.by = "suggest";
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bayes_mean_needs_twenty() {
        assert_eq!(bayes(19.0, 19), None);
        let s = bayes(20.0, 20).unwrap_or_default();
        assert!((s - 25.0 / 30.0).abs() < 1e-9);
        let low = bayes(0.0, 20).unwrap_or_default();
        assert!((low - 5.0 / 30.0).abs() < 1e-9);
    }
}
