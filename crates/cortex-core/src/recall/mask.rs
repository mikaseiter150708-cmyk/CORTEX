//! The visibility mask (05 §18.4). An object is visible to a client when all of these hold:
//!
//! - the record is current, not hidden (hidden covers "Not mine", exclusion rules and the owner's
//!   own hiding), not forgotten (a forgotten record is gone from the table); for any client but the
//!   person also not `ai_excluded` (a "seal only" rule, `exclude::AI_READABLE_SQL`);
//! - the client may read its space (`agent_space_permissions`, 07 §2.4; without rows the standard:
//!   every space with `ai_access = all`, and *Unsorted*);
//! - the space's `ai_access` fits where the answer goes (remote → `all`; local → `all | local_only`;
//!   the person → everything);
//! - no sealed category against that destination (remote: any sealed category or sealed space;
//!   local: what the owner sealed, 06 / `llm::payload::SourceRecord::sealed_for`);
//! - with `as_of`: only what CORTEX knew then (`sealed_at ≤ as_of`).
//!
//! The spec's precomputed bitmap is a speed device; here the same conditions are SQL in every
//! channel (07 §2.4: filtering happens **in** the query, so neither counts nor ranks reveal what
//! is not allowed). Derived objects (facts, notes, lessons, …) are visible when their own space is,
//! when none of their evidence records is sealed against the destination, and — if they have
//! evidence — at least one evidence record is visible.

use super::{Destination, RecallRequest};
use crate::error::Result;
use rusqlite::types::Value as Sql;
use rusqlite::{params_from_iter, Connection, OptionalExtension};
use std::collections::{BTreeSet, HashMap};

/// How sealed categories are treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealRule {
    /// The person sees everything.
    None,
    /// A local model: nothing the owner sealed (`user_sealed`, sealed spaces).
    OwnerSealed,
    /// A cloud model: no sealed category at all.
    Any,
}

/// The mask of one request.
#[derive(Debug, Clone)]
pub struct Mask {
    /// Where the answer goes.
    pub destination: Destination,
    /// The client's agent row, if it has one.
    pub client_id: Option<String>,
    /// Readable space keys (`""` = *Unsorted*); `None` = every space.
    pub allowed: Option<BTreeSet<String>>,
    /// Some space the client may not read exists (for the `hidden` count).
    pub denies_some: bool,
    /// Agents only see AI-readable records.
    pub ai_only: bool,
    /// Sealed categories.
    pub seal: SealRule,
    /// Knowledge cut-off, UTC ms.
    pub as_of: Option<i64>,
    /// Space id → (name, `ai_access`, sealed).
    pub spaces: HashMap<String, (String, String, bool)>,
}

/// Client names that stand for the person (window, terminal, the app's own AI commands).
pub const PERSON_CLIENTS: [&str; 5] = ["app", "ui", "cortex-ui", "cli", "person"];

impl Mask {
    /// The mask of `req.client`, `req.destination`, `req.spaces` and `req.as_of`.
    pub fn load(conn: &Connection, req: &RecallRequest) -> Result<Self> {
        let agent: Option<(String, String)> = conn
            .query_row(
                "SELECT id, locality FROM agent_clients WHERE slug = ?1",
                [&req.client],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let destination = req.destination.unwrap_or_else(|| {
            if PERSON_CLIENTS.contains(&req.client.as_str()) {
                Destination::Ui
            } else if agent.as_ref().is_some_and(|a| a.1 == "local") {
                Destination::Local
            } else {
                Destination::Remote
            }
        });
        let mut spaces: HashMap<String, (String, String, bool)> = HashMap::new();
        {
            let mut st = conn.prepare_cached("SELECT id, name, ai_access, sealed FROM spaces")?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? == 1),
                ))
            })?;
            for row in rows {
                let (id, v) = row?;
                spaces.insert(id, v);
            }
        }
        let seal = match destination {
            Destination::Ui => SealRule::None,
            Destination::Local => SealRule::OwnerSealed,
            Destination::Remote => SealRule::Any,
        };
        // rights per space (07 §2.4)
        let grants: Option<HashMap<String, String>> = match &agent {
            Some((id, _)) if destination != Destination::Ui => {
                let mut st = conn.prepare_cached(
                    "SELECT space_key, access FROM agent_space_permissions WHERE client_id = ?1",
                )?;
                let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                let m: HashMap<String, String> = rows.collect::<std::result::Result<_, _>>()?;
                (!m.is_empty()).then_some(m)
            }
            _ => None,
        };
        let mut keys: Vec<String> = spaces.keys().cloned().collect();
        keys.push(String::new());
        let narrow: Option<BTreeSet<String>> = req.spaces.as_ref().map(|names| {
            names
                .iter()
                .filter_map(|n| {
                    let n = n.trim();
                    if n.eq_ignore_ascii_case("unsorted") || n.is_empty() {
                        return Some(String::new());
                    }
                    spaces
                        .iter()
                        .find(|(id, (name, _, _))| *id == n || name.eq_ignore_ascii_case(n))
                        .map(|(id, _)| id.clone())
                })
                .collect()
        });
        let mut allowed = BTreeSet::new();
        let mut denies_some = false;
        for key in &keys {
            let ok_access = if key.is_empty() {
                true
            } else {
                let (_, access, sealed) = &spaces[key];
                match destination {
                    Destination::Ui => true,
                    Destination::Local => !*sealed && access != "none",
                    Destination::Remote => !*sealed && access == "all",
                }
            };
            let ok_grant = grants
                .as_ref()
                .is_none_or(|g| g.get(key).is_some_and(|a| a == "read" || a == "write"));
            let ok_narrow = narrow.as_ref().is_none_or(|n| n.contains(key));
            if ok_access && ok_grant && ok_narrow {
                allowed.insert(key.clone());
            } else if ok_narrow {
                denies_some = true;
            }
        }
        let allowed = (denies_some || narrow.is_some()).then_some(allowed);
        Ok(Self {
            destination,
            client_id: agent.map(|a| a.0),
            allowed,
            denies_some,
            ai_only: destination != Destination::Ui,
            seal,
            as_of: req.as_of,
            spaces,
        })
    }

    /// May the client read this space (`None` = *Unsorted*)?
    #[must_use]
    pub fn space_ok(&self, space: Option<&str>) -> bool {
        self.allowed
            .as_ref()
            .is_none_or(|a| a.contains(space.unwrap_or_default()))
    }

    /// Is this sealed category (or a sealed space) withheld from the destination?
    #[must_use]
    pub fn sealed_out(&self, category: Option<&str>, space: Option<&str>) -> bool {
        let space_sealed = space.and_then(|s| self.spaces.get(s)).is_some_and(|s| s.2);
        match self.seal {
            SealRule::None => false,
            SealRule::OwnerSealed => space_sealed || category == Some("user_sealed"),
            SealRule::Any => space_sealed || category.is_some(),
        }
    }

    /// The conditions on a record aliased `a`, without the space rights (see [`Mask::record_sql`]).
    fn base_sql(&self, a: &str, args: &mut Vec<Sql>) -> String {
        let mut s = format!("{a}.is_current = 1 AND {a}.hidden = 0");
        if self.ai_only {
            s.push_str(&format!(" AND {a}.ai_excluded = 0"));
        }
        match self.seal {
            SealRule::None => {}
            SealRule::OwnerSealed => s.push_str(&format!(
                " AND coalesce({a}.sealed_category, '') <> 'user_sealed' AND NOT EXISTS (SELECT 1 FROM sealed_markers m \
                   WHERE m.object_type = 'record' AND m.object_id = {a}.id AND m.category = 'user_sealed')"
            )),
            SealRule::Any => s.push_str(&format!(
                " AND {a}.sealed_category IS NULL AND NOT EXISTS (SELECT 1 FROM sealed_markers m \
                   WHERE m.object_type = 'record' AND m.object_id = {a}.id)"
            )),
        }
        if let Some(t) = self.as_of {
            s.push_str(&format!(" AND {a}.sealed_at <= ?"));
            args.push(Sql::Integer(t));
        }
        s
    }

    fn space_sql(&self, a: &str, allowed: bool, args: &mut Vec<Sql>) -> String {
        let Some(set) = &self.allowed else {
            return if allowed {
                String::new()
            } else {
                " AND 0".into()
            };
        };
        if set.is_empty() {
            return if allowed {
                " AND 0".into()
            } else {
                String::new()
            };
        }
        let marks = vec!["?"; set.len()].join(", ");
        args.extend(set.iter().map(|k| Sql::Text(k.clone())));
        format!(
            " AND coalesce({a}.space_id, '') {}IN ({marks})",
            if allowed { "" } else { "NOT " }
        )
    }

    /// SQL condition (with its arguments, in order) for "this record, aliased `a`, is visible".
    #[must_use]
    pub fn record_sql(&self, a: &str) -> (String, Vec<Sql>) {
        let mut args = Vec::new();
        let mut s = self.base_sql(a, &mut args);
        s.push_str(&self.space_sql(a, true, &mut args));
        (s, args)
    }

    /// SQL condition for "visible except that the client may not read its space" (the `hidden`
    /// count of 07 §2.4). `None` when no space is denied.
    #[must_use]
    pub fn denied_sql(&self, a: &str) -> Option<(String, Vec<Sql>)> {
        if !self.denies_some {
            return None;
        }
        let mut args = Vec::new();
        let mut s = self.base_sql(a, &mut args);
        s.push_str(&self.space_sql(a, false, &mut args));
        Some((s, args))
    }

    /// Is the record `id` visible?
    pub fn record_visible(&self, conn: &Connection, id: &str) -> Result<bool> {
        let (cond, mut args) = self.record_sql("r");
        args.insert(0, Sql::Text(id.to_string()));
        let n: i64 = conn.query_row(
            &format!("SELECT count(*) FROM records r WHERE r.id = ? AND {cond}"),
            params_from_iter(args.iter()),
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// Is a derived object visible? `object_type` as in `provenance` (`fact`, `note`, `lesson`,
    /// `preference`, `decision`, `dead_end`, `direction`); `space` is the object's own space.
    pub fn object_visible(
        &self,
        conn: &Connection,
        object_type: &str,
        id: &str,
        space: Option<&str>,
    ) -> Result<bool> {
        if !self.space_ok(space) || self.sealed_out(None, space) {
            return Ok(false);
        }
        let sealed_obj: i64 = conn.query_row(
            "SELECT count(*) FROM sealed_markers WHERE object_type = ?1 AND object_id = ?2",
            [object_type, id],
            |r| r.get(0),
        )?;
        if sealed_obj > 0 && self.seal != SealRule::None {
            return Ok(false);
        }
        let ev = evidence(conn, object_type, id)?;
        Ok(self.evidence_ok(&ev))
    }

    /// The rule for an object's evidence: nothing sealed against the destination, and — if it has
    /// any — at least one visible record.
    #[must_use]
    pub fn evidence_ok(&self, ev: &[Evidence]) -> bool {
        if ev.is_empty() {
            return true;
        }
        if ev
            .iter()
            .any(|e| self.sealed_out(e.sealed.as_deref(), e.space.as_deref()))
        {
            return false;
        }
        ev.iter().any(|e| {
            e.present
                && !e.hidden
                && (!self.ai_only || !e.ai_excluded)
                && self.space_ok(e.space.as_deref())
                && self.as_of.is_none_or(|t| e.sealed_at <= t)
        })
    }
}

/// What the mask needs of one evidence record of a derived object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// The record still exists and is current.
    pub present: bool,
    /// Hidden (not mine, excluded, by the owner).
    pub hidden: bool,
    /// "Seal only".
    pub ai_excluded: bool,
    /// Its space.
    pub space: Option<String>,
    /// Its sealed category (column or marker).
    pub sealed: Option<String>,
    /// When CORTEX sealed it.
    pub sealed_at: i64,
}

/// The evidence records of a derived object (`provenance`, and the statement evidence of notes).
pub fn evidence(conn: &Connection, object_type: &str, id: &str) -> Result<Vec<Evidence>> {
    let sql = if object_type == "note_statement" {
        "SELECT r.is_current, r.hidden, r.ai_excluded, r.space_id, \
                coalesce(r.sealed_category, (SELECT m.category FROM sealed_markers m WHERE m.object_type = 'record' AND m.object_id = r.id LIMIT 1)), \
                r.sealed_at \
           FROM note_statement_evidence e JOIN records r ON r.id = e.record_id WHERE e.statement_id = ?2 AND ?1 = ?1"
    } else {
        "SELECT r.is_current, r.hidden, r.ai_excluded, r.space_id, \
                coalesce(r.sealed_category, (SELECT m.category FROM sealed_markers m WHERE m.object_type = 'record' AND m.object_id = r.id LIMIT 1)), \
                r.sealed_at \
           FROM provenance p JOIN records r ON r.id = p.record_id WHERE p.object_type = ?1 AND p.object_id = ?2"
    };
    let mut st = conn.prepare_cached(sql)?;
    let rows = st.query_map([object_type, id], |r| {
        Ok(Evidence {
            present: r.get::<_, i64>(0)? == 1,
            hidden: r.get::<_, i64>(1)? == 1,
            ai_excluded: r.get::<_, i64>(2)? == 1,
            space: r.get(3)?,
            sealed: r.get(4)?,
            sealed_at: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
