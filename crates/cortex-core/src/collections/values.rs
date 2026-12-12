//! Field values (02 §4.1, §4.4), bi-temporal like facts: a value holds from `valid_from` to
//! `valid_to` in the world and was known from `recorded_at` until `closed_at`. The table shows the
//! current value; the history shows every one.
//!
//! * The person sets a value: it is sealed as an entry (`add` the first time, `amend` afterwards,
//!   02 §0.2 rule 2), the value before is closed (`valid_to`), the new one is `source = user`.
//! * The AI path suggests a value ([`suggest`]): ≥ 0.8 it is set (`source = ai`), 0.6–0.8 it waits as
//!   a ghost value and an Inbox card, below 0.6 nothing happens; a value of the person is never
//!   replaced, and a rejected value is not suggested again (02 §4.4 rules 1, 2, 5).
//! * An agent through a door only ever suggests (02 §4.7): only the person accepts.
//! * Moving a card on the Board changes the value (a ledger entry); a position alone is no value.

use super::types::{self, Field};
use super::{display, normalise};
use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::Ledger;
use crate::superset::{self, SealAs};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Suggestions at or above this are set (02 §4.4 rule 1).
pub const SET_AT: f64 = 0.8;
/// Suggestions at or above this (and below [`SET_AT`]) wait in the Inbox; below, nothing.
pub const ASK_AT: f64 = 0.6;

/// Who writes a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who<'a> {
    /// The person (app, terminal, Obsidian frontmatter).
    Person,
    /// An importer (Notion CSV): `source = import`, not sealed as the person's words.
    Import,
    /// An agent through a door (`client`): only a suggestion.
    Agent(&'a str),
}

/// A value as a table cell shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cell {
    /// Field key.
    pub field: String,
    /// The value (JSON as stored; rollups computed).
    pub value: Value,
    /// Its words.
    pub display: String,
    /// `user`, `ai`, `import`, `rollup`.
    pub source: String,
    /// Confidence of an AI value.
    pub confidence: Option<f64>,
    /// `fval_…` (none for rollups and mirrored columns).
    pub value_id: Option<String>,
    /// World time it holds from.
    pub valid_from: Option<i64>,
    /// Earlier values exist (the history is one click away).
    pub has_history: bool,
    /// The best open suggestion: a grey ghost value with `?` (02 §4.4 rule 2).
    pub ghost: Option<Ghost>,
}

/// An open suggestion.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ghost {
    /// `fval_…`
    pub id: String,
    /// The value.
    pub value: Value,
    /// Its words.
    pub display: String,
    /// Confidence.
    pub confidence: Option<f64>,
    /// Evidence entries (`rec_…`) with the quoted words.
    pub evidence: Vec<Value>,
}

/// What [`suggest`] did.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Suggested {
    /// ≥ 0.8: set, `source = ai`.
    Set {
        /// `fval_…`
        id: String,
    },
    /// 0.6–0.8 (or from an agent): a ghost value and an Inbox card.
    Asked {
        /// `fval_…`
        id: String,
        /// `inb_…`
        inbox: String,
    },
    /// Below 0.6.
    Dropped,
    /// The person's value stands (02 §4.4 rule 5).
    KeptPersons,
    /// The same value is already there.
    Same,
    /// The person rejected this value before.
    Rejected,
}

/// What setting a value did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetResult {
    /// The new value (`None` when cleared).
    pub value_id: Option<String>,
    /// The entry that sealed it (the person only).
    pub record_id: Option<String>,
    /// Its seal.
    pub ledger_seq: Option<u64>,
    /// Something changed.
    pub changed: bool,
}

fn today(ledger: &Ledger<'_>) -> jiff::civil::Date {
    let day = ledger.day(ledger.clock.now_ms());
    day.parse()
        .unwrap_or_else(|_| jiff::civil::Date::constant(2026, 1, 1))
}

/// Entity name and type key.
pub fn entity(conn: &Connection, id: &str) -> Result<(String, String)> {
    conn.query_row(
        "SELECT name, type FROM entities WHERE id = ?1 AND status = 'active'",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.to_string()))
}

/// Names of entities by id.
pub fn names(conn: &Connection, ids: &[String]) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    let mut st = conn.prepare_cached("SELECT name FROM entities WHERE id = ?1")?;
    for id in ids {
        if out.contains_key(id) {
            continue;
        }
        if let Some(n) = st.query_row([id], |r| r.get::<_, String>(0)).optional()? {
            out.insert(id.clone(), n);
        }
    }
    Ok(out)
}

fn seal_as<'a>(thread: &'a str, title: &'a str, key: &'a str, who: Who<'a>) -> SealAs<'a> {
    SealAs {
        source_kind: "cortex_collections",
        source_label: "Collections",
        thread,
        thread_title: title,
        key,
        author: if matches!(who, Who::Agent(_)) {
            "machine"
        } else {
            "human"
        },
        client: match who {
            Who::Agent(c) => Some(c),
            _ => None,
        },
        meta: json!({"collections": true}),
    }
}

/// A new entity of a type, named by the person (sealed as an entry) or an agent; the type's
/// template fills its default values. Must run inside `BEGIN IMMEDIATE`.
pub fn create_entity(
    tx: &Connection,
    ledger: &Ledger<'_>,
    type_key_or_name: &str,
    name: &str,
    who: Who<'_>,
) -> Result<Value> {
    let t = types::get(tx, type_key_or_name)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(Error::Invalid("a name is 1 to 200 characters".into()));
    }
    let now = ledger.clock.now_ms();
    let by = match who {
        Who::Person => "user",
        Who::Import => "import",
        Who::Agent(_) => "agent",
    };
    let id = crate::facts::store::create_entity(tx, name, &t.key, None, by, None, now)?;
    tx.execute(
        "UPDATE entities SET first_seen = ?2, last_seen = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    let mut sealed = None;
    if who != Who::Import {
        let thread = format!("entity:{id}");
        let title = format!("{name} ({})", t.label);
        let text = format!("New {}: {name}", t.label);
        let s = superset::seal(tx, ledger, &seal_as(&thread, &title, "name", who), &text)?;
        sealed = Some(s);
    }
    // template defaults: the person's own template, so `source = user`, sealed with the name
    if let Some(map) = t.template.get("fields").and_then(Value::as_object) {
        let day = today(ledger);
        for (k, v) in map {
            let Ok(f) = types::field(tx, &t.key, k) else {
                continue;
            };
            let v = if f.field_type == "date" && v.as_str() == Some("today") {
                json!(day.to_string())
            } else {
                v.clone()
            };
            let value = normalise(&f, &v, day)?;
            insert_value(
                tx,
                &id,
                &f,
                &value,
                if who == Who::Import { "import" } else { "user" },
                None,
                "accepted",
                None,
                now,
                sealed.as_ref().map(|s| s.record_id.as_str()),
            )?;
        }
    }
    Ok(json!({
        "id": id, "type": t.key, "name": name,
        "record_id": sealed.as_ref().map(|s| s.record_id.clone()),
        "ledger_seq": sealed.as_ref().map(|s| s.seq),
    }))
}

#[allow(clippy::too_many_arguments, reason = "the columns of one value row")]
fn insert_value(
    tx: &Connection,
    entity_id: &str,
    f: &Field,
    value: &Value,
    source: &str,
    confidence: Option<f64>,
    status: &str,
    valid_from: Option<i64>,
    now: i64,
    record_id: Option<&str>,
) -> Result<String> {
    let id = new_id("fval");
    tx.execute(
        "INSERT INTO entity_field_values(id, entity_id, field_id, value_json, source, confidence, status, valid_from, recorded_at, record_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![id, entity_id, f.id, value.to_string(), source, confidence, status, valid_from, now, record_id],
    )?;
    Ok(id)
}

/// The current accepted value of a field: `(id, value, source)`.
pub fn current(
    conn: &Connection,
    entity_id: &str,
    field_id: &str,
) -> Result<Option<(String, Value, String)>> {
    Ok(conn
        .query_row(
            "SELECT id, value_json, source FROM entity_field_values \
              WHERE entity_id = ?1 AND field_id = ?2 AND status = 'accepted' AND valid_to IS NULL AND closed_at IS NULL",
            params![entity_id, field_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(Value::Null),
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?)
}

fn close(tx: &Connection, value_id: &str, valid_to: i64, now: i64) -> Result<()> {
    tx.execute(
        "UPDATE entity_field_values SET valid_to = max(coalesce(valid_from, ?2), ?2), closed_at = ?3 WHERE id = ?1",
        params![value_id, valid_to, now],
    )?;
    Ok(())
}

fn column(f: &Field) -> Option<(&str, &str)> {
    let c = f.storage.strip_prefix("column:")?;
    let (t, col) = c.split_once('.')?;
    let ok_t = ["tasks", "meetings", "reader_items"].contains(&t);
    let ok_c = col.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    (ok_t && ok_c).then_some((t, col))
}

/// The value of a mirrored field (02 §4.3 Task: "gespiegelt aus tasks").
fn column_value(conn: &Connection, f: &Field, entity_id: &str) -> Result<Option<Value>> {
    let Some((t, col)) = column(f) else {
        return Ok(None);
    };
    let v: Option<rusqlite::types::Value> = conn
        .query_row(
            &format!("SELECT {col} FROM {t} WHERE entity_id = ?1"),
            [entity_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match v {
        Some(rusqlite::types::Value::Integer(ms))
            if matches!(f.field_type.as_str(), "date" | "datetime") =>
        {
            jiff::Timestamp::from_millisecond(ms).ok().map(|ts| {
                if f.field_type == "date" {
                    json!(ts.strftime("%Y-%m-%d").to_string())
                } else {
                    json!(ts.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
                }
            })
        }
        Some(rusqlite::types::Value::Text(s)) => Some(json!(s)),
        Some(rusqlite::types::Value::Integer(n)) => Some(json!(n)),
        Some(rusqlite::types::Value::Real(n)) => Some(json!(n)),
        _ => None,
    })
}

/// Set a field as the person (or an importer): checked against the field type, sealed, the value
/// before closed at `valid_from` (or now). The same value again changes nothing. `Who::Agent` is
/// refused here: agents suggest ([`suggest`] with `ask = true`). Must run inside `BEGIN IMMEDIATE`.
pub fn set(
    tx: &Connection,
    ledger: &Ledger<'_>,
    entity_id: &str,
    field_key: &str,
    value: &Value,
    valid_from: Option<i64>,
    who: Who<'_>,
) -> Result<SetResult> {
    if matches!(who, Who::Agent(_)) {
        return Err(Error::Invalid(
            "an agent suggests values; only the person sets them".into(),
        ));
    }
    let (name, type_key) = entity(tx, entity_id)?;
    let f = types::field(tx, &type_key, field_key)?;
    let now = ledger.clock.now_ms();
    if value.is_null() {
        return clear(tx, ledger, entity_id, &f, &name, who);
    }
    let v = normalise(&f, value, today(ledger))?;
    if let Some((t, col)) = column(&f) {
        let n = tx.execute(
            &format!("UPDATE {t} SET {col} = ?2 WHERE entity_id = ?1"),
            params![entity_id, column_param(&f, &v)],
        )?;
        if n == 0 {
            return Err(Error::Invalid(format!(
                "{} is kept by its own list; set it there",
                f.label
            )));
        }
    }
    for r in super::ref_ids(&v) {
        let (_, rt) = entity(tx, &r)?;
        if f.ref_type.as_ref().is_some_and(|want| *want != rt) {
            return Err(Error::Invalid(format!(
                "{} refers to a {}",
                f.label,
                f.ref_type.as_deref().unwrap_or("")
            )));
        }
    }
    let cur = current(tx, entity_id, &f.id)?;
    if let Some((_, old, _)) = &cur {
        if *old == v && valid_from.is_none() {
            return Ok(SetResult {
                value_id: cur.map(|c| c.0),
                record_id: None,
                ledger_seq: None,
                changed: false,
            });
        }
    }
    let names_map = names(tx, &super::ref_ids(&v))?;
    let shown = display(&f, &v, &names_map);
    let (rid, seq) = if who == Who::Person {
        let thread = format!("entity:{entity_id}");
        let title = format!("{name} ({})", types::get(tx, &type_key)?.label);
        let key = format!("field:{}", f.id);
        let s = superset::seal(
            tx,
            ledger,
            &seal_as(&thread, &title, &key, who),
            &format!("{name} · {}: {shown}", f.label),
        )?;
        (Some(s.record_id), Some(s.seq))
    } else {
        (None, None)
    };
    if let Some((old_id, _, _)) = &cur {
        close(tx, old_id, valid_from.unwrap_or(now), now)?;
    }
    // open suggestions for this field are answered by the person's own value
    let open_cards: Vec<String> = {
        let mut st = tx.prepare(
            "SELECT inbox_id FROM entity_field_values WHERE entity_id = ?1 AND field_id = ?2 \
               AND status = 'suggested' AND closed_at IS NULL AND inbox_id IS NOT NULL",
        )?;
        let rows = st.query_map(params![entity_id, f.id], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for card in open_cards {
        let _ = crate::inbox::resolve(tx, &card, &json!({"answered_by": "value"}), now);
    }
    tx.execute(
        "UPDATE entity_field_values SET status = 'rejected', closed_at = ?3 \
          WHERE entity_id = ?1 AND field_id = ?2 AND status = 'suggested' AND value_json <> ?4",
        params![entity_id, f.id, now, v.to_string()],
    )?;
    tx.execute(
        "UPDATE entity_field_values SET closed_at = ?3 \
          WHERE entity_id = ?1 AND field_id = ?2 AND status = 'suggested' AND value_json = ?4",
        params![entity_id, f.id, now, v.to_string()],
    )?;
    let id = insert_value(
        tx,
        entity_id,
        &f,
        &v,
        if who == Who::Import { "import" } else { "user" },
        None,
        "accepted",
        valid_from,
        now,
        rid.as_deref(),
    )?;
    tx.execute(
        "UPDATE entities SET updated_at = ?2 WHERE id = ?1",
        params![entity_id, now],
    )?;
    Ok(SetResult {
        value_id: Some(id),
        record_id: rid,
        ledger_seq: seq,
        changed: true,
    })
}

fn column_param(f: &Field, v: &Value) -> rusqlite::types::Value {
    use rusqlite::types::Value as S;
    match (f.field_type.as_str(), v) {
        ("date" | "datetime", Value::String(s)) => s
            .parse::<jiff::Timestamp>()
            .map(|t| t.as_millisecond())
            .or_else(|_| {
                s.parse::<jiff::civil::Date>()
                    .map_err(|_| ())
                    .and_then(|d| d.to_zoned_datetime(jiff::tz::TimeZone::UTC).map_err(|_| ()))
                    .map(|z| z.timestamp().as_millisecond())
            })
            .map_or(S::Null, S::Integer),
        (_, Value::String(s)) => S::Text(s.clone()),
        (_, Value::Number(n)) => n
            .as_i64()
            .map_or_else(|| S::Real(n.as_f64().unwrap_or(0.0)), S::Integer),
        _ => S::Text(v.to_string()),
    }
}

fn clear(
    tx: &Connection,
    ledger: &Ledger<'_>,
    entity_id: &str,
    f: &Field,
    name: &str,
    who: Who<'_>,
) -> Result<SetResult> {
    let now = ledger.clock.now_ms();
    let Some((old, _, _)) = current(tx, entity_id, &f.id)? else {
        return Ok(SetResult {
            value_id: None,
            record_id: None,
            ledger_seq: None,
            changed: false,
        });
    };
    let (mut rid, mut seq) = (None, None);
    if who == Who::Person {
        let thread = format!("entity:{entity_id}");
        let key = format!("field:{}", f.id);
        let s = superset::seal(
            tx,
            ledger,
            &seal_as(&thread, name, &key, who),
            &format!("{name} · {}: (no value)", f.label),
        )?;
        rid = Some(s.record_id);
        seq = Some(s.seq);
    }
    close(tx, &old, now, now)?;
    Ok(SetResult {
        value_id: None,
        record_id: rid,
        ledger_seq: seq,
        changed: true,
    })
}

/// Evidence of a suggestion: an entry and the quoted words in it (character offsets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// `rec_…`
    pub record_id: String,
    /// Start (characters).
    pub start: Option<i64>,
    /// End (characters).
    pub end: Option<i64>,
}

/// A suggestion of the AI path (02 §4.4): see the module text for the thresholds. `ask` makes it a
/// suggestion whatever the confidence (an agent through a door, 02 §4.7). Fields marked sensitive
/// or without `ai_fill` take no suggestion. Must run inside a transaction.
#[allow(
    clippy::too_many_arguments,
    reason = "one suggestion with its evidence"
)]
pub fn suggest(
    tx: &Connection,
    entity_id: &str,
    field_key: &str,
    value: &Value,
    confidence: f64,
    evidence: &[Quote],
    ask: bool,
    now: i64,
) -> Result<Suggested> {
    let (name, type_key) = entity(tx, entity_id)?;
    let f = types::field(tx, &type_key, field_key)?;
    if f.sensitive || !f.ai_fill {
        return Err(Error::Invalid(format!(
            "{} is filled by the person only",
            f.label
        )));
    }
    if !(0.0..=1.0).contains(&confidence) {
        return Err(Error::Invalid("confidence is 0 to 1".into()));
    }
    if !ask && confidence < ASK_AT {
        return Ok(Suggested::Dropped);
    }
    let day = jiff::Timestamp::from_millisecond(now)
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::UTC).date())
        .unwrap_or_else(|_| jiff::civil::Date::constant(2026, 1, 1));
    let v = normalise(&f, value, day)?;
    let cur = current(tx, entity_id, &f.id)?;
    if let Some((_, old, src)) = &cur {
        if *old == v {
            return Ok(Suggested::Same);
        }
        if src == "user" || src == "import" {
            return Ok(Suggested::KeptPersons);
        }
    }
    let rejected: i64 = tx.query_row(
        "SELECT count(*) FROM entity_field_values WHERE entity_id = ?1 AND field_id = ?2 AND status = 'rejected' AND value_json = ?3",
        params![entity_id, f.id, v.to_string()],
        |r| r.get(0),
    )?;
    if rejected > 0 {
        return Ok(Suggested::Rejected);
    }
    let pending: Option<String> = tx
        .query_row(
            "SELECT id FROM entity_field_values WHERE entity_id = ?1 AND field_id = ?2 AND status = 'suggested' \
               AND closed_at IS NULL AND value_json = ?3",
            params![entity_id, f.id, v.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let auto = !ask && confidence >= SET_AT;
    let id = if let Some(p) = pending {
        tx.execute(
            "UPDATE entity_field_values SET confidence = max(coalesce(confidence, 0), ?2) WHERE id = ?1",
            params![p, confidence],
        )?;
        if auto {
            if let Some((old, _, _)) = &cur {
                close(tx, old, now, now)?;
            }
            tx.execute(
                "UPDATE entity_field_values SET status = 'accepted', recorded_at = ?2 WHERE id = ?1",
                params![p, now],
            )?;
        }
        p
    } else {
        if auto {
            if let Some((old, _, _)) = &cur {
                close(tx, old, now, now)?;
            }
        }
        insert_value(
            tx,
            entity_id,
            &f,
            &v,
            "ai",
            Some(confidence),
            if auto { "accepted" } else { "suggested" },
            None,
            now,
            None,
        )?
    };
    for q in evidence {
        tx.execute(
            "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
             VALUES ('entity_field', ?1, ?2, ?3, ?4, ?5)",
            params![id, q.record_id, q.start, q.end, now],
        )?;
    }
    if auto {
        return Ok(Suggested::Set { id });
    }
    let shown = display(&f, &v, &names(tx, &super::ref_ids(&v))?);
    let payload = json!({
        "value_id": id, "field": f.key, "label": f.label, "entity": name,
        "value": v, "display": shown, "confidence": confidence,
        "text": format!("{name} · {}: {shown}?", f.label),
    });
    let added = crate::inbox::add(
        tx,
        &crate::inbox::NewItem {
            kind: "field_suggestion",
            object_type: Some("entity"),
            object_id: Some(entity_id),
            key: Some(&id),
            payload: &payload,
            priority: 0,
            dedupe: crate::inbox::Dedupe::Open,
        },
        now,
    )?;
    tx.execute(
        "UPDATE entity_field_values SET inbox_id = ?2 WHERE id = ?1",
        params![id, added.id()],
    )?;
    Ok(Suggested::Asked {
        id,
        inbox: added.id().to_string(),
    })
}

fn suggestion(tx: &Connection, value_id: &str) -> Result<(String, String, Value, Option<String>)> {
    tx.query_row(
        "SELECT v.entity_id, f.field_key, v.value_json, v.inbox_id FROM entity_field_values v \
           JOIN entity_type_fields f ON f.id = v.field_id WHERE v.id = ?1 AND v.status = 'suggested' AND v.closed_at IS NULL",
        [value_id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or(Value::Null),
                r.get(3)?,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("open suggestion {value_id}")))
}

/// The person accepts a suggestion (`Enter` on a ghost value): it becomes their value (sealed),
/// its evidence stays with it. Must run inside `BEGIN IMMEDIATE`.
pub fn accept(tx: &Connection, ledger: &Ledger<'_>, value_id: &str) -> Result<SetResult> {
    let (entity_id, key, value, inbox) = suggestion(tx, value_id)?;
    let now = ledger.clock.now_ms();
    let out = set(tx, ledger, &entity_id, &key, &value, None, Who::Person)?;
    if let Some(new_id) = &out.value_id {
        tx.execute(
            "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
             SELECT 'entity_field', ?2, record_id, quote_start, quote_end, ?3 FROM provenance \
              WHERE object_type = 'entity_field' AND object_id = ?1",
            params![value_id, new_id, now],
        )?;
    }
    tx.execute(
        "UPDATE entity_field_values SET closed_at = ?2 WHERE id = ?1",
        params![value_id, now],
    )?;
    if let Some(i) = inbox {
        let _ = crate::inbox::resolve(tx, &i, &json!({"accepted": true}), now);
    }
    Ok(out)
}

/// The person rejects a suggestion (`⌫`): remembered, never suggested again.
pub fn reject(tx: &Connection, value_id: &str, now: i64) -> Result<()> {
    let (_, _, _, inbox) = suggestion(tx, value_id)?;
    tx.execute(
        "UPDATE entity_field_values SET status = 'rejected', closed_at = ?2 WHERE id = ?1",
        params![value_id, now],
    )?;
    if let Some(i) = inbox {
        let _ = crate::inbox::resolve(tx, &i, &json!({"accepted": false}), now);
    }
    Ok(())
}

/// One value in the history of a field.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryRow {
    /// `fval_…`
    pub id: String,
    /// Value.
    pub value: Value,
    /// Its words.
    pub display: String,
    /// `user`, `ai`, `import`.
    pub source: String,
    /// `suggested`, `accepted`, `rejected`.
    pub status: String,
    /// Confidence.
    pub confidence: Option<f64>,
    /// World time from.
    pub valid_from: Option<i64>,
    /// World time to (`None`: holds now).
    pub valid_to: Option<i64>,
    /// Learned at.
    pub recorded_at: i64,
    /// The sealed entry (person's values).
    pub record_id: Option<String>,
    /// This is the value shown now.
    pub current: bool,
    /// Evidence entries.
    pub evidence: Vec<Value>,
}

/// Evidence of a value: `{record_id, quote, at}`.
pub fn evidence(conn: &Connection, value_id: &str) -> Result<Vec<Value>> {
    let mut st = conn.prepare_cached(
        "SELECT p.record_id, p.quote_start, p.quote_end, r.text, r.created_at FROM provenance p \
           JOIN records r ON r.id = p.record_id WHERE p.object_type = 'entity_field' AND p.object_id = ?1 \
          ORDER BY r.created_at LIMIT 20",
    )?;
    let rows = st.query_map([value_id], |r| {
        let text: String = r.get(3)?;
        let (s, e): (Option<i64>, Option<i64>) = (r.get(1)?, r.get(2)?);
        let quote = match (s, e) {
            (Some(s), Some(e)) => text
                .chars()
                .skip(s as usize)
                .take((e - s).max(0) as usize)
                .collect::<String>(),
            _ => text.chars().take(160).collect(),
        };
        Ok(json!({"record_id": r.get::<_, String>(0)?, "quote": quote, "at": r.get::<_, i64>(4)?}))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Every value a field of an entity had, newest first (02 §4.4 rule 4: "Verlauf per Klick").
pub fn history(conn: &Connection, entity_id: &str, field_key: &str) -> Result<Vec<HistoryRow>> {
    let (_, type_key) = entity(conn, entity_id)?;
    let f = types::field(conn, &type_key, field_key)?;
    let mut st = conn.prepare(
        "SELECT id, value_json, source, status, confidence, valid_from, valid_to, recorded_at, record_id, closed_at \
           FROM entity_field_values WHERE entity_id = ?1 AND field_id = ?2 ORDER BY recorded_at DESC, rowid DESC",
    )?;
    let rows: Vec<(
        String,
        String,
        String,
        String,
        Option<f64>,
        Option<i64>,
        Option<i64>,
        i64,
        Option<String>,
        Option<i64>,
    )> = st
        .query_map(params![entity_id, f.id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
            ))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, v, source, status, confidence, from, to, at, rid, closed) in rows {
        let value: Value = serde_json::from_str(&v).unwrap_or(Value::Null);
        let shown = display(&f, &value, &names(conn, &super::ref_ids(&value))?);
        out.push(HistoryRow {
            evidence: evidence(conn, &id)?,
            current: status == "accepted" && to.is_none() && closed.is_none(),
            id,
            value,
            display: shown,
            source,
            status,
            confidence,
            valid_from: from,
            valid_to: to,
            recorded_at: at,
            record_id: rid,
        });
    }
    Ok(out)
}

/// The cells of entities for the given fields (rollups excluded: [`super::query`] counts them).
/// One query per field, whatever the number of entities.
pub fn cells(
    conn: &Connection,
    entity_ids: &[String],
    fields: &[Field],
) -> Result<HashMap<String, HashMap<String, Cell>>> {
    type Raw = (
        String,
        Field,
        String,
        Value,
        String,
        Option<f64>,
        Option<i64>,
        bool,
    );
    let wanted: std::collections::HashSet<&str> = entity_ids.iter().map(String::as_str).collect();
    let mut out: HashMap<String, HashMap<String, Cell>> = HashMap::new();
    let mut ref_targets = Vec::new();
    let mut raw: Vec<Raw> = Vec::new();
    let mut ghosts: Vec<(String, Field, String, Value, Option<f64>)> = Vec::new();
    for f in fields.iter().filter(|f| f.field_type != "rollup") {
        if f.storage.starts_with("column:") {
            for e in entity_ids {
                if let Some(v) = column_value(conn, f, e)? {
                    raw.push((
                        e.clone(),
                        f.clone(),
                        String::new(),
                        v,
                        "user".into(),
                        None,
                        None,
                        false,
                    ));
                }
            }
            continue;
        }
        let mut st = conn.prepare_cached(
            "SELECT entity_id, id, value_json, source, status, confidence, valid_from, valid_to, closed_at \
               FROM entity_field_values WHERE field_id = ?1 ORDER BY entity_id, recorded_at DESC",
        )?;
        let rows = st.query_map([&f.id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<i64>>(8)?,
            ))
        })?;
        let mut per: HashMap<String, (usize, Option<Raw>, Option<(String, Value, Option<f64>)>)> =
            HashMap::new();
        for row in rows {
            let (e, id, v, source, status, conf, from, to, closed) = row?;
            if !wanted.contains(e.as_str()) {
                continue;
            }
            let slot = per.entry(e.clone()).or_insert((0, None, None));
            slot.0 += 1;
            let value: Value = serde_json::from_str(&v).unwrap_or(Value::Null);
            if status == "accepted" && to.is_none() && closed.is_none() {
                slot.1 = Some((e, f.clone(), id, value, source, conf, from, false));
            } else if status == "suggested" && closed.is_none() {
                let better = slot
                    .2
                    .as_ref()
                    .is_none_or(|(_, _, c)| conf.unwrap_or(0.0) > c.unwrap_or(0.0));
                if better {
                    slot.2 = Some((id, value, conf));
                }
            }
        }
        for (e, (n, cur, ghost)) in per {
            if let Some(mut c) = cur {
                c.7 = n > 1;
                ref_targets.extend(super::ref_ids(&c.3));
                raw.push(c);
            }
            if let Some((id, v, c)) = ghost {
                ref_targets.extend(super::ref_ids(&v));
                ghosts.push((e, f.clone(), id, v, c));
            }
        }
    }
    let names_map = names(conn, &ref_targets)?;
    for (e, f, id, value, source, conf, from, hist) in raw {
        let shown = display(&f, &value, &names_map);
        out.entry(e).or_default().insert(
            f.key.clone(),
            Cell {
                field: f.key.clone(),
                display: shown,
                value,
                source,
                confidence: conf,
                value_id: (!id.is_empty()).then_some(id),
                valid_from: from,
                has_history: hist,
                ghost: None,
            },
        );
    }
    for (e, f, id, value, conf) in ghosts {
        let g = Ghost {
            display: display(&f, &value, &names_map),
            evidence: evidence(conn, &id)?,
            id,
            value,
            confidence: conf,
        };
        let row = out.entry(e).or_default();
        let cell = row
            .entry(f.key.clone())
            .or_insert_with(|| empty_cell(&f.key));
        cell.ghost = Some(g);
    }
    Ok(out)
}

/// A cell without a value.
#[must_use]
pub fn empty_cell(key: &str) -> Cell {
    Cell {
        field: key.to_string(),
        value: Value::Null,
        display: String::new(),
        source: String::new(),
        confidence: None,
        value_id: None,
        valid_from: None,
        has_history: false,
        ghost: None,
    }
}
