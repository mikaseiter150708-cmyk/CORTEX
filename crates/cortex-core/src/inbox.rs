//! The Inbox as a store (05 §17.1, 08 Inbox): the one place where a step leaves a question for the
//! person — "Is this Business?", "12 conversations look related. Name them?", "Same project?" — and
//! where the views read, answer and take back those questions.
//!
//! A card is a row in `inbox_items`: a `kind` (a free string; each step names its own), the object it
//! is about, a JSON payload the view renders, a status (`open`, `resolved`, `dismissed`, `snoozed`)
//! and, once answered, the answer. [`add`] never asks twice: how "twice" is judged is the caller's
//! choice ([`Dedupe`]). Answering a card only records the answer; whatever the answer changes
//! elsewhere (a folder is made, two lessons are joined) is done by the step that owns the kind.
//! [`undo`] reopens a card; the owner undoes its own effect through `action_log`.

use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;
use serde_json::Value;

/// When a new card counts as already asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dedupe {
    /// Always add.
    None,
    /// Not while a card of this kind for this object (or key) is open or snoozed.
    Open,
    /// Not when a card of this kind for this object (or key) was ever written — answered or
    /// dismissed ones count: the person is not asked the same thing again.
    Ever,
}

/// A card to add.
#[derive(Debug, Clone, Copy)]
pub struct NewItem<'a> {
    /// What kind of question: `space_unsure`, `folder_name`, `folder_merge`, `lesson_conflict`, …
    pub kind: &'a str,
    /// The object the card is about (`conversation`, `record`, `lesson`, `folder`, …).
    pub object_type: Option<&'a str>,
    /// Its id.
    pub object_id: Option<&'a str>,
    /// A key for questions about more than one object (a pair of folders, a pair of lessons): the
    /// card is deduplicated by `kind` + key instead of `kind` + object. Stored as
    /// `payload.dedupe_key`.
    pub key: Option<&'a str>,
    /// What the view shows. An object; anything else is wrapped as `{"value": …}`.
    pub payload: &'a Value,
    /// Higher is shown first.
    pub priority: i64,
    /// When the card counts as already asked.
    pub dedupe: Dedupe,
}

impl<'a> NewItem<'a> {
    /// A card about one object, asked once while it is open.
    #[must_use]
    pub fn about(
        kind: &'a str,
        object_type: &'a str,
        object_id: &'a str,
        payload: &'a Value,
    ) -> Self {
        Self {
            kind,
            object_type: Some(object_type),
            object_id: Some(object_id),
            key: None,
            payload,
            priority: 0,
            dedupe: Dedupe::Open,
        }
    }
}

/// What [`add`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", content = "id", rename_all = "snake_case")]
pub enum Added {
    /// A new card with this id.
    New(String),
    /// The question was already asked; the id of that card.
    Existing(String),
}

impl Added {
    /// The id of the card, new or old.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::New(id) | Self::Existing(id) => id,
        }
    }

    /// Was a card written?
    #[must_use]
    pub fn is_new(&self) -> bool {
        matches!(self, Self::New(_))
    }
}

/// A card as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `inb_…`
    pub id: String,
    /// Kind.
    pub kind: String,
    /// Object type, if the card is about one object.
    pub object_type: Option<String>,
    /// Object id.
    pub object_id: Option<String>,
    /// Payload.
    pub payload: Value,
    /// `open`, `resolved`, `dismissed` or `snoozed`.
    pub status: String,
    /// Priority.
    pub priority: i64,
    /// The answer, once resolved.
    pub resolution: Option<Value>,
    /// Hidden until then (UTC ms), when snoozed.
    pub snoozed_until: Option<i64>,
    /// Written (UTC ms).
    pub created_at: i64,
    /// Answered or dismissed (UTC ms).
    pub resolved_at: Option<i64>,
}

const COLS: &str = "id, kind, object_type, object_id, payload_json, status, priority, resolution, \
                    snoozed_until, created_at, resolved_at";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    let payload: String = r.get(4)?;
    let resolution: Option<String> = r.get(7)?;
    Ok(Item {
        id: r.get(0)?,
        kind: r.get(1)?,
        object_type: r.get(2)?,
        object_id: r.get(3)?,
        payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
        status: r.get(5)?,
        priority: r.get(6)?,
        resolution: resolution.and_then(|s| serde_json::from_str(&s).ok()),
        snoozed_until: r.get(8)?,
        created_at: r.get(9)?,
        resolved_at: r.get(10)?,
    })
}

fn asked(conn: &Connection, item: &NewItem<'_>) -> Result<Option<String>> {
    let statuses = match item.dedupe {
        Dedupe::None => return Ok(None),
        Dedupe::Open => "AND status IN ('open','snoozed')",
        Dedupe::Ever => "",
    };
    let found = if let Some(key) = item.key {
        conn.query_row(
            &format!(
                "SELECT id FROM inbox_items WHERE kind = ?1 \
                    AND json_extract(payload_json, '$.dedupe_key') = ?2 {statuses} \
                  ORDER BY created_at DESC, id DESC LIMIT 1"
            ),
            params![item.kind, key],
            |r| r.get(0),
        )
        .optional()?
    } else {
        conn.query_row(
            &format!(
                "SELECT id FROM inbox_items WHERE kind = ?1 AND object_type IS ?2 AND object_id IS ?3 \
                    {statuses} ORDER BY created_at DESC, id DESC LIMIT 1"
            ),
            params![item.kind, item.object_type, item.object_id],
            |r| r.get(0),
        )
        .optional()?
    };
    Ok(found)
}

/// Put a card into the Inbox, unless the same question is already there ([`Dedupe`]).
pub fn add(conn: &Connection, item: &NewItem<'_>, now: i64) -> Result<Added> {
    if item.kind.trim().is_empty() {
        return Err(Error::Invalid("an inbox card needs a kind".into()));
    }
    if let Some(id) = asked(conn, item)? {
        return Ok(Added::Existing(id));
    }
    let mut payload = match item.payload {
        Value::Object(_) => item.payload.clone(),
        Value::Null => serde_json::json!({}),
        other => serde_json::json!({ "value": other }),
    };
    if let (Some(key), Some(map)) = (item.key, payload.as_object_mut()) {
        map.insert("dedupe_key".into(), Value::String(key.to_string()));
    }
    let id = new_id("inb");
    conn.execute(
        "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, priority, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            item.kind,
            item.object_type,
            item.object_id,
            payload.to_string(),
            item.priority,
            now
        ],
    )?;
    Ok(Added::New(id))
}

/// One card.
pub fn get(conn: &Connection, id: &str) -> Result<Item> {
    conn.query_row(
        &format!("SELECT {COLS} FROM inbox_items WHERE id = ?1"),
        [id],
        row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.into()))
}

/// Which cards to list.
#[derive(Debug, Clone, Copy)]
pub struct Filter<'a> {
    /// Only this status; `None`: the open ones (a snoozed card whose time has come counts as open).
    pub status: Option<&'a str>,
    /// Only this kind.
    pub kind: Option<&'a str>,
    /// Only cards about this object `(type, id)`.
    pub object: Option<(&'a str, &'a str)>,
    /// At most this many.
    pub limit: usize,
    /// Skip this many.
    pub offset: usize,
}

impl Default for Filter<'_> {
    fn default() -> Self {
        Self {
            status: None,
            kind: None,
            object: None,
            limit: 100,
            offset: 0,
        }
    }
}

/// Cards, highest priority first, then oldest first.
pub fn list(conn: &Connection, filter: &Filter<'_>, now: i64) -> Result<Vec<Item>> {
    let status = match filter.status {
        None | Some("open") => {
            "(status = 'open' OR (status = 'snoozed' AND coalesce(snoozed_until, 0) <= ?5))"
        }
        Some("snoozed") => "(status = 'snoozed' AND coalesce(snoozed_until, 0) > ?5)",
        Some("resolved") => "(status = 'resolved' AND ?5 IS NOT NULL)",
        Some("dismissed") => "(status = 'dismissed' AND ?5 IS NOT NULL)",
        Some("all") => "(?5 IS NOT NULL)",
        Some(other) => return Err(Error::Invalid(format!("unknown inbox status {other}"))),
    };
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM inbox_items WHERE {status} AND (?1 IS NULL OR kind = ?1) \
            AND (?2 IS NULL OR (object_type = ?2 AND object_id = ?3)) \
          ORDER BY priority DESC, created_at, id LIMIT ?4 OFFSET ?6"
    ))?;
    let rows = st.query_map(
        params![
            filter.kind,
            filter.object.map(|o| o.0),
            filter.object.map(|o| o.1),
            i64::try_from(filter.limit).unwrap_or(i64::MAX),
            now,
            i64::try_from(filter.offset).unwrap_or(i64::MAX),
        ],
        row,
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Open cards per kind, most first (the badge of the Inbox and its filter chips).
pub fn open_counts(conn: &Connection, now: i64) -> Result<Vec<(String, i64)>> {
    let mut st = conn.prepare(
        "SELECT kind, count(*) FROM inbox_items \
          WHERE status = 'open' OR (status = 'snoozed' AND coalesce(snoozed_until, 0) <= ?1) \
          GROUP BY kind ORDER BY count(*) DESC, kind",
    )?;
    let rows = st.query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn close(
    conn: &Connection,
    id: &str,
    status: &str,
    resolution: Option<&Value>,
    now: i64,
) -> Result<Item> {
    let n = conn.execute(
        "UPDATE inbox_items SET status = ?2, resolution = ?3, resolved_at = ?4, snoozed_until = NULL \
          WHERE id = ?1 AND status IN ('open','snoozed')",
        params![id, status, resolution.map(Value::to_string), now],
    )?;
    let item = get(conn, id)?;
    if n == 0 {
        return Err(Error::Invalid(format!(
            "inbox card {id} is already {}",
            item.status
        )));
    }
    Ok(item)
}

/// Record the person's answer to a card. The answer is kept as given (`{"choice": "same"}`); acting
/// on it is the business of the step that wrote the card.
pub fn resolve(conn: &Connection, id: &str, resolution: &Value, now: i64) -> Result<Item> {
    close(conn, id, "resolved", Some(resolution), now)
}

/// Put a card away without an answer. With [`Dedupe::Ever`] the question is not asked again.
pub fn dismiss(conn: &Connection, id: &str, now: i64) -> Result<Item> {
    close(conn, id, "dismissed", None, now)
}

/// Hide an open card until `until` (UTC ms).
pub fn snooze(conn: &Connection, id: &str, until: i64) -> Result<Item> {
    let n = conn.execute(
        "UPDATE inbox_items SET status = 'snoozed', snoozed_until = ?2 WHERE id = ?1 AND status IN ('open','snoozed')",
        params![id, until],
    )?;
    let item = get(conn, id)?;
    if n == 0 {
        return Err(Error::Invalid(format!(
            "inbox card {id} is already {}",
            item.status
        )));
    }
    Ok(item)
}

/// Take back an answer, a dismissal or a snooze: the card is open again, its answer gone. Returns the
/// card as it was before, so the caller can undo what the answer had changed.
pub fn undo(conn: &Connection, id: &str) -> Result<Item> {
    let before = get(conn, id)?;
    if before.status == "open" {
        return Err(Error::Invalid(format!("inbox card {id} is open")));
    }
    conn.execute(
        "UPDATE inbox_items SET status = 'open', resolution = NULL, resolved_at = NULL, snoozed_until = NULL \
          WHERE id = ?1",
        [id],
    )?;
    Ok(before)
}

/// Close the open cards about an object that no longer needs an answer (its folder was named by
/// hand, the conversation was deleted). Returns how many.
pub fn dismiss_for(
    conn: &Connection,
    kind: &str,
    object_type: &str,
    object_id: &str,
    now: i64,
) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE inbox_items SET status = 'dismissed', resolved_at = ?4, snoozed_until = NULL \
          WHERE kind = ?1 AND object_type = ?2 AND object_id = ?3 AND status IN ('open','snoozed')",
        params![kind, object_type, object_id, now],
    )?)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::many_single_char_names,
        clippy::too_many_lines,
        reason = "tests"
    )]
    use super::*;
    use crate::db::Db;
    use serde_json::json;

    fn db() -> (tempfile::TempDir, Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("cortex.db"), &[3u8; 32]).unwrap();
        (dir, db)
    }

    #[test]
    fn one_card_per_conversation_and_the_three_ways_to_count_twice() {
        let (_d, db) = db();
        let w = db.writer();
        let p = json!({"question": "Is this Business?"});
        let card = NewItem::about("space_unsure", "conversation", "conv_A", &p);
        let first = add(&w, &card, 1_000).unwrap();
        assert!(first.is_new() && first.id().starts_with("inb_") && first.id().len() == 30);
        // the same question while it is open: not asked again
        assert_eq!(
            add(&w, &card, 2_000).unwrap(),
            Added::Existing(first.id().into())
        );
        // another conversation, another kind: their own cards
        assert!(add(
            &w,
            &NewItem::about("space_unsure", "conversation", "conv_B", &p),
            2_000
        )
        .unwrap()
        .is_new());
        assert!(add(
            &w,
            &NewItem::about("project_unsure", "conversation", "conv_A", &p),
            2_000
        )
        .unwrap()
        .is_new());
        // answered: `Open` asks again, `Ever` does not
        resolve(&w, first.id(), &json!({"choice": "yes"}), 3_000).unwrap();
        let ever = NewItem {
            dedupe: Dedupe::Ever,
            ..card
        };
        assert_eq!(
            add(&w, &ever, 4_000).unwrap(),
            Added::Existing(first.id().into())
        );
        let again = add(&w, &card, 4_000).unwrap();
        assert!(again.is_new());
        // `None` always adds
        let none = NewItem {
            dedupe: Dedupe::None,
            ..card
        };
        assert!(add(&w, &none, 5_000).unwrap().is_new());
        assert!(add(&w, &NewItem { kind: " ", ..card }, 5_000).is_err());
    }

    #[test]
    fn a_key_stands_for_a_pair() {
        let (_d, db) = db();
        let w = db.writer();
        let p = json!({"title": "Same project?", "a": "fld_1", "b": "fld_2"});
        let card = NewItem {
            kind: "folder_merge",
            object_type: Some("folder"),
            object_id: Some("fld_1"),
            key: Some("fld_1|fld_2"),
            payload: &p,
            priority: 0,
            dedupe: Dedupe::Ever,
        };
        let a = add(&w, &card, 1_000).unwrap();
        // asked from the other side: the same pair
        let other = NewItem {
            object_id: Some("fld_2"),
            ..card
        };
        assert_eq!(
            add(&w, &other, 2_000).unwrap(),
            Added::Existing(a.id().into())
        );
        assert_eq!(
            get(&w, a.id()).unwrap().payload["dedupe_key"],
            "fld_1|fld_2"
        );
        // a payload that is not an object is wrapped
        let id = add(
            &w,
            &NewItem {
                key: Some("k"),
                payload: &json!("text"),
                ..card
            },
            3_000,
        )
        .unwrap();
        assert_eq!(
            get(&w, id.id()).unwrap().payload,
            json!({"value": "text", "dedupe_key": "k"})
        );
    }

    #[test]
    fn list_resolve_dismiss_snooze_and_undo() {
        let (_d, db) = db();
        let w = db.writer();
        let p = json!({});
        let mk = |kind: &str, obj: &str, priority: i64, at: i64| {
            add(
                &w,
                &NewItem {
                    priority,
                    ..NewItem::about(kind, "conversation", obj, &p)
                },
                at,
            )
            .unwrap()
            .id()
            .to_string()
        };
        let a = mk("space_unsure", "c1", 0, 1_000);
        let b = mk("folder_name", "c2", 5, 2_000);
        let c = mk("space_unsure", "c3", 0, 3_000);
        let ids = |f: &Filter<'_>, now: i64| -> Vec<String> {
            list(&w, f, now)
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect()
        };
        // priority first, then age
        assert_eq!(
            ids(&Filter::default(), 4_000),
            [b.clone(), a.clone(), c.clone()]
        );
        let only = Filter {
            kind: Some("space_unsure"),
            ..Filter::default()
        };
        assert_eq!(ids(&only, 4_000), [a.clone(), c.clone()]);
        let about = Filter {
            object: Some(("conversation", "c2")),
            ..Filter::default()
        };
        assert_eq!(ids(&about, 4_000), std::slice::from_ref(&b));
        assert_eq!(
            open_counts(&w, 4_000).unwrap(),
            [
                ("space_unsure".to_string(), 2),
                ("folder_name".to_string(), 1)
            ]
        );

        let done = resolve(&w, &a, &json!({"choice": "yes"}), 5_000).unwrap();
        assert_eq!(
            (
                done.status.as_str(),
                done.resolved_at,
                done.resolution.clone()
            ),
            ("resolved", Some(5_000), Some(json!({"choice": "yes"})))
        );
        // answering twice is refused, an unknown card is not found
        assert!(matches!(
            resolve(&w, &a, &json!({}), 6_000),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            dismiss(&w, "inb_missing", 6_000),
            Err(Error::NotFound(_))
        ));
        dismiss(&w, &b, 6_000).unwrap();
        snooze(&w, &c, 10_000).unwrap();
        assert_eq!(ids(&Filter::default(), 7_000), Vec::<String>::new());
        let snoozed = Filter {
            status: Some("snoozed"),
            ..Filter::default()
        };
        assert_eq!(ids(&snoozed, 7_000), std::slice::from_ref(&c));
        // its time has come: it is back among the open ones
        assert_eq!(ids(&Filter::default(), 10_000), std::slice::from_ref(&c));
        let all = Filter {
            status: Some("all"),
            limit: 2,
            offset: 1,
            ..Filter::default()
        };
        assert_eq!(ids(&all, 7_000), [a.clone(), c.clone()]);
        assert!(list(
            &w,
            &Filter {
                status: Some("x"),
                ..Filter::default()
            },
            0
        )
        .is_err());

        // undo hands back what was answered and reopens the card
        let before = undo(&w, &a).unwrap();
        assert_eq!(before.resolution, Some(json!({"choice": "yes"})));
        let now = get(&w, &a).unwrap();
        assert_eq!(
            (now.status.as_str(), now.resolution, now.resolved_at),
            ("open", None, None)
        );
        assert!(undo(&w, &a).is_err(), "an open card has nothing to undo");
        undo(&w, &b).unwrap();
        assert_eq!(ids(&Filter::default(), 7_000), [b.clone(), a.clone()]);
        assert_eq!(
            dismiss_for(&w, "folder_name", "conversation", "c2", 8_000).unwrap(),
            1
        );
        assert_eq!(get(&w, &b).unwrap().status, "dismissed");
    }

    #[test]
    fn cards_written_by_the_steps_before_this_store_are_read() {
        // the INSERT of `classify` and `lessons::store::inbox` (no priority, payload as they write it)
        let (_d, db) = db();
        let w = db.writer();
        w.execute(
            "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
             VALUES (?1, 'lesson_conflict', 'lesson', 'les_1', ?2, 1000)",
            params![
                new_id("inb"),
                json!({"title": "These two rules disagree", "other": "les_2"}).to_string()
            ],
        )
        .unwrap();
        let items = list(&w, &Filter::default(), 2_000).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].payload["other"], "les_2");
        // and the store sees it as asked
        let p = json!({});
        let same = NewItem::about("lesson_conflict", "lesson", "les_1", &p);
        assert_eq!(
            add(&w, &same, 3_000).unwrap(),
            Added::Existing(items[0].id.clone())
        );
    }

    #[test]
    fn every_kind_the_steps_write_today_is_listed_answered_and_taken_back() {
        // (kind, object type) as `classify`, `lessons`, `facts`, `prefs`, `directions` and `notes`
        // write them, with and without a priority; the store knows none of them by name
        let kinds = [
            ("space_unsure", "conversation"),
            ("project_unsure", "conversation"),
            ("lesson_conflict", "lesson"),
            ("lesson_update", "lesson"),
            ("lesson_archived_corrected", "lesson"),
            ("entity_merge", "entity"),
            ("conflict", "fact"),
            ("preference_candidate", "preference"),
            ("decision_candidate", "decision"),
            ("preference_conflict", "preference"),
            ("decision_conflict", "decision"),
            ("outcome_check", "direction"),
            ("note_update", "note"),
        ];
        let (_d, db) = db();
        let w = db.writer();
        for (n, (kind, object_type)) in kinds.iter().enumerate() {
            let at = i64::try_from(n).unwrap() * 10 + 1_000;
            if n % 2 == 0 {
                w.execute(
                    "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![new_id("inb"), kind, object_type, format!("obj_{n}"),
                            json!({"title": kind}).to_string(), at],
                )
                .unwrap();
            } else {
                w.execute(
                    "INSERT INTO inbox_items(id, kind, object_type, object_id, payload_json, priority, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, 2, ?6)",
                    params![new_id("inb"), kind, object_type, format!("obj_{n}"),
                            json!({"title": kind}).to_string(), at],
                )
                .unwrap();
            }
        }
        let all = Filter {
            limit: 100,
            ..Filter::default()
        };
        let items = list(&w, &all, 5_000).unwrap();
        assert_eq!(items.len(), kinds.len());
        let counts = open_counts(&w, 5_000).unwrap();
        assert_eq!(counts.len(), kinds.len());
        assert!(counts.iter().all(|(_, c)| *c == 1));
        for (n, (kind, object_type)) in kinds.iter().enumerate() {
            let id = format!("obj_{n}");
            let card = items
                .iter()
                .find(|i| i.kind == *kind)
                .unwrap_or_else(|| panic!("{kind} is listed"));
            assert_eq!(card.object_type.as_deref(), Some(*object_type));
            assert_eq!(card.payload["title"], *kind);
            // the same question is not asked twice
            let p = json!({});
            let again = NewItem::about(kind, object_type, &id, &p);
            assert_eq!(
                add(&w, &again, 6_000).unwrap(),
                Added::Existing(card.id.clone())
            );
            // answered, then taken back: open again, the answer returned to the caller
            let done = resolve(&w, &card.id, &json!({"choice": "keep"}), 7_000).unwrap();
            assert_eq!(done.status, "resolved");
            let before = undo(&w, &card.id).unwrap();
            assert_eq!(before.resolution, Some(json!({"choice": "keep"})));
            assert_eq!(get(&w, &card.id).unwrap().status, "open");
            dismiss(&w, &card.id, 8_000).unwrap();
        }
        assert_eq!(list(&w, &all, 9_000).unwrap(), Vec::<Item>::new());
    }
}
