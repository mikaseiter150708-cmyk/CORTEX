//! Folders nobody has to file into (05 §17.1–§17.4).
//!
//! A folder is derived (`created_by = 'ai'` or `'rules'`) or made by the person (`'user'`). Every
//! conversation — and every single record without a conversation — has at most one main folder
//! (`folder_membership.is_primary`); what has none lies in the **Inbox**, a virtual folder without a
//! row. Folders are flat with an optional parent (two levels at most) and an optional space.
//!
//! - [`cluster`] proposes folders: HDBSCAN over one vector per conversation (§17.2).
//! - [`names`] names them: the two strongest distinguishing words, or a model (§17.3).
//! - [`job`] is J11 `assign_folders`: the running assignment of new conversations and the clustering.
//! - This file is the model and what a person does with it: create, rename, move, file by hand,
//!   merge and undo (§17.4).
//!
//! A folder a person made, renamed, moved or merged ([`is_human`]) is never renamed, dissolved or
//! moved by a run, and a conversation a person filed by hand stays where they put it. Merging copies
//! nothing: the merged folder points to its target with `merged_into`, every query here follows that
//! pointer, and undo sets it back.

pub mod cluster;
pub mod job;
pub mod names;

pub use job::{run_assign_job, Deps};

use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::{json, Value};

/// `jobs.type` of J11.
pub const STEP: &str = "assign_folders";
/// Who derives: the agent name of every run of this module.
pub const AGENT: &str = concat!("cortex.folders@", env!("CARGO_PKG_VERSION"));
/// Priority of J11 in the queue: the band of the derivations (20) plus `10 − rank` of 05 §1.1 (6).
pub const PRIORITY: i64 = 24;
/// `inbox_items.kind` of "12 conversations look related. Name them?".
pub const INBOX_NAME: &str = "folder_name";
/// `inbox_items.kind` of "Same project?".
pub const INBOX_MERGE: &str = "folder_merge";
/// `action_log.command` of a merge.
pub const MERGE_COMMAND: &str = "merge_folders";
/// Deepest nesting: a folder inside a folder.
pub const MAX_DEPTH: usize = 2;

/// A folder as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Folder {
    /// `fld_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Parent folder.
    pub parent_id: Option<String>,
    /// Space.
    pub space_id: Option<String>,
    /// `ai`, `user` or `merge`.
    pub origin: String,
    /// A person gave it its name.
    pub renamed_by_user: bool,
    /// Main members, those of folders merged into it included.
    pub entry_count: i64,
    /// The folder it was merged into.
    pub merged_into: Option<String>,
    /// `ai`, `rules` or `user`.
    pub created_by: String,
    /// The run that made it.
    pub run_id: Option<String>,
    /// A person made, renamed, moved or merged it: no run changes it.
    pub human: bool,
    /// Made (UTC ms).
    pub created_at: i64,
    /// Changed (UTC ms).
    pub updated_at: i64,
}

const HUMAN_SQL: &str = "(f.created_by = 'user' OR f.renamed_by_user = 1 OR EXISTS \
    (SELECT 1 FROM human_overrides h WHERE h.object_type = 'folder' AND h.object_id = f.id))";

/// Every folder with the folder it finally points to (itself when it is not merged).
const ROOTS_CTE: &str = "WITH RECURSIVE chain(id, root, depth) AS ( \
      SELECT id, id, 0 FROM folders WHERE merged_into IS NULL \
      UNION ALL \
      SELECT f.id, c.root, c.depth + 1 FROM folders f JOIN chain c ON f.merged_into = c.id WHERE c.depth < 64)";

fn folder_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: r.get(0)?,
        name: r.get(1)?,
        parent_id: r.get(2)?,
        space_id: r.get(3)?,
        origin: r.get(4)?,
        renamed_by_user: r.get(5)?,
        entry_count: r.get(6)?,
        merged_into: r.get(7)?,
        created_by: r.get(8)?,
        run_id: r.get(9)?,
        human: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

fn select(filter: &str) -> String {
    format!(
        "{ROOTS_CTE} SELECT f.id, f.name, f.parent_id, f.space_id, f.origin, f.renamed_by_user, \
            (SELECT count(*) FROM folder_membership m JOIN chain c ON c.id = m.folder_id \
              WHERE c.root = f.id AND m.is_primary = 1), \
            f.merged_into, f.created_by, f.run_id, {HUMAN_SQL}, f.created_at, f.updated_at \
           FROM folders f {filter}"
    )
}

/// One folder (merged ones too).
pub fn get(conn: &Connection, id: &str) -> Result<Folder> {
    conn.query_row(&select("WHERE f.id = ?1"), [id], folder_row)
        .optional()?
        .ok_or_else(|| Error::NotFound(id.into()))
}

/// The folders of the sidebar: every folder that is not merged into another, by `sort`, then name.
pub fn list(conn: &Connection) -> Result<Vec<Folder>> {
    let mut st = conn.prepare(&select(
        "WHERE f.merged_into IS NULL ORDER BY f.sort, f.name COLLATE NOCASE, f.id",
    ))?;
    let rows = st.query_map([], folder_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The folder a folder finally points to: itself, or the end of its `merged_into` chain.
pub fn resolve(conn: &Connection, id: &str) -> Result<String> {
    conn.query_row(
        &format!("{ROOTS_CTE} SELECT root FROM chain WHERE id = ?1"),
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.into()))
}

/// Did a person make, rename, move or merge this folder?
pub fn is_human(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            &format!("SELECT {HUMAN_SQL} FROM folders f WHERE f.id = ?1"),
            [id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false))
}

fn clean_name(name: &str) -> Result<String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err(Error::Invalid("a folder needs a name".into()));
    }
    Ok(n)
}

fn mark_human(
    conn: &Connection,
    id: &str,
    field: &str,
    value: Option<&str>,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) \
         VALUES ('folder', ?1, ?2, ?3, ?4)",
        params![id, field, value, now],
    )?;
    Ok(())
}

fn check_parent(conn: &Connection, id: Option<&str>, parent: Option<&str>) -> Result<()> {
    let Some(parent) = parent else { return Ok(()) };
    if id == Some(parent) {
        return Err(Error::Invalid("a folder cannot be inside itself".into()));
    }
    let p = get(conn, parent)?;
    if p.parent_id.is_some() || p.merged_into.is_some() {
        return Err(Error::Invalid(format!(
            "folders nest {MAX_DEPTH} levels at most"
        )));
    }
    if let Some(id) = id {
        let children: i64 = conn.query_row(
            "SELECT count(*) FROM folders WHERE parent_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        if children > 0 {
            return Err(Error::Invalid(format!(
                "folders nest {MAX_DEPTH} levels at most"
            )));
        }
    }
    Ok(())
}

/// A folder made by the person. Returns its id.
pub fn create(
    conn: &Connection,
    name: &str,
    parent: Option<&str>,
    space: Option<&str>,
    now: i64,
) -> Result<String> {
    let name = clean_name(name)?;
    check_parent(conn, None, parent)?;
    let id = new_id("fld");
    conn.execute(
        "INSERT INTO folders(id, name, parent_id, space_id, origin, created_by, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, 'user', 'user', ?5, ?5)",
        params![id, name, parent, space, now],
    )?;
    Ok(id)
}

/// A folder made by a run. Returns its id.
pub(crate) fn create_derived(
    conn: &Connection,
    name: &str,
    created_by: &str,
    run_id: &str,
    now: i64,
) -> Result<String> {
    let id = new_id("fld");
    conn.execute(
        "INSERT INTO folders(id, name, origin, created_by, run_id, created_at, updated_at) \
         VALUES (?1, ?2, 'ai', ?3, ?4, ?5, ?5)",
        params![id, name, created_by, run_id, now],
    )?;
    Ok(id)
}

/// The person renames a folder: the name stays through every later run.
pub fn rename(conn: &Connection, id: &str, name: &str, now: i64) -> Result<()> {
    let name = clean_name(name)?;
    let n = conn.execute(
        "UPDATE folders SET name = ?2, renamed_by_user = 1, updated_at = ?3 WHERE id = ?1",
        params![id, name, now],
    )?;
    if n == 0 {
        return Err(Error::NotFound(id.into()));
    }
    mark_human(conn, id, "name", Some(&name), now)
}

/// The person moves a folder under another one (or to the top, `None`) and into a space.
pub fn move_to(
    conn: &Connection,
    id: &str,
    parent: Option<&str>,
    space: Option<&str>,
    now: i64,
) -> Result<()> {
    get(conn, id)?;
    check_parent(conn, Some(id), parent)?;
    conn.execute(
        "UPDATE folders SET parent_id = ?2, space_id = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, parent, space, now],
    )?;
    mark_human(conn, id, "parent", Some(parent.unwrap_or_default()), now)
}

/// Forget the stored centroid of folders whose members a person changed; the next run computes it.
fn drop_centroids(conn: &Connection, folders: &[&str]) -> Result<()> {
    for f in folders {
        let root = resolve(conn, f).unwrap_or_else(|_| (*f).to_string());
        conn.execute(
            "DELETE FROM folder_centroids WHERE folder_id IN (?1, ?2)",
            params![f, root],
        )?;
    }
    Ok(())
}

/// The main folder of an object, merges followed; `None`: it lies in the Inbox.
pub fn folder_of(conn: &Connection, object_type: &str, object_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            &format!(
                "{ROOTS_CTE} SELECT c.root FROM folder_membership m JOIN chain c ON c.id = m.folder_id \
                  WHERE m.object_type = ?1 AND m.object_id = ?2 AND m.is_primary = 1"
            ),
            params![object_type, object_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// The person files an object into a folder, or back into the Inbox (`None`). No run moves it again.
pub fn assign(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    folder: Option<&str>,
    now: i64,
) -> Result<()> {
    let before: Option<String> = conn
        .query_row(
            "SELECT folder_id FROM folder_membership WHERE object_type = ?1 AND object_id = ?2 AND is_primary = 1",
            params![object_type, object_id],
            |r| r.get(0),
        )
        .optional()?;
    let target = folder.map(|f| resolve(conn, f)).transpose()?;
    conn.execute(
        "DELETE FROM folder_membership WHERE object_type = ?1 AND object_id = ?2 AND is_primary = 1",
        params![object_type, object_id],
    )?;
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = ?1 AND object_id = ?2 AND field = 'folder'",
        params![object_type, object_id],
    )?;
    if let Some(target) = &target {
        conn.execute(
            "INSERT OR REPLACE INTO folder_membership(folder_id, object_type, object_id, is_primary, confidence, \
                created_by, created_at) VALUES (?1, ?2, ?3, 1, 1.0, 'user', ?4)",
            params![target, object_type, object_id, now],
        )?;
    }
    // the person's word, also when it is "nowhere": a run leaves the object alone
    conn.execute(
        "INSERT INTO human_overrides(object_type, object_id, field, value, created_at) VALUES (?1, ?2, 'folder', ?3, ?4)",
        params![object_type, object_id, target.as_deref().unwrap_or_default(), now],
    )?;
    let touched: Vec<&str> = before
        .as_deref()
        .into_iter()
        .chain(target.as_deref())
        .collect();
    drop_centroids(conn, &touched)?;
    refresh_counts(conn)
}

/// Keep `folders.entry_count` (the folder's own main members) in step with `folder_membership`.
pub(crate) fn refresh_counts(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE folders SET entry_count = (SELECT count(*) FROM folder_membership m \
            WHERE m.folder_id = folders.id AND m.is_primary = 1) \
          WHERE entry_count <> (SELECT count(*) FROM folder_membership m \
            WHERE m.folder_id = folders.id AND m.is_primary = 1)",
        [],
    )?;
    Ok(())
}

/// One member of a folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Member {
    /// `conversation` or `record`.
    pub object_type: String,
    /// Its id.
    pub object_id: String,
    /// How sure the assignment is (the cosine to the folder's centroid); 1 when a person filed it.
    pub confidence: Option<f64>,
    /// `ai`, `rules` or `user`.
    pub created_by: String,
    /// The folder row it hangs on (differs from the asked folder after a merge).
    pub folder_id: String,
}

/// The main members of a folder, those of folders merged into it included, in the order of their ids.
pub fn members(
    conn: &Connection,
    folder_id: &str,
    limit: usize,
    offset: usize,
) -> Result<Vec<Member>> {
    let mut st = conn.prepare(&format!(
        "{ROOTS_CTE} SELECT m.object_type, m.object_id, m.confidence, m.created_by, m.folder_id \
           FROM folder_membership m JOIN chain c ON c.id = m.folder_id \
          WHERE c.root = ?1 AND m.is_primary = 1 ORDER BY m.object_type, m.object_id LIMIT ?2 OFFSET ?3"
    ))?;
    let rows = st.query_map(
        params![
            folder_id,
            i64::try_from(limit).unwrap_or(i64::MAX),
            i64::try_from(offset).unwrap_or(i64::MAX)
        ],
        |r| {
            Ok(Member {
                object_type: r.get(0)?,
                object_id: r.get(1)?,
                confidence: r.get(2)?,
                created_by: r.get(3)?,
                folder_id: r.get(4)?,
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// What lies in the Inbox folder: conversations an AI may read that have no main folder, newest first.
pub fn unfiled(conn: &Connection, limit: usize, offset: usize) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT c.id FROM conversations c WHERE c.not_mine = 0 \
            AND NOT EXISTS (SELECT 1 FROM folder_membership m WHERE m.object_type = 'conversation' \
                              AND m.object_id = c.id AND m.is_primary = 1) \
            AND EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id AND r.is_current = 1 \
                          AND r.hidden = 0) \
          ORDER BY c.ended_at DESC, c.id LIMIT ?1 OFFSET ?2",
    )?;
    let rows = st.query_map(
        params![
            i64::try_from(limit).unwrap_or(i64::MAX),
            i64::try_from(offset).unwrap_or(i64::MAX)
        ],
        |r| r.get(0),
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// What a merge did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Merged {
    /// The folder that stays.
    pub target: String,
    /// The folder that now points to it.
    pub source: String,
    /// `action_log.id`: hand it to [`undo`].
    pub action_id: String,
}

/// "These two folders are the same project" (§17.4). The folder with more entries stays — or the one
/// the person made, when only one of them is theirs; the other one gets `merged_into`. No membership
/// row is copied or deleted. The step back is written to `action_log`.
pub fn merge(conn: &Connection, a: &str, b: &str, actor: &str, now: i64) -> Result<Merged> {
    let (fa, fb) = (
        get(conn, &resolve(conn, a)?)?,
        get(conn, &resolve(conn, b)?)?,
    );
    if fa.id == fb.id {
        return Err(Error::Invalid("these are the same folder already".into()));
    }
    let a_wins = match (fa.created_by == "user", fb.created_by == "user") {
        (true, false) => true,
        (false, true) => false,
        _ => (fa.entry_count, fb.created_at, &fb.id) >= (fb.entry_count, fa.created_at, &fa.id),
    };
    let (target, source) = if a_wins { (fa, fb) } else { (fb, fa) };
    conn.execute(
        "UPDATE folders SET merged_into = ?2, updated_at = ?3 WHERE id = ?1",
        params![source.id, target.id, now],
    )?;
    mark_human(conn, &source.id, "merged_into", Some(&target.id), now)?;
    mark_human(conn, &target.id, "merge_target", Some(&source.id), now)?;
    drop_centroids(conn, &[&source.id, &target.id])?;
    let action_id = new_id("act");
    conn.execute(
        "INSERT INTO action_log(id, actor, command, params_json, inverse_json, banner_text, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            action_id,
            actor,
            MERGE_COMMAND,
            json!({"a": a, "b": b, "target": target.id, "source": source.id}).to_string(),
            json!({"folder": source.id, "merged_into": null, "updated_at": source.updated_at,
                   "target": target.id})
            .to_string(),
            format!("Merged \u{201c}{}\u{201d} into \u{201c}{}\u{201d}", source.name, target.name),
            now
        ],
    )?;
    Ok(Merged {
        target: target.id,
        source: source.id,
        action_id,
    })
}

/// The newest merge that was not undone, if any ("undo" without saying what).
pub fn last_merge(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM action_log WHERE command = ?1 AND undone_at IS NULL \
              ORDER BY created_at DESC, id DESC LIMIT 1",
            [MERGE_COMMAND],
            |r| r.get(0),
        )
        .optional()?)
}

/// Undo a merge: the pointer is set back, nothing else was ever moved. Returns the folder that is its
/// own again.
pub fn undo(conn: &Connection, action_id: &str, now: i64) -> Result<String> {
    let found: Option<(String, Option<i64>)> = conn
        .query_row(
            "SELECT inverse_json, undone_at FROM action_log WHERE id = ?1 AND command = ?2",
            params![action_id, MERGE_COMMAND],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((inverse, undone)) = found else {
        return Err(Error::NotFound(action_id.into()));
    };
    if undone.is_some() {
        return Err(Error::Invalid(format!("{action_id} was undone already")));
    }
    let inverse: Value = serde_json::from_str(&inverse)?;
    let folder = inverse
        .get("folder")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Invalid("merge without a folder".into()))?;
    let target = inverse.get("target").and_then(Value::as_str);
    conn.execute(
        "UPDATE folders SET merged_into = NULL, updated_at = coalesce(?2, updated_at) WHERE id = ?1",
        params![folder, inverse.get("updated_at").and_then(Value::as_i64)],
    )?;
    conn.execute(
        "DELETE FROM human_overrides WHERE object_type = 'folder' AND \
           ((object_id = ?1 AND field = 'merged_into' AND value IS ?2) \
         OR (object_id = ?2 AND field = 'merge_target' AND value = ?1))",
        params![folder, target],
    )?;
    let touched: Vec<&str> = std::iter::once(folder).chain(target).collect();
    drop_centroids(conn, &touched)?;
    conn.execute(
        "UPDATE action_log SET undone_at = ?2 WHERE id = ?1",
        params![action_id, now],
    )?;
    Ok(folder.to_string())
}

/// The folder rows that make up one folder: the folder it finally points to and everything merged
/// into that one. Queries over `folder_membership` use this list instead of copying rows.
pub fn family(conn: &Connection, id: &str) -> Result<Vec<String>> {
    let root = resolve(conn, id)?;
    let mut st = conn.prepare(&format!(
        "{ROOTS_CTE} SELECT id FROM chain WHERE root = ?1 ORDER BY id"
    ))?;
    let rows = st.query_map([root], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
