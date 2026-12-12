//! The three jobs of the step: `extract_conv` (J2), `resolve_entities` (J3), `reconcile_facts` (J4).
//!
//! Each works through its units one at a time, writes a checkpoint after each, and looks at the job's
//! status in between: a paused or cancelled job stops where it is and continues with what is still
//! pending. Every run opens its row in `derivation_runs`; when a run with a model has to fall back
//! to the No-AI way for a unit, those objects get a second row with mode `no_ai`, so no object claims
//! a model that never saw it.

use super::norm::{norm_name, norm_text};
use super::prompt::{self, Asked, ErVerdict, KnownList, Side};
use super::reconcile::{self, Outcome, Resolved};
use super::resolve::{self, Decision, Match, NewName};
use super::rules::{self, Project};
use super::store::{self, ConvInfo, EntityCandidate, FactCandidate, Gazetteer, Known};
use super::{
    EntityDraft, Reading, Ref, Turn, AGENT, RULES_VERSION, STEP_EXTRACT, STEP_RECONCILE,
    STEP_RESOLVE,
};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::{self, RunSpec, RunStatus, RunTotals};
use crate::embed::Embedder;
use crate::ingest::chunk::Tokens;
use crate::jobs;
use crate::lessons::Ai;
use crate::llm::mode::MemorySettings;
use crate::llm::payload::SourceRecord;
use crate::llm::steps;
use crate::llm::{AiAccess, Llm, Mode};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Conversations read per round.
pub const BATCH: usize = 50;
/// Error code of a job that waits for budget.
pub const WAITING_BUDGET: &str = "E_BUDGET";

/// What a job of this step gets from outside.
#[derive(Clone, Copy)]
pub struct Deps<'a> {
    /// Token counter (window sizes).
    pub tokens: &'a dyn Tokens,
    /// A language model; `None`: the No-AI way throughout.
    pub ai: Option<&'a Ai<'a>>,
    /// An embedding provider on this Mac for `s_emb` of §6.1; `None`: the score is formed without it.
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

    /// The embedder, if it runs on this Mac: entity contexts never go to a remote embedding provider
    /// from here.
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
}

impl<'a> Runs<'a> {
    #[allow(clippy::too_many_arguments, reason = "the columns of a run row")]
    fn open(
        conn: &Connection,
        step: &'a str,
        job_id: &'a str,
        mode: Option<Mode>,
        ai: Option<&Ai<'_>>,
        version: &'a str,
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
                    version
                } else {
                    RULES_VERSION
                }),
                schema_version: mode.is_some().then_some(version),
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
                prompt_version: Some(RULES_VERSION),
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

fn us(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a share of counts for a progress bar"
)]
fn share(done: u64, total: u64) -> f64 {
    if total == 0 {
        1.0
    } else {
        (done as f64 / total as f64).min(1.0)
    }
}

/// Close the runs and the job the way all three jobs end.
fn end<S: Serialize>(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    runs: &Runs<'_>,
    st: &S,
    stopped: bool,
    waiting: Option<&str>,
) -> Result<Value> {
    let w = db.writer();
    let now = clock.now_ms();
    let partial = stopped || waiting.is_some();
    runs.close(
        &w,
        if partial {
            RunStatus::Partial
        } else {
            RunStatus::Ok
        },
        now,
    )?;
    let detail = serde_json::to_value(st)?;
    if let Some(why) = waiting {
        wait_for_budget(&w, job_id, why)?;
    } else if !stopped {
        jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}

// ------------------------------------------------------------------------------------------ J2

/// Counters of an `extract_conv` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExtractStats {
    /// Conversations read.
    pub conversations: u64,
    /// Entity candidates written.
    pub entities: u64,
    /// Fact candidates written.
    pub facts: u64,
    /// Windows a model read.
    pub windows: u64,
    /// Conversations a model was asked about but that went the No-AI way.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// What readings left out (limits).
    pub warnings: u64,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the conversations that went without a model.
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

/// Run a claimed job `extract_conv` to its end.
///
/// Payload: `{}` — every resting conversation that has grown since it was last read;
/// `{"conversation": "conv_…"}` or `{"conversations": […]}` — exactly these.
///
/// The job leaves candidates (`entity_candidates`, `fact_candidates`); jobs `resolve_entities` and
/// `reconcile_facts` turn them into entities and facts. It ends `done`, or `waiting_budget` when the
/// budget refused a call (the conversation it could not ask about is read on the next run).
pub fn run_extract_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (job, mode) = {
        let w = db.writer();
        (jobs::get(&w, job_id)?, deps.mode(&w, STEP_EXTRACT)?)
    };
    let only = conversations_of(&job.payload);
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
    let (mut runs, total, gaz) = {
        let w = db.writer();
        let now = clock.now_ms();
        let total = match &only {
            Some(list) => list.len() as u64,
            None => done + store::due_count(&w, after.as_deref(), now)?,
        };
        let runs = Runs::open(
            &w,
            STEP_EXTRACT,
            job_id,
            mode,
            deps.ai,
            prompt::EXTRACT_VERSION,
            json!({"conversations": only.as_ref().map(Vec::len)}),
            now,
        )?;
        (runs, total, Gazetteer::load(&w)?)
    };
    let mut st = ExtractStats {
        run_id: Some(runs.main.clone()),
        ..ExtractStats::default()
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
            let w = db.writer();
            if jobs::status(&w, job_id)? != "running" {
                st.stopped = true;
                break 'rounds;
            }
            extract_conversation(&w, clock, deps, mode, &mut runs, &gaz, &conv, &mut st)?;
            if st.waiting_budget.is_some() {
                break 'rounds;
            }
            done += 1;
            after = Some(conv);
            jobs::checkpoint(
                &w,
                job_id,
                share(done, total),
                &json!({"done": done, "total": total, "unit": "conversations"}),
                &json!({"after": after, "done": done}),
                clock.now_ms(),
            )?;
        }
    }
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let waiting = st.waiting_budget.clone();
    end(
        db,
        clock,
        job_id,
        &runs,
        &st,
        st.stopped,
        waiting.as_deref(),
    )
}

/// Put the readings of the windows of one conversation together: the same entity named in two
/// windows is one draft, the same fact one fact.
fn join(readings: Vec<Reading>) -> Reading {
    let mut out = Reading::default();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for r in readings {
        let mut place: Vec<usize> = Vec::with_capacity(r.entities.len());
        for e in r.entities {
            let key = e.known_id.as_ref().map_or_else(
                || format!("n:{}:{}", e.kind, norm_name(&e.name)),
                |id| format!("id:{id}"),
            );
            let at = if let Some(i) = by_key.get(&key) {
                let have: &mut EntityDraft = &mut out.entities[*i];
                have.mentions += e.mentions;
                for ev in e.evidence {
                    if have.evidence.len() < 3 && !have.evidence.contains(&ev) {
                        have.evidence.push(ev);
                    }
                }
                for a in e
                    .aliases
                    .into_iter()
                    .chain((e.name != have.name).then_some(e.name))
                {
                    if have.aliases.len() < 8 && !have.aliases.contains(&a) {
                        have.aliases.push(a);
                    }
                }
                if have.description.is_none() {
                    have.description = e.description;
                }
                *i
            } else {
                out.entities.push(e);
                by_key.insert(key, out.entities.len() - 1);
                out.entities.len() - 1
            };
            place.push(at);
        }
        let remap = |x: Ref| match x {
            Ref::New(i) => place.get(i).map(|n| Ref::New(*n)),
            other => Some(other),
        };
        for mut f in r.facts {
            let Some(subject) = remap(f.subject.clone()) else {
                continue;
            };
            f.subject = subject;
            f.object = f.object.take().and_then(remap);
            let same = out.facts.iter_mut().find(|g| {
                g.subject == f.subject
                    && g.predicate == f.predicate
                    && g.negated == f.negated
                    && norm_text(&g.object_text) == norm_text(&f.object_text)
            });
            match same {
                Some(g) => {
                    for ev in f.evidence {
                        if g.evidence.len() < 3 && !g.evidence.contains(&ev) {
                            g.evidence.push(ev);
                        }
                    }
                    g.confidence = g.confidence.max(f.confidence);
                }
                None => out.facts.push(f),
            }
        }
        out.warnings.extend(r.warnings);
        out.carry_summary = r.carry_summary;
    }
    out
}

/// Read one conversation with a model, window by window (§2.7).
#[allow(clippy::too_many_arguments, reason = "the parts of one reading")]
fn model_read(
    w: &Connection,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    ai: &Ai<'_>,
    mode: Mode,
    runs: &mut Runs<'_>,
    conv: &ConvInfo,
    turns: &[Turn],
    known: &KnownList,
    st: &mut ExtractStats,
) -> Result<Asked<Reading>> {
    let ids: Vec<&str> = turns.iter().map(|t| t.id.as_str()).collect();
    // records without a space count as local_only until they are classified (04 §5, D-047)
    let records = SourceRecord::load(w, &ids, AiAccess::LocalOnly)?;
    let tokens: Vec<usize> = records.iter().map(|r| deps.tokens.count(&r.text)).collect();
    let limits = steps::limits(STEP_EXTRACT);
    let size = limits.map_or(6_000, |l| l.content(mode));
    let overlap = limits.map_or(600, |l| l.overlap(mode));
    let llm = deps.llm(w, clock, ai);
    let mut carry = String::new();
    let mut readings = Vec::new();
    for win in steps::windows(&tokens, us(size), us(overlap)) {
        let ctx = prompt::context(conv, known, &carry);
        let (asked, totals) = prompt::read_window(
            &llm,
            &ai.route,
            &records[win.start..win.end],
            &ctx,
            known,
            (Some(&runs.main), Some(runs.job_id)),
        )?;
        runs.main_totals.add(&totals);
        match asked {
            Asked::Done(parts) => {
                st.windows += 1;
                if let Some(last) = parts.last() {
                    carry.clone_from(&last.carry_summary);
                }
                readings.extend(parts);
            }
            Asked::NoAi(why) => return Ok(Asked::NoAi(why)),
            Asked::Wait(b) => return Ok(Asked::Wait(b)),
        }
    }
    Ok(Asked::Done(join(readings)))
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of one unit of the job"
)]
fn extract_conversation(
    w: &Connection,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    mode: Option<Mode>,
    runs: &mut Runs<'_>,
    gaz: &Gazetteer,
    conv_id: &str,
    st: &mut ExtractStats,
) -> Result<()> {
    let Some(conv) = store::conv(w, conv_id)? else {
        return Ok(());
    };
    let turns = store::turns(w, conv_id)?;
    if turns.is_empty() {
        store::mark_scanned(w, conv_id, &runs.main, clock.now_ms())?;
        st.conversations += 1;
        return Ok(());
    }
    let project = conv.project.as_deref().map(|name| Project {
        name,
        path: conv.project_path.as_deref(),
        entity: conv.project_entity.as_deref(),
    });
    let by_rules = rules::read(&turns, gaz, project.as_ref());
    let mut by_model = None;
    if let (Some(mode), Some(ai)) = (mode, deps.ai) {
        // the known names of this conversation, as the gazetteer found them (§5.1)
        let hits: Vec<&Known> = by_rules
            .entities
            .iter()
            .filter_map(|e| e.known_id.as_deref().and_then(|id| gaz.get(id)))
            .collect();
        let known = KnownList::of(&hits);
        match model_read(w, clock, deps, ai, mode, runs, &conv, &turns, &known, st)? {
            Asked::Done(r) => by_model = Some(r),
            Asked::Wait(why) => {
                st.waiting_budget = Some(why.to_string());
                return Ok(());
            }
            Asked::NoAi(why) => {
                tracing::info!(event = "facts.fallback", conversation = conv_id, reason = %why);
                st.fallbacks += 1;
                st.fallback_reason = Some(clip(&why, 300));
            }
        }
    }
    let now = clock.now_ms();
    let (reading, by, run) = match by_model {
        Some(r) => (r, "llm", runs.main.clone()),
        None => (by_rules, "rule", runs.without_model(w, now)?),
    };
    let tx = w.unchecked_transaction()?;
    store::drop_pending(&tx, conv_id, now)?;
    let user = store::user_entity(&tx, now)?;
    let mut ecd: Vec<String> = Vec::with_capacity(reading.entities.len());
    for d in &reading.entities {
        ecd.push(store::add_entity_candidate(&tx, conv_id, d, by, &run, now)?);
    }
    let refs = |r: &Ref| match r {
        Ref::User => Some(user.clone()),
        Ref::Known(id) => Some(id.clone()),
        Ref::New(i) => ecd.get(*i).cloned(),
    };
    let mut facts = 0u64;
    for f in &reading.facts {
        facts +=
            u64::from(store::add_fact_candidate(&tx, conv_id, f, &refs, by, &run, now)?.is_some());
    }
    store::mark_scanned(&tx, conv_id, &run, now)?;
    tx.commit()?;
    for warning in &reading.warnings {
        tracing::info!(event = "facts.left_out", conversation = conv_id, what = %warning);
    }
    st.conversations += 1;
    st.entities += ecd.len() as u64;
    st.facts += facts;
    st.warnings += reading.warnings.len() as u64;
    runs.count(&run, 1, ecd.len() as u64 + facts);
    Ok(())
}

// ------------------------------------------------------------------------------------------ J3

/// Counters of a `resolve_entities` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ResolveStats {
    /// Candidates decided.
    pub candidates: u64,
    /// Of them: an entity that was known (by id, name or alias).
    pub known: u64,
    /// New entities.
    pub created: u64,
    /// Merged into an existing entity without asking.
    pub merged_auto: u64,
    /// Merged because a model said "same".
    pub merged_llm: u64,
    /// A model said "different".
    pub distinct: u64,
    /// Questions put into the Inbox.
    pub asked: u64,
    /// Pairs a model was asked about but that went to the Inbox instead.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the candidates decided without a model.
    pub no_ai_run_id: Option<String>,
}

fn known_of(conn: &Connection, id: &str) -> Result<Option<Known>> {
    Ok(conn
        .query_row(
            "SELECT id, name, type, aliases, coalesce(description, summary), created_by FROM entities WHERE id = ?1",
            [id],
            |r| {
                let aliases: String = r.get(3)?;
                let by: String = r.get(5)?;
                Ok(Known {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: r.get(2)?,
                    aliases: serde_json::from_str(&aliases).unwrap_or_default(),
                    description: r.get(4)?,
                    by_user: by == "user",
                })
            },
        )
        .optional()?)
}

/// Note a reading at an entity that exists: its spellings and the places it was named.
fn attach(
    conn: &Connection,
    gaz: &mut Gazetteer,
    entity_id: &str,
    d: &EntityDraft,
    now: i64,
) -> Result<()> {
    for a in d.aliases.iter().chain(std::iter::once(&d.name)) {
        store::add_alias(conn, entity_id, a, "extracted", now)?;
    }
    store::add_entity_evidence(conn, entity_id, &d.evidence, now)?;
    if let Some(k) = known_of(conn, entity_id)? {
        gaz.add(&k);
    }
    Ok(())
}

/// A new entity from a reading.
fn create(conn: &Connection, c: &EntityCandidate, run: &str, now: i64) -> Result<String> {
    let d = &c.draft;
    let id = store::create_entity(
        conn,
        &d.name,
        &d.kind,
        d.description.as_deref(),
        "ai",
        Some(run),
        now,
    )?;
    for a in &d.aliases {
        store::add_alias(conn, &id, a, "extracted", now)?;
    }
    store::add_entity_evidence(conn, &id, &d.evidence, now)?;
    // the project of the conversation gets its entity (03: projects.entity_id)
    if d.kind == "project" {
        if let Some(conv) = &c.conversation_id {
            conn.execute(
                "UPDATE projects SET entity_id = ?1 WHERE entity_id IS NULL AND lower(name) = lower(?2) \
                   AND id = (SELECT project_id FROM conversations WHERE id = ?3)",
                params![id, d.name, conv],
            )?;
        }
    }
    Ok(id)
}

/// The name of an entity becomes the one a model calls canonical; the old name stays as an alias.
/// A name a person set is not touched.
fn rename(conn: &Connection, id: &str, canonical: &str, now: i64) -> Result<()> {
    let canonical = canonical.trim();
    let name: String = conn.query_row("SELECT name FROM entities WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    if canonical.is_empty()
        || store::fp_norm(&name) == store::fp_norm(canonical)
        || store::human_touched(conn, "entity", id)?
    {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM entity_aliases WHERE entity_id = ?1 AND alias_norm = ?2",
        params![id, store::fp_norm(canonical)],
    )?;
    conn.execute(
        "UPDATE entities SET name = ?2, name_norm = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, canonical, store::fp_norm(canonical), now],
    )?;
    store::add_alias(conn, id, &name, "extracted", now)?;
    store::refresh_aliases(conn, id, now)
}

/// A pair that waits for a model's word.
struct Ask {
    candidate: EntityCandidate,
    best: Match,
    single_name: bool,
}

fn spec_kind(kind: &str) -> &str {
    if kind == "company" {
        "organization"
    } else {
        kind
    }
}

struct Resolver<'a, 'r> {
    conn: &'a Connection,
    clock: &'a dyn Clock,
    deps: &'a Deps<'a>,
    runs: &'a mut Runs<'r>,
    gaz: &'a mut Gazetteer,
    st: &'a mut ResolveStats,
}

impl Resolver<'_, '_> {
    fn decided(
        &mut self,
        c: &EntityCandidate,
        status: &str,
        entity: &str,
        score: Option<f64>,
        run: &str,
        new: bool,
    ) -> Result<()> {
        store::decide_entity(
            self.conn,
            &c.id,
            status,
            Some(entity),
            score,
            run,
            self.clock.now_ms(),
        )?;
        self.st.candidates += 1;
        self.runs.count(run, 1, u64::from(new));
        Ok(())
    }

    fn add_new(&mut self, c: &EntityCandidate, run: &str) -> Result<String> {
        let now = self.clock.now_ms();
        let id = create(self.conn, c, run, now)?;
        if let Some(k) = known_of(self.conn, &id)? {
            self.gaz.add(&k);
        }
        Ok(id)
    }

    /// The candidate becomes an entity of its own and is merged into `kept` at once: the merge is a
    /// row that can be undone, and undoing it gives the name back its own entity.
    fn merge_into(
        &mut self,
        c: &EntityCandidate,
        kept: &str,
        score: f64,
        method: &str,
        run: &str,
    ) -> Result<()> {
        let now = self.clock.now_ms();
        let tx = self.conn.unchecked_transaction()?;
        let id = create(&tx, c, run, now)?;
        resolve::merge(&tx, kept, &id, Some(score), method, Some(run), now)?;
        tx.commit()?;
        if let Some(k) = known_of(self.conn, kept)? {
            self.gaz.add(&k);
        }
        self.decided(c, "merged", kept, Some(score), run, false)
    }

    fn ask_person(
        &mut self,
        c: &EntityCandidate,
        best: &Match,
        single_name: bool,
        run: &str,
    ) -> Result<()> {
        let now = self.clock.now_ms();
        let id = self.add_new(c, run)?;
        let why = if single_name {
            "only one name matches"
        } else {
            "the names are close, but not close enough to merge without asking"
        };
        resolve::ask_person(
            self.conn,
            &id,
            &best.entity.id,
            best.scores.score(),
            why,
            now,
        )?;
        self.st.asked += 1;
        self.st.created += 1;
        self.decided(c, "asked", &id, Some(best.scores.score()), run, true)
    }

    /// Decide one candidate; `Some`: a model has to be asked first.
    fn one(&mut self, c: EntityCandidate, with_model: bool) -> Result<Option<Ask>> {
        let now = self.clock.now_ms();
        let d = &c.draft;
        let run = self.runs.without_model(self.conn, now)?;
        // an entity the reading knew, or one known under this very name
        let known = match d.known_id.as_deref() {
            Some(id) => store::resolve_ref(self.conn, id)?.ok().flatten(),
            None => None,
        }
        .or_else(|| self.gaz.find(&norm_text(&d.name)).map(|k| k.id.clone()));
        if let Some(id) = known {
            attach(self.conn, self.gaz, &id, d, now)?;
            self.st.known += 1;
            self.decided(&c, "known", &id, None, &run, false)?;
            return Ok(None);
        }
        let projects: Vec<String> = match &c.conversation_id {
            Some(conv) => self
                .conn
                .query_row(
                    "SELECT project_id FROM conversations WHERE id = ?1",
                    [conv],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten()
                .into_iter()
                .collect(),
            None => Vec::new(),
        };
        let mut context = d.name.clone();
        if let Some(desc) = &d.description {
            context.push_str(". ");
            context.push_str(desc);
        }
        for s in store::context_sentences(self.conn, &d.evidence, 2)? {
            context.push_str(". ");
            context.push_str(&s);
        }
        let matches = resolve::candidates(
            self.conn,
            self.gaz,
            &NewName {
                name: &d.name,
                kind: &d.kind,
                aliases: &d.aliases,
                projects: &projects,
                context: &context,
            },
            self.deps.local_embedder(),
        )?;
        let pick = |want: Decision| matches.iter().find(|m| m.decision == want).cloned();
        if let Some(best) = pick(Decision::Auto) {
            self.st.merged_auto += 1;
            self.merge_into(&c, &best.entity.id, best.scores.score(), "auto", &run)?;
            return Ok(None);
        }
        if let Some(best) = pick(Decision::Ask) {
            let single_name = resolve::single_name_person(
                &d.kind,
                &best.entity.kind,
                &norm_name(&d.name),
                &norm_name(&best.entity.name),
            );
            if with_model {
                return Ok(Some(Ask {
                    candidate: c,
                    best,
                    single_name,
                }));
            }
            self.ask_person(&c, &best, single_name, &run)?;
            return Ok(None);
        }
        let id = self.add_new(&c, &run)?;
        self.st.created += 1;
        self.decided(
            &c,
            "created",
            &id,
            matches.first().map(|m| m.scores.score()),
            &run,
            true,
        )?;
        Ok(None)
    }

    fn side_of_candidate(&self, c: &EntityCandidate) -> Result<Side> {
        Ok(Side {
            name: c.draft.name.clone(),
            kind: spec_kind(&c.draft.kind).to_string(),
            aliases: c.draft.aliases.clone(),
            description: c.draft.description.clone(),
            context: store::context_sentences(self.conn, &c.draft.evidence, 3)?,
        })
    }

    fn side_of_entity(&self, k: &Known) -> Result<(Side, Vec<String>)> {
        let ev = store::entity_evidence(self.conn, &k.id, 3)?;
        Ok((
            Side {
                name: k.name.clone(),
                kind: spec_kind(&k.kind).to_string(),
                aliases: k.aliases.clone(),
                description: k.description.clone(),
                context: store::context_sentences(self.conn, &ev, 3)?,
            },
            ev.into_iter().map(|e| e.record_id).collect(),
        ))
    }

    /// Ask a model about the waiting pairs and carry out what it says (§6.3). `false`: the budget
    /// refused; the candidates stay pending.
    fn flush(&mut self, asks: &mut Vec<Ask>, ai: &Ai<'_>) -> Result<bool> {
        if asks.is_empty() {
            return Ok(true);
        }
        let mut pairs = Vec::with_capacity(asks.len());
        for a in asks.iter() {
            let (b, mut records) = self.side_of_entity(&a.best.entity)?;
            records.extend(
                a.candidate
                    .draft
                    .evidence
                    .iter()
                    .map(|e| e.record_id.clone()),
            );
            pairs.push((
                self.side_of_candidate(&a.candidate)?,
                b,
                store::access_of(self.conn, &records)?,
            ));
        }
        let llm = self.deps.llm(self.conn, self.clock, ai);
        let (asked, totals) = prompt::confirm_entities(
            &llm,
            &ai.route,
            &pairs,
            (Some(&self.runs.main), Some(self.runs.job_id)),
        )?;
        self.runs.main_totals.add(&totals);
        let waiting: Vec<Ask> = std::mem::take(asks);
        let verdicts: Vec<Option<ErVerdict>> = match asked {
            Asked::Wait(why) => {
                self.st.waiting_budget = Some(why.to_string());
                return Ok(false);
            }
            Asked::NoAi(why) => {
                tracing::info!(event = "facts.er_fallback", reason = %why);
                self.st.fallbacks += waiting.len() as u64;
                self.st.fallback_reason = Some(clip(&why, 300));
                waiting.iter().map(|_| None).collect()
            }
            Asked::Done(v) => v.into_iter().map(Some).collect(),
        };
        for (a, verdict) in waiting.iter().zip(verdicts) {
            let now = self.clock.now_ms();
            let main = self.runs.main.clone();
            let score = a.best.scores.score();
            match verdict {
                Some(v) if v.verdict == "same" && v.confidence >= resolve::VERDICT_MIN => {
                    self.st.merged_llm += 1;
                    self.merge_into(&a.candidate, &a.best.entity.id, score, "llm", &main)?;
                    if let Some(name) = &v.canonical_name {
                        rename(self.conn, &a.best.entity.id, name, now)?;
                        if let Some(k) = known_of(self.conn, &a.best.entity.id)? {
                            self.gaz.add(&k);
                        }
                    }
                }
                Some(v) if v.verdict == "different" && v.confidence >= resolve::VERDICT_MIN => {
                    let id = self.add_new(&a.candidate, &main)?;
                    resolve::mark_machine_distinct(
                        self.conn,
                        &id,
                        &a.best.entity.id,
                        v.confidence,
                        &v.reason,
                        Some(&main),
                        now,
                    )?;
                    self.st.distinct += 1;
                    self.st.created += 1;
                    self.decided(&a.candidate, "created", &id, Some(score), &main, true)?;
                }
                Some(_) => self.ask_person(&a.candidate, &a.best, a.single_name, &main)?,
                None => {
                    let run = self.runs.without_model(self.conn, now)?;
                    self.ask_person(&a.candidate, &a.best, a.single_name, &run)?;
                }
            }
        }
        Ok(true)
    }
}

/// Run a claimed job `resolve_entities` to its end: every pending entity candidate becomes a known
/// entity, a new one, a merge, or a question (§6.1). Payload `{}`.
#[allow(
    clippy::too_many_lines,
    reason = "the loop of one job with its checkpoints"
)]
pub fn run_resolve_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (job, mode) = {
        let w = db.writer();
        (jobs::get(&w, job_id)?, deps.mode(&w, STEP_RESOLVE)?)
    };
    let mut done: u64 = job
        .checkpoint
        .get("done")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let (mut runs, ids, mut gaz) = {
        let w = db.writer();
        let ids = store::pending_entities(&w)?;
        let runs = Runs::open(
            &w,
            STEP_RESOLVE,
            job_id,
            mode,
            deps.ai,
            prompt::ER_VERSION,
            json!({"candidates": ids.len()}),
            clock.now_ms(),
        )?;
        (runs, ids, Gazetteer::load(&w)?)
    };
    let total = done + ids.len() as u64;
    let batch = steps::limits(STEP_RESOLVE)
        .zip(mode)
        .map_or(1, |(l, m)| us(l.batch(m).max(1)));
    let mut st = ResolveStats {
        run_id: Some(runs.main.clone()),
        ..ResolveStats::default()
    };
    let mut asks: Vec<Ask> = Vec::new();
    for id in ids {
        let w = db.writer();
        if jobs::status(&w, job_id)? != "running" {
            st.stopped = true;
            break;
        }
        let Some(c) = store::entity_candidate(&w, &id)? else {
            continue;
        };
        let mut r = Resolver {
            conn: &w,
            clock,
            deps,
            runs: &mut runs,
            gaz: &mut gaz,
            st: &mut st,
        };
        // a name that waits for a model's word is decided before the same name is looked at again
        let name = norm_name(&c.draft.name);
        if let (Some(ai), true) = (
            deps.ai,
            asks.iter()
                .any(|a| norm_name(&a.candidate.draft.name) == name),
        ) {
            if !r.flush(&mut asks, ai)? {
                break;
            }
        }
        if let Some(ask) = r.one(c, mode.is_some())? {
            asks.push(ask);
            if let (Some(ai), true) = (deps.ai, asks.len() >= batch) {
                if !r.flush(&mut asks, ai)? {
                    break;
                }
            }
        }
        done += 1;
        jobs::checkpoint(
            &w,
            job_id,
            share(done, total),
            &json!({"done": done, "total": total, "unit": "entities"}),
            &json!({"done": done}),
            clock.now_ms(),
        )?;
    }
    if let (Some(ai), false, None) = (deps.ai, st.stopped, st.waiting_budget.as_ref()) {
        let w = db.writer();
        let mut r = Resolver {
            conn: &w,
            clock,
            deps,
            runs: &mut runs,
            gaz: &mut gaz,
            st: &mut st,
        };
        r.flush(&mut asks, ai)?;
    }
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let waiting = st.waiting_budget.clone();
    end(
        db,
        clock,
        job_id,
        &runs,
        &st,
        st.stopped,
        waiting.as_deref(),
    )
}

// ------------------------------------------------------------------------------------------ J4

/// Counters of a `reconcile_facts` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ReconcileStats {
    /// Candidates decided.
    pub candidates: u64,
    /// New facts (all kinds).
    pub created: u64,
    /// Of them: stored as a detail of an older fact.
    pub refinements: u64,
    /// Of them: replaced an older fact.
    pub superseded: u64,
    /// Of them: stored next to an older fact of another time.
    pub history: u64,
    /// Of them: stored as `disputed` (a question is in the Inbox unless the old fact was a quote).
    pub disputed: u64,
    /// Of them: stored as `retracted` (the judge found the new one wrong).
    pub retracted: u64,
    /// Candidates that said what was known.
    pub duplicates: u64,
    /// Candidates dropped (their entity is gone, the fact was retracted before).
    pub dropped: u64,
    /// Candidates whose entities are not resolved yet; they stay pending.
    pub waiting_entities: u64,
    /// Pairs the judge looked at.
    pub judged: u64,
    /// Candidates the judge was asked about but that went the No-AI way.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the candidates decided without a model.
    pub no_ai_run_id: Option<String>,
}

fn note(st: &mut ReconcileStats, how: &str) {
    st.created += 1;
    match how {
        "refinement" => st.refinements += 1,
        "supersedes" => st.superseded += 1,
        "history" => st.history += 1,
        "disputed" => st.disputed += 1,
        "retracted" => st.retracted += 1,
        _ => {}
    }
}

/// Reconcile one candidate. `false`: the budget refused; the candidate stays pending.
#[allow(
    clippy::too_many_lines,
    reason = "one unit of the job: resolve, compare, ask, store"
)]
fn reconcile_one(
    w: &Connection,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    mode: Option<Mode>,
    runs: &mut Runs<'_>,
    c: &FactCandidate,
    st: &mut ReconcileStats,
) -> Result<bool> {
    let now = clock.now_ms();
    let rule_run = runs.without_model(w, now)?;
    let subject = match store::resolve_ref(w, &c.subject_ref)? {
        Ok(Some(id)) => id,
        Ok(None) => {
            st.waiting_entities += 1;
            return Ok(true);
        }
        Err(why) => {
            store::decide_fact(w, &c.id, "dropped", why, None, &rule_run, now)?;
            st.candidates += 1;
            st.dropped += 1;
            return Ok(true);
        }
    };
    let object = match &c.object_ref {
        None => None,
        Some(r) => match store::resolve_ref(w, r)? {
            Ok(Some(id)) => Some(id),
            Ok(None) => {
                st.waiting_entities += 1;
                return Ok(true);
            }
            // the fact still stands with its object as text
            Err(_) => None,
        },
    };
    let resolved = Resolved {
        candidate: c,
        subject: &subject,
        object_entity: object.as_deref(),
    };
    let tx = w.unchecked_transaction()?;
    let mut run = rule_run.clone();
    let mut outcome = reconcile::reconcile(&tx, &resolved, mode.is_some(), &rule_run, now)?;
    if let (Outcome::NeedsJudge(olds), Some(mode), Some(ai)) = (&outcome, mode, deps.ai) {
        let olds = olds.clone();
        let size = us(steps::limits(STEP_RECONCILE).map_or(8, |l| l.batch(mode).max(1)));
        let mut judgements = Vec::with_capacity(olds.len());
        let mut failed: Option<String> = None;
        let llm = deps.llm(&tx, clock, ai);
        for chunk in olds.chunks(size) {
            let mut pairs = Vec::with_capacity(chunk.len());
            for g in chunk {
                let mut records = store::evidence_records(&tx, "fact", &g.id)?;
                records.extend(c.draft.evidence.iter().map(|e| e.record_id.clone()));
                pairs.push((
                    reconcile::judge_text(&tx, &resolved, g)?,
                    store::access_of(&tx, &records)?,
                ));
            }
            let (asked, totals) = prompt::judge_facts(
                &llm,
                &ai.route,
                &pairs,
                (Some(&runs.main), Some(runs.job_id)),
            )?;
            runs.main_totals.add(&totals);
            match asked {
                Asked::Done(j) => judgements.extend(j),
                Asked::Wait(why) => {
                    st.waiting_budget = Some(why.to_string());
                    return Ok(false);
                }
                Asked::NoAi(why) => {
                    failed = Some(why);
                    break;
                }
            }
        }
        if let Some(why) = failed {
            tracing::info!(event = "facts.judge_fallback", candidate = %c.id, reason = %why);
            st.fallbacks += 1;
            st.fallback_reason = Some(clip(&why, 300));
            outcome = reconcile::reconcile(&tx, &resolved, false, &rule_run, now)?;
        } else {
            st.judged += judgements.len() as u64;
            run.clone_from(&runs.main);
            outcome = reconcile::apply_judgements(&tx, &resolved, &olds, &judgements, &run, now)?;
        }
    }
    let new = match &outcome {
        Outcome::Created(id, how) => {
            store::decide_fact(&tx, &c.id, "created", how, Some(id), &run, now)?;
            note(st, how);
            true
        }
        Outcome::Duplicate(id) => {
            store::decide_fact(&tx, &c.id, "duplicate", "duplicate", Some(id), &run, now)?;
            st.duplicates += 1;
            false
        }
        Outcome::Dropped(why) => {
            store::decide_fact(&tx, &c.id, "dropped", why, None, &run, now)?;
            st.dropped += 1;
            false
        }
        // no model to ask after all: cannot happen, the second pass above runs without a judge
        Outcome::NeedsJudge(_) => false,
    };
    tx.commit()?;
    st.candidates += 1;
    runs.count(&run, 1, u64::from(new));
    Ok(true)
}

/// Run a claimed job `reconcile_facts` to its end: every pending fact candidate whose entities are
/// resolved becomes a fact, joins one, or is dropped (§7.2); contradictions no rule settles go to the
/// judge (§7.3) or, without a model, to the Inbox. Payload `{}`.
pub fn run_reconcile_job(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    deps: &Deps<'_>,
) -> Result<Value> {
    let (job, mode) = {
        let w = db.writer();
        (jobs::get(&w, job_id)?, deps.mode(&w, STEP_RECONCILE)?)
    };
    let mut done: u64 = job
        .checkpoint
        .get("done")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let (mut runs, ids) = {
        let w = db.writer();
        let ids = store::pending_facts(&w)?;
        let runs = Runs::open(
            &w,
            STEP_RECONCILE,
            job_id,
            mode,
            deps.ai,
            prompt::JUDGE_VERSION,
            json!({"candidates": ids.len()}),
            clock.now_ms(),
        )?;
        (runs, ids)
    };
    let total = done + ids.len() as u64;
    let mut st = ReconcileStats {
        run_id: Some(runs.main.clone()),
        ..ReconcileStats::default()
    };
    for id in ids {
        let w = db.writer();
        if jobs::status(&w, job_id)? != "running" {
            st.stopped = true;
            break;
        }
        let Some(c) = store::fact_candidate(&w, &id)? else {
            continue;
        };
        if !reconcile_one(&w, clock, deps, mode, &mut runs, &c, &mut st)? {
            break;
        }
        done += 1;
        jobs::checkpoint(
            &w,
            job_id,
            share(done, total),
            &json!({"done": done, "total": total, "unit": "facts"}),
            &json!({"done": done}),
            clock.now_ms(),
        )?;
    }
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let waiting = st.waiting_budget.clone();
    end(
        db,
        clock,
        job_id,
        &runs,
        &st,
        st.stopped,
        waiting.as_deref(),
    )
}
