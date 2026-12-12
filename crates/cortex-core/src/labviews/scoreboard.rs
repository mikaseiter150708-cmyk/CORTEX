//! The Scoreboard (13 §2.5): which model gave the best answer how often, month by month since it was
//! first seen by the council, from `model_score_snapshots` (13 test 16); the score cells of
//! `model_scores` with "too few" under 20 observations (13 test 10); what closing and checking a
//! question cost per task kind (`council_runs`, `council_steps`); and how many open questions were
//! closed, by space (`directions` of kind `question`).

use crate::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::BTreeMap;

/// Below this many observations a share or score is "too few" (13 §1.3).
pub const MIN_TRIALS: i64 = 20;

/// One month of one model's line.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Point {
    /// `YYYY-MM`.
    pub month: String,
    /// Months since the model's first month (x of the chart).
    pub x: u32,
    /// Best answers that month, over all task kinds.
    pub wins: f64,
    /// Questions it took part in.
    pub trials: i64,
    /// `wins / trials`, `None` while `trials < 20` ("too few").
    pub share: Option<f64>,
}

/// One model's line.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Line {
    /// The model's name as the council stores it.
    pub model: String,
    /// The first month it was seen (connected to CORTEX).
    pub connected: String,
    /// Its months, oldest first.
    pub points: Vec<Point>,
    /// The last share with enough observations.
    pub last: Option<f64>,
}

/// One cell of `model_scores`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Cell {
    /// Model.
    pub model: String,
    /// Task kind.
    pub task_kind: String,
    /// Observations.
    pub trials: i64,
    /// Bayes mean; `None` = too few.
    pub score: Option<f64>,
    /// Fewer than 20 observations.
    pub too_few: bool,
}

/// Cost per task kind, in minor units (cents).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Cost {
    /// Task kind.
    pub task_kind: String,
    /// Finished councils.
    pub runs: i64,
    /// Average cost of a finished council.
    pub close_minor: f64,
    /// Average cost of its VERIFY steps.
    pub check_minor: f64,
}

/// Open questions by space.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SpaceQuestions {
    /// Space id (`None` = no space).
    pub space: Option<String>,
    /// Its name.
    pub name: String,
    /// Questions asked.
    pub asked: i64,
    /// Of those, no longer open.
    pub closed: i64,
}

/// The whole Scoreboard.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Scoreboard {
    /// The council rows are the marked demo rows of a development record (never real).
    pub demo: bool,
    /// Council runs in the record.
    pub runs: i64,
    /// One line per model.
    pub lines: Vec<Line>,
    /// `model_scores`, model then task kind.
    pub cells: Vec<Cell>,
    /// Cost per task kind.
    pub costs: Vec<Cost>,
    /// Open questions closed, by space.
    pub spaces: Vec<SpaceQuestions>,
}

fn month_index(m: &str) -> Option<i64> {
    let (y, mo) = m.split_once('-')?;
    Some(y.parse::<i64>().ok()? * 12 + mo.parse::<i64>().ok()? - 1)
}

/// Read the Scoreboard.
#[allow(
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "counts; four reads of one board"
)]
pub fn read(conn: &Connection) -> Result<Scoreboard> {
    // lines: the snapshots summed over task kinds, per model and month
    let mut by_model: BTreeMap<String, Vec<(String, f64, i64)>> = BTreeMap::new();
    {
        let mut st = conn.prepare(
            "SELECT model, month, SUM(wins), SUM(trials) FROM model_score_snapshots \
              GROUP BY model, month ORDER BY model, month",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (model, month, wins, trials) = row?;
            by_model
                .entry(model)
                .or_default()
                .push((month, wins, trials));
        }
    }
    let lines: Vec<Line> = by_model
        .into_iter()
        .map(|(model, months)| {
            let first = months.first().map(|m| m.0.clone()).unwrap_or_default();
            let f0 = month_index(&first).unwrap_or(0);
            let points: Vec<Point> = months
                .into_iter()
                .map(|(month, wins, trials)| Point {
                    x: u32::try_from(month_index(&month).unwrap_or(f0) - f0).unwrap_or(0),
                    share: (trials >= MIN_TRIALS).then(|| wins / trials as f64),
                    month,
                    wins,
                    trials,
                })
                .collect();
            let last = points.iter().rev().find_map(|p| p.share);
            Line {
                model,
                connected: first,
                points,
                last,
            }
        })
        .collect();
    let cells: Vec<Cell> = {
        let mut st = conn.prepare(
            "SELECT model, task_kind, trials, score FROM model_scores ORDER BY model, task_kind",
        )?;
        let rows = st.query_map([], |r| {
            let trials: i64 = r.get(2)?;
            let score: Option<f64> = r.get(3)?;
            Ok(Cell {
                model: r.get(0)?,
                task_kind: r.get(1)?,
                trials,
                score: if trials < MIN_TRIALS { None } else { score },
                too_few: trials < MIN_TRIALS,
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let costs: Vec<Cost> = {
        let mut st = conn.prepare(
            "SELECT r.task_kind, COUNT(*), AVG(r.cost_minor), \
                    AVG(COALESCE((SELECT SUM(COALESCE(s.cost_minor, 0)) FROM council_steps s \
                                   WHERE s.run_id = r.id AND s.stage = 'verify'), 0)) \
               FROM council_runs r WHERE r.status = 'done' GROUP BY r.task_kind ORDER BY r.task_kind",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Cost {
                task_kind: r.get(0)?,
                runs: r.get(1)?,
                close_minor: r.get(2)?,
                check_minor: r.get(3)?,
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let spaces: Vec<SpaceQuestions> = {
        let mut st = conn.prepare(
            "SELECT d.space_id, COALESCE(s.name, 'No space'), COUNT(*), SUM(d.status <> 'open') \
               FROM directions d LEFT JOIN spaces s ON s.id = d.space_id \
              WHERE d.kind = 'question' GROUP BY d.space_id ORDER BY COUNT(*) DESC, d.space_id",
        )?;
        let rows = st.query_map([], |r| {
            Ok(SpaceQuestions {
                space: r.get(0)?,
                name: r.get(1)?,
                asked: r.get(2)?,
                closed: r.get(3)?,
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let runs: i64 = conn.query_row("SELECT COUNT(*) FROM council_runs", [], |r| r.get(0))?;
    Ok(Scoreboard {
        demo: super::demo::council_is_demo(conn)?,
        runs,
        lines,
        cells,
        costs,
        spaces,
    })
}
