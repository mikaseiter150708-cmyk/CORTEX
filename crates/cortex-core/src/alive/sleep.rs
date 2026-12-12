//! Consolidation, "sleep" (05 §15): once a night the memory is tidied in a fixed order, each task
//! with a time box, and the morning brief is written. Every task here works without a language
//! model; the model steps (S5 note updates, S9 folder names, the bridge judge) are the existing
//! jobs or take a model only when one is wired in (`Ai`).
//!
//! | # | task | here |
//! |---|---|---|
//! | S1 | pending pipeline jobs | counted; the job worker runs them (they need no sleep) |
//! | S2 | duplicates | directions with cosine ≥ 0.88 → Inbox "Same idea?"; `merge_lessons` queued |
//! | S3 | stale facts | `has_status`/`has_deadline` past their date → Inbox "Is X still …?"; `planned` > 90 days → disputed |
//! | S4 | hubs | [`super::hubs::recompute`] |
//! | S5/S6 | stale notes, shorten | `write_notes` queued (it updates stale notes and keeps them short) |
//! | S7 | weak lessons | [`super::strength::archive_weak`] |
//! | S8 | reinforcement | [`super::strength::settle`] |
//! | S9 | folders | `assign_folders` queued with `recluster` |
//! | S10 | bridges | [`super::bridges`] |
//! | S11 | predicate proposals | `x_` predicates with ≥ 20 facts → Inbox |
//! | S12 | indexes | `PRAGMA optimize`, FTS `optimize` |
//! | S13 | morning brief | [`super::brief`] |
//!
//! When: preferably at 03:00 local time while the Mac is awake; otherwise at the first idle moment
//! (≥ 10 min without input) after 18:00 on power or with more than half a battery; at most one full
//! run per calendar day (`sleep.last_day`). Any input pauses model tasks; the SQL tasks finish.

use super::{bridges, brief, hubs, strength, tz_of};
use crate::clock::Clock;
use crate::db::{get_setting, set_setting, Db};
use crate::error::Result;
use crate::inbox::{self, Dedupe, NewItem};
use crate::jobs;
use crate::ledger::ledger_day;
use crate::llm::{Llm, Route};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Instant;

const DAY_MS: i64 = 86_400_000;
/// Settings key of the last full run (local day).
pub const LAST_DAY: &str = "sleep.last_day";
/// Settings key of the end of the last run (UTC ms): S8 settles events after it.
pub const LAST_AT: &str = "sleep.last_at";

/// What the machine looks like right now, for [`due`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Machine {
    /// Seconds since the last input, when known.
    pub idle_secs: Option<u64>,
    /// On power, or the battery is above 50 %.
    pub power_ok: bool,
}

/// Is a run due at `now`? 03:00–05:59 local, or idle ≥ 10 min after 18:00 with enough power, and
/// not yet run on this local day.
pub fn due(conn: &Connection, now: i64, m: Machine) -> Result<bool> {
    let tz = tz_of(conn);
    let day = ledger_day(&tz, now);
    let last = get_setting(conn, LAST_DAY)?.and_then(|v| v.as_str().map(str::to_string));
    if last.as_deref() == Some(day.as_str()) {
        return Ok(false);
    }
    let hour = jiff::Timestamp::from_millisecond(now).map_or(0, |t| t.to_zoned_datetime(tz).hour());
    if (3..6).contains(&hour) {
        return Ok(true);
    }
    Ok(hour >= 18 && m.power_ok && m.idle_secs.is_some_and(|s| s >= 600))
}

/// One task of the run, as the report shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Task {
    /// `S1` … `S13`.
    pub id: &'static str,
    /// What it did.
    pub result: Value,
    /// Wall time.
    pub ms: u64,
}

/// The report of one run.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Local day.
    pub day: String,
    /// Derivation run.
    pub run_id: String,
    /// Tasks in order.
    pub tasks: Vec<Task>,
    /// The brief written.
    pub brief: Value,
}

/// A model for the tasks that can use one (the bridge judge).
pub struct Ai<'a> {
    /// The call wrapper's outside world (store, clock, tokens, sleeper, jitter, zone).
    pub llm: Llm<'a>,
    /// Provider route.
    pub route: Route<'a>,
}

impl std::fmt::Debug for Ai<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ai").finish_non_exhaustive()
    }
}

fn timed(tasks: &mut Vec<Task>, id: &'static str, f: impl FnOnce() -> Result<Value>) -> Result<()> {
    let t = Instant::now();
    let result = f()?;
    tasks.push(Task {
        id,
        result,
        ms: u64::try_from(t.elapsed().as_millis()).unwrap_or(u64::MAX),
    });
    Ok(())
}

/// S2 (directions): pairs of directions with cosine ≥ 0.88 (bag of words without vectors) become an
/// Inbox card "Same idea?"; nothing is merged without the person.
fn duplicate_directions(conn: &Connection, now: i64) -> Result<u64> {
    let rows: Vec<(String, String)> = {
        let mut st = conn.prepare(
            "SELECT id, statement FROM directions WHERE status = 'open' ORDER BY id LIMIT 2000",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let bags: Vec<_> = rows
        .iter()
        .map(|(_, s)| crate::recall::index::bag(s))
        .collect();
    let mut n = 0;
    for i in 0..rows.len() {
        for j in (i + 1)..rows.len() {
            let cos = crate::recall::index::bow_cos(&bags[i], &bags[j]);
            if cos < 0.88 {
                continue;
            }
            let key = format!("{}|{}", rows[i].0, rows[j].0);
            let payload = json!({
                "title": "Same idea?",
                "a": {"id": rows[i].0, "statement": rows[i].1},
                "b": {"id": rows[j].0, "statement": rows[j].1},
                "similarity": cos,
            });
            let added = inbox::add(
                conn,
                &NewItem {
                    kind: "direction_duplicate",
                    object_type: Some("direction"),
                    object_id: Some(&rows[i].0),
                    key: Some(&key),
                    payload: &payload,
                    priority: 10,
                    dedupe: Dedupe::Ever,
                },
                now,
            )?;
            if matches!(added, inbox::Added::New(_)) {
                n += 1;
            }
        }
    }
    Ok(n)
}

/// S3: facts about a status or a deadline whose date passed are asked about; plans older than 90
/// days without confirmation are marked disputed.
fn stale_facts(conn: &Connection, now: i64) -> Result<(u64, u64)> {
    let past: Vec<(String, String, String, String)> = {
        let mut st = conn.prepare(
            "SELECT f.id, e.name, f.predicate, f.object_text FROM facts f JOIN entities e ON e.id = f.subject_entity_id \
              WHERE f.status = 'active' AND f.predicate IN ('has_status','has_deadline') \
                AND f.valid_to IS NOT NULL AND f.valid_to < ?1",
        )?;
        let rows = st.query_map([now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut asked = 0;
    for (id, subject, pred, object) in past {
        let q = if pred == "has_deadline" {
            format!("Is the deadline of {subject} ({object}) still current?")
        } else {
            format!("Is {subject} still {object}?")
        };
        let payload = json!({"title": q, "fact": id});
        if matches!(
            inbox::add(
                conn,
                &NewItem {
                    priority: 5,
                    dedupe: Dedupe::Ever,
                    ..NewItem::about("fact_stale", "fact", &id, &payload)
                },
                now,
            )?,
            inbox::Added::New(_)
        ) {
            asked += 1;
        }
    }
    let disputed = conn.execute(
        "UPDATE facts SET status = 'disputed', updated_at = ?1 \
          WHERE status = 'active' AND temporal_cue = 'planned' AND recorded_at < ?2 AND created_by = 'ai'",
        params![now, now - 90 * DAY_MS],
    )?;
    Ok((asked, disputed as u64))
}

/// S11: `x_` predicates with at least 20 active facts become an Inbox proposal.
fn predicate_proposals(conn: &Connection, now: i64) -> Result<u64> {
    let rows: Vec<(String, i64)> = {
        let mut st = conn.prepare(
            "SELECT predicate, count(*) FROM facts WHERE predicate GLOB 'x_*' AND status = 'active' \
              GROUP BY predicate HAVING count(*) >= 20 ORDER BY predicate",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut n = 0;
    for (p, k) in rows {
        let payload = json!({"title": format!("Make \"{}\" a known relation?", p.trim_start_matches("x_")), "predicate": p, "facts": k});
        let added = inbox::add(
            conn,
            &NewItem {
                kind: "predicate_proposal",
                object_type: None,
                object_id: None,
                key: Some(&p),
                payload: &payload,
                priority: 1,
                dedupe: Dedupe::Ever,
            },
            now,
        )?;
        if matches!(added, inbox::Added::New(_)) {
            n += 1;
        }
    }
    Ok(n)
}

/// One full run. `ai`: a model for the bridge judge (`None` = No AI). The run is a derivation run
/// (`step = sleep`); `sleep.last_day` / `sleep.last_at` are set at the end.
#[allow(clippy::too_many_lines, reason = "thirteen tasks in their fixed order")]
pub fn run(db: &Db, clock: &dyn Clock, ai: Option<&Ai<'_>>) -> Result<Report> {
    let started = clock.now_ms();
    let mut w = db.writer();
    let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let tz = tz_of(&tx);
    let day = ledger_day(&tz, started);
    let since = get_setting(&tx, LAST_AT)?
        .and_then(|v| v.as_i64())
        .unwrap_or(started - DAY_MS);
    let run_id = crate::derive::start(
        &tx,
        &crate::derive::RunSpec {
            step: "sleep",
            agent: concat!("cortex.sleep@", env!("CARGO_PKG_VERSION")),
            mode: if ai.is_some() {
                crate::llm::Mode::Api
            } else {
                crate::llm::Mode::NoAi
            },
            provider: ai.map(|a| a.route.provider.name()),
            model: ai.map(|a| a.route.provider.model()),
            prompt_version: ai.map(|_| "bridge_judge.v1"),
            schema_version: None,
            scope: json!({"day": day, "since": since}),
            job_id: None,
        },
        started,
    )?;
    let now = started;
    let mut tasks = Vec::new();
    timed(&mut tasks, "S1", || {
        let pending: i64 = tx.query_row(
            "SELECT count(*) FROM jobs WHERE status IN ('queued','blocked','retry_wait','waiting_budget')",
            [],
            |r| r.get(0),
        )?;
        Ok(json!({"pending_jobs": pending}))
    })?;
    timed(&mut tasks, "S2", || {
        let dirs = duplicate_directions(&tx, now)?;
        let job = jobs::enqueue(
            &tx,
            "merge_lessons",
            &json!({"source": "sleep"}),
            28,
            Some("merge_lessons"),
            now,
        )?;
        Ok(json!({"direction_pairs": dirs, "merge_lessons_job": job}))
    })?;
    timed(&mut tasks, "S3", || {
        let (asked, disputed) = stale_facts(&tx, now)?;
        Ok(json!({"asked": asked, "disputed": disputed}))
    })?;
    timed(&mut tasks, "S4", || {
        Ok(serde_json::to_value(hubs::recompute(&tx, now)?)?)
    })?;
    timed(&mut tasks, "S5", || {
        let job = crate::notes::job::enqueue(&tx, now)?;
        Ok(json!({"write_notes_job": job}))
    })?;
    let archived = {
        let t = Instant::now();
        let a = strength::archive_weak(&tx, now)?;
        tasks.push(Task {
            id: "S7",
            result: json!({"archived": a.len()}),
            ms: u64::try_from(t.elapsed().as_millis()).unwrap_or(0),
        });
        a
    };
    timed(&mut tasks, "S8", || {
        Ok(serde_json::to_value(strength::settle(&tx, since, now)?)?)
    })?;
    timed(&mut tasks, "S9", || {
        let job = jobs::enqueue(
            &tx,
            "assign_folders",
            &json!({"recluster": true}),
            20,
            Some("assign_folders:sleep"),
            now,
        )?;
        Ok(json!({"assign_folders_job": job}))
    })?;
    let shown = {
        let t = Instant::now();
        let shown = match ai {
            Some(a) => bridges::run_judged(
                &Llm {
                    conn: &tx,
                    clock: a.llm.clock,
                    tok: a.llm.tok,
                    sleeper: a.llm.sleeper,
                    jitter: a.llm.jitter,
                    tz: a.llm.tz.clone(),
                },
                &a.route,
                &day,
                Some(&run_id),
                now,
            )?,
            None => bridges::run_no_ai(&tx, &day, Some(&run_id), now)?,
        };
        tasks.push(Task {
            id: "S10",
            result: json!({"shown": shown.len(), "judged": ai.is_some()}),
            ms: u64::try_from(t.elapsed().as_millis()).unwrap_or(0),
        });
        shown
    };
    timed(&mut tasks, "S11", || {
        Ok(json!({"proposals": predicate_proposals(&tx, now)?}))
    })?;
    timed(&mut tasks, "S12", || {
        tx.execute_batch(
            "PRAGMA optimize; INSERT INTO fts_records(fts_records) VALUES('optimize');",
        )?;
        Ok(json!({"optimized": true}))
    })?;
    let payload = {
        let t = Instant::now();
        let p = brief::build(&tx, &day, now, &shown, &archived)?;
        brief::store(&tx, &day, &p, now)?;
        tasks.push(Task {
            id: "S13",
            result: json!({"day": day}),
            ms: u64::try_from(t.elapsed().as_millis()).unwrap_or(0),
        });
        p
    };
    set_setting(&tx, LAST_DAY, &json!(day), now)?;
    set_setting(&tx, LAST_AT, &json!(now), now)?;
    crate::derive::finish(
        &tx,
        &run_id,
        &crate::derive::RunTotals {
            input_count: tasks.len() as u64,
            output_count: shown.len() as u64 + archived.len() as u64,
            ..Default::default()
        },
        crate::derive::RunStatus::Ok,
        clock.now_ms(),
    )?;
    tx.commit()?;
    Ok(Report {
        day,
        run_id,
        tasks,
        brief: payload,
    })
}

/// The timer's call (once a minute): run when [`due`]. `None` when nothing was due.
pub fn tick(db: &Db, clock: &dyn Clock, m: Machine) -> Result<Option<Report>> {
    let is_due = {
        let r = db.reader()?;
        due(&r, clock.now_ms(), m)?
    };
    if !is_due {
        return Ok(None);
    }
    run(db, clock, None).map(Some)
}
