//! The two jobs of the lessons step: `detect_lessons` (J5) and `merge_lessons` (J6).
//!
//! Both work through their units one at a time, write a checkpoint after each, and look at the job's
//! status in between: a paused or cancelled job stops where it is and continues from its checkpoint.
//! The writer is held only while reading and storing — and, because `llm::call` works on a
//! connection, for the length of a model call. Every run opens its row in `derivation_runs`; when a
//! run with a model has to fall back to the template for a unit, those objects get a second row with
//! mode `no_ai`, so no object claims a model that never saw it.

use super::extract::{self, Extracted, Names};
use super::merge::{self, Decision, Member, Neighbour, Verdict};
use super::signals::{analyse, repeat_candidates, Context, Moment, Speaker, Turn};
use super::store::{self, Candidate, Conv, Lesson, NewCandidate};
use super::template::{self, Place};
use super::{AGENT, STEP_DETECT, STEP_MERGE};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::embed::{self, cosine, normalize, Embedder};
use crate::ingest::chunk::Tokens;
use crate::jobs;
use crate::llm::call::{Jitter, Sleeper};
use crate::llm::mode::MemorySettings;
use crate::llm::{Llm, Mode, Route};
use crate::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Conversations (or candidates) read per round.
pub const BATCH: usize = 50;
/// Error code of a job that waits for budget.
pub const WAITING_BUDGET: &str = "E_BUDGET";
/// Error code of a merge job whose embedding provider did not answer.
pub const EMBED_FAILED: &str = "E_EMBED_PROVIDER";
/// Cosine from which a new conversation is a new start of an abandoned one (§8.3).
pub const RESTART_COSINE: f32 = 0.7;

/// A language model a job may ask, with what the call wrapper needs around it.
#[derive(Clone)]
pub struct Ai<'a> {
    /// Provider for the step (and the stronger one for the last rung of the retry ladder).
    pub route: Route<'a>,
    /// Waits between attempts.
    pub sleeper: &'a dyn Sleeper,
    /// Randomness of the backoff.
    pub jitter: &'a dyn Jitter,
    /// The owner's time zone (calendar month of the budget).
    pub tz: jiff::tz::TimeZone,
}

impl std::fmt::Debug for Ai<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ai")
            .field("route", &self.route)
            .finish_non_exhaustive()
    }
}

/// What a lessons job gets from outside.
#[derive(Clone, Copy)]
pub struct Deps<'a> {
    /// Token counter (window sizes, chunk rows).
    pub tokens: &'a dyn Tokens,
    /// A language model; `None`: the No-AI way throughout.
    pub ai: Option<&'a Ai<'a>>,
    /// An embedding provider on this Mac; `None`: repeats are found by word overlap alone and
    /// candidates join a lesson only when their rule is the same text.
    pub embedder: Option<&'a dyn Embedder>,
}

impl std::fmt::Debug for Deps<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deps")
            .field("ai", &self.ai.is_some())
            .field("embedder", &self.embedder.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a> Deps<'a> {
    /// The No-AI way: no model, no embeddings.
    #[must_use]
    pub fn no_ai(tokens: &'a dyn Tokens) -> Self {
        Self {
            tokens,
            ai: None,
            embedder: None,
        }
    }

    /// The embedder, if it runs on this Mac. Lesson text never goes to a remote embedding provider
    /// from here (the second check of 06 §12 does not exist yet — fail closed).
    fn local_embedder(&self) -> Option<&'a dyn Embedder> {
        self.embedder.filter(|e| !e.is_remote())
    }

    /// The mode a step works in with these means: `None` is the No-AI way.
    fn mode(&self, conn: &Connection, step: &str) -> Result<Option<Mode>> {
        let Some(ai) = self.ai else { return Ok(None) };
        let remote = ai.route.provider.is_remote();
        Ok(
            match (MemorySettings::load(conn)?.step_mode(step), remote) {
                (Mode::NoAi, _) | (Mode::Local, true) => None,
                (_, true) => Some(Mode::Api),
                (_, false) => Some(Mode::Local),
            },
        )
    }

    fn llm<'c>(&self, conn: &'c Connection, clock: &'c dyn Clock, ai: &'c Ai<'_>) -> Llm<'c>
    where
        'a: 'c,
    {
        Llm {
            conn,
            clock,
            tok: self.tokens,
            sleeper: ai.sleeper,
            jitter: ai.jitter,
            tz: ai.tz.clone(),
        }
    }
}

/// The run rows of one job: the main one, and a `no_ai` one opened when a unit falls back.
struct Runs<'a> {
    step: &'a str,
    job_id: &'a str,
    main: String,
    main_totals: RunTotals,
    with_model: bool,
    no_ai: Option<String>,
    no_ai_totals: RunTotals,
    no_ai_version: &'a str,
}

impl<'a> Runs<'a> {
    #[allow(clippy::too_many_arguments, reason = "the columns of a run row")]
    fn open(
        conn: &Connection,
        step: &'a str,
        job_id: &'a str,
        mode: Option<Mode>,
        ai: Option<&Ai<'_>>,
        versions: (&'a str, &'a str),
        no_ai_version: &'a str,
        scope: Value,
        now: i64,
    ) -> Result<Self> {
        let provider = ai.filter(|_| mode.is_some()).map(|a| a.route.provider);
        let main = derive::start(
            conn,
            &RunSpec {
                step,
                agent: AGENT,
                mode: mode.unwrap_or(Mode::NoAi),
                provider: provider.map(<dyn crate::llm::Provider>::name),
                model: provider.map(<dyn crate::llm::Provider>::model),
                prompt_version: Some(if mode.is_some() {
                    versions.0
                } else {
                    no_ai_version
                }),
                schema_version: mode.is_some().then_some(versions.1),
                scope,
                job_id: Some(job_id),
            },
            now,
        )?;
        Ok(Self {
            step,
            job_id,
            main,
            main_totals: RunTotals::default(),
            with_model: mode.is_some(),
            no_ai: None,
            no_ai_totals: RunTotals::default(),
            no_ai_version,
        })
    }

    /// The run that objects made without a model belong to.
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
                step: self.step,
                agent: AGENT,
                mode: Mode::NoAi,
                provider: None,
                model: None,
                prompt_version: Some(self.no_ai_version),
                schema_version: None,
                scope: json!({"fallback_of": self.main}),
                job_id: Some(self.job_id),
            },
            now,
        )?;
        self.no_ai = Some(id.clone());
        Ok(id)
    }

    fn count(&mut self, run: &str, inputs: u64, outputs: u64) {
        let t = if run == self.main {
            &mut self.main_totals
        } else {
            &mut self.no_ai_totals
        };
        t.input_count += inputs;
        t.output_count += outputs;
    }

    fn close(&self, conn: &Connection, status: RunStatus, now: i64) -> Result<()> {
        derive::finish(conn, &self.main, &self.main_totals, status, now)?;
        if let Some(id) = &self.no_ai {
            derive::finish(conn, id, &self.no_ai_totals, status, now)?;
        }
        Ok(())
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

/// One vector per text, at unit length; `None` when the provider did not deliver.
fn embed_all(e: &dyn Embedder, texts: &[String]) -> Option<Vec<Vec<f32>>> {
    let prefix = e.doc_prefix().unwrap_or_default();
    let mut out = Vec::with_capacity(texts.len());
    for batch in texts.chunks(embed::BATCH) {
        let inputs: Vec<String> = batch.iter().map(|t| format!("{prefix}{t}")).collect();
        match e.embed(&inputs) {
            Ok(vs) if vs.len() == inputs.len() => {
                for mut v in vs {
                    normalize(&mut v);
                    out.push(v);
                }
            }
            Ok(_) => {
                tracing::warn!(event = "lessons.embed_count_mismatch");
                return None;
            }
            Err(err) => {
                tracing::warn!(event = "lessons.embed_failed", error = %err);
                return None;
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------ J5

/// Counters of a `detect_lessons` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DetectStats {
    /// Conversations looked at.
    pub conversations: u64,
    /// Signals written.
    pub signals: u64,
    /// Moments formed (new ones).
    pub moments: u64,
    /// Candidates written.
    pub candidates: u64,
    /// Moments rejected (no AI in the context, not a lesson, too vague).
    pub rejected: u64,
    /// Moments a model was asked about but that went the template way.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// Lessons archived because a second reading no longer finds them.
    pub retired: u64,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the units that went without a model.
    pub no_ai_run_id: Option<String>,
}

fn conversations_of(payload: &Value) -> Option<Vec<String>> {
    let mut list: Vec<String> = payload
        .get("conversations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(payload.get("conversation"))
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if list.is_empty() {
        return None;
    }
    list.sort();
    list.dedup();
    Some(list)
}

/// Run a claimed job `detect_lessons` to its end.
///
/// Payload: `{}` — every resting conversation that has grown since it was last looked at;
/// `{"conversation": "conv_…"}` or `{"conversations": […]}` — exactly these (a session that just
/// ended); `{"reprocess": true}` in addition reads moments again that were already decided (05 §1.4).
///
/// The job ends `done`, or `waiting_budget` when the budget refused a call (the moments it could not
/// ask about stay candidates). Returns the counters.
#[allow(
    clippy::too_many_lines,
    reason = "the loop of one job with its checkpoints"
)]
pub fn run_detect_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (job, mode) = {
        let w = db.writer();
        (jobs::get(&w, job_id)?, deps.mode(&w, STEP_DETECT)?)
    };
    let only = conversations_of(&job.payload);
    let reprocess = job.payload.get("reprocess").and_then(Value::as_bool) == Some(true);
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
    let (mut runs, total) = {
        let w = db.writer();
        let now = clock.now_ms();
        let total = match &only {
            Some(list) => list.len() as u64,
            None => done + store::due_count(&w, after.as_deref(), now)?,
        };
        let runs = Runs::open(
            &w,
            STEP_DETECT,
            job_id,
            mode,
            deps.ai,
            (extract::PROMPT_VERSION, extract::SCHEMA_VERSION),
            template::VERSION,
            json!({"conversations": only.as_ref().map(Vec::len), "reprocess": reprocess}),
            now,
        )?;
        (runs, total)
    };
    let mut st = DetectStats {
        run_id: Some(runs.main.clone()),
        ..DetectStats::default()
    };
    'rounds: loop {
        let batch: Vec<String> = {
            let w = db.writer();
            match &only {
                Some(list) => list
                    .iter()
                    .filter(|c| after.as_ref().is_none_or(|a| *c > a))
                    .take(BATCH)
                    .cloned()
                    .collect(),
                None => store::due(&w, after.as_deref(), clock.now_ms(), BATCH)?,
            }
        };
        if batch.is_empty() {
            break;
        }
        for conv in batch {
            {
                let w = db.writer();
                if jobs::status(&w, job_id)? != "running" {
                    st.stopped = true;
                    break 'rounds;
                }
            }
            detect_conversation(
                db,
                clock,
                deps,
                mode.is_some(),
                &mut runs,
                &conv,
                reprocess,
                &mut st,
            )?;
            if st.waiting_budget.is_some() {
                break 'rounds;
            }
            done += 1;
            after = Some(conv);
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
                &json!({"done": done, "total": total, "unit": "conversations"}),
                &json!({"after": after, "done": done}),
                clock.now_ms(),
            )?;
        }
    }
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let w = db.writer();
    let now = clock.now_ms();
    let partial = st.stopped || st.waiting_budget.is_some();
    runs.close(
        &w,
        if partial {
            RunStatus::Partial
        } else {
            RunStatus::Ok
        },
        now,
    )?;
    let detail = serde_json::to_value(&st)?;
    if let Some(why) = &st.waiting_budget {
        wait_for_budget(&w, job_id, why)?;
    } else if !st.stopped {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}

/// Cosines the signal stage may use: vectors of the user records, and whether the person began
/// again in another conversation. Runs without the writer.
fn outside_help(
    e: Option<&dyn Embedder>,
    turns: &[Turn],
    followers: &[String],
) -> (BTreeMap<usize, Vec<f32>>, bool) {
    let mut vectors = BTreeMap::new();
    let Some(e) = e else {
        return (vectors, false);
    };
    // vectors only where they can matter: records that could repeat an instruction, and the first
    // request when the person may have started again elsewhere
    let first_user = turns
        .iter()
        .position(|t| t.speaker == Speaker::User && !t.sealed && !t.text.trim().is_empty());
    let mut users = repeat_candidates(turns);
    if let (Some(first), false) = (first_user, followers.is_empty()) {
        if !users.contains(&first) {
            users.insert(0, first);
        }
    }
    if !users.is_empty() {
        let texts: Vec<String> = users.iter().map(|i| turns[*i].text.clone()).collect();
        if let Some(vs) = embed_all(e, &texts) {
            vectors = users.iter().copied().zip(vs).collect();
        }
    }
    let first = first_user.and_then(|i| vectors.get(&i));
    let restarted = match (first, followers.is_empty()) {
        (Some(first), false) => embed_all(e, followers)
            .is_some_and(|vs| vs.iter().any(|v| cosine(first, v) >= RESTART_COSINE)),
        _ => false,
    };
    (vectors, restarted)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one conversation with the job's context"
)]
fn detect_conversation(
    db: &Db,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    with_model: bool,
    runs: &mut Runs<'_>,
    conversation_id: &str,
    reprocess: bool,
    st: &mut DetectStats,
) -> Result<()> {
    let (conv, turns, followers) = {
        let w = db.writer();
        let Some(conv) = store::conversation(&w, conversation_id)? else {
            return Ok(());
        };
        let turns = store::load_turns(&w, conversation_id)?;
        let followers = store::followers(&w, &conv)?;
        (conv, turns, followers)
    };
    st.conversations += 1;
    let (vectors, restarted) = outside_help(deps.local_embedder(), &turns, &followers);
    let cos = |i: usize, j: usize| Some(cosine(vectors.get(&i)?, vectors.get(&j)?));
    let an = analyse(
        &turns,
        &Context {
            cosine: if vectors.is_empty() { None } else { Some(&cos) },
            restarted,
        },
    );
    let w = db.writer();
    let now = clock.now_ms();
    let stored = {
        let tx = w.unchecked_transaction()?;
        st.signals += store::write_signals(&tx, conversation_id, &turns, &an.signals, now)? as u64;
        let mut stored = Vec::with_capacity(an.moments.len());
        for m in &an.moments {
            // a moment without an AI in its context was never asked about: it belongs to the run
            // that needs no model
            let run = if m.rejected.is_some() {
                runs.without_model(&tx, now)?
            } else {
                runs.main.clone()
            };
            let s = store::upsert_moment(&tx, conversation_id, &turns, m, &run, now)?;
            if s.fresh {
                st.moments += 1;
                if m.rejected.is_some() {
                    st.rejected += 1;
                }
            }
            stored.push(s);
        }
        tx.commit()?;
        stored
    };
    runs.count(&runs.main.clone(), 1, 0);
    for (m, s) in an.moments.iter().zip(&stored) {
        if m.rejected.is_some() {
            continue;
        }
        let previous = store::latest_candidate(&w, &s.id)?;
        let open = s.status == "candidate" && previous.is_none();
        let pending = previous.as_ref().is_some_and(|p| p.1 == "pending");
        if pending || !(open || reprocess) {
            continue;
        }
        let replaces = previous
            .filter(|p| p.1 == "created" || p.1 == "merged")
            .map(|p| p.0);
        let unit = Unit {
            conv: &conv,
            turns: &turns,
            moment: m,
            moment_id: &s.id,
            replaces: replaces.as_deref(),
        };
        if !detect_moment(&w, clock, deps, with_model, runs, &unit, st)? {
            // the budget said no: this conversation is looked at again
            return Ok(());
        }
    }
    store::mark_scanned(&w, conversation_id, &runs.main, clock.now_ms())?;
    Ok(())
}

struct Unit<'a> {
    conv: &'a Conv,
    turns: &'a [Turn],
    moment: &'a Moment,
    moment_id: &'a str,
    replaces: Option<&'a str>,
}

/// Extract one moment. `false`: the budget refused, nothing was decided.
fn detect_moment(
    w: &Connection,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    with_model: bool,
    runs: &mut Runs<'_>,
    u: &Unit<'_>,
    st: &mut DetectStats,
) -> Result<bool> {
    let m = u.moment;
    let trigger = &u.turns[m.trigger];
    let signals = m.signal_names();
    let src = if trigger.verified {
        merge::SRC_LIVE
    } else {
        merge::SRC_IMPORTED
    };
    let mut by_model = None;
    if let (true, Some(ai)) = (with_model, deps.ai) {
        let names = Names {
            project: u.conv.project.as_deref(),
            space: u.conv.space.as_deref(),
        };
        let llm = deps.llm(w, clock, ai);
        let (result, totals) = extract::extract(
            &llm,
            &ai.route,
            u.turns,
            m,
            &names,
            (Some(&runs.main), Some(runs.job_id)),
        )?;
        runs.main_totals.add(&totals);
        match result {
            Extracted::Wait(why) => {
                st.waiting_budget = Some(why.to_string());
                return Ok(false);
            }
            Extracted::NoAi(why) => {
                tracing::info!(event = "lessons.fallback", moment = u.moment_id, reason = %why);
                st.fallbacks += 1;
                st.fallback_reason = Some(super::text::clip(&why, 300));
            }
            other => by_model = Some(other),
        }
    }
    let now = clock.now_ms();
    let (outcome, run) = match by_model {
        Some(Extracted::Lesson(d)) => (Ok(d), runs.main.clone()),
        Some(Extracted::NotLesson(reason)) => (Err(reason), runs.main.clone()),
        _ => {
            let place = Place {
                project: u.conv.project.as_deref(),
                has_space: trigger.space_id.is_some() || u.conv.space_id.is_some(),
            };
            let run = runs.without_model(w, now)?;
            (
                template::build(u.turns, m, &place).map_err(|no| no.as_str().to_string()),
                run,
            )
        }
    };
    let tx = w.unchecked_transaction()?;
    match outcome {
        Ok(draft) => {
            store::add_candidate(
                &tx,
                &NewCandidate {
                    moment_id: Some(u.moment_id),
                    conversation_id: Some(&u.conv.id),
                    source: "moment",
                    draft: &draft,
                    signals: &signals,
                    src,
                    occurred_at: trigger.at,
                    replaces: u.replaces,
                    run_id: Some(&run),
                },
                now,
            )?;
            st.candidates += 1;
            runs.count(&run, 0, 1);
        }
        Err(reason) => {
            // a second reading that finds no lesson takes the first one's confirmation away (§1.4)
            if let Some(earlier) = u
                .replaces
                .map(|id| store::candidate(&tx, id))
                .transpose()?
                .flatten()
            {
                if store::supersede(&tx, &earlier, deps.tokens, &run, now)?.is_some() {
                    st.retired += 1;
                }
            }
            store::reject_moment(&tx, u.moment_id, &reason, &run)?;
            st.rejected += 1;
        }
    }
    tx.commit()?;
    Ok(true)
}

// ------------------------------------------------------------------------------------------ J6

/// Counters of a `merge_lessons` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MergeStats {
    /// Candidates decided.
    pub candidates: u64,
    /// New lessons.
    pub created: u64,
    /// Candidates that joined a lesson.
    pub joined: u64,
    /// Of those: second readings of a moment that confirmed its lesson (§1.4).
    pub reread: u64,
    /// Lessons archived into another one.
    pub merged_lessons: u64,
    /// Lessons archived because a second reading no longer finds them.
    pub retired: u64,
    /// Lessons brought back from the archive by a new correction.
    pub restored: u64,
    /// "These two rules disagree" cards written.
    pub conflicts: u64,
    /// Wording suggestions sent to the Inbox instead of overwriting the person's text.
    pub suggestions: u64,
    /// Candidates dropped because their records are gone.
    pub dropped: u64,
    /// Corrections of a rule the person archived (kept as evidence only).
    pub held: u64,
    /// Lessons that were broken although the AI had them (the banner of 05 §9.5).
    pub violated: Vec<String>,
    /// Clusters a model was asked about but that were decided by the rules without one.
    pub fallbacks: u64,
    /// No local embedding provider: candidates joined only on identical rule text.
    pub without_embeddings: bool,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
}

/// The lessons a candidate is compared with, with their vectors.
struct Index {
    entries: Vec<(Lesson, Option<Vec<f32>>)>,
}

impl Index {
    /// Read the lessons; vectors come from what the embed step stored, the rest is embedded now.
    /// `Err(())`-like `None`: the provider did not deliver.
    fn load(
        db: &Db,
        e: Option<&dyn Embedder>,
        keep: &BTreeMap<String, (String, Vec<f32>)>,
    ) -> Result<Option<Self>> {
        let (lessons, stored) = {
            let w = db.writer();
            let stored = match e {
                Some(e) => store::stored_vectors(&w, e)?,
                None => BTreeMap::new(),
            };
            (store::matchable(&w)?, stored)
        };
        let mut entries: Vec<(Lesson, Option<Vec<f32>>)> = lessons
            .into_iter()
            .map(|l| {
                let text = l.embed_text();
                let v = keep
                    .get(&l.id)
                    .or_else(|| stored.get(&l.id))
                    .filter(|(t, _)| *t == text)
                    .map(|(_, v)| {
                        let mut v = v.clone();
                        normalize(&mut v);
                        v
                    });
                (l, v)
            })
            .collect();
        if let Some(e) = e {
            let missing: Vec<usize> = (0..entries.len())
                .filter(|i| entries[*i].1.is_none())
                .collect();
            if !missing.is_empty() {
                let texts: Vec<String> =
                    missing.iter().map(|i| entries[*i].0.embed_text()).collect();
                let Some(vs) = embed_all(e, &texts) else {
                    return Ok(None);
                };
                for (i, v) in missing.into_iter().zip(vs) {
                    entries[i].1 = Some(v);
                }
            }
        }
        Ok(Some(Self { entries }))
    }

    /// What is known now, to carry over a reload.
    fn known(&self) -> BTreeMap<String, (String, Vec<f32>)> {
        self.entries
            .iter()
            .filter_map(|(l, v)| Some((l.id.clone(), (l.embed_text(), v.clone()?))))
            .collect()
    }

    fn get(&self, id: &str) -> Option<&(Lesson, Option<Vec<f32>>)> {
        self.entries.iter().find(|(l, _)| l.id == id)
    }
}

fn same_text(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

/// Cosine of a candidate to a lesson; without vectors only identical text is close.
fn closeness(
    cand_text: &str,
    cand_v: Option<&Vec<f32>>,
    entry: &(Lesson, Option<Vec<f32>>),
) -> f32 {
    match (cand_v, &entry.1) {
        (Some(a), Some(b)) => cosine(a, b),
        _ if same_text(cand_text, &entry.0.embed_text()) => 1.0,
        _ => 0.0,
    }
}

fn day(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| String::new(),
        |t| {
            let d = jiff::tz::TimeZone::UTC.to_datetime(t);
            format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
        },
    )
}

/// Is the wording of `new` from a later way of reading than `old`? A model reads later than the
/// template; among prompts of the same kind the higher `.vN` does.
fn newer_reading(new: &Candidate, old: &Candidate) -> bool {
    let rank = |c: &Candidate| {
        let n: u32 = c
            .prompt_version
            .rsplit(".v")
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        (u8::from(c.extracted_by == "llm"), n)
    };
    rank(new) > rank(old)
}

/// Run a claimed job `merge_lessons` to its end: every pending candidate becomes a new lesson or
/// joins one (05 §9.1), in the order they were written.
///
/// The job ends `done`; `waiting_budget` when the budget refused a merge call (those candidates stay
/// pending); `retry_wait` when the embedding provider did not answer. Returns the counters.
#[allow(
    clippy::too_many_lines,
    reason = "the loop of one job with its checkpoints"
)]
pub fn run_merge_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (mode, total, run) = {
        let w = db.writer();
        let mode = deps.mode(&w, STEP_MERGE)?;
        let total = store::pending_count(&w)?;
        let runs = Runs::open(
            &w,
            STEP_MERGE,
            job_id,
            mode,
            deps.ai,
            (merge::PROMPT_VERSION, merge::SCHEMA_VERSION),
            merge::RULES_VERSION,
            json!({"candidates": total}),
            clock.now_ms(),
        )?;
        (mode, total, runs)
    };
    let mut runs = run;
    let embedder = deps.local_embedder();
    let mut st = MergeStats {
        run_id: Some(runs.main.clone()),
        without_embeddings: embedder.is_none(),
        ..MergeStats::default()
    };
    let cluster = match (mode, deps.ai) {
        (Some(_), Some(ai)) if ai.route.provider.is_remote() => merge::CLUSTER_API,
        (Some(_), Some(_)) => merge::CLUSTER_LOCAL,
        _ => 0,
    };
    let mut embed_failed = false;
    let mut index = Index::load(db, embedder, &BTreeMap::new())?.unwrap_or_else(|| {
        embed_failed = true;
        Index {
            entries: Vec::new(),
        }
    });
    'rounds: while !embed_failed {
        let batch = {
            let w = db.writer();
            store::pending_candidates(&w, BATCH)?
        };
        if batch.is_empty() {
            break;
        }
        for cand in batch {
            {
                let w = db.writer();
                if jobs::status(&w, job_id)? != "running" {
                    st.stopped = true;
                    break 'rounds;
                }
            }
            let text = cand.embed_text();
            let v = match embedder {
                Some(e) => {
                    let Some(mut vs) = embed_all(e, std::slice::from_ref(&text)) else {
                        embed_failed = true;
                        break 'rounds;
                    };
                    vs.pop()
                }
                None => None,
            };
            let reload = {
                let w = db.writer();
                let mut job = MergeOne {
                    w: &w,
                    clock,
                    deps,
                    runs: &mut runs,
                    index: &index,
                    cluster,
                    st: &mut st,
                };
                job.candidate(&cand, &text, v.as_ref())?
            };
            if st.waiting_budget.is_some() {
                break 'rounds;
            }
            st.candidates += 1;
            if reload {
                let mut known = index.known();
                if let (Some(v), Some(id)) = (v, lesson_of(db, &cand.id)?) {
                    known.entry(id).or_insert((text, v));
                }
                let Some(fresh) = Index::load(db, embedder, &known)? else {
                    embed_failed = true;
                    break 'rounds;
                };
                index = fresh;
            }
            let w = db.writer();
            #[allow(
                clippy::cast_precision_loss,
                reason = "a share of counts for a progress bar"
            )]
            let progress = if total == 0 {
                1.0
            } else {
                st.candidates as f64 / total as f64
            };
            jobs::checkpoint(
                &w,
                job_id,
                progress,
                &json!({"done": st.candidates, "total": total, "unit": "candidates"}),
                &json!({"done": st.candidates}),
                clock.now_ms(),
            )?;
        }
    }
    let w = db.writer();
    let now = clock.now_ms();
    runs.main_totals.input_count = st.candidates;
    runs.main_totals.output_count = st.created;
    let partial = st.stopped || embed_failed || st.waiting_budget.is_some();
    runs.close(
        &w,
        if partial {
            RunStatus::Partial
        } else {
            RunStatus::Ok
        },
        now,
    )?;
    let detail = serde_json::to_value(&st)?;
    if let Some(why) = &st.waiting_budget {
        wait_for_budget(&w, job_id, why)?;
    } else if embed_failed {
        jobs::fail(
            &w,
            job_id,
            jobs::ErrorKind::Transient,
            EMBED_FAILED,
            "The embedding provider did not answer; the candidates wait.",
            None,
            now,
        )?;
    } else if !st.stopped {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}

fn lesson_of(db: &Db, candidate_id: &str) -> Result<Option<String>> {
    let w = db.writer();
    Ok(store::candidate(&w, candidate_id)?.and_then(|c| c.lesson_id))
}

/// One candidate against the index.
struct MergeOne<'a, 'r> {
    w: &'a Connection,
    clock: &'a dyn Clock,
    deps: &'a Deps<'a>,
    runs: &'a mut Runs<'r>,
    index: &'a Index,
    cluster: usize,
    st: &'a mut MergeStats,
}

impl MergeOne<'_, '_> {
    /// Decide one candidate. Returns whether the index has to be read again.
    fn candidate(&mut self, cand: &Candidate, text: &str, v: Option<&Vec<f32>>) -> Result<bool> {
        // §1.4: a second reading of a moment meets the first one
        if let Some(earlier) = cand
            .replaces
            .as_deref()
            .map(|id| store::candidate(self.w, id))
            .transpose()?
            .flatten()
        {
            if let Some(done) = self.second_reading(cand, &earlier, text, v)? {
                return Ok(done);
            }
        }
        let scoped = cand.scoped();
        let mut all = Vec::new();
        for entry in &self.index.entries {
            let cos = closeness(text, v, entry);
            if cos >= merge::COS_MIN {
                all.push(Neighbour {
                    lesson_id: entry.0.id.clone(),
                    cosine: cos,
                    scope_ok: merge::scope_ok(&scoped, &store::scoped(self.w, &entry.0)?),
                    same_polarity: entry.0.polarity == cand.polarity(),
                });
            }
        }
        let near = merge::nearest(all);
        let reload = match merge::decide(&near, self.cluster) {
            Decision::Join { lesson_id, cosine } => self.join(&lesson_id, cand, Some(cosine))?,
            Decision::New => self.create(cand).map(|_| true)?,
            Decision::Ask(cluster) => self.ask(cand, &near, &cluster)?,
        };
        // no candidate stays undecided (the job would meet it again and again) — except when the
        // budget made it wait
        let open = store::candidate(self.w, &cand.id)?.is_some_and(|c| c.status == "pending");
        if open && self.st.waiting_budget.is_none() {
            self.create(cand)?;
            return Ok(true);
        }
        Ok(reload)
    }

    fn second_reading(
        &mut self,
        cand: &Candidate,
        earlier: &Candidate,
        text: &str,
        v: Option<&Vec<f32>>,
    ) -> Result<Option<bool>> {
        let now = self.clock.now_ms();
        let old = earlier
            .lesson_id
            .as_deref()
            .and_then(|id| self.index.get(id))
            .filter(|_| earlier.status == "created" || earlier.status == "merged");
        let Some(old) = old else {
            return Ok(None);
        };
        let cos = closeness(text, v, old);
        let tx = self.w.unchecked_transaction()?;
        if cos >= merge::COS_REPROCESS {
            // the same rule again: the lesson stays; the wording follows the later reading where no
            // person wrote it, and only when this lesson was made from this very moment
            let take = earlier.status == "created" && newer_reading(cand, earlier);
            conn_supersede_quietly(&tx, earlier, &self.runs.main, now)?;
            if store::reread(
                &tx,
                &old.0.id,
                cand,
                Some(cos),
                take,
                self.deps.tokens,
                &self.runs.main,
                now,
            )? {
                self.st.joined += 1;
                self.st.reread += 1;
            } else {
                self.st.dropped += 1;
            }
            tx.commit()?;
            return Ok(Some(true));
        }
        // another rule now: the first reading no longer counts, the new one is matched like any other
        if store::supersede(&tx, earlier, self.deps.tokens, &self.runs.main, now)?.is_some() {
            self.st.retired += 1;
        }
        tx.commit()?;
        Ok(None)
    }

    fn create(&mut self, cand: &Candidate) -> Result<Option<String>> {
        let now = self.clock.now_ms();
        let tx = self.w.unchecked_transaction()?;
        let id = store::create_lesson(&tx, cand, self.deps.tokens, &self.runs.main, now)?;
        tx.commit()?;
        if id.is_some() {
            self.st.created += 1;
        } else {
            self.st.dropped += 1;
        }
        Ok(id)
    }

    fn join(&mut self, lesson_id: &str, cand: &Candidate, cosine: Option<f32>) -> Result<bool> {
        let now = self.clock.now_ms();
        let tx = self.w.unchecked_transaction()?;
        let j = store::join(
            &tx,
            lesson_id,
            cand,
            cosine,
            self.deps.tokens,
            &self.runs.main,
            now,
        )?;
        let status = store::candidate(&tx, &cand.id)?.map(|c| c.status);
        tx.commit()?;
        if status.as_deref() != Some("merged") {
            // its records are gone (dropped), or the lesson is (left for the caller to decide)
            self.st.dropped += u64::from(status.as_deref() == Some("dropped"));
            return Ok(false);
        }
        self.st.joined += 1;
        self.st.restored += u64::from(j.restored);
        self.st.held += u64::from(j.held);
        if j.violated {
            self.st.violated.push(lesson_id.to_string());
        }
        Ok(true)
    }

    /// The rules without a model, for a cluster no model answered about.
    fn by_rules(&mut self, cand: &Candidate, near: &[Neighbour]) -> Result<bool> {
        match merge::decide(near, 0) {
            Decision::Join { lesson_id, cosine } => self.join(&lesson_id, cand, Some(cosine)),
            _ => self.create(cand).map(|_| true),
        }
    }

    fn ask(&mut self, cand: &Candidate, near: &[Neighbour], cluster: &[Neighbour]) -> Result<bool> {
        let Some(ai) = self.deps.ai else {
            return self.by_rules(cand, near);
        };
        // the lessons and the candidate in the order of their dates, labelled L1, L2, …
        let mut rows: Vec<(i64, Option<&Lesson>)> = cluster
            .iter()
            .filter_map(|n| self.index.get(&n.lesson_id))
            .map(|(l, _)| (l.said_at(), Some(l)))
            .collect();
        rows.push((cand.occurred_at, None));
        rows.sort_by_key(|r| r.0);
        let mut members = Vec::with_capacity(rows.len());
        let mut who: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (i, (at, lesson)) in rows.iter().enumerate() {
            let label = format!("L{}", i + 1);
            who.insert(label.clone(), lesson.map(|l| l.id.clone()));
            let member = if let Some(l) = lesson {
                Member {
                    label,
                    date: day(*at),
                    polarity: l.polarity.as_str().to_string(),
                    scope: l.scope.clone(),
                    rule: l.rule.clone(),
                    applies_when: l.applies_when.clone(),
                    never_when: l.never_when.clone(),
                    access: store::lesson_access(self.w, &l.id)?,
                }
            } else {
                let ids: Vec<&str> = cand.evidence.iter().map(|e| e.record_id.as_str()).collect();
                Member {
                    label,
                    date: day(*at),
                    polarity: cand.polarity().as_str().to_string(),
                    scope: cand.scope().0.to_string(),
                    rule: cand.text("rule").to_string(),
                    applies_when: cand.text("applies_when").to_string(),
                    never_when: cand.text("never_when").to_string(),
                    access: store::access_of(self.w, &ids)?,
                }
            };
            members.push(member);
        }
        let llm = self.deps.llm(self.w, self.clock, ai);
        let (verdict, totals) = merge::judge(
            &llm,
            &ai.route,
            &members,
            (Some(&self.runs.main), Some(self.runs.job_id)),
        )?;
        self.runs.main_totals.add(&totals);
        let groups = match verdict {
            Verdict::Wait(why) => {
                self.st.waiting_budget = Some(why.to_string());
                return Ok(false);
            }
            Verdict::NoAi(why) => {
                tracing::info!(event = "lessons.merge_fallback", candidate = %cand.id, reason = %why);
                self.st.fallbacks += 1;
                return self.by_rules(cand, near);
            }
            Verdict::Groups(g) => g,
        };
        self.apply(cand, near, &groups, &who)?;
        Ok(true)
    }

    /// Carry out what a model said about a cluster (§9.2).
    fn apply(
        &mut self,
        cand: &Candidate,
        near: &[Neighbour],
        groups: &[Value],
        who: &BTreeMap<String, Option<String>>,
    ) -> Result<()> {
        let now = self.clock.now_ms();
        for g in groups {
            let labels: Vec<&str> = g["members"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let has_candidate = labels.iter().any(|l| who.get(*l) == Some(&None));
            // the lessons of the group, oldest first
            let mut lessons: Vec<&Lesson> = labels
                .iter()
                .filter_map(|l| who.get(*l).and_then(Option::as_deref))
                .filter_map(|id| self.index.get(id).map(|e| &e.0))
                .collect();
            lessons.sort_by_key(|l| (l.created_at, l.id.clone()));
            let relation = g["relation"].as_str().unwrap_or_default();
            let merged = g.get("merged").filter(|m| m.is_object());
            let one = matches!(relation, "same_rule" | "one_generalizes_other") && merged.is_some();
            if one && !lessons.is_empty() {
                // the oldest lesson stays (its id is what recall logs point at); an active one first
                let keep = lessons
                    .iter()
                    .find(|l| l.status == "active")
                    .or(lessons.first())
                    .map(|l| l.id.clone())
                    .unwrap_or_default();
                if has_candidate {
                    let cos = near.iter().find(|n| n.lesson_id == keep).map(|n| n.cosine);
                    self.join(&keep, cand, cos)?;
                }
                let others: Vec<String> = lessons
                    .iter()
                    .filter(|l| l.id != keep)
                    .map(|l| l.id.clone())
                    .collect();
                let tx = self.w.unchecked_transaction()?;
                let m = store::merge_into(
                    &tx,
                    &keep,
                    &others,
                    merged,
                    self.deps.tokens,
                    &self.runs.main,
                    now,
                )?;
                tx.commit()?;
                self.st.merged_lessons += m.archived.len() as u64;
                self.st.suggestions += u64::from(m.suggested);
            } else if has_candidate {
                // conflicting, distinct, or alone: a lesson of its own
                let Some(new) = self.create(cand)? else {
                    continue;
                };
                if relation == "conflicting" {
                    for l in &lessons {
                        if store::conflict(self.w, &new, &l.id, now)? {
                            self.st.conflicts += 1;
                        }
                    }
                }
            } else if relation == "conflicting" {
                for pair in lessons.windows(2) {
                    if store::conflict(self.w, &pair[0].id, &pair[1].id, now)? {
                        self.st.conflicts += 1;
                    }
                }
            }
        }
        Ok(())
    }
}

/// The first reading steps aside for the second without the lesson being judged an orphan in
/// between (the second reading joins it in the same transaction).
fn conn_supersede_quietly(
    conn: &Connection,
    earlier: &Candidate,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE lesson_candidates SET status = 'superseded', merge_run_id = ?2, \
           decided_at = coalesce(decided_at, ?3) WHERE id = ?1",
        params![earlier.id, run_id, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_ordered_template_before_model_then_by_version() {
        let c = |by: &str, version: &str| Candidate {
            id: String::new(),
            moment_id: None,
            conversation_id: None,
            lesson: Value::Null,
            evidence: Vec::new(),
            signals: Vec::new(),
            c: 0.0,
            src: 1.0,
            occurred_at: 0,
            extracted_by: by.to_string(),
            prompt_version: version.to_string(),
            replaces: None,
            run_id: None,
            project_id: None,
            space_id: None,
            status: "pending".into(),
            lesson_id: None,
        };
        let template = c("template", "lesson_template.v1");
        let v3 = c("llm", "lesson_extract.v3");
        let v4 = c("llm", "lesson_extract.v4");
        assert!(newer_reading(&v3, &template));
        assert!(!newer_reading(&template, &v3));
        assert!(newer_reading(&v4, &v3));
        assert!(!newer_reading(&v3, &v3));
        assert!(newer_reading(
            &c("template", "lesson_template.v2"),
            &template
        ));
    }

    #[test]
    fn identical_rule_text_is_close_without_vectors() {
        assert!(same_text(
            "Use pnpm.  | repo atlas",
            "use pnpm. | repo  atlas"
        ));
        assert!(!same_text(
            "Use pnpm. | repo atlas",
            "Use npm. | repo atlas"
        ));
        assert_eq!(day(1_796_115_600_000), "2026-12-01");
        assert_eq!(conversations_of(&json!({})), None);
        assert_eq!(
            conversations_of(
                &json!({"conversation": "conv_B", "conversations": ["conv_C", "conv_A", "conv_B"]})
            ),
            Some(vec![
                "conv_A".to_string(),
                "conv_B".to_string(),
                "conv_C".to_string()
            ])
        );
    }
}
