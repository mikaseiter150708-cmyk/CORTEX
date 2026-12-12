//! Anki packages (15 A7): `.apkg` (decks) and `.colpkg` (a whole collection) in, `.apkg` (one
//! deck with its subdecks) out — notes, cards with their scheduling state, the review history
//! and the media.
//!
//! Format: a zip with `collection.anki21` or `collection.anki2` (SQLite, Anki schema 11: tables
//! `col`, `notes`, `cards`, `revlog`, `graves`; note types, decks and options as JSON in `col`), a
//! `media` file mapping `"0"` → file name, and the media as files `0`, `1`, …. Anki 2.1.50+ by
//! default writes `collection.anki21b`: the same SQLite, zstd-compressed, in schema 18, where note
//! types, fields, templates, decks and deck options live in their own tables with protobuf
//! `config` blobs; the `media` list is a zstd-compressed protobuf and every media file is
//! zstd-compressed. Such a package is read here too (its stub `collection.anki2`, which only asks
//! for a newer Anki, is ignored). Exports are schema 11, which every Anki imports.
//!
//! Scheduling is carried over day for day: Anki counts review due dates in days since the
//! collection's creation (`col.crt`); the importer turns "due in n days from Anki's today" into
//! "due at the start of our day today + n", so what is due today in Anki is due today here.

#![allow(
    clippy::type_complexity,
    clippy::match_same_arms,
    reason = "rows of Anki's tables as tuples; Anki's states spelled out one by one"
)]

use super::fsrs::{Memory, Params, Rating};
use super::sched::State;
use super::store;
use super::{int, invalid, media, Env};
use crate::ids::new_id;
use crate::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

/// What an import brought.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct Imported {
    /// `lim_…`.
    pub import_id: String,
    /// Decks created or reused.
    pub decks: usize,
    /// Note types created.
    pub note_types: usize,
    /// Notes.
    pub notes: usize,
    /// Cards.
    pub cards: usize,
    /// Review log rows.
    pub reviews: usize,
    /// Media files.
    pub media: usize,
    /// Notes skipped because the same note (guid) is already here.
    pub duplicates: usize,
}

#[allow(clippy::needless_pass_by_value, reason = "used as a map_err function")]
fn zerr(e: zip::result::ZipError) -> Error {
    invalid(format!("not an Anki package: {e}"))
}

/// The schema-11 tables (as Anki 2.1 creates them).
pub const SCHEMA_11: &str = "
CREATE TABLE col (id integer primary key, crt integer not null, mod integer not null, scm integer not null,
  ver integer not null, dty integer not null, usn integer not null, ls integer not null, conf text not null,
  models text not null, decks text not null, dconf text not null, tags text not null);
CREATE TABLE notes (id integer primary key, guid text not null, mid integer not null, mod integer not null,
  usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null,
  flags integer not null, data text not null);
CREATE TABLE cards (id integer primary key, nid integer not null, did integer not null, ord integer not null,
  mod integer not null, usn integer not null, type integer not null, queue integer not null, due integer not null,
  ivl integer not null, factor integer not null, reps integer not null, lapses integer not null,
  left integer not null, odue integer not null, odid integer not null, flags integer not null, data text not null);
CREATE TABLE revlog (id integer primary key, cid integer not null, usn integer not null, ease integer not null,
  ivl integer not null, lastIvl integer not null, factor integer not null, time integer not null, type integer not null);
CREATE TABLE graves (usn integer not null, oid integer not null, type integer not null);
CREATE INDEX ix_notes_usn on notes (usn);
CREATE INDEX ix_cards_usn on cards (usn);
CREATE INDEX ix_revlog_usn on revlog (usn);
CREATE INDEX ix_cards_nid on cards (nid);
CREATE INDEX ix_cards_sched on cards (did, queue, due);
CREATE INDEX ix_revlog_cid on revlog (cid);
CREATE INDEX ix_notes_csum on notes (csum);";

/// A temporary file that is removed when dropped.
struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("anki2-journal"));
    }
}

fn temp_in(dir: &Path) -> Result<Temp> {
    std::fs::create_dir_all(dir)?;
    Ok(Temp(dir.join(format!("{}.anki2", new_id("tmp")))))
}

// ---------------------------------------------------------------- import

/// Import an `.apkg` or `.colpkg` (bytes) into the record. `tmp` is a private folder for the
/// unpacked collection (removed afterwards).
#[allow(clippy::too_many_lines, reason = "one pass over the collection")]
pub fn import(
    conn: &Connection,
    env: &Env,
    bytes: &[u8],
    file_name: &str,
    tmp: &Path,
) -> Result<Imported> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(zerr)?;
    let names: Vec<String> = z
        .file_names()
        .filter_map(|n| n.ok().map(std::borrow::Cow::into_owned))
        .collect();
    // newest first: a package with anki21b carries a stub in anki2 that only says "update Anki",
    // and a package with anki21 a stub in anki2 likewise
    let coll = [
        "collection.anki21b",
        "collection.anki21",
        "collection.anki2",
    ]
    .into_iter()
    .find(|n| names.iter().any(|x| x == n));
    let Some(coll) = coll else {
        return Err(invalid("not an Anki package: no collection inside"));
    };
    let newest = coll == "collection.anki21b";
    let file = temp_in(tmp)?;
    {
        let mut entry = z.by_name(coll).map_err(zerr)?;
        let mut out = std::fs::File::create(&file.0)?;
        if newest {
            zstd::stream::copy_decode(&mut entry, &mut out)
                .map_err(|e| invalid(format!("the Anki collection could not be unpacked: {e}")))?;
        } else {
            std::io::copy(&mut entry, &mut out)?;
        }
    }
    let media_map: HashMap<String, String> = match z.by_name("media") {
        Ok(mut m) => {
            let mut raw = Vec::new();
            m.read_to_end(&mut raw)?;
            media_list(&raw)
        }
        Err(_) => HashMap::new(),
    };
    let src = Connection::open(&file.0)?;
    // schema 18 compares names with Anki's own collation; plain case-insensitive order is enough to read
    src.create_collation("unicase", |a, b| a.to_lowercase().cmp(&b.to_lowercase()))?;
    let kind = if file_name.to_lowercase().ends_with(".colpkg") {
        "colpkg"
    } else {
        "apkg"
    };
    let import_id = new_id("lim");
    conn.execute(
        "INSERT INTO learn_imports(id, kind, file_name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![import_id, kind, file_name, env.now],
    )?;
    let mut out = Imported {
        import_id: import_id.clone(),
        ..Imported::default()
    };
    let (crt, models, decks, dconf): (i64, String, String, String) = src.query_row(
        "SELECT crt, models, decks, dconf FROM col LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    // schema 18 keeps these columns empty and the data in its own tables: read them into the
    // schema-11 shape, so one import path serves both
    let has_table = |t: &str| -> Result<bool> {
        Ok(src.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            [t],
            |r| r.get(0),
        )?)
    };
    let (models, decks, dconf): (Value, Value, Value) =
        if models.trim().is_empty() && has_table("notetypes")? {
            schema18::read(&src)?
        } else {
            (
                serde_json::from_str(&models)?,
                serde_json::from_str(&decks)?,
                serde_json::from_str(&dconf).unwrap_or(Value::Null),
            )
        };
    // Anki's "today" in days since crt
    let anki_today = (env.now / 1000 - crt).div_euclid(86_400);
    // ---- note types
    let mut nt_map: HashMap<i64, (String, usize)> = HashMap::new();
    if let Some(ms) = models.as_object() {
        for m in ms.values() {
            let mid = m["id"].as_i64().unwrap_or_default();
            let name = m["name"].as_str().unwrap_or("Imported").to_string();
            let fields: Vec<String> = m["flds"]
                .as_array()
                .map(|f| {
                    f.iter()
                        .filter_map(|x| x["name"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let templates: Vec<store::Tpl> = m["tmpls"]
                .as_array()
                .map(|t| {
                    t.iter()
                        .map(|x| store::Tpl {
                            name: x["name"].as_str().unwrap_or("Card").to_string(),
                            qfmt: x["qfmt"].as_str().unwrap_or_default().to_string(),
                            afmt: x["afmt"].as_str().unwrap_or_default().to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let css = m["css"].as_str().unwrap_or_default();
            let is_io = name.contains("Image Occlusion") && fields.iter().any(|f| f == "Occlusion");
            let kind = if is_io {
                "image_occlusion"
            } else if m["type"].as_i64() == Some(1) {
                "cloze"
            } else {
                "standard"
            };
            // reuse a note type imported before (same Anki id) or an identical built-in
            let existing: Option<String> = conn
                .query_row("SELECT id FROM note_types WHERE anki_id = ?1", [mid], |r| {
                    r.get(0)
                })
                .optional()?;
            let builtin = store::list_note_types(conn)?.into_iter().find(|t| {
                t.id.len() < 20 && t.name == name && t.fields == fields && t.templates == templates
            });
            let id = match (existing, builtin) {
                (Some(id), _) => id,
                (None, Some(b)) => b.id,
                (None, None) => {
                    let id = store::create_note_type(
                        conn, &name, &fields, &templates, css, kind, env.now,
                    )?;
                    conn.execute(
                        "UPDATE note_types SET anki_id = ?2 WHERE id = ?1",
                        params![id, mid],
                    )?;
                    out.note_types += 1;
                    id
                }
            };
            nt_map.insert(mid, (id, fields.len()));
        }
    }
    // ---- decks (with their options)
    let mut deck_map: HashMap<i64, String> = HashMap::new();
    let used: Vec<i64> = src
        .prepare(
            "SELECT DISTINCT did FROM cards UNION SELECT DISTINCT odid FROM cards WHERE odid <> 0",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    if let Some(ds) = decks.as_object() {
        for d in ds.values() {
            let did = d["id"].as_i64().unwrap_or_default();
            let name = d["name"]
                .as_str()
                .unwrap_or("Imported")
                .replace('\u{1f}', "::");
            if d["dyn"].as_i64().unwrap_or(0) != 0 || (name == "Default" && !used.contains(&did)) {
                continue;
            }
            let id = store::create_deck(conn, &name, env.now)?;
            conn.execute(
                "UPDATE decks SET anki_id = ?2 WHERE id = ?1 AND anki_id IS NULL",
                params![id, did],
            )?;
            if let Some(conf) = d["conf"].as_i64().and_then(|c| dconf.get(c.to_string())) {
                store::set_deck_config(conn, &id, &config_from_anki(conf))?;
            }
            deck_map.insert(did, id);
            out.decks += 1;
        }
    }
    let fallback = match deck_map.values().next() {
        Some(d) => d.clone(),
        None => store::create_deck(conn, "Imported", env.now)?,
    };
    // ---- notes
    let mut note_map: HashMap<i64, Option<String>> = HashMap::new();
    let first_deck: HashMap<i64, i64> = src
        .prepare("SELECT nid, CASE WHEN odid <> 0 THEN odid ELSE did END FROM cards GROUP BY nid")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    {
        let mut st = src.prepare("SELECT id, guid, mid, tags, flds FROM notes")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let (nid, guid, mid, tags, flds): (i64, String, i64, String, String) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            let dup: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM card_notes WHERE anki_guid = ?1)",
                [&guid],
                |r| r.get(0),
            )?;
            if dup {
                out.duplicates += 1;
                note_map.insert(nid, None);
                continue;
            }
            let Some((nt, nf)) = nt_map.get(&mid).cloned() else {
                continue;
            };
            let mut fields: Vec<String> = flds.split('\u{1f}').map(str::to_string).collect();
            fields.resize(nf, String::new());
            let deck = first_deck
                .get(&nid)
                .and_then(|d| deck_map.get(d))
                .cloned()
                .unwrap_or_else(|| fallback.clone());
            let id = new_id("cnt");
            conn.execute(
                "INSERT INTO card_notes(id, note_type_id, deck_id, fields_json, tags, created_by, accepted_at,
                   anki_guid, import_id, created_at, updated_at, anki_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'import', ?6, ?7, ?8, ?9, ?6,
                   CASE WHEN EXISTS(SELECT 1 FROM card_notes WHERE anki_id = ?10) THEN NULL ELSE ?10 END)",
                params![
                    id,
                    nt,
                    deck,
                    serde_json::to_string(&fields)?,
                    store::normalize_tags(&tags),
                    env.now,
                    guid,
                    import_id,
                    nid.min(env.now),
                    nid
                ],
            )?;
            note_map.insert(nid, Some(id));
            out.notes += 1;
        }
    }
    // ---- cards
    let mut card_map: HashMap<i64, (String, String)> = HashMap::new(); // anki id → (crd, deck)
    {
        let mut st = src.prepare(
            "SELECT id, nid, did, ord, type, queue, due, ivl, factor, reps, lapses, left, odue, odid, flags, data FROM cards",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let cid: i64 = r.get(0)?;
            let nid: i64 = r.get(1)?;
            let Some(Some(note)) = note_map.get(&nid).cloned() else {
                continue;
            };
            let (
                did,
                ord,
                ty,
                queue,
                mut due,
                ivl,
                factor,
                reps,
                lapses,
                left,
                odue,
                odid,
                flags,
                data,
            ): (
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                String,
            ) = (
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
                r.get(12)?,
                r.get(13)?,
                r.get(14)?,
                r.get::<_, Option<String>>(15)?.unwrap_or_default(),
            );
            if odid != 0 && odue != 0 {
                due = odue; // in a filtered deck in Anki: back to its home schedule
            }
            let state = match ty {
                1 => State::Learning,
                2 => State::Review,
                3 => State::Relearning,
                _ => State::New,
            };
            let day_due = |d: i64| env.days.start_of(env.today() + (d - anki_today));
            let due_at = match (state, queue) {
                (State::New, _) => None,
                (_, 1) => Some(due * 1000),
                (State::Learning | State::Relearning, 3) => Some(day_due(due)),
                (State::Learning | State::Relearning, _) if due > 1_000_000_000 => Some(due * 1000),
                (State::Learning | State::Relearning, _) => Some(day_due(due)),
                _ => Some(day_due(due)),
            };
            let cd: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
            let (s, d) = (cd["s"].as_f64(), cd["d"].as_f64());
            let steps_len = 2i64;
            let step = if matches!(state, State::Learning | State::Relearning) {
                (steps_len - (left % 1000)).clamp(0, steps_len - 1)
            } else {
                0
            };
            let id = new_id("crd");
            let buried = matches!(queue, -2 | -3).then(|| env.tomorrow_start());
            #[allow(clippy::cast_precision_loss, reason = "days and ease")]
            conn.execute(
                "INSERT INTO cards(id, card_note_id, ord, state, due_at, step, stability, difficulty, interval_days,
                   ease, reps, lapses, suspended, buried_until, flagged, anki_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                   CASE WHEN EXISTS(SELECT 1 FROM cards WHERE anki_id = ?16) THEN NULL ELSE ?16 END)",
                params![
                    id,
                    note,
                    ord,
                    state.as_str(),
                    due_at,
                    step,
                    s,
                    d,
                    ivl.max(0) as f64,
                    (factor > 0).then(|| factor as f64 / 1000.0),
                    reps,
                    lapses,
                    i64::from(queue == -1),
                    buried,
                    flags & 7,
                    cid
                ],
            )?;
            let deck = deck_map
                .get(&if odid != 0 { odid } else { did })
                .cloned()
                .unwrap_or_else(|| fallback.clone());
            card_map.insert(cid, (id, deck));
            out.cards += 1;
        }
    }
    // ---- review log
    {
        let mut st =
            src.prepare("SELECT id, cid, ease, ivl, time, type FROM revlog ORDER BY cid, id")?;
        let mut rows = st.query([])?;
        let mut last: Option<(i64, i64)> = None; // (cid, day of last review)
        while let Some(r) = rows.next()? {
            let (rid, cid, ease, ivl, time, ty): (i64, i64, i64, i64, i64, i64) = (
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            );
            let Some((card, _)) = card_map.get(&cid) else {
                continue;
            };
            if !(1..=4).contains(&ease) || ty > 3 {
                continue;
            }
            let first = last.is_none_or(|(c, _)| c != cid);
            let day = env.days.day_of(rid);
            #[allow(clippy::cast_precision_loss, reason = "days")]
            let elapsed = if first {
                0.0
            } else {
                (day - last.map_or(day, |l| l.1)).max(0) as f64
            };
            let before = match ty {
                0 if first => "new",
                0 => "learning",
                1 => "review",
                2 => "relearning",
                _ => "review",
            };
            #[allow(clippy::cast_precision_loss, reason = "days")]
            conn.execute(
                "INSERT INTO reviews(id, card_id, rating, reviewed_at, elapsed_days, scheduled_days, duration_ms,
                   state_before, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    new_id("rev"),
                    card,
                    ease,
                    rid,
                    elapsed,
                    ivl.max(0) as f64,
                    time,
                    before,
                    if ty == 3 { "cram" } else { "import" }
                ],
            )?;
            if ty != 3 {
                last = Some((cid, day));
            }
            out.reviews += 1;
        }
    }
    // ---- memory states the package did not carry: replay the history with FSRS
    fill_memory(conn, env, &import_id)?;
    // ---- media
    for (num, name) in &media_map {
        let Ok(mut f) = z.by_name(num) else { continue };
        if f.size() > 64 * 1024 * 1024 {
            continue;
        }
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        // the newest packages compress every media file with zstd (its magic number first)
        if buf.starts_with(&ZSTD_MAGIC) {
            match zstd::stream::decode_all(buf.as_slice()) {
                Ok(b) => buf = b,
                Err(_) => continue,
            }
        }
        if media::put(conn, name, &buf, env.now).is_ok() {
            out.media += 1;
        }
    }
    conn.execute(
        "UPDATE learn_imports SET counts_json = ?2 WHERE id = ?1",
        params![import_id, serde_json::to_string(&out)?],
    )?;
    Ok(out)
}

/// The four bytes every zstd frame starts with.
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// The package's `media` list: JSON `{"0": "name"}` (older packages) or, in the newest ones, a
/// zstd-compressed protobuf `MediaEntries { repeated MediaEntry entries = 1 }` with
/// `MediaEntry { string name = 1; uint32 size = 2; bytes sha1 = 3 }`, where the n-th entry is the
/// zip member `n`.
fn media_list(raw: &[u8]) -> HashMap<String, String> {
    if let Ok(m) = serde_json::from_slice::<HashMap<String, String>>(raw) {
        return m;
    }
    let plain = if raw.starts_with(&ZSTD_MAGIC) {
        zstd::stream::decode_all(raw).unwrap_or_default()
    } else {
        raw.to_vec()
    };
    let mut out = HashMap::new();
    for (i, entry) in pb::fields(&plain)
        .into_iter()
        .filter_map(|(n, v)| (n == 1).then_some(v))
        .enumerate()
    {
        let pb::Val::Bytes(b) = entry else { continue };
        if let Some(name) = pb::string(b, 1) {
            out.insert(i.to_string(), name);
        }
    }
    out
}

/// Just enough of the protobuf wire format to read Anki's schema-18 config blobs.
mod pb {
    /// One field's value.
    #[derive(Debug, Clone, Copy)]
    pub enum Val<'a> {
        /// Varint, fixed64 or fixed32.
        Int(u64),
        /// Length-delimited: a string, bytes, a message or a packed list.
        Bytes(&'a [u8]),
    }

    fn varint(b: &[u8], at: &mut usize) -> Option<u64> {
        let mut x = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *b.get(*at)?;
            *at += 1;
            x |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(x);
            }
        }
        None
    }

    /// The fields of a message in order (a broken tail is dropped).
    #[must_use]
    pub fn fields(b: &[u8]) -> Vec<(u64, Val<'_>)> {
        let mut out = Vec::new();
        let mut at = 0usize;
        while at < b.len() {
            let Some(key) = varint(b, &mut at) else { break };
            let v = match key & 7 {
                0 => match varint(b, &mut at) {
                    Some(x) => Val::Int(x),
                    None => break,
                },
                1 => {
                    let Some(s) = b.get(at..at + 8) else { break };
                    at += 8;
                    Val::Int(u64::from_le_bytes(s.try_into().unwrap_or_default()))
                }
                2 => {
                    let Some(n) = varint(b, &mut at) else { break };
                    let Ok(n) = usize::try_from(n) else { break };
                    let Some(s) = b.get(at..at.saturating_add(n)) else {
                        break;
                    };
                    at += n;
                    Val::Bytes(s)
                }
                5 => {
                    let Some(s) = b.get(at..at + 4) else { break };
                    at += 4;
                    Val::Int(u64::from(u32::from_le_bytes(
                        s.try_into().unwrap_or_default(),
                    )))
                }
                _ => break,
            };
            out.push((key >> 3, v));
        }
        out
    }

    /// The first value of field `n` as a string.
    #[must_use]
    pub fn string(b: &[u8], n: u64) -> Option<String> {
        fields(b).into_iter().find_map(|(k, v)| match v {
            Val::Bytes(s) if k == n => Some(String::from_utf8_lossy(s).into_owned()),
            _ => None,
        })
    }

    /// The first value of field `n` as an integer.
    #[must_use]
    pub fn int(b: &[u8], n: u64) -> Option<u64> {
        fields(b).into_iter().find_map(|(k, v)| match v {
            Val::Int(x) if k == n => Some(x),
            _ => None,
        })
    }

    /// The first value of field `n` as a message.
    #[must_use]
    pub fn message(b: &[u8], n: u64) -> Option<&[u8]> {
        fields(b).into_iter().find_map(|(k, v)| match v {
            Val::Bytes(s) if k == n => Some(s),
            _ => None,
        })
    }

    /// Field `n` as a list of 32-bit floats (packed or one by one).
    #[must_use]
    pub fn floats(b: &[u8], n: u64) -> Vec<f64> {
        let mut out = Vec::new();
        for (k, v) in fields(b) {
            if k != n {
                continue;
            }
            match v {
                Val::Bytes(s) => out.extend(
                    s.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|c| f64::from(f32::from_le_bytes(*c))),
                ),
                #[allow(clippy::cast_possible_truncation, reason = "a fixed32 field")]
                Val::Int(x) => out.push(f64::from(f32::from_bits(x as u32))),
            }
        }
        out
    }
}

/// Anki schema 18 (`collection.anki21b`) read into the schema-11 JSON of `col.models`,
/// `col.decks` and `col.dconf`. Field numbers from Anki's `notetypes.proto`, `decks.proto` and
/// `deck_config.proto`.
mod schema18 {
    use super::pb;
    use crate::Result;
    use rusqlite::Connection;
    use serde_json::{json, Map, Value};

    type Blobs = Vec<(i64, String, Vec<u8>)>;

    fn rows(src: &Connection, sql: &str) -> Result<Blobs> {
        let mut st = src.prepare(sql)?;
        let v = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(v)
    }

    /// `(models, decks, dconf)` in the schema-11 shape.
    pub fn read(src: &Connection) -> Result<(Value, Value, Value)> {
        let mut models = Map::new();
        for (id, name, config) in rows(src, "SELECT id, name, config FROM notetypes")? {
            let flds: Vec<Value> = {
                let mut st = src.prepare("SELECT name FROM fields WHERE ntid = ?1 ORDER BY ord")?;
                let v: Vec<String> = st
                    .query_map([id], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
                v.into_iter().map(|n| json!({ "name": n })).collect()
            };
            let tmpls: Vec<Value> = {
                let mut st =
                    src.prepare("SELECT name, config FROM templates WHERE ntid = ?1 ORDER BY ord")?;
                let v: Vec<(String, Vec<u8>)> = st
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<std::result::Result<_, _>>()?;
                // Template.Config: q_format = 1, a_format = 2
                v.into_iter()
                    .map(|(n, c)| {
                        json!({
                            "name": n,
                            "qfmt": pb::string(&c, 1).unwrap_or_default(),
                            "afmt": pb::string(&c, 2).unwrap_or_default(),
                        })
                    })
                    .collect()
            };
            // Notetype.Config: kind = 1 (0 normal, 1 cloze), css = 3
            models.insert(
                id.to_string(),
                json!({
                    "id": id,
                    "name": name,
                    "type": pb::int(&config, 1).unwrap_or(0),
                    "css": pb::string(&config, 3).unwrap_or_default(),
                    "flds": flds,
                    "tmpls": tmpls,
                }),
            );
        }
        let mut decks = Map::new();
        for (id, name, kind) in rows(src, "SELECT id, name, kind FROM decks")? {
            // Deck.kind: normal = 1 { config_id = 1 }, filtered = 2
            let filtered = pb::message(&kind, 2).is_some();
            let conf = pb::message(&kind, 1)
                .and_then(|n| pb::int(n, 1))
                .unwrap_or(1);
            decks.insert(
                id.to_string(),
                json!({ "id": id, "name": name, "dyn": i64::from(filtered), "conf": conf }),
            );
        }
        let mut dconf = Map::new();
        for (id, name, config) in rows(src, "SELECT id, name, config FROM deck_config")? {
            // DeckConfig.Config: learn_steps = 1, relearn_steps = 2, new_per_day = 9,
            // reviews_per_day = 10, graduating_interval_good = 18, graduating_interval_easy = 19
            let mut new = Map::new();
            new.insert("delays".into(), json!(pb::floats(&config, 1)));
            let mut rev = Map::new();
            if let Some(n) = pb::int(&config, 9) {
                new.insert("perDay".into(), json!(n));
            }
            if let Some(n) = pb::int(&config, 10) {
                rev.insert("perDay".into(), json!(n));
            }
            if let (Some(g), Some(e)) = (pb::int(&config, 18), pb::int(&config, 19)) {
                new.insert("ints".into(), json!([g, e]));
            }
            dconf.insert(
                id.to_string(),
                json!({
                    "id": id,
                    "name": name,
                    "new": new,
                    "lapse": { "delays": pb::floats(&config, 2) },
                    "rev": rev,
                }),
            );
        }
        Ok((
            Value::Object(models),
            Value::Object(decks),
            Value::Object(dconf),
        ))
    }
}

/// Anki deck options (`dconf`) → ours.
fn config_from_anki(c: &Value) -> super::Config {
    let mut cfg = super::Config::default();
    let f = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>())
    };
    if let Some(d) = f(&c["new"]["delays"]) {
        cfg.learn_steps = d;
    }
    if let Some(d) = f(&c["lapse"]["delays"]) {
        cfg.relearn_steps = d;
    }
    if let Some(n) = c["new"]["perDay"].as_i64() {
        cfg.new_per_day = n;
    }
    if let Some(n) = c["rev"]["perDay"].as_i64() {
        cfg.reviews_per_day = n;
    }
    if let Some(ints) = f(&c["new"]["ints"]) {
        cfg.graduating_ivl = ints.first().copied().unwrap_or(1.0);
        cfg.easy_ivl = ints.get(1).copied().unwrap_or(4.0);
    }
    #[allow(clippy::cast_precision_loss, reason = "ease")]
    if let Some(i) = c["new"]["initialFactor"].as_i64() {
        cfg.starting_ease = i as f64 / 1000.0;
    }
    if let Some(x) = c["rev"]["ease4"].as_f64() {
        cfg.easy_bonus = x;
    }
    if let Some(x) = c["rev"]["hardFactor"].as_f64() {
        cfg.hard_mult = x;
    }
    if let Some(x) = c["rev"]["ivlFct"].as_f64() {
        cfg.ivl_modifier = x;
    }
    if let Some(x) = c["rev"]["maxIvl"].as_f64() {
        cfg.max_ivl = x;
    }
    if let Some(x) = c["lapse"]["mult"].as_f64() {
        cfg.lapse_mult = x;
    }
    if let Some(x) = c["lapse"]["minInt"].as_f64() {
        cfg.min_ivl = x;
    }
    if let Some(x) = c["lapse"]["leechFails"].as_i64() {
        cfg.leech_threshold = x;
    }
    cfg
}

/// Give studied cards without an FSRS memory one, by replaying their history (as Anki computes
/// memory states from the review log); without a history, stability = interval.
pub fn fill_memory(conn: &Connection, env: &Env, import_id: &str) -> Result<usize> {
    let p = Params::default();
    let ids: Vec<(String, f64)> = conn
        .prepare(
            "SELECT c.id, c.interval_days FROM cards c JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.import_id = ?1 AND c.state <> 'new' AND (c.stability IS NULL OR c.difficulty IS NULL)",
        )?
        .query_map([import_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut n = 0;
    for (id, ivl) in ids {
        let hist: Vec<(i64, i64)> = conn
            .prepare("SELECT rating, reviewed_at FROM reviews WHERE card_id = ?1 AND kind = 'import' ORDER BY reviewed_at")?
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut m: Option<Memory> = None;
        let mut last: Option<i64> = None;
        let mut lrt = None;
        for (g, at) in hist {
            let Some(g) = Rating::from_i64(g) else {
                continue;
            };
            let day = env.days.day_of(at);
            #[allow(clippy::cast_precision_loss, reason = "days")]
            let e = last.map_or(0.0, |l| (day - l).max(0) as f64);
            m = Some(p.next(m, e, g));
            last = Some(day);
            lrt = Some(at);
        }
        let mem = m.unwrap_or(Memory {
            stability: ivl.max(0.5),
            difficulty: 5.0,
        });
        conn.execute(
            "UPDATE cards SET stability = ?2, difficulty = ?3, last_review_at = coalesce(last_review_at, ?4) WHERE id = ?1",
            params![id, mem.stability, mem.difficulty, lrt],
        )?;
        n += 1;
    }
    Ok(n)
}

// ---------------------------------------------------------------- export

/// A stable Anki guid from an id (10 characters of Anki's base91 alphabet).
fn guid_of(id: &str) -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&()*+,-./:;<=>?@[]^_`{|}~";
    let mut h = super::sched::seed_of(id);
    let mut s = String::new();
    for _ in 0..10 {
        let i = usize::try_from(h % 91).unwrap_or(0);
        s.push(char::from(A[i]));
        h /= 91;
        if h == 0 {
            h = super::sched::seed_of(&s);
        }
    }
    s
}

/// What an export wrote.
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct Exported {
    /// Decks.
    pub decks: usize,
    /// Notes.
    pub notes: usize,
    /// Cards.
    pub cards: usize,
    /// Review rows.
    pub reviews: usize,
    /// Media files.
    pub media: usize,
}

/// Export a deck (with subdecks, note types, review history and media) as an `.apkg` (schema 11).
#[allow(clippy::too_many_lines, reason = "one pass over the deck")]
pub fn export(
    conn: &Connection,
    env: &Env,
    deck_id: &str,
    tmp: &Path,
) -> Result<(Vec<u8>, Exported)> {
    let decks = store::deck_tree(conn, deck_id)?;
    if store::filtered_spec(conn, deck_id)?.is_some() {
        return Err(invalid(
            "a filtered deck is a search; export the decks it shows",
        ));
    }
    let file = temp_in(tmp)?;
    let out = Connection::open(&file.0)?;
    out.execute_batch(SCHEMA_11)?;
    let mut ex = Exported::default();
    let now_s = env.now / 1000;
    let mut next_id = env.now;
    let mut id = || {
        next_id += 1;
        next_id
    };
    // a creation day ten years back keeps every due day positive
    let crt = env.days.start_of(env.today() - 3650) / 1000;
    let anki_today = 3650;
    let list: Vec<String> = decks
        .iter()
        .map(|d| format!("'{}'", d.replace('\'', "''")))
        .collect();
    let list = list.join(",");
    // ---- decks
    let mut deck_ids: HashMap<String, i64> = HashMap::new();
    let mut decks_json = serde_json::Map::new();
    let mut dconf_json = serde_json::Map::new();
    let default_conf = anki_conf(1, "Default", &super::Config::default());
    dconf_json.insert("1".into(), default_conf);
    decks_json.insert("1".into(), anki_deck(1, "Default", 1, now_s));
    for d in &decks {
        let name: String =
            conn.query_row("SELECT name FROM decks WHERE id = ?1", [d], |r| r.get(0))?;
        let did = id();
        let conf_id = id();
        let cfg = store::deck_config(conn, d)?;
        dconf_json.insert(conf_id.to_string(), anki_conf(conf_id, &name, &cfg));
        decks_json.insert(did.to_string(), anki_deck(did, &name, conf_id, now_s));
        deck_ids.insert(d.clone(), did);
        ex.decks += 1;
    }
    // ---- note types used
    let nts: Vec<String> = conn
        .prepare(&format!("SELECT DISTINCT note_type_id FROM card_notes WHERE deck_id IN ({list}) AND accepted_at IS NOT NULL"))?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut models_json = serde_json::Map::new();
    let mut mids: HashMap<String, (i64, usize)> = HashMap::new();
    for t in &nts {
        let nt = store::note_type(conn, t)?;
        let anki: Option<i64> =
            conn.query_row("SELECT anki_id FROM note_types WHERE id = ?1", [t], |r| {
                r.get(0)
            })?;
        let mid = anki.unwrap_or_else(&mut id);
        let sort = 0;
        models_json.insert(mid.to_string(), json!({
            "id": mid, "name": nt.name, "type": i64::from(nt.kind != "standard"), "mod": now_s, "usn": -1,
            "sortf": sort, "did": deck_ids.values().next().copied().unwrap_or(1),
            "tmpls": nt.templates.iter().enumerate().map(|(i, t)| json!({
                "name": t.name, "ord": i, "qfmt": t.qfmt, "afmt": t.afmt, "did": null, "bqfmt": "", "bafmt": ""
            })).collect::<Vec<_>>(),
            "flds": nt.fields.iter().enumerate().map(|(i, f)| json!({
                "name": f, "ord": i, "sticky": false, "rtl": false, "font": "Arial", "size": 20, "media": []
            })).collect::<Vec<_>>(),
            "css": if nt.css.is_empty() { ".card { font-family: arial; font-size: 20px; text-align: center; color: black; background-color: white; }\n.cloze { font-weight: bold; color: blue; }" } else { nt.css.as_str() },
            "latexPre": "\\documentclass[12pt]{article}\n\\special{papersize=3in,5in}\n\\usepackage[utf8]{inputenc}\n\\usepackage{amssymb,amsmath}\n\\pagestyle{empty}\n\\setlength{\\parindent}{0in}\n\\begin{document}\n",
            "latexPost": "\\end{document}", "latexsvg": false, "tags": [], "vers": [],
            "req": (0..nt.templates.len()).map(|i| json!([i, "any", [0]])).collect::<Vec<_>>(),
        }));
        mids.insert(t.clone(), (mid, nt.fields.len()));
    }
    let conf = json!({
        "nextPos": 1, "estTimes": true, "activeDecks": [1], "sortType": "noteFld", "timeLim": 0,
        "sortBackwards": false, "addToCur": true, "curDeck": 1, "newBury": true, "newSpread": 0,
        "dueCounts": true, "curModel": mids.values().next().map_or(1, |m| m.0), "collapseTime": 1200,
        "schedVer": 2
    });
    out.execute(
        "INSERT INTO col VALUES (1, ?1, ?2, ?2, 11, 0, 0, 0, ?3, ?4, ?5, ?6, '{}')",
        params![
            crt,
            env.now,
            conf.to_string(),
            Value::Object(models_json).to_string(),
            Value::Object(decks_json).to_string(),
            Value::Object(dconf_json).to_string()
        ],
    )?;
    // ---- notes and cards
    let mut media_names: Vec<String> = Vec::new();
    let notes: Vec<(String, String, String, String, String, Option<String>, i64)> = conn
        .prepare(&format!(
            "SELECT id, note_type_id, deck_id, fields_json, tags, anki_guid, updated_at FROM card_notes
             WHERE deck_id IN ({list}) AND accepted_at IS NOT NULL ORDER BY created_at, id"
        ))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut new_pos = 0i64;
    let mut card_ids: HashMap<String, i64> = HashMap::new();
    for (nid_s, nt, deck, fields, tags, guid, updated) in notes {
        let Some((mid, nf)) = mids.get(&nt).copied() else {
            continue;
        };
        let mut fields: Vec<String> = serde_json::from_str(&fields).unwrap_or_default();
        fields.resize(nf, String::new());
        for f in &fields {
            media_names.extend(media::names_in(f));
        }
        let nid = id();
        let sfld = super::template::strip_html(fields.first().map_or("", String::as_str));
        out.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, -1, ?5, ?6, ?7, ?8, 0, '')",
            params![
                nid,
                guid.unwrap_or_else(|| guid_of(&nid_s)),
                mid,
                updated / 1000,
                if tags.is_empty() {
                    String::new()
                } else {
                    format!(" {tags} ")
                },
                fields.join("\u{1f}"),
                sfld,
                super::sha1::field_checksum(&sfld)
            ],
        )?;
        ex.notes += 1;
        let did = deck_ids.get(&deck).copied().unwrap_or(1);
        let mut st = conn.prepare(&format!("SELECT {} FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE c.card_note_id = ?1 ORDER BY c.ord", store_cols()))?;
        let rows: Vec<store::CardRow> = st
            .query_map([&nid_s], row_to_card)?
            .collect::<std::result::Result<_, _>>()?;
        for c in rows {
            let cid = id();
            let s = &c.sched;
            let cfg = store::deck_config(conn, &c.deck_id)?;
            let (ty, mut queue, due, left) = match s.state {
                State::New => {
                    new_pos += 1;
                    (0, 0, new_pos, 0)
                }
                State::Learning | State::Relearning => {
                    let steps = if s.state == State::Learning {
                        &cfg.learn_steps
                    } else {
                        &cfg.relearn_steps
                    };
                    let left = (int(steps.len()) - s.step).max(1);
                    (
                        if s.state == State::Learning { 1 } else { 3 },
                        1,
                        s.due_at.unwrap_or(env.now) / 1000,
                        left * 1001,
                    )
                }
                State::Review => (
                    2,
                    2,
                    anki_today + (env.days.day_of(s.due_at.unwrap_or(env.now)) - env.today()),
                    0,
                ),
            };
            if c.suspended {
                queue = -1;
            } else if c.buried_until.is_some_and(|b| b > env.now) {
                queue = -3;
            }
            #[allow(clippy::cast_possible_truncation, reason = "days and permille")]
            let (ivl, factor) = (
                s.interval_days.round() as i64,
                s.ease
                    .map_or(if s.state == State::New { 0 } else { 2500 }, |e| {
                        (e * 1000.0).round() as i64
                    }),
            );
            let data = match (s.stability, s.difficulty) {
                (Some(st), Some(d)) => {
                    json!({"s": (st * 1e4).round() / 1e4, "d": (d * 1e3).round() / 1e3}).to_string()
                }
                _ => "{}".into(),
            };
            out.execute(
                "INSERT INTO cards VALUES (?1, ?2, ?3, ?4, ?5, -1, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, 0, ?14, ?15)",
                params![cid, nid, did, c.ord, now_s, ty, queue, due, ivl, factor, s.reps, s.lapses, left, c.flag, data],
            )?;
            card_ids.insert(c.id.clone(), cid);
            ex.cards += 1;
        }
    }
    // ---- review log
    {
        let mut st = conn.prepare(&format!(
            "SELECT v.card_id, v.rating, v.reviewed_at, v.scheduled_days, coalesce(v.duration_ms, 0), v.state_before, v.kind
             FROM reviews v JOIN cards c ON c.id = v.card_id JOIN card_notes n ON n.id = c.card_note_id
             WHERE n.deck_id IN ({list}) AND n.accepted_at IS NOT NULL ORDER BY v.reviewed_at"
        ))?;
        let mut rows = st.query([])?;
        let mut used = std::collections::HashSet::new();
        while let Some(r) = rows.next()? {
            let (card, rating, at, sched, ms, before, kind): (
                String,
                i64,
                i64,
                Option<f64>,
                i64,
                String,
                String,
            ) = (
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            );
            let Some(cid) = card_ids.get(&card) else {
                continue;
            };
            let mut rid = at;
            while !used.insert(rid) {
                rid += 1;
            }
            let ty = match (kind.as_str(), before.as_str()) {
                ("cram", _) => 3,
                (_, "new" | "learning") => 0,
                (_, "relearning") => 2,
                _ => 1,
            };
            #[allow(clippy::cast_possible_truncation, reason = "days")]
            let ivl = sched.unwrap_or(0.0).round() as i64;
            out.execute(
                "INSERT INTO revlog VALUES (?1, ?2, -1, ?3, ?4, 0, 2500, ?5, ?6)",
                params![rid, cid, rating, ivl, ms.min(60_000), ty],
            )?;
            ex.reviews += 1;
        }
    }
    drop(out);
    // ---- zip
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    z.start_file("collection.anki2", opt).map_err(zerr)?;
    z.write_all(&std::fs::read(&file.0)?)?;
    media_names.sort();
    media_names.dedup();
    let mut map = serde_json::Map::new();
    let mut k = 0;
    for name in media_names {
        if let Some(bytes) = media::get(conn, &name)? {
            z.start_file(k.to_string(), opt).map_err(zerr)?;
            z.write_all(&bytes)?;
            map.insert(k.to_string(), Value::String(name));
            k += 1;
            ex.media += 1;
        }
    }
    z.start_file("media", opt).map_err(zerr)?;
    z.write_all(Value::Object(map).to_string().as_bytes())?;
    let bytes = z.finish().map_err(zerr)?.into_inner();
    Ok((bytes, ex))
}

fn store_cols() -> &'static str {
    "c.id, c.card_note_id, n.deck_id, c.ord, c.state, c.due_at, c.step, c.stability, c.difficulty,
     c.interval_days, c.ease, c.reps, c.lapses, c.last_review_at, c.leech, c.suspended, c.buried_until,
     c.flagged, c.comment"
}

fn row_to_card(r: &rusqlite::Row<'_>) -> rusqlite::Result<store::CardRow> {
    Ok(store::CardRow {
        id: r.get(0)?,
        note_id: r.get(1)?,
        deck_id: r.get(2)?,
        ord: r.get(3)?,
        sched: super::CardState {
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

fn anki_deck(id: i64, name: &str, conf: i64, now_s: i64) -> Value {
    json!({
        "id": id, "name": name, "conf": conf, "desc": "", "dyn": 0, "collapsed": false, "browserCollapsed": false,
        "newToday": [0, 0], "revToday": [0, 0], "lrnToday": [0, 0], "timeToday": [0, 0],
        "extendNew": 0, "extendRev": 0, "usn": -1, "mod": now_s
    })
}

fn anki_conf(id: i64, name: &str, c: &super::Config) -> Value {
    #[allow(clippy::cast_possible_truncation, reason = "permille")]
    let factor = (c.starting_ease * 1000.0).round() as i64;
    json!({
        "id": id, "name": name, "mod": 0, "usn": -1, "maxTaken": 60, "autoplay": true, "timer": 0,
        "replayq": true, "dyn": false,
        "new": {"delays": c.learn_steps, "ints": [c.graduating_ivl, c.easy_ivl, 0], "initialFactor": factor,
                "perDay": c.new_per_day, "order": 1, "bury": c.bury_siblings, "separate": true},
        "rev": {"perDay": c.reviews_per_day, "ease4": c.easy_bonus, "ivlFct": c.ivl_modifier,
                "maxIvl": c.max_ivl, "hardFactor": c.hard_mult, "bury": c.bury_siblings, "minSpace": 1, "fuzz": 0.05},
        "lapse": {"delays": c.relearn_steps, "mult": c.lapse_mult, "minInt": c.min_ivl,
                  "leechFails": c.leech_threshold, "leechAction": 1}
    })
}

/// Import from a file path (the CLI and the service hand over a path or bytes).
pub fn import_file(conn: &Connection, env: &Env, path: &Path, tmp: &Path) -> Result<Imported> {
    let bytes = std::fs::read(path)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("package.apkg");
    import(conn, env, &bytes, name, tmp)
}
