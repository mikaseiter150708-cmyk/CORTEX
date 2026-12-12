//! What step 5.5 writes: preferences with their strength (05 §10.3) and conflicts (§10.4), decisions
//! with their status (§11.2), and the candidates the lexicon proposes when no model reads the
//! conversation (§2.2).
//!
//! Records are only read here. Every preference and decision has `provenance` rows that name the
//! records and the character offsets of the words that led to it; without evidence that still
//! exists, nothing is stored. A row a person wrote or marked (`created_by = 'user'`, or an entry in
//! `human_overrides`) is never changed by a run: a contradiction becomes an Inbox card instead.
//!
//! Two places where 03 and 05 name things differently, and what is stored: 05 §10.4 and §11.2 speak
//! of the status `superseded`; the tables of 03 have no such value, so a superseded row is
//! `archived` with `superseded_by` set (a reversed decision is `reversed` with `superseded_by` set).
//! Alternatives of a decision carry the rejected option under `name` (05 §11.3) and under `option`
//! (the example of 03).

use super::lexicon::text_key;
use super::plumbing::{
    add_provenance, deleted_by_person, existing, human_touched, inbox, inbox_open, int, link,
    stored, Evidence, Similarity,
};
use crate::ids::new_id;
use crate::lessons::signals::{Speaker, Turn};
use crate::lessons::store::Conv;
use crate::lessons::text::clip;
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::{json, Value};

/// From this similarity two statements are the same preference or decision (05 §10.3).
pub const SAME_COSINE: f32 = 0.88;
/// From this similarity a later message is about a decision (05 §11.2 `revisited`).
pub const REVISIT_COSINE: f32 = 0.75;
/// From this similarity a preference that takes something back is about an earlier one.
pub const CONFLICT_COSINE: f32 = 0.5;
/// Each further conversation with evidence adds this much strength (05 §10.3).
pub const STRENGTH_PER_CONVERSATION: f32 = 0.15;
/// Inbox kind: the lexicon found what may be a preference.
pub const INBOX_PREFERENCE: &str = "preference_candidate";
/// Inbox kind: the lexicon found what may be a decision.
pub const INBOX_DECISION: &str = "decision_candidate";
/// Inbox kind: a new preference contradicts one the person confirmed (05 §10.4).
pub const INBOX_PREFERENCE_CONFLICT: &str = "preference_conflict";
/// Inbox kind: a new decision would reverse or replace one the person made or confirmed.
pub const INBOX_DECISION_CONFLICT: &str = "decision_conflict";

/// Where an object belongs: `global`, or a space or project with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// `global`, `space` or `project`.
    pub scope: &'static str,
    /// `spc_…` / `prj_…`; `None` for `global`.
    pub scope_id: Option<String>,
}

/// Turn the scope an extraction names into a place: `project` needs a project of the conversation,
/// `space` a space; what is missing falls back to the next wider scope.
#[must_use]
pub fn place(wanted: &str, convo: &Conv) -> Place {
    let space = || match &convo.space_id {
        Some(id) => Place {
            scope: "space",
            scope_id: Some(id.clone()),
        },
        None => Place {
            scope: "global",
            scope_id: None,
        },
    };
    match (wanted, &convo.project_id) {
        ("project", Some(id)) => Place {
            scope: "project",
            scope_id: Some(id.clone()),
        },
        ("project" | "space", _) => space(),
        _ => Place {
            scope: "global",
            scope_id: None,
        },
    }
}

/// Strength of a preference (05 §10.3): `clamp01(base + 0.15·(n_conversations − 1))`.
#[must_use]
pub fn strength(base: f32, n_conversations: u32) -> f32 {
    #[allow(clippy::cast_precision_loss, reason = "a handful of conversations")]
    let more = n_conversations.saturating_sub(1) as f32;
    (base + STRENGTH_PER_CONVERSATION * more).clamp(0.0, 1.0)
}

/// A preference as an extraction hands it on.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefDraft {
    /// Third person about the user, in English ("Wants answers in German.").
    pub statement: String,
    /// The person's own words, as quoted.
    pub statement_src: Option<String>,
    /// `global`, `space` or `project`, as the extraction says.
    pub scope: String,
    /// 0.9 / 0.7 / 0.5 from the strength cue (05 §10.3).
    pub base: f32,
    /// `language`, `tone`, …
    pub topic: Option<String>,
    /// Confidence of the extraction.
    pub confidence: f32,
    /// Checked evidence.
    pub evidence: Vec<Evidence>,
    /// The words say an earlier wish no longer holds ("nicht mehr", "no longer", "lieber doch").
    pub takes_back: bool,
}

/// What became of a preference draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum PrefWrite {
    /// A new preference.
    Created {
        /// `pref_…`
        id: String,
        /// The earlier preference it replaced (now archived, `superseded_by` set).
        superseded: Option<String>,
        /// The Inbox card written because the earlier preference is the person's.
        card: Option<String>,
    },
    /// The same preference existed; it got the evidence.
    Joined {
        /// `pref_…`
        id: String,
    },
    /// Not stored, with the reason.
    Dropped {
        /// `no_evidence`, `deleted_by_person`, `empty`.
        why: &'static str,
    },
}

struct Known {
    id: String,
    text: String,
    topic: Option<String>,
    human: bool,
}

fn known_preferences(conn: &Connection, p: &Place) -> Result<Vec<Known>> {
    let mut st = conn.prepare_cached(
        "SELECT id, statement, topic, status FROM preferences \
          WHERE scope = ?1 AND scope_id IS ?2 ORDER BY created_at, id",
    )?;
    let rows = st.query_map(params![p.scope, p.scope_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, text, topic, status) = row?;
        let human = human_touched(conn, "preference", "preferences", &id)?;
        // an archived row counts only when a person archived it: that wish is not brought back
        if status == "active" || human {
            out.push(Known {
                id,
                text,
                topic,
                human,
            });
        }
    }
    Ok(out)
}

/// Recompute `preferences.strength` from the evidence: the strongest cue among it, and the number
/// of different conversations it comes from.
pub fn recompute_strength(conn: &Connection, id: &str, now: i64) -> Result<f32> {
    let (base, n): (Option<f64>, i64) = conn.query_row(
        "SELECT max(p.weight), count(DISTINCT coalesce(r.conversation_id, r.id)) \
           FROM provenance p JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = 'preference' AND p.object_id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a strength between 0 and 1"
    )]
    let base = base.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    let s = strength(base, u32::try_from(n).unwrap_or(1));
    conn.execute(
        "UPDATE preferences SET strength = ?2, updated_at = ?3 WHERE id = ?1 AND strength <> ?2",
        params![id, stored(s), now],
    )?;
    Ok(s)
}

/// Store a preference: join the one that says the same (05 §10.3), or create it and settle a
/// conflict with an earlier one (§10.4).
#[allow(
    clippy::too_many_lines,
    reason = "one preference with its merge and conflict rules"
)]
pub fn write_preference(
    conn: &Connection,
    sim: &Similarity<'_>,
    convo: &Conv,
    d: &PrefDraft,
    created_by: &str,
    run_id: &str,
    now: i64,
) -> Result<PrefWrite> {
    if d.statement.trim().is_empty() {
        return Ok(PrefWrite::Dropped { why: "empty" });
    }
    let evidence = existing(conn, &d.evidence)?;
    if evidence.is_empty() {
        return Ok(PrefWrite::Dropped { why: "no_evidence" });
    }
    if deleted_by_person(conn, "preference", &evidence)? {
        return Ok(PrefWrite::Dropped {
            why: "deleted_by_person",
        });
    }
    let p = place(&d.scope, convo);
    let known = known_preferences(conn, &p)?;
    let texts: Vec<String> = known.iter().map(|k| k.text.clone()).collect();
    let scores = sim.to_each(&d.statement, &texts);
    let weight = f64::from(d.base);
    let same = scores
        .iter()
        .enumerate()
        .filter(|(_, s)| **s >= SAME_COSINE)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i);
    if let Some(i) = same {
        let k = &known[i];
        add_provenance(conn, "preference", &k.id, &evidence, weight, now)?;
        if !k.human {
            recompute_strength(conn, &k.id, now)?;
            conn.execute(
                "UPDATE preferences SET confidence = max(confidence, ?2), updated_at = ?3 WHERE id = ?1",
                params![k.id, stored(d.confidence), now],
            )?;
        }
        return Ok(PrefWrite::Joined { id: k.id.clone() });
    }
    let id = new_id("pref");
    conn.execute(
        "INSERT INTO preferences(id, statement, scope, scope_id, strength, confidence, status, created_at, \
           updated_at, created_by, run_id, topic, statement_src) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            d.statement.trim(),
            p.scope,
            p.scope_id,
            stored(strength(d.base, 1)),
            stored(d.confidence),
            now,
            created_by,
            run_id,
            d.topic,
            d.statement_src
        ],
    )?;
    add_provenance(conn, "preference", &id, &evidence, weight, now)?;
    recompute_strength(conn, &id, now)?;
    let (mut superseded, mut card) = (None, None);
    if d.takes_back {
        // the earlier wish it takes back: same topic, or close in meaning
        let topic = d.topic.as_deref().filter(|t| *t != "other");
        let old = known
            .iter()
            .zip(&scores)
            .filter(|(k, s)| {
                (topic.is_some() && k.topic.as_deref() == topic) || **s >= CONFLICT_COSINE
            })
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(k, _)| k);
        if let Some(old) = old {
            if old.human {
                if !inbox_open(conn, INBOX_PREFERENCE_CONFLICT, &old.id)? {
                    card = Some(inbox(
                        conn,
                        INBOX_PREFERENCE_CONFLICT,
                        ("preference", &old.id),
                        &json!({"title": "A new preference contradicts one of yours",
                                "statement": old.text, "other": id, "other_statement": d.statement}),
                        now,
                    )?);
                }
            } else {
                conn.execute(
                    "UPDATE preferences SET status = 'archived', superseded_by = ?2, updated_at = ?3 WHERE id = ?1",
                    params![old.id, id, now],
                )?;
                link(
                    conn,
                    ("preference", &id),
                    ("preference", &old.id),
                    "supersedes",
                    created_by,
                    run_id,
                    now,
                )?;
                superseded = Some(old.id.clone());
            }
        }
    }
    Ok(PrefWrite::Created {
        id,
        superseded,
        card,
    })
}

/// An option that was considered and rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alternative {
    /// The option ("Postgres").
    pub name: String,
    /// Why not, as stated; may be empty.
    pub why_not: String,
}

/// A decision as an extraction hands it on.
#[derive(Debug, Clone, PartialEq)]
pub struct DecDraft {
    /// Short title.
    pub title: String,
    /// What was chosen, one sentence.
    pub decision: String,
    /// Only reasons stated in the records.
    pub reasoning: String,
    /// Rejected options.
    pub alternatives: Vec<Alternative>,
    /// `global`, `space` or `project`.
    pub scope: String,
    /// The known decision (`dec_…`) this one overturns.
    pub reverses: Option<String>,
    /// Confidence of the extraction.
    pub confidence: f32,
    /// Checked evidence.
    pub evidence: Vec<Evidence>,
}

/// What became of a decision draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum DecWrite {
    /// A new decision.
    Created {
        /// `dec_…`
        id: String,
        /// The decision it reversed (now `reversed`).
        reversed: Option<String>,
        /// The decision it replaced (now archived, `superseded_by` set).
        superseded: Option<String>,
        /// The Inbox card written because the earlier decision is the person's.
        card: Option<String>,
        /// Dead ends written from its rejected alternatives (05 §13.1).
        dead_ends: Vec<String>,
    },
    /// The same decision existed; it got the evidence.
    Joined {
        /// `dec_…`
        id: String,
    },
    /// Not stored, with the reason.
    Dropped {
        /// `no_evidence`, `deleted_by_person`, `empty`.
        why: &'static str,
    },
}

struct KnownDecision {
    id: String,
    title: String,
    decision: String,
    status: String,
    human: bool,
}

fn known_decisions(conn: &Connection, p: &Place) -> Result<Vec<KnownDecision>> {
    let mut st = conn.prepare_cached(
        "SELECT id, title, decision, status FROM decisions \
          WHERE scope = ?1 AND scope_id IS ?2 ORDER BY decided_at, id",
    )?;
    let rows = st.query_map(params![p.scope, p.scope_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, decision, status) = row?;
        let human = human_touched(conn, "decision", "decisions", &id)?;
        if matches!(status.as_str(), "active" | "revisited") || human {
            out.push(KnownDecision {
                id,
                title,
                decision,
                status,
                human,
            });
        }
    }
    Ok(out)
}

fn decision_card(
    conn: &Connection,
    old: &KnownDecision,
    new_id_: &str,
    new_text: &str,
    relation: &str,
    now: i64,
) -> Result<Option<String>> {
    if inbox_open(conn, INBOX_DECISION_CONFLICT, &old.id)? {
        return Ok(None);
    }
    Ok(Some(inbox(
        conn,
        INBOX_DECISION_CONFLICT,
        ("decision", &old.id),
        &json!({"title": "A new decision changes one of yours", "decision": old.decision,
                "other": new_id_, "other_decision": new_text, "relation": relation}),
        now,
    )?))
}

/// Store a decision: join the one that says the same, or create it, mark what it overturns or
/// replaces (05 §11.2), and keep its rejected alternatives as dead ends (§13.1).
#[allow(clippy::too_many_lines, reason = "one decision with its status rules")]
pub fn write_decision(
    conn: &Connection,
    sim: &Similarity<'_>,
    convo: &Conv,
    d: &DecDraft,
    created_by: &str,
    run_id: &str,
    now: i64,
) -> Result<DecWrite> {
    if d.decision.trim().is_empty() || d.title.trim().is_empty() {
        return Ok(DecWrite::Dropped { why: "empty" });
    }
    let evidence = existing(conn, &d.evidence)?;
    if evidence.is_empty() {
        return Ok(DecWrite::Dropped { why: "no_evidence" });
    }
    if deleted_by_person(conn, "decision", &evidence)? {
        return Ok(DecWrite::Dropped {
            why: "deleted_by_person",
        });
    }
    let p = place(&d.scope, convo);
    let known = known_decisions(conn, &p)?;
    let overturns = match &d.reverses {
        Some(id) => conn
            .query_row("SELECT id FROM decisions WHERE id = ?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?,
        None => None,
    };
    if overturns.is_none() {
        let texts: Vec<String> = known.iter().map(|k| k.decision.clone()).collect();
        if let Some((i, _)) = sim.best(&d.decision, &texts, SAME_COSINE) {
            add_provenance(conn, "decision", &known[i].id, &evidence, 1.0, now)?;
            return Ok(DecWrite::Joined {
                id: known[i].id.clone(),
            });
        }
    }
    let decided_at: i64 = {
        let mut st = conn.prepare_cached("SELECT created_at FROM records WHERE id = ?1")?;
        let mut at = i64::MAX;
        for e in &evidence {
            at = at.min(st.query_row([&e.record_id], |r| r.get(0))?);
        }
        at
    };
    let alternatives: Vec<Value> = d
        .alternatives
        .iter()
        .filter(|a| !a.name.trim().is_empty())
        .map(|a| json!({"name": a.name.trim(), "option": a.name.trim(), "why_not": a.why_not.trim()}))
        .collect();
    let id = new_id("dec");
    conn.execute(
        "INSERT INTO decisions(id, title, decision, reasoning, alternatives, decided_at, decided_at_precision, \
           scope, scope_id, status, created_at, updated_at, created_by, run_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'day', ?7, ?8, 'active', ?9, ?9, ?10, ?11)",
        params![
            id,
            d.title.trim(),
            d.decision.trim(),
            d.reasoning.trim(),
            Value::Array(alternatives).to_string(),
            decided_at,
            p.scope,
            p.scope_id,
            now,
            created_by,
            run_id
        ],
    )?;
    add_provenance(conn, "decision", &id, &evidence, 1.0, now)?;
    let (mut reversed, mut superseded, mut card) = (None, None, None);
    if let Some(old_id) = overturns {
        let human = human_touched(conn, "decision", "decisions", &old_id)?;
        if human {
            let old = KnownDecision {
                decision: conn.query_row(
                    "SELECT decision FROM decisions WHERE id = ?1",
                    [&old_id],
                    |r| r.get(0),
                )?,
                id: old_id,
                title: String::new(),
                status: String::new(),
                human,
            };
            card = decision_card(conn, &old, &id, &d.decision, "reverses", now)?;
        } else {
            conn.execute(
                "UPDATE decisions SET status = 'reversed', superseded_by = ?2, updated_at = ?3 \
                  WHERE id = ?1 AND status IN ('active', 'revisited')",
                params![old_id, id, now],
            )?;
            conn.execute(
                "UPDATE decisions SET reverses = ?2 WHERE id = ?1",
                params![id, old_id],
            )?;
            link(
                conn,
                ("decision", &id),
                ("decision", &old_id),
                "supersedes",
                created_by,
                run_id,
                now,
            )?;
            reversed = Some(old_id);
        }
    } else {
        // the same question answered differently (a new version, another supplier): the title says
        // which question it is
        let titles: Vec<String> = known.iter().map(|k| k.title.clone()).collect();
        let old = sim
            .best(&d.title, &titles, SAME_COSINE)
            .map(|(i, _)| &known[i])
            .filter(|k| matches!(k.status.as_str(), "active" | "revisited") || k.human);
        if let Some(old) = old {
            if old.human {
                card = decision_card(conn, old, &id, &d.decision, "replaces", now)?;
            } else {
                conn.execute(
                    "UPDATE decisions SET status = 'archived', superseded_by = ?2, updated_at = ?3 WHERE id = ?1",
                    params![old.id, id, now],
                )?;
                link(
                    conn,
                    ("decision", &id),
                    ("decision", &old.id),
                    "supersedes",
                    created_by,
                    run_id,
                    now,
                )?;
                superseded = Some(old.id.clone());
            }
        }
    }
    // 05 §13.1: what was rejected, and why, must not be suggested again
    let mut dead_ends = Vec::new();
    for a in d
        .alternatives
        .iter()
        .filter(|a| !a.name.trim().is_empty() && !a.why_not.trim().is_empty())
    {
        let draft = crate::directions::store::DeadEndDraft {
            statement: a.name.trim().to_string(),
            reason: a.why_not.trim().to_string(),
            kind: "rejected_option".to_string(),
            direction_id: None,
            confidence: d.confidence,
            evidence: evidence.clone(),
        };
        let written = crate::directions::store::write_dead_end(
            conn, sim, convo, &draft, created_by, run_id, now,
        )?;
        if let Some(dead) = written.id() {
            link(
                conn,
                ("dead_end", dead),
                ("decision", &id),
                "derived_from",
                created_by,
                run_id,
                now,
            )?;
            if written.created() {
                dead_ends.push(dead.to_string());
            }
        }
    }
    Ok(DecWrite::Created {
        id,
        reversed,
        superseded,
        card,
        dead_ends,
    })
}

fn mentions(haystack_key: &str, name: &str) -> bool {
    let key = text_key(name);
    !key.is_empty() && format!(" {haystack_key} ").contains(&format!(" {key} "))
}

/// 05 §11.2 `revisited`: a later conversation talks about an alternative of a decision that is in
/// force, without deciding anew. Such a decision gets `status = 'revisited'` and `revisited_at` (the
/// moment of the message, so an imported conversation shows when the question came up again).
/// With an embedding provider the message must also be close to the decision (cosine ≥ 0.75);
/// without one, naming the alternative is enough. Returns the decisions marked.
pub fn revisit(
    conn: &Connection,
    sim: &Similarity<'_>,
    convo: &Conv,
    turns: &[Turn],
    now: i64,
) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT d.id, d.title, d.decision, d.alternatives FROM decisions d \
          WHERE d.status IN ('active', 'revisited') AND d.alternatives <> '[]' AND d.decided_at < ?1 \
            AND (d.scope = 'global' OR d.scope_id IS ?2 OR d.scope_id IS ?3) \
            AND NOT EXISTS (SELECT 1 FROM provenance p JOIN records r ON r.id = p.record_id \
                             WHERE p.object_type = 'decision' AND p.object_id = d.id AND r.conversation_id = ?4) \
          ORDER BY d.decided_at, d.id",
    )?;
    let rows = st
        .query_map(
            params![convo.started_at, convo.project_id, convo.space_id, convo.id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let users: Vec<(&Turn, String)> = turns
        .iter()
        .filter(|t| t.speaker == Speaker::User && !t.sealed)
        .map(|t| (t, text_key(&t.text)))
        .collect();
    let mut out = Vec::new();
    for (id, title, decision, alternatives) in rows {
        if human_touched(conn, "decision", "decisions", &id)? {
            continue;
        }
        let names: Vec<String> = serde_json::from_str::<Value>(&alternatives)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|a| a.get("name").or_else(|| a.get("option")))
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let about = format!("{title}: {decision}");
        let hit = users.iter().find(|(t, key)| {
            names.iter().any(|n| mentions(key, n))
                && (!sim.by_meaning()
                    || sim
                        .to_each(&about, std::slice::from_ref(&t.text))
                        .first()
                        .is_some_and(|s| *s >= REVISIT_COSINE))
        });
        if let Some((t, _)) = hit {
            conn.execute(
                "UPDATE decisions SET status = 'revisited', revisited_at = max(coalesce(revisited_at, 0), ?2), \
                   updated_at = ?3 WHERE id = ?1",
                params![id, t.at, now],
            )?;
            out.push(id);
        }
    }
    Ok(out)
}

/// What the lexicon proposes when no model reads the conversation.
#[derive(Debug, Clone)]
pub struct Proposal<'a> {
    /// `preference` or `decision`.
    pub kind: &'a str,
    /// The conversation it was found in.
    pub conversation_id: &'a str,
    /// The person's sentence, as written.
    pub statement: &'a str,
    /// The lexicon entry, or `yes_no`.
    pub signal: &'a str,
    /// `{"base": 0.9}` for a preference; `{"question": …, "answer": "no"}` for a short answer.
    pub detail: Value,
    /// Confidence of the proposal.
    pub confidence: f32,
    /// Where the words stand; the second part is the role (`statement` or `question`).
    pub evidence: Vec<(Evidence, &'a str)>,
}

fn add_candidate_evidence(
    conn: &Connection,
    id: &str,
    evidence: &[(Evidence, &str)],
) -> Result<()> {
    let mut st = conn.prepare_cached(
        "INSERT OR IGNORE INTO memory_candidate_evidence(candidate_id, record_id, quote_start, quote_end, role) \
         SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM records WHERE id = ?2)",
    )?;
    for (e, role) in evidence {
        st.execute(params![
            id,
            e.record_id,
            int(e.quote_start),
            int(e.quote_end),
            role
        ])?;
    }
    Ok(())
}

/// Propose a preference or decision to the person (05 §2.2, No AI): a candidate with a card in the
/// Inbox, never active by itself. The same words proposed before — open, accepted or dismissed — are
/// not proposed again (an open candidate gets the new evidence); neither are words a preference or
/// decision already rests on. Returns the id of a new candidate.
pub fn propose(
    conn: &Connection,
    p: &Proposal<'_>,
    run_id: &str,
    now: i64,
) -> Result<Option<String>> {
    let key = text_key(p.statement);
    let own: Vec<&Evidence> = p
        .evidence
        .iter()
        .filter(|(_, role)| *role == "statement")
        .map(|(e, _)| e)
        .collect();
    if key.is_empty() || own.is_empty() {
        return Ok(None);
    }
    if let Some((id, status)) = conn
        .query_row(
            "SELECT id, status FROM memory_candidates WHERE kind = ?1 AND text_key = ?2",
            params![p.kind, key],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        if status == "open" {
            add_candidate_evidence(conn, &id, &p.evidence)?;
        }
        return Ok(None);
    }
    let mut seen = conn.prepare_cached(
        "SELECT 1 FROM provenance WHERE object_type = ?1 AND record_id = ?2 \
            AND quote_start < ?4 AND quote_end > ?3",
    )?;
    for e in &own {
        if seen.exists(params![
            p.kind,
            e.record_id,
            int(e.quote_start),
            int(e.quote_end)
        ])? {
            return Ok(None);
        }
    }
    let id = new_id("mcd");
    conn.execute(
        "INSERT INTO memory_candidates(id, kind, conversation_id, statement, text_key, signal, detail_json, \
           confidence, run_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            p.kind,
            p.conversation_id,
            p.statement.trim(),
            key,
            p.signal,
            p.detail.to_string(),
            stored(p.confidence),
            run_id,
            now
        ],
    )?;
    add_candidate_evidence(conn, &id, &p.evidence)?;
    let (card_kind, title) = if p.kind == "preference" {
        (INBOX_PREFERENCE, "Is this how you always want it?")
    } else {
        (INBOX_DECISION, "Did you decide this?")
    };
    let card = inbox(
        conn,
        card_kind,
        ("memory_candidate", &id),
        &json!({"title": title, "statement": p.statement.trim(), "signal": p.signal,
                "detail": p.detail, "conversation": p.conversation_id,
                "record": own[0].record_id}),
        now,
    )?;
    conn.execute(
        "UPDATE memory_candidates SET inbox_id = ?2 WHERE id = ?1",
        params![id, card],
    )?;
    Ok(Some(id))
}

/// A candidate, as a view shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    /// `mcd_…`
    pub id: String,
    /// `preference` or `decision`.
    pub kind: String,
    /// The conversation it was found in.
    pub conversation_id: Option<String>,
    /// The person's sentence.
    pub statement: String,
    /// The lexicon entry, or `yes_no`.
    pub signal: String,
    /// What the signal stage knows about it.
    pub detail: Value,
    /// `open`, `accepted`, `dismissed`.
    pub status: String,
    /// The preference or decision it became.
    pub object_id: Option<String>,
    /// Its card.
    pub inbox_id: Option<String>,
    /// Where its words stand (role `statement`), then the question it answers.
    pub evidence: Vec<Evidence>,
}

/// Read one candidate.
pub fn candidate(conn: &Connection, id: &str) -> Result<Option<Candidate>> {
    let Some(mut c) = conn
        .query_row(
            "SELECT id, kind, conversation_id, statement, signal, detail_json, status, object_id, inbox_id \
               FROM memory_candidates WHERE id = ?1",
            [id],
            |r| {
                Ok(Candidate {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    conversation_id: r.get(2)?,
                    statement: r.get(3)?,
                    signal: r.get(4)?,
                    detail: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(Value::Null),
                    status: r.get(6)?,
                    object_id: r.get(7)?,
                    inbox_id: r.get(8)?,
                    evidence: Vec::new(),
                })
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut st = conn.prepare_cached(
        "SELECT record_id, quote_start, quote_end FROM memory_candidate_evidence \
          WHERE candidate_id = ?1 ORDER BY role DESC, record_id, quote_start",
    )?;
    let rows = st.query_map([id], |r| {
        Ok(Evidence {
            record_id: r.get(0)?,
            quote_start: usize::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
            quote_end: usize::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
        })
    })?;
    c.evidence = rows.collect::<std::result::Result<_, _>>()?;
    Ok(Some(c))
}

/// The open candidates, oldest first.
pub fn open_candidates(conn: &Connection) -> Result<Vec<Candidate>> {
    let ids: Vec<String> = conn
        .prepare_cached(
            "SELECT id FROM memory_candidates WHERE status = 'open' ORDER BY created_at, id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.extend(candidate(conn, &id)?);
    }
    Ok(out)
}

fn close_candidate(
    conn: &Connection,
    c: &Candidate,
    status: &str,
    object: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE memory_candidates SET status = ?2, object_id = ?3, decided_at = ?4 WHERE id = ?1",
        params![c.id, status, object, now],
    )?;
    if let Some(card) = &c.inbox_id {
        conn.execute(
            "UPDATE inbox_items SET status = ?2, resolved_at = ?3, resolution = ?4 WHERE id = ?1 AND status = 'open'",
            params![
                card,
                if status == "accepted" { "resolved" } else { "dismissed" },
                now,
                json!({"candidate": status, "object": object}).to_string()
            ],
        )?;
    }
    Ok(())
}

/// The person says yes to a candidate: it becomes a preference or decision that is theirs
/// (`created_by = 'user'`), in their words or in the wording they give (`wording`), with the
/// candidate's evidence. Returns the id of the new object; `None` when the candidate is not open or
/// its records are gone.
pub fn accept(
    conn: &Connection,
    candidate_id: &str,
    wording: Option<&str>,
    now: i64,
) -> Result<Option<String>> {
    let Some(c) = candidate(conn, candidate_id)?.filter(|c| c.status == "open") else {
        return Ok(None);
    };
    let evidence = existing(conn, &c.evidence)?;
    let Some(first) = evidence.first() else {
        return Ok(None);
    };
    let text = wording.map_or(c.statement.as_str(), str::trim);
    let run: Option<String> = conn.query_row(
        "SELECT run_id FROM memory_candidates WHERE id = ?1",
        [&c.id],
        |r| r.get(0),
    )?;
    let convo = match &c.conversation_id {
        Some(id) => crate::lessons::store::conversation(conn, id)?,
        None => None,
    };
    let id = if c.kind == "preference" {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a strength between 0 and 1"
        )]
        let base = c
            .detail
            .get("base")
            .and_then(Value::as_f64)
            .unwrap_or(f64::from(super::signals::BASE_CLEAR)) as f32;
        let id = new_id("pref");
        conn.execute(
            "INSERT INTO preferences(id, statement, scope, scope_id, strength, confidence, status, created_at, \
               updated_at, created_by, run_id, statement_src) \
             VALUES (?1, ?2, 'global', NULL, ?3, 1.0, 'active', ?4, ?4, 'user', ?5, ?6)",
            params![id, text, stored(strength(base, 1)), now, run, c.statement],
        )?;
        add_provenance(conn, "preference", &id, &evidence, f64::from(base), now)?;
        id
    } else {
        let p = convo.as_ref().map_or(
            Place {
                scope: "global",
                scope_id: None,
            },
            |convo| place("project", convo),
        );
        let decided_at: i64 = conn.query_row(
            "SELECT created_at FROM records WHERE id = ?1",
            [&first.record_id],
            |r| r.get(0),
        )?;
        let question = c.detail.get("question").and_then(Value::as_str);
        let id = new_id("dec");
        conn.execute(
            "INSERT INTO decisions(id, title, decision, decided_at, decided_at_precision, scope, scope_id, status, \
               created_at, updated_at, created_by, run_id) \
             VALUES (?1, ?2, ?3, ?4, 'day', ?5, ?6, 'active', ?7, ?7, 'user', ?8)",
            params![
                id,
                clip(question.unwrap_or(text), 80),
                text,
                decided_at,
                p.scope,
                p.scope_id,
                now,
                run
            ],
        )?;
        add_provenance(conn, "decision", &id, &evidence, 1.0, now)?;
        id
    };
    close_candidate(conn, &c, "accepted", Some(&id), now)?;
    Ok(Some(id))
}

/// The person says no to a candidate: it is closed and the same words are never proposed again.
pub fn dismiss(conn: &Connection, candidate_id: &str, now: i64) -> Result<bool> {
    let Some(c) = candidate(conn, candidate_id)?.filter(|c| c.status == "open") else {
        return Ok(false);
    };
    close_candidate(conn, &c, "dismissed", None, now)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convo(project: Option<&str>, space: Option<&str>) -> Conv {
        Conv {
            id: "conv_X".into(),
            project_id: project.map(str::to_string),
            project: None,
            space_id: space.map(str::to_string),
            space: None,
            started_at: 0,
            ended_at: 0,
        }
    }

    #[test]
    fn strength_follows_the_formula_of_10_3() {
        assert!((strength(0.9, 1) - 0.9).abs() < 1e-6);
        assert!((strength(0.7, 1) - 0.7).abs() < 1e-6);
        assert!((strength(0.7, 2) - 0.85).abs() < 1e-6);
        assert!((strength(0.5, 3) - 0.8).abs() < 1e-6);
        // clamp01
        assert!((strength(0.9, 2) - 1.0).abs() < 1e-6);
        assert!((strength(0.5, 0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_scope_needs_its_place_or_widens() {
        let both = convo(Some("prj_A"), Some("spc_B"));
        assert_eq!(place("project", &both).scope_id.as_deref(), Some("prj_A"));
        assert_eq!(
            (place("space", &both).scope, place("space", &both).scope_id),
            ("space", Some("spc_B".to_string()))
        );
        assert_eq!(place("global", &both).scope, "global");
        let only_space = convo(None, Some("spc_B"));
        assert_eq!(place("project", &only_space).scope, "space");
        let none = convo(None, None);
        assert_eq!(
            (
                place("project", &none).scope,
                place("project", &none).scope_id
            ),
            ("global", None)
        );
        assert_eq!(place("nonsense", &both).scope, "global");
    }

    #[test]
    fn an_alternative_is_found_as_whole_words() {
        let key = text_key("sollten wir nicht doch Electron nehmen?");
        assert!(mentions(&key, "Electron"));
        assert!(!mentions(&key, "Elect"));
        assert!(mentions(
            &text_key("what about React Native"),
            "react native"
        ));
        assert!(!mentions(&key, ""));
    }
}
