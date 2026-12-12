//! The write editor (08 §5.14): the person writes notes in zone C. Every save writes the Markdown
//! file (when a vault is chosen) and a sealed `amend` entry; the versions stay readable (HISTORY in
//! the inspector). `[[` suggests notes, `#` suggests tags; `[[Links]]` in the text become links.
//! A file changed outside CORTEX while the editor was open is not overwritten: the save answers
//! `conflict` with both texts ("Show both" / "Keep mine").

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::{AppendRequest, Ledger};
use crate::notes::store::{self as nstore, human_edit};
use crate::notes::text::{body_hash, norm_body, slug};
use crate::notes::vault;
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Write as _;
use std::path::Path;

/// Seal a new note version as `add` (first) or `amend` (later) by the person; returns the seq.
pub fn seal(
    conn: &Connection,
    ledger: &Ledger<'_>,
    note_id: &str,
    title: &str,
    body: &str,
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
            author: "human".into(),
            actor: None,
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

fn unique_slug(conn: &Connection, base: &str) -> Result<String> {
    let base = if base.is_empty() {
        "untitled".to_string()
    } else {
        base.to_string()
    };
    let mut s = base.clone();
    let mut i = 2;
    while conn
        .query_row("SELECT 1 FROM notes WHERE slug = ?1", [&s], |_| Ok(()))
        .optional()?
        .is_some()
    {
        s = format!("{base}-{i}");
        i += 1;
    }
    Ok(s)
}

/// A new note by the person (version 1, sealed `add`). Must run inside `BEGIN IMMEDIATE`.
pub fn create(
    conn: &Connection,
    ledger: &Ledger<'_>,
    title: &str,
    body: &str,
    now: i64,
) -> Result<Value> {
    let title = title.trim();
    let title = if title.is_empty() { "Untitled" } else { title };
    let body = norm_body(body);
    let id = new_id("note");
    let slug = unique_slug(conn, &slug(title))?;
    conn.execute(
        "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by, current_version) \
         VALUES (?1, ?2, ?3, ?4, 'human', ?5, ?5, 'user', 1)",
        params![id, title, slug, body, now],
    )?;
    let seq = seal(conn, ledger, &id, title, &body, None)?;
    conn.execute(
        "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, via, diff_added, \
           diff_removed, ledger_seq, created_at) VALUES (?1, 1, ?2, ?3, ?4, 'human', 'editor', 'editor', ?5, 0, ?6, ?7)",
        params![
            id,
            title,
            body,
            body_hash(&body).as_slice(),
            i64::try_from(body.lines().count()).unwrap_or(0),
            i64::try_from(seq).unwrap_or(0),
            now
        ],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) \
         VALUES ('note', ?1, 'owner', 'human', ?2)",
        params![id, now],
    )?;
    sync_links(conn, &id, &body, now)?;
    Ok(json!({"id": id, "version": 1, "ledger_seq": seq, "slug": slug}))
}

/// `[[Title]]` and `[[Title|shown]]` in a text.
#[must_use]
pub fn wikilinks(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("[[") {
        let after = &rest[i + 2..];
        let Some(j) = after.find("]]") else { break };
        let inner = &after[..j];
        let name = inner.split('|').next().unwrap_or("").trim();
        if !name.is_empty() && !name.contains('\n') && !out.iter().any(|o: &String| o == name) {
            out.push(name.to_string());
        }
        rest = &after[j + 2..];
    }
    out
}

/// The `wikilink` links of a note follow its text: links to notes named in it are made, links to
/// notes no longer named are removed.
pub fn sync_links(conn: &Connection, note_id: &str, body: &str, now: i64) -> Result<u64> {
    let mut targets = Vec::new();
    for name in wikilinks(body) {
        let t: Option<String> = conn
            .query_row(
                "SELECT id FROM notes WHERE title = ?1 COLLATE NOCASE OR slug = ?2 ORDER BY num LIMIT 1",
                params![name, slug(&name)],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(t) = t.filter(|t| t != note_id) {
            targets.push(t);
        }
    }
    let existing: Vec<String> = {
        let mut st = conn.prepare(
            "SELECT to_id FROM links WHERE from_type = 'note' AND from_id = ?1 AND to_type = 'note' AND origin = 'wikilink'",
        )?;
        let rows = st.query_map([note_id], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for gone in existing.iter().filter(|e| !targets.contains(e)) {
        conn.execute(
            "DELETE FROM links WHERE from_type = 'note' AND from_id = ?1 AND to_type = 'note' AND to_id = ?2 AND origin = 'wikilink'",
            params![note_id, gone],
        )?;
    }
    let mut made = 0;
    for t in targets.iter().filter(|t| !existing.contains(t)) {
        made += conn.execute(
            "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, origin, created_at, created_by) \
             VALUES (?1, 'note', ?2, 'note', ?3, 'mentions', 'wikilink', ?4, 'user')",
            params![new_id("link"), note_id, t, now],
        )? as u64;
    }
    Ok(made)
}

/// What a save did.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Saved {
    /// A new version.
    Saved {
        /// Version number.
        version: i64,
        /// Its `amend` entry.
        ledger_seq: u64,
        /// The vault file written (relative path).
        file: Option<String>,
    },
    /// Nothing changed.
    Unchanged {
        /// Current version.
        version: i64,
    },
    /// The note changed since the editor opened it (another save, or the file outside).
    Conflict {
        /// The version stored now.
        version: i64,
        /// The text stored now (or on disk).
        theirs: String,
        /// Where the other text came from: `cortex` or `file`.
        from: String,
    },
}

/// Is the vault file of a note still the one written last? `Some(text)` when it was changed outside.
pub fn changed_outside(
    conn: &Connection,
    vault_dir: &Path,
    note_id: &str,
) -> Result<Option<String>> {
    let note = nstore::get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    let (Some(rel), Some(ours)) = (&note.file_path, &note.file_hash) else {
        return Ok(None);
    };
    let full = vault_dir.join(rel);
    let Ok(bytes) = std::fs::read(&full) else {
        return Ok(None);
    };
    let text = cortex_verify::hash::normalize_bytes(&bytes);
    let body = norm_body(&vault::parse(&text).1);
    Ok((body_hash(&body).as_slice() != ours.as_slice()).then_some(body))
}

/// Write the file of a person's note (frontmatter + body) in one step and remember its hash.
pub fn write_file(conn: &Connection, vault_dir: &Path, note_id: &str) -> Result<String> {
    let note = nstore::get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    let rel = vault::relative_path(conn, &note)?;
    if std::path::Path::new(&rel)
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(Error::Invalid(format!("unsafe vault path {rel}")));
    }
    let full = vault_dir.join(&rel);
    let dir = full
        .parent()
        .ok_or_else(|| Error::Invalid(format!("unsafe vault path {rel}")))?;
    std::fs::create_dir_all(dir)?;
    if !dir.canonicalize()?.starts_with(vault_dir.canonicalize()?) {
        return Err(Error::Invalid(format!("vault path {rel} leaves the vault")));
    }
    let body = norm_body(&note.body_md);
    let text = format!("{}{body}\n", vault::frontmatter(conn, &note)?);
    let tmp = dir.join(".cortex-write.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    if let Err(e) = std::fs::rename(&tmp, &full) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    conn.execute(
        "UPDATE notes SET file_path = ?2, file_hash = ?3 WHERE id = ?1",
        params![note_id, rel, body_hash(&body).as_slice()],
    )?;
    Ok(rel)
}

/// Save the editor's text. `base` is the version the editor opened; when the note moved on since
/// (or its file was changed outside) nothing is written and the other text comes back. `keep_mine`
/// saves over a conflict ("Keep mine"). Must run inside `BEGIN IMMEDIATE`.
#[allow(clippy::too_many_arguments, reason = "the editor's whole state")]
pub fn save(
    conn: &Connection,
    ledger: &Ledger<'_>,
    vault_dir: Option<&Path>,
    note_id: &str,
    title: &str,
    body: &str,
    base: i64,
    keep_mine: bool,
    now: i64,
) -> Result<Saved> {
    let note = nstore::get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    if !keep_mine {
        if note.version != base {
            return Ok(Saved::Conflict {
                version: note.version,
                theirs: note.body_md,
                from: "cortex".into(),
            });
        }
        if let Some(v) = vault_dir {
            if let Some(theirs) = changed_outside(conn, v, note_id)? {
                return Ok(Saved::Conflict {
                    version: note.version,
                    theirs,
                    from: "file".into(),
                });
            }
        }
    }
    let title = title.trim();
    let title_changed = !title.is_empty() && title != note.title;
    let edit = human_edit(conn, ledger, note_id, body, "editor", "editor", now)?;
    let version = match &edit {
        Some(e) => e.version,
        None if title_changed => {
            // only the title: a version of its own, so the history says so
            let seq = seal(
                conn,
                ledger,
                note_id,
                title,
                &norm_body(&note.body_md),
                last_seq(conn, note_id)?,
            )?;
            let v = note.version + 1;
            conn.execute(
                "INSERT INTO note_versions(note_id, version, title, body_md, body_hash, author, actor, via, ledger_seq, created_at) \
                 SELECT note_id, ?2, ?3, body_md, body_hash, 'human', 'editor', 'editor', ?4, ?5 FROM note_versions \
                  WHERE note_id = ?1 AND version = ?6",
                params![note_id, v, title, i64::try_from(seq).unwrap_or(0), now, note.version],
            )?;
            conn.execute(
                "UPDATE notes SET current_version = ?2, updated_at = ?3 WHERE id = ?1",
                params![note_id, v, now],
            )?;
            v
        }
        None => {
            return Ok(Saved::Unchanged {
                version: note.version,
            })
        }
    };
    if title_changed {
        conn.execute(
            "UPDATE notes SET title = ?2 WHERE id = ?1",
            params![note_id, title],
        )?;
        conn.execute(
            "UPDATE note_versions SET title = ?3 WHERE note_id = ?1 AND version = ?2",
            params![note_id, version, title],
        )?;
    }
    sync_links(conn, note_id, body, now)?;
    let file = match vault_dir {
        Some(v) => Some(write_file(conn, v, note_id)?),
        None => None,
    };
    let seq: i64 = conn.query_row(
        "SELECT COALESCE(ledger_seq, 0) FROM note_versions WHERE note_id = ?1 AND version = ?2",
        params![note_id, version],
        |r| r.get(0),
    )?;
    Ok(Saved::Saved {
        version,
        ledger_seq: u64::try_from(seq).unwrap_or(0),
        file,
    })
}

fn last_seq(conn: &Connection, note_id: &str) -> Result<Option<u64>> {
    let s: Option<i64> = conn
        .query_row(
            "SELECT ledger_seq FROM note_versions WHERE note_id = ?1 AND ledger_seq IS NOT NULL ORDER BY version DESC LIMIT 1",
            [note_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(s.and_then(|s| u64::try_from(s).ok()))
}

/// A note as the editor opens it.
pub fn open(conn: &Connection, note_id: &str) -> Result<Value> {
    let note = nstore::get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    let folder: Option<String> = conn
        .query_row(
            "SELECT f.name FROM folder_membership m JOIN folders f ON f.id = m.folder_id \
              WHERE m.object_type = 'note' AND m.object_id = ?1 AND m.is_primary = 1",
            [note_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json!({
        "id": note.id, "title": note.title, "body": note.body_md, "version": note.version,
        "folder": folder, "updated_at": note.updated_at, "human": note.human,
    }))
}

/// The versions of a note, newest first (HISTORY).
pub fn versions(conn: &Connection, note_id: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT version, title, author, COALESCE(actor, ''), via, diff_added, diff_removed, ledger_seq, created_at \
           FROM note_versions WHERE note_id = ?1 ORDER BY version DESC",
    )?;
    let rows = st.query_map([note_id], |r| {
        Ok(json!({
            "version": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?,
            "author": r.get::<_, String>(2)?, "actor": r.get::<_, String>(3)?,
            "via": r.get::<_, String>(4)?, "added": r.get::<_, i64>(5)?,
            "removed": r.get::<_, i64>(6)?, "ledger_seq": r.get::<_, Option<i64>>(7)?,
            "at": r.get::<_, i64>(8)?,
        }))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One version's text.
pub fn version(conn: &Connection, note_id: &str, v: i64) -> Result<Option<Value>> {
    Ok(conn
        .query_row(
            "SELECT title, body_md, author, created_at FROM note_versions WHERE note_id = ?1 AND version = ?2",
            params![note_id, v],
            |r| {
                Ok(json!({"version": v, "title": r.get::<_, String>(0)?, "body": r.get::<_, String>(1)?,
                          "author": r.get::<_, String>(2)?, "at": r.get::<_, i64>(3)?}))
            },
        )
        .optional()?)
}

/// `[[` suggestions: titles that start with the typed text first, then titles that contain it;
/// the person's notes before generated ones, more central ones first.
pub fn link_suggestions(conn: &Connection, typed: &str, limit: usize) -> Result<Vec<Value>> {
    let q = typed.trim().to_lowercase();
    let lim = i64::try_from(limit.clamp(1, 50)).unwrap_or(8);
    // an empty note that was never named ("Untitled", no text) is nothing to link to (critic A, 11);
    // every row says what it is and when it last changed
    let mut st = conn.prepare(
        "SELECT id, title, origin, created_by, updated_at FROM notes \
          WHERE (?1 = '' OR instr(lower(title), ?1) > 0) \
            AND NOT (title = 'Untitled' AND trim(COALESCE(body_md, '')) = '') \
          ORDER BY (instr(lower(title), ?1) = 1) DESC, (created_by = 'user') DESC, hub_score DESC, title \
          LIMIT ?2",
    )?;
    let rows = st.query_map(params![q, lim], |r| {
        Ok(json!({"id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "origin": r.get::<_, String>(2)?,
                  "created_by": r.get::<_, String>(3)?, "updated_at": r.get::<_, i64>(4)?}))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// `#` suggestions from the known tags.
pub fn tag_suggestions(conn: &Connection, typed: &str, limit: usize) -> Result<Vec<String>> {
    let q = typed.trim().trim_start_matches('#').to_lowercase();
    let lim = i64::try_from(limit.clamp(1, 50)).unwrap_or(8);
    let mut st = conn.prepare(
        "SELECT name FROM tags WHERE instr(lower(name), ?1) > 0 ORDER BY (instr(lower(name), ?1) = 1) DESC, name LIMIT ?2",
    )?;
    let rows = st.query_map(params![q, lim], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wikilinks_are_read_once_each() {
        assert_eq!(
            wikilinks("see [[Pricing]] and [[Fly Planes|the game]] and [[Pricing]] [[ ]] [[open"),
            vec!["Pricing".to_string(), "Fly Planes".to_string()]
        );
    }
}
