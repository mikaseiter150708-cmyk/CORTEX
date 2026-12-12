//! The two jobs of step 5.9: `extract_directions` (J8) and `detect_outcomes` (J9).
//!
//! Both work through resting conversations one at a time, write a checkpoint after each, and look at
//! the job's status in between: a paused or cancelled job stops where it is and continues from its
//! checkpoint. Every run opens its row in `derivation_runs`; when a run with a model has to fall
//! back to the word lists for a unit, those objects get a second row with mode `no_ai`.
//!
//! An outcome is sealed without asking only when a model is at least 0.8 sure and the direction is
//! not the person's own row; between 0.6 and 0.8 — and always without a model — the person is asked
//! "Did this idea work out?" (05 §13.4).

use super::extract::{self, Drafts, Extracted};
use super::predict;
use super::signals::{self, select, Selection};
use super::store::{
    self, DeadEndDraft, DirectionDraft, Open, OutcomeDraft, Recorded, Written, OUTCOME_ASK,
    OUTCOME_AUTO, OUTCOME_COSINE,
};
use super::{AGENT, LEXICON_CONFIDENCE, LEXICON_VERSION, STEP_DIRECTIONS, STEP_OUTCOMES};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::RunStatus;
use crate::ledger::Ledger;
use crate::lessons::signals::{Speaker, Turn};
use crate::lessons::store::{conversation, load_turns, Conv};
use crate::lessons::text::{char_slice, clip};
use crate::lessons::Deps;
use crate::prefs::plumbing::{self, Evidence, Loop, Runs, Similarity};
use crate::Result;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Most open directions a record is compared with in one pre-check (J9).
pub const MAX_MATCHES: usize = 5;
/// Most open directions read for a conversation's place.
pub const MAX_OPEN: usize = 200;

/// Counters of an `extract_directions` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DirectionStats {
    /// Conversations looked at.
    pub conversations: u64,
    /// Of those, selected by the signals of §13.1.
    pub selected: u64,
    /// Directions written.
    pub directions: u64,
    /// Dead ends written.
    pub dead_ends: u64,
    /// Drafts that joined a row that already said the same.
    pub joined: u64,
    /// Outcomes sealed.
    pub outcomes: u64,
    /// "Did this idea work out?" cards written.
    pub asked: u64,
    /// "Add a check date?" cards written (spec 24 §4.2).
    pub check_dates: u64,
    /// Objects dropped (no checked quote, no reason, deleted by the person, too unsure).
    pub dropped: u64,
    /// Conversations a model was asked about but that went the word lists' way.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the units that went without a model.
    pub no_ai_run_id: Option<String>,
}

/// Counters of a `detect_outcomes` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct OutcomeStats {
    /// Conversations looked at.
    pub conversations: u64,
    /// User records with an outcome phrase, or classified as decision or fact.
    pub records: u64,
    /// Of those, close to an open direction.
    pub matched: u64,
    /// Outcomes sealed.
    pub outcomes: u64,
    /// "Did this idea work out?" cards written.
    pub asked: u64,
    /// Outcomes of an answer not used (too unsure, direction no longer open).
    pub dropped: u64,
    /// Records a model was asked about but that went without one.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the units that went without a model.
    pub no_ai_run_id: Option<String>,
}

/// What became of one outcome draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settled {
    Sealed,
    Asked,
    Nothing,
}

/// Decide about an outcome (05 §13.4): seal it, ask the person, or leave it.
fn settle(
    tx: &Connection,
    ledger: &Ledger<'_>,
    d: &OutcomeDraft,
    run: &str,
    now: i64,
) -> Result<Settled> {
    let open: bool = tx
        .prepare_cached("SELECT 1 FROM directions WHERE id = ?1 AND status = 'open'")?
        .exists([&d.direction_id])?;
    let Some(first) = d.evidence.first().filter(|_| open) else {
        return Ok(Settled::Nothing);
    };
    // spec 24 §5, the J9 exception: a hypothesis with a check date never gets an automatic
    // outcome, however sure the model is; the person is asked "Did it hold?"
    if predict::committed(tx, &d.direction_id)? {
        if d.confidence < OUTCOME_ASK {
            return Ok(Settled::Nothing);
        }
        let card = predict::ask_early(
            tx,
            &d.direction_id,
            first,
            Some(&d.result),
            Some(d.confidence),
            now,
        )?;
        return Ok(if card.is_some() {
            Settled::Asked
        } else {
            Settled::Nothing
        });
    }
    let human = store::direction_is_human(tx, &d.direction_id)?;
    if d.confidence >= OUTCOME_AUTO && !human {
        return Ok(
            match store::record_outcome(tx, ledger, d, "ai", AGENT, Some(run), now)? {
                Recorded::Sealed { .. } => Settled::Sealed,
                Recorded::Skipped { .. } => Settled::Nothing,
            },
        );
    }
    if d.confidence >= OUTCOME_ASK {
        let card = store::ask_outcome(
            tx,
            &d.direction_id,
            first,
            Some(&d.result),
            Some(d.confidence),
            now,
        )?;
        return Ok(if card.is_some() {
            Settled::Asked
        } else {
            Settled::Nothing
        });
    }
    Ok(Settled::Nothing)
}

/// Cosines between questions and the replies that could answer them, if an embedder runs here.
fn question_cosines(sim: &Similarity<'_>, turns: &[Turn]) -> BTreeMap<(usize, usize), f32> {
    let mut out = BTreeMap::new();
    if !sim.by_meaning() {
        return out;
    }
    let pairs = signals::answer_pairs(turns);
    let mut by_question: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (q, a) in pairs {
        by_question.entry(q).or_default().push(a);
    }
    for (q, replies) in by_question {
        let texts: Vec<String> = replies.iter().map(|a| turns[*a].text.clone()).collect();
        for (a, c) in replies.iter().zip(sim.to_each(&turns[q].text, &texts)) {
            out.insert((q, *a), c);
        }
    }
    out
}

/// What the word lists found, as drafts (05 §2.2): the person's sentence as it stands, confidence
/// 0.35. A dead end only with a visible reason.
fn lexicon_drafts(turns: &[Turn], sel: &Selection) -> (Vec<DirectionDraft>, Vec<DeadEndDraft>) {
    let ev = |turn: usize, span: (usize, usize)| {
        vec![Evidence {
            record_id: turns[turn].id.clone(),
            quote_start: span.0,
            quote_end: span.1,
        }]
    };
    let directions = sel
        .directions
        .iter()
        .map(|d| DirectionDraft {
            statement: char_slice(&turns[d.turn].text, d.sentence.0, d.sentence.1),
            kind: d.kind.to_string(),
            author: "human".to_string(),
            known: None,
            confidence: LEXICON_CONFIDENCE,
            evidence: ev(d.turn, d.sentence),
        })
        .collect();
    let dead_ends = sel
        .dead_ends
        .iter()
        .filter_map(|d| {
            Some(DeadEndDraft {
                statement: d.statement.clone(),
                reason: d.reason.clone()?,
                kind: d.kind.to_string(),
                direction_id: None,
                confidence: LEXICON_CONFIDENCE,
                evidence: ev(d.turn, d.sentence),
            })
        })
        .collect();
    (directions, dead_ends)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the drafts of one conversation with the job's context"
)]
fn store_drafts(
    tx: &Connection,
    ledger: &Ledger<'_>,
    sim: &Similarity<'_>,
    convo: &Conv,
    drafts: &Drafts,
    run: &str,
    now: i64,
    st: &mut DirectionStats,
) -> Result<u64> {
    let mut written = 0;
    for d in &drafts.directions {
        let w = store::write_direction(tx, sim, convo, d, AGENT, run, now)?;
        match &w {
            Written::Created { .. } => {
                st.directions += 1;
                written += 1;
            }
            Written::Joined { .. } => st.joined += 1,
            Written::Dropped { .. } => st.dropped += 1,
        }
        // a hypothesis with a time reference: "Add a check date?" (spec 24 §4.2) — only a card,
        // nothing is committed without the person's answer
        if let (Some(id), "hypothesis", Some(e)) = (w.id(), d.kind.as_str(), d.evidence.first()) {
            if predict::suggest(tx, &ledger.tz, id, e, now)?.is_some() {
                st.check_dates += 1;
            }
        }
    }
    for d in &drafts.dead_ends {
        match store::write_dead_end(tx, sim, convo, d, AGENT, run, now)? {
            Written::Created { .. } => {
                st.dead_ends += 1;
                written += 1;
                // a dead end that ends a known direction drops it (§13.4)
                if let Some(direction) = &d.direction_id {
                    let outcome = OutcomeDraft {
                        direction_id: direction.clone(),
                        result: "dropped".to_string(),
                        summary: d.reason.clone(),
                        confidence: d.confidence,
                        evidence: d.evidence.clone(),
                    };
                    match settle(tx, ledger, &outcome, run, now)? {
                        Settled::Sealed => {
                            st.outcomes += 1;
                            written += 1;
                        }
                        Settled::Asked => st.asked += 1,
                        Settled::Nothing => {}
                    }
                }
            }
            Written::Joined { .. } => st.joined += 1,
            Written::Dropped { .. } => st.dropped += 1,
        }
    }
    for o in &drafts.outcomes {
        match settle(tx, ledger, o, run, now)? {
            Settled::Sealed => {
                st.outcomes += 1;
                written += 1;
            }
            Settled::Asked => st.asked += 1,
            Settled::Nothing => st.dropped += 1,
        }
    }
    Ok(written)
}

/// One conversation of J8. `false`: the budget refused, nothing was decided.
fn directions_of(
    db: &Db,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    with_model: bool,
    runs: &mut Runs<'_>,
    conversation_id: &str,
    st: &mut DirectionStats,
) -> Result<bool> {
    let w = db.writer();
    let Some(convo) = conversation(&w, conversation_id)? else {
        return Ok(true);
    };
    let turns = load_turns(&w, conversation_id)?;
    st.conversations += 1;
    let main = runs.main.clone();
    runs.count(&main, 1, 0);
    let sim = Similarity::new(plumbing::local_embedder(deps));
    let cosines = question_cosines(&sim, &turns);
    let cos = |i: usize, j: usize| cosines.get(&(i, j)).copied();
    let sel = select(&turns, if sim.by_meaning() { Some(&cos) } else { None });
    let known = store::open_in(&w, &convo, extract::MAX_KNOWN)?;
    if sel.selected(!known.is_empty()) {
        st.selected += 1;
        let mut by_model = None;
        if let (true, Some(ai)) = (with_model, deps.ai) {
            let llm = plumbing::llm(deps, &w, clock, ai);
            let (result, totals) = extract::extract(
                &llm,
                &ai.route,
                STEP_DIRECTIONS,
                &turns,
                &known,
                (convo.project.as_deref(), convo.space.as_deref()),
                (Some(&main), Some(runs.job_id())),
            )?;
            runs.main_totals.add(&totals);
            match result {
                Extracted::Wait(why) => {
                    st.waiting_budget = Some(why.to_string());
                    return Ok(false);
                }
                Extracted::NoAi(why) => {
                    tracing::info!(event = "directions.fallback", conversation = conversation_id, reason = %why);
                    st.fallbacks += 1;
                    st.fallback_reason = Some(clip(&why, 300));
                }
                Extracted::Found(drafts) => {
                    st.dropped += drafts.dropped;
                    by_model = Some(drafts);
                }
            }
        }
        let now = clock.now_ms();
        let tx = Transaction::new_unchecked(&w, TransactionBehavior::Immediate)?;
        let ledger = Ledger::load(&tx, clock)?;
        let (drafts, run) = if let Some(drafts) = by_model {
            (drafts, main.clone())
        } else {
            let (directions, dead_ends) = lexicon_drafts(&turns, &sel);
            (
                Drafts {
                    directions,
                    dead_ends,
                    ..Drafts::default()
                },
                runs.without_model(&tx, now)?,
            )
        };
        let written = store_drafts(&tx, &ledger, &sim, &convo, &drafts, &run, now, st)?;
        runs.count(&run, 0, written);
        tx.commit()?;
    }
    plumbing::mark_scanned(&w, STEP_DIRECTIONS, conversation_id, &main, clock.now_ms())?;
    Ok(true)
}

/// Run a claimed job `extract_directions` to its end.
///
/// Payload: `{}` — every resting conversation that has grown since it was last looked at;
/// `{"conversation": "conv_…"}` or `{"conversations": […]}` — exactly these.
///
/// The job ends `done`, or `waiting_budget` when the budget refused a call. Returns the counters.
pub fn run_directions_job(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    deps: &Deps<'_>,
) -> Result<Value> {
    let (mode, mut runs) = open_runs(db, clock, job_id, deps, STEP_DIRECTIONS)?;
    let mut st = DirectionStats {
        run_id: Some(runs.main.clone()),
        ..DirectionStats::default()
    };
    let end = Loop {
        db,
        clock,
        job_id,
        step: STEP_DIRECTIONS,
    }
    .run(&mut |convo| directions_of(db, clock, deps, mode, &mut runs, convo, &mut st))?;
    st.stopped = end.stopped;
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let detail = serde_json::to_value(&st)?;
    close(
        db,
        clock,
        job_id,
        &runs,
        st.stopped,
        st.waiting_budget.as_deref(),
        &detail,
    )?;
    Ok(detail)
}

fn open_runs<'a>(
    db: &Db,
    clock: &dyn Clock,
    job_id: &'a str,
    deps: &Deps<'_>,
    step: &'a str,
) -> Result<(bool, Runs<'a>)> {
    let w = db.writer();
    let mode = plumbing::mode(deps, &w, step)?;
    let runs = Runs::open(
        &w,
        AGENT,
        step,
        job_id,
        mode,
        deps.ai,
        (extract::PROMPT_VERSION, extract::SCHEMA_VERSION),
        LEXICON_VERSION,
        json!({}),
        clock.now_ms(),
    )?;
    Ok((mode.is_some(), runs))
}

fn close(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    runs: &Runs<'_>,
    stopped: bool,
    waiting: Option<&str>,
    detail: &Value,
) -> Result<()> {
    let w = db.writer();
    let now = clock.now_ms();
    runs.close(
        &w,
        if stopped || waiting.is_some() {
            RunStatus::Partial
        } else {
            RunStatus::Ok
        },
        now,
    )?;
    if let Some(why) = waiting {
        plumbing::wait_for_budget(&w, job_id, why)?;
    } else if !stopped {
        crate::jobs::done(&w, job_id, detail, now)?;
    }
    Ok(())
}

/// A user record J9 looks at, with what the word list suggests.
struct Lead {
    turn: usize,
    span: (usize, usize),
    suggested: Option<&'static str>,
}

/// The records of 05 §13.4 (J9): user records with an outcome phrase, or classified as `decision`
/// or `fact`.
fn leads(turns: &[Turn]) -> Vec<Lead> {
    let sel = select(turns, None);
    let mut out: Vec<Lead> = Vec::new();
    for o in &sel.outcomes {
        if !out.iter().any(|l| l.turn == o.turn) {
            out.push(Lead {
                turn: o.turn,
                span: o.sentence,
                suggested: Some(o.result),
            });
        }
    }
    for (i, t) in turns.iter().enumerate() {
        let by_kind = matches!(t.kind.as_deref(), Some("decision" | "fact"));
        if by_kind
            && t.speaker == Speaker::User
            && !t.sealed
            && !t.text.trim().is_empty()
            && !out.iter().any(|l| l.turn == i)
        {
            out.push(Lead {
                turn: i,
                span: (0, t.text.chars().count()),
                suggested: None,
            });
        }
    }
    out.sort_by_key(|l| l.turn);
    out
}

/// The open directions a record may be about: raised before it, not resting on it, and close to it
/// — cosine ≥ 0.72 with an embedding provider, else enough telling words in common. Closest first.
fn matches(
    conn: &Connection,
    sim: &Similarity<'_>,
    convo: &Conv,
    turn: &Turn,
) -> Result<Vec<(Open, f32)>> {
    let seq: Option<i64> = conn.query_row(
        "SELECT ledger_seq FROM records WHERE id = ?1",
        [&turn.id],
        |r| r.get(0),
    )?;
    let mut own = conn.prepare_cached(
        "SELECT 1 FROM provenance WHERE object_type = 'direction' AND object_id = ?1 AND record_id = ?2",
    )?;
    let mut open = Vec::new();
    for d in store::open_in(conn, convo, MAX_OPEN)? {
        if seq.is_some_and(|s| d.first_seq < s) && !own.exists(params![d.id, turn.id])? {
            open.push(d);
        }
    }
    let texts: Vec<String> = open.iter().map(|d| d.statement.clone()).collect();
    let scores: Vec<f32> = if sim.by_meaning() {
        sim.to_each(&turn.text, &texts)
    } else {
        texts
            .iter()
            .map(|t| signals::overlap(&turn.text, t))
            .collect()
    };
    let floor = if sim.by_meaning() {
        OUTCOME_COSINE
    } else {
        signals::LEXICAL_MIN
    };
    let mut out: Vec<(Open, f32)> = open
        .into_iter()
        .zip(scores)
        .filter(|(_, s)| *s >= floor)
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.truncate(MAX_MATCHES);
    Ok(out)
}

/// One conversation of J9. `false`: the budget refused.
#[allow(
    clippy::too_many_lines,
    reason = "one conversation with its records and the job's context"
)]
fn outcomes_of(
    db: &Db,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    with_model: bool,
    runs: &mut Runs<'_>,
    conversation_id: &str,
    st: &mut OutcomeStats,
) -> Result<bool> {
    let w = db.writer();
    let Some(convo) = conversation(&w, conversation_id)? else {
        return Ok(true);
    };
    let turns = load_turns(&w, conversation_id)?;
    st.conversations += 1;
    let main = runs.main.clone();
    runs.count(&main, 1, 0);
    let sim = Similarity::new(plumbing::local_embedder(deps));
    for lead in leads(&turns) {
        st.records += 1;
        let turn = &turns[lead.turn];
        let found = matches(&w, &sim, &convo, turn)?;
        if found.is_empty() {
            continue;
        }
        st.matched += 1;
        let mut by_model = None;
        if let (true, Some(ai)) = (with_model, deps.ai) {
            let known: Vec<Open> = found.iter().map(|f| f.0.clone()).collect();
            // the record with the one before it, so "it works now" has something to refer to
            let window = &turns[lead.turn.saturating_sub(1)..=lead.turn];
            let llm = plumbing::llm(deps, &w, clock, ai);
            let (result, totals) = extract::extract(
                &llm,
                &ai.route,
                STEP_OUTCOMES,
                window,
                &known,
                (convo.project.as_deref(), convo.space.as_deref()),
                (Some(&main), Some(runs.job_id())),
            )?;
            runs.main_totals.add(&totals);
            match result {
                Extracted::Wait(why) => {
                    st.waiting_budget = Some(why.to_string());
                    return Ok(false);
                }
                Extracted::NoAi(why) => {
                    tracing::info!(event = "outcomes.fallback", record = %turn.id, reason = %why);
                    st.fallbacks += 1;
                    st.fallback_reason = Some(clip(&why, 300));
                }
                Extracted::Found(drafts) => by_model = Some(drafts.outcomes),
            }
        }
        let now = clock.now_ms();
        let tx = Transaction::new_unchecked(&w, TransactionBehavior::Immediate)?;
        if let Some(outcomes) = by_model {
            let ledger = Ledger::load(&tx, clock)?;
            for o in &outcomes {
                match settle(&tx, &ledger, o, &main, now)? {
                    Settled::Sealed => {
                        st.outcomes += 1;
                        runs.count(&main, 0, 1);
                    }
                    Settled::Asked => st.asked += 1,
                    Settled::Nothing => st.dropped += 1,
                }
            }
        } else {
            // without a model nothing is sealed: the person is asked about the closest direction
            let run = runs.without_model(&tx, now)?;
            let evidence = Evidence {
                record_id: turn.id.clone(),
                quote_start: lead.span.0,
                quote_end: lead.span.1,
            };
            let card =
                store::ask_outcome(&tx, &found[0].0.id, &evidence, lead.suggested, None, now)?;
            if card.is_some() {
                st.asked += 1;
                runs.count(&run, 0, 1);
            }
        }
        tx.commit()?;
    }
    plumbing::mark_scanned(&w, STEP_OUTCOMES, conversation_id, &main, clock.now_ms())?;
    Ok(true)
}

/// Run a claimed job `detect_outcomes` to its end: new records against the open directions.
///
/// Payload as for [`run_directions_job`]. The job ends `done`, or `waiting_budget` when the budget
/// refused a call. Returns the counters.
pub fn run_outcomes_job(
    db: &Db,
    clock: &dyn Clock,
    job_id: &str,
    deps: &Deps<'_>,
) -> Result<Value> {
    let (mode, mut runs) = open_runs(db, clock, job_id, deps, STEP_OUTCOMES)?;
    let mut st = OutcomeStats {
        run_id: Some(runs.main.clone()),
        ..OutcomeStats::default()
    };
    let end = Loop {
        db,
        clock,
        job_id,
        step: STEP_OUTCOMES,
    }
    .run(&mut |convo| outcomes_of(db, clock, deps, mode, &mut runs, convo, &mut st))?;
    st.stopped = end.stopped;
    st.no_ai_run_id.clone_from(&runs.no_ai);
    let detail = serde_json::to_value(&st)?;
    close(
        db,
        clock,
        job_id,
        &runs,
        st.stopped,
        st.waiting_budget.as_deref(),
        &detail,
    )?;
    Ok(detail)
}
