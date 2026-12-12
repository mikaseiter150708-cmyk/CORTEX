//! Decks, note types, card notes and cards in the record (15 A2–A3): creating and generating
//! cards, the study queue with its daily limits, answering and undo, bury / suspend / flag /
//! comment, leeches, filtered decks and cram, and the rendered card with its source chip.
//!
//! Rules that hold everywhere here:
//! * a card note made by the AI is inert until accepted — it has no cards before that, and every
//!   queue joins on `accepted_at IS NOT NULL` (15 test 13);
//! * the queue never shows suspended or buried cards; review cards are due when their day has
//!   begun (rollover 04:00, 15 test 7);
//! * every answer writes a `reviews` row with the card as it was (`prior_json`), so `U` restores it
//!   exactly (15 test 14); cram answers are logged as `cram` and change nothing.

use super::fsrs::{Params, Rating};
use super::sched::{seed_of, Algo, CardState, Config, Scheduler, State};
use super::template::{self, Ctx};
use super::{int, invalid, Env};
use crate::ids::new_id;
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How far ahead learning cards are shown (Anki's learn-ahead limit).
pub const LEARN_AHEAD_MS: i64 = 20 * 60_000;

// ---------------------------------------------------------------- decks

/// A deck with today's counts.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Deck {
    /// `dck_…`.
    pub id: String,
    /// Full name (`Uni::Bio::Zellen`).
    pub name: String,
    /// Parent deck.
    pub parent_id: Option<String>,
    /// A filtered deck (saved search).
    pub filtered: bool,
    /// New cards that may still be shown today (the deck and its subdecks).
    pub new_count: i64,
    /// Learning cards due now.
    pub learn_count: i64,
    /// Review cards due today (within the daily limit).
    pub review_count: i64,
    /// Cards in the deck and its subdecks.
    pub total: i64,
}

/// Find a deck by its full name.
pub fn deck_by_name(conn: &Connection, name: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT id FROM decks WHERE name = ?1", [name.trim()], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Create a deck (and its missing parents) by full name; returns the id of the last one. An
/// existing deck is returned as it is.
pub fn create_deck(conn: &Connection, name: &str, now: i64) -> Result<String> {
    let parts: Vec<&str> = name
        .split("::")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(invalid("a deck needs a name"));
    }
    let mut parent: Option<String> = None;
    let mut path = String::new();
    for p in parts {
        if !path.is_empty() {
            path.push_str("::");
        }
        path.push_str(p);
        let id = if let Some(id) = deck_by_name(conn, &path)? {
            id
        } else {
            let id = new_id("dck");
            conn.execute(
                "INSERT INTO decks(id, name, parent_id, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, path, parent, now],
            )?;
            id
        };
        parent = Some(id);
    }
    parent.ok_or_else(|| invalid("a deck needs a name"))
}

/// The deck and every subdeck (`Bio`, `Bio::Zellen`, …).
pub fn deck_tree(conn: &Connection, deck_id: &str) -> Result<Vec<String>> {
    let name: String = conn
        .query_row("SELECT name FROM decks WHERE id = ?1", [deck_id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| Error::NotFound(deck_id.into()))?;
    let mut st = conn.prepare(
        "SELECT id FROM decks WHERE name = ?1 OR substr(name, 1, length(?1) + 2) = ?1 || '::'",
    )?;
    let ids = st
        .query_map([&name], |r| r.get(0))?
        .collect::<std::result::Result<Vec<String>, _>>()?;
    Ok(ids)
}

/// A comma list of quoted ids for `IN (…)` (ids are generated, never user text).
fn id_list(ids: &[String]) -> String {
    ids.iter()
        .map(|i| format!("'{}'", i.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",")
}

/// The options of a deck (its own, else the nearest parent's, else the defaults).
pub fn deck_config(conn: &Connection, deck_id: &str) -> Result<Config> {
    let mut at = Some(deck_id.to_string());
    while let Some(id) = at {
        let row: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT config_json, parent_id FROM decks WHERE id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((cfg, parent)) = row else { break };
        let v: Value = serde_json::from_str(&cfg).unwrap_or(Value::Null);
        if let Some(o) = v.get("options").filter(|o| o.is_object()) {
            return Ok(serde_json::from_value(o.clone()).unwrap_or_default());
        }
        at = parent;
    }
    Ok(Config::default())
}

/// Store the options of a deck.
pub fn set_deck_config(conn: &Connection, deck_id: &str, cfg: &Config) -> Result<()> {
    let mut v = deck_json(conn, deck_id)?;
    v["options"] = serde_json::to_value(cfg)?;
    conn.execute(
        "UPDATE decks SET config_json = ?2 WHERE id = ?1",
        params![deck_id, v.to_string()],
    )?;
    Ok(())
}

fn deck_json(conn: &Connection, deck_id: &str) -> Result<Value> {
    let s: String = conn
        .query_row(
            "SELECT config_json FROM decks WHERE id = ?1",
            [deck_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(deck_id.into()))?;
    let v: Value = serde_json::from_str(&s).unwrap_or_else(|_| json!({}));
    Ok(if v.is_object() { v } else { json!({}) })
}

/// The scheduler of a deck: algorithm, FSRS parameters and retention from `fsrs_params` (its own
/// row, else the nearest parent's), options from the deck.
pub fn scheduler_for(conn: &Connection, deck_id: &str) -> Result<Scheduler> {
    let config = deck_config(conn, deck_id)?;
    let mut at = Some(deck_id.to_string());
    while let Some(id) = at {
        let row: Option<(String, String, f64)> = conn
            .query_row(
                "SELECT scheduler, params_json, desired_retention FROM fsrs_params WHERE deck_id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((algo, p, retention)) = row {
            let w: Vec<f64> = serde_json::from_str(&p).unwrap_or_default();
            return Ok(Scheduler {
                algo: if algo == "sm2" { Algo::Sm2 } else { Algo::Fsrs },
                params: Params::new(&w).unwrap_or_default(),
                retention,
                config,
            });
        }
        at = conn
            .query_row("SELECT parent_id FROM decks WHERE id = ?1", [&id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
    }
    Ok(Scheduler {
        config,
        ..Scheduler::default()
    })
}

/// Choose the scheduler of a deck (FSRS or SM-2), the desired retention (0.70–0.97) and, if
/// given, FSRS weights.
pub fn set_scheduler(
    conn: &Connection,
    deck_id: &str,
    algo: Algo,
    retention: f64,
    weights: Option<&[f64]>,
) -> Result<()> {
    if !(0.7..=0.97).contains(&retention) {
        return Err(invalid("the desired retention lies between 70 % and 97 %"));
    }
    let current = scheduler_for(conn, deck_id)?;
    let w = match weights {
        Some(w) => {
            Params::new(w)
                .ok_or_else(|| invalid("FSRS takes 17, 19 or 21 parameters"))?
                .w
        }
        None => current.params.w,
    };
    conn.execute(
        "INSERT INTO fsrs_params(deck_id, scheduler, params_json, desired_retention)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(deck_id) DO UPDATE SET scheduler = excluded.scheduler,
           params_json = excluded.params_json, desired_retention = excluded.desired_retention",
        params![
            deck_id,
            if algo == Algo::Sm2 { "sm2" } else { "fsrs" },
            serde_json::to_string(&w)?,
            retention
        ],
    )?;
    Ok(())
}

/// Rename a deck (and the names of its subdecks).
pub fn rename_deck(conn: &Connection, deck_id: &str, name: &str) -> Result<()> {
    let old: String = conn
        .query_row("SELECT name FROM decks WHERE id = ?1", [deck_id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| Error::NotFound(deck_id.into()))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(invalid("a deck needs a name"));
    }
    if deck_by_name(conn, name)?.is_some() {
        return Err(invalid(format!("a deck named {name} exists")));
    }
    conn.execute(
        "UPDATE decks SET name = ?2 || substr(name, length(?1) + 1)
         WHERE name = ?1 OR substr(name, 1, length(?1) + 2) = ?1 || '::'",
        params![old, name],
    )?;
    Ok(())
}

/// Delete a deck, its subdecks and their cards.
pub fn delete_deck(conn: &Connection, deck_id: &str) -> Result<usize> {
    let ids = deck_tree(conn, deck_id)?;
    let list = id_list(&ids);
    let n = conn.execute(
        &format!("DELETE FROM card_notes WHERE deck_id IN ({list})"),
        [],
    )?;
    conn.execute(
        &format!("DELETE FROM fsrs_params WHERE deck_id IN ({list})"),
        [],
    )?;
    // children first (parent_id cascades, but be explicit about order)
    conn.execute(&format!("DELETE FROM decks WHERE id IN ({list})"), [])?;
    Ok(n)
}

/// Every deck with today's counts, by name.
pub fn list_decks(conn: &Connection, env: &Env) -> Result<Vec<Deck>> {
    let mut st =
        conn.prepare("SELECT id, name, parent_id, config_json FROM decks ORDER BY name")?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, name, parent_id, cfg) in rows {
        let filtered = filtered_spec_of(&cfg).is_some();
        let c = counts(conn, env, &id)?;
        out.push(Deck {
            id,
            name,
            parent_id,
            filtered,
            new_count: c.new,
            learn_count: c.learn,
            review_count: c.review,
            total: c.total,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- note types

/// A card template.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Tpl {
    /// Name ("Card 1").
    pub name: String,
    /// Question format.
    pub qfmt: String,
    /// Answer format.
    pub afmt: String,
}

/// A note type.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NoteType {
    /// `basic` … or `ntp_…`.
    pub id: String,
    /// Name.
    pub name: String,
    /// Field names.
    pub fields: Vec<String>,
    /// Templates.
    pub templates: Vec<Tpl>,
    /// CSS.
    pub css: String,
    /// `standard`, `cloze` or `image_occlusion`.
    pub kind: String,
}

/// One note type.
pub fn note_type(conn: &Connection, id: &str) -> Result<NoteType> {
    conn.query_row(
        "SELECT id, name, fields_json, templates_json, css, kind FROM note_types WHERE id = ?1",
        [id],
        |r| {
            Ok(NoteType {
                id: r.get(0)?,
                name: r.get(1)?,
                fields: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(),
                templates: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                css: r.get(4)?,
                kind: r.get(5)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.into()))
}

/// Every note type (built-ins first).
pub fn list_note_types(conn: &Connection) -> Result<Vec<NoteType>> {
    let ids: Vec<String> = conn
        .prepare("SELECT id FROM note_types ORDER BY created_at, name")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    ids.iter().map(|i| note_type(conn, i)).collect()
}

/// Find a note type by id or name.
pub fn find_note_type(conn: &Connection, id_or_name: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM note_types WHERE id = ?1 OR name = ?1 ORDER BY created_at LIMIT 1",
            [id_or_name],
            |r| r.get(0),
        )
        .optional()?)
}

/// Create an own note type (fields, templates in Anki syntax, CSS).
pub fn create_note_type(
    conn: &Connection,
    name: &str,
    fields: &[String],
    templates: &[Tpl],
    css: &str,
    kind: &str,
    now: i64,
) -> Result<String> {
    if name.trim().is_empty() || fields.is_empty() || templates.is_empty() {
        return Err(invalid("a note type needs a name, fields and a template"));
    }
    if !matches!(kind, "standard" | "cloze" | "image_occlusion") {
        return Err(invalid("kind is standard, cloze or image_occlusion"));
    }
    let id = new_id("ntp");
    conn.execute(
        "INSERT INTO note_types(id, name, fields_json, templates_json, css, kind, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            name.trim(),
            serde_json::to_string(fields)?,
            serde_json::to_string(templates)?,
            css,
            kind,
            now.max(1)
        ],
    )?;
    Ok(id)
}

// ---------------------------------------------------------------- notes and cards

/// A card note to add.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewNote {
    /// Note type id or name.
    pub note_type: String,
    /// Deck id.
    pub deck_id: String,
    /// Field values in the note type's order.
    pub fields: Vec<String>,
    /// Space separated tags.
    #[serde(default)]
    pub tags: String,
    /// Where it comes from (`note`, `lesson`, `highlight`, `entity`, …) and its id.
    #[serde(default)]
    pub source: Option<(String, String)>,
    /// Evidence quote, verbatim in the source.
    #[serde(default)]
    pub quote: Option<String>,
    /// `user`, `ai` or `import`.
    #[serde(default = "user")]
    pub created_by: String,
}

fn user() -> String {
    "user".into()
}

/// Add a card note. A note by the person or an import is accepted at once and gets its cards; an
/// AI proposal stays inert (no cards) until [`accept`].
pub fn add_note(conn: &Connection, n: &NewNote, now: i64) -> Result<(String, Vec<String>)> {
    let nt_id = find_note_type(conn, &n.note_type)?
        .ok_or_else(|| Error::NotFound(format!("note type {}", n.note_type)))?;
    let nt = note_type(conn, &nt_id)?;
    let mut fields = n.fields.clone();
    fields.resize(nt.fields.len(), String::new());
    if fields
        .iter()
        .all(|f| template::strip_html(f).trim().is_empty())
    {
        return Err(invalid("the note is empty"));
    }
    if !matches!(n.created_by.as_str(), "user" | "ai" | "import") {
        return Err(invalid("created_by is user, ai or import"));
    }
    let id = new_id("cnt");
    let accepted = (n.created_by != "ai").then_some(now);
    let (st, si) = n.source.clone().unzip();
    conn.execute(
        "INSERT INTO card_notes(id, note_type_id, deck_id, fields_json, tags, source_type, source_id,
           quote, created_by, accepted_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            id,
            nt_id,
            n.deck_id,
            serde_json::to_string(&fields)?,
            normalize_tags(&n.tags),
            st,
            si,
            n.quote,
            n.created_by,
            accepted,
            now
        ],
    )?;
    let cards = if accepted.is_some() {
        generate_cards(conn, &id)?
    } else {
        Vec::new()
    };
    Ok((id, cards))
}

/// Tags as Anki keeps them: single spaces, no duplicates.
#[must_use]
pub fn normalize_tags(s: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for t in s.split_whitespace() {
        if !seen.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            seen.push(t);
        }
    }
    seen.join(" ")
}

/// The ordinals a note should have cards for.
pub fn ords_for(nt: &NoteType, fields: &[String]) -> Vec<usize> {
    let cx = ctx_for(nt, fields, "", "", 0, false);
    match nt.kind.as_str() {
        "cloze" | "image_occlusion" => {
            // the numbers of every field a template shows with `cloze:`
            let mut nums = std::collections::BTreeSet::new();
            for (i, f) in nt.fields.iter().enumerate() {
                if nt
                    .templates
                    .iter()
                    .any(|t| t.qfmt.contains(&format!("cloze:{f}}}")))
                {
                    nums.extend(template::cloze_numbers(
                        fields.get(i).map_or("", String::as_str),
                    ));
                }
            }
            nums.into_iter()
                .filter(|n| *n >= 1)
                .map(|n| n - 1)
                .collect()
        }
        _ => nt
            .templates
            .iter()
            .enumerate()
            .filter(|(_, t)| template::question_nonempty(&t.qfmt, &cx))
            .map(|(i, _)| i)
            .collect(),
    }
}

fn ctx_for<'a>(
    nt: &'a NoteType,
    fields: &[String],
    tags: &'a str,
    deck: &'a str,
    ord: usize,
    answer: bool,
) -> Ctx<'a> {
    Ctx {
        fields: nt
            .fields
            .iter()
            .cloned()
            .zip(
                fields
                    .iter()
                    .cloned()
                    .chain(std::iter::repeat(String::new())),
            )
            .collect(),
        tags,
        deck,
        card: nt
            .templates
            .get(if nt.kind == "standard" { ord } else { 0 })
            .map_or("", |t| t.name.as_str()),
        note_type: &nt.name,
        ord,
        answer,
        front: None,
    }
}

/// Make the missing cards of an accepted note; returns the new card ids.
pub fn generate_cards(conn: &Connection, note_id: &str) -> Result<Vec<String>> {
    let (nt_id, fields): (String, String) = conn.query_row(
        "SELECT note_type_id, fields_json FROM card_notes WHERE id = ?1",
        [note_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let nt = note_type(conn, &nt_id)?;
    let fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
    let mut out = Vec::new();
    for ord in ords_for(&nt, &fields) {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM cards WHERE card_note_id = ?1 AND ord = ?2)",
            params![note_id, int(ord)],
            |r| r.get(0),
        )?;
        if !exists {
            let id = new_id("crd");
            conn.execute(
                "INSERT INTO cards(id, card_note_id, ord) VALUES (?1, ?2, ?3)",
                params![id, note_id, int(ord)],
            )?;
            out.push(id);
        }
    }
    Ok(out)
}

/// Change a note's fields and tags; cards for new ordinals appear (old ones keep their history).
pub fn update_note(
    conn: &Connection,
    note_id: &str,
    fields: &[String],
    tags: Option<&str>,
    now: i64,
) -> Result<Vec<String>> {
    let accepted: Option<Option<i64>> = conn
        .query_row(
            "SELECT accepted_at FROM card_notes WHERE id = ?1",
            [note_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(accepted) = accepted else {
        return Err(Error::NotFound(note_id.into()));
    };
    conn.execute(
        "UPDATE card_notes SET fields_json = ?2, tags = COALESCE(?3, tags), updated_at = ?4 WHERE id = ?1",
        params![
            note_id,
            serde_json::to_string(fields)?,
            tags.map(normalize_tags),
            now
        ],
    )?;
    if accepted.is_some() {
        generate_cards(conn, note_id)
    } else {
        Ok(Vec::new())
    }
}

/// Delete a note and its cards.
pub fn delete_note(conn: &Connection, note_id: &str) -> Result<bool> {
    Ok(conn.execute("DELETE FROM card_notes WHERE id = ?1", [note_id])? > 0)
}

/// Accept an AI proposal: it becomes a real note with cards (new, not due before it is studied).
pub fn accept(conn: &Connection, note_id: &str, now: i64) -> Result<Vec<String>> {
    let n = conn.execute(
        "UPDATE card_notes SET accepted_at = ?2, updated_at = ?2
         WHERE id = ?1 AND accepted_at IS NULL AND rejected_at IS NULL",
        params![note_id, now],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("open proposal {note_id}")));
    }
    generate_cards(conn, note_id)
}

/// Discard an AI proposal (kept as a tombstone, so the same evidence is not proposed again).
pub fn reject(conn: &Connection, note_id: &str, now: i64) -> Result<()> {
    let n = conn.execute(
        "UPDATE card_notes SET rejected_at = ?2, updated_at = ?2
         WHERE id = ?1 AND accepted_at IS NULL AND rejected_at IS NULL",
        params![note_id, now],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("open proposal {note_id}")));
    }
    Ok(())
}

/// Merge a duplicate proposal into the note it duplicates: tags and source are added to it, the
/// proposal is closed.
pub fn merge_into(conn: &Connection, note_id: &str, now: i64) -> Result<String> {
    let (target, tags): (Option<String>, String) = conn
        .query_row(
            "SELECT duplicate_of, tags FROM card_notes WHERE id = ?1 AND accepted_at IS NULL AND rejected_at IS NULL",
            [note_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("open proposal {note_id}")))?;
    let target = target.ok_or_else(|| invalid("this proposal duplicates nothing"))?;
    conn.execute(
        "UPDATE card_notes SET tags = trim(tags || ' ' || ?2), updated_at = ?3 WHERE id = ?1",
        params![target, tags, now],
    )?;
    let fixed: String = conn.query_row(
        "SELECT tags FROM card_notes WHERE id = ?1",
        [&target],
        |r| r.get(0),
    )?;
    conn.execute(
        "UPDATE card_notes SET tags = ?2 WHERE id = ?1",
        params![target, normalize_tags(&fixed)],
    )?;
    reject(conn, note_id, now)?;
    Ok(target)
}

// ---------------------------------------------------------------- reading cards

/// One card row with its note.
#[derive(Debug, Clone, Serialize)]
pub struct CardRow {
    /// `crd_…`.
    pub id: String,
    /// `cnt_…`.
    pub note_id: String,
    /// Deck.
    pub deck_id: String,
    /// Ordinal.
    pub ord: i64,
    /// Scheduling fields.
    pub sched: CardState,
    /// Suspended.
    pub suspended: bool,
    /// Buried until.
    pub buried_until: Option<i64>,
    /// Flag 0..7.
    pub flag: i64,
    /// Comment.
    pub comment: Option<String>,
}

const CARD_COLS: &str = "c.id, c.card_note_id, n.deck_id, c.ord, c.state, c.due_at, c.step,
  c.stability, c.difficulty, c.interval_days, c.ease, c.reps, c.lapses, c.last_review_at, c.leech,
  c.suspended, c.buried_until, c.flagged, c.comment";

fn card_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<CardRow> {
    Ok(CardRow {
        id: r.get(0)?,
        note_id: r.get(1)?,
        deck_id: r.get(2)?,
        ord: r.get(3)?,
        sched: CardState {
            state: State::parse(&r.get::<_, String>(4)?),
            due_at: r.get(5)?,
            step: r.get(6)?,
            stability: r.get(7)?,
            difficulty: r.get(8)?,
            interval_days: r.get(9)?,
            ease: r.get(10)?,
            reps: r.get(11)?,
            lapses: r.get(12)?,
            last_review_at: r.get(13)?,
            leech: r.get::<_, i64>(14)? == 1,
        },
        suspended: r.get::<_, i64>(15)? == 1,
        buried_until: r.get(16)?,
        flag: r.get(17)?,
        comment: r.get(18)?,
    })
}

/// One card.
pub fn card(conn: &Connection, id: &str) -> Result<CardRow> {
    conn.query_row(
        &format!(
            "SELECT {CARD_COLS} FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE c.id = ?1"
        ),
        [id],
        card_from_row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.into()))
}

/// Write a card's scheduling fields.
fn save(conn: &Connection, id: &str, s: &CardState) -> Result<()> {
    conn.execute(
        "UPDATE cards SET state = ?2, due_at = ?3, step = ?4, stability = ?5, difficulty = ?6,
           interval_days = ?7, ease = ?8, reps = ?9, lapses = ?10, last_review_at = ?11, leech = ?12
         WHERE id = ?1",
        params![
            id,
            s.state.as_str(),
            s.due_at,
            s.step,
            s.stability,
            s.difficulty,
            s.interval_days,
            s.ease,
            s.reps,
            s.lapses,
            s.last_review_at,
            i64::from(s.leech)
        ],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- the queue

/// Today's counts of a deck tree.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub struct Counts {
    /// New cards still allowed today.
    pub new: i64,
    /// Learning cards due now (with learn-ahead).
    pub learn: i64,
    /// Review cards due today, within the limit.
    pub review: i64,
    /// All cards.
    pub total: i64,
}

/// The `WHERE` of studyable cards of a deck tree (accepted, not suspended, not buried).
fn base_where(list: &str) -> String {
    format!(
        "n.deck_id IN ({list}) AND n.accepted_at IS NOT NULL AND c.suspended = 0
         AND (c.buried_until IS NULL OR c.buried_until <= ?1)"
    )
}

/// Today's counts of a deck and its subdecks, with the daily limits of the deck's options. A
/// filtered deck counts the cards of its search.
pub fn counts(conn: &Connection, env: &Env, deck_id: &str) -> Result<Counts> {
    if let Some(spec) = filtered_spec(conn, deck_id)? {
        let ids = super::search::find_cards(conn, env, &spec.search)?;
        let ids: Vec<String> = ids.into_iter().take(spec.limit).collect();
        let mut c = Counts {
            total: int(ids.len()),
            ..Counts::default()
        };
        for id in &ids {
            let r = card(conn, id)?;
            match r.sched.state {
                State::New => c.new += 1,
                State::Learning | State::Relearning => c.learn += 1,
                State::Review => c.review += 1,
            }
        }
        return Ok(c);
    }
    let ids = deck_tree(conn, deck_id)?;
    let list = id_list(&ids);
    let cfg = deck_config(conn, deck_id)?;
    let w = base_where(&list);
    let one = |sql: String, p: &[&dyn rusqlite::ToSql]| -> Result<i64> {
        Ok(conn.query_row(&sql, p, |r| r.get(0))?)
    };
    let now = env.now;
    let new_all = one(
        format!("SELECT count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE {w} AND c.state = 'new'"),
        &[&now],
    )?;
    let learn = one(
        format!("SELECT count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE {w} AND c.state IN ('learning','relearning') AND c.due_at <= ?2"),
        &[&now, &(now + LEARN_AHEAD_MS)],
    )?;
    let review_all = one(
        format!("SELECT count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE {w} AND c.state = 'review' AND c.due_at < ?2"),
        &[&now, &env.tomorrow_start()],
    )?;
    let total = one(
        format!("SELECT count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE n.deck_id IN ({list}) AND n.accepted_at IS NOT NULL AND ?1 = ?1"),
        &[&now],
    )?;
    let (new_done, review_done) = done_today(conn, env, &list)?;
    Ok(Counts {
        new: new_all.min((cfg.new_per_day - new_done).max(0)),
        learn,
        review: review_all.min((cfg.reviews_per_day - review_done).max(0)),
        total,
    })
}

/// New cards introduced and review cards answered today in a deck tree.
fn done_today(conn: &Connection, env: &Env, list: &str) -> Result<(i64, i64)> {
    let q = |state: &str| -> Result<i64> {
        Ok(conn.query_row(
            &format!(
                "SELECT count(DISTINCT v.card_id) FROM reviews v JOIN cards c ON c.id = v.card_id
                 JOIN card_notes n ON n.id = c.card_note_id
                 WHERE n.deck_id IN ({list}) AND v.kind = 'scheduled' AND v.state_before = ?1 AND v.reviewed_at >= ?2"
            ),
            params![state, env.today_start()],
            |r| r.get(0),
        )?)
    };
    Ok((q("new")?, q("review")?))
}

/// The next card to study in a deck tree: learning cards that are due, then reviews due today,
/// then new cards (each within today's limit). `None` when nothing is due.
pub fn next_card(conn: &Connection, env: &Env, deck_id: &str) -> Result<Option<String>> {
    if let Some(spec) = filtered_spec(conn, deck_id)? {
        // a filtered deck shows the cards of its search; learning cards wait for their step
        let ids = super::search::find_cards(conn, env, &spec.search)?;
        for id in ids.into_iter().take(spec.limit) {
            let r = card(conn, &id)?;
            let waiting = matches!(r.sched.state, State::Learning | State::Relearning)
                && r.sched.due_at.is_some_and(|d| d > env.now + LEARN_AHEAD_MS)
                && spec.reschedule;
            if !waiting && !r.suspended && r.buried_until.is_none_or(|b| b <= env.now) {
                return Ok(Some(id));
            }
        }
        return Ok(None);
    }
    let c = counts(conn, env, deck_id)?;
    let ids = deck_tree(conn, deck_id)?;
    let list = id_list(&ids);
    let w = base_where(&list);
    let pick = |sql: String, p: &[&dyn rusqlite::ToSql]| -> Result<Option<String>> {
        Ok(conn.query_row(&sql, p, |r| r.get(0)).optional()?)
    };
    let now = env.now;
    if let Some(id) = pick(
        format!("SELECT c.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE {w} AND c.state IN ('learning','relearning') AND c.due_at <= ?2 ORDER BY c.due_at, c.id LIMIT 1"),
        &[&now, &(now + LEARN_AHEAD_MS)],
    )? {
        return Ok(Some(id));
    }
    if c.review > 0 {
        if let Some(id) = pick(
            format!("SELECT c.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE {w} AND c.state = 'review' AND c.due_at < ?2 ORDER BY c.due_at, c.id LIMIT 1"),
            &[&now, &env.tomorrow_start()],
        )? {
            return Ok(Some(id));
        }
    }
    if c.new > 0 {
        return pick(
            format!("SELECT c.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE {w} AND c.state = 'new' ORDER BY n.created_at, c.card_note_id, c.ord LIMIT 1"),
            &[&now],
        );
    }
    Ok(None)
}

/// What an answer did.
#[derive(Debug, Clone, Serialize)]
pub struct Answered {
    /// The review row.
    pub review_id: String,
    /// The card afterwards.
    pub card: CardState,
    /// The card is a leech (now or before).
    pub leech: bool,
    /// Suggestion shown when the card just became a leech.
    pub suggestion: Option<String>,
    /// Siblings buried until tomorrow.
    pub buried: Vec<String>,
}

/// Answer a card. `cram`: study without effect on the schedule (logged as `cram`).
pub fn answer(
    conn: &Connection,
    env: &Env,
    card_id: &str,
    rating: Rating,
    duration_ms: Option<i64>,
    cram: bool,
) -> Result<Answered> {
    let row = card(conn, card_id)?;
    let accepted: Option<i64> = conn.query_row(
        "SELECT accepted_at FROM card_notes WHERE id = ?1",
        [&row.note_id],
        |r| r.get(0),
    )?;
    if accepted.is_none() {
        return Err(invalid("a proposal is studied only after it is accepted"));
    }
    let review_id = new_id("rev");
    if cram {
        conn.execute(
            "INSERT INTO reviews(id, card_id, rating, reviewed_at, duration_ms, state_before, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'cram')",
            params![
                review_id,
                card_id,
                rating as i64,
                env.now,
                duration_ms,
                row.sched.state.as_str()
            ],
        )?;
        return Ok(Answered {
            review_id,
            card: row.sched.clone(),
            leech: row.sched.leech,
            suggestion: None,
            buried: Vec::new(),
        });
    }
    let sched = scheduler_for(conn, &row.deck_id)?;
    let a = sched.answer(&row.sched, rating, env.now, &env.days, seed_of(card_id));
    // bury the siblings until tomorrow (new and review siblings, as Anki's default)
    let mut buried = Vec::new();
    if sched.config.bury_siblings {
        let mut st = conn.prepare(
            "SELECT id, buried_until FROM cards WHERE card_note_id = ?1 AND id <> ?2 AND suspended = 0
             AND state IN ('new','review') AND (buried_until IS NULL OR buried_until <= ?3)",
        )?;
        let sib: Vec<(String, Option<i64>)> = st
            .query_map(params![row.note_id, card_id, env.now], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        for (id, before) in sib {
            conn.execute(
                "UPDATE cards SET buried_until = ?2 WHERE id = ?1",
                params![id, env.tomorrow_start()],
            )?;
            buried.push(json!({"id": id, "before": before}));
        }
    }
    let prior = json!({"card": row.sched, "buried": buried});
    conn.execute(
        "INSERT INTO reviews(id, card_id, rating, reviewed_at, elapsed_days, scheduled_days, duration_ms,
           state_before, prior_json, kind)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'scheduled')",
        params![
            review_id,
            card_id,
            rating as i64,
            env.now,
            a.elapsed_days,
            a.next.interval_days.max(a.scheduled_days),
            duration_ms,
            row.sched.state.as_str(),
            prior.to_string()
        ],
    )?;
    save(conn, card_id, &a.next)?;
    let mut suggestion = None;
    if a.became_leech {
        let tags: String = conn.query_row(
            "SELECT tags FROM card_notes WHERE id = ?1",
            [&row.note_id],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE card_notes SET tags = ?2, updated_at = ?3 WHERE id = ?1",
            params![
                row.note_id,
                normalize_tags(&format!("{tags} leech")),
                env.now
            ],
        )?;
        suggestion = Some(leech_text(a.next.lapses));
    }
    Ok(Answered {
        review_id,
        card: a.next.clone(),
        leech: a.next.leech,
        suggestion,
        buried: buried
            .iter()
            .filter_map(|b| b["id"].as_str().map(str::to_string))
            .collect(),
    })
}

/// The rewrite suggestion of a leech (15 A3).
#[must_use]
pub fn leech_text(lapses: i64) -> String {
    format!(
        "You have forgotten this card {lapses} times. Rewrite it: ask for one fact, shorten the answer, or split it into two cards."
    )
}

/// Undo the last answer (`U`): the card gets back exactly what it was, buried siblings come back,
/// the review row goes. Returns the card id, or `None` when there is nothing to undo.
pub fn undo_last(conn: &Connection) -> Result<Option<String>> {
    let last: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT id, card_id, prior_json FROM reviews WHERE kind IN ('scheduled','cram')
             ORDER BY reviewed_at DESC, id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((rid, card_id, prior)) = last else {
        return Ok(None);
    };
    if let Some(p) = prior {
        let v: Value = serde_json::from_str(&p)?;
        let before: CardState = serde_json::from_value(v["card"].clone())?;
        save(conn, &card_id, &before)?;
        if let Some(bs) = v["buried"].as_array() {
            for b in bs {
                conn.execute(
                    "UPDATE cards SET buried_until = ?2 WHERE id = ?1",
                    params![b["id"].as_str().unwrap_or_default(), b["before"].as_i64()],
                )?;
            }
        }
        if !before.leech {
            // the leech tag came with this answer
            let note: String = conn.query_row(
                "SELECT card_note_id FROM cards WHERE id = ?1",
                [&card_id],
                |r| r.get(0),
            )?;
            let still: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM cards WHERE card_note_id = ?1 AND leech = 1)",
                [&note],
                |r| r.get(0),
            )?;
            if !still {
                let tags: String =
                    conn.query_row("SELECT tags FROM card_notes WHERE id = ?1", [&note], |r| {
                        r.get(0)
                    })?;
                let kept: Vec<&str> = tags.split_whitespace().filter(|t| *t != "leech").collect();
                conn.execute(
                    "UPDATE card_notes SET tags = ?2 WHERE id = ?1",
                    params![note, kept.join(" ")],
                )?;
            }
        }
    }
    conn.execute("DELETE FROM reviews WHERE id = ?1", [&rid])?;
    Ok(Some(card_id))
}

/// Bury a card until tomorrow (`-`).
pub fn bury(conn: &Connection, env: &Env, card_id: &str) -> Result<()> {
    touch(
        conn.execute(
            "UPDATE cards SET buried_until = ?2 WHERE id = ?1",
            params![card_id, env.tomorrow_start()],
        )?,
        card_id,
    )
}

/// Suspend or unsuspend a card (`@`).
pub fn suspend(conn: &Connection, card_id: &str, on: bool) -> Result<()> {
    touch(
        conn.execute(
            "UPDATE cards SET suspended = ?2 WHERE id = ?1",
            params![card_id, i64::from(on)],
        )?,
        card_id,
    )
}

/// Flag a card 0..7 (`*` toggles flag 1).
pub fn flag(conn: &Connection, card_id: &str, flag: i64) -> Result<()> {
    if !(0..=7).contains(&flag) {
        return Err(invalid("flags are 0 to 7"));
    }
    touch(
        conn.execute(
            "UPDATE cards SET flagged = ?2 WHERE id = ?1",
            params![card_id, flag],
        )?,
        card_id,
    )
}

/// The person's note on a card.
pub fn set_comment(conn: &Connection, card_id: &str, text: Option<&str>) -> Result<()> {
    touch(
        conn.execute(
            "UPDATE cards SET comment = ?2 WHERE id = ?1",
            params![card_id, text.map(str::trim).filter(|t| !t.is_empty())],
        )?,
        card_id,
    )
}

/// Forget a card: back to new (keeps its history).
pub fn reset(conn: &Connection, card_id: &str) -> Result<()> {
    save(conn, card_id, &CardState::default())
}

fn touch(n: usize, id: &str) -> Result<()> {
    if n == 0 {
        Err(Error::NotFound(id.into()))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------- filtered decks

/// A filtered deck: a saved search shown as a temporary stack.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Filtered {
    /// Anki search (`deck:Bio is:due`).
    pub search: String,
    /// At most this many cards.
    pub limit: usize,
    /// Answers count for the schedule (false = cram: study without effect).
    pub reschedule: bool,
}

fn filtered_spec_of(cfg: &str) -> Option<Filtered> {
    let v: Value = serde_json::from_str(cfg).ok()?;
    serde_json::from_value(v.get("filtered")?.clone()).ok()
}

/// The search of a filtered deck, if it is one.
pub fn filtered_spec(conn: &Connection, deck_id: &str) -> Result<Option<Filtered>> {
    let cfg: Option<String> = conn
        .query_row(
            "SELECT config_json FROM decks WHERE id = ?1",
            [deck_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(cfg.as_deref().and_then(filtered_spec_of))
}

/// Create a filtered deck from a search.
pub fn create_filtered(conn: &Connection, name: &str, spec: &Filtered, now: i64) -> Result<String> {
    if deck_by_name(conn, name)?.is_some() {
        return Err(invalid(format!("a deck named {name} exists")));
    }
    super::search::parse(&spec.search)?;
    let id = create_deck(conn, name, now)?;
    conn.execute(
        "UPDATE decks SET config_json = ?2 WHERE id = ?1",
        params![id, json!({"filtered": spec}).to_string()],
    )?;
    Ok(id)
}

/// The cards a filtered deck shows now.
pub fn filtered_cards(conn: &Connection, env: &Env, deck_id: &str) -> Result<Vec<String>> {
    let spec = filtered_spec(conn, deck_id)?.ok_or_else(|| invalid("not a filtered deck"))?;
    Ok(super::search::find_cards(conn, env, &spec.search)?
        .into_iter()
        .take(spec.limit)
        .collect())
}

// ---------------------------------------------------------------- rendering

/// A card ready for the review screen.
#[derive(Debug, Clone, Serialize)]
pub struct Rendered {
    /// Card id.
    pub card_id: String,
    /// Note id.
    pub note_id: String,
    /// Deck name.
    pub deck: String,
    /// Note type name and kind.
    pub note_type: String,
    /// `standard`, `cloze`, `image_occlusion`.
    pub kind: String,
    /// Question HTML (sanitized, media inline).
    pub question: String,
    /// Answer HTML.
    pub answer: String,
    /// The note type's CSS.
    pub css: String,
    /// `{{type:…}}` expects this answer.
    pub type_answer: Option<String>,
    /// The four next intervals (Again, Hard, Good, Easy).
    pub intervals: [String; 4],
    /// The source chip ("from: Note · Cell biology · 12 Mar 2026").
    pub source: Option<Value>,
    /// Scheduling state.
    pub card: CardState,
    /// Flag, comment, leech.
    pub flag: i64,
    /// Comment.
    pub comment: Option<String>,
    /// Tags.
    pub tags: String,
    /// The note's field names and values (for `E`, edit).
    pub fields: Vec<(String, String)>,
}

/// Render a card for review.
pub fn render(conn: &Connection, env: &Env, card_id: &str) -> Result<Rendered> {
    let row = card(conn, card_id)?;
    let (nt_id, fields, tags, deck, st, si, created_at): (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        i64,
    ) = conn.query_row(
        "SELECT n.note_type_id, n.fields_json, n.tags, d.name, n.source_type, n.source_id, n.created_at
         FROM card_notes n JOIN decks d ON d.id = n.deck_id WHERE n.id = ?1",
        [&row.note_id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        },
    )?;
    let nt = note_type(conn, &nt_id)?;
    let fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
    let ord = usize::try_from(row.ord).unwrap_or(0);
    let tpl = nt
        .templates
        .get(if nt.kind == "standard" { ord } else { 0 })
        .cloned()
        .unwrap_or(Tpl {
            name: String::new(),
            qfmt: String::new(),
            afmt: String::new(),
        });
    let (question, answer) = if nt.kind == "image_occlusion" {
        render_occlusion(&nt, &fields, ord)
    } else {
        let qcx = ctx_for(&nt, &fields, &tags, &deck, ord, false);
        let q = template::render(&tpl.qfmt, &qcx);
        let mut acx = ctx_for(&nt, &fields, &tags, &deck, ord, true);
        acx.front = Some(q.clone());
        (q, template::render(&tpl.afmt, &acx))
    };
    let type_answer = answer
        .find("data-expected=\"")
        .map(|p| &answer[p + 15..])
        .and_then(|s| s.split('"').next())
        .map(str::to_string);
    let sched = scheduler_for(conn, &row.deck_id)?;
    let source = source_chip(conn, st.as_deref(), si.as_deref(), created_at)?;
    Ok(Rendered {
        card_id: row.id.clone(),
        note_id: row.note_id.clone(),
        deck,
        note_type: nt.name.clone(),
        kind: nt.kind.clone(),
        question: super::media::inline(conn, &template::sanitize(&question))?,
        answer: super::media::inline(conn, &template::sanitize(&answer))?,
        css: template::sanitize(&nt.css),
        type_answer,
        intervals: sched.preview(&row.sched, env.now, &env.days, seed_of(&row.id)),
        source,
        card: row.sched,
        flag: row.flag,
        comment: row.comment,
        tags,
        fields: nt
            .fields
            .iter()
            .cloned()
            .zip(
                fields
                    .iter()
                    .cloned()
                    .chain(std::iter::repeat(String::new())),
            )
            .collect(),
    })
}

/// Image Occlusion: the image with the masks of card `ord` as an SVG overlay.
fn render_occlusion(nt: &NoteType, fields: &[String], ord: usize) -> (String, String) {
    let get = |name: &str| {
        nt.fields
            .iter()
            .position(|f| f == name)
            .and_then(|i| fields.get(i))
            .cloned()
            .unwrap_or_default()
    };
    let masks = template::parse_masks(&get("Occlusion"));
    let header = get("Header");
    let head = if header.trim().is_empty() {
        String::new()
    } else {
        format!("<div class=\"io-header\">{header}</div>")
    };
    let side = |answer: bool| {
        format!(
            "{head}<div class=\"io\" data-card=\"{}\">{}{}</div>",
            ord + 1,
            get("Image"),
            template::occlusion_svg(&masks, ord + 1, answer)
        )
    };
    let extra = get("Back Extra");
    let back = if extra.trim().is_empty() {
        side(true)
    } else {
        format!("{}<div class=\"io-extra\">{extra}</div>", side(true))
    };
    (side(false), back)
}

/// The chip under the answer: kind, title and date of the card's source.
pub fn source_chip(
    conn: &Connection,
    kind: Option<&str>,
    id: Option<&str>,
    created_at: i64,
) -> Result<Option<Value>> {
    let (Some(kind), Some(id)) = (kind, id) else {
        return Ok(None);
    };
    let sql = match kind {
        "note" => Some("SELECT title, created_at FROM notes WHERE id = ?1"),
        "lesson" => Some("SELECT title, created_at FROM lessons WHERE id = ?1"),
        "entity" => Some("SELECT name, created_at FROM entities WHERE id = ?1"),
        "highlight" | "record" => Some(
            "SELECT substr(r.text, 1, 60), r.created_at FROM records r WHERE r.id = (
               SELECT record_id FROM highlights WHERE id = ?1 UNION ALL SELECT ?1 LIMIT 1)",
        ),
        "conversation" => {
            Some("SELECT coalesce(title, ''), created_at FROM conversations WHERE id = ?1")
        }
        _ => None,
    };
    let found: Option<(String, i64)> = match sql {
        Some(q) => conn
            .query_row(q, [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .unwrap_or(None),
        None => None,
    };
    let label = match kind {
        "note" => "Note",
        "lesson" => "Lesson",
        "entity" => "Entity",
        "highlight" => "Highlight",
        "conversation" => "Conversation",
        "notebook" => "Notebook",
        "file" => "File",
        _ => "Entry",
    };
    let (title, at) = found.unwrap_or_else(|| (String::new(), created_at));
    Ok(Some(json!({
        "kind": kind, "id": id, "label": label, "title": title, "at": at,
    })))
}
