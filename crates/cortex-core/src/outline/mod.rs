//! Outliner mode with addressable blocks (spec 02 §5). A note is edited as running text
//! (`document`) or as blocks (`outline`, `⌘⇧O`); its Markdown file stays valid Markdown in both (an
//! outline is a nested `- ` list).
//!
//! * Every block has a stable id `blk_` + 10 characters of base32, written into the file as the
//!   Obsidian-compatible suffix ` ^blk-a1b2c3d4e5` once the block is dated or referenced (02 §5.1).
//! * Writing a block seals it (02 §5.2): the first time an `add`, later an `amend` that refers to the
//!   version before; the same text again writes nothing. Typing does not write: the app commits a
//!   block after 2 s without a change, when the cursor leaves it, or when the note closes.
//! * Moving and indenting is structure (`parent_id`, `sort`), never a ledger entry.
//! * `((blk_…))` refers to a block, `!((blk_…))` embeds it; in the file they become
//!   `[[Note#^blk-…]]` and `![[Note#^blk-…]]`. A reference always shows the current version with
//!   `edited 3 Dec`, and every earlier version stays readable ([`get_block`] with `version`).
//! * Text lives in records only (02 §0.2 rule 1). A block taken over from the note's own sealed text
//!   when the note was switched to outline mode keeps those words in `note_blocks.text` until it is
//!   first written.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "depths, sorts and counts are small"
)]
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::struct_excessive_bools,
    clippy::single_match_else,
    clippy::map_unwrap_or,
    clippy::redundant_closure_for_method_calls,
    clippy::implicit_hasher,
    reason = "SQL rows read into tuples, geometry in x/y/w/h, text built from parts, one operation per function as in notebooks"
)]

use crate::error::{Error, Result};
use crate::ledger::Ledger;
use crate::superset::{self, SealAs};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// Deepest nesting.
pub const MAX_DEPTH: usize = 32;
/// Most blocks in one note.
pub const MAX_BLOCKS: usize = 20_000;
/// Longest block (characters).
pub const MAX_TEXT: usize = 20_000;

/// A new block id: `blk_` + 10 lowercase base32 characters (02 §5.1).
#[must_use]
pub fn new_block_id() -> String {
    let u = ulid::Ulid::generate().to_string().to_lowercase();
    format!("blk_{}", &u[u.len() - 10..])
}

/// Is this a block id?
#[must_use]
pub fn is_block_id(s: &str) -> bool {
    s.len() == 14
        && s.starts_with("blk_")
        && s[4..]
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
}

/// `blk_a1b2c3d4e5` → `blk-a1b2c3d4e5` (the file's form).
#[must_use]
pub fn file_id(id: &str) -> String {
    id.replacen('_', "-", 1)
}

/// Who writes a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who<'a> {
    /// The person.
    Person,
    /// An agent through a door (`author = machine`, 02 §5.5).
    Agent(&'a str),
}

/// One block as the outline shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Block {
    /// `blk_…`
    pub id: String,
    /// Parent block.
    pub parent_id: Option<String>,
    /// Position among its siblings.
    pub sort: i64,
    /// Nesting depth (0 = top).
    pub depth: usize,
    /// The words of the current version.
    pub text: String,
    /// The entry holding them (`None`: never written; then the words are the note's own).
    pub record_id: Option<String>,
    /// The seal of the current version.
    pub seq: Option<u64>,
    /// Version number (0 = never written).
    pub version: i64,
    /// Sealed and verified (the full dot).
    pub verified: bool,
    /// Folded (`⌘.`).
    pub collapsed: bool,
    /// Has children.
    pub has_children: bool,
    /// Other blocks refer to or embed it (the double ring, 02 §5.4).
    pub referenced_by: i64,
    /// When the current version was written.
    pub edited_at: Option<i64>,
}

/// A note in outline mode.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Outline {
    /// `note_…`
    pub note_id: String,
    /// Title.
    pub title: String,
    /// `document` or `outline`.
    pub mode: String,
    /// The note's version (for the write editor).
    pub version: i64,
    /// Blocks in document order.
    pub blocks: Vec<Block>,
}

struct Row {
    id: String,
    parent: Option<String>,
    sort: i64,
    text: Option<String>,
    record: Option<String>,
    seq: Option<i64>,
    version: i64,
    collapsed: bool,
    updated: i64,
}

fn rows(conn: &Connection, note_id: &str) -> Result<Vec<Row>> {
    let mut st = conn.prepare_cached(
        "SELECT id, parent_id, sort, text, record_id, last_seq, version_no, collapsed, updated_at \
           FROM note_blocks WHERE note_id = ?1 ORDER BY sort, id",
    )?;
    let r = st.query_map([note_id], |r| {
        Ok(Row {
            id: r.get(0)?,
            parent: r.get(1)?,
            sort: r.get(2)?,
            text: r.get(3)?,
            record: r.get(4)?,
            seq: r.get(5)?,
            version: r.get(6)?,
            collapsed: r.get::<_, i64>(7)? == 1,
            updated: r.get(8)?,
        })
    })?;
    Ok(r.collect::<std::result::Result<_, _>>()?)
}

fn note(conn: &Connection, note_id: &str) -> Result<(String, String, i64)> {
    conn.query_row(
        "SELECT title, edit_mode, current_version FROM notes WHERE id = ?1",
        [note_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(note_id.to_string()))
}

/// The current words of a block (record or the note's own words).
fn text_of(
    conn: &Connection,
    record: Option<&str>,
    text: Option<&str>,
) -> Result<(String, bool, Option<i64>)> {
    if let Some(r) = record {
        if let Some((t, v, at)) = conn
            .query_row(
                "SELECT text, verified, created_at FROM records WHERE id = ?1",
                [r],
                |x| {
                    Ok((
                        x.get::<_, String>(0)?,
                        x.get::<_, i64>(1)?,
                        x.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
        {
            return Ok((t, v == 1, Some(at)));
        }
        // the entry was forgotten: the block shows its tombstone
        return Ok((String::new(), false, None));
    }
    Ok((text.unwrap_or("").to_string(), false, None))
}

/// The blocks of a note in document order.
pub fn load(conn: &Connection, note_id: &str) -> Result<Outline> {
    let (title, mode, version) = note(conn, note_id)?;
    let all = rows(conn, note_id)?;
    let mut kids: HashMap<Option<String>, Vec<&Row>> = HashMap::new();
    for r in &all {
        kids.entry(r.parent.clone()).or_default().push(r);
    }
    let refs: HashMap<String, i64> = {
        let mut st = conn.prepare_cached(
            "SELECT f.to_block, count(DISTINCT f.from_block) FROM note_block_refs f JOIN note_blocks b ON b.id = f.to_block \
              WHERE b.note_id = ?1 GROUP BY f.to_block",
        )?;
        let r = st.query_map([note_id], |x| Ok((x.get(0)?, x.get(1)?)))?;
        r.collect::<std::result::Result<_, _>>()?
    };
    let mut out = Vec::with_capacity(all.len());
    let mut stack: Vec<(Option<String>, usize)> = vec![(None, 0)];
    // iterative depth-first walk (a deep outline must not overflow the stack)
    let mut order: Vec<(&Row, usize)> = Vec::new();
    let mut pending: Vec<(&Row, usize)> = kids
        .get(&None)
        .map(|v| v.iter().rev().map(|r| (*r, 0)).collect())
        .unwrap_or_default();
    while let Some((r, d)) = pending.pop() {
        order.push((r, d));
        if let Some(ch) = kids.get(&Some(r.id.clone())) {
            for c in ch.iter().rev() {
                pending.push((c, d + 1));
            }
        }
    }
    stack.clear();
    for (r, depth) in order {
        let (text, verified, at) = text_of(conn, r.record.as_deref(), r.text.as_deref())?;
        out.push(Block {
            id: r.id.clone(),
            parent_id: r.parent.clone(),
            sort: r.sort,
            depth,
            text,
            record_id: r.record.clone(),
            seq: r.seq.and_then(|s| u64::try_from(s).ok()),
            version: r.version,
            verified,
            collapsed: r.collapsed,
            has_children: kids.contains_key(&Some(r.id.clone())),
            referenced_by: refs.get(&r.id).copied().unwrap_or(0),
            edited_at: at.or((r.updated > 0).then_some(r.updated)),
        });
    }
    Ok(Outline {
        note_id: note_id.to_string(),
        title,
        mode,
        version,
        blocks: out,
    })
}

/// One line of an outline read from Markdown: depth, words, id (from ` ^blk-…`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// Nesting.
    pub depth: usize,
    /// Words (references already in `((blk_…))` form).
    pub text: String,
    /// The block id written in the file.
    pub id: Option<String>,
}

fn strip_suffix_id(line: &str) -> (String, Option<String>) {
    let t = line.trim_end();
    if let Some(i) = t.rfind(" ^blk-") {
        let id = format!("blk_{}", &t[i + 6..]);
        if is_block_id(&id) {
            return (t[..i].to_string(), Some(id));
        }
    }
    (t.to_string(), None)
}

/// `[[Note#^blk-…]]` / `![[Note#^blk-…]]` → `((blk_…))` / `!((blk_…))`.
#[must_use]
pub fn refs_from_file(text: &str) -> String {
    let Ok(re) = regex::Regex::new(r"(!?)\[\[[^\]\n]*?#\^blk-([0-9a-z]{10})(?:\|[^\]\n]*)?\]\]")
    else {
        return text.to_string();
    };
    re.replace_all(text, |c: &regex::Captures<'_>| {
        format!("{}((blk_{}))", &c[1], &c[2])
    })
    .into_owned()
}

/// Read a Markdown body as an outline: list items (`-`, `*`, `+`, `1.`) by their indentation,
/// other paragraphs as top-level blocks; ` ^blk-…` suffixes and Logseq `id::` lines give ids.
#[must_use]
pub fn parse_markdown(body: &str) -> Vec<Parsed> {
    let mut out: Vec<Parsed> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let flush = |para: &mut Vec<String>, out: &mut Vec<Parsed>| {
        if !para.is_empty() {
            let joined = para.join("\n");
            let (t, id) = strip_suffix_id(&joined);
            if !t.trim().is_empty() {
                out.push(Parsed {
                    depth: 0,
                    text: refs_from_file(t.trim()),
                    id,
                });
            }
            para.clear();
        }
    };
    let mut in_list = false;
    for raw in body.lines() {
        let expanded = raw.replace('\t', "    ");
        let indent = expanded.len() - expanded.trim_start().len();
        let t = expanded.trim_start();
        let item = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
            .or_else(|| {
                let d = t.find(". ")?;
                t[..d]
                    .chars()
                    .all(|c| c.is_ascii_digit())
                    .then(|| &t[d + 2..])
            })
            .or_else(|| (t == "-").then_some(""));
        if let Some(rest) = item {
            flush(&mut para, &mut out);
            in_list = true;
            let unit = if expanded.starts_with("    ") && !expanded.starts_with("  - ") {
                4
            } else {
                2
            };
            let depth = (indent / unit).min(MAX_DEPTH);
            let (text, id) = strip_suffix_id(rest);
            out.push(Parsed {
                depth,
                text: refs_from_file(&text),
                id,
            });
            continue;
        }
        if t.is_empty() {
            flush(&mut para, &mut out);
            in_list = false;
            continue;
        }
        if let Some(v) = t.strip_prefix("id:: ") {
            // a Logseq block id: kept when it is already a block id of this form
            let id = v.trim().replace('-', "_");
            if let Some(last) = out.last_mut() {
                if is_block_id(&id) && last.id.is_none() {
                    last.id = Some(id);
                }
            }
            continue;
        }
        if in_list && indent > 0 {
            if let Some(last) = out.last_mut() {
                let (text, id) = strip_suffix_id(t);
                last.text.push('\n');
                last.text.push_str(&refs_from_file(&text));
                if id.is_some() {
                    last.id = id;
                }
                continue;
            }
        }
        para.push(t.to_string());
    }
    flush(&mut para, &mut out);
    // depths only grow one level at a time
    let mut prev = 0usize;
    for (i, p) in out.iter_mut().enumerate() {
        if i == 0 {
            p.depth = 0;
        } else if p.depth > prev + 1 {
            p.depth = prev + 1;
        }
        prev = p.depth;
    }
    out
}

fn title_of_block_note(conn: &Connection, block_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT n.title FROM note_blocks b JOIN notes n ON n.id = b.note_id WHERE b.id = ?1",
            [block_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// `((blk_…))` → `[[Note#^blk-…]]`, `!((blk_…))` → `![[Note#^blk-…]]` (02 §5.3).
pub fn refs_to_file(conn: &Connection, text: &str) -> Result<String> {
    let re = regex::Regex::new(r"(!?)\(\((blk_[0-9a-z]{10})\)\)")
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let mut out = String::new();
    let mut last = 0;
    for c in re.captures_iter(text) {
        let m = c.get(0).map_or(0..0, |m| m.range());
        out.push_str(&text[last..m.start]);
        let id = &c[2];
        let title = title_of_block_note(conn, id)?.unwrap_or_default();
        out.push_str(&format!(
            "{}[[{}#^{}]]",
            &c[1],
            title.replace(['[', ']', '#', '|'], ""),
            file_id(id)
        ));
        last = m.end;
    }
    out.push_str(&text[last..]);
    Ok(out)
}

/// The block references in a text: `(id, embed)`.
#[must_use]
pub fn refs_in(text: &str) -> Vec<(String, bool)> {
    let Ok(re) = regex::Regex::new(r"(!?)\(\((blk_[0-9a-z]{10})\)\)") else {
        return Vec::new();
    };
    let mut v: Vec<(String, bool)> = re
        .captures_iter(text)
        .map(|c| (c[2].to_string(), !c[1].is_empty()))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The Markdown of a note in outline mode: a nested list, block ids as ` ^blk-…` once a block is
/// dated or referenced (02 §5.1).
pub fn render(conn: &Connection, note_id: &str) -> Result<String> {
    let o = load(conn, note_id)?;
    let mut out = String::new();
    for b in &o.blocks {
        let pad = "  ".repeat(b.depth);
        let text = refs_to_file(conn, &b.text)?;
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("");
        out.push_str(&format!("{pad}- {first}"));
        let rest: Vec<&str> = lines.collect();
        for l in &rest {
            out.push_str(&format!("\n{pad}  {l}"));
        }
        if b.record_id.is_some() || b.referenced_by > 0 {
            out.push_str(&format!(" ^{}", file_id(&b.id)));
        }
        out.push('\n');
    }
    Ok(crate::notes::text::norm_body(&out))
}

/// Write the rendered outline into the note (and its file when a vault is chosen). Structure and
/// words change the body; the seals are the blocks' own (no second entry for the note).
pub fn refresh_body(tx: &Connection, vault: Option<&Path>, note_id: &str, now: i64) -> Result<()> {
    let body = render(tx, note_id)?;
    tx.execute(
        "UPDATE notes SET body_md = ?2, updated_at = ?3 WHERE id = ?1",
        params![note_id, body, now],
    )?;
    if let Some(v) = vault {
        crate::alive::write::write_file(tx, v, note_id)?;
    }
    Ok(())
}

fn renumber(tx: &Connection, note_id: &str, parent: Option<&str>, order: &[String]) -> Result<()> {
    let _ = (note_id, parent);
    for (i, id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE note_blocks SET sort = ?2 WHERE id = ?1",
            params![id, (i as i64) * 1024],
        )?;
    }
    Ok(())
}

fn siblings(tx: &Connection, note_id: &str, parent: Option<&str>) -> Result<Vec<String>> {
    let mut st = tx.prepare_cached(
        "SELECT id FROM note_blocks WHERE note_id = ?1 AND parent_id IS ?2 ORDER BY sort, id",
    )?;
    let r = st.query_map(params![note_id, parent], |r| r.get::<_, String>(0))?;
    Ok(r.collect::<std::result::Result<_, _>>()?)
}

fn block_row(tx: &Connection, id: &str) -> Result<(String, Option<String>)> {
    tx.query_row(
        "SELECT note_id, parent_id FROM note_blocks WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.to_string()))
}

/// Switch a note between `document` and `outline` (02 §5.1, `⌘⇧O`). The first switch to outline
/// takes the note's text over as blocks (their words are the note's own, already sealed).
pub fn set_mode(
    tx: &Connection,
    vault: Option<&Path>,
    note_id: &str,
    mode: &str,
    now: i64,
) -> Result<Outline> {
    if mode != "document" && mode != "outline" {
        return Err(Error::Invalid(
            "a note is edited as document or outline".into(),
        ));
    }
    let (_, current, _) = note(tx, note_id)?;
    if mode == "outline" && current != "outline" {
        let have: i64 = tx.query_row(
            "SELECT count(*) FROM note_blocks WHERE note_id = ?1",
            [note_id],
            |r| r.get(0),
        )?;
        if have == 0 {
            let body: String =
                tx.query_row("SELECT body_md FROM notes WHERE id = ?1", [note_id], |r| {
                    r.get(0)
                })?;
            let parsed = parse_markdown(&body);
            if parsed.len() > MAX_BLOCKS {
                return Err(Error::Invalid(format!(
                    "at most {MAX_BLOCKS} blocks in one note"
                )));
            }
            let mut parents: Vec<String> = Vec::new();
            let mut counters: HashMap<Option<String>, i64> = HashMap::new();
            for p in parsed {
                parents.truncate(p.depth);
                let parent = parents.last().cloned();
                let id =
                    p.id.filter(|i| {
                        tx.query_row("SELECT 1 FROM note_blocks WHERE id = ?1", [i], |_| Ok(()))
                            .optional()
                            .ok()
                            .flatten()
                            .is_none()
                    })
                    .unwrap_or_else(new_block_id);
                let n = counters.entry(parent.clone()).or_insert(0);
                tx.execute(
                    "INSERT INTO note_blocks(id, note_id, parent_id, sort, text, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![id, note_id, parent, *n * 1024, p.text, now],
                )?;
                *n += 1;
                for (to, embed) in refs_in(&p.text) {
                    tx.execute(
                        "INSERT OR IGNORE INTO note_block_refs(from_block, to_block, embed) VALUES (?1, ?2, ?3)",
                        params![id, to, i64::from(embed)],
                    )?;
                }
                parents.push(id);
            }
            if counters.is_empty() {
                tx.execute(
                    "INSERT INTO note_blocks(id, note_id, parent_id, sort, text, created_at, updated_at) VALUES (?1, ?2, NULL, 0, '', ?3, ?3)",
                    params![new_block_id(), note_id, now],
                )?;
            }
        }
    }
    tx.execute(
        "UPDATE notes SET edit_mode = ?2 WHERE id = ?1",
        params![note_id, mode],
    )?;
    if mode == "outline" {
        refresh_body(tx, vault, note_id, now)?;
    }
    load(tx, note_id)
}

/// A new, empty block after `after` (or as the last child of `parent`). Nothing is sealed until it
/// has words.
pub fn insert(
    tx: &Connection,
    note_id: &str,
    parent: Option<&str>,
    after: Option<&str>,
    now: i64,
) -> Result<Block> {
    note(tx, note_id)?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM note_blocks WHERE note_id = ?1",
        [note_id],
        |r| r.get(0),
    )?;
    if count as usize >= MAX_BLOCKS {
        return Err(Error::Invalid(format!(
            "at most {MAX_BLOCKS} blocks in one note"
        )));
    }
    let parent: Option<String> = match after {
        Some(a) => {
            let (n, p) = block_row(tx, a)?;
            if n != note_id {
                return Err(Error::Invalid("that block is in another note".into()));
            }
            p
        }
        None => parent.map(str::to_string),
    };
    if let Some(p) = &parent {
        let (n, _) = block_row(tx, p)?;
        if n != note_id {
            return Err(Error::Invalid("that block is in another note".into()));
        }
    }
    let id = new_block_id();
    let mut order = siblings(tx, note_id, parent.as_deref())?;
    let at = after
        .and_then(|a| order.iter().position(|x| x == a).map(|i| i + 1))
        .unwrap_or(order.len());
    tx.execute(
        "INSERT INTO note_blocks(id, note_id, parent_id, sort, text, created_at, updated_at) VALUES (?1, ?2, ?3, 0, '', ?4, ?4)",
        params![id, note_id, parent, now],
    )?;
    order.insert(at, id.clone());
    renumber(tx, note_id, parent.as_deref(), &order)?;
    let o = load(tx, note_id)?;
    o.blocks
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| Error::NotFound(id))
}

/// What a commit did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Committed {
    /// `blk_…`
    pub block_id: String,
    /// A new entry was sealed.
    pub changed: bool,
    /// The entry holding the words now.
    pub record_id: Option<String>,
    /// Its seal.
    pub seq: Option<u64>,
    /// Version (1 = `add`).
    pub version: i64,
}

/// Write a block (02 §5.2): its words become a sealed entry — `add` the first time, `amend` after —
/// unless they are the same as before (no entry, rule 3). Must run inside `BEGIN IMMEDIATE`.
pub fn commit(
    tx: &Connection,
    ledger: &Ledger<'_>,
    vault: Option<&Path>,
    block_id: &str,
    text: &str,
    who: Who<'_>,
) -> Result<Committed> {
    let (note_id, _) = block_row(tx, block_id)?;
    let (title, _, _) = note(tx, &note_id)?;
    if text.chars().count() > MAX_TEXT {
        return Err(Error::Invalid(format!(
            "a block is at most {MAX_TEXT} characters"
        )));
    }
    let (record, own, version, seq): (Option<String>, Option<String>, i64, Option<i64>) = tx
        .query_row(
            "SELECT record_id, text, version_no, last_seq FROM note_blocks WHERE id = ?1",
            [block_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let (now_text, _, _) = text_of(tx, record.as_deref(), own.as_deref())?;
    let norm = |s: &str| cortex_verify::hash::normalize(s).trim().to_string();
    if norm(text) == norm(&now_text) {
        return Ok(Committed {
            block_id: block_id.to_string(),
            changed: false,
            record_id: record,
            seq: seq.and_then(|s| u64::try_from(s).ok()),
            version,
        });
    }
    let now = ledger.clock.now_ms();
    if text.trim().is_empty() {
        // emptied: structure only; the sealed versions stay readable
        tx.execute(
            "UPDATE note_blocks SET text = '', record_id = NULL, version_no = 0, last_seq = NULL, updated_at = ?2 WHERE id = ?1",
            params![block_id, now],
        )?;
        tx.execute(
            "DELETE FROM note_block_refs WHERE from_block = ?1",
            [block_id],
        )?;
        refresh_body(tx, vault, &note_id, now)?;
        return Ok(Committed {
            block_id: block_id.to_string(),
            changed: true,
            record_id: None,
            seq: None,
            version: 0,
        });
    }
    let thread = format!("outline:{note_id}");
    let s = superset::seal(
        tx,
        ledger,
        &SealAs {
            source_kind: "cortex_outline",
            source_label: "Outline",
            thread: &thread,
            thread_title: &title,
            key: block_id,
            author: if matches!(who, Who::Person) {
                "human"
            } else {
                "machine"
            },
            client: match who {
                Who::Agent(c) => Some(c),
                Who::Person => None,
            },
            meta: serde_json::json!({"block_id": block_id, "note_id": note_id}),
        },
        text,
    )?;
    tx.execute(
        "UPDATE note_blocks SET record_id = ?2, last_seq = ?3, version_no = ?4, text = NULL, updated_at = ?5 WHERE id = ?1",
        params![block_id, s.record_id, i64::try_from(s.seq).unwrap_or(0), s.version, now],
    )?;
    tx.execute(
        "DELETE FROM note_block_refs WHERE from_block = ?1",
        [block_id],
    )?;
    for (to, embed) in refs_in(text) {
        if to != block_id {
            tx.execute(
                "INSERT OR IGNORE INTO note_block_refs(from_block, to_block, embed) VALUES (?1, ?2, ?3)",
                params![block_id, to, i64::from(embed)],
            )?;
        }
    }
    refresh_body(tx, vault, &note_id, now)?;
    Ok(Committed {
        block_id: block_id.to_string(),
        changed: s.changed,
        record_id: Some(s.record_id),
        seq: Some(s.seq),
        version: s.version,
    })
}

fn descendants(tx: &Connection, id: &str) -> Result<Vec<String>> {
    let mut st = tx.prepare_cached(
        "WITH RECURSIVE d(id) AS (SELECT id FROM note_blocks WHERE parent_id = ?1 \
           UNION SELECT b.id FROM note_blocks b JOIN d ON b.parent_id = d.id) SELECT id FROM d",
    )?;
    let r = st.query_map([id], |r| r.get::<_, String>(0))?;
    Ok(r.collect::<std::result::Result<_, _>>()?)
}

/// Move a block with its children under `parent` at `index` (structure: no ledger entry, 02 §5.2
/// rule 4).
pub fn move_to(
    tx: &Connection,
    vault: Option<&Path>,
    block_id: &str,
    parent: Option<&str>,
    index: usize,
    now: i64,
) -> Result<Outline> {
    let (note_id, old_parent) = block_row(tx, block_id)?;
    if let Some(p) = parent {
        let (n, _) = block_row(tx, p)?;
        if n != note_id {
            return Err(Error::Invalid("blocks move inside their note".into()));
        }
        if p == block_id || descendants(tx, block_id)?.iter().any(|d| d == p) {
            return Err(Error::Invalid("a block cannot go inside itself".into()));
        }
        let depth: i64 = tx.query_row(
            "WITH RECURSIVE a(id, d) AS (SELECT ?1, 0 UNION SELECT b.parent_id, a.d + 1 FROM note_blocks b JOIN a ON b.id = a.id WHERE b.parent_id IS NOT NULL) SELECT max(d) FROM a",
            [p],
            |r| r.get(0),
        )?;
        if depth as usize + 1 >= MAX_DEPTH {
            return Err(Error::Invalid(format!("at most {MAX_DEPTH} levels")));
        }
    }
    let mut from = siblings(tx, &note_id, old_parent.as_deref())?;
    from.retain(|x| x != block_id);
    renumber(tx, &note_id, old_parent.as_deref(), &from)?;
    tx.execute(
        "UPDATE note_blocks SET parent_id = ?2, updated_at = ?3 WHERE id = ?1",
        params![block_id, parent, now],
    )?;
    let mut to = siblings(tx, &note_id, parent)?;
    to.retain(|x| x != block_id);
    to.insert(index.min(to.len()), block_id.to_string());
    renumber(tx, &note_id, parent, &to)?;
    refresh_body(tx, vault, &note_id, now)?;
    load(tx, &note_id)
}

/// `Tab`: the block becomes the last child of the sibling before it.
pub fn indent(tx: &Connection, vault: Option<&Path>, block_id: &str, now: i64) -> Result<Outline> {
    let (note_id, parent) = block_row(tx, block_id)?;
    let sib = siblings(tx, &note_id, parent.as_deref())?;
    let i = sib.iter().position(|x| x == block_id).unwrap_or(0);
    if i == 0 {
        return load(tx, &note_id);
    }
    let new_parent = sib[i - 1].clone();
    let n = siblings(tx, &note_id, Some(&new_parent))?.len();
    tx.execute(
        "UPDATE note_blocks SET collapsed = 0 WHERE id = ?1",
        [&new_parent],
    )?;
    move_to(tx, vault, block_id, Some(&new_parent), n, now)
}

/// `⇧Tab`: the block follows its parent one level up.
pub fn outdent(tx: &Connection, vault: Option<&Path>, block_id: &str, now: i64) -> Result<Outline> {
    let (note_id, parent) = block_row(tx, block_id)?;
    let Some(p) = parent else {
        return load(tx, &note_id);
    };
    let (_, grand) = block_row(tx, &p)?;
    let sib = siblings(tx, &note_id, grand.as_deref())?;
    let i = sib
        .iter()
        .position(|x| *x == p)
        .map_or(sib.len(), |i| i + 1);
    move_to(tx, vault, block_id, grand.as_deref(), i, now)
}

/// `⌘↑` / `⌘↓`: swap with the sibling before / after, children included.
pub fn shift(
    tx: &Connection,
    vault: Option<&Path>,
    block_id: &str,
    up: bool,
    now: i64,
) -> Result<Outline> {
    let (note_id, parent) = block_row(tx, block_id)?;
    let sib = siblings(tx, &note_id, parent.as_deref())?;
    let i = sib.iter().position(|x| x == block_id).unwrap_or(0);
    let j = if up {
        i.checked_sub(1)
    } else {
        (i + 1 < sib.len()).then_some(i + 1)
    };
    match j {
        Some(j) => move_to(tx, vault, block_id, parent.as_deref(), j, now),
        None => load(tx, &note_id),
    }
}

/// `⌘.`: fold or unfold.
pub fn collapse(tx: &Connection, block_id: &str, collapsed: bool) -> Result<()> {
    block_row(tx, block_id)?;
    tx.execute(
        "UPDATE note_blocks SET collapsed = ?2 WHERE id = ?1",
        params![block_id, i64::from(collapsed)],
    )?;
    Ok(())
}

/// Take a block (and its children) out of the note. Their sealed versions stay in the record.
pub fn remove(tx: &Connection, vault: Option<&Path>, block_id: &str, now: i64) -> Result<Outline> {
    let (note_id, parent) = block_row(tx, block_id)?;
    tx.execute("DELETE FROM note_blocks WHERE id = ?1", [block_id])?;
    let left = siblings(tx, &note_id, parent.as_deref())?;
    renumber(tx, &note_id, parent.as_deref(), &left)?;
    let n: i64 = tx.query_row(
        "SELECT count(*) FROM note_blocks WHERE note_id = ?1",
        [&note_id],
        |r| r.get(0),
    )?;
    if n == 0 {
        tx.execute(
            "INSERT INTO note_blocks(id, note_id, parent_id, sort, text, created_at, updated_at) VALUES (?1, ?2, NULL, 0, '', ?3, ?3)",
            params![new_block_id(), note_id, now],
        )?;
    }
    refresh_body(tx, vault, &note_id, now)?;
    load(tx, &note_id)
}

/// Append a block with words (MCP `append_block`, `author = machine` for an agent, 02 §5.5).
pub fn append(
    tx: &Connection,
    ledger: &Ledger<'_>,
    vault: Option<&Path>,
    note_id: &str,
    text: &str,
    parent: Option<&str>,
    who: Who<'_>,
) -> Result<Committed> {
    if text.trim().is_empty() {
        return Err(Error::Invalid("a block needs words".into()));
    }
    let now = ledger.clock.now_ms();
    let (_, mode, _) = note(tx, note_id)?;
    if mode != "outline" {
        set_mode(tx, vault, note_id, "outline", now)?;
    }
    // an empty last block left by the editor is filled instead of a new one after it
    let b = insert(tx, note_id, parent, None, now)?;
    commit(tx, ledger, vault, &b.id, text, who)
}

/// One version of a block.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Version {
    /// 1, 2, …
    pub version: i64,
    /// The entry.
    pub record_id: String,
    /// Its seal.
    pub seq: Option<i64>,
    /// Written at.
    pub at: i64,
    /// Words.
    pub text: String,
    /// `human` or `machine`.
    pub author: String,
}

/// A block as a reference or an embed shows it (02 §5.4): the current words (or the asked version),
/// `edited 3 Dec` when it changed after its first version, every version, and how many blocks refer
/// to it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BlockView {
    /// `blk_…`
    pub id: String,
    /// The note.
    pub note_id: String,
    /// Its title.
    pub note_title: String,
    /// Words of the asked version (default: the current one).
    pub text: String,
    /// The version shown.
    pub version: i64,
    /// The newest version.
    pub current_version: i64,
    /// `edited 3 Dec` when there is more than one version.
    pub edited: Option<String>,
    /// Every version, oldest first.
    pub versions: Vec<Version>,
    /// Blocks that refer to or embed it.
    pub referenced_by: i64,
    /// The block is gone from its note (a reference shows it as missing).
    pub missing: bool,
}

/// Read a block, optionally at an earlier version (MCP `get_block(id, version?)`).
pub fn get_block(conn: &Connection, id: &str, version: Option<i64>) -> Result<BlockView> {
    let row: Option<(String, Option<String>, Option<String>, String)> = conn
        .query_row(
            "SELECT b.note_id, b.record_id, b.text, n.title FROM note_blocks b JOIN notes n ON n.id = b.note_id WHERE b.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (note_id, record, own, title) = row.ok_or_else(|| Error::NotFound(id.to_string()))?;
    let versions: Vec<Version> = match &record {
        Some(r) => {
            let mut st = conn.prepare_cached(
                "WITH RECURSIVE up(id, prev) AS (SELECT id, version_of FROM records WHERE id = ?1 \
                   UNION SELECT r.id, r.version_of FROM records r JOIN up ON r.id = up.prev) \
                 SELECT r.version_no, r.id, r.ledger_seq, r.created_at, r.text, r.author FROM records r JOIN up ON up.id = r.id ORDER BY r.version_no",
            )?;
            let rows = st.query_map([r], |x| {
                Ok(Version {
                    version: x.get(0)?,
                    record_id: x.get(1)?,
                    seq: x.get(2)?,
                    at: x.get(3)?,
                    text: x.get(4)?,
                    author: x.get(5)?,
                })
            })?;
            rows.collect::<std::result::Result<_, _>>()?
        }
        None => Vec::new(),
    };
    let current_version = versions.last().map_or(0, |v| v.version);
    let shown = match version {
        Some(v) => versions
            .iter()
            .find(|x| x.version == v)
            .ok_or_else(|| Error::NotFound(format!("version {v} of {id}")))?,
        None => match versions.last() {
            Some(v) => v,
            None => {
                return Ok(BlockView {
                    id: id.to_string(),
                    note_id,
                    note_title: title,
                    text: own.unwrap_or_default(),
                    version: 0,
                    current_version: 0,
                    edited: None,
                    versions,
                    referenced_by: referenced_by(conn, id)?,
                    missing: false,
                })
            }
        },
    };
    let edited = (current_version > 1).then(|| {
        let at = versions.last().map_or(0, |v| v.at);
        format!(
            "edited {}",
            jiff::Timestamp::from_millisecond(at)
                .map(|t| t
                    .to_zoned_datetime(jiff::tz::TimeZone::system())
                    .strftime("%-d %b")
                    .to_string())
                .unwrap_or_default()
        )
    });
    Ok(BlockView {
        id: id.to_string(),
        note_id,
        note_title: title,
        text: shown.text.clone(),
        version: shown.version,
        current_version,
        edited,
        referenced_by: referenced_by(conn, id)?,
        versions,
        missing: false,
    })
}

fn referenced_by(conn: &Connection, id: &str) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(DISTINCT from_block) FROM note_block_refs WHERE to_block = ?1",
        [id],
        |r| r.get(0),
    )?)
}

/// Blocks whose words contain `q` (the `((` search), newest first.
pub fn search(conn: &Connection, q: &str, limit: usize) -> Result<Vec<serde_json::Value>> {
    let q = q.trim().to_lowercase();
    let lim = i64::try_from(limit.clamp(1, 50)).unwrap_or(10);
    let mut st = conn.prepare(
        "SELECT b.id, coalesce(r.text, b.text, ''), n.title, n.id FROM note_blocks b JOIN notes n ON n.id = b.note_id \
           LEFT JOIN records r ON r.id = b.record_id \
          WHERE coalesce(r.text, b.text, '') <> '' AND (?1 = '' OR instr(lower(coalesce(r.text, b.text, '')), ?1) > 0) \
          ORDER BY b.updated_at DESC LIMIT ?2",
    )?;
    let rows = st.query_map(params![q, lim], |r| {
        let text: String = r.get(1)?;
        Ok(serde_json::json!({
            "id": r.get::<_, String>(0)?, "text": text.chars().take(160).collect::<String>(),
            "note_title": r.get::<_, String>(2)?, "note_id": r.get::<_, String>(3)?,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_have_the_spec_form() {
        let id = new_block_id();
        assert!(is_block_id(&id), "{id}");
        assert_eq!(file_id("blk_a1b2c3d4e5"), "blk-a1b2c3d4e5");
        assert!(!is_block_id("blk_A1B2C3D4E5"));
    }

    #[test]
    fn markdown_reads_lists_paragraphs_ids_and_refs() {
        let md = "Intro line\n\n- one ^blk-aaaaaaaaaa\n  - child [[Plan#^blk-bbbbbbbbbb]]\n    more of child\n- two\n  id:: blk-cccccccccc\n\t- tab child\n";
        let p = parse_markdown(md);
        assert_eq!(p.len(), 5, "{p:?}");
        assert_eq!(p[0].text, "Intro line");
        assert_eq!(p[1].id.as_deref(), Some("blk_aaaaaaaaaa"));
        assert_eq!(p[2].depth, 1);
        assert_eq!(p[2].text, "child ((blk_bbbbbbbbbb))\nmore of child");
        assert_eq!(p[3].id.as_deref(), Some("blk_cccccccccc"));
        assert_eq!(p[4].depth, 1);
        assert_eq!(
            refs_in("x !((blk_bbbbbbbbbb)) ((blk_aaaaaaaaaa))"),
            vec![
                ("blk_aaaaaaaaaa".to_string(), false),
                ("blk_bbbbbbbbbb".to_string(), true)
            ]
        );
        assert_eq!(
            refs_from_file("see ![[Plan#^blk-bbbbbbbbbb|alias]]"),
            "see !((blk_bbbbbbbbbb))"
        );
    }
}
