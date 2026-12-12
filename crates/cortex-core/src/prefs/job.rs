//! Job J7 `extract_prefs_decisions`: every resting conversation that has grown since the job last
//! looked goes through the pre-selection; a selected one is read by a model, or — without one — by
//! the lexicon alone.
//!
//! The job works through its conversations one at a time, writes a checkpoint after each, and looks
//! at its status in between: a paused or cancelled job stops where it is and continues from its
//! checkpoint. Every run opens its row in `derivation_runs`; when a run with a model has to fall
//! back to the lexicon for a conversation, those candidates get a second row with mode `no_ai`.

use super::extract::{self, Extracted, Known};
use super::plumbing::{self, Evidence, Loop, Runs, Similarity};
use super::signals::{select, Selection};
use super::store::{self, DecWrite, PrefWrite, Proposal};
use super::{AGENT, CANDIDATE_CONFIDENCE, LEXICON_VERSION, STEP};
use crate::clock::Clock;
use crate::db::Db;
use crate::derive::RunStatus;
use crate::lessons::signals::Turn;
use crate::lessons::store::{conversation, load_turns, Conv};
use crate::lessons::text::char_slice;
use crate::lessons::Deps;
use crate::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};

/// Counters of an `extract_prefs_decisions` job.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Stats {
    /// Conversations looked at.
    pub conversations: u64,
    /// Of those, selected by the signals of §10.2 / §11.1.
    pub selected: u64,
    /// Preferences written.
    pub preferences: u64,
    /// Decisions written.
    pub decisions: u64,
    /// Drafts that joined a preference or decision that already said the same.
    pub joined: u64,
    /// Earlier preferences and decisions replaced or reversed.
    pub superseded: u64,
    /// Decisions marked as discussed again (§11.2).
    pub revisited: u64,
    /// Dead ends written from rejected alternatives (§13.1).
    pub dead_ends: u64,
    /// Candidates proposed to the person (No AI).
    pub candidates: u64,
    /// Cards about a conflict with something the person wrote or confirmed.
    pub conflicts: u64,
    /// Objects of an answer dropped (no checked quote of the person, deleted by the person).
    pub dropped: u64,
    /// Conversations a model was asked about but that went the lexicon's way.
    pub fallbacks: u64,
    /// Why the last of those did.
    pub fallback_reason: Option<String>,
    /// Set when the budget stopped the job; the job waits.
    pub waiting_budget: Option<String>,
    /// The job was paused or cancelled meanwhile.
    pub stopped: bool,
    /// The run row.
    pub run_id: Option<String>,
    /// The run row of the conversations that went without a model.
    pub no_ai_run_id: Option<String>,
}

/// What is known in the place of a conversation (05 §11.4 `<context>`): active preferences that are
/// global or belong to its space or project, and decisions in force there.
fn known(conn: &Connection, convo: &Conv) -> Result<Known> {
    let mut k = Known::default();
    let mut st = conn.prepare_cached(
        "SELECT id, statement FROM preferences WHERE status = 'active' \
            AND (scope = 'global' OR scope_id IS ?1 OR scope_id IS ?2) \
          ORDER BY strength DESC, created_at, id LIMIT ?3",
    )?;
    let rows = st.query_map(
        params![
            convo.project_id,
            convo.space_id,
            plumbing::int(extract::MAX_KNOWN)
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    k.preferences = rows.collect::<std::result::Result<_, _>>()?;
    let mut st = conn.prepare_cached(
        "SELECT id, title || ': ' || decision FROM decisions WHERE status IN ('active', 'revisited') \
            AND (scope = 'global' OR scope_id IS ?1 OR scope_id IS ?2) \
          ORDER BY decided_at DESC, id LIMIT ?3",
    )?;
    let rows = st.query_map(
        params![
            convo.project_id,
            convo.space_id,
            plumbing::int(extract::MAX_KNOWN)
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    k.decisions = rows.collect::<std::result::Result<_, _>>()?;
    Ok(k)
}

/// The path without a model (05 §2.2): what the lexicon found becomes candidates in the Inbox.
fn propose_all(
    conn: &Connection,
    convo: &Conv,
    turns: &[Turn],
    sel: &Selection,
    run: &str,
    now: i64,
) -> Result<u64> {
    let mut n = 0;
    let sentence = |turn: usize, span: (usize, usize)| Evidence {
        record_id: turns[turn].id.clone(),
        quote_start: span.0,
        quote_end: span.1,
    };
    for p in sel.preferences.iter().filter(|p| p.candidate) {
        let statement = p.hit.sentence_text(&turns[p.turn].text);
        let made = store::propose(
            conn,
            &Proposal {
                kind: "preference",
                conversation_id: &convo.id,
                statement: &statement,
                signal: p.hit.name,
                detail: json!({"base": plumbing::stored(p.base)}),
                confidence: CANDIDATE_CONFIDENCE,
                evidence: vec![(sentence(p.turn, p.hit.sentence), "statement")],
            },
            run,
            now,
        )?;
        n += u64::from(made.is_some());
    }
    for d in sel.decisions.iter().filter(|d| d.candidate) {
        let statement = d.hit.sentence_text(&turns[d.turn].text);
        let made = store::propose(
            conn,
            &Proposal {
                kind: "decision",
                conversation_id: &convo.id,
                statement: &statement,
                signal: d.hit.name,
                detail: json!({}),
                confidence: CANDIDATE_CONFIDENCE,
                evidence: vec![(sentence(d.turn, d.hit.sentence), "statement")],
            },
            run,
            now,
        )?;
        n += u64::from(made.is_some());
    }
    // a short "no" to a proposal closes a question (§8.5); a "yes" only selects the conversation
    for y in sel.yes_no.iter().filter(|y| !y.yes) {
        let question = char_slice(
            &turns[y.question].text,
            y.question_span.0,
            y.question_span.1,
        );
        let answer = turns[y.answer].text.trim();
        let statement = format!("{question} \u{2013} {answer}");
        let made = store::propose(
            conn,
            &Proposal {
                kind: "decision",
                conversation_id: &convo.id,
                statement: &statement,
                signal: "yes_no",
                detail: json!({"question": question, "answer": "no"}),
                confidence: CANDIDATE_CONFIDENCE,
                evidence: vec![
                    (sentence(y.answer, y.answer_span), "statement"),
                    (sentence(y.question, y.question_span), "question"),
                ],
            },
            run,
            now,
        )?;
        n += u64::from(made.is_some());
    }
    Ok(n)
}

/// One conversation. `false`: the budget refused, nothing was decided.
fn one(
    db: &Db,
    clock: &dyn Clock,
    deps: &Deps<'_>,
    with_model: bool,
    runs: &mut Runs<'_>,
    conversation_id: &str,
    st: &mut Stats,
) -> Result<bool> {
    let w = db.writer();
    let Some(convo) = conversation(&w, conversation_id)? else {
        return Ok(true);
    };
    let turns = load_turns(&w, conversation_id)?;
    st.conversations += 1;
    let main = runs.main.clone();
    runs.count(&main, 1, 0);
    let sel = select(conversation_id, &turns);
    let sim = Similarity::new(plumbing::local_embedder(deps));
    if sel.selected() {
        st.selected += 1;
        let mut by_model = None;
        if let (true, Some(ai)) = (with_model, deps.ai) {
            let llm = plumbing::llm(deps, &w, clock, ai);
            let (result, totals) = extract::extract(
                &llm,
                &ai.route,
                &turns,
                &known(&w, &convo)?,
                (convo.project.as_deref(), convo.space.as_deref()),
                (Some(&runs.main), Some(runs_job(runs))),
            )?;
            runs.main_totals.add(&totals);
            match result {
                Extracted::Wait(why) => {
                    st.waiting_budget = Some(why.to_string());
                    return Ok(false);
                }
                Extracted::NoAi(why) => {
                    tracing::info!(event = "prefs.fallback", conversation = conversation_id, reason = %why);
                    st.fallbacks += 1;
                    st.fallback_reason = Some(crate::lessons::text::clip(&why, 300));
                }
                Extracted::Found(p, d, dropped) => {
                    st.dropped += dropped;
                    by_model = Some((p, d));
                }
            }
        }
        let now = clock.now_ms();
        let tx = w.unchecked_transaction()?;
        if let Some((prefs, decisions)) = by_model {
            for d in &prefs {
                match store::write_preference(&tx, &sim, &convo, d, AGENT, &main, now)? {
                    PrefWrite::Created {
                        superseded, card, ..
                    } => {
                        st.preferences += 1;
                        st.superseded += u64::from(superseded.is_some());
                        st.conflicts += u64::from(card.is_some());
                        runs.count(&main, 0, 1);
                    }
                    PrefWrite::Joined { .. } => st.joined += 1,
                    PrefWrite::Dropped { .. } => st.dropped += 1,
                }
            }
            for d in &decisions {
                match store::write_decision(&tx, &sim, &convo, d, AGENT, &main, now)? {
                    DecWrite::Created {
                        reversed,
                        superseded,
                        card,
                        dead_ends,
                        ..
                    } => {
                        st.decisions += 1;
                        st.superseded += u64::from(reversed.is_some() || superseded.is_some());
                        st.conflicts += u64::from(card.is_some());
                        st.dead_ends += dead_ends.len() as u64;
                        runs.count(&main, 0, 1 + dead_ends.len() as u64);
                    }
                    DecWrite::Joined { .. } => st.joined += 1,
                    DecWrite::Dropped { .. } => st.dropped += 1,
                }
            }
        } else {
            let run = runs.without_model(&tx, now)?;
            let n = propose_all(&tx, &convo, &turns, &sel, &run, now)?;
            st.candidates += n;
            runs.count(&run, 0, n);
        }
        tx.commit()?;
    }
    // §11.2: a later conversation that brings an alternative up again, in every mode
    let now = clock.now_ms();
    st.revisited += store::revisit(&w, &sim, &convo, &turns, now)?.len() as u64;
    plumbing::mark_scanned(&w, STEP, conversation_id, &main, now)?;
    Ok(true)
}

fn runs_job<'a>(runs: &'a Runs<'_>) -> &'a str {
    runs.job_id()
}

/// Run a claimed job `extract_prefs_decisions` to its end.
///
/// Payload: `{}` — every resting conversation that has grown since it was last looked at;
/// `{"conversation": "conv_…"}` or `{"conversations": […]}` — exactly these.
///
/// The job ends `done`, or `waiting_budget` when the budget refused a call. Returns the counters.
pub fn run_job(db: &Db, clock: &dyn Clock, job_id: &str, deps: &Deps<'_>) -> Result<Value> {
    let (mode, mut runs) = {
        let w = db.writer();
        let mode = plumbing::mode(deps, &w, STEP)?;
        let runs = Runs::open(
            &w,
            AGENT,
            STEP,
            job_id,
            mode,
            deps.ai,
            (extract::PROMPT_VERSION, extract::SCHEMA_VERSION),
            LEXICON_VERSION,
            json!({}),
            clock.now_ms(),
        )?;
        (mode, runs)
    };
    let mut st = Stats {
        run_id: Some(runs.main.clone()),
        ..Stats::default()
    };
    let end = Loop {
        db,
        clock,
        job_id,
        step: STEP,
    }
    .run(&mut |convo| one(db, clock, deps, mode.is_some(), &mut runs, convo, &mut st))?;
    st.stopped = end.stopped;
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
        plumbing::wait_for_budget(&w, job_id, why)?;
    } else if !st.stopped {
        crate::jobs::done(&w, job_id, &detail, now)?;
    }
    Ok(detail)
}
