//! The job `write_notes` (05 J10): one unit per target, a checkpoint after each, a look at the job's
//! status in between — a paused or cancelled job stops where it is and continues from its
//! checkpoint. One row in `derivation_runs` per run; when a run with a model has to build a note
//! without it, those statements get a second row with mode `no_ai`, so no statement claims a model
//! that never saw it.

use super::material;
use super::store::{self, Applied};
use super::{build, model, vault, Draft, Target, AGENT, EXTRACTIVE_VERSION, PRIORITY, STEP};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::ingest::chunk::Tokens;
use crate::jobs;
use crate::lessons::Ai;
use crate::llm::mode::MemorySettings;
use crate::llm::{Llm, Mode};
use crate::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

/// Targets worked on between two looks at the queue.
pub const BATCH: usize = 20;
/// Error code of a job that waits for budget.
pub const WAITING_BUDGET: &str = "E_BUDGET";

/// What the job gets from outside.
#[derive(Clone, Copy)]
pub struct Deps<'a> {
    /// Token counter.
    pub tokens: &'a dyn Tokens,
    /// A language model; `None`: the No-AI note throughout.
    pub ai: Option<&'a Ai<'a>>,
    /// The vault folder; `None`: notes live in the database only.
    pub vault: Option<&'a Path>,
}

impl std::fmt::Debug for Deps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deps")
            .field("ai", &self.ai.is_some())
            .field("vault", &self.vault.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a> Deps<'a> {
    /// No model, no vault.
    #[must_use]
    pub fn no_ai(tokens: &'a dyn Tokens) -> Self {
        Self {
            tokens,
            ai: None,
            vault: None,
        }
    }

    fn mode(&self, conn: &Connection) -> Result<Option<Mode>> {
        let Some(ai) = self.ai else { return Ok(None) };
        let remote = ai.route.provider.is_remote();
        Ok(
            match (MemorySettings::load(conn)?.step_mode(STEP), remote) {
                (Mode::NoAi, _) | (Mode::Local, true) => None,
                (_, true) => Some(Mode::Api),
                (_, false) => Some(Mode::Local),
            },
        )
    }
}

/// Queue the job (one waiting job at a time). Returns its id.
pub fn enqueue(conn: &Connection, now: i64) -> Result<String> {
    jobs::enqueue(conn, STEP, &json!({}), PRIORITY, Some(STEP), now)
}

/// Counters of a `write_notes` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Stats {
    /// Targets looked at.
    pub targets: u64,
    /// Notes written for the first time.
    pub created: u64,
    /// Notes that got a new version.
    pub updated: u64,
    /// Notes that are up to date.
    pub unchanged: u64,
    /// Notes of a person for which changes went to the Inbox.
    pub suggested: u64,
    /// Targets without anything of the person that could be quoted.
    pub thin: u64,
    /// Statements added, revised, retired.
    pub statements: [u64; 3],
    /// Notes a model was asked for but that were built without it.
    pub fallbacks: u64,
    /// Why the last of those was.
    pub fallback_reason: Option<String>,
    /// Files written to the vault.
    pub files: u64,
    /// Files a person changed that were read back before this run (new human versions).
    pub human_edits: u64,
    /// Files left alone because they were changed outside while the run was on its way.
    pub edited_outside: u64,
    /// Ids of the notes written or updated.
    pub notes: Vec<String>,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the notes built without a model in a run with one.
    pub no_ai_run_id: Option<String>,
}

fn targets_of(payload: &Value) -> Option<Vec<Target>> {
    let list = payload.get("targets")?.as_array()?;
    let mut out: Vec<Target> = list
        .iter()
        .filter_map(|t| {
            Target::from_parts(
                t.get("type").and_then(Value::as_str)?,
                t.get("id").and_then(Value::as_str)?,
            )
        })
        .collect();
    out.sort_by_key(Target::key);
    out.dedup();
    Some(out)
}

struct Runs<'a> {
    job_id: &'a str,
    main: String,
    main_totals: RunTotals,
    with_model: bool,
    no_ai: Option<String>,
    no_ai_totals: RunTotals,
}

impl Runs<'_> {
    /// The run that notes built without a model belong to.
    fn without_model(&mut self, conn: &Connection, now: i64) -> Result<String> {
        if !self.with_model {
            return Ok(self.main.clone());
        }
        if let Some(id) = &self.no_ai {
            return Ok(id.clone());
        }
        let id = derive::start(
            conn,
            &RunSpec {
                step: STEP,
                agent: AGENT,
                mode: Mode::NoAi,
                provider: None,
                model: None,
                prompt_version: Some(EXTRACTIVE_VERSION),
                schema_version: None,
                scope: json!({"fallback_of": self.main}),
                job_id: Some(self.job_id),
            },
            now,
        )?;
        self.no_ai = Some(id.clone());
        Ok(id)
    }

    fn totals(&mut self, run: &str) -> &mut RunTotals {
        if run == self.main {
            &mut self.main_totals
        } else {
            &mut self.no_ai_totals
        }
    }
}

fn wait_for_budget(conn: &Connection, job_id: &str, why: &str) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status = 'waiting_budget', error_kind = 'needs_user', error_code = ?2, error = ?3, \
           lease_owner = NULL, lease_until = NULL WHERE id = ?1 AND status = 'running'",
        params![job_id, WAITING_BUDGET, why],
    )?;
    Ok(())
}

/// What happened to one target.
enum Unit {
    Done(Applied),
    Unchanged,
    Thin,
    Wait(String),
}

/// One target: read its material, decide whether its note is due, build the draft (through a model
/// if the run has one, else from what is stored), store it, write its file.
#[allow(
    clippy::too_many_arguments,
    clippy::single_match_else,
    reason = "the state of one job; the draft comes from a model or from the store"
)]
fn work(
    db: &Db,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    mode: Option<Mode>,
    runs: &mut Runs<'_>,
    target: &Target,
    rebuild: bool,
    st: &mut Stats,
) -> Result<Unit> {
    let mut w = db.writer();
    let now = clock.now_ms();
    let note = store::find(&w, target)?;
    let since = match &note {
        Some(n) => Some(store::last_built(&w, n)?),
        None => None,
    };
    let Some(m) = material::load(&w, target, now, since)? else {
        return Ok(Unit::Thin);
    };
    if let (Some(n), Some(s)) = (&note, since) {
        if !rebuild && !store::is_stale(&w, n, &m, s)? {
            return Ok(Unit::Unchanged);
        }
        w.execute("UPDATE notes SET stale = 1 WHERE id = ?1", [&n.id])?;
    }
    // the draft: a model's, or the one built from what is stored
    let mut draft: Option<(Draft, String, &'static str)> = None;
    if let (Some(_), Some(ai)) = (mode, deps.ai) {
        let existing = match &note {
            Some(n) => store::active(&w, &n.id)?,
            None => Vec::new(),
        };
        let llm = Llm {
            conn: &w,
            clock,
            tok: deps.tokens,
            sleeper: ai.sleeper,
            jitter: ai.jitter,
            tz: ai.tz.clone(),
        };
        let local = !ai.route.provider.is_remote();
        let (written, totals) = model::write(
            &llm,
            &ai.route,
            &m,
            &existing,
            local,
            (Some(runs.main.as_str()), Some(runs.job_id)),
        )?;
        runs.main_totals.add(&totals);
        match written {
            model::Written::Draft(d) => draft = Some((d, runs.main.clone(), "ai")),
            model::Written::Wait(why) => return Ok(Unit::Wait(why)),
            model::Written::NoAi(why) => {
                st.fallbacks += 1;
                st.fallback_reason = Some(why);
            }
        }
    }
    let (draft, run_id, by) = match draft {
        Some(d) => d,
        None => {
            let Some(d) = build::extractive(&m, now) else {
                return Ok(Unit::Thin);
            };
            (d, runs.without_model(&w, now)?, "rules")
        }
    };
    let applied = {
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let a = store::apply(&tx, &m, &draft, &run_id, by, now)?;
        tx.commit()?;
        a
    };
    let t = runs.totals(&run_id);
    t.input_count += 1;
    t.output_count += applied.added + applied.revised;
    if let (Some(dir), true) = (deps.vault, applied.changed) {
        match vault::write(&w, dir, &applied.note_id)? {
            vault::Written::Written(_) => st.files += 1,
            vault::Written::EditedOutside(_) => st.edited_outside += 1,
            vault::Written::Unchanged(_) | vault::Written::Human => {}
        }
    }
    Ok(Unit::Done(applied))
}

/// Run a claimed job `write_notes` to its end.
///
/// Payload: `{}` — every target that has enough behind it for a note (05 §12.1) and has none, and
/// every note that has fallen behind its material (§12.8); `{"targets": [{"type": "entity" |
/// "project" | "space", "id": "…"}]}` — exactly these; `{"rebuild": true}` in addition builds notes
/// again that are up to date.
///
/// With a vault folder, files a person changed are read back first (new human versions, sealed),
/// then every note that got a new version is written to its file. The job ends `done`, or
/// `waiting_budget` when the budget refused a call. Returns the counters.
#[allow(
    clippy::too_many_lines,
    clippy::single_match_else,
    reason = "the loop of one job with its checkpoints"
)]
pub fn run_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (job, mode) = {
        let w = db.writer();
        (jobs::get(&w, job_id)?, deps.mode(&w)?)
    };
    let mut st = Stats::default();
    if let Some(dir) = deps.vault {
        let report = vault::sync_back(db, clock, dir)?;
        st.human_edits = report.amended.len() as u64;
        // typed entities edited in Obsidian (02 §4.6): their frontmatter becomes the person's values
        let typed = crate::collections::vault::sync_back(db, clock, dir)?;
        st.human_edits += typed.changed as u64;
    }
    let rebuild = job.payload.get("rebuild").and_then(Value::as_bool) == Some(true);
    let named = targets_of(&job.payload);
    let units: Vec<Target> = match &named {
        Some(list) => list.clone(),
        None => {
            let w = db.writer();
            let mut all = material::qualifying(&w)?;
            all.extend(store::targets(&w)?);
            all.sort_by_key(Target::key);
            all.dedup();
            all
        }
    };
    let mut after: Option<String> = job
        .checkpoint
        .get("after")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut done: u64 = job
        .checkpoint
        .get("done")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = units.len() as u64;
    let mut runs = {
        let w = db.writer();
        let provider = deps.ai.filter(|_| mode.is_some()).map(|a| a.route.provider);
        let main = derive::start(
            &w,
            &RunSpec {
                step: STEP,
                agent: AGENT,
                mode: mode.unwrap_or(Mode::NoAi),
                provider: provider.map(<dyn crate::llm::Provider>::name),
                model: provider.map(<dyn crate::llm::Provider>::model),
                prompt_version: Some(if mode.is_some() {
                    model::PROMPT_VERSION
                } else {
                    EXTRACTIVE_VERSION
                }),
                schema_version: mode.is_some().then_some(model::SCHEMA_VERSION),
                scope: json!({"targets": named.as_ref().map(Vec::len), "rebuild": rebuild}),
                job_id: Some(job_id),
            },
            clock.now_ms(),
        )?;
        Runs {
            job_id,
            main,
            main_totals: RunTotals::default(),
            with_model: mode.is_some(),
            no_ai: None,
            no_ai_totals: RunTotals::default(),
        }
    };
    st.run_id = Some(runs.main.clone());
    let pending: Vec<&Target> = units
        .iter()
        .filter(|t| after.as_ref().is_none_or(|a| &t.key() > a))
        .collect();
    'rounds: for batch in pending.chunks(BATCH) {
        for target in batch {
            {
                let w = db.writer();
                if jobs::status(&w, job_id)? != "running" {
                    st.stopped = true;
                    break 'rounds;
                }
            }
            match work(db, clock, deps, mode, &mut runs, target, rebuild, &mut st)? {
                Unit::Wait(why) => {
                    st.waiting_budget = Some(why);
                    break 'rounds;
                }
                Unit::Thin => st.thin += 1,
                Unit::Unchanged => st.unchanged += 1,
                Unit::Done(a) => {
                    if a.suggested {
                        st.suggested += 1;
                    } else if a.created {
                        st.created += 1;
                    } else if a.changed {
                        st.updated += 1;
                    } else {
                        st.unchanged += 1;
                    }
                    if a.changed {
                        st.statements[0] += a.added;
                        st.statements[1] += a.revised;
                        st.statements[2] += a.retired;
                        st.notes.push(a.note_id);
                    }
                }
            }
            st.targets += 1;
            done += 1;
            after = Some(target.key());
            let w = db.writer();
            #[allow(
                clippy::cast_precision_loss,
                reason = "a share of counts for a progress bar"
            )]
            let progress = if total == 0 {
                1.0
            } else {
                done as f64 / total as f64
            };
            jobs::checkpoint(
                &w,
                job_id,
                progress,
                &json!({"done": done, "total": total, "unit": "notes"}),
                &json!({"after": after, "done": done}),
                clock.now_ms(),
            )?;
        }
    }
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let w = db.writer();
    let now = clock.now_ms();
    let status = if st.stopped || st.waiting_budget.is_some() {
        RunStatus::Partial
    } else {
        RunStatus::Ok
    };
    derive::finish(&w, &runs.main, &runs.main_totals, status, now)?;
    if let Some(id) = &runs.no_ai {
        derive::finish(&w, id, &runs.no_ai_totals, status, now)?;
    }
    let detail = serde_json::to_value(&st)?;
    if let Some(why) = &st.waiting_budget {
        wait_for_budget(&w, job_id, why)?;
    } else if !st.stopped {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}
