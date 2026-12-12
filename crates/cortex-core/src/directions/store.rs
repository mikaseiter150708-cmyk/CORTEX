//! What step 5.9 writes (05 §13.4): directions with the date they first came up, dead ends with
//! their reason, outcomes as sealed ledger entries, and the lifeline of a direction.
//!
//! Records are only read here. A direction is written once: when the same thought comes up again
//! (a known id, or a statement at cosine ≥ 0.88 in the same space or project) the row gets the new
//! evidence and keeps the ledger entry of its earliest evidence as `first_seq`. Its status changes
//! only through an outcome, and every outcome is a new ledger entry `op = outcome` whose
//! `refers_to_seq` is that `first_seq`; the statement is never reworded.
//!
//! Where 03 and 05 name results differently: 05 §13.2 knows `disproved` and `partially`, the table
//! `outcomes` of 03 has `refuted` and no partial result. `disproved` is stored as `refuted`;
//! `partially` as `implemented` with `outcomes.detail = 'partially'`.

use crate::ids::new_id;
use crate::ledger::{AppendRequest, Ledger};
use crate::lessons::store::Conv;
use crate::lessons::text::clip;
use crate::prefs::plumbing::{
    add_provenance, deleted_by_person, existing, human_touched, inbox, int, link, stored, Evidence,
    Similarity,
};
use crate::Result;
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::json;

/// From this similarity two statements are the same direction or dead end (05 §13.4).
pub const SAME_COSINE: f32 = 0.88;
/// From this similarity a new record may be about an open direction (05 §13.4, J9).
pub const OUTCOME_COSINE: f32 = 0.72;
/// From this confidence an outcome is recorded without asking (05 §13.4).
pub const OUTCOME_AUTO: f32 = 0.8;
/// From this confidence the person is asked (05 §13.4).
pub const OUTCOME_ASK: f32 = 0.6;
/// Longest statement (05 §13.2).
pub const STATEMENT_CHARS: usize = 240;
/// Longest reason (05 §13.2).
pub const REASON_CHARS: usize = 300;
/// Inbox kind: "Did this idea work out?" (05 §13.4).
pub const INBOX_OUTCOME: &str = "outcome_check";
/// The answers the card offers.
pub const OUTCOME_OPTIONS: [&str; 5] = [
    "implemented",
    "confirmed",
    "disproved",
    "dropped",
    "not_yet",
];

/// Where the evidence of an object was sealed and when it was said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seals {
    /// Smallest ledger seq of the evidence, with its record.
    first_seq: i64,
    /// Latest moment of the evidence.
    last_at: i64,
}

fn seals(conn: &Connection, evidence: &[Evidence]) -> Result<Option<(Seals, String)>> {
    let mut st = conn.prepare_cached("SELECT ledger_seq, created_at FROM records WHERE id = ?1")?;
    let mut first: Option<(i64, String)> = None;
    let mut last_at = i64::MIN;
    for e in evidence {
        let (seq, at): (Option<i64>, i64) =
            st.query_row([&e.record_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        last_at = last_at.max(at);
        if let Some(seq) = seq {
            if first.as_ref().is_none_or(|f| seq < f.0) {
                first = Some((seq, e.record_id.clone()));
            }
        }
    }
    Ok(first.map(|(first_seq, id)| (Seals { first_seq, last_at }, id)))
}

/// A direction as an extraction hands it on.
#[derive(Debug, Clone, PartialEq)]
pub struct DirectionDraft {
    /// One sentence that makes sense without the conversation.
    pub statement: String,
    /// `hypothesis`, `idea`, `question` or `plan`.
    pub kind: String,
    /// `human`, `machine` or `joint`.
    pub author: String,
    /// The known direction (`dir_…`) this is, raised again.
    pub known: Option<String>,
    /// Confidence of the extraction.
    pub confidence: f32,
    /// Checked evidence.
    pub evidence: Vec<Evidence>,
}

/// What became of a draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Written {
    /// A new row.
    Created {
        /// Its id.
        id: String,
    },
    /// The same thought existed; it got the evidence.
    Joined {
        /// Its id.
        id: String,
    },
    /// Not stored, with the reason.
    Dropped {
        /// `no_evidence`, `deleted_by_person`, `empty`, `unsealed`, `no_reason`.
        why: &'static str,
    },
}

impl Written {
    /// The row the draft ended in.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        match self {
            Written::Created { id } | Written::Joined { id } => Some(id),
            Written::Dropped { .. } => None,
        }
    }

    /// A new row was written.
    #[must_use]
    pub fn created(&self) -> bool {
        matches!(self, Written::Created { .. })
    }
}

/// Rows of the same space or project (rows without either meet conversations without either).
fn in_place(conn: &Connection, table: &str, convo: &Conv) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT id, statement FROM {table} \
          WHERE space_id IS ?1 OR (project_id IS NOT NULL AND project_id IS ?2) ORDER BY first_seq, id"
    ))?;
    let rows = st.query_map(params![convo.space_id, convo.project_id], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Store a direction (05 §13.4): the same thought raised again gets the evidence and keeps its
/// earliest ledger entry; a new one starts `open` with `first_seq` = the entry of its evidence.
pub fn write_direction(
    conn: &Connection,
    sim: &Similarity<'_>,
    convo: &Conv,
    d: &DirectionDraft,
    created_by: &str,
    run_id: &str,
    now: i64,
) -> Result<Written> {
    let statement = clip(d.statement.trim(), STATEMENT_CHARS);
    if statement.is_empty() {
        return Ok(Written::Dropped { why: "empty" });
    }
    let evidence = existing(conn, &d.evidence)?;
    if evidence.is_empty() {
        return Ok(Written::Dropped { why: "no_evidence" });
    }
    if deleted_by_person(conn, "direction", &evidence)? {
        return Ok(Written::Dropped {
            why: "deleted_by_person",
        });
    }
    let Some((seal, first_record)) = seals(conn, &evidence)? else {
        return Ok(Written::Dropped { why: "unsealed" });
    };
    let known: Option<String> = match &d.known {
        Some(id) => conn
            .query_row("SELECT id FROM directions WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?,
        None => None,
    };
    let same = if let Some(id) = known {
        Some(id)
    } else {
        let rows = in_place(conn, "directions", convo)?;
        let texts: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
        sim.best(&statement, &texts, SAME_COSINE)
            .map(|(i, _)| rows[i].0.clone())
    };
    if let Some(id) = same {
        let fresh = add_provenance(conn, "direction", &id, &evidence, 1.0, now)?;
        // the date of first appearance follows the evidence, whoever wrote the row
        conn.execute(
            "UPDATE directions SET first_record_id = CASE WHEN ?2 < first_seq THEN ?3 ELSE first_record_id END, \
               first_seq = min(first_seq, ?2), last_seen = max(coalesce(last_seen, 0), ?4), updated_at = ?5 \
             WHERE id = ?1",
            params![id, seal.first_seq, first_record, seal.last_at, now],
        )?;
        if fresh > 0 {
            for e in &evidence {
                link(
                    conn,
                    ("direction", &id),
                    ("record", &e.record_id),
                    "relates_to",
                    created_by,
                    run_id,
                    now,
                )?;
            }
        }
        return Ok(Written::Joined { id });
    }
    let id = new_id("dir");
    conn.execute(
        "INSERT INTO directions(id, statement, kind, space_id, project_id, first_seq, first_record_id, status, \
           last_seen, created_at, updated_at, created_by, run_id, author, confidence) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?9, ?9, ?10, ?11, ?12, ?13)",
        params![
            id,
            statement,
            d.kind,
            convo.space_id,
            convo.project_id,
            seal.first_seq,
            first_record,
            seal.last_at,
            now,
            created_by,
            run_id,
            d.author,
            stored(d.confidence)
        ],
    )?;
    add_provenance(conn, "direction", &id, &evidence, 1.0, now)?;
    Ok(Written::Created { id })
}

/// A dead end as an extraction hands it on.
#[derive(Debug, Clone, PartialEq)]
pub struct DeadEndDraft {
    /// What was tried or considered.
    pub statement: String,
    /// Why it failed or was dropped. Empty: no dead end.
    pub reason: String,
    /// `failed_attempt`, `rejected_option`, `abandoned_plan` or `disproved_hypothesis`.
    pub kind: String,
    /// The direction (`dir_…`) it ends.
    pub direction_id: Option<String>,
    /// Confidence of the extraction.
    pub confidence: f32,
    /// Checked evidence.
    pub evidence: Vec<Evidence>,
}

/// Store a dead end with its reason. The same dead end found again gets the evidence. Dead ends
/// have no status and are never archived by a run (05 §13.4).
pub fn write_dead_end(
    conn: &Connection,
    sim: &Similarity<'_>,
    convo: &Conv,
    d: &DeadEndDraft,
    created_by: &str,
    run_id: &str,
    now: i64,
) -> Result<Written> {
    let statement = clip(d.statement.trim(), STATEMENT_CHARS);
    let reason = clip(d.reason.trim(), REASON_CHARS);
    if statement.is_empty() {
        return Ok(Written::Dropped { why: "empty" });
    }
    if reason.is_empty() {
        return Ok(Written::Dropped { why: "no_reason" });
    }
    let evidence = existing(conn, &d.evidence)?;
    if evidence.is_empty() {
        return Ok(Written::Dropped { why: "no_evidence" });
    }
    if deleted_by_person(conn, "dead_end", &evidence)? {
        return Ok(Written::Dropped {
            why: "deleted_by_person",
        });
    }
    let Some((seal, _)) = seals(conn, &evidence)? else {
        return Ok(Written::Dropped { why: "unsealed" });
    };
    let rows = in_place(conn, "dead_ends", convo)?;
    let texts: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
    if let Some((i, _)) = sim.best(&statement, &texts, SAME_COSINE) {
        let id = rows[i].0.clone();
        add_provenance(conn, "dead_end", &id, &evidence, 1.0, now)?;
        if !human_touched(conn, "dead_end", "dead_ends", &id)? {
            conn.execute(
                "UPDATE dead_ends SET first_seq = min(first_seq, ?2), updated_at = ?3 WHERE id = ?1",
                params![id, seal.first_seq, now],
            )?;
        }
        return Ok(Written::Joined { id });
    }
    let direction: Option<String> = match &d.direction_id {
        Some(id) => conn
            .query_row("SELECT id FROM directions WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?,
        None => None,
    };
    let id = new_id("dead");
    conn.execute(
        "INSERT INTO dead_ends(id, statement, reason, direction_id, space_id, project_id, first_seq, created_at, \
           updated_at, created_by, run_id, kind, confidence) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            statement,
            reason,
            direction,
            convo.space_id,
            convo.project_id,
            seal.first_seq,
            now,
            created_by,
            run_id,
            d.kind,
            stored(d.confidence)
        ],
    )?;
    add_provenance(conn, "dead_end", &id, &evidence, 1.0, now)?;
    Ok(Written::Created { id })
}

/// An outcome as an extraction (or the person) hands it on.
#[derive(Debug, Clone, PartialEq)]
pub struct OutcomeDraft {
    /// The direction (`dir_…`).
    pub direction_id: String,
    /// `implemented`, `confirmed`, `disproved`, `dropped` or `partially` (05 §13.2).
    pub result: String,
    /// What happened.
    pub summary: String,
    /// Confidence of the extraction.
    pub confidence: f32,
    /// Checked evidence.
    pub evidence: Vec<Evidence>,
}

/// The status a result moves a direction to (05 §13.4), the value of `outcomes.result` (03) and the
/// word kept in `outcomes.detail` when 03 has none for it.
#[must_use]
pub fn transition(result: &str) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    Some(match result {
        "implemented" => ("tested", "implemented", None),
        "partially" => ("tested", "implemented", Some("partially")),
        "confirmed" => ("held", "confirmed", None),
        "disproved" | "refuted" => ("failed", "refuted", None),
        "dropped" => ("dropped", "dropped", None),
        _ => return None,
    })
}

/// What became of an outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Recorded {
    /// Sealed and stored.
    Sealed {
        /// `out_…`
        id: String,
        /// The ledger entry `op = outcome`.
        seq: u64,
        /// The direction's new status.
        status: &'static str,
    },
    /// Not recorded, with the reason.
    Skipped {
        /// `unknown_direction`, `unknown_result`, `committed` (a prediction: only the person
        /// resolves it), `no_evidence`, `known`, `first_entry_gone`.
        why: &'static str,
    },
}

/// Record what became of a direction (05 §13.4): a new ledger entry `op = outcome` whose
/// `refers_to_seq` is the direction's `first_seq`, a row in `outcomes` with its evidence, and the
/// direction's new status with `outcome_seq`. The direction's words are not touched.
///
/// Must run inside `BEGIN IMMEDIATE` (it appends to the ledger). `detected_by` is `ai`, `agent` or
/// `user`; an outcome the person gives needs no evidence.
#[allow(
    clippy::too_many_lines,
    reason = "the checks of 05 §13.4 and spec 24 §5, then one seal"
)]
pub fn record_outcome(
    conn: &Connection,
    ledger: &Ledger<'_>,
    d: &OutcomeDraft,
    detected_by: &str,
    actor: &str,
    run_id: Option<&str>,
    now: i64,
) -> Result<Recorded> {
    let Some((status, result, detail)) = transition(&d.result) else {
        return Ok(Recorded::Skipped {
            why: "unknown_result",
        });
    };
    let Some(first_seq) = conn
        .query_row(
            "SELECT first_seq FROM directions WHERE id = ?1",
            [&d.direction_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(Recorded::Skipped {
            why: "unknown_direction",
        });
    };
    // spec 24 §5 (J9 exception): a hypothesis with a check date gets its result only from the
    // person; a model or an agent can only put the question into the Inbox
    if detected_by != "user" && super::predict::committed(conn, &d.direction_id)? {
        return Ok(Recorded::Skipped { why: "committed" });
    }
    let evidence = existing(conn, &d.evidence)?;
    if evidence.is_empty() && detected_by != "user" {
        return Ok(Recorded::Skipped { why: "no_evidence" });
    }
    // one outcome per direction and piece of evidence: a second look at a conversation adds nothing
    let mut seen = conn.prepare_cached(
        "SELECT 1 FROM outcomes o JOIN provenance p ON p.object_type = 'outcome' AND p.object_id = o.id \
          WHERE o.direction_id = ?1 AND p.record_id = ?2",
    )?;
    for e in &evidence {
        if seen.exists(params![d.direction_id, e.record_id])? {
            return Ok(Recorded::Skipped { why: "known" });
        }
    }
    let Some(target) = conn
        .query_row(
            "SELECT entry_id FROM ledger_entries WHERE seq = ?1 AND forgotten_at IS NULL",
            [first_seq],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(Recorded::Skipped {
            why: "first_entry_gone",
        });
    };
    let summary = clip(d.summary.trim(), STATEMENT_CHARS);
    let appended = ledger.append(
        conn,
        &AppendRequest {
            envelope: Envelope {
                payload_type: "outcome".into(),
                text: cortex_verify::hash::normalize(&summary),
                target_entry_id: Some(target),
                result: Some(status.into()),
                ..Envelope::default()
            },
            op: "outcome".into(),
            author: if detected_by == "user" {
                "human".into()
            } else {
                "machine".into()
            },
            actor: (detected_by != "user").then(|| actor.to_string()),
            record_id: None,
            object_id: Some(d.direction_id.clone()),
            refers_to_seq: u64::try_from(first_seq).ok(),
            reaction: None,
            claimed_at_ms: None,
            payload_json: None,
        },
    )?;
    let seq = i64::try_from(appended.seq).unwrap_or(i64::MAX);
    let id = new_id("out");
    let records: Vec<&str> = evidence.iter().map(|e| e.record_id.as_str()).collect();
    conn.execute(
        "INSERT INTO outcomes(id, direction_id, result, evidence, note, ledger_seq, detected_by, created_at, \
           run_id, confidence, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            d.direction_id,
            result,
            json!(records).to_string(),
            summary,
            seq,
            detected_by,
            now,
            run_id,
            stored(d.confidence),
            detail
        ],
    )?;
    add_provenance(conn, "outcome", &id, &evidence, 1.0, now)?;
    conn.execute(
        "UPDATE directions SET status = ?2, outcome_seq = ?3, updated_at = ?4 WHERE id = ?1",
        params![d.direction_id, status, seq, now],
    )?;
    Ok(Recorded::Sealed {
        id,
        seq: appended.seq,
        status,
    })
}

/// An open direction a new record may be about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    /// `dir_…`
    pub id: String,
    /// Its statement.
    pub statement: String,
    /// Ledger entry of its first evidence.
    pub first_seq: i64,
}

/// The open directions of a conversation's space or project (05 §13.3 `<context>`, §13.4 J9),
/// oldest first.
pub fn open_in(conn: &Connection, convo: &Conv, limit: usize) -> Result<Vec<Open>> {
    let mut st = conn.prepare_cached(
        "SELECT id, statement, first_seq FROM directions \
          WHERE status = 'open' AND (space_id IS ?1 OR (project_id IS NOT NULL AND project_id IS ?2)) \
          ORDER BY first_seq, id LIMIT ?3",
    )?;
    let rows = st.query_map(params![convo.space_id, convo.project_id, int(limit)], |r| {
        Ok(Open {
            id: r.get(0)?,
            statement: r.get(1)?,
            first_seq: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Ask the person "Did this idea work out?" (05 §13.4): one card per direction and record, whatever
/// became of an earlier one. A hypothesis with a check date is asked "Did it hold?" instead
/// (spec 24 §5). Returns the id of a new card.
pub fn ask_outcome(
    conn: &Connection,
    direction_id: &str,
    e: &Evidence,
    suggested: Option<&str>,
    confidence: Option<f32>,
    now: i64,
) -> Result<Option<String>> {
    if super::predict::committed(conn, direction_id)? {
        return super::predict::ask_early(conn, direction_id, e, suggested, confidence, now);
    }
    let asked = conn
        .prepare_cached(
            "SELECT 1 FROM inbox_items WHERE kind = ?1 AND object_id = ?2 \
                AND json_extract(payload_json, '$.record') = ?3",
        )?
        .exists(params![INBOX_OUTCOME, direction_id, e.record_id])?;
    if asked {
        return Ok(None);
    }
    let statement: String = conn.query_row(
        "SELECT statement FROM directions WHERE id = ?1",
        [direction_id],
        |r| r.get(0),
    )?;
    Ok(Some(inbox(
        conn,
        INBOX_OUTCOME,
        ("direction", direction_id),
        &json!({"title": "Did this idea work out?", "statement": statement, "record": e.record_id,
                "quote_start": e.quote_start, "quote_end": e.quote_end, "suggested": suggested,
                "confidence": confidence.map(stored), "options": OUTCOME_OPTIONS}),
        now,
    )?))
}

/// One point on the lifeline of a direction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LifeEvent {
    /// When it happened (the record's moment; for an outcome, when it was sealed).
    pub at: i64,
    /// `raised`, `mentioned`, `dead_end`, or the status an outcome led to (`tested`, `held`,
    /// `failed`, `dropped`).
    pub what: String,
    /// The ledger entry, where there is one.
    pub seq: Option<i64>,
    /// The record, the dead end or the outcome behind it.
    pub object_id: String,
    /// What an outcome or dead end says.
    pub note: Option<String>,
}

/// The lifeline of a direction (05 §13.4): when it first came up, each time it came up again, what
/// became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lifeline {
    /// `dir_…`
    pub id: String,
    /// Its statement, as first written.
    pub statement: String,
    /// `open`, `tested`, `held`, `failed`, `dropped`.
    pub status: String,
    /// Ledger entry of its earliest evidence.
    pub first_seq: i64,
    /// When that entry was sealed ("sealed since").
    pub sealed_at: Option<i64>,
    /// The earliest date any evidence claims ("first raised … (claimed)"); differs from `sealed_at`
    /// when the thought was found in an import of older conversations.
    pub first_claimed_at: Option<i64>,
    /// The points, in the order of time.
    pub events: Vec<LifeEvent>,
}

/// Read the lifeline of one direction.
#[allow(clippy::too_many_lines, reason = "three kinds of points on one line")]
pub fn lifeline(conn: &Connection, id: &str) -> Result<Option<Lifeline>> {
    let Some((statement, status, first_seq)) = conn
        .query_row(
            "SELECT statement, status, first_seq FROM directions WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let sealed_at: Option<i64> = conn
        .query_row(
            "SELECT sealed_at FROM ledger_entries WHERE seq = ?1",
            [first_seq],
            |r| r.get(0),
        )
        .optional()?;
    let mut events: Vec<LifeEvent> = Vec::new();
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT r.id, r.created_at, r.ledger_seq FROM provenance p JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = 'direction' AND p.object_id = ?1 ORDER BY r.created_at, r.num",
    )?;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<i64>>(2)?,
        ))
    })?;
    for (i, row) in rows.enumerate() {
        let (record, at, seq) = row?;
        events.push(LifeEvent {
            at,
            what: if i == 0 { "raised" } else { "mentioned" }.to_string(),
            seq,
            object_id: record,
            note: None,
        });
    }
    let first_claimed_at = events.first().map(|e| e.at);
    let mut st = conn.prepare_cached(
        "SELECT o.id, l.sealed_at, o.ledger_seq, o.result, o.detail, o.note \
           FROM outcomes o JOIN ledger_entries l ON l.seq = o.ledger_seq WHERE o.direction_id = ?1",
    )?;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    })?;
    for row in rows {
        let (out, at, seq, result, detail, note) = row?;
        let what = transition(detail.as_deref().unwrap_or(&result)).map_or("tested", |t| t.0);
        events.push(LifeEvent {
            at,
            what: what.to_string(),
            seq: Some(seq),
            object_id: out,
            note,
        });
    }
    let mut st = conn.prepare_cached(
        "SELECT d.id, d.first_seq, d.reason, coalesce((SELECT l.sealed_at FROM ledger_entries l WHERE l.seq = d.first_seq), d.created_at) \
           FROM dead_ends d WHERE d.direction_id = ?1",
    )?;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    for row in rows {
        let (dead, seq, reason, at) = row?;
        events.push(LifeEvent {
            at,
            what: "dead_end".to_string(),
            seq: Some(seq),
            object_id: dead,
            note: Some(reason),
        });
    }
    events.sort_by_key(|e| (e.at, e.seq));
    Ok(Some(Lifeline {
        id: id.to_string(),
        statement,
        status,
        first_seq,
        sealed_at,
        first_claimed_at,
        events,
    }))
}

/// Has a person written or marked this direction?
pub fn direction_is_human(conn: &Connection, id: &str) -> Result<bool> {
    human_touched(conn, "direction", "directions", id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_map_to_status_and_to_the_values_of_03() {
        assert_eq!(
            transition("implemented"),
            Some(("tested", "implemented", None))
        );
        assert_eq!(
            transition("partially"),
            Some(("tested", "implemented", Some("partially")))
        );
        assert_eq!(transition("confirmed"), Some(("held", "confirmed", None)));
        assert_eq!(transition("disproved"), Some(("failed", "refuted", None)));
        assert_eq!(transition("dropped"), Some(("dropped", "dropped", None)));
        assert_eq!(transition("not_yet"), None);
        // every status is a result the ledger envelope knows (06 §1.4)
        for r in [
            "implemented",
            "partially",
            "confirmed",
            "disproved",
            "dropped",
        ] {
            let status = transition(r).map(|t| t.0).unwrap_or_default();
            assert!(
                cortex_verify::envelope::RESULTS.contains(&status),
                "{status}"
            );
        }
    }
}
