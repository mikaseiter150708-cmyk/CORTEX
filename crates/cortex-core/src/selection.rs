//! The selection (02 §2.1): one input shape for Studio, Research's narrowing of the own record (and
//! later Canvas pre-fill and Publish). A selection is **resolved** before use into a list of
//! [`ObjectRef`]s, at most [`MAX_REFS`]; above that the most relevant (a search's best hits, else the
//! newest) are kept and the answer says so in the spec's sentence. The resolved list is hashed, so a
//! result can show later exactly what it came from.
//!
//! Resolution is the person's view: hidden entries, "Not mine" conversations, forgotten and old
//! versions never appear (the recall engine's visibility mask, [`crate::recall::mask::Mask`]).
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::format_collect,
    reason = "texts built up from parts, steps of the spec kept in one function, SQL rows as tuples"
)]

use crate::error::{Error, Result};
use crate::recall::mask::Mask;
use rusqlite::types::Value as Sql;
use rusqlite::{params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// Most refs a resolved selection holds (02 §2.1).
pub const MAX_REFS: usize = 5_000;

/// The object types a ref may name (02 §2.1, plus `conversation` for a whole conversation).
pub const REF_TYPES: [&str; 8] = [
    "record",
    "note",
    "entity",
    "lesson",
    "decision",
    "direction",
    "dead_end",
    "conversation",
];

/// One object of the record.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ObjectRef {
    /// `record`, `note`, `entity`, `lesson`, `decision`, `direction`, `dead_end`, `conversation`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its id.
    pub id: String,
}

impl ObjectRef {
    /// A ref.
    #[must_use]
    pub fn new(kind: &str, id: &str) -> Self {
        Self {
            kind: kind.into(),
            id: id.into(),
        }
    }
}

/// The selection (02 §2.1). Field names as in the spec's TypeScript (`folderId`), snake case accepted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Selection {
    /// The members of a folder.
    Folder {
        /// `fld_…`
        #[serde(rename = "folderId", alias = "folder_id")]
        folder_id: String,
    },
    /// The entries and notes of a space.
    Space {
        /// `spc_…`
        #[serde(rename = "spaceId", alias = "space_id")]
        space_id: String,
    },
    /// The entries of a project.
    Project {
        /// `prj_…`
        #[serde(rename = "projectId", alias = "project_id")]
        project_id: String,
    },
    /// Entries of a period: RFC 3339, `from` inclusive, `to` exclusive.
    Period {
        /// Start.
        from: String,
        /// End.
        to: String,
    },
    /// The hits of a search.
    Search {
        /// The words.
        query: String,
        /// Reserved for the search filters (author, dates).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filters: Option<serde_json::Value>,
    },
    /// Explicit objects.
    Ids {
        /// The objects.
        ids: Vec<ObjectRef>,
    },
    /// The rows of a collection.
    Collection {
        /// `col_…`
        #[serde(rename = "collectionId", alias = "collection_id")]
        collection_id: String,
    },
    /// The cards of a canvas board.
    Canvas {
        /// `cnv_…`
        #[serde(rename = "canvasId", alias = "canvas_id")]
        canvas_id: String,
    },
}

/// A resolved selection.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Resolved {
    /// The objects, at most [`MAX_REFS`].
    pub refs: Vec<ObjectRef>,
    /// How many the selection held before the cap.
    pub total: usize,
    /// The spec's sentence when the selection was larger than [`MAX_REFS`].
    pub large: Option<String>,
    /// Hex SHA-256 over the sorted refs (`type:id` lines).
    pub hash: String,
    /// What the selection is, in a few words (`Space "Work"`, `Search "sync server"`).
    pub label: String,
}

fn invalid(m: impl Into<String>) -> Error {
    Error::Invalid(m.into())
}

fn ms(rfc: &str) -> Result<i64> {
    let t: jiff::Timestamp = rfc
        .trim()
        .parse()
        .or_else(|_| {
            // a plain date counts from local midnight in UTC
            format!("{}T00:00:00Z", rfc.trim()).parse()
        })
        .map_err(|_| invalid(format!("{rfc} is not an RFC 3339 time")))?;
    Ok(t.as_millisecond())
}

/// Visible records matching `filter` (`?` placeholders bound from `first`), newest first.
fn records(conn: &Connection, mask: &Mask, filter: &str, first: &[Sql]) -> Result<Vec<ObjectRef>> {
    let (cond, args) = mask.record_sql("r");
    let sql = format!(
        "SELECT r.id FROM records r WHERE r.branch = 'active' AND {filter} AND {cond} \
          ORDER BY r.created_at DESC, r.num DESC LIMIT ?"
    );
    let mut all: Vec<Sql> = first.to_vec();
    all.extend(args);
    all.push(Sql::Integer(i64::try_from(MAX_REFS * 3).unwrap_or(15_000)));
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(params_from_iter(all.iter()), |r| r.get::<_, String>(0))?;
    Ok(rows
        .filter_map(std::result::Result::ok)
        .map(|id| ObjectRef::new("record", &id))
        .collect())
}

fn name_of(conn: &Connection, sql: &str, id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(sql, [id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten())
}

fn exists(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            &format!("SELECT 1 FROM {table} WHERE id = ?1"),
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The table of an object type (for the existence check of explicit refs).
fn table_of(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "record" => "records",
        "note" => "notes",
        "entity" => "entities",
        "lesson" => "lessons",
        "decision" | "direction" | "dead_end" => "directions",
        "conversation" => "conversations",
        _ => return None,
    })
}

/// Resolve a selection for the person (the visibility of `mask`).
pub fn resolve(conn: &Connection, sel: &Selection, mask: &Mask) -> Result<Resolved> {
    let (refs, label): (Vec<ObjectRef>, String) = match sel {
        Selection::Folder { folder_id } => {
            let name = name_of(conn, "SELECT name FROM folders WHERE id = ?1", folder_id)?
                .ok_or_else(|| invalid(format!("no folder {folder_id}")))?;
            let mut st = conn.prepare(
                "SELECT object_type, object_id FROM folder_membership WHERE folder_id = ?1 \
                   AND object_type IN ('record','conversation','note','entity','lesson') \
                 ORDER BY created_at DESC, object_id",
            )?;
            let rows: Vec<(String, String)> = st
                .query_map([folder_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            let mut out = Vec::new();
            for (t, id) in rows {
                if t == "record" {
                    out.extend(records(conn, mask, "r.id = ?", &[Sql::Text(id)])?);
                } else {
                    out.push(ObjectRef::new(&t, &id));
                }
            }
            (out, format!("Folder \u{201c}{name}\u{201d}"))
        }
        Selection::Space { space_id } => {
            let name = name_of(conn, "SELECT name FROM spaces WHERE id = ?1", space_id)?
                .ok_or_else(|| invalid(format!("no space {space_id}")))?;
            let mut out = records(conn, mask, "r.space_id = ?", &[Sql::Text(space_id.clone())])?;
            let mut st = conn
                .prepare("SELECT id FROM notes WHERE space_id = ?1 ORDER BY updated_at DESC, id")?;
            let notes: Vec<String> = st
                .query_map([space_id], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            for n in notes {
                if mask.object_visible(conn, "note", &n, Some(space_id))? {
                    out.push(ObjectRef::new("note", &n));
                }
            }
            (out, format!("Space \u{201c}{name}\u{201d}"))
        }
        Selection::Project { project_id } => {
            let name = name_of(conn, "SELECT name FROM projects WHERE id = ?1", project_id)?
                .ok_or_else(|| invalid(format!("no project {project_id}")))?;
            (
                records(
                    conn,
                    mask,
                    "r.project_id = ?",
                    &[Sql::Text(project_id.clone())],
                )?,
                format!("Project \u{201c}{name}\u{201d}"),
            )
        }
        Selection::Period { from, to } => {
            let (a, b) = (ms(from)?, ms(to)?);
            if b <= a {
                return Err(invalid("the period ends before it starts"));
            }
            (
                records(
                    conn,
                    mask,
                    "r.created_at >= ? AND r.created_at < ?",
                    &[Sql::Integer(a), Sql::Integer(b)],
                )?,
                format!("{} \u{2013} {}", from.trim(), to.trim()),
            )
        }
        Selection::Search { query, .. } => {
            let q = query.trim();
            if q.is_empty() {
                return Err(invalid("a search selection needs words"));
            }
            let fq = crate::search::fts_query(q);
            let (cond, args) = mask.record_sql("r");
            let sql = format!(
                "SELECT r.id FROM fts_records f JOIN records r ON r.num = f.rowid \
                  WHERE fts_records MATCH ? AND r.branch = 'active' AND {cond} \
                  ORDER BY bm25(fts_records) LIMIT ?"
            );
            let mut all = vec![Sql::Text(fq)];
            all.extend(args);
            all.push(Sql::Integer(i64::try_from(MAX_REFS * 3).unwrap_or(15_000)));
            let mut st = conn.prepare(&sql)?;
            let ids: Vec<String> = st
                .query_map(params_from_iter(all.iter()), |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            (
                ids.iter().map(|i| ObjectRef::new("record", i)).collect(),
                format!("Search \u{201c}{q}\u{201d}"),
            )
        }
        Selection::Ids { ids } => {
            if ids.is_empty() {
                return Err(invalid("choose at least one entry"));
            }
            let mut out = Vec::new();
            for r in ids {
                let Some(table) = table_of(&r.kind) else {
                    return Err(invalid(format!(
                        "{} is not something a selection can hold",
                        r.kind
                    )));
                };
                if r.kind == "record" {
                    out.extend(records(conn, mask, "r.id = ?", &[Sql::Text(r.id.clone())])?);
                } else if exists(conn, table, &r.id)? {
                    out.push(r.clone());
                }
            }
            let n = ids.len();
            (
                out,
                if n == 1 {
                    "1 chosen entry".into()
                } else {
                    format!("{n} chosen entries")
                },
            )
        }
        Selection::Canvas { canvas_id } => {
            let name = name_of(conn, "SELECT name FROM canvases WHERE id = ?1", canvas_id)?
                .ok_or_else(|| invalid(format!("no canvas board {canvas_id}")))?;
            let mut st = conn.prepare(
                "SELECT object_type, object_id FROM canvas_cards WHERE canvas_id = ?1 \
                   AND object_type IS NOT NULL AND object_id IS NOT NULL ORDER BY card_key",
            )?;
            let rows: Vec<(String, String)> = st
                .query_map([canvas_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            let mut out = Vec::new();
            for (t, id) in rows {
                if t == "record" {
                    out.extend(records(conn, mask, "r.id = ?", &[Sql::Text(id)])?);
                } else if table_of(&t).is_some() {
                    out.push(ObjectRef::new(&t, &id));
                }
            }
            (out, format!("Board \u{201c}{name}\u{201d}"))
        }
        Selection::Collection { collection_id } => {
            // the saved collection's own query (Collections, 02 §4.5); its rows are entities
            let name = name_of(
                conn,
                "SELECT name FROM collections WHERE id = ?1",
                collection_id,
            )?
            .ok_or_else(|| invalid(format!("no collection {collection_id}")))?;
            let ids = crate::collections::query::run_saved(conn, collection_id, MAX_REFS * 3)?;
            (
                ids.iter().map(|i| ObjectRef::new("entity", i)).collect(),
                format!("Collection \u{201c}{name}\u{201d}"),
            )
        }
    };
    // each object once, in the order found (relevance or newest first)
    let mut seen = HashSet::new();
    let refs: Vec<ObjectRef> = refs
        .into_iter()
        .filter(|r| seen.insert(r.clone()))
        .collect();
    let total = refs.len();
    let large = (total > MAX_REFS).then(|| {
        format!(
            "Selection is large ({} entries). Narrow it or let CORTEX pick the {} most relevant.",
            thousands(total),
            thousands(MAX_REFS)
        )
    });
    let refs: Vec<ObjectRef> = refs.into_iter().take(MAX_REFS).collect();
    Ok(Resolved {
        hash: hash(&refs),
        refs,
        total,
        large,
        label,
    })
}

/// `12,480`.
#[must_use]
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Hex SHA-256 over the sorted `type:id` lines.
#[must_use]
pub fn hash(refs: &[ObjectRef]) -> String {
    let mut lines: Vec<String> = refs
        .iter()
        .map(|r| format!("{}:{}", r.kind, r.id))
        .collect();
    lines.sort_unstable();
    let mut h = Sha256::new();
    for l in lines {
        h.update(l.as_bytes());
        h.update(b"\n");
    }
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_field_names_parse() {
        let s: Selection = serde_json::from_str(r#"{"kind":"folder","folderId":"fld_1"}"#).unwrap();
        assert_eq!(
            s,
            Selection::Folder {
                folder_id: "fld_1".into()
            }
        );
        let s: Selection = serde_json::from_str(
            r#"{"kind":"ids","ids":[{"type":"record","id":"rec_1"},{"type":"note","id":"note_1"}]}"#,
        )
        .unwrap();
        assert!(matches!(s, Selection::Ids { ids } if ids.len() == 2));
        let s: Selection = serde_json::from_str(r#"{"kind":"space","space_id":"spc_1"}"#).unwrap();
        assert!(matches!(s, Selection::Space { .. }));
    }

    #[test]
    fn hash_ignores_order_and_numbers_read_well() {
        let a = vec![ObjectRef::new("record", "a"), ObjectRef::new("note", "b")];
        let b = vec![ObjectRef::new("note", "b"), ObjectRef::new("record", "a")];
        assert_eq!(hash(&a), hash(&b));
        assert_eq!(hash(&a).len(), 64);
        assert_eq!(thousands(12_480), "12,480");
        assert_eq!(thousands(5_000), "5,000");
        assert_eq!(thousands(12), "12");
    }
}
