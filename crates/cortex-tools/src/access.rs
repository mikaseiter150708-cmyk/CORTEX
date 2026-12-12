//! Space rights of a client (07 §2.2.2, §2.4) and the second check of every output (06: sealed
//! categories never leave the Mac).
//!
//! Rights per space come from `agent_space_permissions` (`read`, `write`, `none`); without a row
//! the default holds: `read` on spaces with `ai_access = all`, `none` on `local_only` and `none`;
//! *Unsorted* (key `''`) is readable and the only place a new client may write. On top of the rows:
//! `ai_access = none` and sealed spaces are never readable over a door, `local_only` only for
//! clients whose locality is `local` in the catalog (spec 23 §3 rule 4). Filtering happens inside the SQL query, so counts and ranks never
//! show what a client may not read.

use crate::clients::Client;
use crate::error::{ToolError, ToolResult};
use rusqlite::Connection;
use std::collections::HashMap;

/// What one client may read and write.
#[derive(Debug, Clone, Default)]
pub struct Access {
    /// Readable space ids.
    pub read: Vec<String>,
    /// Writable space ids.
    pub write: Vec<String>,
    /// Unsorted (no space) readable.
    pub unsorted_read: bool,
    /// Unsorted writable.
    pub unsorted_write: bool,
    /// Every space: id → (name, `ai_access`).
    pub spaces: HashMap<String, (String, String)>,
}

/// A passage of a sealed category in any output (06, 07 §2.4).
pub const WITHHELD: &str = "\u{2039}withheld:sealed\u{203a}";

fn rank(a: &str) -> u8 {
    match a {
        "write" => 2,
        "read" => 1,
        _ => 0,
    }
}

impl Access {
    /// Rights of `client`.
    pub fn load(conn: &Connection, client: &Client) -> ToolResult<Self> {
        let mut rows: HashMap<String, String> = HashMap::new();
        {
            let mut st = conn.prepare_cached(
                "SELECT space_key, access FROM agent_space_permissions WHERE client_id = ?1",
            )?;
            let it = st.query_map([&client.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for x in it {
                let (k, a) = x?;
                rows.insert(k, a);
            }
        }
        let mut a = Self::default();
        let mut st = conn.prepare_cached("SELECT id, name, ai_access, sealed FROM spaces")?;
        let it = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for x in it {
            let (id, name, ai, sealed) = x?;
            let default = if ai == "all" { "read" } else { "none" };
            let mut level = rank(rows.get(&id).map_or(default, String::as_str));
            if ai == "none" || sealed == 1 || (ai == "local_only" && !client.verified_local()) {
                level = 0;
            }
            if level >= 1 {
                a.read.push(id.clone());
            }
            if level >= 2 {
                a.write.push(id.clone());
            }
            a.spaces.insert(id, (name, ai));
        }
        let unsorted = rank(rows.get("").map_or("write", String::as_str));
        a.unsorted_read = unsorted >= 1;
        a.unsorted_write = unsorted >= 2;
        Ok(a)
    }

    fn list(ids: &[String]) -> String {
        ids.iter()
            .filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .map(|i| format!("'{i}'"))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn space_cond(&self, r: &str) -> String {
        let ids = Self::list(&self.read);
        let spaces = if ids.is_empty() {
            "0".to_string()
        } else {
            format!("{r}.space_id IN ({ids})")
        };
        let unsorted = if self.unsorted_read {
            format!(" OR {r}.space_id IS NULL")
        } else {
            String::new()
        };
        format!("({spaces}{unsorted})")
    }

    /// SQL condition for readable records under alias `r` (also leaves out hidden, old versions
    /// and seal-only records, which never go to a model).
    #[must_use]
    pub fn records(&self, r: &str) -> String {
        format!(
            "{} AND {r}.hidden = 0 AND {r}.is_current = 1 AND {r}.ai_excluded = 0",
            self.space_cond(r)
        )
    }

    /// SQL condition for records that exist and are visible but lie in a space this client may not
    /// read (for `hidden.count`, never for titles).
    #[must_use]
    pub fn forbidden_records(&self, r: &str) -> String {
        format!(
            "NOT {} AND {r}.hidden = 0 AND {r}.is_current = 1",
            self.space_cond(r)
        )
    }

    /// SQL condition for derived objects under alias `x` (`space_id` NULL = global).
    #[must_use]
    pub fn derived(&self, x: &str) -> String {
        let ids = Self::list(&self.read);
        if ids.is_empty() {
            format!("{x}.space_id IS NULL")
        } else {
            format!("({x}.space_id IS NULL OR {x}.space_id IN ({ids}))")
        }
    }

    /// SQL condition for objects with `scope` / `scope_id` (preferences, decisions) under `x`.
    #[must_use]
    pub fn derived_scope(&self, x: &str) -> String {
        let ids = Self::list(&self.read);
        let ids = if ids.is_empty() {
            "''".to_string()
        } else {
            ids
        };
        format!(
            "({x}.scope = 'global' OR ({x}.scope = 'space' AND {x}.scope_id IN ({ids})) OR ({x}.scope = 'project' AND \
             COALESCE((SELECT p.space_id FROM projects p WHERE p.id = {x}.scope_id), '') IN ('', {ids})))"
        )
    }

    /// May this client read space `id` (`None` = Unsorted)?
    #[must_use]
    pub fn can_read(&self, id: Option<&str>) -> bool {
        match id {
            None => self.unsorted_read,
            Some(i) => self.read.iter().any(|x| x == i),
        }
    }

    /// May this client write into space `id` (`None` = Unsorted)?
    #[must_use]
    pub fn can_write(&self, id: Option<&str>) -> bool {
        match id {
            None => self.unsorted_write,
            Some(i) => self.write.iter().any(|x| x == i),
        }
    }

    /// May the client write anywhere at all?
    #[must_use]
    pub fn writes_anywhere(&self) -> bool {
        self.unsorted_write || !self.write.is_empty()
    }

    /// Name of a space.
    #[must_use]
    pub fn name(&self, id: Option<&str>) -> Option<String> {
        id.and_then(|i| self.spaces.get(i)).map(|s| s.0.clone())
    }

    /// Resolve a space name or `spc_` id.
    pub fn resolve(&self, name: &str) -> ToolResult<String> {
        if self.spaces.contains_key(name) {
            return Ok(name.to_string());
        }
        self.spaces
            .iter()
            .find(|(_, (n, _))| n.eq_ignore_ascii_case(name))
            .map(|(id, _)| id.clone())
            .ok_or_else(|| ToolError::not_found(name))
    }

    /// Readable space ids among the named ones (a filter never widens the rights). Unknown or
    /// forbidden names drop out; `None` when no filter was given.
    #[must_use]
    pub fn narrowed(&self, names: Option<&[String]>) -> Option<Vec<String>> {
        names.map(|ns| {
            ns.iter()
                .filter_map(|n| self.resolve(n).ok())
                .filter(|id| self.can_read(Some(id)))
                .collect()
        })
    }
}

/// Replace a passage of a sealed category (06 second check).
#[must_use]
pub fn guard_text(text: &str, sealed_category: Option<&str>, withheld: &mut u64) -> String {
    if sealed_category.is_some() {
        *withheld += 1;
        WITHHELD.to_string()
    } else {
        text.to_string()
    }
}
