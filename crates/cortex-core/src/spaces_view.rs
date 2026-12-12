//! Navigator → Spaces (08 §5.6, 03 §10.1): the spaces with their counts and the row of what is in
//! no space, and what a person does there — make, rename, describe, colour, order and delete a
//! space, decide what an AI may read of it, seal it, and move a conversation, a project or one
//! record into a space. Every decision of a person is marked in `human_overrides`; a move writes
//! the mark the classify step looks for (`object_type` `conversation` / `project` / `record`,
//! `field = 'space'`, 05 §4.2), so a later run never moves it back.

use crate::directions_view::mark;
use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// The twelve data colours of the Default palette in the order they are given out (08 §2.3.1).
pub const PALETTE: [&str; 12] = [
    "#7B5CFF", "#FF4FD8", "#E6E6F0", "#B266FF", "#4CFF9A", "#FF6B9E", "#9A8CFF", "#D23BA8",
    "#C9B8FF", "#FFB3E6", "#E68AFF", "#A3FFD0",
];
/// `spaces.ai_access`.
pub const AI_ACCESS: &[&str] = &["none", "local_only", "all"];

/// Whether a change that lets more AI agents read entries was confirmed by the person with Touch ID
/// in the app (spec 23, D-072). The service decides it from the request's proof; every function
/// that moves entries between spaces takes it, so no door can move them without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// The person confirmed it (or nothing opens).
    Confirmed,
    /// Not confirmed: a move to a more open place is refused.
    Refused,
}

/// How many agents may read a space: 0 none or sealed (or unknown), 1 local only, 2 every approved
/// agent; Unsorted (`None`) is 2.
pub fn space_rank(conn: &Connection, space: Option<&str>) -> Result<u8> {
    let Some(id) = space else { return Ok(2) };
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT ai_access, sealed FROM spaces WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        None | Some((_, 1)) => 0,
        Some((a, _)) => match a.as_str() {
            "none" => 0,
            "local_only" => 1,
            _ => 2,
        },
    })
}

/// The strictest rank of the spaces named (each `None` is Unsorted); 2 for none.
pub fn min_rank<'a>(
    conn: &Connection,
    spaces: impl IntoIterator<Item = Option<&'a str>>,
) -> Result<u8> {
    let mut m = 2;
    for s in spaces {
        m = m.min(space_rank(conn, s)?);
    }
    Ok(m)
}

/// [`move_to`]'s check: the strictest place the moved entries are in now, against where they go
/// (D-072).
fn check_move(
    conn: &Connection,
    object_type: &str,
    object_id: &str,
    space: Option<&str>,
    opening: Opening,
) -> Result<()> {
    let scope = match object_type {
        "record" => "SELECT space_id FROM records WHERE id = ?1",
        "conversation" => {
            "SELECT space_id FROM conversations WHERE id = ?1 \
             UNION ALL SELECT space_id FROM records WHERE conversation_id = ?1"
        }
        "project" => {
            "SELECT space_id FROM projects WHERE id = ?1 \
             UNION ALL SELECT space_id FROM conversations WHERE project_id = ?1 \
             UNION ALL SELECT space_id FROM records WHERE project_id = ?1 \
                OR conversation_id IN (SELECT id FROM conversations WHERE project_id = ?1)"
        }
        other => return Err(Error::Invalid(format!("cannot move a {other}"))),
    };
    let now_in: Vec<Option<String>> = {
        let mut st = conn.prepare(scope)?;
        let rows = st.query_map([object_id], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    check_opening(
        opening,
        min_rank(conn, now_in.iter().map(Option::as_deref))?,
        space_rank(conn, space)?,
        &format!("moving this {object_type}"),
    )?;
    Ok(())
}

/// Refuse a move from places of rank `from` into a place of rank `to` that lets more agents read,
/// unless the person confirmed it.
pub fn check_opening(opening: Opening, from: u8, to: u8, what: &str) -> Result<()> {
    if to > from && opening == Opening::Refused {
        return Err(Error::NeedsConfirmation(format!(
            "{what} would let more AI agents read it"
        )));
    }
    Ok(())
}
/// Longest name of a space.
pub const MAX_NAME: usize = 60;
/// Longest description of a space.
pub const MAX_DESCRIPTION: usize = 500;
/// Start of the message when a name is already used (a conflict, not a wrong argument).
pub const NAME_TAKEN: &str = "name_taken";
/// Start of the message when a change needs the person's explicit yes (08 §5.6 modal).
pub const NEEDS_YES: &str = "needs_confirmation";

/// A space whose content is sensitive by its name (03 §10.1, T-31): it starts as `local_only`, and
/// opening it to every AI asks first.
#[must_use]
pub fn sensitive_name(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case("medical")
}

fn space_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let name: String = r.get(1)?;
    let sealed = r.get::<_, i64>(6)? == 1;
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "sensitive": sensitive_name(&name) || sealed,
        "name": name,
        "slug": r.get::<_, String>(2)?,
        "color": r.get::<_, String>(3)?,
        "icon": r.get::<_, Option<String>>(4)?,
        "ai_access": r.get::<_, String>(5)?,
        "sealed": sealed,
        "description": r.get::<_, Option<String>>(7)?,
        "sort": r.get::<_, i64>(8)?,
        "created_by": r.get::<_, String>(9)?,
        "created_at": r.get::<_, i64>(10)?,
        "records": r.get::<_, i64>(11)?,
        "notes": r.get::<_, i64>(12)?,
    }))
}

const SPACE_COLS: &str = "s.id, s.name, s.slug, s.color, s.icon, s.ai_access, s.sealed, s.description, s.sort, s.created_by,
        s.created_at, coalesce(t.record_count, 0), coalesce(t.note_count, 0)
   FROM spaces s LEFT JOIN space_stats t ON t.space_key = s.id";

/// One space with its counts.
pub fn get(conn: &Connection, id: &str) -> Result<Value> {
    conn.prepare(&format!("SELECT {SPACE_COLS} WHERE s.id = ?1"))?
        .query_row([id], space_row)
        .optional()?
        .ok_or_else(|| Error::NotFound(id.to_string()))
}

/// Every space in the person's order, each with its notes and records, and `unsorted`: what is in
/// no space (there is no such row in `spaces`, 03 §10.1).
pub fn list(conn: &Connection) -> Result<Value> {
    let spaces: Vec<Value> = conn
        .prepare(&format!(
            "SELECT {SPACE_COLS} ORDER BY s.sort, s.created_at, s.id"
        ))?
        .query_map([], space_row)?
        .collect::<rusqlite::Result<_>>()?;
    let unsorted: Option<(i64, i64)> = conn
        .query_row(
            "SELECT record_count, note_count FROM space_stats WHERE space_key = ''",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (records, notes) = unsorted.unwrap_or((0, 0));
    Ok(json!({"spaces": spaces, "unsorted": {"records": records, "notes": notes}}))
}

fn clean_name(conn: &Connection, name: &str, but: Option<&str>) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Error::Invalid("a space needs a name".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(Error::Invalid(format!(
            "name is longer than {MAX_NAME} characters"
        )));
    }
    let taken: Option<String> = conn
        .query_row(
            "SELECT id FROM spaces WHERE name = ?1 COLLATE NOCASE",
            [&name],
            |r| r.get(0),
        )
        .optional()?;
    if taken.is_some_and(|id| Some(id.as_str()) != but) {
        return Err(Error::Invalid(format!(
            "{NAME_TAKEN}: there is already a space called {name}"
        )));
    }
    Ok(name)
}

fn clean_description(text: &str) -> Result<Option<String>> {
    let text = text.trim();
    if text.chars().count() > MAX_DESCRIPTION {
        return Err(Error::Invalid(format!(
            "description is longer than {MAX_DESCRIPTION} characters"
        )));
    }
    Ok((!text.is_empty()).then(|| text.to_string()))
}

fn clean_color(color: &str) -> Result<String> {
    let c = color.trim().to_ascii_uppercase();
    let ok = c.len() == 7 && c.starts_with('#') && c.bytes().skip(1).all(|b| b.is_ascii_hexdigit());
    if ok {
        Ok(c)
    } else {
        Err(Error::Invalid("a colour looks like #7B5CFF".into()))
    }
}

fn clean_access(access: &str) -> Result<&str> {
    if AI_ACCESS.contains(&access) {
        Ok(access)
    } else {
        Err(Error::Invalid(format!("unknown ai_access {access}")))
    }
}

/// `business` from `Business`; a number is added until no other space has it.
fn slug_for(conn: &Connection, name: &str) -> Result<String> {
    let mut base = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.ends_with('-') && !base.is_empty() {
            base.push('-');
        }
    }
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() { "space" } else { base };
    let mut slug = base.to_string();
    let mut n = 1u32;
    loop {
        let used: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM spaces WHERE slug = ?1)",
            [&slug],
            |r| r.get(0),
        )?;
        if !used {
            return Ok(slug);
        }
        n += 1;
        slug = format!("{base}-{n}");
    }
}

/// The first palette colour no space has yet; with more than twelve spaces the colours repeat.
fn next_color(conn: &Connection) -> Result<&'static str> {
    let used: Vec<String> = conn
        .prepare("SELECT color FROM spaces")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(PALETTE
        .iter()
        .find(|c| !used.iter().any(|u| u == *c))
        .copied()
        .unwrap_or(PALETTE[used.len() % PALETTE.len()]))
}

/// A space a person makes ("New space").
#[derive(Debug, Clone, Default)]
pub struct NewSpace {
    /// Name, unique without regard to case.
    pub name: String,
    /// What belongs here (also the keywords of the classify step).
    pub description: Option<String>,
    /// `#RRGGBB`; the next free palette colour when not given.
    pub color: Option<String>,
    /// `none` | `local_only` | `all`; by the name when not given.
    pub ai_access: Option<String>,
}

/// Make a space. It goes to the end of the order; a space called Medical starts as `local_only`.
pub fn create(conn: &Connection, now: i64, new: &NewSpace) -> Result<Value> {
    let name = clean_name(conn, &new.name, None)?;
    let description = match &new.description {
        Some(d) => clean_description(d)?,
        None => None,
    };
    let color = match &new.color {
        Some(c) => clean_color(c)?,
        None => next_color(conn)?.to_string(),
    };
    let access = match &new.ai_access {
        // the rule of 03 §10.1 holds whatever the caller asks for: opening it is a second step
        _ if sensitive_name(&name) => "local_only",
        Some(a) => clean_access(a)?,
        None => "all",
    };
    let id = new_id("spc");
    let slug = slug_for(conn, &name)?;
    conn.execute(
        "INSERT INTO spaces(id, name, slug, color, ai_access, sealed, description, sort, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, (SELECT coalesce(max(sort), 0) + 1 FROM spaces), 'user', ?7)",
        params![id, name, slug, color, access, description, now],
    )?;
    get(conn, &id)
}

/// What a person changes on a space; `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct SpacePatch {
    /// New name.
    pub name: Option<String>,
    /// New description; an empty text removes it.
    pub description: Option<String>,
    /// New colour, `#RRGGBB`.
    pub color: Option<String>,
    /// `none` | `local_only` | `all`.
    pub ai_access: Option<String>,
    /// Seal or unseal the whole space (03 §10.1: the space is a sealed category).
    pub sealed: Option<bool>,
    /// The person said yes to opening a sensitive space to every AI (08 §5.6).
    pub confirmed: bool,
}

/// Change a space. Opening a sensitive space (Medical, or a sealed one) to `all` without
/// `confirmed` is refused with [`NEEDS_YES`]. Each changed field is marked as the person's.
pub fn update(conn: &Connection, now: i64, id: &str, patch: &SpacePatch) -> Result<Value> {
    let found: Option<(String, i64)> = conn
        .query_row("SELECT name, sealed FROM spaces WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let Some((old_name, old_sealed)) = found else {
        return Err(Error::NotFound(id.to_string()));
    };
    if let Some(n) = &patch.name {
        let name = clean_name(conn, n, Some(id))?;
        conn.execute(
            "UPDATE spaces SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        mark(conn, "space", id, "name", Some(&name), now)?;
    }
    if let Some(d) = &patch.description {
        let description = clean_description(d)?;
        conn.execute(
            "UPDATE spaces SET description = ?2 WHERE id = ?1",
            params![id, description],
        )?;
        mark(
            conn,
            "space",
            id,
            "description",
            description.as_deref(),
            now,
        )?;
    }
    if let Some(c) = &patch.color {
        let color = clean_color(c)?;
        conn.execute(
            "UPDATE spaces SET color = ?2 WHERE id = ?1",
            params![id, color],
        )?;
        mark(conn, "space", id, "color", Some(&color), now)?;
    }
    if let Some(sealed) = patch.sealed {
        conn.execute(
            "UPDATE spaces SET sealed = ?2 WHERE id = ?1",
            params![id, sealed],
        )?;
        mark(
            conn,
            "space",
            id,
            "sealed",
            Some(if sealed { "1" } else { "0" }),
            now,
        )?;
    }
    if let Some(a) = &patch.ai_access {
        let access = clean_access(a)?;
        let name = patch.name.as_deref().unwrap_or(&old_name);
        let sealed = patch.sealed.unwrap_or(old_sealed == 1);
        if access == "all" && (sensitive_name(name) || sealed) && !patch.confirmed {
            return Err(Error::Invalid(format!(
                "{NEEDS_YES}: letting any AI read {name} needs your yes"
            )));
        }
        conn.execute(
            "UPDATE spaces SET ai_access = ?2 WHERE id = ?1",
            params![id, access],
        )?;
        mark(conn, "space", id, "ai_access", Some(access), now)?;
    }
    get(conn, id)
}

/// Put the spaces in the order of `ids`; spaces that are not named keep their order after them.
pub fn reorder(conn: &Connection, ids: &[String]) -> Result<Value> {
    let known: Vec<String> = conn
        .prepare("SELECT id FROM spaces ORDER BY sort, created_at, id")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut order: Vec<&String> = Vec::with_capacity(known.len());
    for id in ids {
        if !known.contains(id) {
            return Err(Error::NotFound(id.clone()));
        }
        if !order.contains(&id) {
            order.push(id);
        }
    }
    for id in &known {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    for (i, id) in order.iter().enumerate() {
        conn.execute(
            "UPDATE spaces SET sort = ?2 WHERE id = ?1",
            params![id, i64::try_from(i).unwrap_or(i64::MAX) + 1],
        )?;
    }
    list(conn)
}

/// Delete a space (08 §5.6): its entries become unsorted, nothing is forgotten. Returns how many
/// records and notes were in it.
pub fn delete(conn: &Connection, id: &str) -> Result<Value> {
    let space = get(conn, id)?;
    // explicit, so that the counts of `space_stats` follow through the update triggers
    conn.execute(
        "UPDATE chunks SET space_id = NULL WHERE space_id = ?1",
        [id],
    )?;
    conn.execute(
        "UPDATE records SET space_id = NULL, space_conf = NULL WHERE space_id = ?1",
        [id],
    )?;
    conn.execute("UPDATE notes SET space_id = NULL WHERE space_id = ?1", [id])?;
    conn.execute(
        "UPDATE conversations SET space_id = NULL WHERE space_id = ?1",
        [id],
    )?;
    conn.execute(
        "UPDATE projects SET space_id = NULL WHERE space_id = ?1",
        [id],
    )?;
    // marks that point at the space, and the marks on the space itself
    conn.execute(
        "DELETE FROM human_overrides WHERE (field = 'space' AND value = ?1) OR (object_type = 'space' AND object_id = ?1)",
        [id],
    )?;
    conn.execute("DELETE FROM spaces WHERE id = ?1", [id])?;
    conn.execute("DELETE FROM space_stats WHERE space_key = ?1", [id])?;
    Ok(json!({"deleted": true, "records": space["records"], "notes": space["notes"]}))
}

/// Records of a set that no person placed one by one.
const NOT_PLACED_BY_HAND: &str = "NOT EXISTS (SELECT 1 FROM human_overrides h WHERE h.object_type = 'record' \
     AND h.object_id = records.id AND h.field = 'space') \
   AND NOT EXISTS (SELECT 1 FROM record_annotations a WHERE a.record_id = records.id AND a.field = 'space' \
     AND a.created_by = 'user' AND a.is_current = 1)";

/// Conversations of a project (`?1`) that no person placed.
const FOLLOWS: &str = "project_id = ?1 AND NOT EXISTS (SELECT 1 FROM human_overrides h \
     WHERE h.object_type = 'conversation' AND h.object_id = conversations.id AND h.field = 'space')";

fn mirror_chunks(conn: &Connection, scope: &str, id: &str) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE chunks SET space_id = (SELECT r.space_id FROM records r WHERE r.id = chunks.record_id)
              WHERE record_id IN (SELECT id FROM records WHERE {scope})"
        ),
        [id],
    )?;
    Ok(())
}

/// Move a conversation, a project or one record into a space, or out of every space (`None`,
/// "Leave unsorted"). The object and its current records follow at once (records a person placed
/// one by one stay), and the person's mark is written for the classify step. Returns
/// `{object_type, object_id, space, records}` with the number of records that moved.
pub fn move_to(
    conn: &Connection,
    now: i64,
    object_type: &str,
    object_id: &str,
    space: Option<&str>,
    opening: Opening,
) -> Result<Value> {
    if let Some(s) = space {
        get(conn, s)?;
    }
    check_move(conn, object_type, object_id, space, opening)?;
    let confidence: Option<f64> = space.map(|_| 1.0);
    let moved = match object_type {
        "conversation" => {
            let n = conn.execute(
                "UPDATE conversations SET space_id = ?2 WHERE id = ?1",
                params![object_id, space],
            )?;
            if n == 0 {
                return Err(Error::NotFound(object_id.to_string()));
            }
            let moved = conn.execute(
                &format!(
                    "UPDATE records SET space_id = ?2, space_conf = ?3 WHERE conversation_id = ?1 AND {NOT_PLACED_BY_HAND}"
                ),
                params![object_id, space, confidence],
            )?;
            mirror_chunks(conn, "conversation_id = ?1", object_id)?;
            moved
        }
        "project" => {
            let n = conn.execute(
                "UPDATE projects SET space_id = ?2 WHERE id = ?1",
                params![object_id, space],
            )?;
            if n == 0 {
                return Err(Error::NotFound(object_id.to_string()));
            }
            // conversations of the project follow unless a person placed them
            conn.execute(
                &format!("UPDATE conversations SET space_id = ?2 WHERE {FOLLOWS}"),
                params![object_id, space],
            )?;
            let scope = format!(
                "(project_id = ?1 OR conversation_id IN (SELECT id FROM conversations WHERE {FOLLOWS})) \
                 AND (conversation_id IS NULL OR NOT EXISTS (SELECT 1 FROM human_overrides h \
                   WHERE h.object_type = 'conversation' AND h.object_id = records.conversation_id AND h.field = 'space'))"
            );
            let moved = conn.execute(
                &format!(
                    "UPDATE records SET space_id = ?2, space_conf = ?3 WHERE {scope} AND {NOT_PLACED_BY_HAND}"
                ),
                params![object_id, space, confidence],
            )?;
            mirror_chunks(conn, &scope, object_id)?;
            moved
        }
        "record" => {
            let n = conn.execute(
                "UPDATE records SET space_id = ?2, space_conf = ?3 WHERE id = ?1",
                params![object_id, space, confidence],
            )?;
            if n == 0 {
                return Err(Error::NotFound(object_id.to_string()));
            }
            mirror_chunks(conn, "id = ?1", object_id)?;
            // the annotation layer keeps who said it; its key is (record, field, moment)
            let last: i64 = conn.query_row(
                "SELECT coalesce(max(created_at), 0) FROM record_annotations WHERE record_id = ?1",
                [object_id],
                |r| r.get(0),
            )?;
            conn.execute(
                "UPDATE record_annotations SET is_current = 0 WHERE record_id = ?1 AND field = 'space' AND is_current = 1",
                [object_id],
            )?;
            conn.execute(
                "INSERT INTO record_annotations(record_id, field, value, confidence, run_id, created_by, created_at, is_current)
                 VALUES (?1, 'space', ?2, ?3, NULL, 'user', ?4, 1)",
                params![object_id, space, confidence, now.max(last + 1)],
            )?;
            n
        }
        other => {
            return Err(Error::Invalid(format!(
                "cannot move a {other}; move a conversation, a project or a record"
            )))
        }
    };
    mark(conn, object_type, object_id, "space", space, now)?;
    Ok(
        json!({"object_type": object_type, "object_id": object_id, "space": space, "records": moved}),
    )
}
