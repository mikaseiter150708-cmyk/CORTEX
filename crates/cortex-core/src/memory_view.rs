//! What the Lessons view and the Inbox show, and what a person decides there (08 §5.4, §5.5).
//!
//! **Lessons.** The list with filters and sort, one lesson with its evidence (the original words,
//! cut out of the records by the stored quote offsets) and its history, and the four things a
//! person does: confirm, edit, archive, restore. Each of them leaves the marks the lessons step
//! looks for (05 §1.6, `lessons::store::Human`): a row in `human_overrides` with
//! `object_type = 'lesson'` (fields `confirmed`, `rule`, `title`, `severity`, `scope`,
//! `never_when`, `applies_when`, `status`) and a row in `lesson_events`. No run overwrites them.
//!
//! **Inbox.** The open and the decided cards, each with its question and the answers it offers.
//! An answer does what it says (set a space, archive a rule, take a suggested wording), keeps what
//! is needed to take it back in `inbox_items.resolution`, and can be undone. The card's own state
//! (resolved, dismissed, open again) is written by the Inbox store, [`crate::inbox`].
//!
//! A record is never changed here except for the place it is sorted into.

use crate::ingest::chunk::Tokens;
use crate::lessons::{store, Severity};
use crate::spaces_view::{check_opening, min_rank, space_rank, Opening};
use crate::{Error, Result};
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// `lesson_events.client` and the author of every mark written here.
pub const CLIENT: &str = "app";
/// Most rows one list answers with.
pub const MAX_ROWS: i64 = 1000;
const DAY_MS: i64 = 86_400_000;
const EXCERPT_CHARS: usize = 280;

fn invalid(m: impl Into<String>) -> Error {
    Error::Invalid(m.into())
}

fn given(v: Option<&String>) -> Option<&str> {
    v.map(|s| s.trim()).filter(|s| !s.is_empty())
}

// ------------------------------------------------------------------------------------------------
// lessons: reading
// ------------------------------------------------------------------------------------------------

/// Filters and sort of the lessons list; every field may be missing.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LessonQuery {
    /// `all` (default), `active` or `archived`.
    pub status: Option<String>,
    /// `low`, `med`, `high` or `critical`.
    pub severity: Option<String>,
    /// `global`, `space` or `project`.
    pub scope: Option<String>,
    /// A space id.
    pub space: Option<String>,
    /// A project id.
    pub project: Option<String>,
    /// Words to find in rule, title, mistake, correction, applies-when.
    pub q: Option<String>,
    /// Only lessons broken in the last N days (08 §5.4: 7).
    pub violated_days: Option<i64>,
    /// `last` (default), `severity`, `confidence`, `corrected`, `triggered`, `violated`, `used`,
    /// `rule`, `created`.
    pub sort: Option<String>,
    /// `asc` or `desc`.
    pub order: Option<String>,
    /// Page size (default and most: [`MAX_ROWS`]).
    pub limit: Option<i64>,
    /// Rows to skip.
    pub offset: Option<i64>,
}

/// A space or project by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Named {
    /// `spc_…` or `prj_…`
    pub id: String,
    /// Its name.
    pub name: String,
}

/// What a person decided about a lesson.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per kind of mark, as in lessons::store::Human"
)]
pub struct Marks {
    /// The person wrote it.
    pub created: bool,
    /// The person confirmed it.
    pub confirmed: bool,
    /// The person edited it.
    pub edited: bool,
    /// The person archived it.
    pub archived: bool,
    /// Fields the person set.
    pub fields: Vec<String>,
}

/// One lesson as the list shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonRow {
    /// `les_…`
    pub id: String,
    /// Title.
    pub title: String,
    /// The rule.
    pub rule: String,
    /// `avoid` or `keep_doing`.
    pub kind: String,
    /// Category of 05 §8.8, if known.
    pub category: Option<String>,
    /// `low`, `med`, `high`, `critical`.
    pub severity: String,
    /// 0 … 1 (05 §9.3).
    pub confidence: f64,
    /// `active` or `archived`.
    pub status: String,
    /// `global`, `space`, `project`.
    pub scope: String,
    /// Its space.
    pub space: Option<Named>,
    /// Its project.
    pub project: Option<Named>,
    /// How often the person had to say it.
    pub times_corrected: i64,
    /// How often it was handed to an AI.
    pub times_triggered: i64,
    /// How often it was broken although handed over.
    pub times_violated: i64,
    /// When the person last said it.
    pub last_corrected_at: Option<i64>,
    /// When it was last handed to an AI.
    pub last_triggered_at: Option<i64>,
    /// When it was last seen at all: said or handed over.
    pub last_seen_at: i64,
    /// When it was made.
    pub created_at: i64,
    /// Who made it (`rules`, `ai`, `user`, …).
    pub created_by: String,
    /// False while the person has not looked at it.
    pub reviewed: bool,
    /// The lesson it was merged into.
    pub merged_into: Option<String>,
    /// Records its evidence lies in.
    pub sources: i64,
    /// Where those records came from (`Claude Code`, …).
    pub clients: Vec<String>,
    /// The person's marks.
    pub marks: Marks,
}

/// The list with its counts and the places a scope can name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonList {
    /// Lessons that pass the filter.
    pub total: i64,
    /// Counts over all lessons: `all`, `active`, `archived`, `new`, `violated_7d`.
    pub counts: BTreeMap<&'static str, i64>,
    /// The page.
    pub lessons: Vec<LessonRow>,
    /// All spaces.
    pub spaces: Vec<Named>,
    /// All projects.
    pub projects: Vec<Named>,
}

/// One piece of evidence with the words themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EvidenceRow {
    /// The record.
    pub record_id: String,
    /// `rec_<num>`.
    pub short: String,
    /// `mistake`, `correction`, `confirmation` or `original_instruction`.
    pub role: String,
    /// The person said it.
    pub mine: bool,
    /// `user`, `assistant`, `machine`, `other`.
    pub speaker: String,
    /// The words, cut from the record by the stored offsets; missing when the record is hidden.
    pub quote: Option<String>,
    /// Character offset where the quote begins in the record's text.
    pub quote_start: Option<i64>,
    /// Character offset where it ends.
    pub quote_end: Option<i64>,
    /// When it was said (the claimed moment, else when it arrived).
    pub at: i64,
    /// Sealed while it happened.
    pub verified: bool,
    /// The conversation.
    pub conversation_id: Option<String>,
    /// Its title.
    pub conversation: Option<String>,
    /// Where it came from (`Claude Code`).
    pub source: String,
}

/// One line of a lesson's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EventRow {
    /// `created`, `corrected_again`, `triggered`, `violated`, `confirmed`, `merged`, `edited`,
    /// `archived`, `restored`.
    pub event: String,
    /// When.
    pub at: i64,
    /// The record it belongs to.
    pub record_id: Option<String>,
    /// Who (`app`, `claude-code`).
    pub client: Option<String>,
}

/// One lesson in full.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonDetail {
    /// The list fields.
    #[serde(flatten)]
    pub row: LessonRow,
    /// What the assistant did.
    pub mistake: String,
    /// What the person wanted instead.
    pub correction: String,
    /// When the rule applies.
    pub applies_when: String,
    /// When it does not.
    pub never_when: String,
    /// `[{"bad","good","record"}]`.
    pub examples: Value,
    /// The evidence, the person's own words first.
    pub evidence: Vec<EvidenceRow>,
    /// The history, newest first.
    pub history: Vec<EventRow>,
    /// Open Inbox cards about this lesson.
    pub inbox: Vec<String>,
}

const ROW_SQL: &str = "SELECT l.id, l.title, l.rule, l.kind, l.category, l.severity, l.confidence, l.status, \
    l.scope, l.space_id, sp.name, l.project_id, pr.name, l.times_corrected, l.times_triggered, \
    l.times_violated, l.last_corrected_at, l.last_triggered_at, l.created_at, l.created_by, l.reviewed, \
    l.merged_into, \
    (SELECT count(DISTINCT p.record_id) FROM provenance p WHERE p.object_type = 'lesson' AND p.object_id = l.id), \
    (SELECT group_concat(label, char(31)) FROM (SELECT DISTINCT k.label AS label FROM provenance p \
       JOIN records r ON r.id = p.record_id JOIN sources s ON s.id = r.source_id \
       JOIN source_kinds k ON k.kind = s.kind \
      WHERE p.object_type = 'lesson' AND p.object_id = l.id ORDER BY k.label)) \
    FROM lessons l LEFT JOIN spaces sp ON sp.id = l.space_id LEFT JOIN projects pr ON pr.id = l.project_id";

fn named(id: Option<String>, name: Option<String>) -> Option<Named> {
    match (id, name) {
        (Some(id), Some(name)) => Some(Named { id, name }),
        _ => None,
    }
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<LessonRow> {
    let last_corrected_at: Option<i64> = r.get(16)?;
    let last_triggered_at: Option<i64> = r.get(17)?;
    let created_at: i64 = r.get(18)?;
    let clients: Option<String> = r.get(23)?;
    Ok(LessonRow {
        id: r.get(0)?,
        title: r.get(1)?,
        rule: r.get(2)?,
        kind: r.get(3)?,
        category: r.get(4)?,
        severity: r.get(5)?,
        confidence: r.get(6)?,
        status: r.get(7)?,
        scope: r.get(8)?,
        space: named(r.get(9)?, r.get(10)?),
        project: named(r.get(11)?, r.get(12)?),
        times_corrected: r.get(13)?,
        times_triggered: r.get(14)?,
        times_violated: r.get(15)?,
        last_corrected_at,
        last_triggered_at,
        last_seen_at: last_corrected_at
            .unwrap_or(created_at)
            .max(last_triggered_at.unwrap_or(0)),
        created_at,
        created_by: r.get(19)?,
        reviewed: r.get(20)?,
        merged_into: r.get(21)?,
        sources: r.get(22)?,
        clients: clients
            .map(|c| c.split('\u{1f}').map(str::to_string).collect())
            .unwrap_or_default(),
        marks: Marks::default(),
    })
}

fn marks(conn: &Connection, lesson_id: &str) -> Result<Marks> {
    let h = store::human(conn, lesson_id)?;
    Ok(Marks {
        created: h.created,
        confirmed: h.confirmed,
        edited: h.edited,
        archived: h.archived,
        fields: h.fields.into_iter().collect(),
    })
}

fn names(conn: &Connection, table: &str) -> Result<Vec<Named>> {
    let mut st = conn.prepare(&format!(
        "SELECT id, name FROM {table} ORDER BY name COLLATE NOCASE, id"
    ))?;
    let rows = st.query_map([], |r| {
        Ok(Named {
            id: r.get(0)?,
            name: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn like(q: &str) -> String {
    let mut out = String::from("%");
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// The lessons list (08 §5.4): filtered, sorted, with the counts of the filter segment.
#[allow(
    clippy::too_many_lines,
    reason = "one filter after the other, then the page and the counts"
)]
pub fn list_lessons(conn: &Connection, q: &LessonQuery, now: i64) -> Result<LessonList> {
    let mut wh: Vec<String> = Vec::new();
    let mut args: Vec<Sql> = Vec::new();
    let mut arg = |v: Sql| {
        args.push(v);
        format!("?{}", args.len())
    };
    match given(q.status.as_ref()).unwrap_or("all") {
        "all" => {}
        s @ ("active" | "archived") => {
            wh.push(format!("l.status = {}", arg(Sql::from(s.to_string()))));
        }
        other => return Err(invalid(format!("unknown status: {other}"))),
    }
    if let Some(s) = given(q.severity.as_ref()) {
        if Severity::parse(s).is_none() {
            return Err(invalid(format!("unknown severity: {s}")));
        }
        wh.push(format!("l.severity = {}", arg(Sql::from(s.to_string()))));
    }
    if let Some(s) = given(q.scope.as_ref()) {
        if !matches!(s, "global" | "space" | "project") {
            return Err(invalid(format!("unknown scope: {s}")));
        }
        wh.push(format!("l.scope = {}", arg(Sql::from(s.to_string()))));
    }
    if let Some(s) = given(q.space.as_ref()) {
        wh.push(format!("l.space_id = {}", arg(Sql::from(s.to_string()))));
    }
    if let Some(s) = given(q.project.as_ref()) {
        wh.push(format!("l.project_id = {}", arg(Sql::from(s.to_string()))));
    }
    if let Some(s) = given(q.q.as_ref()) {
        let p = arg(Sql::from(like(s)));
        wh.push(format!(
            "(l.rule LIKE {p} ESCAPE '\\' OR l.title LIKE {p} ESCAPE '\\' OR l.mistake LIKE {p} ESCAPE '\\' \
              OR l.correction LIKE {p} ESCAPE '\\' OR l.applies_when LIKE {p} ESCAPE '\\')"
        ));
    }
    if let Some(days) = q.violated_days {
        if !(1..=3650).contains(&days) {
            return Err(invalid("violated_days is between 1 and 3650"));
        }
        let since = arg(Sql::from(now - days * DAY_MS));
        wh.push(format!(
            "EXISTS (SELECT 1 FROM lesson_events e WHERE e.lesson_id = l.id AND e.event = 'violated' AND e.at >= {since})"
        ));
    }
    let sort = given(q.sort.as_ref()).unwrap_or("last");
    let key = match sort {
        "last" => "coalesce(l.last_corrected_at, l.created_at)",
        "severity" => {
            "CASE l.severity WHEN 'critical' THEN 3 WHEN 'high' THEN 2 WHEN 'med' THEN 1 ELSE 0 END"
        }
        "confidence" => "l.confidence",
        "corrected" => "l.times_corrected",
        "triggered" => "l.times_triggered",
        "violated" => "l.times_violated",
        "used" => "coalesce(l.last_triggered_at, 0)",
        "rule" => "l.rule COLLATE NOCASE",
        "created" => "l.created_at",
        other => return Err(invalid(format!("unknown sort: {other}"))),
    };
    let dir = match (given(q.order.as_ref()), sort) {
        (Some("asc"), _) | (None, "rule") => "ASC",
        (Some("desc") | None, _) => "DESC",
        (Some(other), _) => return Err(invalid(format!("unknown order: {other}"))),
    };
    let wh = if wh.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", wh.join(" AND "))
    };
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM lessons l{wh}"),
        params_from_iter(args.iter()),
        |r| r.get(0),
    )?;
    let limit = q.limit.unwrap_or(MAX_ROWS).clamp(1, MAX_ROWS);
    let offset = q.offset.unwrap_or(0).max(0);
    let mut lessons: Vec<LessonRow> = {
        let mut st = conn.prepare(&format!(
            "{ROW_SQL}{wh} ORDER BY {key} {dir}, coalesce(l.last_corrected_at, l.created_at) DESC, l.id \
             LIMIT {limit} OFFSET {offset}"
        ))?;
        let rows = st.query_map(params_from_iter(args.iter()), row)?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for l in &mut lessons {
        l.marks = marks(conn, &l.id)?;
    }
    let (all, active, archived, fresh): (i64, i64, i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(status = 'active'), 0), coalesce(sum(status = 'archived'), 0), \
                coalesce(sum(status = 'active' AND reviewed = 0), 0) FROM lessons",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let violated: i64 = conn.query_row(
        "SELECT count(DISTINCT lesson_id) FROM lesson_events WHERE event = 'violated' AND at >= ?1",
        [now - 7 * DAY_MS],
        |r| r.get(0),
    )?;
    Ok(LessonList {
        total,
        counts: BTreeMap::from([
            ("all", all),
            ("active", active),
            ("archived", archived),
            ("new", fresh),
            ("violated_7d", violated),
        ]),
        lessons,
        spaces: names(conn, "spaces")?,
        projects: names(conn, "projects")?,
    })
}

fn cut(text: &str, start: i64, end: i64) -> String {
    let start = usize::try_from(start).unwrap_or(0);
    let len = usize::try_from(end).unwrap_or(0).saturating_sub(start);
    text.chars().skip(start).take(len).collect()
}

fn excerpt(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= EXCERPT_CHARS {
        return text.to_string();
    }
    let mut out: String = text.chars().take(EXCERPT_CHARS).collect();
    out.push('…');
    out
}

/// The evidence of a lesson (05 §8.8): every stored place with the words cut out of the record,
/// the person's own words first, then by time. A hidden record keeps its place and shows no words.
pub fn evidence(conn: &Connection, lesson_id: &str) -> Result<Vec<EvidenceRow>> {
    // the role of a place is kept with the candidate it came from
    let mut roles: BTreeMap<(String, i64), String> = BTreeMap::new();
    {
        let mut st = conn.prepare_cached(
            "SELECT evidence_json FROM lesson_candidates WHERE lesson_id = ?1 ORDER BY occurred_at, id",
        )?;
        let rows = st.query_map([lesson_id], |r| r.get::<_, String>(0))?;
        for json in rows {
            let list: Vec<crate::lessons::Evidence> =
                serde_json::from_str(&json?).unwrap_or_default();
            for e in list {
                let start = i64::try_from(e.quote_start).unwrap_or(0);
                roles.entry((e.record_id, start)).or_insert(e.role);
            }
        }
    }
    let mut st = conn.prepare_cached(
        "SELECT r.id, r.num, r.speaker, r.text, r.hidden, p.quote_start, p.quote_end, \
                coalesce(r.claimed_at, r.created_at), r.verified, r.conversation_id, c.title, k.label \
           FROM provenance p JOIN records r ON r.id = p.record_id \
           JOIN sources s ON s.id = r.source_id JOIN source_kinds k ON k.kind = s.kind \
           LEFT JOIN conversations c ON c.id = r.conversation_id \
          WHERE p.object_type = 'lesson' AND p.object_id = ?1 \
          ORDER BY r.speaker = 'user' DESC, coalesce(r.claimed_at, r.created_at), r.num, p.quote_start",
    )?;
    let rows = st.query_map([lesson_id], |r| {
        let id: String = r.get(0)?;
        let speaker: String = r.get(2)?;
        let text: String = r.get(3)?;
        let hidden: bool = r.get(4)?;
        let (start, end): (Option<i64>, Option<i64>) = (r.get(5)?, r.get(6)?);
        let quote = if hidden {
            None
        } else {
            Some(match (start, end) {
                (Some(a), Some(b)) => cut(&text, a, b),
                _ => excerpt(&text),
            })
        };
        Ok(EvidenceRow {
            short: format!("rec_{}", r.get::<_, i64>(1)?),
            role: String::new(),
            mine: speaker == "user",
            speaker,
            quote,
            quote_start: start,
            quote_end: end,
            at: r.get(7)?,
            verified: r.get(8)?,
            conversation_id: r.get(9)?,
            conversation: r.get(10)?,
            source: r.get(11)?,
            record_id: id,
        })
    })?;
    let mut out: Vec<EvidenceRow> = rows.collect::<std::result::Result<_, _>>()?;
    for e in &mut out {
        e.role = roles
            .get(&(e.record_id.clone(), e.quote_start.unwrap_or(0)))
            .cloned()
            .unwrap_or_else(|| if e.mine { "correction" } else { "mistake" }.to_string());
    }
    Ok(out)
}

/// One lesson with evidence and history; `NotFound` when there is none.
pub fn lesson_detail(conn: &Connection, id: &str) -> Result<LessonDetail> {
    let mut r = conn
        .query_row(&format!("{ROW_SQL} WHERE l.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("lesson {id}")))?;
    r.marks = marks(conn, id)?;
    let (mistake, correction, applies_when, never_when, examples): (
        String,
        String,
        String,
        String,
        String,
    ) = conn.query_row(
        "SELECT mistake, correction, applies_when, never_when, examples FROM lessons WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let history = {
        let mut st = conn.prepare_cached(
            "SELECT event, at, record_id, client FROM lesson_events WHERE lesson_id = ?1 \
              ORDER BY at DESC, id DESC LIMIT 200",
        )?;
        let rows = st.query_map([id], |r| {
            Ok(EventRow {
                event: r.get(0)?,
                at: r.get(1)?,
                record_id: r.get(2)?,
                client: r.get(3)?,
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let inbox = {
        let mut st = conn.prepare_cached(
            "SELECT id FROM inbox_items WHERE status = 'open' AND object_type = 'lesson' \
                AND (object_id = ?1 OR json_extract(payload_json, '$.other') = ?1) ORDER BY created_at, id",
        )?;
        let rows = st.query_map([id], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    Ok(LessonDetail {
        row: r,
        mistake,
        correction,
        applies_when,
        never_when,
        examples: serde_json::from_str(&examples).unwrap_or_else(|_| json!([])),
        evidence: evidence(conn, id)?,
        history,
        inbox,
    })
}

// ------------------------------------------------------------------------------------------------
// lessons: what the person does
// ------------------------------------------------------------------------------------------------

fn exists(conn: &Connection, id: &str) -> Result<store::Lesson> {
    store::lesson(conn, id)?.ok_or_else(|| Error::NotFound(format!("lesson {id}")))
}

fn event(conn: &Connection, lesson_id: &str, event: &str, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO lesson_events(lesson_id, event, client, at) VALUES (?1, ?2, ?3, ?4)",
        params![lesson_id, event, CLIENT, now],
    )?;
    Ok(())
}

/// The person's value of one field: one row per field, the latest value.
fn mark(
    conn: &Connection,
    lesson_id: &str,
    field: &str,
    value: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = 'lesson' AND object_id = ?1 AND field = ?2",
        params![lesson_id, field],
    )?;
    conn.execute(
        "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) \
         VALUES ('lesson', ?1, ?2, ?3, ?4)",
        params![lesson_id, field, value, now],
    )?;
    Ok(())
}

fn unmark(conn: &Connection, lesson_id: &str, field: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = 'lesson' AND object_id = ?1 AND field = ?2",
        params![lesson_id, field],
    )?;
    Ok(())
}

/// "Confirm" (05 §9.3): the person stands behind the rule, its confidence is 1 and stays 1.
/// Confirming twice changes nothing.
pub fn confirm(conn: &Connection, id: &str, now: i64) -> Result<()> {
    exists(conn, id)?;
    if store::human(conn, id)?.confirmed {
        conn.execute(
            "UPDATE lessons SET reviewed = 1 WHERE id = ?1 AND reviewed = 0",
            [id],
        )?;
        return Ok(());
    }
    mark(conn, id, "confirmed", Some("1"), now)?;
    event(conn, id, "confirmed", now)?;
    conn.execute(
        "UPDATE lessons SET confidence = 1.0, reviewed = 1, updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    Ok(())
}

/// What a person changes on a lesson; a missing field stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonEdit {
    /// The rule (1–160 characters).
    pub rule: Option<String>,
    /// The title (1–80 characters).
    pub title: Option<String>,
    /// `low`, `med`, `high`, `critical`. Only the person lowers a severity (05 §9.4).
    pub severity: Option<String>,
    /// `global`, `space` (with `space_id`) or `project` (with `project_id`).
    pub scope: Option<String>,
    /// The space of a `space` scope.
    pub space_id: Option<String>,
    /// The project of a `project` scope.
    pub project_id: Option<String>,
    /// When the rule does not apply (up to 240 characters).
    pub never_when: Option<String>,
    /// When it applies (up to 240 characters).
    pub applies_when: Option<String>,
}

fn text_field(name: &str, v: &str, min: usize, max: usize) -> Result<String> {
    let v = v.trim();
    let n = v.chars().count();
    if n < min {
        return Err(invalid(format!("{name} must not be empty")));
    }
    if n > max {
        return Err(invalid(format!("{name} has at most {max} characters")));
    }
    Ok(v.to_string())
}

/// "Edit": write the changed fields, mark each as set by the person (`human_overrides`), note the
/// edit in the history. Returns the fields that changed; an edit that changes nothing leaves no mark.
pub fn edit(
    conn: &Connection,
    id: &str,
    e: &LessonEdit,
    tok: &dyn Tokens,
    now: i64,
    opening: Opening,
) -> Result<Vec<&'static str>> {
    let l = exists(conn, id)?;
    let mut changed: Vec<&'static str> = Vec::new();
    let mut set = |field: &'static str, column: &str, value: &str| -> Result<()> {
        conn.execute(
            &format!("UPDATE lessons SET {column} = ?2 WHERE id = ?1"),
            params![id, value],
        )?;
        mark(conn, id, field, Some(value), now)?;
        changed.push(field);
        Ok(())
    };
    if let Some(v) = &e.rule {
        let v = text_field("rule", v, 1, 160)?;
        if v != l.rule {
            set("rule", "rule", &v)?;
        }
    }
    if let Some(v) = &e.title {
        let v = text_field("title", v, 1, 80)?;
        if v != l.title {
            set("title", "title", &v)?;
        }
    }
    if let Some(v) = &e.never_when {
        let v = text_field("never_when", v, 0, 240)?;
        if v != l.never_when {
            set("never_when", "never_when", &v)?;
        }
    }
    if let Some(v) = &e.applies_when {
        let v = text_field("applies_when", v, 0, 240)?;
        if v != l.applies_when {
            set("applies_when", "applies_when", &v)?;
        }
    }
    if let Some(v) = &e.severity {
        let s = Severity::parse(v).ok_or_else(|| invalid(format!("unknown severity: {v}")))?;
        if s != l.severity {
            set("severity", "severity", s.as_str())?;
        }
    }
    if let Some(scope) = &e.scope {
        let (space, project): (Option<String>, Option<String>) = match scope.as_str() {
            "global" => (None, None),
            "space" => {
                let sp = given(e.space_id.as_ref())
                    .ok_or_else(|| invalid("a space scope needs space_id"))?;
                let found: Option<String> = conn
                    .query_row("SELECT id FROM spaces WHERE id = ?1", [sp], |r| r.get(0))
                    .optional()?;
                (
                    Some(found.ok_or_else(|| Error::NotFound(format!("space {sp}")))?),
                    None,
                )
            }
            "project" => {
                let pr = given(e.project_id.as_ref())
                    .ok_or_else(|| invalid("a project scope needs project_id"))?;
                let found: Option<Option<String>> = conn
                    .query_row("SELECT space_id FROM projects WHERE id = ?1", [pr], |r| {
                        r.get(0)
                    })
                    .optional()?;
                (
                    found.ok_or_else(|| Error::NotFound(format!("project {pr}")))?,
                    Some(pr.to_string()),
                )
            }
            other => return Err(invalid(format!("unknown scope: {other}"))),
        };
        if *scope != l.scope || space != l.space_id || project != l.project_id {
            check_scope(conn, &l, scope, space.as_deref(), opening)?;
            conn.execute(
                "UPDATE lessons SET scope = ?2, space_id = ?3, project_id = ?4 WHERE id = ?1",
                params![id, scope, space, project],
            )?;
            let value = match (scope.as_str(), &space, &project) {
                ("project", _, Some(p)) => format!("project:{p}"),
                ("space", Some(s), _) => format!("space:{s}"),
                _ => "global".to_string(),
            };
            mark(conn, id, "scope", Some(&value), now)?;
            changed.push("scope");
        }
    }
    if changed.is_empty() {
        return Ok(changed);
    }
    conn.execute(
        "UPDATE lessons SET reviewed = 1, updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    event(conn, id, "edited", now)?;
    // the meaning search finds the rule by its new words
    store::write_chunk(conn, id, tok)?;
    store::recompute(conn, id, now)?;
    Ok(changed)
}

fn set_status(conn: &Connection, id: &str, status: &str, tok: &dyn Tokens, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE lessons SET status = ?2, reviewed = 1, updated_at = ?3 WHERE id = ?1",
        params![id, status, now],
    )?;
    event(
        conn,
        id,
        if status == "archived" {
            "archived"
        } else {
            "restored"
        },
        now,
    )?;
    store::write_chunk(conn, id, tok)?;
    Ok(())
}

/// "Archive": the rule is put away and no run brings it back (05 §9, `Human::archived`). Returns
/// false when it was archived already.
pub fn archive(conn: &Connection, id: &str, tok: &dyn Tokens, now: i64) -> Result<bool> {
    let l = exists(conn, id)?;
    if l.status == "archived" {
        return Ok(false);
    }
    mark(conn, id, "status", Some("archived"), now)?;
    set_status(conn, id, "archived", tok, now)?;
    Ok(true)
}

/// "Restore": an archived rule is active again, by the person's word. A lesson that was merged
/// into another stays where it is. Returns false when it was active already.
pub fn restore(conn: &Connection, id: &str, tok: &dyn Tokens, now: i64) -> Result<bool> {
    let l = exists(conn, id)?;
    if l.status == "active" {
        return Ok(false);
    }
    let merged: Option<String> =
        conn.query_row("SELECT merged_into FROM lessons WHERE id = ?1", [id], |r| {
            r.get(0)
        })?;
    if merged.is_some() {
        return Err(invalid(
            "this rule was merged into another one and cannot be restored",
        ));
    }
    mark(conn, id, "status", Some("active"), now)?;
    set_status(conn, id, "active", tok, now)?;
    store::recompute(conn, id, now)?;
    Ok(true)
}

// ------------------------------------------------------------------------------------------------
// inbox
// ------------------------------------------------------------------------------------------------

/// One answer a card offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Action {
    /// What `resolve` takes as `action`.
    pub id: &'static str,
    /// The button text.
    pub label: String,
    /// `space` or `project`: the answer needs one of these as `value`.
    pub needs: Option<&'static str>,
}

/// One card of the Inbox.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InboxItem {
    /// `inb_…`
    pub id: String,
    /// `space_unsure`, `project_unsure`, `lesson_conflict`, `lesson_update`,
    /// `lesson_archived_corrected`, or a kind this view does not know yet.
    pub kind: String,
    /// `spaces`, `lessons` or `other`: the filter segment it belongs to.
    pub group: &'static str,
    /// The head in capitals (08 §5.5).
    pub head: String,
    /// The question in one sentence.
    pub title: String,
    /// What the card shows; depends on the kind.
    pub body: Value,
    /// The answers, the first one is the suggested one.
    pub actions: Vec<Action>,
    /// `open`, `resolved`, `dismissed`, `snoozed`.
    pub status: String,
    /// The answer that was given (`action`, `label`, `value`).
    pub resolution: Option<Value>,
    /// What it is about.
    pub object_type: Option<String>,
    /// Its id.
    pub object_id: Option<String>,
    /// When it was asked.
    pub created_at: i64,
    /// When it was answered.
    pub resolved_at: Option<i64>,
}

/// The Inbox list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inbox {
    /// The cards: open ones oldest first by priority, decided ones newest first.
    pub items: Vec<InboxItem>,
    /// `open`, `done`, and the open cards per group (`spaces`, `lessons`, `other`).
    pub counts: BTreeMap<&'static str, i64>,
    /// All spaces ("Other space").
    pub spaces: Vec<Named>,
    /// All projects ("Other project").
    pub projects: Vec<Named>,
}

fn group(kind: &str) -> &'static str {
    match kind {
        "space_unsure" | "project_unsure" => "spaces",
        k if k.starts_with("lesson_") => "lessons",
        _ => "other",
    }
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// A lesson as a card shows it: the rule, when it was said, the person's words.
fn brief(conn: &Connection, id: &str) -> Result<Value> {
    let Some(l) = store::lesson(conn, id)? else {
        return Ok(Value::Null);
    };
    let said = evidence(conn, id)?
        .into_iter()
        .find(|e| e.mine && e.quote.is_some());
    Ok(json!({
        "id": l.id, "rule": l.rule, "title": l.title, "severity": l.severity.as_str(), "status": l.status,
        "said_at": l.said_at(),
        "quote": said.as_ref().and_then(|e| e.quote.clone()),
        "record_id": said.as_ref().map(|e| e.record_id.clone()),
        "source": said.as_ref().map(|e| e.source.clone()),
    }))
}

fn record_excerpt(conn: &Connection, record_id: &str) -> Result<Value> {
    let found: Option<(i64, String, bool, i64, String)> = conn
        .query_row(
            "SELECT num, text, hidden, coalesce(claimed_at, created_at), speaker FROM records WHERE id = ?1",
            [record_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    Ok(match found {
        Some((num, text, hidden, at, speaker)) => json!({
            "id": record_id, "short": format!("rec_{num}"), "at": at, "speaker": speaker,
            "excerpt": if hidden { Value::Null } else { json!(excerpt(&text)) },
        }),
        None => Value::Null,
    })
}

fn act(id: &'static str, label: impl Into<String>) -> Action {
    Action {
        id,
        label: label.into(),
        needs: None,
    }
}

/// Head, question, body and answers of one card.
#[allow(clippy::too_many_lines, reason = "one arm per kind of card")]
fn present(
    conn: &Connection,
    kind: &str,
    object_id: Option<&str>,
    p: &Value,
) -> Result<(String, String, Value, Vec<Action>)> {
    let object = object_id.unwrap_or_default();
    Ok(match kind {
        "space_unsure" | "project_unsure" => {
            let space = kind == "space_unsure";
            let name = text(p, "name").unwrap_or("?").to_string();
            let conversation = match text(p, "conversation_id") {
                Some(c) => conn
                    .query_row(
                        "SELECT title, message_count FROM conversations WHERE id = ?1",
                        [c],
                        |r| Ok(json!({"id": c, "title": r.get::<_, Option<String>>(0)?, "messages": r.get::<_, i64>(1)?})),
                    )
                    .optional()?
                    .unwrap_or(Value::Null),
                None => Value::Null,
            };
            let record = match text(p, "record_id") {
                Some(r) => record_excerpt(conn, r)?,
                None => Value::Null,
            };
            let body = json!({
                "field": if space { "space" } else { "project" },
                "suggestion": {"id": p.get("value"), "name": name, "sure": p.get("mean_conf")},
                "records": p.get("records"),
                "conversation": conversation,
                "record": record,
            });
            let other = Action {
                id: "other",
                label: if space {
                    "Other space"
                } else {
                    "Other project"
                }
                .to_string(),
                needs: Some(if space { "space" } else { "project" }),
            };
            (
                if space {
                    "WHERE DOES THIS GO?"
                } else {
                    "WHICH PROJECT?"
                }
                .to_string(),
                text(p, "question").map_or_else(|| format!("Is this {name}?"), str::to_string),
                body,
                vec![
                    act("accept", name),
                    other,
                    act(
                        "unsorted",
                        if space {
                            "Leave unsorted"
                        } else {
                            "No project"
                        },
                    ),
                ],
            )
        }
        store::INBOX_CONFLICT => {
            let other = text(p, "other").unwrap_or_default();
            let (a, b) = (brief(conn, object)?, brief(conn, other)?);
            // the newer rule first: "Keep new" is the suggested answer (05 §9.1)
            let newer_first = a.get("said_at").and_then(Value::as_i64)
                >= b.get("said_at").and_then(Value::as_i64);
            let (new, old) = if newer_first { (a, b) } else { (b, a) };
            (
                "THESE TWO RULES DISAGREE".to_string(),
                "Which rule holds?".to_string(),
                json!({"new": new, "old": old}),
                vec![
                    act("keep_new", "Keep new"),
                    act("keep_old", "Keep old"),
                    act("both", "Both are true"),
                ],
            )
        }
        store::INBOX_WORDING => {
            let l = brief(conn, object)?;
            let suggested = p.get("suggested").cloned().unwrap_or_else(|| json!({}));
            let mut current = Map::new();
            if let (Some(fields), Some(found)) =
                (suggested.as_object(), store::lesson(conn, object)?)
            {
                for f in fields.keys() {
                    let v = match f.as_str() {
                        "rule" => found.rule.clone(),
                        "title" => found.title.clone(),
                        "applies_when" => found.applies_when.clone(),
                        "never_when" => found.never_when.clone(),
                        _ => continue,
                    };
                    current.insert(f.clone(), Value::from(v));
                }
            }
            (
                "SUGGESTED WORDING UPDATE".to_string(),
                "Take the new wording for this rule?".to_string(),
                json!({"lesson": l, "current": current, "suggested": suggested}),
                vec![act("apply", "Apply"), act("keep", "Keep mine")],
            )
        }
        store::INBOX_ARCHIVED => {
            let record = match text(p, "record") {
                Some(r) => record_excerpt(conn, r)?,
                None => Value::Null,
            };
            (
                "ARCHIVED RULE CORRECTED AGAIN".to_string(),
                "You corrected an AI on a rule you archived. Bring the rule back?".to_string(),
                json!({"lesson": brief(conn, object)?, "record": record}),
                vec![act("restore", "Restore rule"), act("keep", "Keep archived")],
            )
        }
        // spec 24 §4.2: a hypothesis with a time reference; the fields are filled in and editable,
        // the answer (`value`: the edited fields as JSON) seals the commitment
        crate::directions::predict::INBOX_SUGGEST => {
            let suggestion = p.get("suggestion").cloned().unwrap_or(Value::Null);
            (
                "PREDICTION".to_string(),
                "Add a check date?".to_string(),
                json!({
                    "statement": text(p, "statement"),
                    "time_words": text(p, "time_words"),
                    "suggestion": suggestion,
                    "direction": crate::directions::predict::facts(conn, object)?,
                    "record": match text(p, "record") {
                        Some(r) => record_excerpt(conn, r)?,
                        None => Value::Null,
                    },
                }),
                vec![act("commit", "Add check date")],
            )
        }
        // spec 24 §5: the check date has come (or a record may have settled it); the answer is an
        // ordinary outcome of the person, `value` their own sentence
        crate::directions::predict::INBOX_DUE => (
            "PREDICTION".to_string(),
            "Did it hold?".to_string(),
            json!({
                "direction": crate::directions::predict::facts(conn, object)?,
                "suggested": text(p, "suggested"),
                "record": match text(p, "record") {
                    Some(r) => record_excerpt(conn, r)?,
                    None => Value::Null,
                },
            }),
            vec![
                act("held", "Held"),
                act("failed", "Failed"),
                act("void", "Void"),
            ],
        ),
        // kinds of other steps: their question is shown, their answers arrive with their views
        other => (
            match other {
                "conflict" | "preference_conflict" | "decision_conflict" => {
                    "CONTRADICTION".to_string()
                }
                "entity_merge" => "SAME THING?".to_string(),
                _ => other.replace('_', " ").to_uppercase(),
            },
            text(p, "question")
                .or_else(|| text(p, "title"))
                .unwrap_or("This needs a look.")
                .to_string(),
            json!({
                "statement": text(p, "statement"),
                "record": match text(p, "record") {
                    Some(r) => record_excerpt(conn, r)?,
                    None => Value::Null,
                },
            }),
            Vec::new(),
        ),
    })
}

fn item(conn: &Connection, id: &str) -> Result<InboxItem> {
    let found = conn
        .query_row(
            "SELECT kind, object_type, object_id, payload_json, status, resolution, created_at, resolved_at \
               FROM inbox_items WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("inbox item {id}")))?;
    let (kind, object_type, object_id, payload, status, resolution, created_at, resolved_at) =
        found;
    let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
    let (head, title, body, actions) = present(conn, &kind, object_id.as_deref(), &payload)?;
    // what is needed to take an answer back stays inside
    let resolution = resolution
        .and_then(|r| serde_json::from_str::<Value>(&r).ok())
        .map(|mut r| {
            if let Some(o) = r.as_object_mut() {
                o.remove("undo");
            }
            r
        });
    Ok(InboxItem {
        id: id.to_string(),
        group: group(&kind),
        kind,
        head,
        title,
        body,
        actions,
        status,
        resolution,
        object_type,
        object_id,
        created_at,
        resolved_at,
    })
}

/// One card.
pub fn inbox_item(conn: &Connection, id: &str) -> Result<InboxItem> {
    item(conn, id)
}

/// The Inbox (08 §5.5). `status`: `open` (default; a snoozed card whose time has come counts),
/// `done` (answered or dismissed) or `all`.
pub fn list_inbox(conn: &Connection, status: Option<&str>, now: i64) -> Result<Inbox> {
    const OPEN: &str =
        "(status = 'open' OR (status = 'snoozed' AND coalesce(snoozed_until, 0) <= ?1))";
    let (wh, order) = match status
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("open")
    {
        "open" => (OPEN.to_string(), "priority DESC, created_at, id"),
        "done" => (
            "status IN ('resolved', 'dismissed') AND ?1 = ?1".to_string(),
            "resolved_at DESC, id DESC",
        ),
        "all" => (
            "?1 = ?1".to_string(),
            "status = 'open' DESC, created_at DESC, id DESC",
        ),
        other => return Err(invalid(format!("unknown status: {other}"))),
    };
    let ids: Vec<String> = {
        let mut st = conn.prepare(&format!(
            "SELECT id FROM inbox_items WHERE {wh} ORDER BY {order} LIMIT {MAX_ROWS}"
        ))?;
        let rows = st.query_map([now], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut items = Vec::with_capacity(ids.len());
    for id in &ids {
        items.push(item(conn, id)?);
    }
    let mut counts: BTreeMap<&'static str, i64> = BTreeMap::from([
        ("open", 0),
        ("done", 0),
        ("spaces", 0),
        ("lessons", 0),
        ("other", 0),
    ]);
    {
        let mut st = conn.prepare(&format!(
            "SELECT kind, {OPEN}, count(*) FROM inbox_items \
              WHERE {OPEN} OR status IN ('resolved', 'dismissed') GROUP BY 1, 2"
        ))?;
        let mut rows = st.query([now])?;
        while let Some(r) = rows.next()? {
            let (kind, open, n): (String, bool, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
            if open {
                *counts.entry("open").or_default() += n;
                *counts.entry(group(&kind)).or_default() += n;
            } else {
                *counts.entry("done").or_default() += n;
            }
        }
    }
    Ok(Inbox {
        items,
        counts,
        spaces: names(conn, "spaces")?,
        projects: names(conn, "projects")?,
    })
}

/// The lesson edit's check (D-072): a lesson is read where its scope is.
fn check_scope(
    conn: &Connection,
    l: &store::Lesson,
    scope: &str,
    space: Option<&str>,
    opening: Opening,
) -> Result<()> {
    // a lesson is read where its scope is: global is every approved agent (D-072)
    let rank = |scope: &str, space: Option<&str>| -> Result<u8> {
        if scope == "global" {
            Ok(2)
        } else {
            space_rank(conn, space)
        }
    };
    let old_space = if l.scope == "project" {
        l.project_id
            .as_deref()
            .map(|p| {
                conn.query_row("SELECT space_id FROM projects WHERE id = ?1", [p], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()
                .map(Option::flatten)
            })
            .transpose()?
            .flatten()
    } else {
        l.space_id.clone()
    };
    check_opening(
        opening,
        rank(&l.scope, old_space.as_deref())?,
        rank(scope, space)?,
        "changing where this lesson applies",
    )?;
    Ok(())
}

/// [`place`]'s check: the strictest place the entries are in now, against where they go (D-072).
fn check_place(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    records: &[(String, Option<String>)],
    value: Option<&str>,
    opening: Opening,
) -> Result<()> {
    // the strictest place the entries are in now, against where they go (D-072)
    let mut now_in: Vec<Option<String>> = records.iter().map(|(_, s)| s.clone()).collect();
    if object_type == "conversation" {
        now_in.push(
            conn.query_row(
                "SELECT space_id FROM conversations WHERE id = ?1",
                [object_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten(),
        );
    }
    check_opening(
        opening,
        min_rank(conn, now_in.iter().map(Option::as_deref))?,
        space_rank(conn, value)?,
        "moving these entries",
    )?;
    Ok(())
}

/// [`unplace`]'s check: taking an answer back moves the entries to where they were, maybe a more
/// open place (D-072).
fn check_unplace(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    u: &Value,
    previous: &Map<String, Value>,
    opening: Opening,
) -> Result<()> {
    // taking an answer back moves the entries to where they were: maybe a more open place
    for (old, records) in previous {
        let old = Some(old.as_str()).filter(|o| !o.is_empty());
        let mut now_in: Vec<Option<String>> = Vec::new();
        for r in records
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            now_in.push(
                conn.query_row("SELECT space_id FROM records WHERE id = ?1", [r], |x| {
                    x.get(0)
                })
                .optional()?
                .flatten(),
            );
        }
        check_opening(
            opening,
            min_rank(conn, now_in.iter().map(Option::as_deref))?,
            space_rank(conn, old)?,
            "taking this answer back",
        )?;
    }
    if object_type == "conversation" {
        let was = u.pointer("/container/was").and_then(Value::as_str);
        let current: Option<String> = conn
            .query_row(
                "SELECT space_id FROM conversations WHERE id = ?1",
                [object_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        check_opening(
            opening,
            space_rank(conn, current.as_deref())?,
            space_rank(conn, was)?,
            "taking this answer back",
        )?;
    }
    Ok(())
}

/// Sort what a card is about into a space or project by the person's word (or out of all of them
/// with `value = None`): the conversation with its current records, or one record. Every record
/// gets an annotation `created_by = 'user'`, the conversation or record a row in `human_overrides`
/// — the marks the classification step leaves alone (D-049). Returns what is needed to undo it.
fn place(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    field: &str,
    value: Option<&str>,
    now: i64,
    opening: Opening,
) -> Result<Value> {
    let (table, column) = match field {
        "space" => ("spaces", "space_id"),
        "project" => ("projects", "project_id"),
        other => return Err(invalid(format!("unknown field: {other}"))),
    };
    if let Some(v) = value {
        let known: bool = conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
            [v],
            |r| r.get(0),
        )?;
        if !known {
            return Err(Error::NotFound(format!("{field} {v}")));
        }
    }
    let scope = match object_type {
        "conversation" => "conversation_id = ?1 AND is_current = 1",
        "record" => "id = ?1",
        other => return Err(invalid(format!("cannot sort a {other}"))),
    };
    let records: Vec<(String, Option<String>)> = {
        let mut st = conn.prepare(&format!(
            "SELECT id, {column} FROM records WHERE {scope} ORDER BY num"
        ))?;
        let rows = st.query_map([object_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    if records.is_empty() {
        return Err(Error::NotFound(format!("{object_type} {object_id}")));
    }
    if field == "space" {
        check_place(conn, object_type, object_id, &records, value, opening)?;
    }
    // the key of an annotation is (record, field, moment): one moment later than all there are
    let last: Option<i64> = conn.query_row(
        &format!(
            "SELECT max(a.created_at) FROM record_annotations a WHERE a.field = ?2 \
               AND a.record_id IN (SELECT id FROM records WHERE {scope})"
        ),
        params![object_id, field],
        |r| r.get(0),
    )?;
    let at = now.max(last.map_or(now, |l| l + 1));
    let mut previous: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (record, old) in &records {
        conn.execute(
            "UPDATE record_annotations SET is_current = 0 WHERE record_id = ?1 AND field = ?2 AND is_current = 1",
            params![record, field],
        )?;
        conn.execute(
            "INSERT INTO record_annotations(record_id, field, value, confidence, created_by, created_at, is_current) \
             VALUES (?1, ?2, ?3, 1.0, 'user', ?4, 1)",
            params![record, field, value, at],
        )?;
        if field == "space" {
            conn.execute(
                "UPDATE records SET space_id = ?2, space_conf = CASE WHEN ?2 IS NULL THEN NULL ELSE 1.0 END WHERE id = ?1",
                params![record, value],
            )?;
        } else {
            conn.execute(
                "UPDATE records SET project_id = ?2 WHERE id = ?1",
                params![record, value],
            )?;
        }
        previous
            .entry(old.clone().unwrap_or_default())
            .or_default()
            .push(record.clone());
    }
    let mut container = Value::Null;
    if object_type == "conversation" {
        let old: Option<String> = conn.query_row(
            &format!("SELECT {column} FROM conversations WHERE id = ?1"),
            [object_id],
            |r| r.get(0),
        )?;
        conn.execute(
            &format!("UPDATE conversations SET {column} = ?2 WHERE id = ?1"),
            params![object_id, value],
        )?;
        container = json!({"was": old});
    }
    conn.execute(
        "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) \
         SELECT ?1, ?2, ?3, ?4, ?5 WHERE NOT EXISTS (SELECT 1 FROM human_overrides \
           WHERE object_type = ?1 AND object_id = ?2 AND field = ?3 AND value IS ?4)",
        params![object_type, object_id, field, value, at],
    )?;
    Ok(json!({
        "place": {"object_type": object_type, "object_id": object_id, "field": field, "value": value,
                  "at": at, "previous": previous, "container": container}
    }))
}

/// Take a [`place`] back: the person's annotations of that moment are removed, the one before
/// counts again, records and conversation are where they were.
fn unplace(conn: &Connection, u: &Value, opening: Opening) -> Result<()> {
    let (Some(object_type), Some(object_id), Some(field), Some(at)) = (
        text(u, "object_type"),
        text(u, "object_id"),
        text(u, "field"),
        u.get("at").and_then(Value::as_i64),
    ) else {
        return Err(invalid("this answer cannot be undone"));
    };
    let column = if field == "space" {
        "space_id"
    } else {
        "project_id"
    };
    let Some(previous) = u.get("previous").and_then(Value::as_object) else {
        return Err(invalid("this answer cannot be undone"));
    };
    if field == "space" {
        check_unplace(conn, object_type, object_id, u, previous, opening)?;
    }
    for (old, records) in previous {
        let old = Some(old.as_str()).filter(|o| !o.is_empty());
        for record in records
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            // an answer taken back leaves no annotation: the one before it is the latest again
            conn.execute(
                "DELETE FROM record_annotations \
                  WHERE record_id = ?1 AND field = ?2 AND created_at = ?3 AND created_by = 'user'",
                params![record, field, at],
            )?;
            conn.execute(
                "UPDATE record_annotations SET is_current = 1 WHERE record_id = ?1 AND field = ?2 \
                   AND created_at = (SELECT max(created_at) FROM record_annotations \
                                      WHERE record_id = ?1 AND field = ?2 AND created_at < ?3) \
                   AND NOT EXISTS (SELECT 1 FROM record_annotations \
                                    WHERE record_id = ?1 AND field = ?2 AND is_current = 1)",
                params![record, field, at],
            )?;
            if field == "space" {
                conn.execute(
                    "UPDATE records SET space_id = ?2, space_conf = (SELECT confidence FROM record_annotations \
                       WHERE record_id = ?1 AND field = 'space' AND is_current = 1 AND ?2 IS NOT NULL) WHERE id = ?1",
                    params![record, old],
                )?;
            } else {
                conn.execute(
                    &format!("UPDATE records SET {column} = ?2 WHERE id = ?1"),
                    params![record, old],
                )?;
            }
        }
    }
    if object_type == "conversation" {
        let was = u.pointer("/container/was").and_then(Value::as_str);
        conn.execute(
            &format!("UPDATE conversations SET {column} = ?2 WHERE id = ?1"),
            params![object_id, was],
        )?;
    }
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = ?1 AND object_id = ?2 AND field = ?3 \
           AND value IS ?4 AND created_at = ?5",
        params![object_type, object_id, field, text(u, "value"), at],
    )?;
    Ok(())
}

/// A card as stored: kind, object type, object id, payload, status, snoozed until.
type CardRow = (
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<i64>,
);

fn open_row(
    conn: &Connection,
    id: &str,
    now: i64,
) -> Result<(String, Option<String>, Option<String>, Value)> {
    let found: Option<CardRow> = conn
        .query_row(
            "SELECT kind, object_type, object_id, payload_json, status, snoozed_until FROM inbox_items WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let (kind, object_type, object_id, payload, status, until) =
        found.ok_or_else(|| Error::NotFound(format!("inbox item {id}")))?;
    let open = status == "open" || (status == "snoozed" && until.unwrap_or(0) <= now);
    if !open {
        return Err(invalid("this card was already decided; undo it first"));
    }
    Ok((
        kind,
        object_type,
        object_id,
        serde_json::from_str(&payload).unwrap_or(Value::Null),
    ))
}

/// Answer a card with one of its actions (`value`: the space or project of "Other …"). The answer
/// is carried out, the card is `resolved`, and what is needed to undo it is kept with it.
#[allow(clippy::too_many_lines, reason = "one arm per kind of answer")]
pub fn resolve(
    conn: &Connection,
    id: &str,
    action: &str,
    value: Option<&str>,
    tok: &dyn Tokens,
    now: i64,
    opening: Opening,
) -> Result<InboxItem> {
    let (kind, object_type, object_id, p) = open_row(conn, id, now)?;
    if crate::directions::predict::answers_card(&kind) {
        // its answer is a sealed entry: `directions::predict::answer` with the ledger
        return Err(invalid("this card is answered with a sealed entry"));
    }
    let object = object_id.as_deref().unwrap_or_default();
    let (_, _, _, actions) = present(conn, &kind, object_id.as_deref(), &p)?;
    let Some(chosen) = actions.iter().find(|a| a.id == action) else {
        return Err(invalid(format!("this card has no answer \"{action}\"")));
    };
    let mut label = chosen.label.clone();
    let undo: Value = match (kind.as_str(), action) {
        ("space_unsure" | "project_unsure", a) => {
            let field = if kind == "space_unsure" {
                "space"
            } else {
                "project"
            };
            let target = match a {
                "accept" => text(&p, "value"),
                "other" => Some(
                    value
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .ok_or_else(|| invalid(format!("this answer needs a {field}")))?,
                ),
                _ => None,
            };
            if let (Some(t), "other") = (target, a) {
                let table = if field == "space" {
                    "spaces"
                } else {
                    "projects"
                };
                let name: Option<String> = conn
                    .query_row(
                        &format!("SELECT name FROM {table} WHERE id = ?1"),
                        [t],
                        |r| r.get(0),
                    )
                    .optional()?;
                label = name.ok_or_else(|| Error::NotFound(format!("{field} {t}")))?;
            }
            place(
                conn,
                object_type.as_deref().unwrap_or_default(),
                object,
                field,
                target,
                now,
                opening,
            )?
        }
        (store::INBOX_CONFLICT, "keep_new" | "keep_old") => {
            let other = text(&p, "other").unwrap_or_default();
            let said =
                |l: &str| -> Result<i64> { Ok(store::lesson(conn, l)?.map_or(0, |l| l.said_at())) };
            let object_is_new = said(object)? >= said(other)?;
            let goes = if (action == "keep_new") == object_is_new {
                other
            } else {
                object
            };
            if archive(conn, goes, tok, now)? {
                json!({"restore": goes})
            } else {
                Value::Null
            }
        }
        (store::INBOX_WORDING, "apply") => {
            let l = exists(conn, object)?;
            let take = |k: &str| {
                p.pointer(&format!("/suggested/{k}"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            };
            let e = LessonEdit {
                rule: take("rule"),
                title: take("title"),
                applies_when: take("applies_when"),
                never_when: take("never_when"),
                ..LessonEdit::default()
            };
            let changed = edit(conn, object, &e, tok, now, opening)?;
            let mut was = Map::new();
            for f in changed {
                let old = match f {
                    "rule" => &l.rule,
                    "title" => &l.title,
                    "applies_when" => &l.applies_when,
                    "never_when" => &l.never_when,
                    _ => continue,
                };
                was.insert(f.to_string(), Value::from(old.clone()));
            }
            json!({"wording": {"lesson": object, "was": was}})
        }
        (store::INBOX_ARCHIVED, "restore") => {
            if restore(conn, object, tok, now)? {
                json!({"archive": object})
            } else {
                Value::Null
            }
        }
        // "Both are true", "Keep mine", "Keep archived": the answer itself is the decision
        _ => Value::Null,
    };
    let resolution =
        json!({"action": action, "label": label, "value": value, "by": CLIENT, "undo": undo});
    // the card's own state goes through the Inbox store; what the answer changed is done above
    crate::inbox::resolve(conn, id, &resolution, now)?;
    item(conn, id)
}

/// Put a card away without an answer.
pub fn dismiss(conn: &Connection, id: &str, now: i64) -> Result<InboxItem> {
    open_row(conn, id, now)?;
    crate::inbox::dismiss(conn, id, now)?;
    item(conn, id)
}

/// Take the answer to a card back: what it did is undone and the card is open again.
pub fn undo(
    conn: &Connection,
    id: &str,
    tok: &dyn Tokens,
    now: i64,
    opening: Opening,
) -> Result<InboxItem> {
    let found: Option<(String, Option<String>, String)> = conn
        .query_row(
            "SELECT status, resolution, kind FROM inbox_items WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (status, resolution, kind) =
        found.ok_or_else(|| Error::NotFound(format!("inbox item {id}")))?;
    if crate::directions::predict::answers_card(&kind) && status == "resolved" {
        // what the answer sealed is taken back by `directions::predict::undo`
        return Err(invalid("this card's answer is a sealed entry"));
    }
    if !matches!(status.as_str(), "resolved" | "dismissed") {
        return Err(invalid("this card has no answer to undo"));
    }
    let resolution: Value = resolution
        .and_then(|r| serde_json::from_str(&r).ok())
        .unwrap_or(Value::Null);
    let u = resolution.get("undo").cloned().unwrap_or(Value::Null);
    if let Some(p) = u.get("place") {
        unplace(conn, p, opening)?;
    }
    if let Some(l) = text(&u, "restore") {
        // archived by the answer: active again, and the person's "archived" mark goes with it
        if store::lesson(conn, l)?.is_some_and(|x| x.status == "archived") {
            unmark(conn, l, "status")?;
            set_status(conn, l, "active", tok, now)?;
            store::recompute(conn, l, now)?;
        }
    }
    if let Some(l) = text(&u, "archive") {
        archive(conn, l, tok, now)?;
    }
    if let (Some(l), Some(was)) = (
        u.pointer("/wording/lesson").and_then(Value::as_str),
        u.pointer("/wording/was").and_then(Value::as_object),
    ) {
        let take = |k: &str| was.get(k).and_then(Value::as_str).map(str::to_string);
        let e = LessonEdit {
            rule: take("rule"),
            title: take("title"),
            applies_when: take("applies_when"),
            never_when: take("never_when"),
            ..LessonEdit::default()
        };
        edit(conn, l, &e, tok, now, opening)?;
    }
    crate::inbox::undo(conn, id)?;
    item(conn, id)
}
