//! What the lessons step reads from and writes to the record: the turns of a conversation, signals,
//! correction moments, candidates, lessons with their evidence and events — and the marks a person
//! left on a lesson, which no run overrides.
//!
//! Records are only ever read here. Every lesson written has `provenance` rows that name the records
//! and the character offsets of the words that led to it; a candidate whose records are gone is
//! dropped, not stored.

use super::merge::{self, Confirmation, Scoped};
use super::signals::{Found, Moment, Speaker, Turn};
use super::{Draft, Evidence, Polarity, Severity};
use crate::embed::{dequantize, from_le_bytes, Embedder};
use crate::ids::new_id;
use crate::ingest::chunk::Tokens;
use crate::llm::AiAccess;
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A conversation counts as resting ten minutes after its last message (05 §1.2).
pub const REST_MS: i64 = 10 * 60_000;
/// A new start within this time after an abandoned conversation counts (§8.3 `abandon`).
pub const RESTART_MS: i64 = 30 * 60_000;
/// Most examples a lesson keeps (§9.2).
pub const MAX_EXAMPLES: usize = 4;
/// Inbox kind: two rules disagree (§9.1).
pub const INBOX_CONFLICT: &str = "lesson_conflict";
/// Inbox kind: a run would word a lesson differently than the person did (§9.2).
pub const INBOX_WORDING: &str = "lesson_update";
/// Inbox kind: a rule the person archived was corrected again.
pub const INBOX_ARCHIVED: &str = "lesson_archived_corrected";

/// A confidence as it is stored: six decimals, so 0.4 is 0.4 and not the nearest `f32`.
fn stored(confidence: f32) -> f64 {
    (f64::from(confidence) * 1e6).round() / 1e6
}

fn int(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A conversation as the step needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conv {
    /// `conv_…`
    pub id: String,
    /// Its project.
    pub project_id: Option<String>,
    /// Name of the project.
    pub project: Option<String>,
    /// Its space.
    pub space_id: Option<String>,
    /// Name of the space.
    pub space: Option<String>,
    /// First message, UTC ms.
    pub started_at: i64,
    /// Last message, UTC ms.
    pub ended_at: i64,
}

/// Read one conversation; `None` when it is gone or marked "Not mine".
pub fn conversation(conn: &Connection, id: &str) -> Result<Option<Conv>> {
    Ok(conn
        .query_row(
            "SELECT c.id, c.project_id, p.name, c.space_id, s.name, c.started_at, c.ended_at \
               FROM conversations c LEFT JOIN projects p ON p.id = c.project_id \
               LEFT JOIN spaces s ON s.id = c.space_id WHERE c.id = ?1 AND c.not_mine = 0",
            [id],
            |r| {
                Ok(Conv {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    project: r.get(2)?,
                    space_id: r.get(3)?,
                    space: r.get(4)?,
                    started_at: r.get(5)?,
                    ended_at: r.get(6)?,
                })
            },
        )
        .optional()?)
}

/// The records of a conversation an AI may read, in their order: current versions on the active
/// branch, not hidden, not kept from AI by a rule.
pub fn load_turns(conn: &Connection, conversation_id: &str) -> Result<Vec<Turn>> {
    let mut st = conn.prepare_cached(
        "SELECT r.id, r.speaker, r.text, r.created_at, r.kind, r.reaction, \
                coalesce(json_extract(r.meta, '$.tool'), r.speaker_name), r.verified, \
                (coalesce(s.sealed, 0) = 1 OR r.sealed_category IS NOT NULL OR EXISTS \
                   (SELECT 1 FROM sealed_markers m WHERE m.object_type = 'record' AND m.object_id = r.id)), \
                r.space_id, coalesce(r.project_id, c.project_id) \
           FROM records r JOIN conversations c ON c.id = r.conversation_id \
           LEFT JOIN spaces s ON s.id = r.space_id \
          WHERE r.conversation_id = ?1 AND r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
            AND r.branch = 'active' AND c.not_mine = 0 \
          ORDER BY r.position, r.num",
    )?;
    let rows = st.query_map([conversation_id], |r| {
        let speaker = Speaker::parse(&r.get::<_, String>(1)?);
        let tool: Option<String> = r.get(6)?;
        Ok(Turn {
            id: r.get(0)?,
            speaker,
            // the echo rule (spec 25 §6): a block that came back is never the person speaking
            text: crate::echo::blanked(r.get(2)?),
            at: r.get(3)?,
            kind: r.get(4)?,
            reaction: r.get(5)?,
            tool: if speaker == Speaker::Machine {
                tool
            } else {
                None
            },
            verified: r.get(7)?,
            sealed: r.get(8)?,
            space_id: r.get(9)?,
            project_id: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

const DUE: &str = "FROM conversations c \
    WHERE c.not_mine = 0 AND (?1 IS NULL OR c.id > ?1) AND (c.resting = 1 OR c.ended_at <= ?2) \
      AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id AND r.speaker = 'user' \
                    AND r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0) \
      AND coalesce((SELECT s.last_record_num FROM lesson_scans s WHERE s.conversation_id = c.id), -1) \
          < (SELECT max(r.num) FROM records r WHERE r.conversation_id = c.id)";

/// Conversations the signal stage has to look at: resting, with something the person said, and
/// grown since the last look. In the order of their ids, after `after`.
pub fn due(conn: &Connection, after: Option<&str>, now: i64, limit: usize) -> Result<Vec<String>> {
    let mut st = conn.prepare_cached(&format!("SELECT c.id {DUE} ORDER BY c.id LIMIT ?3"))?;
    let rows = st.query_map(params![after, now - REST_MS, int(limit)], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// How many conversations are due.
pub fn due_count(conn: &Connection, after: Option<&str>, now: i64) -> Result<u64> {
    let n: i64 = conn.query_row(
        &format!("SELECT count(*) {DUE}"),
        params![after, now - REST_MS],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// Note that a conversation was looked at, up to its newest record.
pub fn mark_scanned(
    conn: &Connection,
    conversation_id: &str,
    run_id: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO lesson_scans(conversation_id, last_record_num, scanned_at, run_id) \
         SELECT ?1, coalesce(max(num), 0), ?2, ?3 FROM records WHERE conversation_id = ?1 \
         ON CONFLICT(conversation_id) DO UPDATE SET last_record_num = excluded.last_record_num, \
           scanned_at = excluded.scanned_at, run_id = excluded.run_id",
        params![conversation_id, now, run_id],
    )?;
    Ok(())
}

/// First requests of conversations that started in the same project within 30 minutes after this
/// one ended (for `abandon`).
pub fn followers(conn: &Connection, of: &Conv) -> Result<Vec<String>> {
    let Some(project) = &of.project_id else {
        return Ok(Vec::new());
    };
    let mut st = conn.prepare_cached(
        "SELECT (SELECT r.text FROM records r WHERE r.conversation_id = c.id AND r.speaker = 'user' \
                    AND r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0 \
                  ORDER BY r.position, r.num LIMIT 1) \
           FROM conversations c WHERE c.project_id = ?1 AND c.id <> ?2 AND c.not_mine = 0 \
            AND c.started_at > ?3 AND c.started_at <= ?4",
    )?;
    let rows = st.query_map(
        params![project, of.id, of.ended_at, of.ended_at + RESTART_MS],
        |r| r.get::<_, Option<String>>(0),
    )?;
    Ok(rows
        .filter_map(|r| r.ok().flatten())
        .map(crate::echo::blanked)
        .collect())
}

/// Replace the `lesson_signals` rows of a conversation with what the stage found now.
pub fn write_signals(
    conn: &Connection,
    conversation_id: &str,
    turns: &[Turn],
    signals: &[Found],
    now: i64,
) -> Result<usize> {
    conn.execute(
        "DELETE FROM lesson_signals WHERE conversation_id = ?1",
        [conversation_id],
    )?;
    let mut st = conn.prepare_cached(
        "INSERT INTO lesson_signals(record_id, conversation_id, signal, weight, polarity, detected_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for s in signals {
        st.execute(params![
            turns[s.at].id,
            conversation_id,
            s.signal,
            f64::from(s.weight),
            s.polarity.as_str(),
            now
        ])?;
    }
    Ok(signals.len())
}

/// A moment as it stands in `correction_moments`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// Its id.
    pub id: String,
    /// `candidate`, `extracted`, `rejected` or `merged`.
    pub status: String,
    /// Written by this call.
    pub fresh: bool,
}

/// Write a moment, or find it again: one row per conversation, trigger record and polarity. A moment
/// that was already decided keeps its row untouched.
pub fn upsert_moment(
    conn: &Connection,
    conversation_id: &str,
    turns: &[Turn],
    m: &Moment,
    run_id: &str,
    now: i64,
) -> Result<Stored> {
    let trigger = &turns[m.trigger].id;
    let mistake = m.mistake.map(|i| turns[i].id.as_str());
    let original = m.original.map(|i| turns[i].id.as_str());
    // the moment of this trigger — or, when the conversation has grown and the moment now has a
    // stronger trigger, the moment one of its triggers already has
    let mut found: Option<(String, String)> = None;
    {
        let mut st = conn.prepare_cached(
            "SELECT id, status FROM correction_moments \
              WHERE conversation_id = ?1 AND trigger_record_id = ?2 AND polarity = ?3",
        )?;
        let mut order = vec![m.trigger];
        order.extend(m.triggers.iter().copied().filter(|t| *t != m.trigger));
        for t in order {
            let row: Option<(String, String)> = st
                .query_row(
                    params![conversation_id, turns[t].id, m.polarity.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some(row) = row {
                // a decided moment wins over one still open
                if found
                    .as_ref()
                    .is_none_or(|f| f.1 == "candidate" && row.1 != "candidate")
                {
                    found = Some(row);
                }
            }
        }
    }
    if let Some((id, status)) = found {
        if status == "candidate" {
            // still open: it follows the stage (a stronger trigger, a new score); the unique index
            // keeps a second open moment of another trigger from being overwritten
            conn.execute(
                "UPDATE OR IGNORE correction_moments SET trigger_record_id = ?2, mistake_record_id = ?3, \
                   original_instruction_record_id = ?4, score = ?5, strong = ?6 WHERE id = ?1",
                params![id, trigger, mistake, original, f64::from(m.score), m.strong],
            )?;
        }
        return Ok(Stored {
            id,
            status,
            fresh: false,
        });
    }
    let id = new_id("mom");
    let status = if m.rejected.is_some() {
        "rejected"
    } else {
        "candidate"
    };
    conn.execute(
        "INSERT INTO correction_moments(id, conversation_id, trigger_record_id, mistake_record_id, \
           original_instruction_record_id, score, polarity, strong, status, reject_reason, run_id, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            conversation_id,
            trigger,
            mistake,
            original,
            f64::from(m.score),
            m.polarity.as_str(),
            m.strong,
            status,
            m.rejected,
            run_id,
            now
        ],
    )?;
    Ok(Stored {
        id,
        status: status.to_string(),
        fresh: true,
    })
}

/// A moment turned out to teach nothing: `rejected`, with the reason.
pub fn reject_moment(conn: &Connection, moment_id: &str, reason: &str, run_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE correction_moments SET status = 'rejected', reject_reason = ?2, run_id = ?3 WHERE id = ?1",
        params![moment_id, reason, run_id],
    )?;
    Ok(())
}

/// The newest candidate of a moment: its id and status.
pub fn latest_candidate(conn: &Connection, moment_id: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT id, status FROM lesson_candidates WHERE moment_id = ?1 \
              ORDER BY created_at DESC, id DESC LIMIT 1",
            [moment_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// A candidate to be written.
#[derive(Debug, Clone, Copy)]
pub struct NewCandidate<'a> {
    /// The moment it comes from.
    pub moment_id: Option<&'a str>,
    /// The conversation.
    pub conversation_id: Option<&'a str>,
    /// `moment`, `mcp_correct` or `memory_import`.
    pub source: &'a str,
    /// What the extraction made.
    pub draft: &'a Draft,
    /// Names of the signals of the moment.
    pub signals: &'a [&'a str],
    /// Weight of the source (§9.3).
    pub src: f32,
    /// When the correction happened.
    pub occurred_at: i64,
    /// The earlier candidate of the same moment this one replaces (a second run).
    pub replaces: Option<&'a str>,
    /// The detect run.
    pub run_id: Option<&'a str>,
}

/// Write one candidate (`pending`); returns its id.
pub fn add_candidate(conn: &Connection, c: &NewCandidate<'_>, now: i64) -> Result<String> {
    let id = new_id("lcd");
    conn.execute(
        "INSERT INTO lesson_candidates(id, moment_id, conversation_id, source, extracted_by, prompt_version, \
           lesson_json, evidence_json, signals, c, src, occurred_at, replaces, run_id, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id,
            c.moment_id,
            c.conversation_id,
            c.source,
            c.draft.by,
            c.draft.prompt_version,
            c.draft.lesson.to_string(),
            serde_json::to_string(&c.draft.evidence)?,
            serde_json::to_string(c.signals)?,
            f64::from(c.draft.c),
            f64::from(c.src),
            c.occurred_at,
            c.replaces,
            c.run_id,
            now
        ],
    )?;
    Ok(id)
}

/// A candidate as the merge job reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// `lcd_…`
    pub id: String,
    /// Its moment.
    pub moment_id: Option<String>,
    /// Its conversation.
    pub conversation_id: Option<String>,
    /// The `lesson` object of `lesson.v2`.
    pub lesson: Value,
    /// Checked evidence.
    pub evidence: Vec<Evidence>,
    /// Signals of the moment.
    pub signals: Vec<String>,
    /// Confidence of the extraction.
    pub c: f32,
    /// Weight of the source.
    pub src: f32,
    /// When the correction happened.
    pub occurred_at: i64,
    /// `template` or `llm`.
    pub extracted_by: String,
    /// Prompt version of the extraction.
    pub prompt_version: String,
    /// The candidate it replaces.
    pub replaces: Option<String>,
    /// The detect run.
    pub run_id: Option<String>,
    /// Project of the trigger record (or of the conversation).
    pub project_id: Option<String>,
    /// Space of the trigger record (or of the conversation).
    pub space_id: Option<String>,
    /// `pending`, `created`, `merged`, `superseded`, `dropped`.
    pub status: String,
    /// The lesson it became or joined.
    pub lesson_id: Option<String>,
}

impl Candidate {
    /// A text field of the lesson object.
    #[must_use]
    pub fn text(&self, field: &str) -> &str {
        self.lesson
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// Avoid or keep doing.
    #[must_use]
    pub fn polarity(&self) -> Polarity {
        Polarity::parse(self.text("polarity")).unwrap_or(Polarity::Avoid)
    }

    /// What it is embedded as.
    #[must_use]
    pub fn embed_text(&self) -> String {
        merge::embed_text(self.text("rule"), self.text("applies_when"))
    }

    /// Scope, with the space and project it resolves to.
    #[must_use]
    pub fn scope(&self) -> (&'static str, Option<String>, Option<String>) {
        resolve_scope(
            self.text("scope"),
            self.project_id.as_deref(),
            self.space_id.as_deref(),
        )
    }

    /// The same as a [`Scoped`].
    #[must_use]
    pub fn scoped(&self) -> Scoped {
        let (scope, space, project) = self.scope();
        Scoped {
            scope: scope.to_string(),
            scope_id: if scope == "project" {
                project
            } else if scope == "space" {
                space
            } else {
                None
            },
            origins: self.project_id.iter().cloned().collect(),
        }
    }

    /// The person's own record: where the correction (or the confirmation) was said.
    #[must_use]
    pub fn trigger_record(&self) -> Option<&str> {
        self.evidence
            .iter()
            .find(|e| e.role == "correction" || e.role == "confirmation")
            .or(self.evidence.first())
            .map(|e| e.record_id.as_str())
    }
}

/// The scope a lesson gets: `project` needs a project, `space` a space; what is missing falls back to
/// the next wider scope. Returns (scope, space id, project id).
#[must_use]
pub fn resolve_scope(
    wanted: &str,
    project_id: Option<&str>,
    space_id: Option<&str>,
) -> (&'static str, Option<String>, Option<String>) {
    match (wanted, project_id, space_id) {
        ("project", Some(p), s) => ("project", s.map(str::to_string), Some(p.to_string())),
        ("project" | "space", _, Some(s)) => ("space", Some(s.to_string()), None),
        _ => ("global", None, None),
    }
}

const CANDIDATE_COLS: &str = "lc.id, lc.moment_id, lc.conversation_id, lc.lesson_json, lc.evidence_json, \
    lc.signals, lc.c, lc.src, lc.occurred_at, lc.extracted_by, lc.prompt_version, lc.replaces, lc.run_id, \
    coalesce(r.project_id, cv.project_id), coalesce(r.space_id, cv.space_id), lc.status, lc.lesson_id";
const CANDIDATE_FROM: &str = "FROM lesson_candidates lc \
    LEFT JOIN correction_moments m ON m.id = lc.moment_id \
    LEFT JOIN records r ON r.id = m.trigger_record_id \
    LEFT JOIN conversations cv ON cv.id = lc.conversation_id";

fn candidate_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Candidate> {
    let parse = |s: String| serde_json::from_str::<Value>(&s).unwrap_or(Value::Null);
    #[allow(clippy::cast_possible_truncation, reason = "values between 0 and 1")]
    let (c, src) = (r.get::<_, f64>(6)? as f32, r.get::<_, f64>(7)? as f32);
    Ok(Candidate {
        id: r.get(0)?,
        moment_id: r.get(1)?,
        conversation_id: r.get(2)?,
        lesson: parse(r.get(3)?),
        evidence: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
        signals: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
        c,
        src,
        occurred_at: r.get(8)?,
        extracted_by: r.get(9)?,
        prompt_version: r.get(10)?,
        replaces: r.get(11)?,
        run_id: r.get(12)?,
        project_id: r.get(13)?,
        space_id: r.get(14)?,
        status: r.get(15)?,
        lesson_id: r.get(16)?,
    })
}

/// Candidates that wait for the merge job, oldest first.
pub fn pending_candidates(conn: &Connection, limit: usize) -> Result<Vec<Candidate>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {CANDIDATE_COLS} {CANDIDATE_FROM} WHERE lc.status = 'pending' \
          ORDER BY lc.created_at, lc.id LIMIT ?1"
    ))?;
    let rows = st.query_map([int(limit)], candidate_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// How many candidates wait.
pub fn pending_count(conn: &Connection) -> Result<u64> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM lesson_candidates WHERE status = 'pending'",
        [],
        |r| r.get(0),
    )?;
    Ok(u64::try_from(n).unwrap_or(0))
}

/// One candidate by id.
pub fn candidate(conn: &Connection, id: &str) -> Result<Option<Candidate>> {
    Ok(conn
        .query_row(
            &format!("SELECT {CANDIDATE_COLS} {CANDIDATE_FROM} WHERE lc.id = ?1"),
            [id],
            candidate_row,
        )
        .optional()?)
}

/// A lesson row, as far as merging needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lesson {
    /// `les_…`
    pub id: String,
    /// Title.
    pub title: String,
    /// Avoid or keep doing.
    pub polarity: Polarity,
    /// The rule.
    pub rule: String,
    /// When it applies.
    pub applies_when: String,
    /// When it does not.
    pub never_when: String,
    /// Severity.
    pub severity: Severity,
    /// Confidence.
    pub confidence: f64,
    /// `global`, `space`, `project`.
    pub scope: String,
    /// Space.
    pub space_id: Option<String>,
    /// Project.
    pub project_id: Option<String>,
    /// `active` or `archived`.
    pub status: String,
    /// When it was made.
    pub created_at: i64,
    /// `ai`, `rules`, `user`, …
    pub created_by: String,
    /// How often it was broken although delivered.
    pub times_violated: i64,
    /// Strength (05 §16).
    pub strength: f64,
    /// When it was last corrected.
    pub last_corrected_at: Option<i64>,
}

impl Lesson {
    /// What it is embedded as.
    #[must_use]
    pub fn embed_text(&self) -> String {
        merge::embed_text(&self.rule, &self.applies_when)
    }

    /// The moment the person last said it (the date a model sees next to the rule).
    #[must_use]
    pub fn said_at(&self) -> i64 {
        self.last_corrected_at.unwrap_or(self.created_at)
    }

    /// The space or project its scope names.
    #[must_use]
    pub fn scope_id(&self) -> Option<&str> {
        match self.scope.as_str() {
            "project" => self.project_id.as_deref(),
            "space" => self.space_id.as_deref(),
            _ => None,
        }
    }
}

const LESSON_COLS: &str = "id, title, kind, rule, applies_when, never_when, severity, confidence, scope, \
    space_id, project_id, status, created_at, created_by, times_violated, strength, last_corrected_at";

fn lesson_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Lesson> {
    Ok(Lesson {
        id: r.get(0)?,
        title: r.get(1)?,
        polarity: Polarity::parse(&r.get::<_, String>(2)?).unwrap_or(Polarity::Avoid),
        rule: r.get(3)?,
        applies_when: r.get(4)?,
        never_when: r.get(5)?,
        severity: Severity::parse(&r.get::<_, String>(6)?).unwrap_or(Severity::Med),
        confidence: r.get(7)?,
        scope: r.get(8)?,
        space_id: r.get(9)?,
        project_id: r.get(10)?,
        status: r.get(11)?,
        created_at: r.get(12)?,
        created_by: r.get(13)?,
        times_violated: r.get(14)?,
        strength: r.get(15)?,
        last_corrected_at: r.get(16)?,
    })
}

/// One lesson.
pub fn lesson(conn: &Connection, id: &str) -> Result<Option<Lesson>> {
    Ok(conn
        .query_row(
            &format!("SELECT {LESSON_COLS} FROM lessons WHERE id = ?1"),
            [id],
            lesson_row,
        )
        .optional()?)
}

/// The lessons a candidate is compared with (§9.1): active and archived ones; a lesson that was
/// merged into another is represented by that one.
pub fn matchable(conn: &Connection) -> Result<Vec<Lesson>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT {LESSON_COLS} FROM lessons WHERE merged_into IS NULL ORDER BY created_at, id"
    ))?;
    let rows = st.query_map([], lesson_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Scope of a lesson with the projects it was learned in.
pub fn scoped(conn: &Connection, l: &Lesson) -> Result<Scoped> {
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT coalesce(r.project_id, cv.project_id) FROM lesson_candidates lc \
           LEFT JOIN correction_moments m ON m.id = lc.moment_id \
           LEFT JOIN records r ON r.id = m.trigger_record_id \
           LEFT JOIN conversations cv ON cv.id = lc.conversation_id \
          WHERE lc.lesson_id = ?1 AND lc.status IN ('created', 'merged')",
    )?;
    let rows = st.query_map([&l.id], |r| r.get::<_, Option<String>>(0))?;
    let mut origins: BTreeSet<String> = rows.filter_map(|r| r.ok().flatten()).collect();
    if let (true, Some(p)) = (origins.is_empty(), &l.project_id) {
        origins.insert(p.clone());
    }
    Ok(Scoped {
        scope: l.scope.clone(),
        scope_id: l.scope_id().map(str::to_string),
        origins,
    })
}

/// The marks a person left on a lesson. Whatever is marked here, no run changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per kind of mark a person can leave"
)]
pub struct Human {
    /// The person wrote the lesson (`created_by = 'user'`).
    pub created: bool,
    /// The person confirmed it (event `confirmed`, or an override `confirmed`).
    pub confirmed: bool,
    /// The person archived it (override `status = archived`).
    pub archived: bool,
    /// The person edited it (event `edited`).
    pub edited: bool,
    /// Fields with an entry in `human_overrides` (`rule`, `title`, `severity`, …).
    pub fields: BTreeSet<String>,
}

impl Human {
    /// May a run not write this field? A lesson the person wrote is theirs entirely; an edit that
    /// names no field protects every text field.
    #[must_use]
    pub fn locked(&self, field: &str) -> bool {
        self.created
            || self.fields.contains(field)
            || (self.edited
                && self
                    .fields
                    .iter()
                    .all(|f| f == "status" || f == "confirmed"))
    }

    /// Has a person decided anything about this lesson? Then no run archives it.
    #[must_use]
    pub fn touched(&self) -> bool {
        self.created || self.confirmed || self.archived || self.edited || !self.fields.is_empty()
    }

    /// The person stands behind it: its confidence is 1 (§9.3).
    #[must_use]
    pub fn certain(&self) -> bool {
        self.created || self.confirmed
    }
}

/// Read the marks of a person on one lesson (`lessons.created_by`, `human_overrides`,
/// `lesson_events`).
pub fn human(conn: &Connection, lesson_id: &str) -> Result<Human> {
    let created: Option<String> = conn
        .query_row(
            "SELECT created_by FROM lessons WHERE id = ?1",
            [lesson_id],
            |r| r.get(0),
        )
        .optional()?;
    let mut h = Human {
        created: created.as_deref() == Some("user"),
        ..Human::default()
    };
    let mut st = conn.prepare_cached(
        "SELECT field, value FROM human_overrides WHERE object_type = 'lesson' AND object_id = ?1",
    )?;
    let rows = st.query_map([lesson_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    for row in rows {
        let (field, value) = row?;
        match (field.as_str(), value.as_deref()) {
            ("status", Some("archived")) => h.archived = true,
            ("confirmed", _) => h.confirmed = true,
            _ => {}
        }
        h.fields.insert(field);
    }
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT event FROM lesson_events WHERE lesson_id = ?1 AND event IN ('confirmed', 'edited')",
    )?;
    let rows = st.query_map([lesson_id], |r| r.get::<_, String>(0))?;
    for event in rows {
        match event?.as_str() {
            "confirmed" => h.confirmed = true,
            "edited" => h.edited = true,
            _ => {}
        }
    }
    Ok(h)
}

/// Strictest `ai_access` of the spaces a set of records lies in; records without a space count as
/// `local_only` (04 §5), and so does an empty set.
pub fn access_of(conn: &Connection, record_ids: &[&str]) -> Result<AiAccess> {
    let mut strictest = AiAccess::All;
    if record_ids.is_empty() {
        return Ok(AiAccess::LocalOnly);
    }
    let mut st = conn.prepare_cached(
        "SELECT s.ai_access FROM records r LEFT JOIN spaces s ON s.id = r.space_id WHERE r.id = ?1",
    )?;
    for id in record_ids {
        let access = st
            .query_row([id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten()
            .map_or(AiAccess::LocalOnly, |a| AiAccess::parse(&a));
        strictest = match (strictest, access) {
            (AiAccess::None, _) | (_, AiAccess::None) => AiAccess::None,
            (AiAccess::LocalOnly, _) | (_, AiAccess::LocalOnly) => AiAccess::LocalOnly,
            _ => AiAccess::All,
        };
    }
    Ok(strictest)
}

/// The same for the records a lesson is built on.
pub fn lesson_access(conn: &Connection, lesson_id: &str) -> Result<AiAccess> {
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT record_id FROM provenance WHERE object_type = 'lesson' AND object_id = ?1",
    )?;
    let ids: Vec<String> = st
        .query_map([lesson_id], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    access_of(conn, &refs)
}

fn write_provenance(
    conn: &Connection,
    lesson_id: &str,
    evidence: &[Evidence],
    now: i64,
) -> Result<usize> {
    let mut written = 0;
    let mut st = conn.prepare_cached(
        "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
         SELECT 'lesson', ?1, r.id, ?3, ?4, ?5 FROM records r \
          WHERE r.id = ?2 AND ?4 > ?3 AND ?4 <= length(r.text)",
    )?;
    let mut known = conn.prepare_cached(
        "SELECT count(*) FROM provenance WHERE object_type = 'lesson' AND object_id = ?1 \
           AND record_id = ?2 AND quote_start = ?3",
    )?;
    for e in evidence {
        let n = st.execute(params![
            lesson_id,
            e.record_id,
            int(e.quote_start),
            int(e.quote_end),
            now
        ])?;
        let there: i64 = known
            .query_row(params![lesson_id, e.record_id, int(e.quote_start)], |r| {
                r.get(0)
            })?;
        if n > 0 || there > 0 {
            written += 1;
        }
    }
    Ok(written)
}

/// The one chunk of a lesson (`rule | applies_when`), so the embed step gives it a vector for the
/// meaning search. An archived lesson has none.
pub fn write_chunk(conn: &Connection, lesson_id: &str, tok: &dyn Tokens) -> Result<()> {
    let Some(l) = lesson(conn, lesson_id)? else {
        return Ok(());
    };
    let text = l.embed_text();
    let same: Option<String> = conn
        .query_row(
            "SELECT text FROM chunks WHERE owner_type = 'lesson' AND owner_id = ?1 AND idx = 0",
            [lesson_id],
            |r| r.get(0),
        )
        .optional()?;
    if l.status == "active" && same.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM chunks WHERE owner_type = 'lesson' AND owner_id = ?1",
        [lesson_id],
    )?;
    if l.status != "active" || text.trim().is_empty() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO chunks(id, owner_type, owner_id, idx, start_char, end_char, text, token_count, space_id) \
         VALUES (?1, 'lesson', ?2, 0, 0, ?3, ?4, ?5, ?6)",
        params![
            new_id("chk"),
            lesson_id,
            int(text.chars().count().max(1)),
            text,
            int(tok.count(&text)),
            l.space_id
        ],
    )?;
    Ok(())
}

/// Vectors the embed step already stored for lesson chunks in this provider's set: lesson id →
/// (the text that was embedded, its vector).
pub fn stored_vectors(
    conn: &Connection,
    embedder: &dyn Embedder,
) -> Result<BTreeMap<String, (String, Vec<f32>)>> {
    let set: Option<i64> = conn
        .query_row(
            "SELECT id FROM embedding_sets WHERE provider = ?1 AND model = ?2 AND dim = ?3 \
               AND status IN ('active', 'building') ORDER BY id DESC LIMIT 1",
            params![embedder.provider(), embedder.model(), int(embedder.dim())],
            |r| r.get(0),
        )
        .optional()?;
    let Some(set) = set else {
        return Ok(BTreeMap::new());
    };
    let mut st = conn.prepare_cached(
        "SELECT c.owner_id, c.text, v.v_f32, v.v_i8, v.scale FROM chunks c \
           JOIN chunk_vectors v ON v.chunk_num = c.num AND v.set_id = ?1 \
          WHERE c.owner_type = 'lesson' AND c.idx = 0",
    )?;
    let rows = st.query_map([set], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<Vec<u8>>>(2)?,
            r.get::<_, Vec<u8>>(3)?,
            r.get::<_, f64>(4)?,
        ))
    })?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (id, text, f32s, i8s, scale) = row?;
        #[allow(
            clippy::cast_possible_truncation,
            reason = "the scale was stored from an f32"
        )]
        let v = f32s
            .as_deref()
            .and_then(from_le_bytes)
            .unwrap_or_else(|| dequantize(&i8s, scale as f32));
        if v.len() == embedder.dim() {
            out.insert(id, (text.unwrap_or_default(), v));
        }
    }
    Ok(out)
}

fn tool_patterns(triggers: &Value) -> Vec<String> {
    triggers
        .get("commands")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|c| !c.trim().is_empty())
        .map(|c| format!("Bash:{} *", c.trim()))
        .collect()
}

fn union_strings(a: &Value, b: &Value, max: usize) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for v in a
        .as_array()
        .into_iter()
        .flatten()
        .chain(b.as_array().into_iter().flatten())
    {
        if v.is_string() && !out.contains(v) && out.len() < max {
            out.push(v.clone());
        }
    }
    out
}

fn merge_triggers(old: &Value, new: &Value) -> Value {
    let field = |k: &str, max: usize| union_strings(&old[k], &new[k], max);
    json!({
        "keywords": field("keywords", 8),
        "tools": field("tools", 5),
        "commands": field("commands", 5),
        "file_globs": field("file_globs", 5),
    })
}

/// Examples of two lessons laid together: newest first, each pair once, at most four (§9.2).
fn merge_examples(newer: &Value, older: &Value) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for e in newer
        .as_array()
        .into_iter()
        .flatten()
        .chain(older.as_array().into_iter().flatten())
    {
        let same = |x: &Value| x.get("bad") == e.get("bad") && x.get("good") == e.get("good");
        if e.is_object() && !out.iter().any(same) && out.len() < MAX_EXAMPLES {
            out.push(e.clone());
        }
    }
    Value::Array(out)
}

fn event(
    conn: &Connection,
    lesson_id: &str,
    event: &str,
    record_id: Option<&str>,
    recall_id: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO lesson_events(lesson_id, event, recall_id, record_id, at) \
         SELECT ?1, ?2, ?3, (SELECT id FROM records WHERE id = ?4), ?5",
        params![lesson_id, event, recall_id, record_id, now],
    )?;
    Ok(())
}

fn decide_candidate(
    conn: &Connection,
    cand: &Candidate,
    status: &str,
    lesson_id: Option<&str>,
    cosine: Option<f32>,
    merge_run: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE lesson_candidates SET status = ?2, lesson_id = ?3, cosine = ?4, merge_run_id = ?5, \
           decided_at = ?6 WHERE id = ?1",
        params![cand.id, status, lesson_id, cosine.map(f64::from), merge_run, now],
    )?;
    if let (Some(moment), Some(lesson)) = (&cand.moment_id, lesson_id) {
        let moment_status = if status == "created" {
            "extracted"
        } else {
            "merged"
        };
        conn.execute(
            "UPDATE correction_moments SET status = ?2, lesson_id = ?3 WHERE id = ?1",
            params![moment, moment_status, lesson],
        )?;
    }
    Ok(())
}

/// A candidate whose records are gone: nothing is stored for it.
pub fn drop_candidate(
    conn: &Connection,
    cand: &Candidate,
    merge_run: &str,
    now: i64,
) -> Result<()> {
    decide_candidate(conn, cand, "dropped", None, None, merge_run, now)?;
    if let Some(moment) = &cand.moment_id {
        conn.execute(
            "UPDATE correction_moments SET status = 'rejected', reject_reason = 'no_evidence_left' \
              WHERE id = ?1 AND status = 'candidate'",
            [moment],
        )?;
    }
    Ok(())
}

/// Make a new lesson of a candidate. `None` when none of its evidence records exists any more (the
/// candidate is dropped: a lesson without evidence is not stored).
pub fn create_lesson(
    conn: &Connection,
    cand: &Candidate,
    tok: &dyn Tokens,
    merge_run: &str,
    now: i64,
) -> Result<Option<String>> {
    let id = new_id("les");
    let (scope, space_id, project_id) = cand.scope();
    let severity = Severity::parse(cand.text("severity")).unwrap_or(Severity::Med);
    let triggers = cand
        .lesson
        .get("triggers")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let examples = merge_examples(&cand.lesson["examples"], &Value::Null);
    let category = Some(cand.text("category")).filter(|c| !c.is_empty());
    let title = Some(cand.text("title").trim())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| cand.text("rule"));
    conn.execute(
        "INSERT INTO lessons(id, title, kind, mistake, correction, rule, applies_when, never_when, examples, \
           tool_patterns, severity, confidence, times_corrected, last_corrected_at, space_id, project_id, \
           status, created_at, updated_at, created_by, run_id, category, scope, triggers, reviewed) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 1, ?13, ?14, ?15, 'active', ?16, ?16, \
                 ?17, ?18, ?19, ?20, ?21, 0)",
        params![
            id,
            title,
            cand.polarity().as_str(),
            cand.text("mistake"),
            cand.text("correction"),
            cand.text("rule"),
            cand.text("applies_when"),
            cand.text("never_when"),
            examples.to_string(),
            serde_json::to_string(&tool_patterns(&triggers))?,
            severity.as_str(),
            stored(merge::q(cand.c, cand.src, now - cand.occurred_at)),
            cand.occurred_at,
            space_id,
            project_id,
            now,
            if cand.extracted_by == "llm" { "ai" } else { "rules" },
            cand.run_id,
            category,
            scope,
            triggers.to_string(),
        ],
    )?;
    if write_provenance(conn, &id, &cand.evidence, now)? == 0 {
        conn.execute("DELETE FROM lessons WHERE id = ?1", [&id])?;
        drop_candidate(conn, cand, merge_run, now)?;
        return Ok(None);
    }
    event(conn, &id, "created", cand.trigger_record(), None, now)?;
    decide_candidate(conn, cand, "created", Some(&id), None, merge_run, now)?;
    write_chunk(conn, &id, tok)?;
    recompute(conn, &id, now)?;
    Ok(Some(id))
}

/// What joining a lesson did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joined {
    /// The lesson had been delivered to the AI in this conversation and was broken anyway (§9.5).
    pub violated: bool,
    /// The lesson was archived by a run and is active again.
    pub restored: bool,
    /// The person archived the lesson: the evidence is kept, the lesson stays as they left it.
    pub held: bool,
}

/// The recall in which this lesson was handed to the AI of this conversation before `at`.
fn delivered_before(
    conn: &Connection,
    lesson_id: &str,
    conversation_id: &str,
    at: i64,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT rl.id FROM recall_items ri JOIN recall_log rl ON rl.id = ri.recall_id \
               JOIN conversations c ON c.id = ?2 \
              WHERE ri.object_type = 'lesson' AND ri.object_id = ?1 \
                AND rl.created_at <= ?3 AND rl.created_at >= c.started_at - 600000 \
                AND (rl.session_id = c.external_id OR rl.conv_key = c.conv_key \
                     OR (rl.session_id IS NULL AND rl.conv_key IS NULL AND rl.project_id IS NOT NULL \
                         AND rl.project_id = c.project_id)) \
              ORDER BY rl.created_at DESC LIMIT 1",
            params![lesson_id, conversation_id, at],
            |r| r.get(0),
        )
        .optional()?)
}

/// One more confirmation of a lesson that exists (§9.1 "automatisch zusammenführen"): evidence,
/// event, counters, confidence and severity anew — and the check whether the rule was broken
/// although the AI had it (§9.5).
#[allow(
    clippy::too_many_lines,
    reason = "the parts of one confirmation, in one transaction"
)]
pub fn join(
    conn: &Connection,
    lesson_id: &str,
    cand: &Candidate,
    cosine: Option<f32>,
    tok: &dyn Tokens,
    merge_run: &str,
    now: i64,
) -> Result<Joined> {
    let mut out = Joined::default();
    let Some(l) = lesson(conn, lesson_id)? else {
        return Ok(out);
    };
    let h = human(conn, lesson_id)?;
    if write_provenance(conn, lesson_id, &cand.evidence, now)? == 0 {
        drop_candidate(conn, cand, merge_run, now)?;
        return Ok(out);
    }
    if l.status == "archived" {
        if h.archived {
            // the person put this rule away; a run does not bring it back
            out.held = true;
            let open: i64 = conn.query_row(
                "SELECT count(*) FROM inbox_items WHERE kind = ?1 AND object_id = ?2 AND status = 'open'",
                params![INBOX_ARCHIVED, lesson_id],
                |r| r.get(0),
            )?;
            if open == 0 {
                inbox(
                    conn,
                    INBOX_ARCHIVED,
                    lesson_id,
                    &json!({"title": "A rule you archived was corrected again", "rule": l.rule,
                            "candidate": cand.id, "record": cand.trigger_record()}),
                    now,
                )?;
            }
        } else {
            conn.execute(
                "UPDATE lessons SET status = 'active', updated_at = ?2 WHERE id = ?1",
                params![lesson_id, now],
            )?;
            event(
                conn,
                lesson_id,
                "restored",
                cand.trigger_record(),
                None,
                now,
            )?;
            out.restored = true;
        }
    }
    event(
        conn,
        lesson_id,
        "corrected_again",
        cand.trigger_record(),
        None,
        now,
    )?;
    decide_candidate(
        conn,
        cand,
        "merged",
        Some(lesson_id),
        cosine,
        merge_run,
        now,
    )?;
    if !out.held {
        // what the new confirmation adds: examples, triggers, an exception, a wider scope
        let (examples, triggers): (String, String) = conn.query_row(
            "SELECT examples, triggers FROM lessons WHERE id = ?1",
            [lesson_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
        let examples = merge_examples(&cand.lesson["examples"], &parse(&examples));
        let triggers = merge_triggers(&parse(&triggers), &cand.lesson["triggers"]);
        let never = cand.text("never_when").trim();
        let never_when =
            if h.locked("never_when") || never.is_empty() || l.never_when.contains(never) {
                l.never_when.clone()
            } else if l.never_when.trim().is_empty() {
                never.to_string()
            } else {
                super::text::clip(&format!("{}; {never}", l.never_when.trim()), 240)
            };
        let (scope, scope_id) = if h.locked("scope") {
            (l.scope.clone(), l.scope_id().map(str::to_string))
        } else {
            merge::merged_scope(&scoped(conn, &l)?, &cand.scoped())
        };
        let (space_id, project_id) = match scope.as_str() {
            "project" => (l.space_id.clone().or(cand.space_id.clone()), scope_id),
            "space" => (scope_id, None),
            _ => (None, None),
        };
        // 05 §16.2: confirmed again from a new record
        let strength = l.strength + 0.2 * (1.0 - l.strength);
        conn.execute(
            "UPDATE lessons SET examples = ?2, triggers = ?3, tool_patterns = ?4, never_when = ?5, scope = ?6, \
               space_id = ?7, project_id = ?8, strength = ?9, updated_at = ?10 WHERE id = ?1",
            params![
                lesson_id,
                examples.to_string(),
                triggers.to_string(),
                serde_json::to_string(&tool_patterns(&triggers))?,
                never_when,
                scope,
                space_id,
                project_id,
                strength.clamp(0.0, 1.0),
                now
            ],
        )?;
        // §9.5: the AI had this rule in this conversation and broke it
        if let Some(conv) = &cand.conversation_id {
            let already: i64 = conn.query_row(
                "SELECT count(*) FROM lesson_events WHERE lesson_id = ?1 AND event = 'violated' AND record_id IS ?2",
                params![lesson_id, cand.trigger_record()],
                |r| r.get(0),
            )?;
            if already == 0 {
                if let Some(recall) = delivered_before(conn, lesson_id, conv, cand.occurred_at)? {
                    conn.execute(
                        "UPDATE lessons SET times_violated = times_violated + 1, strength = 1.0 WHERE id = ?1",
                        [lesson_id],
                    )?;
                    event(
                        conn,
                        lesson_id,
                        "violated",
                        cand.trigger_record(),
                        Some(&recall),
                        now,
                    )?;
                    out.violated = true;
                }
            }
        }
    }
    write_chunk(conn, lesson_id, tok)?;
    recompute(conn, lesson_id, now)?;
    Ok(out)
}

/// The confirmations of a lesson (§9.3): its candidates that were made into it or joined it.
pub fn confirmations(conn: &Connection, lesson_id: &str) -> Result<Vec<Confirmation>> {
    let mut st = conn.prepare_cached(
        "SELECT c, src, occurred_at, moment_id, conversation_id, signals, json_extract(lesson_json, '$.severity') \
           FROM lesson_candidates WHERE lesson_id = ?1 AND status IN ('created', 'merged') \
          ORDER BY occurred_at, id",
    )?;
    let rows = st.query_map([lesson_id], |r| {
        let signals: Vec<String> =
            serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default();
        #[allow(clippy::cast_possible_truncation, reason = "values between 0 and 1")]
        let (c, src) = (r.get::<_, f64>(0)? as f32, r.get::<_, f64>(1)? as f32);
        Ok(Confirmation {
            c,
            src,
            occurred_at: r.get(2)?,
            moment: r.get(3)?,
            conversation: r.get(4)?,
            insistent: signals
                .iter()
                .any(|s| s == "never_again" || s == "reminder"),
            severity: r
                .get::<_, Option<String>>(6)?
                .and_then(|s| Severity::parse(&s))
                .unwrap_or(Severity::Med),
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Confidence (§9.3), severity (§9.4) and the correction counters of a lesson, from all its
/// confirmations. A lesson the person wrote or confirmed keeps confidence 1; a severity the person
/// set stays.
pub fn recompute(conn: &Connection, lesson_id: &str, now: i64) -> Result<()> {
    let Some(l) = lesson(conn, lesson_id)? else {
        return Ok(());
    };
    let h = human(conn, lesson_id)?;
    let confs = confirmations(conn, lesson_id)?;
    // a rule the person put away stays exactly as they left it
    if h.archived || (confs.is_empty() && !h.certain()) {
        return Ok(());
    }
    let confidence = if h.certain() {
        1.0
    } else {
        stored(merge::confidence(&confs, now))
    };
    let severity = if h.locked("severity") {
        l.severity
    } else {
        merge::severity(&confs, l.times_violated, l.polarity, Some(l.severity))
    };
    let times = int(merge::n_corrections(&confs).max(1));
    let last = confs.iter().map(|c| c.occurred_at).max();
    let (old_times, old_last): (i64, Option<i64>) = conn.query_row(
        "SELECT times_corrected, last_corrected_at FROM lessons WHERE id = ?1",
        [lesson_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let last = last.or(old_last);
    if (confidence - l.confidence).abs() < 1e-9
        && severity == l.severity
        && times == old_times
        && last == old_last
    {
        return Ok(());
    }
    conn.execute(
        "UPDATE lessons SET confidence = ?2, severity = ?3, times_corrected = ?4, last_corrected_at = ?5, \
           updated_at = ?6 WHERE id = ?1",
        params![lesson_id, confidence, severity.as_str(), times, last, now],
    )?;
    if severity > l.severity {
        tracing::info!(
            event = "lesson.escalated",
            lesson = lesson_id,
            severity = severity.as_str()
        );
    }
    Ok(())
}

/// What laying lessons together did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Merged {
    /// Lessons archived into the kept one.
    pub archived: Vec<String>,
    /// Lessons a person had decided about: left as they are.
    pub left: Vec<String>,
    /// The new wording touched fields the person wrote: it went to the Inbox instead.
    pub suggested: bool,
}

/// Lay lessons together (§9.2): `keep` stays (its id is stable), takes the merged wording, the others
/// are archived with `merged_into`, their evidence, confirmations and examples move over. A lesson a
/// person decided about is never archived here, and fields a person wrote are not overwritten — the
/// wording goes to the Inbox as a suggestion.
#[allow(
    clippy::too_many_lines,
    reason = "moving one lesson into another, step by step"
)]
pub fn merge_into(
    conn: &Connection,
    keep: &str,
    others: &[String],
    merged: Option<&Value>,
    tok: &dyn Tokens,
    run_id: &str,
    now: i64,
) -> Result<Merged> {
    let mut out = Merged::default();
    for other in others.iter().filter(|o| o.as_str() != keep) {
        if human(conn, other)?.touched() {
            out.left.push(other.clone());
            continue;
        }
        let (kept_examples, other_examples, kept_at, other_at): (String, String, i64, i64) = conn
            .query_row(
            "SELECT k.examples, o.examples, k.created_at, o.created_at FROM lessons k, lessons o \
              WHERE k.id = ?1 AND o.id = ?2",
            params![keep, other],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
        let examples = if other_at > kept_at {
            merge_examples(&parse(&other_examples), &parse(&kept_examples))
        } else {
            merge_examples(&parse(&kept_examples), &parse(&other_examples))
        };
        conn.execute(
            "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, weight, created_at) \
             SELECT 'lesson', ?1, record_id, quote_start, quote_end, weight, created_at FROM provenance \
              WHERE object_type = 'lesson' AND object_id = ?2",
            params![keep, other],
        )?;
        conn.execute(
            "UPDATE lesson_candidates SET lesson_id = ?1 WHERE lesson_id = ?2",
            params![keep, other],
        )?;
        conn.execute(
            "UPDATE correction_moments SET lesson_id = ?1 WHERE lesson_id = ?2",
            params![keep, other],
        )?;
        conn.execute(
            "UPDATE lessons SET examples = ?2, \
               times_triggered = times_triggered + (SELECT times_triggered FROM lessons WHERE id = ?3), \
               times_violated = times_violated + (SELECT times_violated FROM lessons WHERE id = ?3), \
               updated_at = ?4 WHERE id = ?1",
            params![keep, examples.to_string(), other, now],
        )?;
        conn.execute(
            "UPDATE lessons SET status = 'archived', merged_into = ?2, updated_at = ?3 WHERE id = ?1",
            params![other, keep, now],
        )?;
        event(conn, other, "merged", None, None, now)?;
        event(conn, keep, "merged", None, None, now)?;
        write_chunk(conn, other, tok)?;
        out.archived.push(other.clone());
    }
    if let (Some(m), Some(l)) = (merged.filter(|m| m.is_object()), lesson(conn, keep)?) {
        let h = human(conn, keep)?;
        let text = |k: &str| {
            m.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let mut suggestion = serde_json::Map::new();
        let mut take = |field: &str, current: &str| -> String {
            let new = text(field);
            // an exception a member has is never dropped
            if new == current || (new.is_empty() && field != "applies_when") {
                return current.to_string();
            }
            if h.locked(field) {
                suggestion.insert(field.to_string(), Value::from(new));
                return current.to_string();
            }
            new
        };
        let title = take("title", &l.title);
        let rule = take("rule", &l.rule);
        let applies_when = take("applies_when", &l.applies_when);
        let never_when = take("never_when", &l.never_when);
        let wanted = text("scope");
        let (scope, space_id, project_id) =
            if h.locked("scope") || wanted.is_empty() || wanted == l.scope {
                (l.scope.clone(), l.space_id.clone(), l.project_id.clone())
            } else {
                let (s, sp, pr) =
                    resolve_scope(&wanted, l.project_id.as_deref(), l.space_id.as_deref());
                (s.to_string(), sp, pr)
            };
        let changed = title != l.title
            || rule != l.rule
            || applies_when != l.applies_when
            || never_when != l.never_when
            || scope != l.scope;
        if changed {
            conn.execute(
                "UPDATE lessons SET title = ?2, rule = ?3, applies_when = ?4, never_when = ?5, scope = ?6, \
                   space_id = ?7, project_id = ?8, run_id = ?9, updated_at = ?10 WHERE id = ?1",
                params![keep, title, rule, applies_when, never_when, scope, space_id, project_id, run_id, now],
            )?;
        }
        if !suggestion.is_empty() {
            out.suggested = true;
            inbox(
                conn,
                INBOX_WORDING,
                keep,
                &json!({"title": "Suggested wording update", "suggested": suggestion, "run_id": run_id}),
                now,
            )?;
        }
    }
    write_chunk(conn, keep, tok)?;
    recompute(conn, keep, now)?;
    Ok(out)
}

/// A second reading of a moment replaces the first (§1.4): the earlier candidate no longer counts.
/// When the lesson it had made or joined is left without any confirmation, and no person decided
/// about it, the lesson is archived (never deleted). Returns the lesson that was archived.
pub fn supersede(
    conn: &Connection,
    earlier: &Candidate,
    tok: &dyn Tokens,
    run_id: &str,
    now: i64,
) -> Result<Option<String>> {
    conn.execute(
        "UPDATE lesson_candidates SET status = 'superseded', merge_run_id = ?2, decided_at = coalesce(decided_at, ?3) \
          WHERE id = ?1",
        params![earlier.id, run_id, now],
    )?;
    let Some(lesson_id) = &earlier.lesson_id else {
        return Ok(None);
    };
    let left: i64 = conn.query_row(
        "SELECT count(*) FROM lesson_candidates WHERE lesson_id = ?1 AND status IN ('created', 'merged')",
        [lesson_id],
        |r| r.get(0),
    )?;
    let active = lesson(conn, lesson_id)?.is_some_and(|l| l.status == "active");
    if left > 0 || !active || human(conn, lesson_id)?.touched() {
        recompute(conn, lesson_id, now)?;
        return Ok(None);
    }
    conn.execute(
        "UPDATE lessons SET status = 'archived', updated_at = ?2 WHERE id = ?1",
        params![lesson_id, now],
    )?;
    event(conn, lesson_id, "archived", None, None, now)?;
    write_chunk(conn, lesson_id, tok)?;
    Ok(Some(lesson_id.clone()))
}

/// A second reading of the moment a lesson was made from says the same rule again (§1.4): the lesson
/// stays, gets the new evidence, and — when `take_text` — the new wording in every field no person
/// wrote. No new correction is counted.
#[allow(
    clippy::too_many_arguments,
    reason = "one call per candidate with its run context"
)]
pub fn reread(
    conn: &Connection,
    lesson_id: &str,
    cand: &Candidate,
    cosine: Option<f32>,
    take_text: bool,
    tok: &dyn Tokens,
    merge_run: &str,
    now: i64,
) -> Result<bool> {
    if write_provenance(conn, lesson_id, &cand.evidence, now)? == 0 {
        drop_candidate(conn, cand, merge_run, now)?;
        return Ok(false);
    }
    decide_candidate(
        conn,
        cand,
        "merged",
        Some(lesson_id),
        cosine,
        merge_run,
        now,
    )?;
    let h = human(conn, lesson_id)?;
    if take_text && !h.archived {
        if let Some(l) = lesson(conn, lesson_id)? {
            let pick = |field: &str, current: &str| -> String {
                let new = cand.text(field).trim();
                if h.locked(field) || new.is_empty() {
                    current.to_string()
                } else {
                    new.to_string()
                }
            };
            let (mistake, correction): (String, String) = conn.query_row(
                "SELECT mistake, correction FROM lessons WHERE id = ?1",
                [lesson_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let never_when = if h.locked("never_when") {
                l.never_when.clone()
            } else {
                cand.text("never_when").trim().to_string()
            };
            let triggers = cand
                .lesson
                .get("triggers")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let category = Some(cand.text("category")).filter(|c| !c.is_empty());
            conn.execute(
                "UPDATE lessons SET title = ?2, mistake = ?3, correction = ?4, rule = ?5, applies_when = ?6, \
                   never_when = ?7, triggers = ?8, tool_patterns = ?9, examples = ?10, \
                   category = coalesce(?11, category), \
                   created_by = CASE WHEN created_by = 'user' THEN created_by ELSE ?12 END, run_id = ?13, \
                   updated_at = ?14 \
                  WHERE id = ?1",
                params![
                    lesson_id,
                    pick("title", &l.title),
                    pick("mistake", &mistake),
                    pick("correction", &correction),
                    pick("rule", &l.rule),
                    pick("applies_when", &l.applies_when),
                    never_when,
                    triggers.to_string(),
                    serde_json::to_string(&tool_patterns(&triggers))?,
                    merge_examples(&cand.lesson["examples"], &Value::Null).to_string(),
                    category,
                    if cand.extracted_by == "llm" { "ai" } else { "rules" },
                    cand.run_id,
                    now
                ],
            )?;
            write_chunk(conn, lesson_id, tok)?;
        }
    }
    recompute(conn, lesson_id, now)?;
    Ok(true)
}

/// Put a card about a lesson into the Inbox; returns its id.
pub fn inbox(
    conn: &Connection,
    kind: &str,
    lesson_id: &str,
    payload: &Value,
    now: i64,
) -> Result<String> {
    let id = new_id("inb");
    conn.execute(
        "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
         VALUES (?1, ?2, 'lesson', ?3, ?4, ?5)",
        params![id, kind, lesson_id, payload.to_string(), now],
    )?;
    Ok(id)
}

/// "These two rules disagree" (§9.1): one open card per pair, both lessons stay active.
pub fn conflict(conn: &Connection, a: &str, b: &str, now: i64) -> Result<bool> {
    let open: i64 = conn.query_row(
        "SELECT count(*) FROM inbox_items WHERE kind = ?1 AND status = 'open' \
           AND ((object_id = ?2 AND json_extract(payload_json, '$.other') = ?3) \
             OR (object_id = ?3 AND json_extract(payload_json, '$.other') = ?2))",
        params![INBOX_CONFLICT, a, b],
        |r| r.get(0),
    )?;
    if open > 0 {
        return Ok(false);
    }
    let rule = |id: &str| -> Result<Option<String>> { Ok(lesson(conn, id)?.map(|l| l.rule)) };
    inbox(
        conn,
        INBOX_CONFLICT,
        a,
        &json!({"title": "These two rules disagree", "other": b, "rule": rule(a)?, "other_rule": rule(b)?}),
        now,
    )?;
    Ok(true)
}

/// §9.5 "ausgelöst": the lessons of one recall were handed to an AI. Each counts once per session
/// (or conversation); returns the lessons that were counted now.
pub fn mark_triggered(conn: &Connection, recall_id: &str, now: i64) -> Result<Vec<String>> {
    let key: Option<String> = conn
        .query_row(
            "SELECT coalesce(session_id, conv_key) FROM recall_log WHERE id = ?1",
            [recall_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let lessons: Vec<String> = {
        let mut st = conn.prepare_cached(
            "SELECT DISTINCT ri.object_id FROM recall_items ri JOIN lessons l ON l.id = ri.object_id \
              WHERE ri.recall_id = ?1 AND ri.object_type = 'lesson' ORDER BY ri.object_id",
        )?;
        let rows = st.query_map([recall_id], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut counted = Vec::new();
    for id in lessons {
        let seen: i64 = conn.query_row(
            "SELECT count(*) FROM lesson_events e LEFT JOIN recall_log r ON r.id = e.recall_id \
              WHERE e.lesson_id = ?1 AND e.event = 'triggered' \
                AND (e.recall_id = ?2 OR (?3 IS NOT NULL AND coalesce(r.session_id, r.conv_key) = ?3))",
            params![id, recall_id, key],
            |r| r.get(0),
        )?;
        if seen > 0 {
            continue;
        }
        conn.execute(
            "UPDATE lessons SET times_triggered = times_triggered + 1, last_triggered_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        conn.execute(
            "INSERT INTO lesson_events(lesson_id, event, recall_id, client, at) \
             SELECT ?1, 'triggered', id, client, ?3 FROM recall_log WHERE id = ?2",
            params![id, recall_id, now],
        )?;
        counted.push(id);
    }
    Ok(counted)
}
