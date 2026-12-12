//! Notebooks (spec 15 Part B): a curated set of sources from the record, each switchable on and
//! off, with a chat that answers only from the activated sources (every statement with a footnote)
//! and the studio outputs of `NotebookLM` — source guide, study guide, FAQ, timeline, briefing,
//! comparison, "What is missing?", mind map, slide outline, audio overview script and quiz — plus
//! card *suggestions* for Learn and an export folder for sharing.
//!
//! A notebook is a view on the record: `notebook_sources` holds pointers (`rec_`, `conv_`, `note_`,
//! `les_`, `att_`, `fld_`), never text (02 §0.2 rule 1). What a source means is resolved at request
//! time into [`Passage`]s through the recall engine's visibility mask
//! ([`crate::recall::mask::Mask`]): a hidden, "Not mine", forgotten or superseded entry never
//! appears, and for a model only what may go to that model does.
//!
//! Everything works without a language model (extractive: the sources' own sentences, quoted
//! verbatim, each with its footnote). The chat also has a model path through `llm::call`
//! ([`chat::chat`] with an [`crate::recall::ask::AskModel`]); the studio outputs are extractive only
//! in this build. Nothing here touches the network.
//!
//! Modules: [`text`] (sentences, words, terms), [`chat`] (retrieval and answers), [`studio`] (the
//! outputs, cards and quiz), [`export`] (the sharing folder).
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "scores, counts and offsets are small"
)]
#![allow(
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::format_push_string,
    clippy::format_collect,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "SQL rows read into tuples, text built from parts, and outputs assembled in one place, as in recall"
)]

pub mod chat;
pub mod export;
pub mod model;
pub mod studio;
pub mod text;

pub use studio::{card_suggestions, CardSuggestion};

use crate::error::{Error, Result};
use crate::recall::mask::Mask;
use crate::recall::{Destination, RecallRequest};
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Longest notebook title.
pub const MAX_TITLE: usize = 120;
/// Longest description.
pub const MAX_DESCRIPTION: usize = 2_000;
/// Most sources in one notebook (`NotebookLM` caps at 50; CORTEX has no cap of the spec, this one only
/// bounds memory: spec 20).
pub const MAX_SOURCES: usize = 500;
/// Most passages (entries, notes, lessons) a notebook resolves to at once.
pub const MAX_PASSAGES: usize = 5_000;
/// Longest text of one passage that is read (characters).
pub const MAX_PASSAGE_CHARS: usize = 20_000;
/// All passages together (characters): a notebook is a curated set, not the whole record.
pub const MAX_TOTAL_CHARS: usize = 4_000_000;

/// Kinds of source (`notebook_sources.source_type`).
pub const SOURCE_TYPES: [&str; 7] = [
    "record",
    "conversation",
    "note",
    "lesson",
    "file",
    "audio",
    "folder",
];

/// A notebook with its sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notebook {
    /// `nbk_…`
    pub id: String,
    /// Title.
    pub title: String,
    /// Description.
    pub description: Option<String>,
    /// UTC ms.
    pub created_at: i64,
    /// UTC ms.
    pub updated_at: i64,
    /// The sources, in the order they were added.
    pub sources: Vec<Source>,
    /// Saved studio outputs (newest first), without their bodies.
    pub outputs: Vec<OutputInfo>,
}

/// A notebook in the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// `nbk_…`
    pub id: String,
    /// Title.
    pub title: String,
    /// Description.
    pub description: Option<String>,
    /// Sources in all.
    pub sources: u32,
    /// Switched on.
    pub enabled: u32,
    /// Saved outputs.
    pub outputs: u32,
    /// UTC ms.
    pub updated_at: i64,
}

/// One source of a notebook.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// `record`, `conversation`, `note`, `lesson`, `file`, `audio`, `folder`.
    #[serde(rename = "type")]
    pub source_type: String,
    /// The pointer.
    pub id: String,
    /// Switched on: only activated sources answer.
    pub enabled: bool,
    /// UTC ms.
    pub added_at: i64,
    /// What the list shows (a title, the first words of an entry, a file name).
    pub label: String,
    /// Entries, notes or lessons it stands for (visible to the person).
    pub units: u32,
    /// The pointer no longer leads anywhere visible (forgotten, hidden, "Not mine").
    pub missing: bool,
    /// The day of a conversation's last entry (`2026-05-03`), so two conversations with the same
    /// title can be told apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

/// A saved studio output in a list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    /// `nbo_…`
    pub id: String,
    /// `guide`, `faq`, `timeline`, `briefing`, `compare`, `gaps`, `mindmap`, `slides`, `audio`, `quiz`.
    pub kind: String,
    /// Title.
    pub title: Option<String>,
    /// UTC ms.
    pub created_at: i64,
}

/// A text unit of a source: an entry, a note or a lesson, with where it sits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passage {
    /// The notebook source it came through.
    pub source_type: String,
    /// The notebook source it came through.
    pub source_id: String,
    /// `record`, `note`, `lesson`.
    pub unit_type: String,
    /// `rec_…`, `note_…`, `les_…`.
    pub unit_id: String,
    /// The source's label.
    pub label: String,
    /// The text (at most [`MAX_PASSAGE_CHARS`] characters).
    pub text: String,
    /// When it was written (records: `created_at`; notes, lessons: `updated_at`), UTC ms.
    pub at: i64,
    /// The record's date is claimed by an import.
    pub claimed: bool,
    /// `user`, `assistant`, … for entries.
    pub speaker: Option<String>,
    /// PDF page of a file entry.
    pub page: Option<i64>,
    /// Start in the audio of a transcript entry, ms.
    pub time_ms: Option<i64>,
}

fn clean_title(title: &str) -> Result<String> {
    let t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err(Error::Invalid("a notebook needs a title".into()));
    }
    if t.chars().count() > MAX_TITLE {
        return Err(Error::Invalid(format!(
            "a title has at most {MAX_TITLE} characters"
        )));
    }
    Ok(t)
}

fn clean_description(d: Option<&str>) -> Result<Option<String>> {
    let Some(d) = d.map(str::trim).filter(|d| !d.is_empty()) else {
        return Ok(None);
    };
    if d.chars().count() > MAX_DESCRIPTION {
        return Err(Error::Invalid(format!(
            "a description has at most {MAX_DESCRIPTION} characters"
        )));
    }
    Ok(Some(d.to_string()))
}

/// Make a notebook.
pub fn create(
    conn: &Connection,
    title: &str,
    description: Option<&str>,
    now: i64,
) -> Result<Notebook> {
    let title = clean_title(title)?;
    let description = clean_description(description)?;
    let id = crate::ids::new_id("nbk");
    conn.execute(
        "INSERT INTO notebooks(id, title, description, temporary, created_at, updated_at) \
         VALUES (?1, ?2, ?3, 0, ?4, ?4)",
        params![id, title, description, now],
    )?;
    get(conn, &id)
}

/// The notebooks, most recently changed first (temporary selections left out).
pub fn list(conn: &Connection) -> Result<Vec<Summary>> {
    let mut st = conn.prepare(
        "SELECT n.id, n.title, n.description, n.updated_at, \
                (SELECT count(*) FROM notebook_sources s WHERE s.notebook_id = n.id), \
                (SELECT count(*) FROM notebook_sources s WHERE s.notebook_id = n.id AND s.enabled = 1), \
                (SELECT count(*) FROM notebook_outputs o WHERE o.notebook_id = n.id) \
           FROM notebooks n WHERE n.temporary = 0 ORDER BY n.updated_at DESC, n.id DESC",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Summary {
            id: r.get(0)?,
            title: r.get(1)?,
            description: r.get(2)?,
            updated_at: r.get(3)?,
            sources: r.get(4)?,
            enabled: r.get(5)?,
            outputs: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn exists(conn: &Connection, id: &str) -> Result<()> {
    let n: i64 = conn.query_row("SELECT count(*) FROM notebooks WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    if n == 0 {
        return Err(Error::NotFound(format!("notebook {id}")));
    }
    Ok(())
}

/// One notebook with its sources (labels and counts as the person sees them) and saved outputs.
pub fn get(conn: &Connection, id: &str) -> Result<Notebook> {
    let row: Option<(String, Option<String>, i64, i64)> = conn
        .query_row(
            "SELECT title, description, created_at, updated_at FROM notebooks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((title, description, created_at, updated_at)) = row else {
        return Err(Error::NotFound(format!("notebook {id}")));
    };
    let mask = mask(conn, Destination::Ui)?;
    let tz = crate::recall::owner_tz(conn);
    let mut sources = Vec::new();
    for (source_type, sid, enabled, added_at) in source_rows(conn, id)? {
        let (label, units) = describe(conn, &mask, &source_type, &sid)?;
        let date = if source_type == "conversation" {
            conn.query_row(
                "SELECT coalesce(ended_at, started_at) FROM conversations WHERE id = ?1",
                [&sid],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten()
            .map(|at| crate::recall::pack::day(at, &tz))
        } else {
            None
        };
        sources.push(Source {
            date,
            missing: units == 0,
            source_type,
            id: sid,
            enabled,
            added_at,
            label,
            units,
        });
    }
    let mut st = conn.prepare(
        "SELECT id, kind, title, created_at FROM notebook_outputs WHERE notebook_id = ?1 \
         ORDER BY created_at DESC, id DESC",
    )?;
    let outputs = st
        .query_map([id], |r| {
            Ok(OutputInfo {
                id: r.get(0)?,
                kind: r.get(1)?,
                title: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(Notebook {
        id: id.to_string(),
        title,
        description,
        created_at,
        updated_at,
        sources,
        outputs,
    })
}

/// Rename or describe a notebook.
pub fn update(
    conn: &Connection,
    id: &str,
    title: Option<&str>,
    description: Option<Option<&str>>,
    now: i64,
) -> Result<Notebook> {
    exists(conn, id)?;
    if let Some(t) = title {
        let t = clean_title(t)?;
        conn.execute(
            "UPDATE notebooks SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, t, now],
        )?;
    }
    if let Some(d) = description {
        let d = clean_description(d)?;
        conn.execute(
            "UPDATE notebooks SET description = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, d, now],
        )?;
    }
    get(conn, id)
}

/// Delete a notebook with its source pointers and outputs. The sources themselves stay in the record.
pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    let n = conn.execute("DELETE FROM notebooks WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(Error::NotFound(format!("notebook {id}")));
    }
    Ok(())
}

fn touch(conn: &Connection, id: &str, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE notebooks SET updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    Ok(())
}

/// The source type a pointer stands for, from its prefix (`att_` is a file unless `audio` is asked).
#[must_use]
pub fn type_of(id: &str) -> Option<&'static str> {
    let (prefix, _) = id.split_once('_')?;
    Some(match prefix {
        "rec" => "record",
        "conv" => "conversation",
        "note" => "note",
        "les" => "lesson",
        "att" => "file",
        "fld" => "folder",
        _ => return None,
    })
}

/// Add a source (switched on). `source_type` may be left out: it follows from the id's prefix.
/// Adding a source twice keeps the first one.
pub fn add_source(
    conn: &Connection,
    notebook: &str,
    source_type: Option<&str>,
    source_id: &str,
    now: i64,
) -> Result<Notebook> {
    exists(conn, notebook)?;
    let source_id = source_id.trim();
    let ty = match source_type {
        Some("web") => {
            return Err(Error::Invalid(
                "web pages come into a notebook through the Reader, which is not built yet".into(),
            ))
        }
        Some(t) if SOURCE_TYPES.contains(&t) => t,
        Some(t) => return Err(Error::Invalid(format!("unknown source type `{t}`"))),
        None => type_of(source_id)
            .ok_or_else(|| Error::Invalid(format!("`{source_id}` is not a source id")))?,
    };
    if type_of(source_id) != Some(if ty == "audio" { "file" } else { ty }) {
        return Err(Error::Invalid(format!("`{source_id}` is not a {ty} id")));
    }
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM notebook_sources WHERE notebook_id = ?1",
        [notebook],
        |r| r.get(0),
    )?;
    if n as usize >= MAX_SOURCES {
        return Err(Error::Invalid(format!(
            "a notebook holds at most {MAX_SOURCES} sources"
        )));
    }
    let m = mask(conn, Destination::Ui)?;
    let (_, units) = describe(conn, &m, ty, source_id)?;
    if units == 0 {
        return Err(Error::NotFound(format!("{ty} {source_id}")));
    }
    conn.execute(
        "INSERT OR IGNORE INTO notebook_sources(notebook_id, source_type, source_id, added_at, enabled) \
         VALUES (?1, ?2, ?3, ?4, 1)",
        params![notebook, ty, source_id, now],
    )?;
    touch(conn, notebook, now)?;
    get(conn, notebook)
}

/// Switch a source on or off.
pub fn set_enabled(
    conn: &Connection,
    notebook: &str,
    source_id: &str,
    enabled: bool,
    now: i64,
) -> Result<Notebook> {
    exists(conn, notebook)?;
    let n = conn.execute(
        "UPDATE notebook_sources SET enabled = ?3 WHERE notebook_id = ?1 AND source_id = ?2",
        params![notebook, source_id, i64::from(enabled)],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("source {source_id} in {notebook}")));
    }
    touch(conn, notebook, now)?;
    get(conn, notebook)
}

/// Switch every source on or off.
pub fn set_all(conn: &Connection, notebook: &str, enabled: bool, now: i64) -> Result<Notebook> {
    exists(conn, notebook)?;
    conn.execute(
        "UPDATE notebook_sources SET enabled = ?2 WHERE notebook_id = ?1",
        params![notebook, i64::from(enabled)],
    )?;
    touch(conn, notebook, now)?;
    get(conn, notebook)
}

/// Take a source out of the notebook (the record keeps it).
pub fn remove_source(
    conn: &Connection,
    notebook: &str,
    source_id: &str,
    now: i64,
) -> Result<Notebook> {
    exists(conn, notebook)?;
    let n = conn.execute(
        "DELETE FROM notebook_sources WHERE notebook_id = ?1 AND source_id = ?2",
        params![notebook, source_id],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("source {source_id} in {notebook}")));
    }
    touch(conn, notebook, now)?;
    get(conn, notebook)
}

fn source_rows(conn: &Connection, notebook: &str) -> Result<Vec<(String, String, bool, i64)>> {
    let mut st = conn.prepare(
        "SELECT source_type, source_id, enabled, added_at FROM notebook_sources \
          WHERE notebook_id = ?1 ORDER BY added_at, source_id",
    )?;
    let rows = st.query_map([notebook], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? == 1, r.get(3)?))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The visibility mask for an answer that goes to `destination` (the person: [`Destination::Ui`]).
pub fn mask(conn: &Connection, destination: Destination) -> Result<Mask> {
    let req = RecallRequest {
        client: "app".into(),
        destination: Some(destination),
        channel: "ui".into(),
        tool: "notebook".into(),
        ..RecallRequest::default()
    };
    Mask::load(conn, &req)
}

fn first_words(text: &str, n: usize) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= n {
        t
    } else {
        let cut: String = t.chars().take(n).collect();
        format!("{}\u{2026}", cut.trim_end())
    }
}

/// Label and number of visible units of one source.
fn describe(conn: &Connection, mask: &Mask, ty: &str, id: &str) -> Result<(String, u32)> {
    let (cond, args) = mask.record_sql("r");
    let count = |sql: &str, first: &str| -> Result<u32> {
        let mut all = vec![Sql::Text(first.to_string())];
        all.extend(args.iter().cloned());
        let n: i64 = conn.query_row(
            &sql.replace("{cond}", &cond),
            params_from_iter(all.iter()),
            |r| r.get(0),
        )?;
        Ok(n as u32)
    };
    Ok(match ty {
        "record" => {
            let text: Option<String> = conn
                .query_row("SELECT text FROM records WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            let n = count(
                "SELECT count(*) FROM records r WHERE r.id = ? AND {cond}",
                id,
            )?;
            (
                text.map_or_else(|| "Entry".into(), |t| first_words(&t, 60)),
                n,
            )
        }
        "conversation" => {
            let title: Option<Option<String>> = conn
                .query_row("SELECT title FROM conversations WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            let n = count(
                "SELECT count(*) FROM records r WHERE r.conversation_id = ? AND r.branch = 'active' AND {cond}",
                id,
            )?;
            (title.flatten().unwrap_or_else(|| "Conversation".into()), n)
        }
        "file" | "audio" => {
            let name: Option<Option<String>> = conn
                .query_row(
                    "SELECT original_name FROM attachments WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            let n = count(
                "SELECT count(DISTINCT r.id) FROM record_attachments a JOIN records r ON r.id = a.record_id \
                  WHERE a.attachment_id = ? AND {cond}",
                id,
            )?;
            (name.flatten().unwrap_or_else(|| "File".into()), n)
        }
        "note" => {
            let row: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT title, space_id FROM notes WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match row {
                Some((t, space)) => {
                    let ok = mask.object_visible(conn, "note", id, space.as_deref())?;
                    (t, u32::from(ok))
                }
                None => ("Note".into(), 0),
            }
        }
        "lesson" => {
            let row: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT title, space_id FROM lessons WHERE id = ?1 AND status = 'active'",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match row {
                Some((t, space)) => {
                    let ok = mask.object_visible(conn, "lesson", id, space.as_deref())?;
                    (t, u32::from(ok))
                }
                None => ("Lesson".into(), 0),
            }
        }
        "folder" => {
            let name: Option<String> = conn
                .query_row("SELECT name FROM folders WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            let n = folder_members(conn, id)?.len() as u32;
            (name.unwrap_or_else(|| "Folder".into()), n)
        }
        _ => ("Unknown".into(), 0),
    })
}

/// The members of a folder that a notebook can read (entries, conversations, notes), at most
/// [`MAX_PASSAGES`].
fn folder_members(conn: &Connection, folder: &str) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare(
        "SELECT object_type, object_id FROM folder_membership WHERE folder_id = ?1 \
           AND object_type IN ('record','conversation','note') ORDER BY created_at, object_id LIMIT ?2",
    )?;
    let rows = st.query_map(params![folder, MAX_PASSAGES as i64], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn cap(text: String) -> String {
    if text.len() <= MAX_PASSAGE_CHARS {
        return text;
    }
    text.chars().take(MAX_PASSAGE_CHARS).collect()
}

/// Collects passages under the limits, each unit once.
struct Collector<'a> {
    conn: &'a Connection,
    mask: &'a Mask,
    out: Vec<Passage>,
    seen: HashSet<String>,
    chars: usize,
}

impl Collector<'_> {
    fn full(&self) -> bool {
        self.out.len() >= MAX_PASSAGES || self.chars >= MAX_TOTAL_CHARS
    }

    fn push(&mut self, p: Passage) {
        if self.full() || !self.seen.insert(p.unit_id.clone()) {
            return;
        }
        self.chars += p.text.len();
        self.out.push(p);
    }

    /// Records matching `filter` (`{cond}` = the mask), with an optional page / time from the
    /// attachment join.
    fn records(&mut self, st: &str, sid: &str, label: &str, sql: &str, first: &str) -> Result<()> {
        let (cond, args) = self.mask.record_sql("r");
        let mut all = vec![Sql::Text(first.to_string())];
        all.extend(args);
        all.push(Sql::Integer(MAX_PASSAGES as i64));
        let sql = sql.replace("{cond}", &cond);
        let mut q = self.conn.prepare(&sql)?;
        let rows = q.query_map(params_from_iter(all.iter()), |r| {
            Ok(Passage {
                source_type: st.to_string(),
                source_id: sid.to_string(),
                unit_type: "record".into(),
                unit_id: r.get(0)?,
                label: label.to_string(),
                text: cap(r.get(1)?),
                at: r.get(2)?,
                claimed: r.get::<_, Option<i64>>(3)?.is_some(),
                speaker: r.get(4)?,
                page: r.get(5)?,
                time_ms: r.get(6)?,
            })
        })?;
        for p in rows {
            self.push(p?);
            if self.full() {
                break;
            }
        }
        Ok(())
    }

    fn source(&mut self, st: &str, sid: &str, label: &str) -> Result<()> {
        const REC: &str =
            "SELECT r.id, r.text, r.created_at, r.claimed_at, r.speaker, NULL, NULL FROM records r";
        match st {
            "record" => self.records(st, sid, label, &format!("{REC} WHERE r.id = ? AND {{cond}} LIMIT ?"), sid)?,
            "conversation" => self.records(
                st,
                sid,
                label,
                &format!("{REC} WHERE r.conversation_id = ? AND r.branch = 'active' AND {{cond}} ORDER BY r.position, r.num LIMIT ?"),
                sid,
            )?,
            "file" | "audio" => self.records(
                st,
                sid,
                label,
                "SELECT r.id, r.text, r.created_at, r.claimed_at, r.speaker, min(a.page), min(a.time_from_ms) \
                   FROM record_attachments a JOIN records r ON r.id = a.record_id \
                  WHERE a.attachment_id = ? AND {cond} GROUP BY r.id ORDER BY min(a.page), min(a.time_from_ms), r.num LIMIT ?",
                sid,
            )?,
            "note" => {
                let row: Option<(String, String, Option<String>, i64)> = self
                    .conn
                    .query_row(
                        "SELECT title, body_md, space_id, updated_at FROM notes WHERE id = ?1",
                        [sid],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                if let Some((title, body, space, at)) = row {
                    if self.mask.object_visible(self.conn, "note", sid, space.as_deref())? {
                        self.push(Passage {
                            source_type: st.into(),
                            source_id: sid.into(),
                            unit_type: "note".into(),
                            unit_id: sid.into(),
                            label: if label.is_empty() { title } else { label.to_string() },
                            text: cap(body),
                            at,
                            claimed: false,
                            speaker: None,
                            page: None,
                            time_ms: None,
                        });
                    }
                }
            }
            "lesson" => {
                let row: Option<(String, String, String, String, String, Option<String>, i64)> = self
                    .conn
                    .query_row(
                        "SELECT title, rule, mistake, correction, applies_when, space_id, updated_at \
                           FROM lessons WHERE id = ?1 AND status = 'active'",
                        [sid],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
                    )
                    .optional()?;
                if let Some((title, rule, mistake, correction, when, space, at)) = row {
                    if self.mask.object_visible(self.conn, "lesson", sid, space.as_deref())? {
                        // each field on its own line: a quote is always one field, verbatim
                        let text = [rule, mistake, correction, when]
                            .into_iter()
                            .map(|f| f.trim().to_string())
                            .filter(|f| !f.is_empty())
                            .collect::<Vec<_>>()
                            .join("\n");
                        self.push(Passage {
                            source_type: st.into(),
                            source_id: sid.into(),
                            unit_type: "lesson".into(),
                            unit_id: sid.into(),
                            label: if label.is_empty() { title } else { label.to_string() },
                            text: cap(text),
                            at,
                            claimed: false,
                            speaker: None,
                            page: None,
                            time_ms: None,
                        });
                    }
                }
            }
            "folder" => {
                for (ot, oid) in folder_members(self.conn, sid)? {
                    let (inner, _) = describe(self.conn, self.mask, &ot, &oid)?;
                    let l = if label.is_empty() { inner } else { label.to_string() };
                    self.source_as(st, sid, &ot, &oid, &l)?;
                    if self.full() {
                        break;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A member of a folder: read as its own type, credited to the folder.
    fn source_as(&mut self, st: &str, sid: &str, ot: &str, oid: &str, label: &str) -> Result<()> {
        let before = self.out.len();
        self.source(ot, oid, label)?;
        for p in &mut self.out[before..] {
            p.source_type = st.to_string();
            p.source_id = sid.to_string();
        }
        Ok(())
    }
}

/// The passages of a notebook's **activated** sources that the mask lets through, in source order.
/// Switched-off sources contribute nothing; a unit reached through two sources appears once.
pub fn passages(conn: &Connection, notebook: &str, mask: &Mask) -> Result<Vec<Passage>> {
    exists(conn, notebook)?;
    let mut c = Collector {
        conn,
        mask,
        out: Vec::new(),
        seen: HashSet::new(),
        chars: 0,
    };
    for (st, sid, enabled, _) in source_rows(conn, notebook)? {
        if !enabled {
            continue;
        }
        let (label, _) = describe(conn, mask, &st, &sid)?;
        c.source(&st, &sid, &label)?;
        if c.full() {
            break;
        }
    }
    Ok(c.out)
}

/// The passages of a resolved selection (02 §2.1, Studio): every object read as its own unit type
/// through the same mask as a notebook's sources. A record is labelled with its conversation's title;
/// an entity, decision, direction or dead end is read through its evidence (entity mentions,
/// provenance), so every footnote still points at words of the record.
pub fn passages_for(
    conn: &Connection,
    units: &[(String, String)],
    mask: &Mask,
) -> Result<Vec<Passage>> {
    let mut c = Collector {
        conn,
        mask,
        out: Vec::new(),
        seen: HashSet::new(),
        chars: 0,
    };
    for (ty, id) in units {
        match ty.as_str() {
            "record" => {
                let label: Option<String> = conn
                    .query_row(
                        "SELECT coalesce(c.title, '') FROM records r LEFT JOIN conversations c ON c.id = r.conversation_id \
                          WHERE r.id = ?1",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()?;
                let label = label
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| "Entry".into());
                c.source("record", id, &label)?;
            }
            "conversation" | "note" | "lesson" | "folder" => {
                let (label, _) = describe(conn, mask, ty, id)?;
                c.source(ty, id, &label)?;
            }
            "entity" | "decision" | "direction" | "dead_end" => {
                let (sql, label_sql) = match ty.as_str() {
                    "entity" => (
                        "SELECT record_id FROM entity_mentions WHERE entity_id = ?1 ORDER BY created_at DESC LIMIT 200",
                        "SELECT name FROM entities WHERE id = ?1",
                    ),
                    "decision" => (
                        "SELECT record_id FROM provenance WHERE object_type = 'decision' AND object_id = ?1",
                        "SELECT title FROM decisions WHERE id = ?1",
                    ),
                    "dead_end" => (
                        "SELECT record_id FROM provenance WHERE object_type = 'dead_end' AND object_id = ?1",
                        "SELECT statement FROM dead_ends WHERE id = ?1",
                    ),
                    _ => (
                        "SELECT record_id FROM provenance WHERE object_type = 'direction' AND object_id = ?1 \
                         UNION SELECT first_record_id FROM directions WHERE id = ?1 AND first_record_id IS NOT NULL",
                        "SELECT statement FROM directions WHERE id = ?1",
                    ),
                };
                let label: String = conn
                    .query_row(label_sql, [id], |r| r.get(0))
                    .optional()?
                    .unwrap_or_default();
                let mut st = conn.prepare(sql)?;
                let recs: Vec<String> = st
                    .query_map([id], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
                for r in recs {
                    c.source_as(ty, id, "record", &r, &first_words(&label, 60))?;
                    if c.full() {
                        break;
                    }
                }
            }
            _ => {}
        }
        if c.full() {
            break;
        }
    }
    Ok(c.out)
}

/// Store a generated output; returns its id.
pub fn save_output(
    conn: &Connection,
    notebook: &str,
    kind: &str,
    title: &str,
    options: &serde_json::Value,
    body: &serde_json::Value,
    model: Option<&str>,
    now: i64,
) -> Result<String> {
    exists(conn, notebook)?;
    let id = crate::ids::new_id("nbo");
    conn.execute(
        "INSERT INTO notebook_outputs(id, notebook_id, kind, content_ref, options_json, model, title, body_json, created_at) \
         VALUES (?1, ?2, ?3, 'inline', ?4, ?5, ?6, ?7, ?8)",
        params![id, notebook, kind, options.to_string(), model, title, body.to_string(), now],
    )?;
    touch(conn, notebook, now)?;
    Ok(id)
}

/// A saved output with its body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    /// `nbo_…`
    pub id: String,
    /// The notebook.
    pub notebook_id: String,
    /// Kind.
    pub kind: String,
    /// Title.
    pub title: Option<String>,
    /// Options it was made with.
    pub options: serde_json::Value,
    /// The output.
    pub body: serde_json::Value,
    /// The model, if one wrote it.
    pub model: Option<String>,
    /// UTC ms.
    pub created_at: i64,
}

/// Read a saved output.
pub fn output(conn: &Connection, notebook: &str, id: &str) -> Result<Output> {
    let row = conn
        .query_row(
            "SELECT kind, title, options_json, body_json, model, created_at FROM notebook_outputs \
              WHERE id = ?1 AND notebook_id = ?2",
            params![id, notebook],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((kind, title, options, body, model, created_at)) = row else {
        return Err(Error::NotFound(format!("output {id}")));
    };
    Ok(Output {
        id: id.to_string(),
        notebook_id: notebook.to_string(),
        kind,
        title,
        options: serde_json::from_str(&options)?,
        body: body.map_or(Ok(serde_json::Value::Null), |b| serde_json::from_str(&b))?,
        model,
        created_at,
    })
}

/// Delete a saved output.
pub fn delete_output(conn: &Connection, notebook: &str, id: &str) -> Result<()> {
    let n = conn.execute(
        "DELETE FROM notebook_outputs WHERE id = ?1 AND notebook_id = ?2",
        params![id, notebook],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("output {id}")));
    }
    Ok(())
}

/// The unit behind a footnote, for the evidence panel: only a unit of an activated source of this
/// notebook, as the person sees it.
pub fn unit(conn: &Connection, notebook: &str, unit_id: &str) -> Result<Passage> {
    let m = mask(conn, Destination::Ui)?;
    passages(conn, notebook, &m)?
        .into_iter()
        .find(|p| p.unit_id == unit_id)
        .ok_or_else(|| Error::NotFound(format!("{unit_id} in the activated sources of {notebook}")))
}

/// Something that can be added as a source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// Source type.
    #[serde(rename = "type")]
    pub source_type: String,
    /// Pointer.
    pub id: String,
    /// Label.
    pub label: String,
    /// A second line (date, count).
    pub detail: String,
}

/// Sources to add: conversations, notes, lessons, files and folders whose title holds `q` (all,
/// newest first, when `q` is empty), at most `limit` of each kind. Hidden and "Not mine"
/// conversations are left out.
pub fn candidates(conn: &Connection, q: &str, limit: usize) -> Result<Vec<Candidate>> {
    let like = format!(
        "%{}%",
        q.trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let limit = limit.clamp(1, 50) as i64;
    let tz = crate::recall::owner_tz(conn);
    let mut out = Vec::new();
    let queries: [(&str, &str); 5] = [
        (
            "conversation",
            "SELECT c.id, coalesce(c.title, 'Conversation'), c.ended_at, c.message_count FROM conversations c \
              WHERE c.not_mine = 0 AND coalesce(c.title, '') LIKE ?1 ESCAPE '\\' \
                AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id AND r.hidden = 0 AND r.is_current = 1) \
              ORDER BY c.ended_at DESC LIMIT ?2",
        ),
        (
            "note",
            "SELECT id, title, updated_at, length(body_md) FROM notes WHERE title LIKE ?1 ESCAPE '\\' \
              ORDER BY updated_at DESC LIMIT ?2",
        ),
        (
            "lesson",
            "SELECT id, title, updated_at, times_corrected FROM lessons WHERE status = 'active' AND title LIKE ?1 ESCAPE '\\' \
              ORDER BY updated_at DESC LIMIT ?2",
        ),
        (
            "file",
            "SELECT id, coalesce(original_name, 'File'), created_at, coalesce(page_count, 0) FROM attachments \
              WHERE wrapped_key IS NOT NULL AND coalesce(original_name, '') LIKE ?1 ESCAPE '\\' \
              ORDER BY created_at DESC LIMIT ?2",
        ),
        (
            "folder",
            "SELECT id, name, updated_at, entry_count FROM folders WHERE merged_into IS NULL AND name LIKE ?1 ESCAPE '\\' \
              ORDER BY updated_at DESC LIMIT ?2",
        ),
    ];
    for (ty, sql) in queries {
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map(params![like, limit], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (id, label, at, n) = row?;
            let day = crate::recall::pack::day(at, &tz);
            let detail = match ty {
                "conversation" => format!("{day} \u{b7} {n} messages"),
                "lesson" => format!("{day} \u{b7} corrected {n}\u{d7}"),
                "file" if n > 0 => format!("{day} \u{b7} {n} pages"),
                "folder" => format!("{n} entries"),
                _ => day,
            };
            out.push(Candidate {
                source_type: ty.into(),
                id,
                label,
                detail,
            });
        }
    }
    Ok(out)
}
