//! Storing a note (05 §12.2, §12.8): statements with their evidence, a new version in
//! `note_versions` that rewrites only what changed, and the marks of a person, which no run goes
//! past. Reading a note back in the form the views and MCP `get_note` use (§12.5).
//!
//! A person's edit makes the note theirs (`notes.created_by = 'user'` and a `human_overrides` row
//! `owner`): from then on a run changes neither the note nor its file and puts what it would have
//! changed into the Inbox. A statement the person removed is remembered
//! (`human_overrides.field = 'note_statement_rejected'`) and never written again.

use super::material::{Material, READABLE_R};
use super::text::{body_hash, iso_day, long_date, norm_body, same_key, slice_chars, slug};
use super::{render, Draft, Evidence, Kind, Section, Statement, Target, AGENT};
use crate::ids::new_id;
use crate::ledger::{AppendRequest, Ledger};
use crate::{Error, Result};
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// A note row, as far as the step needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteRow {
    /// `note_…`
    pub id: String,
    /// Title.
    pub title: String,
    /// Slug (file name).
    pub slug: String,
    /// `notes.current_version`.
    pub version: i64,
    /// A person edited it: it is theirs.
    pub human: bool,
    /// `notes.updated_at`.
    pub updated_at: i64,
    /// Path of its file, relative to the vault.
    pub file_path: Option<String>,
    /// Hash of the body last written to or read from that file.
    pub file_hash: Option<Vec<u8>>,
    /// The current body.
    pub body_md: String,
    /// `notes.note_kind`.
    pub kind: Option<String>,
    /// Target `(type, id)` of a system note.
    pub target: Option<(String, String)>,
    /// `notes.created_at`.
    pub created_at: i64,
    /// `notes.created_by`.
    pub created_by: String,
}

const NOTE_COLUMNS: &str = "n.id, n.title, n.slug, n.current_version, n.created_by, n.updated_at, n.file_path, \
    n.file_hash, n.body_md, n.note_kind, n.target_type, n.target_id, n.created_at, \
    EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = 'note' AND h.object_id = n.id AND h.field = 'owner')";

fn note_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<NoteRow> {
    let created_by: String = r.get(4)?;
    let target_type: Option<String> = r.get(10)?;
    let target_id: Option<String> = r.get(11)?;
    let marked: bool = r.get(13)?;
    Ok(NoteRow {
        id: r.get(0)?,
        title: r.get(1)?,
        slug: r.get(2)?,
        version: r.get(3)?,
        human: marked || created_by == "user",
        updated_at: r.get(5)?,
        file_path: r.get(6)?,
        file_hash: r.get(7)?,
        body_md: r.get(8)?,
        kind: r.get(9)?,
        target: target_type.zip(target_id),
        created_at: r.get(12)?,
        created_by,
    })
}

/// A note by its id.
pub fn get(conn: &Connection, note_id: &str) -> Result<Option<NoteRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {NOTE_COLUMNS} FROM notes n WHERE n.id = ?1"),
            [note_id],
            note_row,
        )
        .optional()?)
}

/// The system note of a target, if one was written.
pub fn find(conn: &Connection, t: &Target) -> Result<Option<NoteRow>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {NOTE_COLUMNS} FROM notes n \
                  WHERE n.target_type = ?1 AND n.target_id = ?2 AND n.origin = 'generated'"
            ),
            params![t.target_type(), t.id],
            note_row,
        )
        .optional()?)
}

/// The targets of all system notes, sorted by [`Target::key`].
pub fn targets(conn: &Connection) -> Result<Vec<Target>> {
    let mut st = conn.prepare(
        "SELECT target_type, target_id FROM notes WHERE origin = 'generated' AND target_type IS NOT NULL",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (ty, id) = row?;
        out.extend(Target::from_parts(&ty, &id));
    }
    out.sort_by_key(Target::key);
    Ok(out)
}

/// A stored statement that is not retired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// `st_…`
    pub id: String,
    /// Its section.
    pub section: Section,
    /// Position in the section.
    pub ord: i64,
    /// The statement.
    pub text: String,
    /// What stands under it.
    pub evidence: Vec<Evidence>,
}

fn evidence_of(conn: &Connection, statement_id: &str) -> Result<Vec<Evidence>> {
    let mut st = conn.prepare_cached(
        "SELECT record_id, quote_start, quote_end, object_type, object_id FROM note_statement_evidence \
          WHERE statement_id = ?1 ORDER BY ord",
    )?;
    let rows = st.query_map([statement_id], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        match row? {
            (Some(record_id), Some(start), Some(end), _, _) => out.push(Evidence::Quote {
                record_id,
                start: usize::try_from(start).unwrap_or(0),
                end: usize::try_from(end).unwrap_or(0),
            }),
            (_, _, _, Some(object_type), Some(object_id)) => out.push(Evidence::Object {
                object_type,
                object_id,
            }),
            _ => {}
        }
    }
    Ok(out)
}

/// The statements of a note that stand today, in the order of the note.
pub fn active(conn: &Connection, note_id: &str) -> Result<Vec<Stored>> {
    let found = {
        let mut st = conn.prepare_cached(
            "SELECT id, section, ord, text FROM note_statements \
              WHERE note_id = ?1 AND retired_at IS NULL ORDER BY ord, created_at, id",
        )?;
        let rows = st.query_map([note_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut out = Vec::with_capacity(found.len());
    for (id, section, ord, text) in found {
        let Some(section) = Section::parse(&section) else {
            continue;
        };
        let evidence = evidence_of(conn, &id)?;
        out.push(Stored {
            id,
            section,
            ord,
            text,
            evidence,
        });
    }
    out.sort_by_key(|s| (s.section, s.ord));
    Ok(out)
}

/// Statements the person removed from this note, as comparison keys.
pub fn rejected(conn: &Connection, note_id: &str) -> Result<BTreeSet<String>> {
    let mut st = conn.prepare_cached(
        "SELECT value FROM human_overrides \
          WHERE object_type = 'note' AND object_id = ?1 AND field = 'note_statement_rejected' AND value IS NOT NULL",
    )?;
    let rows = st.query_map([note_id], |r| r.get::<_, String>(0))?;
    let mut out = BTreeSet::new();
    for row in rows {
        out.insert(same_key(&row?));
    }
    Ok(out)
}

/// When a run last brought this note up to date — with a new version, with nothing to change, or
/// with a proposal for a note that belongs to a person (`notes.built_at`).
pub fn last_built(conn: &Connection, note: &NoteRow) -> Result<i64> {
    let at: Option<i64> = conn.query_row(
        "SELECT built_at FROM notes WHERE id = ?1",
        [&note.id],
        |r| r.get(0),
    )?;
    Ok(at.unwrap_or(note.created_at))
}

/// Note that a run looked at the note's material at `now`.
pub fn mark_built(conn: &Connection, note_id: &str, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE notes SET built_at = ?2, stale = 0 WHERE id = ?1",
        params![note_id, now],
    )?;
    Ok(())
}

/// Has the note fallen behind its material (05 §12.8)? Five or more new records of its target, a
/// new fact, decision, lesson, dead end or open direction, a fact under a statement that is no
/// longer active, or a quoted record that may no longer be read.
pub fn is_stale(conn: &Connection, note: &NoteRow, m: &Material, since: i64) -> Result<bool> {
    if super::material::new_mentions(conn, &m.target, since)? >= 5 {
        return Ok(true);
    }
    if m.objects().any(|o| o.created_at > since) {
        return Ok(true);
    }
    let gone: bool = conn.query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM note_statements s JOIN note_statement_evidence e ON e.statement_id = s.id \
               WHERE s.note_id = ?1 AND s.retired_at IS NULL AND ( \
                 (e.object_type = 'fact' AND NOT EXISTS (SELECT 1 FROM facts f WHERE f.id = e.object_id AND f.status = 'active')) \
                 OR (e.object_type = 'lesson' AND NOT EXISTS (SELECT 1 FROM lessons l WHERE l.id = e.object_id AND l.status = 'active')) \
                 OR (e.object_type = 'decision' AND NOT EXISTS (SELECT 1 FROM decisions d WHERE d.id = e.object_id AND d.status = 'active')) \
                 OR (e.record_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM records r WHERE r.id = e.record_id AND {READABLE_R}))))"
        ),
        [&note.id],
        |r| r.get(0),
    )?;
    Ok(gone)
}

/// One change of an update (05 §12.8), as stored in `note_versions.ops_json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Op {
    /// `keep`, `add`, `revise`, `retire`.
    pub op: &'static str,
    /// The statement: kept, new, or retired.
    pub id: String,
    /// The statement a revision replaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revises: Option<String>,
    /// Section.
    pub section: &'static str,
    /// Text of the statement.
    pub text: String,
    /// Why (a model's reason).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What [`apply`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Applied {
    /// The note.
    pub note_id: String,
    /// Its version afterwards.
    pub version: i64,
    /// The note is new.
    pub created: bool,
    /// A new version was written.
    pub changed: bool,
    /// The note belongs to a person: the changes went to the Inbox instead.
    pub suggested: bool,
    /// Statements added.
    pub added: u64,
    /// Statements revised.
    pub revised: u64,
    /// Statements retired.
    pub retired: u64,
    /// Statements kept as they are.
    pub kept: u64,
    /// The records the change came from.
    pub from_records: Vec<String>,
}

#[derive(Clone, Copy)]
enum Planned<'a> {
    Keep(&'a Stored),
    Add(&'a Statement),
    Revise(&'a Stored, &'a Statement),
}

/// The fact a statement rests on, if it rests on one.
fn fact_of(evidence: &[Evidence]) -> Option<&str> {
    evidence.iter().find_map(|e| match e {
        Evidence::Object {
            object_type,
            object_id,
        } if object_type == "fact" => Some(object_id.as_str()),
        _ => None,
    })
}

fn superseded_by(conn: &Connection, fact_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT superseded_by FROM facts WHERE id = ?1",
            [fact_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// The plan in the order of the draft, and the stored statements to retire with their reason.
type Plan<'a> = (Vec<Planned<'a>>, Vec<(&'a Stored, Option<String>)>);

/// Pair the statements of a draft with the stored ones: the same text stays (`keep`), a statement
/// that names a stored one with another text replaces it (`revise`), the rest is new (`add`).
fn plan<'a>(
    conn: &Connection,
    draft: &'a Draft,
    existing: &'a [Stored],
    rejected: &BTreeSet<String>,
) -> Result<Plan<'a>> {
    let by_id: BTreeMap<&str, &Stored> = existing.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    let mut planned = Vec::new();
    for s in &draft.statements {
        let key = same_key(&s.text);
        if s.evidence.is_empty() || key.is_empty() || rejected.contains(&key) {
            continue;
        }
        let named = s
            .existing
            .as_deref()
            .and_then(|id| by_id.get(id).copied())
            .filter(|old| !taken.contains(old.id.as_str()));
        if let Some(old) = named {
            taken.insert(old.id.as_str());
            if same_key(&old.text) == key {
                planned.push(Planned::Keep(old));
            } else {
                planned.push(Planned::Revise(old, s));
            }
            continue;
        }
        let same = existing.iter().find(|old| {
            old.section == s.section
                && !taken.contains(old.id.as_str())
                && same_key(&old.text) == key
        });
        if let Some(old) = same {
            taken.insert(old.id.as_str());
            planned.push(Planned::Keep(old));
        } else {
            planned.push(Planned::Add(s));
        }
    }
    let mut retire: Vec<(&Stored, Option<String>)> = Vec::new();
    if draft.whole {
        for old in existing.iter().filter(|o| !taken.contains(o.id.as_str())) {
            // a fact that was replaced by a newer one: the new statement revises the old one
            let successor = match fact_of(&old.evidence) {
                Some(f) => superseded_by(conn, f)?,
                None => None,
            };
            let heir = successor.as_deref().and_then(|new_fact| {
                planned.iter().position(|p| {
                    matches!(p, Planned::Add(s) if s.section == old.section && fact_of(&s.evidence) == Some(new_fact))
                })
            });
            match heir {
                Some(i) => {
                    if let Planned::Add(s) = planned[i] {
                        planned[i] = Planned::Revise(old, s);
                    }
                }
                None => retire.push((old, None)),
            }
        }
    } else {
        for (id, reason) in &draft.retire {
            let named = by_id.get(id.as_str()).copied();
            if let Some(old) = named.filter(|o| !taken.contains(o.id.as_str())) {
                taken.insert(old.id.as_str());
                retire.push((old, Some(reason.clone()).filter(|r| !r.is_empty())));
            }
        }
    }
    Ok((planned, retire))
}

#[allow(clippy::too_many_arguments, reason = "the columns of a statement row")]
fn insert_statement(
    conn: &Connection,
    note_id: &str,
    s: &Statement,
    ord: i64,
    revises: Option<&str>,
    version: i64,
    run_id: &str,
    now: i64,
) -> Result<String> {
    let id = new_id("st");
    conn.execute(
        "INSERT INTO note_statements(id, note_id, section, ord, text, revises, created_rev, run_id, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![id, note_id, s.section.name(), ord, s.text, revises, version, run_id, now],
    )?;
    for (i, e) in s
        .evidence
        .iter()
        .take(super::build::EVIDENCE_MAX)
        .enumerate()
    {
        let n = i64::try_from(i).unwrap_or(0);
        match e {
            Evidence::Quote {
                record_id,
                start,
                end,
            } => {
                conn.execute(
                    "INSERT INTO note_statement_evidence(statement_id, ord, record_id, speaker, quote_start, quote_end) \
                     SELECT ?1, ?2, r.id, r.speaker, ?4, ?5 FROM records r WHERE r.id = ?3",
                    params![
                        id,
                        n,
                        record_id,
                        i64::try_from(*start).unwrap_or(0),
                        i64::try_from(*end).unwrap_or(0)
                    ],
                )?;
            }
            Evidence::Object {
                object_type,
                object_id,
            } => {
                conn.execute(
                    "INSERT INTO note_statement_evidence(statement_id, ord, object_type, object_id) VALUES (?1, ?2, ?3, ?4)",
                    params![id, n, object_type, object_id],
                )?;
            }
        }
    }
    Ok(id)
}

fn free_slug(conn: &Connection, title: &str) -> Result<String> {
    let base = slug(title);
    let mut candidate = base.clone();
    let mut n = 1;
    loop {
        let taken: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM notes WHERE slug = ?1)",
            [&candidate],
            |r| r.get(0),
        )?;
        if !taken {
            return Ok(candidate);
        }
        n += 1;
        candidate = format!("{base}-{n}");
    }
}

/// Lines of `new` that `old` does not have, and the other way round.
fn line_diff(old: &str, new: &str) -> (i64, i64) {
    let a: BTreeSet<&str> = old.lines().collect();
    let b: BTreeSet<&str> = new.lines().collect();
    (
        i64::try_from(b.difference(&a).count()).unwrap_or(0),
        i64::try_from(a.difference(&b).count()).unwrap_or(0),
    )
}

/// The footnotes of a note: one provenance row per quoted place of a statement that stands.
fn refresh_provenance(conn: &Connection, note_id: &str, now: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM provenance WHERE object_type = 'note' AND object_id = ?1",
        [note_id],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, footnote, created_at) \
         SELECT 'note', s.note_id, e.record_id, e.quote_start, e.quote_end, e.record_id, ?2 \
           FROM note_statements s JOIN note_statement_evidence e ON e.statement_id = s.id \
          WHERE s.note_id = ?1 AND s.retired_at IS NULL AND e.record_id IS NOT NULL",
        params![note_id, now],
    )?;
    Ok(())
}

fn suggest(conn: &Connection, note: &NoteRow, ops: &[Op], run_id: &str, now: i64) -> Result<()> {
    let changes: Vec<&Op> = ops.iter().filter(|o| o.op != "keep").collect();
    let payload = json!({
        "title": note.title,
        "summary": format!("{} update{} suggested for *{}*", changes.len(),
                           if changes.len() == 1 { "" } else { "s" }, note.title),
        "ops": changes,
        "run_id": run_id,
    });
    let open: Option<String> = conn
        .query_row(
            "SELECT id FROM inbox_items WHERE kind = 'note_update' AND object_type = 'note' AND object_id = ?1 \
               AND status = 'open'",
            [&note.id],
            |r| r.get(0),
        )
        .optional()?;
    match open {
        Some(id) => conn.execute(
            "UPDATE inbox_items SET payload_json = ?2, created_at = ?3 WHERE id = ?1",
            params![id, payload.to_string(), now],
        )?,
        None => conn.execute(
            "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
             VALUES (?1, 'note_update', 'note', ?2, ?3, ?4)",
            params![new_id("inb"), note.id, payload.to_string(), now],
        )?,
    };
    Ok(())
}

/// Write a draft: a new note, or the next version of the one that exists — only statements that
/// changed are rewritten (`keep` rows stay untouched, a revision retires its predecessor and points
/// at it, a retired statement stays in the history). A note a person edited is not touched; its
/// changes become one Inbox card. Must run inside `BEGIN IMMEDIATE`.
///
/// `created_by`: `ai` when a model wrote the draft, `rules` otherwise (first version only).
#[allow(
    clippy::too_many_lines,
    clippy::single_match_else,
    reason = "one version of a note, start to end"
)]
pub fn apply(
    conn: &Connection,
    m: &Material,
    draft: &Draft,
    run_id: &str,
    created_by: &str,
    now: i64,
) -> Result<Applied> {
    let found = find(conn, &m.target)?;
    let existing = match &found {
        Some(n) => active(conn, &n.id)?,
        None => Vec::new(),
    };
    let gone = match &found {
        Some(n) => rejected(conn, &n.id)?,
        None => BTreeSet::new(),
    };
    let (planned, retire) = plan(conn, draft, &existing, &gone)?;
    let head = m.target.kind.head();
    let stands = |section: Section| {
        planned.iter().any(|p| match p {
            Planned::Keep(o) => o.section == section,
            Planned::Add(s) | Planned::Revise(_, s) => s.section == section,
        })
    };
    if found.is_none() && !(stands(head) && stands(Section::WhereItStands)) {
        return Err(Error::Invalid(
            "a note needs its two required sections".into(),
        ));
    }
    let version = found.as_ref().map_or(1, |n| n.version + 1);
    let mut out = Applied {
        version: found.as_ref().map_or(1, |n| n.version),
        created: found.is_none(),
        ..Applied::default()
    };

    // a person's note: propose, do not write
    if let Some(note) = found.as_ref().filter(|n| n.human) {
        out.note_id.clone_from(&note.id);
        let mut ops = Vec::new();
        for p in &planned {
            match p {
                Planned::Keep(_) => out.kept += 1,
                Planned::Add(s) => {
                    out.added += 1;
                    ops.push(Op {
                        op: "add",
                        id: String::new(),
                        revises: None,
                        section: s.section.name(),
                        text: s.text.clone(),
                        reason: None,
                    });
                }
                Planned::Revise(old, s) => {
                    out.revised += 1;
                    ops.push(Op {
                        op: "revise",
                        id: String::new(),
                        revises: Some(old.id.clone()),
                        section: s.section.name(),
                        text: s.text.clone(),
                        reason: None,
                    });
                }
            }
        }
        // a rebuild cannot tell what the person's own text still covers: it proposes no removals
        if !draft.whole {
            for (old, reason) in &retire {
                out.retired += 1;
                ops.push(Op {
                    op: "retire",
                    id: old.id.clone(),
                    revises: None,
                    section: old.section.name(),
                    text: old.text.clone(),
                    reason: reason.clone(),
                });
            }
        }
        if !ops.is_empty() {
            suggest(conn, note, &ops, run_id, now)?;
            out.suggested = true;
        }
        mark_built(conn, &note.id, now)?;
        return Ok(out);
    }

    let note_id = match &found {
        Some(n) => n.id.clone(),
        None => {
            let id = new_id("note");
            conn.execute(
                "INSERT INTO notes(id, title, slug, body_md, space_id, project_id, entity_id, origin, created_at, \
                   updated_at, current_version, created_by, run_id, note_kind, target_type, target_id) \
                 VALUES (?1, ?2, ?3, '', ?4, ?5, ?6, 'generated', ?7, ?7, 1, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id,
                    draft.title,
                    free_slug(conn, &draft.title)?,
                    m.space_id,
                    m.project_id,
                    (m.target.kind == Kind::Entity).then_some(&m.target.id),
                    now,
                    created_by,
                    run_id,
                    m.target.kind.as_str(),
                    m.target.target_type(),
                    m.target.id
                ],
            )?;
            id
        }
    };
    out.note_id.clone_from(&note_id);

    let mut ops: Vec<Op> = Vec::new();
    let mut from: BTreeSet<String> = BTreeSet::new();
    let mut cite = |s: &Statement| {
        for e in &s.evidence {
            if let Evidence::Quote { record_id, .. } = e {
                from.insert(record_id.clone());
            }
        }
    };
    for (old, reason) in &retire {
        conn.execute(
            "UPDATE note_statements SET retired_at = ?2 WHERE id = ?1",
            params![old.id, now],
        )?;
        out.retired += 1;
        ops.push(Op {
            op: "retire",
            id: old.id.clone(),
            revises: None,
            section: old.section.name(),
            text: old.text.clone(),
            reason: reason.clone(),
        });
    }
    // positions: a rebuild orders every section as the draft has it; an update appends
    let mut next: BTreeMap<Section, i64> = BTreeMap::new();
    if !draft.whole {
        for old in &existing {
            let n = next.entry(old.section).or_insert(0);
            *n = (*n).max(old.ord + 1);
        }
    }
    for p in &planned {
        match p {
            Planned::Keep(old) => {
                out.kept += 1;
                if draft.whole {
                    let n = next.entry(old.section).or_insert(0);
                    if old.ord != *n {
                        conn.execute(
                            "UPDATE note_statements SET ord = ?2 WHERE id = ?1",
                            params![old.id, *n],
                        )?;
                    }
                    *n += 1;
                }
                ops.push(Op {
                    op: "keep",
                    id: old.id.clone(),
                    revises: None,
                    section: old.section.name(),
                    text: old.text.clone(),
                    reason: None,
                });
            }
            Planned::Add(s) => {
                let n = next.entry(s.section).or_insert(0);
                let id = insert_statement(conn, &note_id, s, *n, None, version, run_id, now)?;
                *n += 1;
                out.added += 1;
                cite(s);
                ops.push(Op {
                    op: "add",
                    id,
                    revises: None,
                    section: s.section.name(),
                    text: s.text.clone(),
                    reason: None,
                });
            }
            Planned::Revise(old, s) => {
                conn.execute(
                    "UPDATE note_statements SET retired_at = ?2 WHERE id = ?1",
                    params![old.id, now],
                )?;
                let ord = if draft.whole || s.section != old.section {
                    let n = next.entry(s.section).or_insert(0);
                    *n += 1;
                    *n - 1
                } else {
                    old.ord
                };
                let id =
                    insert_statement(conn, &note_id, s, ord, Some(&old.id), version, run_id, now)?;
                out.revised += 1;
                cite(s);
                ops.push(Op {
                    op: "revise",
                    id,
                    revises: Some(old.id.clone()),
                    section: s.section.name(),
                    text: s.text.clone(),
                    reason: None,
                });
            }
        }
    }

    let status_line = m.status_line(&draft.status_word);
    conn.execute(
        "UPDATE notes SET title = ?2, status_word = ?3, status_line = ?4 WHERE id = ?1",
        params![note_id, draft.title, draft.status_word, status_line],
    )?;
    let view = read(conn, &note_id)?.ok_or_else(|| Error::NotFound(note_id.clone()))?;
    let body = render::body(&view);
    let old_body = found.as_ref().map_or("", |n| n.body_md.as_str());
    mark_built(conn, &note_id, now)?;
    if found.is_some() && body == old_body {
        return Ok(out);
    }
    let summary = view
        .sections
        .first()
        .and_then(|s| s.statements.first())
        .map(|s| s.text.clone());
    let (added, removed) = line_diff(old_body, &body);
    out.from_records = from.into_iter().collect();
    conn.execute(
        "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, run_id, via, \
           diff_added, diff_removed, created_at, ops_json, from_records_json) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'machine', ?6, ?7, 'pipeline', ?8, ?9, ?10, ?11, ?12)",
        params![
            note_id,
            version,
            draft.title,
            body,
            body_hash(&body).as_slice(),
            AGENT,
            run_id,
            added,
            removed,
            now,
            serde_json::to_string(&ops)?,
            serde_json::to_string(&out.from_records)?
        ],
    )?;
    conn.execute(
        "UPDATE notes SET body_md = ?2, summary = ?3, updated_at = ?4, current_version = ?5, run_id = ?6, stale = 0 \
          WHERE id = ?1",
        params![note_id, body, summary, now, version, run_id],
    )?;
    refresh_provenance(conn, &note_id, now)?;
    out.version = version;
    out.changed = true;
    Ok(out)
}

/// Take back the run that wrote `version` of a note (the Undo of "Bring my notes up to date", 08
/// §5.17 step 6): what it added or revised is retired, what it retired or replaced stands again, and
/// the body of the version before comes back as a new version (nothing is deleted; the history keeps
/// both). The note is behind its material again (`stale`, `built_at` of the version before).
/// `actor` is who asked (`agent:app`). Returns the new version. Must run inside `BEGIN IMMEDIATE`.
///
/// # Errors
/// `Invalid` when the note has moved on since `version` (a later run or a person's edit), or the
/// version was not written by a run.
#[allow(
    clippy::too_many_lines,
    reason = "one version taken back, start to end"
)]
pub fn revert(
    conn: &Connection,
    note_id: &str,
    version: i64,
    actor: &str,
    now: i64,
) -> Result<i64> {
    let note = get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    if note.version != version || note.human {
        return Err(Error::Invalid(format!(
            "the note {} was changed since (version {} now)",
            note.title, note.version
        )));
    }
    let (ops, prev_at): (Option<String>, Option<i64>) = conn
        .query_row(
            "SELECT v.ops_json, (SELECT p.created_at FROM note_versions p WHERE p.note_id = v.note_id AND p.version = v.version - 1) \
               FROM note_versions v WHERE v.note_id = ?1 AND v.version = ?2 AND v.via = 'pipeline'",
            params![note_id, version],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::Invalid(format!("version {version} was not written by a run")))?;
    let ops: Vec<serde_json::Value> = ops
        .as_deref()
        .and_then(|o| serde_json::from_str(o).ok())
        .unwrap_or_default();
    let retire = |id: &str| -> Result<()> {
        conn.execute(
            "UPDATE note_statements SET retired_at = ?2 WHERE id = ?1 AND note_id = ?3 AND retired_at IS NULL",
            params![id, now, note_id],
        )?;
        Ok(())
    };
    let stand = |id: &str| -> Result<()> {
        conn.execute(
            "UPDATE note_statements SET retired_at = NULL WHERE id = ?1 AND note_id = ?2",
            params![id, note_id],
        )?;
        Ok(())
    };
    let mut back: Vec<Op> = Vec::new();
    for op in &ops {
        let id = op
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let section = op
            .get("section")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let text = op
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let section = Section::parse(section).map_or("", Section::name);
        match op.get("op").and_then(serde_json::Value::as_str) {
            Some("add") => {
                retire(id)?;
                back.push(Op {
                    op: "retire",
                    id: id.into(),
                    revises: None,
                    section,
                    text: text.into(),
                    reason: Some("undone".into()),
                });
            }
            Some("revise") => {
                retire(id)?;
                if let Some(old) = op.get("revises").and_then(serde_json::Value::as_str) {
                    stand(old)?;
                    back.push(Op {
                        op: "revise",
                        id: old.into(),
                        revises: Some(id.into()),
                        section,
                        text: String::new(),
                        reason: Some("undone".into()),
                    });
                }
            }
            Some("retire") => {
                stand(id)?;
                back.push(Op {
                    op: "add",
                    id: id.into(),
                    revises: None,
                    section,
                    text: text.into(),
                    reason: Some("undone".into()),
                });
            }
            _ => {}
        }
    }
    let view = read(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    let body = render::body(&view);
    let (added, removed) = line_diff(&note.body_md, &body);
    let summary = view
        .sections
        .first()
        .and_then(|s| s.statements.first())
        .map(|s| s.text.clone());
    let next = version + 1;
    conn.execute(
        "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, run_id, via, \
           diff_added, diff_removed, created_at, ops_json, from_records_json) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'machine', ?6, NULL, 'mcp', ?7, ?8, ?9, ?10, '[]')",
        params![
            note_id,
            next,
            note.title,
            body,
            body_hash(&body).as_slice(),
            actor,
            added,
            removed,
            now,
            serde_json::to_string(&back)?
        ],
    )?;
    conn.execute(
        "UPDATE notes SET body_md = ?2, summary = ?3, updated_at = ?4, current_version = ?5, stale = 1, built_at = ?6 \
          WHERE id = ?1",
        params![note_id, body, summary, now, next, prev_at.unwrap_or(note.created_at)],
    )?;
    refresh_provenance(conn, note_id, now)?;
    Ok(next)
}

/// What [`human_edit`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HumanEdit {
    /// The new version.
    pub version: i64,
    /// Ledger seq of its `amend` entry.
    pub ledger_seq: u64,
    /// Ledger seq of the version it amends.
    pub refers_to_seq: u64,
    /// Statements the person removed or reworded (retired and remembered).
    pub rejected: u64,
}

#[allow(clippy::too_many_arguments, reason = "the fields of a ledger entry")]
fn seal_version(
    conn: &Connection,
    ledger: &Ledger<'_>,
    note_id: &str,
    title: &str,
    body: &str,
    author: &str,
    actor: Option<&str>,
    refers: Option<u64>,
) -> Result<u64> {
    let mut env = Envelope {
        payload_type: "note_version".into(),
        text: cortex_verify::hash::normalize(body),
        title: Some(cortex_verify::hash::normalize(title)).filter(|t| !t.is_empty()),
        ..Envelope::default()
    };
    if env.title.is_none() {
        env.title = Some("Untitled".into());
    }
    if author == "machine" {
        env.client = actor.map(str::to_string);
    }
    if let Some(seq) = refers {
        let target: String = conn.query_row(
            "SELECT entry_id FROM ledger_entries WHERE seq = ?1",
            [i64::try_from(seq).unwrap_or(0)],
            |r| r.get(0),
        )?;
        env.target_entry_id = Some(target);
    }
    let a = ledger.append(
        conn,
        &AppendRequest {
            envelope: env,
            op: if refers.is_some() { "amend" } else { "add" }.into(),
            author: author.into(),
            actor: (author == "machine").then(|| actor.unwrap_or(AGENT).to_string()),
            record_id: None,
            object_id: Some(note_id.to_string()),
            refers_to_seq: refers,
            reaction: None,
            claimed_at_ms: None,
            payload_json: None,
        },
    )?;
    Ok(a.seq)
}

/// A person changed a note (in Obsidian: `actor = "obsidian"`, `via = "vault_file"`; in the editor:
/// `via = "editor"`). The new text becomes a version with `author = 'human'`, sealed as an `amend`
/// of the version it replaces (03 §11.7). System versions are not sealed when they are written (03
/// §7.2); the one a person changes is sealed first, in the same transaction, so the entry says what
/// was amended. The note is the person's from now on; statements that no longer stand in their text
/// are retired and never written again. `None`: the body is the one already stored.
///
/// Must run inside `BEGIN IMMEDIATE`.
#[allow(
    clippy::too_many_lines,
    clippy::single_match_else,
    reason = "one human version: seal, store, mark"
)]
pub fn human_edit(
    conn: &Connection,
    ledger: &Ledger<'_>,
    note_id: &str,
    body: &str,
    actor: &str,
    via: &str,
    now: i64,
) -> Result<Option<HumanEdit>> {
    let note = get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    let body = norm_body(body);
    if body == norm_body(&note.body_md) {
        return Ok(None);
    }
    let title = body
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("# "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map_or_else(|| note.title.clone(), str::to_string);
    let sealed: Option<i64> = conn
        .query_row(
            "SELECT ledger_seq FROM note_versions WHERE note_id = ?1 AND ledger_seq IS NOT NULL \
              ORDER BY version DESC LIMIT 1",
            [note_id],
            |r| r.get(0),
        )
        .optional()?;
    let base = match sealed {
        Some(seq) => u64::try_from(seq).unwrap_or(0),
        None => {
            let current: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT author, actor FROM note_versions WHERE note_id = ?1 AND version = ?2",
                    params![note_id, note.version],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (author, was) = current.unwrap_or_else(|| ("machine".into(), Some(AGENT.into())));
            let seq = seal_version(
                conn,
                ledger,
                note_id,
                &note.title,
                &norm_body(&note.body_md),
                &author,
                was.as_deref(),
                None,
            )?;
            conn.execute(
                "UPDATE note_versions SET ledger_seq = ?3 WHERE note_id = ?1 AND version = ?2",
                params![note_id, note.version, i64::try_from(seq).unwrap_or(0)],
            )?;
            seq
        }
    };
    let seq = seal_version(
        conn,
        ledger,
        note_id,
        &title,
        &body,
        "human",
        None,
        Some(base),
    )?;
    let version = note.version + 1;
    let (added, removed) = line_diff(&note.body_md, &body);
    conn.execute(
        "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, via, diff_added, \
           diff_removed, ledger_seq, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'human', ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            note_id,
            version,
            title,
            body,
            body_hash(&body).as_slice(),
            actor,
            via,
            added,
            removed,
            i64::try_from(seq).unwrap_or(0),
            now
        ],
    )?;
    // what the person took out or reworded
    let text_key = same_key(&body);
    let mut gone = 0;
    for s in active(conn, note_id)? {
        if text_key.contains(&same_key(&s.text)) {
            continue;
        }
        conn.execute(
            "UPDATE note_statements SET retired_at = ?2 WHERE id = ?1",
            params![s.id, now],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) \
             VALUES ('note', ?1, 'note_statement_rejected', ?2, ?3)",
            params![note_id, s.text, now],
        )?;
        gone += 1;
    }
    conn.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) \
         VALUES ('note', ?1, 'owner', 'human', ?2)",
        params![note_id, now],
    )?;
    conn.execute(
        "UPDATE notes SET title = ?2, body_md = ?3, updated_at = ?4, current_version = ?5, created_by = 'user' \
          WHERE id = ?1",
        params![note_id, title, body, now, version],
    )?;
    refresh_provenance(conn, note_id, now)?;
    Ok(Some(HumanEdit {
        version,
        ledger_seq: seq,
        refers_to_seq: base,
        rejected: gone,
    }))
}

/// One piece of evidence as a view shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EvidenceView {
    /// The quoted record (a quote).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    /// `user`, `assistant`, `machine`, `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    /// `You`, `Assistant`, `Tool`, a name, or `Quoted`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_label: Option<String>,
    /// First character of the quote in `records.text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_start: Option<usize>,
    /// One past its last character.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_end: Option<usize>,
    /// The quoted words, read from the record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// Day of the record, `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// The same day as a note shows it: "14 October 2026".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_long: Option<String>,
    /// Captured while it happened (full seal); `false`: imported (hollow seal).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
    /// Type of the object (an object reference): `fact`, `decision`, `lesson`, `dead_end`, `direction`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_type: Option<String>,
    /// Its id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    /// Its title, where it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_title: Option<String>,
    /// Severity of a lesson.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
}

/// A statement with its evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatementView {
    /// `st_…`
    pub id: String,
    /// The statement.
    pub text: String,
    /// The statement it replaced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revises: Option<String>,
    /// Version of the note it first stood in.
    pub since_version: i64,
    /// The run that wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// One to three pieces of evidence.
    pub evidence: Vec<EvidenceView>,
}

/// A section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SectionView {
    /// `WHAT IT IS`, `SUMMARY`, …
    pub name: &'static str,
    /// Its statements.
    pub statements: Vec<StatementView>,
}

/// A note in the stored form of 05 §12.5.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteView {
    /// `note_…`
    pub id: String,
    /// `area_hub`, `project`, `entity`, `topic`.
    pub kind: String,
    /// Title.
    pub title: String,
    /// `Project · active · 2 December 2025 to 30 November 2026`.
    pub status_line: String,
    /// `active`, `quiet`, `dormant`, `done`, `abandoned`.
    pub status_word: String,
    /// `machine`, or `human` once a person edited it (then `body_md` is their text and the sections
    /// are what still stands of the system's statements).
    pub owner: &'static str,
    /// Current version.
    pub version: i64,
    /// Last change, ms.
    pub updated_at: i64,
    /// The sections with content, in their order.
    pub sections: Vec<SectionView>,
    /// The current Markdown body.
    pub body_md: String,
}

fn object_view(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
) -> Result<Option<EvidenceView>> {
    let sql = match object_type {
        "lesson" => "SELECT title, severity FROM lessons WHERE id = ?1",
        "decision" => "SELECT title, '' FROM decisions WHERE id = ?1",
        "dead_end" => "SELECT statement, '' FROM dead_ends WHERE id = ?1",
        "direction" => "SELECT '', '' FROM directions WHERE id = ?1",
        "fact" => "SELECT '', '' FROM facts WHERE id = ?1",
        _ => return Ok(None),
    };
    let found: Option<(String, String)> = conn
        .query_row(sql, [object_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(found.map(|(title, severity)| EvidenceView {
        object_type: Some(object_type.to_string()),
        object_id: Some(object_id.to_string()),
        object_title: Some(title).filter(|t| !t.is_empty()),
        severity: Some(severity).filter(|s| !s.is_empty()),
        ..EvidenceView::default()
    }))
}

fn quote_view(
    conn: &Connection,
    record_id: &str,
    start: usize,
    end: usize,
) -> Result<Option<EvidenceView>> {
    // only the quoted words leave the database, not the record
    let found: Option<(String, Option<String>, String, i64, i64, bool)> = conn
        .query_row(
            &format!(
                "SELECT r.speaker, r.speaker_name, substr(r.text, ?2 + 1, ?3 - ?2), r.created_at, r.created_tz_min, \
                        r.verified FROM records r WHERE r.id = ?1 AND {READABLE_R}"
            ),
            params![
                record_id,
                i64::try_from(start).unwrap_or(0),
                i64::try_from(end).unwrap_or(0)
            ],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((speaker, name, quote, at, tz, verified)) = found else {
        return Ok(None);
    };
    if quote.chars().count() != end.saturating_sub(start) || quote.trim().is_empty() {
        return Ok(None);
    }
    let label = match speaker.as_str() {
        "user" => "You".to_string(),
        "assistant" => "Assistant".to_string(),
        "machine" => "Tool".to_string(),
        _ => name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Quoted".into()),
    };
    Ok(Some(EvidenceView {
        record_id: Some(record_id.to_string()),
        speaker: Some(speaker),
        speaker_label: Some(label),
        quote_start: Some(start),
        quote_end: Some(end),
        quote: Some(quote),
        date: Some(iso_day(at, tz)),
        date_long: Some(long_date(at, tz)),
        verified: Some(verified),
        ..EvidenceView::default()
    }))
}

/// Read a note with every statement and its evidence. A quote whose record may no longer be read
/// (hidden, excluded, replaced, forgotten) is not shown; a statement left without evidence is not
/// shown either.
pub fn read(conn: &Connection, note_id: &str) -> Result<Option<NoteView>> {
    let Some(note) = get(conn, note_id)? else {
        return Ok(None);
    };
    let (status_word, status_line): (Option<String>, Option<String>) = conn.query_row(
        "SELECT status_word, status_line FROM notes WHERE id = ?1",
        [note_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut meta = conn
        .prepare_cached("SELECT revises, created_rev, run_id FROM note_statements WHERE id = ?1")?;
    let mut sections: Vec<SectionView> = Vec::new();
    for s in active(conn, note_id)? {
        let mut evidence = Vec::new();
        for e in &s.evidence {
            let view = match e {
                Evidence::Quote {
                    record_id,
                    start,
                    end,
                } => quote_view(conn, record_id, *start, *end)?,
                Evidence::Object {
                    object_type,
                    object_id,
                } => object_view(conn, object_type, object_id)?,
            };
            evidence.extend(view);
        }
        let has_quote = evidence.iter().any(|e| e.record_id.is_some());
        if evidence.is_empty() || (s.section.needs_quote() && !has_quote) {
            continue;
        }
        let (revises, since_version, run_id): (Option<String>, i64, Option<String>) =
            meta.query_row([&s.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let statement = StatementView {
            id: s.id,
            text: s.text,
            revises,
            since_version,
            run_id,
            evidence,
        };
        match sections.last_mut().filter(|v| v.name == s.section.name()) {
            Some(v) => v.statements.push(statement),
            None => sections.push(SectionView {
                name: s.section.name(),
                statements: vec![statement],
            }),
        }
    }
    Ok(Some(NoteView {
        id: note.id,
        kind: note.kind.unwrap_or_default(),
        title: note.title,
        status_line: status_line.unwrap_or_default(),
        status_word: status_word.unwrap_or_default(),
        owner: if note.human { "human" } else { "machine" },
        version: note.version,
        updated_at: note.updated_at,
        sections,
        body_md: note.body_md,
    }))
}

/// The quoted words of one piece of evidence, read from its record (for tests and exports).
pub fn quoted(
    conn: &Connection,
    record_id: &str,
    start: usize,
    end: usize,
) -> Result<Option<String>> {
    let text: Option<String> = conn
        .query_row("SELECT text FROM records WHERE id = ?1", [record_id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(text.map(|t| slice_chars(&t, start, end)))
}
