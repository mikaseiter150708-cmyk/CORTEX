//! Contradictions and the two time axes (05 §7).
//!
//! A new fact is compared with the facts that have its subject and predicate (§7.2): a **duplicate**
//! adds evidence to the old one, a **refinement** is stored as a detail, a **negation** or a second
//! object of a functional predicate is a **contradiction**. A contradiction is settled by rule where
//! the text says how the world changed (a temporal cue, two known periods); what a rule cannot settle
//! goes to the judge of §7.3 or — without a model — leaves both facts `disputed` with a question in
//! the Inbox. What a person set is never replaced by a job.

use super::norm::{norm_text, refines};
use super::prompt::Judgement;
use super::store::{self, FactCandidate, FactRow, NewFact};
use super::{day_start, functional, Functional};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use std::fmt::Write as _;

/// A judge's `newer_replaces_older` or `older_still_true_newer_wrong` counts from this confidence on.
pub const JUDGE_MIN: f64 = 0.8;
/// Cues that say the world changed (§7.2).
pub const CHANGE_CUES: [&str; 4] = ["now", "switched", "no_longer", "since"];

/// How a new fact relates to an old one with the same subject and predicate (§7.2, first table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pairing {
    /// Same object, same negation.
    Duplicate,
    /// Same object, one negated.
    Negation,
    /// A functional predicate with another object.
    Clash,
    /// The new object says what the old one says and more.
    Refinement,
    /// No conflict.
    Unrelated,
}

/// A new fact, as far as pairing needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming<'a> {
    /// Predicate.
    pub predicate: &'a str,
    /// Object in the form of [`norm_text`].
    pub object_norm: String,
    /// Object entity.
    pub object_entity: Option<&'a str>,
    /// Negated.
    pub negated: bool,
}

fn property_key(norm_or_text: &str) -> Option<String> {
    norm_or_text
        .split_once(':')
        .map(|(k, _)| norm_text(k))
        .filter(|k| !k.is_empty())
}

/// The first table of §7.2. `multi`: the person or a judge said this predicate has several values
/// for this subject (`predicate_overrides`).
#[must_use]
pub fn pairing(f: &Incoming<'_>, f_text: &str, g: &FactRow, multi: bool) -> Pairing {
    let kind = functional(f.predicate);
    let same_text = f.object_norm == g.object_norm;
    let same_entity = f.object_entity.is_some() && f.object_entity == g.object_entity.as_deref();
    // for `role` the entity is the organization the role is at, not the role itself
    let same_or_not = if f.negated == g.negated {
        Pairing::Duplicate
    } else {
        Pairing::Negation
    };
    if same_text {
        return same_or_not;
    }
    if f.negated == g.negated {
        // a detail comes before "the same entity": `Blender 4.2` names the entity Blender and still
        // says more than `Blender`
        if refines(&f.object_norm, &g.object_norm) {
            return Pairing::Refinement;
        }
        if refines(&g.object_norm, &f.object_norm) {
            // the old fact already says more: nothing new
            return Pairing::Duplicate;
        }
    }
    // two spellings of one entity; for `role` and `has_property` the entity is not the object itself
    if same_entity && !matches!(kind, Functional::PerOrg | Functional::PerKey) {
        return same_or_not;
    }
    if multi || f.negated || g.negated {
        return Pairing::Unrelated;
    }
    let clash = match kind {
        Functional::No => false,
        Functional::Yes => true,
        Functional::PerOrg => f.object_entity == g.object_entity.as_deref(),
        Functional::PerKey => match (property_key(f_text), property_key(&g.object_text)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        },
    };
    if clash {
        Pairing::Clash
    } else {
        Pairing::Unrelated
    }
}

/// What to do about a contradiction between a new fact and an old one (§7.2, second table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The new fact replaces the old one; the old one ended at this moment.
    Supersede {
        /// `g.valid_to`.
        valid_to: i64,
    },
    /// Both were true, one after the other: the earlier one ends where the later one begins.
    History {
        /// The old fact is the earlier one.
        old_first: bool,
        /// Where the earlier one ends.
        at: i64,
    },
    /// The new fact is stored as `disputed`, the old one stays as it is.
    DisputeNew {
        /// Ask the person (the old fact is theirs).
        ask: bool,
    },
    /// No rule settles it: the judge, or — without a model — both `disputed` and the Inbox.
    Judge,
}

/// The new side of a contradiction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NewSide<'a> {
    /// `none`, `now`, …
    pub cue: &'a str,
    /// `user`, `assistant`, `tool`, `quoted`.
    pub asserted_by: &'a str,
    /// World time begin.
    pub valid_from: Option<i64>,
    /// World time end.
    pub valid_to: Option<i64>,
    /// Knowledge time.
    pub recorded_at: i64,
    /// `records.num` of the youngest evidence.
    pub evidence_num: i64,
}

/// The second table of §7.2, in an order in which a "never" comes before the rule it limits.
/// `g_num`: `records.num` of the old fact's youngest evidence; `g_human`: a person set the old fact.
#[must_use]
pub fn settle(f: &NewSide<'_>, g: &FactRow, g_num: i64, g_human: bool) -> Action {
    if f.asserted_by == "quoted" {
        return if g.asserted_by == "user" {
            Action::DisputeNew { ask: false }
        } else {
            Action::Judge
        };
    }
    if g_human {
        return Action::DisputeNew { ask: true };
    }
    let newer = (f.recorded_at, f.evidence_num) > (g.recorded_at, g_num);
    if CHANGE_CUES.contains(&f.cue) && newer {
        let at = f.valid_from.unwrap_or_else(|| day_start(f.recorded_at));
        return Action::Supersede {
            valid_to: g.valid_from.map_or(at, |from| at.max(from)),
        };
    }
    if let (Some(ff), Some(gf)) = (f.valid_from, g.valid_from) {
        if gf < ff && g.valid_to.is_none_or(|t| t <= ff) {
            return Action::History {
                old_first: true,
                at: ff,
            };
        }
        if ff < gf && f.valid_to.is_none_or(|t| t <= gf) {
            return Action::History {
                old_first: false,
                at: gf,
            };
        }
    }
    Action::Judge
}

/// `records.num` of the youngest evidence record of a fact.
pub fn evidence_num(conn: &Connection, fact_id: &str) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT coalesce(max(r.num), 0) FROM provenance p JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = 'fact' AND p.object_id = ?1",
        [fact_id],
        |r| r.get(0),
    )?)
}

/// Is this predicate marked as having several values for this subject?
pub fn multi_valued(conn: &Connection, subject: &str, predicate: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT multi_valued FROM predicate_overrides WHERE subject_entity_id = ?1 AND predicate = ?2",
            params![subject, predicate],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        == Some(1))
}

/// Note that a predicate has several values for a subject (§7.3, `both_true_same_time`).
pub fn set_multi_valued(
    conn: &Connection,
    subject: &str,
    predicate: &str,
    by: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO predicate_overrides(subject_entity_id, predicate, multi_valued, created_by, created_at) \
         VALUES (?1, ?2, 1, ?3, ?4) ON CONFLICT(subject_entity_id, predicate) DO UPDATE SET multi_valued = 1 \
           WHERE predicate_overrides.created_by <> 'user' OR excluded.created_by = 'user'",
        params![subject, predicate, by, now],
    )?;
    Ok(())
}

/// `g` is replaced by `f` (§7.2 "supersede").
pub fn supersede(
    conn: &Connection,
    g: &FactRow,
    f_id: &str,
    f_recorded_at: i64,
    valid_to: i64,
    run_id: Option<&str>,
    now: i64,
) -> Result<()> {
    let valid_to = g.valid_from.map_or(valid_to, |from| valid_to.max(from));
    conn.execute(
        "UPDATE facts SET valid_to = ?2, valid_to_precision = 'day', status = 'superseded', superseded_by = ?3, \
           superseded_at = ?4, updated_at = ?5 WHERE id = ?1",
        params![g.id, valid_to, f_id, f_recorded_at, now],
    )?;
    store::link(
        conn,
        ("fact", f_id),
        ("fact", &g.id),
        "supersedes",
        1.0,
        run_id,
        now,
    )
}

fn close(conn: &Connection, fact_id: &str, at: i64, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE facts SET valid_to = max(?2, coalesce(valid_from, ?2)), valid_to_precision = 'day', updated_at = ?3 \
          WHERE id = ?1 AND valid_to IS NULL",
        params![fact_id, at, now],
    )?;
    Ok(())
}

fn set_status(conn: &Connection, fact_id: &str, status: &str, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE facts SET status = ?2, invalidated_at = CASE WHEN ?2 = 'retracted' THEN ?3 ELSE NULL END, \
           superseded_by = NULL, superseded_at = NULL, updated_at = ?3 WHERE id = ?1",
        params![fact_id, status, now],
    )?;
    Ok(())
}

/// The Inbox card of §7.3: "Which is true now?".
pub fn ask_person(
    conn: &Connection,
    new_id: &str,
    old_id: &str,
    why: &str,
    now: i64,
) -> Result<String> {
    let card = |id: &str| -> Result<serde_json::Value> {
        let f = store::fact(conn, id)?;
        Ok(match f {
            Some(f) => {
                json!({"id": f.id, "predicate": f.predicate, "object": f.object_text, "negated": f.negated,
                "recorded_at": f.recorded_at, "quotes": store::quotes(conn, "fact", id, 2)?
                    .into_iter().map(|(day, who, q)| json!({"day": day, "speaker": who, "quote": q})).collect::<Vec<_>>()})
            }
            None => json!({"id": id}),
        })
    };
    let subject: Option<String> = conn
        .query_row(
            "SELECT e.name FROM facts f JOIN entities e ON e.id = f.subject_entity_id WHERE f.id = ?1",
            [new_id],
            |r| r.get(0),
        )
        .optional()?;
    let payload = json!({
        "question": "Which is true now?",
        "subject": subject,
        "new": card(new_id)?,
        "old": card(old_id)?,
        "reason": why,
        "buttons": ["New is right", "Old is still right", "Both true", "Neither"],
    });
    store::inbox(conn, "conflict", ("fact", new_id), &payload, 1, now)
}

/// What became of a fact candidate.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A new fact; the text says how it stands to older ones (`new`, `refinement`, `supersedes`,
    /// `history`, `disputed`, `retracted`).
    Created(String, &'static str),
    /// The fact existed; it got the new evidence.
    Duplicate(String),
    /// Nothing was stored; the text says why.
    Dropped(&'static str),
    /// A judge has to look at the new fact against these old ones first.
    NeedsJudge(Vec<FactRow>),
}

/// A fact candidate with its entities resolved.
#[derive(Debug, Clone)]
pub struct Resolved<'a> {
    /// The candidate.
    pub candidate: &'a FactCandidate,
    /// Subject entity.
    pub subject: &'a str,
    /// Object entity.
    pub object_entity: Option<&'a str>,
}

impl Resolved<'_> {
    fn incoming(&self) -> Incoming<'_> {
        let d = &self.candidate.draft;
        Incoming {
            predicate: &d.predicate,
            object_norm: norm_text(&d.object_text),
            object_entity: self.object_entity,
            negated: d.negated,
        }
    }

    fn side(&self) -> NewSide<'_> {
        let d = &self.candidate.draft;
        NewSide {
            cue: &d.cue,
            asserted_by: &d.asserted_by,
            valid_from: d.valid_from,
            valid_to: d.valid_to,
            recorded_at: self.candidate.recorded_at,
            evidence_num: self.candidate.evidence_num,
        }
    }

    fn insert(&self, conn: &Connection, status: &str, run_id: &str, now: i64) -> Result<String> {
        store::insert_fact(
            conn,
            &NewFact {
                subject: self.subject,
                object_entity: self.object_entity,
                draft: &self.candidate.draft,
                recorded_at: self.candidate.recorded_at,
                status,
                created_by: "ai",
                run_id: Some(run_id),
            },
            now,
        )
    }
}

fn duplicate(conn: &Connection, r: &Resolved<'_>, g: &FactRow, now: i64) -> Result<Outcome> {
    if g.status == "retracted" {
        // someone (a person or a judge) decided this is not so; the same reading does not bring it back
        return Ok(Outcome::Dropped("retracted_before"));
    }
    let mut new = 0;
    for e in &r.candidate.draft.evidence {
        new += usize::from(store::add_provenance(conn, "fact", &g.id, e, now)?);
    }
    // evidence that was already there is the same reading again: it confirms nothing (§1.4)
    if new > 0 && !store::human_touched(conn, "fact", &g.id)? {
        let c = 1.0 - (1.0 - g.confidence) * (1.0 - r.candidate.draft.confidence);
        conn.execute(
            "UPDATE facts SET confidence = ?2, updated_at = ?3 WHERE id = ?1",
            params![g.id, c.clamp(g.confidence, 1.0), now],
        )?;
    }
    Ok(Outcome::Duplicate(g.id.clone()))
}

/// Compare a fact candidate with what is known and store what follows (§7.2). `with_judge`: a model
/// may be asked — then a contradiction no rule settles comes back as [`Outcome::NeedsJudge`] and
/// nothing is stored yet; without one both facts become `disputed` and the person is asked.
#[allow(
    clippy::too_many_lines,
    reason = "the two tables of §7.2, one after the other"
)]
pub fn reconcile(
    conn: &Connection,
    r: &Resolved<'_>,
    with_judge: bool,
    run_id: &str,
    now: i64,
) -> Result<Outcome> {
    let d = &r.candidate.draft;
    let incoming = r.incoming();
    let side = r.side();
    let multi = multi_valued(conn, r.subject, &d.predicate)?;
    let known = store::facts_of(conn, r.subject, &d.predicate)?;
    let mut refined: Vec<&FactRow> = Vec::new();
    let mut clashes: Vec<(&FactRow, Pairing)> = Vec::new();
    for g in &known {
        match pairing(&incoming, &d.object_text, g, multi) {
            Pairing::Duplicate => {
                // a fact that ended, said again later with new evidence, is true again: a new fact
                let again = g.status == "superseded"
                    && g.superseded_at
                        .is_some_and(|at| r.candidate.recorded_at > at)
                    && CHANGE_CUES.contains(&d.cue.as_str());
                if !again {
                    return duplicate(conn, r, g, now);
                }
            }
            Pairing::Refinement if g.status != "retracted" => refined.push(g),
            p @ (Pairing::Negation | Pairing::Clash)
                if matches!(g.status.as_str(), "active" | "disputed") =>
            {
                clashes.push((g, p));
            }
            _ => {}
        }
    }
    let mut actions: Vec<(&FactRow, Action)> = Vec::new();
    for (g, p) in clashes {
        let action = settle(
            &side,
            g,
            evidence_num(conn, &g.id)?,
            store::human_touched(conn, "fact", &g.id)?,
        );
        // without a model only a functional predicate is disputed (§2.2); a "not X" next to an "X" that
        // no rule settles stays as it is
        let functional_clash = p == Pairing::Clash;
        if action == Action::Judge && !with_judge && !functional_clash {
            continue;
        }
        actions.push((g, action));
    }
    let finish_new = |id: &str| -> Result<()> {
        for g in &refined {
            store::link(
                conn,
                ("fact", id),
                ("fact", &g.id),
                "relates_to",
                0.9,
                Some(run_id),
                now,
            )?;
        }
        Ok(())
    };
    if actions.is_empty() {
        let id = r.insert(conn, "active", run_id, now)?;
        finish_new(&id)?;
        return Ok(Outcome::Created(
            id,
            if refined.is_empty() {
                "new"
            } else {
                "refinement"
            },
        ));
    }
    if actions
        .iter()
        .any(|(_, a)| matches!(a, Action::DisputeNew { .. }))
    {
        let id = r.insert(conn, "disputed", run_id, now)?;
        finish_new(&id)?;
        for (g, a) in &actions {
            if *a == (Action::DisputeNew { ask: true }) {
                ask_person(conn, &id, &g.id, "the older fact was set by you", now)?;
            }
            store::link(
                conn,
                ("fact", &id),
                ("fact", &g.id),
                "contradicts",
                1.0,
                Some(run_id),
                now,
            )?;
        }
        return Ok(Outcome::Created(id, "disputed"));
    }
    if actions.iter().any(|(_, a)| *a == Action::Judge) {
        if with_judge {
            return Ok(Outcome::NeedsJudge(
                actions
                    .iter()
                    .filter(|(_, a)| *a == Action::Judge)
                    .map(|(g, _)| (*g).clone())
                    .collect(),
            ));
        }
        let id = r.insert(conn, "disputed", run_id, now)?;
        finish_new(&id)?;
        for (g, a) in &actions {
            if *a == Action::Judge {
                dispute_both(
                    conn,
                    &id,
                    g,
                    "no rule says which is right",
                    Some(run_id),
                    now,
                )?;
            }
        }
        return Ok(Outcome::Created(id, "disputed"));
    }
    let id = r.insert(conn, "active", run_id, now)?;
    finish_new(&id)?;
    let mut how = "history";
    for (g, a) in &actions {
        match *a {
            Action::Supersede { valid_to } => {
                supersede(
                    conn,
                    g,
                    &id,
                    r.candidate.recorded_at,
                    valid_to,
                    Some(run_id),
                    now,
                )?;
                how = "supersedes";
            }
            Action::History {
                old_first: true,
                at,
            } => close(conn, &g.id, at, now)?,
            Action::History {
                old_first: false,
                at,
            } => close(conn, &id, at, now)?,
            Action::DisputeNew { .. } | Action::Judge => {}
        }
    }
    Ok(Outcome::Created(id, how))
}

fn dispute_both(
    conn: &Connection,
    new_id: &str,
    g: &FactRow,
    why: &str,
    run_id: Option<&str>,
    now: i64,
) -> Result<()> {
    if g.status == "active" {
        set_status(conn, &g.id, "disputed", now)?;
    }
    store::link(
        conn,
        ("fact", new_id),
        ("fact", &g.id),
        "contradicts",
        1.0,
        run_id,
        now,
    )?;
    ask_person(conn, new_id, &g.id, why, now)?;
    Ok(())
}

/// Store a fact candidate the judge has looked at (§7.3, "Umsetzung der Urteile"): one judgement per
/// old fact, in the order of `olds`.
pub fn apply_judgements(
    conn: &Connection,
    r: &Resolved<'_>,
    olds: &[FactRow],
    judgements: &[Judgement],
    run_id: &str,
    now: i64,
) -> Result<Outcome> {
    // nothing is stored for a fact that only says an old one again
    for (g, j) in olds.iter().zip(judgements) {
        if j.relation == "same_fact" {
            return duplicate(conn, r, g, now);
        }
    }
    let wrong = olds
        .iter()
        .zip(judgements)
        .any(|(_, j)| j.relation == "older_still_true_newer_wrong" && j.confidence >= JUDGE_MIN);
    let id = r.insert(conn, "active", run_id, now)?;
    if wrong {
        set_status(conn, &id, "retracted", now)?;
        for g in olds {
            store::link(
                conn,
                ("fact", &id),
                ("fact", &g.id),
                "contradicts",
                1.0,
                Some(run_id),
                now,
            )?;
        }
        return Ok(Outcome::Created(id, "retracted"));
    }
    let d = &r.candidate.draft;
    let mut how = "new";
    for (g, j) in olds.iter().zip(judgements) {
        let switch = j
            .valid_switch_date
            .or(d.valid_from)
            .unwrap_or_else(|| day_start(r.candidate.recorded_at));
        match j.relation.as_str() {
            "newer_replaces_older" if j.confidence >= JUDGE_MIN => {
                if d.valid_from.is_none() {
                    if let Some(at) = j.valid_switch_date {
                        conn.execute(
                            "UPDATE facts SET valid_from = ?2, valid_from_precision = 'day' WHERE id = ?1",
                            params![id, at],
                        )?;
                    }
                }
                supersede(
                    conn,
                    g,
                    &id,
                    r.candidate.recorded_at,
                    switch,
                    Some(run_id),
                    now,
                )?;
                how = "supersedes";
            }
            "both_true_different_times" => {
                close(conn, &g.id, switch, now)?;
                how = "history";
            }
            "both_true_same_time" => set_multi_valued(conn, r.subject, &d.predicate, "ai", now)?,
            _ => {
                set_status(conn, &id, "disputed", now)?;
                dispute_both(conn, &id, g, &j.reason, Some(run_id), now)?;
                how = "disputed";
            }
        }
    }
    Ok(Outcome::Created(id, how))
}

/// The text a judge sees for one pair: OLD and NEW with their quotes and dates.
pub fn judge_text(conn: &Connection, r: &Resolved<'_>, g: &FactRow) -> Result<String> {
    let name = |id: &str| -> Result<String> {
        Ok(conn
            .query_row("SELECT CASE WHEN is_self = 1 THEN 'user' ELSE name END FROM entities WHERE id = ?1", [id], |x| x.get(0))
            .optional()?
            .unwrap_or_default())
    };
    let line = |negated: bool, predicate: &str, object: &str| {
        format!("{}{predicate} {object}", if negated { "NOT " } else { "" })
    };
    let subject = name(r.subject)?;
    let mut s = format!(
        "OLD: {subject} {}",
        line(g.negated, &g.predicate, &g.object_text)
    );
    for (day, who, quote) in store::quotes(conn, "fact", &g.id, 3)? {
        let _ = write!(s, "\nOLD evidence ({day}, {who}): {quote}");
    }
    let d = &r.candidate.draft;
    let _ = write!(
        s,
        "
NEW: {subject} {}",
        line(d.negated, &d.predicate, &d.object_text)
    );
    for e in &d.evidence {
        let row: Option<(String, String, String)> = conn
            .query_row(
                "SELECT local_day, speaker, CASE WHEN ?2 IS NULL THEN substr(text, 1, 200) \
                        ELSE substr(text, ?2 + 1, ?3 - ?2) END FROM records WHERE id = ?1",
                params![e.record_id, e.quote_start, e.quote_end],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        if let Some((day, who, quote)) = row {
            let _ = write!(s, "\nNEW evidence ({day}, {who}): {quote}");
        }
    }
    Ok(s)
}

/// A person's answer to "Which is true now?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The new fact replaces the old one.
    NewIsRight,
    /// The old fact holds; the new one is ignored.
    OldIsStillRight,
    /// Both hold at the same time.
    BothTrue,
    /// Neither holds.
    Neither,
}

/// Carry out a person's answer (§7.3, last paragraph): the facts get their status, the decision is
/// noted in `human_overrides`, the winning fact is marked `created_by = 'user'` so that no later run
/// overturns it, and the question is closed.
pub fn resolve_conflict(
    conn: &Connection,
    new_id: &str,
    old_id: &str,
    choice: Choice,
    now: i64,
) -> Result<()> {
    let (Some(new), Some(old)) = (store::fact(conn, new_id)?, store::fact(conn, old_id)?) else {
        return Err(crate::Error::Invalid("unknown fact".to_string()));
    };
    let own = |id: &str| -> Result<()> {
        conn.execute(
            "UPDATE facts SET created_by = 'user', updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    };
    let (new_status, old_status, answer) = match choice {
        Choice::NewIsRight => {
            set_status(conn, new_id, "active", now)?;
            let at = new.valid_from.unwrap_or_else(|| day_start(new.recorded_at));
            supersede(conn, &old, new_id, new.recorded_at, at, None, now)?;
            own(new_id)?;
            ("active", "superseded", "new_is_right")
        }
        Choice::OldIsStillRight => {
            set_status(conn, new_id, "retracted", now)?;
            set_status(conn, old_id, "active", now)?;
            own(old_id)?;
            ("retracted", "active", "old_is_still_right")
        }
        Choice::BothTrue => {
            set_status(conn, new_id, "active", now)?;
            set_status(conn, old_id, "active", now)?;
            set_multi_valued(conn, &new.subject, &new.predicate, "user", now)?;
            own(new_id)?;
            own(old_id)?;
            ("active", "active", "both_true")
        }
        Choice::Neither => {
            set_status(conn, new_id, "retracted", now)?;
            set_status(conn, old_id, "retracted", now)?;
            ("retracted", "retracted", "neither")
        }
    };
    store::human_override(conn, "fact", new_id, "status", Some(new_status), now)?;
    store::human_override(conn, "fact", old_id, "status", Some(old_status), now)?;
    store::close_inbox(
        conn,
        "conflict",
        ("fact", new_id),
        &json!({"answer": answer, "old": old_id}),
        now,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(object: &str, negated: bool) -> FactRow {
        FactRow {
            id: "fact_G".into(),
            subject: "ent_S".into(),
            predicate: "p".into(),
            object_text: object.into(),
            object_entity: None,
            object_norm: norm_text(object),
            negated,
            valid_from: None,
            precision: "unknown".into(),
            valid_to: None,
            recorded_at: 1_000,
            confidence: 0.9,
            status: "active".into(),
            superseded_by: None,
            superseded_at: None,
            asserted_by: "user".into(),
            cue: None,
            created_by: "ai".into(),
        }
    }

    fn inc<'a>(predicate: &'a str, object: &str, negated: bool) -> Incoming<'a> {
        Incoming {
            predicate,
            object_norm: norm_text(object),
            object_entity: None,
            negated,
        }
    }

    #[test]
    fn first_table_of_7_2() {
        let p = |pred: &str, f: &str, f_neg: bool, g: &str, g_neg: bool| {
            pairing(&inc(pred, f, f_neg), f, &old(g, g_neg), false)
        };
        assert_eq!(
            p("lives_in", "zürich", false, "Zürich", false),
            Pairing::Duplicate
        );
        assert_eq!(
            p("uses", "Cinema 4D", true, "Cinema 4D", false),
            Pairing::Negation
        );
        assert_eq!(
            p("lives_in", "Winterthur", false, "Zürich", false),
            Pairing::Clash
        );
        assert_eq!(
            p("uses", "Houdini", false, "Blender", false),
            Pairing::Unrelated
        );
        assert_eq!(
            p("uses", "Blender 4.2", false, "Blender", false),
            Pairing::Refinement
        );
        assert_eq!(
            p("lives_in", "Zürich Oerlikon", false, "Zürich", false),
            Pairing::Refinement,
            "a detail is no move"
        );
        assert_eq!(
            p("uses", "Blender", false, "Blender 4.2", false),
            Pairing::Duplicate,
            "the old fact says more"
        );
        assert_eq!(
            p("x_render_engine", "Cycles", false, "Eevee", false),
            Pairing::Unrelated,
            "free predicates are not functional"
        );
        // functional per key
        assert_eq!(
            p("has_property", "Farbe: blau", false, "Farbe: rot", false),
            Pairing::Clash
        );
        assert_eq!(
            p("has_property", "Farbe: blau", false, "Grösse: 4", false),
            Pairing::Unrelated
        );
        // marked as multi-valued by a person or a judge
        assert_eq!(
            pairing(&inc("works_at", "B", false), "B", &old("A", false), true),
            Pairing::Unrelated
        );
        // same entity under two spellings
        let mut g = old("Clx Visuals GmbH", false);
        g.object_entity = Some("ent_O".into());
        let mut f = inc("works_at", "CLX", false);
        f.object_entity = Some("ent_O");
        assert_eq!(pairing(&f, "CLX", &g, false), Pairing::Duplicate);
        let mut other = inc("works_at", "Studio am See", false);
        other.object_entity = Some("ent_O");
        assert_eq!(
            pairing(&other, "Studio am See", &g, false),
            Pairing::Duplicate,
            "another name of the same entity"
        );
        other.negated = true;
        assert_eq!(
            pairing(&other, "Studio am See", &g, false),
            Pairing::Negation
        );
        // a detail that names the same entity is still a detail
        let mut detail = inc("uses", "Clx Visuals GmbH Zürich", false);
        detail.object_entity = Some("ent_O");
        assert_eq!(
            pairing(&detail, "Clx Visuals GmbH Zürich", &g, false),
            Pairing::Refinement
        );
        // role: one per organization
        let mut f = inc("role", "Art Director", false);
        f.object_entity = Some("ent_O");
        g.object_text = "3D Artist".into();
        g.object_norm = norm_text("3D Artist");
        assert_eq!(pairing(&f, "Art Director", &g, false), Pairing::Clash);
        f.object_entity = Some("ent_OTHER");
        assert_eq!(pairing(&f, "Art Director", &g, false), Pairing::Unrelated);
    }

    #[test]
    fn second_table_of_7_2() {
        let side =
            |cue: &'static str, by: &'static str, from: Option<i64>, recorded: i64| NewSide {
                cue,
                asserted_by: by,
                valid_from: from,
                valid_to: None,
                recorded_at: recorded,
                evidence_num: 9,
            };
        let g = old("Zürich", false);
        // a cue that says the world changed, learned later
        assert_eq!(
            settle(&side("switched", "user", Some(500), 2_000), &g, 1, false),
            Action::Supersede { valid_to: 500 }
        );
        assert_eq!(
            settle(&side("now", "user", None, 3 * 86_400_000 + 5), &g, 1, false),
            Action::Supersede {
                valid_to: 3 * 86_400_000
            },
            "date(recorded_at) when the text gives none"
        );
        // inside one import the seal time is the same: the later record is the newer one
        assert_eq!(
            settle(&side("since", "user", Some(500), 1_000), &g, 1, false),
            Action::Supersede { valid_to: 500 }
        );
        assert_eq!(
            settle(&side("since", "user", Some(500), 1_000), &g, 9, false),
            Action::Judge
        );
        // learned earlier, or no cue: not replaced by rule
        assert_eq!(
            settle(&side("switched", "user", None, 500), &g, 1, false),
            Action::Judge
        );
        assert_eq!(
            settle(&side("none", "user", None, 2_000), &g, 1, false),
            Action::Judge
        );
        assert_eq!(
            settle(&side("planned", "user", None, 2_000), &g, 1, false),
            Action::Judge
        );
        // two known periods that do not overlap: history
        let mut dated = old("Zürich", false);
        dated.valid_from = Some(100);
        assert_eq!(
            settle(&side("none", "user", Some(900), 2_000), &dated, 1, false),
            Action::History {
                old_first: true,
                at: 900
            }
        );
        assert_eq!(
            settle(&side("none", "user", Some(50), 2_000), &dated, 1, false),
            Action::History {
                old_first: false,
                at: 100
            }
        );
        assert_eq!(
            settle(&side("none", "user", Some(100), 2_000), &dated, 1, false),
            Action::Judge
        );
        // quoted never replaces; against the person's own statement it is stored as disputed
        assert_eq!(
            settle(&side("switched", "quoted", Some(500), 2_000), &g, 1, false),
            Action::DisputeNew { ask: false }
        );
        let mut by_assistant = old("Zürich", false);
        by_assistant.asserted_by = "assistant".into();
        assert_eq!(
            settle(
                &side("switched", "quoted", None, 2_000),
                &by_assistant,
                1,
                false
            ),
            Action::Judge
        );
        // what a person set is never replaced by rule
        assert_eq!(
            settle(&side("switched", "user", Some(500), 2_000), &g, 1, true),
            Action::DisputeNew { ask: true }
        );
    }
}
