//! When a note arises and for which target (05 §12.1), and what is known about a target (§12.4):
//! its records, and the facts, decisions, lessons, dead ends and open directions that belong to it.
//! Only records an AI may read are looked at (`exclude::AI_READABLE_SQL`).

use super::{Kind, Target};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension as _};

/// `exclude::AI_READABLE_SQL` for a records table under the alias `r`.
pub const READABLE_R: &str = "r.is_current = 1 AND r.hidden = 0 AND r.ai_excluded = 0";

/// Area hub: records of the space.
pub const AREA_MIN_RECORDS: i64 = 40;
/// Area hub: conversations those records come from.
pub const AREA_MIN_CONVERSATIONS: i64 = 5;
/// Project: records.
pub const PROJECT_MIN_RECORDS: i64 = 20;
/// Project: or this many decisions.
pub const PROJECT_MIN_DECISIONS: i64 = 3;
/// Entity: mentions.
pub const ENTITY_MIN_MENTIONS: i64 = 8;
/// Entity: conversations with a mention.
pub const ENTITY_MIN_CONVERSATIONS: i64 = 2;
/// Records given to a write call (§12.4).
pub const TOP_RECORDS: usize = 40;
/// Share of those that are the person's own (§12.4).
pub const USER_SHARE: f64 = 0.6;
/// Half-life of the recency weight in days (§12.4).
pub const HALF_LIFE_DAYS: f64 = 180.0;
/// Objects of one kind in a note's material.
pub const MAX_OBJECTS: usize = 12;
const DAY_MS: f64 = 86_400_000.0;
/// Records of a target that are scored (the newest).
const SCORE_POOL: usize = 20_000;

/// A record of the material.
#[derive(Debug, Clone, PartialEq)]
pub struct Rec {
    /// `rec_…`
    pub id: String,
    /// `user`, `assistant`, `machine`, `other`.
    pub speaker: String,
    /// The stored text.
    pub text: String,
    /// `claimed_at ?? sealed_at`, ms.
    pub created_at: i64,
    /// Offset of its local time in minutes.
    pub tz_min: i64,
    /// When CORTEX sealed it, ms.
    pub sealed_at: i64,
}

/// A derived object of the material, with the words it rests on.
#[derive(Debug, Clone, PartialEq)]
pub struct Obj {
    /// `fact`, `decision`, `lesson`, `dead_end`, `direction`.
    pub object_type: &'static str,
    /// Its id.
    pub id: String,
    /// What it says, as one statement.
    pub text: String,
    /// Title (decisions, lessons), else empty.
    pub title: String,
    /// Severity of a lesson, else empty.
    pub severity: String,
    /// The moment it is about (decided, recorded, created), ms.
    pub at: i64,
    /// When the object was written, ms.
    pub created_at: i64,
    /// Up to three quotes from its provenance: record and character range.
    pub quotes: Vec<(String, usize, usize)>,
}

/// Everything a note about one target is written from.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// The target.
    pub target: Target,
    /// Its name: title of the note.
    pub title: String,
    /// First word of the status line: `Area hub`, `Project`, `Person`, `Tool`, …
    pub label: String,
    /// Space of the target.
    pub space_id: Option<String>,
    /// Name of that space.
    pub space_name: Option<String>,
    /// The project, for a project note.
    pub project_id: Option<String>,
    /// Slug of the project.
    pub project_slug: Option<String>,
    /// `projects.status`, for a project note.
    pub project_status: Option<String>,
    /// How many readable records belong to the target.
    pub record_count: i64,
    /// Oldest record `(created_at, tz_min)`.
    pub first: Option<(i64, i64)>,
    /// Newest record `(created_at, tz_min)`.
    pub last: Option<(i64, i64)>,
    /// The oldest record itself.
    pub first_record: Option<Rec>,
    /// The most important records (§12.4 item 3), most important first.
    pub records: Vec<Rec>,
    /// Records sealed after the note was last written (an update), newest first.
    pub fresh: Vec<Rec>,
    /// Active facts.
    pub facts: Vec<Obj>,
    /// Active decisions.
    pub decisions: Vec<Obj>,
    /// Active lessons.
    pub lessons: Vec<Obj>,
    /// Dead ends.
    pub dead_ends: Vec<Obj>,
    /// Open directions.
    pub directions: Vec<Obj>,
}

impl Material {
    /// `active` (a record in the last 30 days), `quiet` (31–180 days), `dormant` (older); `done`
    /// and `abandoned` only when the project says so.
    #[must_use]
    pub fn status_word(&self, now: i64) -> &'static str {
        match self.project_status.as_deref() {
            Some("done") => return "done",
            Some("dropped") => return "abandoned",
            _ => {}
        }
        let age_days = self
            .last
            .map_or(i64::MAX, |(at, _)| (now - at).max(0) / 86_400_000);
        match age_days {
            0..=30 => "active",
            31..=180 => "quiet",
            _ => "dormant",
        }
    }

    /// The status line: `Project · active · 2 December 2025 to 30 November 2026`.
    #[must_use]
    pub fn status_line(&self, status_word: &str) -> String {
        let date = |d: Option<(i64, i64)>| {
            d.map_or_else(String::new, |(at, tz)| super::text::long_date(at, tz))
        };
        format!(
            "{} \u{b7} {} \u{b7} {} to {}",
            self.label,
            status_word,
            date(self.first),
            date(self.last)
        )
    }

    /// Every object of the material.
    pub fn objects(&self) -> impl Iterator<Item = &Obj> {
        self.facts
            .iter()
            .chain(&self.decisions)
            .chain(&self.lessons)
            .chain(&self.dead_ends)
            .chain(&self.directions)
    }
}

/// The condition "record `r` belongs to the target", with the target id as `?1`.
fn belongs(kind: Kind) -> &'static str {
    match kind {
        Kind::AreaHub => "r.space_id = ?1",
        Kind::Project => {
            "(r.project_id = ?1 OR r.conversation_id IN (SELECT c.id FROM conversations c WHERE c.project_id = ?1))"
        }
        Kind::Entity => "r.id IN (SELECT m.record_id FROM entity_mentions m WHERE m.entity_id = ?1)",
        Kind::Topic => "0",
    }
}

fn ids(conn: &Connection, sql: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every target that has enough behind it for a note (§12.1): spaces with at least 40 records
/// from 5 conversations, projects with 20 records or 3 decisions, entities mentioned 8 times in at
/// least 2 conversations. Sorted by [`Target::key`].
pub fn qualifying(conn: &Connection) -> Result<Vec<Target>> {
    let mut out = Vec::new();
    let spaces = ids(
        conn,
        &format!(
            "SELECT s.id FROM spaces s WHERE \
               (SELECT count(*) FROM records r WHERE r.space_id = s.id AND {READABLE_R}) >= {AREA_MIN_RECORDS} \
               AND (SELECT count(DISTINCT r.conversation_id) FROM records r \
                     WHERE r.space_id = s.id AND {READABLE_R}) >= {AREA_MIN_CONVERSATIONS}"
        ),
    )?;
    out.extend(spaces.into_iter().map(|id| Target {
        kind: Kind::AreaHub,
        id,
    }));
    let projects = ids(
        conn,
        &format!(
            "SELECT p.id FROM projects p WHERE \
               (SELECT count(*) FROM records r WHERE {READABLE_R} AND (r.project_id = p.id OR r.conversation_id IN \
                   (SELECT c.id FROM conversations c WHERE c.project_id = p.id))) >= {PROJECT_MIN_RECORDS} \
               OR (SELECT count(*) FROM decisions d WHERE d.scope = 'project' AND d.scope_id = p.id \
                     AND d.status = 'active') >= {PROJECT_MIN_DECISIONS}"
        ),
    )?;
    out.extend(projects.into_iter().map(|id| Target {
        kind: Kind::Project,
        id,
    }));
    let entities = ids(
        conn,
        &format!(
            "SELECT e.id FROM entities e WHERE e.status = 'active' AND e.is_self = 0 \
               AND (SELECT count(*) FROM entity_mentions m JOIN records r ON r.id = m.record_id \
                     WHERE m.entity_id = e.id AND {READABLE_R}) >= {ENTITY_MIN_MENTIONS} \
               AND (SELECT count(DISTINCT r.conversation_id) FROM entity_mentions m JOIN records r ON r.id = m.record_id \
                     WHERE m.entity_id = e.id AND {READABLE_R}) >= {ENTITY_MIN_CONVERSATIONS}"
        ),
    )?;
    out.extend(entities.into_iter().map(|id| Target {
        kind: Kind::Entity,
        id,
    }));
    out.sort_by_key(Target::key);
    Ok(out)
}

fn rec(conn: &Connection, id: &str) -> Result<Option<Rec>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT r.id, r.speaker, r.text, r.created_at, r.created_tz_min, r.sealed_at \
                   FROM records r WHERE r.id = ?1 AND {READABLE_R}"
            ),
            [id],
            |r| {
                Ok(Rec {
                    id: r.get(0)?,
                    speaker: r.get(1)?,
                    // the echo rule (spec 25 §6)
                    text: crate::echo::blanked(r.get(2)?),
                    created_at: r.get(3)?,
                    tz_min: r.get(4)?,
                    sealed_at: r.get(5)?,
                })
            },
        )
        .optional()?)
}

/// Read one readable record (for a quote check or a rendered evidence line).
pub fn record(conn: &Connection, id: &str) -> Result<Option<Rec>> {
    rec(conn, id)
}

/// The most important records of a target: importance × `2^(−age / 180 d)`, the person's own first
/// (60 % of the places), most important first.
fn top_records(conn: &Connection, t: &Target, now: i64) -> Result<Vec<Rec>> {
    let mut st = conn.prepare(&format!(
        "SELECT r.id, r.speaker, r.created_at, coalesce(r.importance, 0.5) FROM records r \
          WHERE {} AND {READABLE_R} ORDER BY r.created_at DESC, r.num DESC LIMIT {SCORE_POOL}",
        belongs(t.kind)
    ))?;
    let rows = st.query_map([&t.id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, f64>(3)?,
        ))
    })?;
    let mut user = Vec::new();
    let mut other = Vec::new();
    for row in rows {
        let (id, speaker, at, importance) = row?;
        #[allow(clippy::cast_precision_loss, reason = "an age in days for a weight")]
        let age_days = (now - at).max(0) as f64 / DAY_MS;
        let score = importance * (-age_days / HALF_LIFE_DAYS).exp2();
        if speaker == "user" {
            user.push((score, at, id));
        } else {
            other.push((score, at, id));
        }
    }
    let order = |v: &mut Vec<(f64, i64, String)>| {
        v.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then(b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
    };
    order(&mut user);
    order(&mut other);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a share of forty places"
    )]
    let user_places = (TOP_RECORDS as f64 * USER_SHARE).round() as usize;
    let take_user = user
        .len()
        .min(user_places.max(TOP_RECORDS.saturating_sub(other.len())));
    let take_other = other.len().min(TOP_RECORDS - take_user);
    let mut picked: Vec<(f64, i64, String)> = user.into_iter().take(take_user).collect();
    picked.extend(other.into_iter().take(take_other));
    order(&mut picked);
    let mut out = Vec::with_capacity(picked.len());
    for (_, _, id) in picked {
        out.extend(rec(conn, &id)?);
    }
    Ok(out)
}

fn fresh_records(conn: &Connection, t: &Target, since: i64) -> Result<Vec<Rec>> {
    let found = {
        let mut st = conn.prepare(&format!(
            "SELECT r.id FROM records r WHERE {} AND {READABLE_R} AND r.sealed_at > ?2 \
              ORDER BY r.created_at DESC, r.num DESC LIMIT {TOP_RECORDS}",
            belongs(t.kind)
        ))?;
        let rows = st.query_map(params![t.id, since], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<String>>>()?
    };
    let mut out = Vec::with_capacity(found.len());
    for id in found {
        out.extend(rec(conn, &id)?);
    }
    Ok(out)
}

/// How many readable records of a target were sealed after `since`.
pub fn new_mentions(conn: &Connection, t: &Target, since: i64) -> Result<i64> {
    Ok(conn.query_row(
        &format!(
            "SELECT count(*) FROM records r WHERE {} AND {READABLE_R} AND r.sealed_at > ?2",
            belongs(t.kind)
        ),
        params![t.id, since],
        |r| r.get(0),
    )?)
}

fn quotes(conn: &Connection, object_type: &str, id: &str) -> Result<Vec<(String, usize, usize)>> {
    let mut st = conn.prepare_cached(&format!(
        "SELECT p.record_id, p.quote_start, p.quote_end, length(r.text) FROM provenance p \
           JOIN records r ON r.id = p.record_id \
          WHERE p.object_type = ?1 AND p.object_id = ?2 AND p.quote_start IS NOT NULL AND {READABLE_R} \
          ORDER BY p.weight DESC, r.created_at DESC, p.id LIMIT 3"
    ))?;
    let rows = st.query_map(params![object_type, id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (record, start, end, len) = row?;
        // an offset outside the record is no quote
        if start >= 0 && end > start && end <= len {
            out.push((
                record,
                usize::try_from(start).unwrap_or(0),
                usize::try_from(end).unwrap_or(0),
            ));
        }
    }
    Ok(out)
}

/// Objects of one type: `sql` selects `(id, text, title, severity, at, created_at)` with the target
/// as `?1`.
fn objects(
    conn: &Connection,
    object_type: &'static str,
    sql: &str,
    target: &str,
) -> Result<Vec<Obj>> {
    let found = {
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map([target], |r| {
            Ok(Obj {
                object_type,
                id: r.get(0)?,
                text: r.get(1)?,
                title: r.get(2)?,
                severity: r.get(3)?,
                at: r.get(4)?,
                created_at: r.get(5)?,
                quotes: Vec::new(),
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<Obj>>>()?
    };
    let mut out = Vec::with_capacity(found.len());
    for mut o in found {
        o.quotes = quotes(conn, object_type, &o.id)?;
        out.push(o);
    }
    Ok(out)
}

/// "The object has evidence among the target's records."
fn cited(object_type: &str, column: &str, kind: Kind) -> String {
    format!(
        "{column} IN (SELECT p.object_id FROM provenance p JOIN records r ON r.id = p.record_id \
           WHERE p.object_type = '{object_type}' AND {} AND {READABLE_R})",
        belongs(kind)
    )
}

#[allow(
    clippy::too_many_lines,
    reason = "one query per kind of object, each with its own link to the target"
)]
fn load_objects(conn: &Connection, m: &mut Material) -> Result<()> {
    let kind = m.target.kind;
    let id = m.target.id.clone();
    let own = |by_project: &str, by_space: &str| -> String {
        match kind {
            Kind::Project => format!("{by_project} OR "),
            Kind::AreaHub => format!("{by_space} OR "),
            _ => String::new(),
        }
    };
    // a fact belongs to the entity it is about (a project: its entity); an area takes the facts
    // that were said in it
    let fact_link = match kind {
        Kind::Entity => "f.subject_entity_id = ?1 OR f.object_entity_id = ?1".to_string(),
        Kind::Project => "(SELECT p.entity_id FROM projects p WHERE p.id = ?1) \
                          IN (f.subject_entity_id, f.object_entity_id)"
            .to_string(),
        _ => cited("fact", "f.id", kind),
    };
    m.facts = objects(
        conn,
        "fact",
        &format!(
            "SELECT f.id, s.name || CASE f.negated WHEN 1 THEN ': not ' ELSE ' ' END || replace(f.predicate, '_', ' ') \
                    || ' ' || f.object_text, '', '', f.recorded_at, f.created_at \
               FROM facts f JOIN entities s ON s.id = f.subject_entity_id \
              WHERE f.status = 'active' AND ({fact_link}) \
              ORDER BY f.confidence DESC, f.recorded_at DESC, f.id LIMIT {MAX_OBJECTS}"
        ),
        &id,
    )?;
    m.decisions = objects(
        conn,
        "decision",
        &format!(
            "SELECT d.id, d.decision, d.title, '', d.decided_at, d.created_at FROM decisions d \
              WHERE d.status = 'active' AND ({}{}) ORDER BY d.decided_at DESC, d.id LIMIT {MAX_OBJECTS}",
            own(
                "(d.scope = 'project' AND d.scope_id = ?1)",
                "(d.scope = 'space' AND d.scope_id = ?1)"
            ),
            cited("decision", "d.id", kind)
        ),
        &id,
    )?;
    m.lessons = objects(
        conn,
        "lesson",
        &format!(
            "SELECT l.id, l.rule, l.title, l.severity, l.updated_at, l.created_at FROM lessons l \
              WHERE l.status = 'active' AND ({}{}) \
              ORDER BY CASE l.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'med' THEN 2 ELSE 3 END, \
                       l.strength DESC, l.id LIMIT {MAX_OBJECTS}",
            own("l.project_id = ?1", "l.space_id = ?1"),
            cited("lesson", "l.id", kind)
        ),
        &id,
    )?;
    m.dead_ends = objects(
        conn,
        "dead_end",
        &format!(
            "SELECT x.id, x.statement || CASE x.reason WHEN '' THEN '' ELSE ' \u{2014} ' || x.reason END, \
                    x.statement, '', x.created_at, x.created_at FROM dead_ends x \
              WHERE ({}{}) ORDER BY x.created_at DESC, x.id LIMIT {MAX_OBJECTS}",
            own("x.project_id = ?1", "x.space_id = ?1"),
            cited("dead_end", "x.id", kind)
        ),
        &id,
    )?;
    m.directions = objects(
        conn,
        "direction",
        &format!(
            "SELECT y.id, y.statement, '', '', y.created_at, y.created_at FROM directions y \
              WHERE y.status = 'open' AND ({}{}) ORDER BY y.created_at DESC, y.id LIMIT {MAX_OBJECTS}",
            own("y.project_id = ?1", "y.space_id = ?1"),
            cited("direction", "y.id", kind)
        ),
        &id,
    )?;
    Ok(())
}

/// Read everything about a target. `since`: when its note was last written — records sealed after
/// that are the new material of an update. `None`: the target no longer exists.
#[allow(clippy::too_many_lines, reason = "one target, read from top to bottom")]
pub fn load(
    conn: &Connection,
    t: &Target,
    now: i64,
    since: Option<i64>,
) -> Result<Option<Material>> {
    type Head = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let head: Option<Head> = match t.kind {
        Kind::AreaHub => conn
            .query_row("SELECT name, id FROM spaces WHERE id = ?1", [&t.id], |r| {
                Ok((
                    r.get(0)?,
                    "Area hub".to_string(),
                    Some(r.get::<_, String>(1)?),
                    None,
                    None,
                ))
            })
            .optional()?,
        Kind::Project => conn
            .query_row(
                "SELECT name, space_id, slug, status FROM projects WHERE id = ?1",
                [&t.id],
                |r| {
                    Ok((
                        r.get(0)?,
                        "Project".to_string(),
                        r.get(1)?,
                        Some(r.get::<_, String>(2)?),
                        Some(r.get::<_, String>(3)?),
                    ))
                },
            )
            .optional()?,
        Kind::Entity => conn
            .query_row(
                "SELECT e.name, coalesce(t.label, e.type), e.space_id FROM entities e \
                   LEFT JOIN entity_types t ON t.key = e.type WHERE e.id = ?1 AND e.status = 'active'",
                [&t.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, None, None)),
            )
            .optional()?,
        Kind::Topic => None,
    };
    let Some((title, label, space_id, project_slug, project_status)) = head else {
        return Ok(None);
    };
    let space_name: Option<String> = match &space_id {
        Some(s) => conn
            .query_row("SELECT name FROM spaces WHERE id = ?1", [s], |r| r.get(0))
            .optional()?,
        None => None,
    };
    let edge = |dir: &str| -> Result<Option<(String, i64, i64)>> {
        Ok(conn
            .query_row(
                &format!(
                    "SELECT r.id, r.created_at, r.created_tz_min FROM records r WHERE {} AND {READABLE_R} \
                      ORDER BY r.created_at {dir}, r.num {dir} LIMIT 1",
                    belongs(t.kind)
                ),
                [&t.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    };
    let first = edge("ASC")?;
    let last = edge("DESC")?;
    let record_count: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM records r WHERE {} AND {READABLE_R}",
            belongs(t.kind)
        ),
        [&t.id],
        |r| r.get(0),
    )?;
    let first_record = match &first {
        Some((id, _, _)) => rec(conn, id)?,
        None => None,
    };
    let mut m = Material {
        target: t.clone(),
        title,
        label,
        space_id,
        space_name,
        project_id: (t.kind == Kind::Project).then(|| t.id.clone()),
        project_slug,
        project_status,
        record_count,
        first: first.map(|(_, at, tz)| (at, tz)),
        last: last.map(|(_, at, tz)| (at, tz)),
        first_record,
        records: top_records(conn, t, now)?,
        fresh: match since {
            Some(s) => fresh_records(conn, t, s)?,
            None => Vec::new(),
        },
        facts: Vec::new(),
        decisions: Vec::new(),
        lessons: Vec::new(),
        dead_ends: Vec::new(),
        directions: Vec::new(),
    };
    load_objects(conn, &mut m)?;
    Ok(Some(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readable_condition_is_the_one_of_the_exclusion_rules() {
        let prefixed = crate::exclude::AI_READABLE_SQL
            .split(" AND ")
            .map(|c| format!("r.{c}"))
            .collect::<Vec<_>>()
            .join(" AND ");
        assert_eq!(READABLE_R, prefixed);
    }
}
