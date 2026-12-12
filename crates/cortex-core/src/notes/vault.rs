//! The Markdown vault (03 §11.7, §22): every system note as a file `Cortex/<Space>/<project>/<slug>.md`
//! with frontmatter, written in one step (temporary file, then rename), and the way back: a file a
//! person changed in Obsidian becomes a version with `author = 'human'`, sealed as `amend`.
//!
//! The vault folder is always given by the caller; nothing here knows a default place. A file is
//! only replaced when it still holds what this module wrote last (`notes.file_hash`): text a person
//! typed is read back first, never overwritten.

use super::store::{self, NoteRow};
use super::text::{body_hash, norm_body};
use crate::clock::{rfc3339_ms, Clock};
use crate::db::Db;
use crate::ledger::Ledger;
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

/// Folder of the system's notes inside the vault (03 §22).
pub const FOLDER: &str = "Cortex";
/// Larger files are not read back (04: 5 MiB).
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// How deep the folder is searched.
const MAX_DEPTH: usize = 8;

/// Setting that holds the vault folder the person chose (an absolute path).
pub const SETTING: &str = "vault.path";

/// The vault folder from the settings; `None`: none chosen (the caller decides on a default, e.g.
/// `vault/` inside the record folder, 03 §2).
pub fn configured(conn: &Connection) -> Result<Option<PathBuf>> {
    Ok(match crate::db::get_setting(conn, SETTING)? {
        Some(serde_json::Value::String(p)) if Path::new(&p).is_absolute() => Some(PathBuf::from(p)),
        _ => None,
    })
}

/// A name as one path part: no separators, no leading dot, nothing a file system trips over.
fn part(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches('.').trim().to_string();
    if clean.is_empty() {
        "Unsorted".to_string()
    } else {
        clean.chars().take(80).collect()
    }
}

/// Where a note's file belongs: `Cortex/<Space>/<project slug>/<slug>.md` (`Unsorted` without a
/// space). A note that already has a file keeps its place.
pub fn relative_path(conn: &Connection, note: &NoteRow) -> Result<String> {
    if let Some(p) = &note.file_path {
        return Ok(p.clone());
    }
    let (space, project): (Option<String>, Option<String>) = conn.query_row(
        "SELECT (SELECT s.name FROM spaces s WHERE s.id = n.space_id), \
                (SELECT p.slug FROM projects p WHERE p.id = n.project_id) FROM notes n WHERE n.id = ?1",
        [&note.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut parts = vec![
        FOLDER.to_string(),
        part(space.as_deref().unwrap_or("Unsorted")),
    ];
    if let Some(p) = project {
        parts.push(part(&p));
    }
    parts.push(format!("{}.md", part(&note.slug)));
    Ok(parts.join("/"))
}

/// The frontmatter of a note's file (03 §22, with `kind` and `cortex_generated` of 05 §12.3).
/// `sources` are the records the note quotes.
pub fn frontmatter(conn: &Connection, note: &NoteRow) -> Result<String> {
    let (space, project): (Option<String>, Option<String>) = conn.query_row(
        "SELECT (SELECT s.slug FROM spaces s WHERE s.id = n.space_id), \
                (SELECT p.slug FROM projects p WHERE p.id = n.project_id) FROM notes n WHERE n.id = ?1",
        [&note.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let sources: Vec<String> = {
        let mut st = conn.prepare_cached(
            "SELECT DISTINCT record_id FROM provenance WHERE object_type = 'note' AND object_id = ?1 ORDER BY record_id",
        )?;
        let rows = st.query_map([&note.id], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut out = String::from("---\n");
    let mut line = |k: &str, v: &str| {
        out.push_str(k);
        out.push_str(": ");
        out.push_str(v);
        out.push('\n');
    };
    line("cortex_id", &note.id);
    line("type", "note");
    if let Some(k) = &note.kind {
        line("kind", k);
    }
    if let Some(s) = &space {
        line("space", s);
    }
    if let Some(p) = &project {
        line("project", p);
    }
    line("created", &rfc3339_ms(note.created_at));
    line("updated", &rfc3339_ms(note.updated_at));
    line("created_by", if note.human { "user" } else { "ai" });
    line("cortex_generated", "true");
    line("sources", &format!("[{}]", sources.join(", ")));
    line("cortex_version", &note.version.to_string());
    out.push_str("---\n");
    Ok(out)
}

/// A file split into its frontmatter (`key: value` lines between `---`) and its body. A file
/// without frontmatter is all body.
#[must_use]
pub fn parse(text: &str) -> (BTreeMap<String, String>, String) {
    let text = cortex_verify::hash::normalize(text);
    let mut fields = BTreeMap::new();
    let Some(rest) = text.strip_prefix("---\n") else {
        return (fields, norm_body(&text));
    };
    let (head, body) = if let Some(at) = rest.find("\n---\n") {
        (&rest[..at], &rest[at + 5..])
    } else if let Some(head) = rest.strip_suffix("\n---") {
        (head, "")
    } else {
        return (fields, norm_body(&text));
    };
    for l in head.lines() {
        if let Some((k, v)) = l.split_once(':') {
            fields.insert(k.trim().to_string(), v.trim().trim_matches('"').to_string());
        }
    }
    (fields, norm_body(body))
}

/// What [`write`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", content = "path", rename_all = "snake_case")]
pub enum Written {
    /// The file was written (path relative to the vault).
    Written(String),
    /// The file already holds this body.
    Unchanged(String),
    /// The note belongs to a person: its file is theirs.
    Human,
    /// The file no longer holds what was written last: someone changed it. It was left alone;
    /// [`sync_back`] reads it.
    EditedOutside(String),
}

fn inside(vault: &Path, rel: &str) -> Result<PathBuf> {
    let rel_path = Path::new(rel);
    if rel_path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(Error::Invalid(format!("unsafe vault path {rel}")));
    }
    Ok(vault.join(rel_path))
}

fn read_file(path: &Path) -> Result<Option<String>> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(None);
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Ok(None);
    }
    Ok(Some(cortex_verify::hash::normalize_bytes(&std::fs::read(
        path,
    )?)))
}

fn mtime_ms(path: &Path) -> Option<i64> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?;
    let d = m.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(d.as_millis()).ok()
}

/// Write a note's file: frontmatter, body, one line break at the end; in one step, so a reader
/// never sees half a file. Not done for a note a person owns, and not when the file was changed
/// since it was last written.
pub fn write(conn: &Connection, vault: &Path, note_id: &str) -> Result<Written> {
    let note = store::get(conn, note_id)?.ok_or_else(|| Error::NotFound(note_id.to_string()))?;
    if note.human {
        return Ok(Written::Human);
    }
    let rel = relative_path(conn, &note)?;
    let full = inside(vault, &rel)?;
    let body = norm_body(&note.body_md);
    let hash = body_hash(&body);
    if std::fs::symlink_metadata(&full).is_ok() {
        // a file is there: it must be the one written last
        let on_disk = read_file(&full)?.map(|t| body_hash(&parse(&t).1));
        let ours = note.file_hash.as_deref();
        if on_disk.is_none() || ours.is_none() || on_disk.as_ref().map(<[u8; 32]>::as_slice) != ours
        {
            return Ok(Written::EditedOutside(rel));
        }
        if ours == Some(hash.as_slice()) {
            return Ok(Written::Unchanged(rel));
        }
    }
    let dir = full
        .parent()
        .ok_or_else(|| Error::Invalid(format!("unsafe vault path {rel}")))?;
    std::fs::create_dir_all(dir)?;
    // a link inside the vault must not lead the file out of it
    if !dir.canonicalize()?.starts_with(vault.canonicalize()?) {
        return Err(Error::Invalid(format!("vault path {rel} leaves the vault")));
    }
    let text = format!("{}{body}\n", frontmatter(conn, &note)?);
    let name = full
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("note.md");
    let tmp = dir.join(format!(".{name}.cortex-tmp"));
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
        "UPDATE notes SET file_path = ?2, file_hash = ?3, file_mtime_ms = ?4 WHERE id = ?1",
        params![note_id, rel, hash.as_slice(), mtime_ms(&full)],
    )?;
    Ok(Written::Written(rel))
}

/// What [`sync_back`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    /// Files of notes looked at.
    pub files: u64,
    /// Notes with a new human version.
    pub amended: Vec<String>,
    /// Notes whose file was moved or renamed.
    pub moved: u64,
    /// Files without a known `cortex_id` (left alone).
    pub unknown: u64,
    /// Second files with the id of a note that still has its own file (left alone).
    pub copies: u64,
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let hidden = p
            .file_name()
            .and_then(|n| n.to_str())
            .is_none_or(|n| n.starts_with('.'));
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if hidden || meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk(&p, depth + 1, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(p);
        }
    }
}

/// Read the vault's `Cortex` folder back: a note file whose body is no longer the one written last
/// was changed outside (Obsidian). Its text becomes a human version of the note, sealed as `amend`
/// ([`store::human_edit`]); a moved file keeps its note. Records are never touched.
pub fn sync_back(db: &Db, clock: &dyn Clock, vault: &Path) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    let mut files = Vec::new();
    walk(&vault.join(FOLDER), 0, &mut files);
    for path in files {
        let Some(text) = read_file(&path)? else {
            continue;
        };
        let (fields, body) = parse(&text);
        let Ok(rel) = path.strip_prefix(vault) else {
            continue;
        };
        let rel = rel
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect::<Vec<_>>()
            .join("/");
        let mut w = db.writer();
        let by_id = match fields.get("cortex_id") {
            Some(id) => store::get(&w, id)?,
            None => None,
        };
        let by_path: Option<String> = w
            .query_row("SELECT id FROM notes WHERE file_path = ?1", [&rel], |r| {
                r.get(0)
            })
            .optional()?;
        // the id in the file decides; a file that lost its frontmatter is known by its place
        let note = match (by_id, by_path) {
            (Some(n), _) => n,
            (None, Some(id)) => match store::get(&w, &id)? {
                Some(n) => n,
                None => continue,
            },
            (None, None) => {
                report.unknown += 1;
                continue;
            }
        };
        if note.kind.is_none() || note.target.is_none() {
            // not a system note: the importer of the vault reads it
            report.unknown += 1;
            continue;
        }
        report.files += 1;
        let moved = note.file_path.as_deref() != Some(rel.as_str());
        if moved {
            let old_there = note
                .file_path
                .as_deref()
                .and_then(|p| inside(vault, p).ok())
                .is_some_and(|p| p.is_file());
            if old_there {
                report.copies += 1;
                continue;
            }
        }
        let hash = body_hash(&body);
        let changed = note.file_hash.as_deref() != Some(hash.as_slice());
        if !moved && !changed {
            continue;
        }
        let now = clock.now_ms();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if changed {
            let ledger = Ledger::load(&tx, clock)?;
            if store::human_edit(&tx, &ledger, &note.id, &body, "obsidian", "vault_file", now)?
                .is_some()
            {
                report.amended.push(note.id.clone());
            }
        }
        if moved {
            report.moved += 1;
        }
        tx.execute(
            "UPDATE notes SET file_path = ?2, file_hash = ?3, file_mtime_ms = ?4 WHERE id = ?1",
            params![note.id, rel, hash.as_slice(), mtime_ms(&path)],
        )?;
        tx.commit()?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_and_body_are_told_apart() {
        let (f, body) =
            parse("---\ncortex_id: note_X\nsources: [rec_A, rec_B]\n---\n# Title\n\nText\n");
        assert_eq!(f["cortex_id"], "note_X");
        assert_eq!(f["sources"], "[rec_A, rec_B]");
        assert_eq!(body, "# Title\n\nText");
        // windows line ends, an empty line after the frontmatter
        let (f, body) = parse("---\r\ncortex_id: note_X\r\n---\r\n\r\n# Title\r\n");
        assert_eq!((f.len(), body.as_str()), (1, "# Title"));
        // no frontmatter: all of it is body
        let (f, body) = parse("# Title\n---\nnot frontmatter\n");
        assert!(f.is_empty());
        assert_eq!(body, "# Title\n---\nnot frontmatter");
    }

    #[test]
    fn path_parts_stay_inside_the_vault() {
        assert_eq!(part("Building"), "Building");
        assert_eq!(part("../../etc"), ".. etc");
        assert_eq!(part("a/b\\c"), "a b c");
        assert_eq!(part(".."), "Unsorted");
        assert!(inside(Path::new("/v"), "Cortex/../x.md").is_err());
        assert!(inside(Path::new("/v"), "/abs.md").is_err());
        assert_eq!(
            inside(Path::new("/v"), "Cortex/A/x.md").unwrap(),
            Path::new("/v/Cortex/A/x.md")
        );
    }
}
