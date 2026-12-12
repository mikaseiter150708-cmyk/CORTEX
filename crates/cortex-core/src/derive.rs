//! Derivation runs (05 §1.3): every job run that writes derived objects has exactly one row in
//! `derivation_runs`, and every derived object points to it with `run_id`. The detail column builds
//! its line "by cortex.lessons · model · date" from that row.
//!
//! A run is opened before the first object is written and closed with its counters. A run that is
//! never closed stays `running`; [`close_stale`] turns such rows into `failed` at the next start.
use crate::llm::mode::Mode;
use crate::{ids, Result};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;

/// What a run is, fixed when it starts.
#[derive(Debug, Clone)]
pub struct RunSpec<'a> {
    /// `jobs.type` of the step: `classify`, `detect_lessons`, …
    pub step: &'a str,
    /// Who derives: `cortex.lessons@1.4.0`.
    pub agent: &'a str,
    /// Mode the run works in.
    pub mode: Mode,
    /// Provider (`anthropic`, `ollama`, …); `None` in No AI.
    pub provider: Option<&'a str>,
    /// Model name; `None` in No AI.
    pub model: Option<&'a str>,
    /// Version of the prompt (`lesson_extract.v3`); rules-only runs name their rule set here.
    pub prompt_version: Option<&'a str>,
    /// Version of the answer schema (`lesson.v2`).
    pub schema_version: Option<&'a str>,
    /// What the run covers, e.g. `{"conversation":"cnv_…"}`.
    pub scope: serde_json::Value,
    /// The job that drives the run.
    pub job_id: Option<&'a str>,
}

/// Counters of a finished run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct RunTotals {
    /// Units read (records, conversations).
    pub input_count: u64,
    /// Objects written.
    pub output_count: u64,
    /// Tokens sent.
    pub tokens_in: u64,
    /// Of those, read from the provider's cache.
    pub tokens_cached: u64,
    /// Tokens received.
    pub tokens_out: u64,
    /// Cost in US dollars.
    pub cost_usd: f64,
}

impl RunTotals {
    /// Add the counters of one call or batch.
    pub fn add(&mut self, o: &RunTotals) {
        self.input_count += o.input_count;
        self.output_count += o.output_count;
        self.tokens_in += o.tokens_in;
        self.tokens_cached += o.tokens_cached;
        self.tokens_out += o.tokens_out;
        self.cost_usd += o.cost_usd;
    }
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    /// Everything was derived.
    Ok,
    /// Some units went without a result (budget, invalid answers); the rest is stored.
    Partial,
    /// Nothing usable.
    Failed,
    /// Stopped by the person.
    Cancelled,
}

impl RunStatus {
    /// Value of `derivation_runs.status`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Ok => "ok",
            RunStatus::Partial => "partial",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
        }
    }
}

fn count(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Open a run; returns its id (`run_…`) for the `run_id` of every object it writes.
pub fn start(conn: &Connection, spec: &RunSpec<'_>, now: i64) -> Result<String> {
    let id = ids::new_id("run");
    conn.execute(
        "INSERT INTO derivation_runs(id, step, agent, mode, provider, model, prompt_version, schema_version,
                                     scope_json, started_at, status, job_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'running', ?11)",
        params![
            id,
            spec.step,
            spec.agent,
            spec.mode.as_str(),
            spec.provider,
            spec.model,
            spec.prompt_version,
            spec.schema_version,
            spec.scope.to_string(),
            now,
            spec.job_id
        ],
    )?;
    Ok(id)
}

/// Close a run with its counters.
pub fn finish(
    conn: &Connection,
    run_id: &str,
    totals: &RunTotals,
    status: RunStatus,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE derivation_runs
            SET finished_at = ?2, input_count = ?3, output_count = ?4, tokens_in = ?5, tokens_cached = ?6,
                tokens_out = ?7, cost_usd = ?8, status = ?9
          WHERE id = ?1 AND status = 'running'",
        params![
            run_id,
            now,
            count(totals.input_count),
            count(totals.output_count),
            count(totals.tokens_in),
            count(totals.tokens_cached),
            count(totals.tokens_out),
            totals.cost_usd,
            status.as_str()
        ],
    )?;
    Ok(())
}

/// Runs left `running` by a service that stopped: mark them `failed`. Returns how many.
pub fn close_stale(conn: &Connection, now: i64) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE derivation_runs SET status = 'failed', finished_at = ?1 WHERE status = 'running'",
        [now],
    )?)
}

/// The line of the detail column: who derived an object, with which model, and when.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunLine {
    /// Agent without its version: `cortex.lessons`.
    pub agent: String,
    /// Model, or `None` when rules alone derived it.
    pub model: Option<String>,
    /// Mode of the run.
    pub mode: String,
    /// When it started (UTC ms).
    pub started_at: i64,
}

/// Read the line for one run.
pub fn line(conn: &Connection, run_id: &str) -> Result<Option<RunLine>> {
    Ok(conn
        .query_row(
            "SELECT agent, model, mode, started_at FROM derivation_runs WHERE id = ?1",
            [run_id],
            |r| {
                let agent: String = r.get(0)?;
                Ok(RunLine {
                    agent: agent.split('@').next().unwrap_or_default().to_string(),
                    model: r.get(1)?,
                    mode: r.get(2)?,
                    started_at: r.get(3)?,
                })
            },
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use crate::db::Db;

    fn db() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("cortex.db"), &[3u8; 32]).unwrap();
        (dir, db)
    }

    fn spec<'a>() -> RunSpec<'a> {
        RunSpec {
            step: "classify",
            agent: "cortex.classify@1.0.0",
            mode: Mode::NoAi,
            provider: None,
            model: None,
            prompt_version: Some("rules.v1"),
            schema_version: None,
            scope: serde_json::json!({"records": 3}),
            job_id: None,
        }
    }

    #[test]
    fn a_run_is_opened_closed_once_and_read_back() {
        let (_d, db) = db();
        let w = db.writer();
        let id = start(&w, &spec(), 1_000).unwrap();
        assert!(id.starts_with("run_") && id.len() == 30);
        let mut t = RunTotals::default();
        t.add(&RunTotals {
            input_count: 3,
            output_count: 3,
            ..RunTotals::default()
        });
        finish(&w, &id, &t, RunStatus::Ok, 2_000).unwrap();
        // a second close does not overwrite the first
        finish(&w, &id, &RunTotals::default(), RunStatus::Failed, 3_000).unwrap();
        let (status, input, finished): (String, i64, i64) = w
            .query_row(
                "SELECT status, input_count, finished_at FROM derivation_runs WHERE id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((status.as_str(), input, finished), ("ok", 3, 2_000));
        let l = line(&w, &id).unwrap().unwrap();
        assert_eq!(
            (l.agent.as_str(), l.model, l.mode.as_str(), l.started_at),
            ("cortex.classify", None, "no_ai", 1_000)
        );
        assert!(line(&w, "run_missing").unwrap().is_none());
    }

    #[test]
    fn runs_left_open_by_a_stopped_service_become_failed() {
        let (_d, db) = db();
        let w = db.writer();
        let open = start(&w, &spec(), 1_000).unwrap();
        let done = start(&w, &spec(), 1_000).unwrap();
        finish(&w, &done, &RunTotals::default(), RunStatus::Partial, 1_500).unwrap();
        assert_eq!(close_stale(&w, 9_000).unwrap(), 1);
        let st = |id: &str| -> String {
            w.query_row(
                "SELECT status FROM derivation_runs WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(
            (st(&open).as_str(), st(&done).as_str()),
            ("failed", "partial")
        );
    }
}
