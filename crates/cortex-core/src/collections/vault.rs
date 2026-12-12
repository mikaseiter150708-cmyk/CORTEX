//! Typed entities in the vault (02 §4.6): each one is a note with frontmatter under
//! `Cortex/Collections/<Plural>/<Name>.md`. When the person changes the frontmatter in Obsidian,
//! [`sync_back`] takes the values over as `source = user`, each sealed like a value set in the app.

use super::types::{self, Field};
use super::values::{self, Who};
use crate::clock::Clock;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::ledger::Ledger;
use crate::notes::text::slug;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The folder of typed entities inside the vault.
pub const FOLDER: &str = "Cortex/Collections";

fn file_of(plural: &str, name: &str) -> String {
    let base = {
        let s = slug(name);
        if s.is_empty() {
            "entity".to_string()
        } else {
            s
        }
    };
    format!("{FOLDER}/{}/{base}.md", slug(plural))
}

fn yaml(s: &str) -> String {
    if s.is_empty()
        || s.contains([':', '#', '"', '\'', '[', ']', '{', '}', ',', '\n'])
        || s.starts_with(['-', '?', '!', '&', '*', '@', '`', ' '])
    {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', " ")
        )
    } else {
        s.to_string()
    }
}

/// The frontmatter value of a field (entity references as `[[Name]]`).
fn front(conn: &Connection, f: &Field, v: &Value) -> Result<String> {
    Ok(match f.field_type.as_str() {
        "entity_ref" => {
            let ids = super::ref_ids(v);
            let names = values::names(conn, &ids)?;
            let links: Vec<String> = ids
                .iter()
                .filter_map(|i| names.get(i))
                .map(|n| format!("\"[[{}]]\"", n.replace('"', "")))
                .collect();
            if f.multiple {
                format!("[{}]", links.join(", "))
            } else {
                links.first().cloned().unwrap_or_default()
            }
        }
        "multi_select" => format!(
            "[{}]",
            v.as_array()
                .map(|a| a
                    .iter()
                    .filter_map(Value::as_str)
                    .map(yaml)
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default()
        ),
        "file" => yaml(v.get("path").and_then(Value::as_str).unwrap_or("")),
        "number" | "rating" | "duration" | "checkbox" => v.to_string(),
        _ => yaml(v.as_str().unwrap_or("")),
    })
}

/// The whole file of an entity.
pub fn render(conn: &Connection, entity_id: &str) -> Result<(String, String)> {
    let (name, type_key) = values::entity(conn, entity_id)?;
    let t = types::get(conn, &type_key)?;
    let cells = values::cells(conn, &[entity_id.to_string()], &t.fields)?;
    let mut out = format!("---\ncortex_id: {entity_id}\ntype: {}\n", yaml(&t.label));
    if let Some(row) = cells.get(entity_id) {
        for f in &t.fields {
            if f.sensitive || f.field_type == "rollup" {
                continue; // an e-mail address stays in the record, not in a file other apps sync
            }
            if let Some(c) = row.get(&f.key).filter(|c| !c.value.is_null()) {
                out.push_str(&format!("{}: {}\n", f.key, front(conn, f, &c.value)?));
            }
        }
    }
    let summary: Option<String> = conn
        .query_row(
            "SELECT summary FROM entities WHERE id = ?1",
            [entity_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let body = t
        .template
        .get("body")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or(summary)
        .unwrap_or_default();
    out.push_str(&format!("---\n# {name}\n\n{body}\n"));
    Ok((file_of(&t.plural, &name), out))
}

/// Write the note of one entity into the vault; returns its path relative to the vault.
pub fn write(conn: &Connection, vault: &Path, entity_id: &str) -> Result<String> {
    let (rel, text) = render(conn, entity_id)?;
    let full = vault.join(&rel);
    let dir = full
        .parent()
        .ok_or_else(|| Error::Invalid(format!("unsafe vault path {rel}")))?;
    std::fs::create_dir_all(dir)?;
    if !dir.canonicalize()?.starts_with(vault.canonicalize()?) {
        return Err(Error::Invalid(format!("{rel} leaves the vault")));
    }
    let tmp = dir.join(".cortex-entity.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    std::fs::rename(&tmp, &full)?;
    Ok(rel)
}

/// A frontmatter value read back for a field.
fn read_value(conn: &Connection, f: &Field, raw: &str) -> Result<Option<Value>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let list = |s: &str| -> Vec<String> {
        s.trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|x| x.trim().trim_matches('"').trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    };
    Ok(Some(match f.field_type.as_str() {
        "entity_ref" => {
            let mut ids = Vec::new();
            for item in list(raw) {
                let name = item.trim_start_matches("[[").trim_end_matches("]]");
                let name = name.split('|').next().unwrap_or(name).trim();
                let id: Option<String> = conn
                    .query_row(
                        "SELECT id FROM entities WHERE name = ?1 COLLATE NOCASE AND status = 'active' \
                           AND (?2 IS NULL OR type = ?2) ORDER BY mention_count DESC LIMIT 1",
                        rusqlite::params![name, f.ref_type],
                        |r| r.get(0),
                    )
                    .optional()?;
                match id {
                    Some(i) => ids.push(json!({ "entity_id": i })),
                    None => return Ok(None), // a name CORTEX does not know: left alone
                }
            }
            if f.multiple {
                json!(ids)
            } else {
                ids.into_iter().next().unwrap_or(Value::Null)
            }
        }
        "multi_select" => json!(list(raw)),
        "number" | "rating" | "duration" => match raw.parse::<f64>() {
            Ok(n) if f.field_type == "number" => json!(n),
            Ok(n) => json!(n as i64),
            Err(_) => json!(raw.trim_matches('"')),
        },
        "checkbox" => json!(matches!(raw, "true" | "yes")),
        _ => json!(raw.trim_matches('"')),
    }))
}

/// What a sync read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    /// Files looked at.
    pub files: usize,
    /// Values taken over from the files.
    pub changed: usize,
    /// Values a file had that did not fit their field (left alone).
    pub skipped: usize,
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        let hidden = p
            .file_name()
            .and_then(|n| n.to_str())
            .is_none_or(|n| n.starts_with('.'));
        if hidden || meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk(&p, depth + 1, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("md") {
            out.push(p);
        }
    }
}

/// Read the frontmatter of the entity notes back (02 §4.6): a value changed outside becomes the
/// person's value (`source = user`, sealed). Unknown keys, unknown names and values that do not fit
/// their field are left alone.
pub fn sync_back(db: &Db, clock: &dyn Clock, vault: &Path) -> Result<SyncReport> {
    let mut files = Vec::new();
    walk(&vault.join(FOLDER), 0, &mut files);
    files.sort();
    let mut report = SyncReport::default();
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.len() > 1_000_000 {
            continue;
        }
        let text = cortex_verify::hash::normalize_bytes(&bytes);
        let (fields, _) = crate::notes::vault::parse(&text);
        let Some(id) = fields.get("cortex_id").filter(|i| i.starts_with("ent_")) else {
            continue;
        };
        report.files += 1;
        let mut w = db.writer();
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Ok((_, type_key)) = values::entity(&tx, id) else {
            continue;
        };
        let ledger = Ledger::load(&tx, clock)?;
        for f in types::fields(&tx, &type_key)? {
            if f.sensitive || f.field_type == "rollup" || !f.storage.eq("eav") {
                continue;
            }
            let Some(raw) = fields.get(&f.key) else {
                continue;
            };
            let Some(v) = read_value(&tx, &f, raw)? else {
                continue;
            };
            match values::set(&tx, &ledger, id, &f.key, &v, None, Who::Person) {
                Ok(r) if r.changed => report.changed += 1,
                Ok(_) => {}
                Err(Error::Invalid(_)) => report.skipped += 1,
                Err(e) => return Err(e),
            }
        }
        tx.commit()?;
    }
    Ok(report)
}
