//! The AnkiConnect-compatible local API (15 A7): tools and browser extensions that talk to Anki
//! on `127.0.0.1` get Anki-shaped answers from `CORTEX`. Requests are `AnkiConnect`'s
//! `{"action", "version", "params", "key"}`; answers `{"result", "error"}` (version ≥ 5) or the bare
//! result (older versions). Card and note ids are integers as in Anki: imported cards keep their
//! Anki ids, others get one when first named here.
//!
//! Supported actions (documented in `docs/api/learn.md`): `version`, `requestPermission`,
//! `deckNames`, `deckNamesAndIds`, `createDeck`, `deleteDecks`, `modelNames`, `modelNamesAndIds`,
//! `modelFieldNames`, `addNote`, `addNotes`, `canAddNotes`, `updateNoteFields`, `findNotes`,
//! `findCards`, `cardsInfo`, `notesInfo`, `cardsToNotes`, `getTags`, `addTags`, `removeTags`,
//! `suspend`, `unsuspend`, `suspended`, `areSuspended`, `areDue`, `getIntervals`, `answerCards`,
//! `guiBrowse`, `guiDeckReview`, `guiCurrentCard` (no card), `sync` (refused: no `AnkiWeb`), `multi`.

use super::fsrs::Rating;
use super::store::{self, NewNote};
use super::template::strip_html;
use super::{int, Env};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// The actions answered.
pub const ACTIONS: &[&str] = &[
    "version",
    "requestPermission",
    "deckNames",
    "deckNamesAndIds",
    "createDeck",
    "deleteDecks",
    "modelNames",
    "modelNamesAndIds",
    "modelFieldNames",
    "addNote",
    "addNotes",
    "canAddNotes",
    "updateNoteFields",
    "findNotes",
    "findCards",
    "cardsInfo",
    "notesInfo",
    "cardsToNotes",
    "getTags",
    "addTags",
    "removeTags",
    "suspend",
    "unsuspend",
    "suspended",
    "areSuspended",
    "areDue",
    "getIntervals",
    "answerCards",
    "guiBrowse",
    "guiDeckReview",
    "guiCurrentCard",
    "sync",
    "multi",
];

/// Setting: the API key `AnkiConnect` clients send as `key`.
pub const KEY_SETTING: &str = "learn.ankiconnect.key";

/// A side effect the window should show (`guiBrowse`, `guiDeckReview`).
#[derive(Debug, Clone, PartialEq)]
pub enum Gui {
    /// Open the card browser with a search.
    Browse(String),
    /// Start reviewing a deck.
    Review(String),
}

/// Integer id of a note (assigned on first use).
fn note_num(conn: &Connection, id: &str) -> Result<i64> {
    num(conn, "card_notes", id)
}

/// Integer id of a card (assigned on first use).
fn card_num(conn: &Connection, id: &str) -> Result<i64> {
    num(conn, "cards", id)
}

fn num(conn: &Connection, table: &str, id: &str) -> Result<i64> {
    let have: Option<Option<i64>> = conn
        .query_row(
            &format!("SELECT anki_id FROM {table} WHERE id = ?1"),
            [id],
            |r| r.get(0),
        )
        .optional()?;
    match have {
        Some(Some(n)) => Ok(n),
        Some(None) => {
            // the ULID's millisecond part, moved on until free
            let ms = ulid::Ulid::from_string(id.split_once('_').map_or(id, |p| p.1))
                .map_or(0, |u| i64::try_from(u.timestamp_ms()).unwrap_or(0));
            let mut n = ms.max(1);
            loop {
                let taken: bool = conn.query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE anki_id = ?1)"),
                    [n],
                    |r| r.get(0),
                )?;
                if !taken {
                    break;
                }
                n += 1;
            }
            conn.execute(
                &format!("UPDATE {table} SET anki_id = ?2 WHERE id = ?1"),
                params![id, n],
            )?;
            Ok(n)
        }
        None => Err(crate::Error::NotFound(id.into())),
    }
}

fn by_num(conn: &Connection, table: &str, n: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            &format!("SELECT id FROM {table} WHERE anki_id = ?1"),
            [n],
            |r| r.get(0),
        )
        .optional()?)
}

fn deck_num(conn: &Connection, id: &str) -> Result<i64> {
    let have: Option<i64> =
        conn.query_row("SELECT anki_id FROM decks WHERE id = ?1", [id], |r| {
            r.get(0)
        })?;
    if let Some(n) = have {
        return Ok(n);
    }
    let n = 1 + conn.query_row("SELECT coalesce(max(anki_id), 1) FROM decks", [], |r| {
        r.get::<_, i64>(0)
    })?;
    conn.execute(
        "UPDATE decks SET anki_id = ?2 WHERE id = ?1",
        params![id, n],
    )?;
    Ok(n)
}

fn ids(v: &Value) -> Vec<i64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

fn strs(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        Value::String(s) => s.split_whitespace().map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

type R = std::result::Result<Value, String>;

/// Answer one request. `gui` collects what the window should show.
pub fn handle(conn: &Connection, env: &Env, req: &Value, gui: &mut Vec<Gui>) -> Value {
    let version = req["version"].as_i64().unwrap_or(4);
    let key = crate::db::get_setting(conn, KEY_SETTING).ok().flatten();
    let action = req["action"].as_str().unwrap_or_default();
    let res: R = if let Some(k) = key
        .as_ref()
        .and_then(Value::as_str)
        .filter(|k| !k.is_empty())
    {
        if action != "requestPermission" && req["key"].as_str() != Some(k) {
            Err("valid api key must be provided".into())
        } else {
            act(conn, env, action, &req["params"], gui)
        }
    } else {
        act(conn, env, action, &req["params"], gui)
    };
    if version <= 4 {
        return res.unwrap_or_else(|e| json!({"error": e}));
    }
    match res {
        Ok(v) => json!({"result": v, "error": null}),
        Err(e) => json!({"result": null, "error": e}),
    }
}

fn e(err: impl std::fmt::Display) -> String {
    err.to_string()
}

#[allow(clippy::too_many_lines, reason = "one arm per action")]
fn act(conn: &Connection, env: &Env, action: &str, p: &Value, gui: &mut Vec<Gui>) -> R {
    match action {
        "version" => Ok(json!(6)),
        "requestPermission" => {
            Ok(json!({"permission": "granted", "requireApikey": true, "version": 6}))
        }
        "deckNames" => Ok(json!(store::list_decks(conn, env)
            .map_err(e)?
            .into_iter()
            .map(|d| d.name)
            .collect::<Vec<_>>())),
        "deckNamesAndIds" => {
            let mut m = serde_json::Map::new();
            for d in store::list_decks(conn, env).map_err(e)? {
                m.insert(d.name, json!(deck_num(conn, &d.id).map_err(e)?));
            }
            Ok(Value::Object(m))
        }
        "createDeck" => {
            let name = p["deck"].as_str().ok_or("deck is missing")?;
            let id = store::create_deck(conn, name, env.now).map_err(e)?;
            Ok(json!(deck_num(conn, &id).map_err(e)?))
        }
        "deleteDecks" => {
            if p["cardsToo"].as_bool() != Some(true) {
                return Err("since Anki 2.1.28 it's not possible to delete decks without deleting cards as well".into());
            }
            for name in strs(&p["decks"]) {
                if let Some(id) = store::deck_by_name(conn, &name).map_err(e)? {
                    store::delete_deck(conn, &id).map_err(e)?;
                }
            }
            Ok(Value::Null)
        }
        "modelNames" => Ok(json!(store::list_note_types(conn)
            .map_err(e)?
            .into_iter()
            .map(|t| t.name)
            .collect::<Vec<_>>())),
        "modelNamesAndIds" => {
            let mut m = serde_json::Map::new();
            for (i, t) in store::list_note_types(conn)
                .map_err(e)?
                .into_iter()
                .enumerate()
            {
                let anki: Option<i64> = conn
                    .query_row(
                        "SELECT anki_id FROM note_types WHERE id = ?1",
                        [&t.id],
                        |r| r.get(0),
                    )
                    .map_err(e)?;
                m.insert(t.name, json!(anki.unwrap_or(1_000 + int(i))));
            }
            Ok(Value::Object(m))
        }
        "modelFieldNames" => {
            let name = p["modelName"].as_str().ok_or("modelName is missing")?;
            let id = store::find_note_type(conn, name)
                .map_err(e)?
                .ok_or("model was not found")?;
            Ok(json!(store::note_type(conn, &id).map_err(e)?.fields))
        }
        "addNote" => add_note(conn, env, &p["note"]).map(|n| json!(n)),
        "addNotes" => Ok(json!(p["notes"]
            .as_array()
            .map(|ns| ns
                .iter()
                .map(|n| add_note(conn, env, n).ok())
                .collect::<Vec<_>>())
            .unwrap_or_default())),
        "canAddNotes" => Ok(json!(p["notes"]
            .as_array()
            .map(|ns| ns
                .iter()
                .map(|n| can_add(conn, n).is_ok())
                .collect::<Vec<_>>())
            .unwrap_or_default())),
        "updateNoteFields" => {
            let n = &p["note"];
            let nid = n["id"].as_i64().ok_or("note id is missing")?;
            let id = by_num(conn, "card_notes", nid)
                .map_err(e)?
                .ok_or("note was not found")?;
            let (nt, fields): (String, String) = conn
                .query_row(
                    "SELECT note_type_id, fields_json FROM card_notes WHERE id = ?1",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(e)?;
            let t = store::note_type(conn, &nt).map_err(e)?;
            let mut fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
            fields.resize(t.fields.len(), String::new());
            if let Some(o) = n["fields"].as_object() {
                for (k, v) in o {
                    if let Some(i) = t.fields.iter().position(|f| f == k) {
                        fields[i] = v.as_str().unwrap_or_default().to_string();
                    }
                }
            }
            store::update_note(conn, &id, &fields, None, env.now).map_err(e)?;
            Ok(Value::Null)
        }
        "findNotes" => {
            let q = p["query"].as_str().unwrap_or_default();
            let ids = super::search::find_notes(conn, env, q).map_err(e)?;
            Ok(json!(ids
                .iter()
                .map(|i| note_num(conn, i))
                .collect::<Result<Vec<_>>>()
                .map_err(e)?))
        }
        "findCards" | "guiBrowse" => {
            let q = p["query"].as_str().unwrap_or_default();
            let ids = super::search::find_cards(conn, env, q).map_err(e)?;
            if action == "guiBrowse" {
                gui.push(Gui::Browse(q.to_string()));
            }
            Ok(json!(ids
                .iter()
                .map(|i| card_num(conn, i))
                .collect::<Result<Vec<_>>>()
                .map_err(e)?))
        }
        "cardsInfo" => {
            let mut out = Vec::new();
            for n in ids(&p["cards"]) {
                match by_num(conn, "cards", n).map_err(e)? {
                    Some(id) => out.push(card_info(conn, env, &id).map_err(e)?),
                    None => out.push(json!({})),
                }
            }
            Ok(json!(out))
        }
        "notesInfo" => {
            let mut out = Vec::new();
            for n in ids(&p["notes"]) {
                match by_num(conn, "card_notes", n).map_err(e)? {
                    Some(id) => out.push(note_info(conn, &id).map_err(e)?),
                    None => out.push(json!({})),
                }
            }
            Ok(json!(out))
        }
        "cardsToNotes" => {
            let mut out = Vec::new();
            for n in ids(&p["cards"]) {
                if let Some(id) = by_num(conn, "cards", n).map_err(e)? {
                    let note: String = conn
                        .query_row("SELECT card_note_id FROM cards WHERE id = ?1", [&id], |r| {
                            r.get(0)
                        })
                        .map_err(e)?;
                    let x = note_num(conn, &note).map_err(e)?;
                    if !out.contains(&x) {
                        out.push(x);
                    }
                }
            }
            Ok(json!(out))
        }
        "getTags" => {
            let mut tags: Vec<String> = Vec::new();
            let mut st = conn
                .prepare("SELECT tags FROM card_notes WHERE accepted_at IS NOT NULL")
                .map_err(e)?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(e)?;
            for t in rows {
                for x in t.map_err(e)?.split_whitespace() {
                    if !tags.iter().any(|y| y == x) {
                        tags.push(x.to_string());
                    }
                }
            }
            tags.sort();
            Ok(json!(tags))
        }
        "addTags" | "removeTags" => {
            let add = action == "addTags";
            let given = strs(&p["tags"]);
            for n in ids(&p["notes"]) {
                if let Some(id) = by_num(conn, "card_notes", n).map_err(e)? {
                    let tags: String = conn
                        .query_row("SELECT tags FROM card_notes WHERE id = ?1", [&id], |r| {
                            r.get(0)
                        })
                        .map_err(e)?;
                    let next = if add {
                        format!("{tags} {}", given.join(" "))
                    } else {
                        tags.split_whitespace()
                            .filter(|t| !given.iter().any(|g| g.eq_ignore_ascii_case(t)))
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    conn.execute(
                        "UPDATE card_notes SET tags = ?2, updated_at = ?3 WHERE id = ?1",
                        params![id, store::normalize_tags(&next), env.now],
                    )
                    .map_err(e)?;
                }
            }
            Ok(Value::Null)
        }
        "suspend" | "unsuspend" => {
            let mut changed = false;
            for n in ids(&p["cards"]) {
                if let Some(id) = by_num(conn, "cards", n).map_err(e)? {
                    store::suspend(conn, &id, action == "suspend").map_err(e)?;
                    changed = true;
                }
            }
            Ok(json!(changed))
        }
        "suspended" => {
            let n = p["card"].as_i64().ok_or("card is missing")?;
            let id = by_num(conn, "cards", n)
                .map_err(e)?
                .ok_or("card was not found")?;
            Ok(json!(store::card(conn, &id).map_err(e)?.suspended))
        }
        "areSuspended" | "areDue" | "getIntervals" => {
            let mut out = Vec::new();
            for n in ids(&p["cards"]) {
                let Some(id) = by_num(conn, "cards", n).map_err(e)? else {
                    out.push(Value::Null);
                    continue;
                };
                let c = store::card(conn, &id).map_err(e)?;
                out.push(match action {
                    "areSuspended" => json!(c.suspended),
                    "areDue" => {
                        let due = match c.sched.state {
                            super::State::Review => {
                                c.sched.due_at.is_some_and(|d| d < env.tomorrow_start())
                            }
                            super::State::New => false,
                            _ => c.sched.due_at.is_some_and(|d| d <= env.now),
                        };
                        json!(due)
                    }
                    _ => {
                        #[allow(clippy::cast_possible_truncation, reason = "days")]
                        let d = c.sched.interval_days.round() as i64;
                        json!(d)
                    }
                });
            }
            Ok(json!(out))
        }
        "answerCards" => {
            let mut out = Vec::new();
            for a in p["answers"].as_array().cloned().unwrap_or_default() {
                let ok = (|| -> Option<()> {
                    let id = by_num(conn, "cards", a["cardId"].as_i64()?).ok()??;
                    let g = Rating::from_i64(a["ease"].as_i64()?)?;
                    store::answer(conn, env, &id, g, None, false)
                        .ok()
                        .map(|_| ())
                })();
                out.push(json!(ok.is_some()));
            }
            Ok(json!(out))
        }
        "guiDeckReview" => {
            let name = p["name"].as_str().ok_or("name is missing")?;
            store::deck_by_name(conn, name)
                .map_err(e)?
                .ok_or("deck was not found")?;
            gui.push(Gui::Review(name.to_string()));
            Ok(json!(true))
        }
        "guiCurrentCard" => Ok(Value::Null),
        "sync" => Err("CORTEX does not sync with AnkiWeb; export a deck as .apkg instead".into()),
        "multi" => {
            let mut out = Vec::new();
            for a in p["actions"].as_array().cloned().unwrap_or_default() {
                let r = act(
                    conn,
                    env,
                    a["action"].as_str().unwrap_or_default(),
                    &a["params"],
                    gui,
                );
                out.push(match r {
                    Ok(v) => json!({"result": v, "error": null}),
                    Err(err) => json!({"result": null, "error": err}),
                });
            }
            Ok(json!(out))
        }
        other => Err(format!("unsupported action {other}")),
    }
}

fn can_add(
    conn: &Connection,
    n: &Value,
) -> std::result::Result<(String, String, Vec<String>), String> {
    let deck = n["deckName"].as_str().ok_or("deckName is missing")?;
    let model = n["modelName"].as_str().ok_or("modelName is missing")?;
    let nt = store::find_note_type(conn, model)
        .map_err(e)?
        .ok_or("model was not found")?;
    let t = store::note_type(conn, &nt).map_err(e)?;
    let mut fields = vec![String::new(); t.fields.len()];
    if let Some(o) = n["fields"].as_object() {
        for (k, v) in o {
            if let Some(i) = t.fields.iter().position(|f| f == k) {
                fields[i] = v.as_str().unwrap_or_default().to_string();
            }
        }
    }
    if strip_html(fields.first().map_or("", String::as_str))
        .trim()
        .is_empty()
    {
        return Err("cannot create note because it is empty".into());
    }
    let allow = n["options"]["allowDuplicate"].as_bool().unwrap_or(false);
    if !allow {
        let first = fields.first().cloned().unwrap_or_default();
        let dup: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM card_notes WHERE note_type_id = ?1 AND rejected_at IS NULL
                   AND json_extract(fields_json, '$[0]') = ?2)",
                params![nt, first],
                |r| r.get(0),
            )
            .map_err(e)?;
        if dup {
            return Err("cannot create note because it is a duplicate".into());
        }
    }
    Ok((deck.to_string(), nt, fields))
}

fn add_note(conn: &Connection, env: &Env, n: &Value) -> std::result::Result<i64, String> {
    let (deck, nt, fields) = can_add(conn, n)?;
    let deck_id = store::create_deck(conn, &deck, env.now).map_err(e)?;
    let (id, _) = store::add_note(
        conn,
        &NewNote {
            note_type: nt,
            deck_id,
            fields,
            tags: strs(&n["tags"]).join(" "),
            source: None,
            quote: None,
            created_by: "user".into(),
        },
        env.now,
    )
    .map_err(e)?;
    note_num(conn, &id).map_err(e)
}

fn fields_obj(names: &[String], values: &[String]) -> Value {
    let mut m = serde_json::Map::new();
    for (i, f) in names.iter().enumerate() {
        m.insert(
            f.clone(),
            json!({"value": values.get(i).cloned().unwrap_or_default(), "order": i}),
        );
    }
    Value::Object(m)
}

fn note_info(conn: &Connection, id: &str) -> Result<Value> {
    let (nt, fields, tags, created): (String, String, String, i64) = conn.query_row(
        "SELECT note_type_id, fields_json, tags, updated_at FROM card_notes WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let t = store::note_type(conn, &nt)?;
    let fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
    let cards: Vec<String> = conn
        .prepare("SELECT id FROM cards WHERE card_note_id = ?1 ORDER BY ord")?
        .query_map([id], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(json!({
        "noteId": note_num(conn, id)?,
        "modelName": t.name,
        "tags": tags.split_whitespace().collect::<Vec<_>>(),
        "fields": fields_obj(&t.fields, &fields),
        "cards": cards.iter().map(|c| card_num(conn, c)).collect::<Result<Vec<_>>>()?,
        "mod": created / 1000,
    }))
}

fn card_info(conn: &Connection, env: &Env, id: &str) -> Result<Value> {
    let r = store::render(conn, env, id)?;
    let c = store::card(conn, id)?;
    let (nt, fields): (String, String) = conn.query_row(
        "SELECT note_type_id, fields_json FROM card_notes WHERE id = ?1",
        [&c.note_id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let t = store::note_type(conn, &nt)?;
    let fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
    let (ty, queue) = match c.sched.state {
        super::State::New => (0, 0),
        super::State::Learning => (1, 1),
        super::State::Review => (2, 2),
        super::State::Relearning => (3, 1),
    };
    let queue = if c.suspended { -1 } else { queue };
    #[allow(clippy::cast_possible_truncation, reason = "days and permille")]
    Ok(json!({
        "cardId": card_num(conn, id)?,
        "note": note_num(conn, &c.note_id)?,
        "deckName": r.deck,
        "modelName": t.name,
        "fieldOrder": 0,
        "fields": fields_obj(&t.fields, &fields),
        "question": r.question,
        "answer": r.answer,
        "css": r.css,
        "ord": c.ord,
        "type": ty,
        "queue": queue,
        "due": c.sched.due_at.map_or(0, |d| env.days.day_of(d) - env.today()),
        "interval": c.sched.interval_days.round() as i64,
        "factor": c.sched.ease.map_or(0, |x| (x * 1000.0).round() as i64),
        "reps": c.sched.reps,
        "lapses": c.sched.lapses,
        "left": 0,
        "mod": c.sched.last_review_at.unwrap_or(0) / 1000,
    }))
}
