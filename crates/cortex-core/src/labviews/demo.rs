//! Invented council rows on a development record, so the Scoreboard has lines to draw before any
//! council has run (no language model is wired in the service yet). Like the Range demo links
//! (`range::demo`): debug builds and `CORTEX_DEV` only (the route checks both), every run's question
//! starts with `demo:`, the models are called `model-a`, `model-b`, `model-c` and `local`, the setting
//! [`KEY`] marks the record, and the Scoreboard then says "demo data" wherever it shows them. A second
//! call replaces the rows of the first.

use crate::ids::new_id;
use crate::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// Settings key that marks a record holding invented council rows.
pub const KEY: &str = "lab.demo_council";

/// The invented models.
pub const MODELS: [&str; 4] = ["model-a", "model-b", "model-c", "local"];

const KINDS: [&str; 5] = ["code", "debugging", "writing", "research", "planning"];
const MONTHS: i64 = 14;

/// Does the record hold the invented council rows?
pub fn council_is_demo(conn: &Connection) -> Result<bool> {
    Ok(crate::db::get_setting(conn, KEY)?.is_some())
}

fn h(i: u64) -> f64 {
    let x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
    #[allow(clippy::cast_precision_loss, reason = "24 bits")]
    let f = x as f64 / f64::from(1u32 << 24);
    f
}

fn month_label(m: i64) -> String {
    format!("{:04}-{:02}", m.div_euclid(12), m.rem_euclid(12) + 1)
}

/// The UTC month of `ms` as year · 12 + month − 1 (civil-from-days, H. Hinnant).
#[must_use]
pub fn month_of(ms: i64) -> i64 {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    y * 12 + m - 1
}

/// Replace the invented rows; returns what was written.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "small invented numbers"
)]
pub fn fill(conn: &Connection, now: i64) -> Result<Value> {
    clear(conn)?;
    // the current UTC month as year · 12 + month
    let this = month_of(now);
    let mut snapshots = 0usize;
    for (mi, model) in MODELS.iter().enumerate() {
        // model-c joined later; local never gets many questions (too few)
        let start = if *model == "model-c" { 5 } else { 0 };
        for k in start..MONTHS {
            let month = month_label(this - MONTHS + 1 + k);
            let age = (k - start) as f64;
            for (ki, kind) in KINDS.iter().enumerate() {
                let seed = (mi * 1_000 + ki * 100) as u64 + k as u64;
                let trials: i64 = if *model == "local" {
                    (h(seed) * 2.0) as i64
                } else {
                    8 + (h(seed + 7) * 10.0) as i64 + (age as i64)
                };
                let base = [0.34, 0.27, 0.22, 0.1][mi];
                let lift = [0.012, 0.016, 0.02, 0.004][mi] * age;
                let share = (base + lift + (h(seed + 13) - 0.5) * 0.06).clamp(0.02, 0.9);
                let wins = (share * trials as f64).round();
                conn.execute(
                    "INSERT INTO model_score_snapshots(model, task_kind, month, wins, trials, score) \
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![model, kind, month, wins, trials],
                )?;
                snapshots += 1;
            }
        }
        for kind in KINDS {
            let (wins, trials): (f64, i64) = conn.query_row(
                "SELECT SUM(wins), SUM(trials) FROM model_score_snapshots WHERE model = ?1 AND task_kind = ?2",
                params![model, kind],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            // Bayes mean with a prior of 0.25 worth 10 questions; NULL while too few (13 §1.3)
            let score = (trials >= 20).then(|| (wins + 2.5) / (trials as f64 + 10.0));
            conn.execute(
                "INSERT INTO model_scores(model, task_kind, wins, trials, score, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![model, kind, wins, trials, score, now],
            )?;
        }
    }
    // councils: two a week over the months, with the cost of answering and of checking
    let mut runs = 0usize;
    let span = MONTHS * 30 * 86_400_000;
    for i in 0..(MONTHS * 8) {
        let at = now - span + i * (span / (MONTHS * 8));
        let kind = KINDS[(i as usize) % KINDS.len()];
        let id = new_id("cou");
        let check = 2 + (h(i as u64 + 99) * 6.0) as i64;
        let cost = check + 6 + (h(i as u64 + 31) * 24.0) as i64;
        conn.execute(
            "INSERT INTO council_runs(id, question, origin, task_kind, models_json, status, cost_minor, \
                                      started_at, finished_at, agreement) \
             VALUES (?1, ?2, 'cli', ?3, ?4, 'done', ?5, ?6, ?7, ?8)",
            params![
                id,
                format!("demo: invented council question {}", i + 1),
                kind,
                json!(["model-a", "model-b", "model-c"]).to_string(),
                cost,
                at,
                at + 41_000,
                if i % 5 == 0 { "disputed" } else { "agreed" },
            ],
        )?;
        conn.execute(
            "INSERT INTO council_steps(id, run_id, stage, model, content, verdict, cost_minor, created_at) \
             VALUES (?1, ?2, 'verify', 'model-b', 'demo: invented check', 'kept', ?3, ?4)",
            params![new_id("cst"), id, check, at + 30_000],
        )?;
        runs += 1;
    }
    crate::db::set_setting(
        conn,
        KEY,
        &json!({"models": MODELS, "runs": runs, "snapshots": snapshots}),
        now,
    )?;
    Ok(json!({"runs": runs, "snapshots": snapshots, "models": MODELS}))
}

/// Remove the invented rows (and the mark).
pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM council_runs WHERE question LIKE 'demo:%'", [])?;
    for m in MODELS {
        conn.execute("DELETE FROM model_scores WHERE model = ?1", [m])?;
        conn.execute("DELETE FROM model_score_snapshots WHERE model = ?1", [m])?;
    }
    conn.execute("DELETE FROM settings WHERE key = ?1", [KEY])?;
    Ok(())
}
