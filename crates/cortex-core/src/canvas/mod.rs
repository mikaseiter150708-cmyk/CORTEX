//! Canvas board (spec 02 §3): boards as open `.canvas` files in `<vault>/Canvas/<slug>.canvas`
//! (the file is the truth for positions; `canvases` / `canvas_cards` are the index), cards that are
//! live windows on the record, arrows that become typed links, groups, arranging, and "Fill from
//! question" with a preview the person keeps or discards and one `Undo`.
//!
//! * Card kinds (02 §3.1 rule 2): `file` (a note or a file in the vault), `text` (free words: its own
//!   record, `author = human`), `link` (a URL), `group` (a frame). Entries, lessons, entities and
//!   directions are `text` cards with `cortex.ref = {type, id}`; their `text` is a short version for
//!   other programs.
//! * Moving or resizing cards is layout, never a ledger entry (02 §0.2 rule 2). A text card's words
//!   are sealed (`add`, later `amend`).
//! * A file changed outside while CORTEX saved a layout keeps the other version as
//!   `<slug>.conflict-<date>.canvas` and reports it in the Inbox (02 §3.4); a damaged file opens in an
//!   error state with the line and column of the JSON error.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "pixel positions and counts"
)]
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::struct_excessive_bools,
    clippy::single_match_else,
    clippy::map_unwrap_or,
    clippy::redundant_closure_for_method_calls,
    clippy::implicit_hasher,
    reason = "SQL rows read into tuples, geometry in x/y/w/h, text built from parts, one operation per function as in notebooks"
)]

pub mod fill;
pub mod format;

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ledger::Ledger;
use crate::superset::{self, Live, ObjectRef, SealAs};
use format::{Doc, Edge, Node};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Folder of boards inside the vault.
pub const FOLDER: &str = "Canvas";
/// Most cards on one board (02 §3.4: 5,000 at 60 fps; more are refused).
pub const MAX_CARDS: usize = 5_000;
/// Width of a new card (08 §5.20).
pub const CARD_W: f64 = 240.0;
/// Height of a new card.
pub const CARD_H: f64 = 140.0;
/// Link types an arrow can be (02 §3.2).
pub const ARROW_RELS: [&str; 7] = [
    "relates_to",
    "mentions",
    "contradicts",
    "caused",
    "fixed_by",
    "part_of",
    "supersedes",
];
/// Largest board file read (bytes).
pub const MAX_FILE: u64 = 64 * 1024 * 1024;

/// A board in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Info {
    /// `cnv_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// Path relative to the vault (`Canvas/pricing.canvas`).
    pub file: String,
    /// Cards on it (as last indexed).
    pub cards: i64,
    /// `user` or `ai`.
    pub created_by: String,
    /// UTC ms.
    pub updated_at: i64,
}

/// A card as the board shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    /// Node id.
    pub id: String,
    /// `text`, `file`, `link`, `group`.
    pub kind: String,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Group label, link URL, file path or the text of a plain text card.
    pub label: String,
    /// The object it is a window on.
    #[serde(rename = "ref")]
    pub object: Option<ObjectRef>,
    /// The object now (02 §2.3), or a tombstone.
    pub live: Option<Live>,
    /// `user` or `ai`.
    pub created_by: String,
    /// The fill it came from.
    pub fill: Option<String>,
    /// The colour of the file (`1`–`6` or `#rrggbb`).
    pub color: Option<String>,
}

/// An arrow as the board shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Arrow {
    /// Edge id.
    pub id: String,
    /// From node.
    pub from: String,
    /// To node.
    pub to: String,
    /// Side it leaves.
    pub from_side: Option<String>,
    /// Side it enters.
    pub to_side: Option<String>,
    /// Label (the link type for a linked arrow).
    pub label: Option<String>,
    /// The link in the record (`link_…`), when both ends are objects.
    pub link_id: Option<String>,
    /// The link's type now.
    pub rel: Option<String>,
    /// `user` or `ai`.
    pub created_by: String,
}

/// A damaged board file (02 §3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Damage {
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub column: usize,
    /// What is wrong.
    pub message: String,
    /// The file as it is (`Open as text`).
    pub text: String,
}

/// An open board.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    /// The index row.
    pub info: Info,
    /// SHA-256 (hex) of the file as read: the base of a layout save.
    pub hash: String,
    /// Cards, bottom first.
    pub cards: Vec<Card>,
    /// Arrows.
    pub arrows: Vec<Arrow>,
    /// The file as JSON (what the app saves back after a move).
    pub doc: Option<Value>,
    /// Set when the file does not parse.
    pub damage: Option<Damage>,
    /// Problems another program would have with the file (JSON Canvas 1.0).
    pub problems: Vec<String>,
    /// The newest fill that can still be undone: `{id, cards, groups, text}`.
    pub banner: Option<Value>,
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The vault path of a board.
fn path_of(vault: &Path, rel: &str) -> Result<PathBuf> {
    if Path::new(rel)
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(Error::Invalid(format!("unsafe board path {rel}")));
    }
    Ok(vault.join(rel))
}

fn info_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Info> {
    Ok(Info {
        id: r.get(0)?,
        name: r.get(1)?,
        file: r.get(2)?,
        cards: r.get(3)?,
        created_by: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

/// Every board, newest first.
pub fn list(conn: &Connection) -> Result<Vec<Info>> {
    let mut st = conn.prepare(
        "SELECT id, name, file_path, cards, created_by, updated_at FROM canvases ORDER BY updated_at DESC",
    )?;
    let rows = st.query_map([], info_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One board's index row.
pub fn info(conn: &Connection, id: &str) -> Result<Info> {
    conn.query_row(
        "SELECT id, name, file_path, cards, created_by, updated_at FROM canvases WHERE id = ?1",
        [id],
        info_row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.to_string()))
}

/// Start a board (`New canvas board`): an empty file in `<vault>/Canvas/`.
pub fn create(
    conn: &Connection,
    vault: &Path,
    name: &str,
    created_by: &str,
    now: i64,
) -> Result<Info> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Error::Invalid("a board name is 1 to 120 characters".into()));
    }
    if created_by != "user" && created_by != "ai" {
        return Err(Error::Invalid("created by user or ai".into()));
    }
    let base = {
        let s = crate::notes::text::slug(name);
        if s.is_empty() {
            "board".to_string()
        } else {
            s
        }
    };
    let dir = vault.join(FOLDER);
    std::fs::create_dir_all(&dir)?;
    let mut rel = format!("{FOLDER}/{base}.canvas");
    let mut i = 2;
    while vault.join(&rel).exists()
        || conn
            .query_row(
                "SELECT 1 FROM canvases WHERE file_path = ?1",
                [&rel],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
    {
        rel = format!("{FOLDER}/{base}-{i}.canvas");
        i += 1;
    }
    let text = format::write(&Doc::default());
    std::fs::write(path_of(vault, &rel)?, text.as_bytes())?;
    let id = new_id("cnv");
    conn.execute(
        "INSERT INTO canvases(id, name, file_path, created_by, created_at, updated_at, file_hash, cards) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, 0)",
        params![id, name, rel, created_by, now, hash(text.as_bytes()).as_slice()],
    )?;
    info(conn, &id)
}

/// Index a board file that is in the vault but not yet known (`.canvas` from Obsidian).
pub fn adopt(conn: &Connection, vault: &Path, rel: &str, now: i64) -> Result<Info> {
    if let Some(id) = conn
        .query_row("SELECT id FROM canvases WHERE file_path = ?1", [rel], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    {
        return info(conn, &id);
    }
    let p = path_of(vault, rel)?;
    if p.extension().and_then(|e| e.to_str()) != Some("canvas") || !p.is_file() {
        return Err(Error::NotFound(rel.to_string()));
    }
    let name = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Board")
        .to_string();
    let id = new_id("cnv");
    conn.execute(
        "INSERT INTO canvases(id, name, file_path, created_by, created_at, updated_at, cards) VALUES (?1, ?2, ?3, 'user', ?4, ?4, 0)",
        params![id, name, rel, now],
    )?;
    let (text, h) = read(vault, rel)?;
    if let Ok(doc) = format::parse(&text) {
        reindex(conn, &id, &doc, &h, now)?;
    }
    info(conn, &id)
}

fn read(vault: &Path, rel: &str) -> Result<(String, [u8; 32])> {
    let p = path_of(vault, rel)?;
    let meta = std::fs::metadata(&p)?;
    if meta.len() > MAX_FILE {
        return Err(Error::Invalid("the board file is larger than 64 MB".into()));
    }
    let bytes = std::fs::read(&p)?;
    let h = hash(&bytes);
    Ok((String::from_utf8_lossy(&bytes).into_owned(), h))
}

/// The object a node is a window on: `cortex.ref`, a text card's own record, or a note by its file.
fn object_of(conn: &Connection, n: &Node) -> Result<Option<ObjectRef>> {
    if let Some(c) = n.cortex() {
        if let Some(r) = c.get("ref") {
            if let (Some(t), Some(id)) = (
                r.get("type").and_then(Value::as_str),
                r.get("id").and_then(Value::as_str),
            ) {
                return Ok(ObjectRef::new(t, id).ok());
            }
        }
        if let Some(rid) = c.get("record_id").and_then(Value::as_str) {
            return Ok(ObjectRef::new("record", rid).ok());
        }
    }
    if n.kind == "file" {
        if let Some(f) = n.s("file") {
            let id: Option<String> = conn
                .query_row("SELECT id FROM notes WHERE file_path = ?1", [f], |r| {
                    r.get(0)
                })
                .optional()?;
            return Ok(id.map(|id| ObjectRef {
                kind: "note".into(),
                id,
            }));
        }
    }
    Ok(None)
}

fn reindex(conn: &Connection, id: &str, doc: &Doc, h: &[u8; 32], now: i64) -> Result<()> {
    conn.execute("DELETE FROM canvas_cards WHERE canvas_id = ?1", [id])?;
    let mut st = conn.prepare_cached(
        "INSERT OR REPLACE INTO canvas_cards(canvas_id, card_key, object_type, object_id, created_by, fill_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for n in &doc.nodes {
        let o = object_of(conn, n)?;
        let c = n.cortex();
        let by = c
            .and_then(|c| c.get("created_by"))
            .and_then(Value::as_str)
            .filter(|b| *b == "ai")
            .unwrap_or("user");
        let fill = c.and_then(|c| c.get("fill")).and_then(Value::as_str);
        st.execute(params![
            id,
            n.id,
            o.as_ref().map(|o| o.kind.clone()),
            o.as_ref().map(|o| o.id.clone()),
            by,
            fill
        ])?;
    }
    conn.execute(
        "UPDATE canvases SET file_hash = ?2, cards = ?3, updated_at = max(updated_at, ?4) WHERE id = ?1",
        params![id, h.as_slice(), doc.nodes.iter().filter(|n| n.kind != "group").count() as i64, now],
    )?;
    Ok(())
}

/// A board file read for a change: the document and the file's hash.
fn load_doc(conn: &Connection, vault: &Path, id: &str) -> Result<(Info, Doc, [u8; 32])> {
    let i = info(conn, id)?;
    let (text, h) = read(vault, &i.file)?;
    let doc = format::parse(&text).map_err(|e| {
        Error::Invalid(format!(
            "the board file is damaged at line {}, column {}: {}",
            e.line, e.column, e.message
        ))
    })?;
    Ok((i, doc, h))
}

fn write_file(vault: &Path, rel: &str, text: &str) -> Result<()> {
    let p = path_of(vault, rel)?;
    let dir = p
        .parent()
        .ok_or_else(|| Error::Invalid(format!("unsafe board path {rel}")))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(".cortex-canvas.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

/// Save a document CORTEX changed (a card added, an arrow drawn, …). It was read from the file just
/// before, so a change made outside is already in it.
fn store(conn: &Connection, vault: &Path, i: &Info, doc: &Doc, now: i64) -> Result<String> {
    if doc.nodes.len() > MAX_CARDS {
        return Err(Error::Invalid(format!(
            "a board holds at most {} cards",
            superset::thousands(MAX_CARDS)
        )));
    }
    let text = format::write(doc);
    write_file(vault, &i.file, &text)?;
    let h = hash(text.as_bytes());
    reindex(conn, &i.id, doc, &h, now)?;
    conn.execute(
        "UPDATE canvases SET updated_at = ?2 WHERE id = ?1",
        params![i.id, now],
    )?;
    Ok(hex::encode(h))
}

/// Open a board: the file read now, every card with the current state of its object. A file
/// changed outside is indexed again; a damaged one comes back with [`Damage`] instead of cards.
pub fn open(conn: &Connection, vault: &Path, id: &str, now: i64) -> Result<Board> {
    let i = info(conn, id)?;
    let (text, h) = read(vault, &i.file)?;
    let stored: Option<Vec<u8>> =
        conn.query_row("SELECT file_hash FROM canvases WHERE id = ?1", [id], |r| {
            r.get(0)
        })?;
    let doc = match format::parse(&text) {
        Ok(d) => d,
        Err(e) => {
            return Ok(Board {
                info: i,
                hash: hex::encode(h),
                cards: Vec::new(),
                arrows: Vec::new(),
                doc: None,
                damage: Some(Damage {
                    line: e.line,
                    column: e.column,
                    message: e.message,
                    text: text.chars().take(2_000_000).collect(),
                }),
                problems: Vec::new(),
                banner: None,
            })
        }
    };
    if stored.as_deref() != Some(h.as_slice()) {
        reindex(conn, id, &doc, &h, now)?;
    }
    let mut cards = Vec::with_capacity(doc.nodes.len());
    for n in &doc.nodes {
        let object = object_of(conn, n)?;
        let seq = n
            .cortex()
            .and_then(|c| c.get("seq"))
            .and_then(Value::as_i64);
        let live = match &object {
            Some(o) => Some(superset::live(conn, o, seq)?),
            None => None,
        };
        let c = n.cortex();
        cards.push(Card {
            id: n.id.clone(),
            kind: n.kind.clone(),
            x: n.x,
            y: n.y,
            width: n.width,
            height: n.height,
            label: match n.kind.as_str() {
                "group" => n.s("label").unwrap_or("").to_string(),
                "link" => n.s("url").unwrap_or("").to_string(),
                "file" => n.s("file").unwrap_or("").to_string(),
                _ => n.s("text").unwrap_or("").to_string(),
            },
            object,
            live,
            created_by: c
                .and_then(|c| c.get("created_by"))
                .and_then(Value::as_str)
                .unwrap_or("user")
                .to_string(),
            fill: c
                .and_then(|c| c.get("fill"))
                .and_then(Value::as_str)
                .map(str::to_string),
            color: n.s("color").map(str::to_string),
        });
    }
    let mut arrows = Vec::with_capacity(doc.edges.len());
    for e in &doc.edges {
        let rel: Option<String> = match e.link_id() {
            Some(l) => conn
                .query_row("SELECT rel FROM links WHERE id = ?1", [l], |r| r.get(0))
                .optional()?,
            None => None,
        };
        let s = |k: &str| e.rest.get(k).and_then(Value::as_str).map(str::to_string);
        arrows.push(Arrow {
            id: e.id.clone(),
            from: e.from_node.clone(),
            to: e.to_node.clone(),
            from_side: s("fromSide"),
            to_side: s("toSide"),
            label: s("label"),
            link_id: e.link_id().map(str::to_string),
            rel,
            created_by: e
                .cortex()
                .and_then(|c| c.get("created_by"))
                .and_then(Value::as_str)
                .unwrap_or("user")
                .to_string(),
        });
    }
    let banner = fill::banner(conn, id)?;
    Ok(Board {
        info: info(conn, id)?,
        hash: hex::encode(h),
        problems: format::validate(&doc),
        doc: Some(serde_json::to_value(&doc)?),
        cards,
        arrows,
        damage: None,
        banner,
    })
}

/// The file's hash now (the app looks every 2 s while a board is open: a change made in Obsidian
/// is loaded again).
pub fn file_hash(conn: &Connection, vault: &Path, id: &str) -> Result<String> {
    let i = info(conn, id)?;
    Ok(hex::encode(read(vault, &i.file)?.1))
}

/// What a card to add points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewCard {
    /// An object of the record.
    Object(ObjectRef),
    /// Free words: a record of its own.
    Text(String),
    /// A URL.
    Link(String),
    /// A file in the vault (`Attachments/…` or a note's file).
    File(String),
}

fn summary_text(l: &Live) -> String {
    let t = if l.title.is_empty() {
        l.excerpt.clone()
    } else {
        l.title.clone()
    };
    format!("{t}\n\n(CORTEX {} {})", l.kind, l.id)
}

/// Where a new card goes when no place is given: right of the right-most card.
fn free_spot(doc: &Doc) -> (f64, f64) {
    // frames count too: a fill beside an old frame printed its phase headings over the frame's
    // (critic 8A C3)
    let right = doc
        .nodes
        .iter()
        .map(|n| n.x + n.width)
        .fold(f64::NEG_INFINITY, f64::max);
    if right.is_finite() {
        (
            right + 40.0,
            doc.nodes
                .iter()
                .map(|n| n.y)
                .fold(f64::INFINITY, f64::min)
                .min(0.0),
        )
    } else {
        (0.0, 0.0)
    }
}

/// Who adds a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By<'a> {
    /// The person.
    Person,
    /// An agent through a door, or CORTEX's own layout (`created_by = ai`).
    Ai(Option<&'a str>),
}

/// Add cards (`canvas_add`). Object cards and text cards are windows: the text of a text card is
/// sealed as its own record (`author = human` for the person, `machine` for an agent). Returns the
/// new node ids. Must run inside `BEGIN IMMEDIATE`.
#[allow(clippy::too_many_arguments, reason = "a placement and its author")]
pub fn add_cards(
    tx: &Connection,
    ledger: &Ledger<'_>,
    vault: &Path,
    id: &str,
    cards: &[NewCard],
    at: Option<(f64, f64)>,
    group: Option<&str>,
    by: By<'_>,
) -> Result<Vec<String>> {
    let now = ledger.clock.now_ms();
    let (i, mut doc, _) = load_doc(tx, vault, id)?;
    if doc.nodes.len() + cards.len() > MAX_CARDS {
        return Err(Error::Invalid(format!(
            "a board holds at most {} cards",
            superset::thousands(MAX_CARDS)
        )));
    }
    let (mut x, mut y) = at.unwrap_or_else(|| free_spot(&doc));
    let start_x = x;
    let mut keys = Vec::new();
    for (k, c) in cards.iter().enumerate() {
        let key = format::new_key();
        let mut rest = Map::new();
        let (kind, h) = match c {
            NewCard::Object(o) => {
                let o = ObjectRef::new(&o.kind, &o.id)?;
                let l = superset::live(tx, &o, None)?;
                if l.tombstone.is_some() {
                    return Err(Error::NotFound(format!("{} {}", o.kind, o.id)));
                }
                let note_file: Option<String> = if o.kind == "note" {
                    tx.query_row("SELECT file_path FROM notes WHERE id = ?1", [&o.id], |r| {
                        r.get(0)
                    })
                    .optional()?
                    .flatten()
                } else {
                    None
                };
                let mut cx = json!({"ref": {"type": o.kind, "id": o.id}});
                if let Some(s) = superset::seq_of(tx, &o)? {
                    cx["seq"] = json!(s);
                }
                if let Some(f) = note_file {
                    rest.insert("file".into(), json!(f));
                    rest.insert("cortex".into(), cx);
                    ("file", 160.0)
                } else {
                    rest.insert("text".into(), json!(summary_text(&l)));
                    rest.insert("cortex".into(), cx);
                    ("text", if o.kind == "note" { 160.0 } else { CARD_H })
                }
            }
            NewCard::Text(t) => {
                let t = t.trim();
                if t.is_empty() {
                    return Err(Error::Invalid("a text card needs words".into()));
                }
                let thread = format!("canvas:{id}");
                let s = superset::seal(
                    tx,
                    ledger,
                    &SealAs {
                        source_kind: "cortex_canvas",
                        source_label: "Canvas board",
                        thread: &thread,
                        thread_title: &i.name,
                        key: &key,
                        author: if matches!(by, By::Person) {
                            "human"
                        } else {
                            "machine"
                        },
                        client: match by {
                            By::Ai(c) => c,
                            By::Person => None,
                        },
                        meta: json!({"canvas_id": id, "card": key}),
                    },
                    t,
                )?;
                rest.insert("text".into(), json!(t));
                rest.insert(
                    "cortex".into(),
                    json!({"record_id": s.record_id, "seq": s.seq}),
                );
                ("text", CARD_H)
            }
            NewCard::Link(u) => {
                let u = u.trim();
                if !(u.starts_with("https://") || u.starts_with("http://")) || u.len() > 2_048 {
                    return Err(Error::Invalid(
                        "a link card needs an http(s) address".into(),
                    ));
                }
                rest.insert("url".into(), json!(u));
                ("link", 200.0)
            }
            NewCard::File(f) => {
                path_of(vault, f)?;
                rest.insert("file".into(), json!(f));
                ("file", 200.0)
            }
        };
        if matches!(by, By::Ai(_)) {
            let c = rest.entry("cortex").or_insert_with(|| json!({}));
            c["created_by"] = json!("ai");
        }
        doc.nodes.push(Node {
            id: key.clone(),
            kind: kind.into(),
            x,
            y,
            width: CARD_W,
            height: h,
            rest,
        });
        keys.push(key);
        x += CARD_W + 40.0;
        if (k + 1) % 4 == 0 {
            x = start_x;
            y += 200.0;
        }
    }
    if let Some(label) = group {
        frame(&mut doc, &keys, label, by);
    }
    store(tx, vault, &i, &doc, now)?;
    Ok(keys)
}

fn frame(doc: &mut Doc, keys: &[String], label: &str, by: By<'_>) -> Option<String> {
    let inside: Vec<&Node> = doc.nodes.iter().filter(|n| keys.contains(&n.id)).collect();
    if inside.is_empty() {
        return None;
    }
    let x0 = inside.iter().map(|n| n.x).fold(f64::INFINITY, f64::min) - 40.0;
    let y0 = inside.iter().map(|n| n.y).fold(f64::INFINITY, f64::min) - 60.0;
    let x1 = inside
        .iter()
        .map(|n| n.x + n.width)
        .fold(f64::NEG_INFINITY, f64::max)
        + 40.0;
    let y1 = inside
        .iter()
        .map(|n| n.y + n.height)
        .fold(f64::NEG_INFINITY, f64::max)
        + 40.0;
    let key = format::new_key();
    let mut rest = Map::new();
    rest.insert("label".into(), json!(label.trim()));
    if matches!(by, By::Ai(_)) {
        rest.insert("cortex".into(), json!({"created_by": "ai"}));
    }
    // a group goes below its cards
    doc.nodes.insert(
        0,
        Node {
            id: key.clone(),
            kind: "group".into(),
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
            rest,
        },
    );
    Some(key)
}

/// `⌘G`: a frame with a label around the chosen cards.
pub fn group(
    conn: &Connection,
    vault: &Path,
    id: &str,
    keys: &[String],
    label: &str,
    now: i64,
) -> Result<String> {
    let (i, mut doc, _) = load_doc(conn, vault, id)?;
    if label.trim().chars().count() > 120 {
        return Err(Error::Invalid(
            "a group label is at most 120 characters".into(),
        ));
    }
    let g = frame(
        &mut doc,
        keys,
        if label.trim().is_empty() {
            "Group"
        } else {
            label
        },
        By::Person,
    )
    .ok_or_else(|| Error::Invalid("choose cards to group".into()))?;
    store(conn, vault, &i, &doc, now)?;
    Ok(g)
}

/// Change the words of a card (double click): a note card saves a new version of the note (the
/// write editor's `amend`), a text card a new version of its record. Must run inside
/// `BEGIN IMMEDIATE`.
pub fn edit_card(
    tx: &Connection,
    ledger: &Ledger<'_>,
    vault: &Path,
    id: &str,
    key: &str,
    text: &str,
) -> Result<Value> {
    let now = ledger.clock.now_ms();
    let (i, mut doc, _) = load_doc(tx, vault, id)?;
    let n = doc
        .nodes
        .iter_mut()
        .find(|n| n.id == key)
        .ok_or_else(|| Error::NotFound(format!("card {key}")))?;
    let object = object_of(tx, n)?;
    match object {
        Some(o) if o.kind == "note" => {
            let (title, version): (String, i64) = tx.query_row(
                "SELECT title, current_version FROM notes WHERE id = ?1",
                [&o.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let vault_opt = vault.is_dir().then_some(vault);
            let saved = crate::alive::write::save(
                tx, ledger, vault_opt, &o.id, &title, text, version, true, now,
            )?;
            Ok(serde_json::to_value(saved)?)
        }
        Some(o)
            if o.kind == "record" && n.cortex().is_some_and(|c| c.contains_key("record_id")) =>
        {
            let t = text.trim();
            if t.is_empty() {
                return Err(Error::Invalid("a text card needs words".into()));
            }
            let thread = format!("canvas:{id}");
            let s = superset::seal(
                tx,
                ledger,
                &SealAs {
                    source_kind: "cortex_canvas",
                    source_label: "Canvas board",
                    thread: &thread,
                    thread_title: &i.name,
                    key,
                    author: "human",
                    client: None,
                    meta: json!({"canvas_id": id, "card": key}),
                },
                t,
            )?;
            n.rest.insert("text".into(), json!(t));
            n.set_cortex("record_id", json!(s.record_id));
            n.set_cortex("seq", json!(s.seq));
            store(tx, vault, &i, &doc, now)?;
            Ok(
                json!({"result": if s.changed { "saved" } else { "unchanged" }, "record_id": s.record_id, "ledger_seq": s.seq, "version": s.version}),
            )
        }
        Some(_) => Err(Error::Invalid(
            "this card shows an object; change it where it lives".into(),
        )),
        None if n.kind == "text" => {
            // a plain text card from another program becomes the person's own record
            let t = text.trim();
            if t.is_empty() {
                return Err(Error::Invalid("a text card needs words".into()));
            }
            let thread = format!("canvas:{id}");
            let s = superset::seal(
                tx,
                ledger,
                &SealAs {
                    source_kind: "cortex_canvas",
                    source_label: "Canvas board",
                    thread: &thread,
                    thread_title: &i.name,
                    key,
                    author: "human",
                    client: None,
                    meta: json!({"canvas_id": id, "card": key}),
                },
                t,
            )?;
            n.rest.insert("text".into(), json!(t));
            n.set_cortex("record_id", json!(s.record_id));
            n.set_cortex("seq", json!(s.seq));
            store(tx, vault, &i, &doc, now)?;
            Ok(
                json!({"result": "saved", "record_id": s.record_id, "ledger_seq": s.seq, "version": s.version}),
            )
        }
        None if n.kind == "group" => {
            n.rest.insert("label".into(), json!(text.trim()));
            store(tx, vault, &i, &doc, now)?;
            Ok(json!({"result": "saved"}))
        }
        None => Err(Error::Invalid("this card has no words to change".into())),
    }
}

/// `⌫` on a card: it leaves this board only; the note or entry stays (02 §3.2). Arrows touching it
/// go with it (their links stay).
pub fn remove_cards(
    conn: &Connection,
    vault: &Path,
    id: &str,
    keys: &[String],
    now: i64,
) -> Result<usize> {
    let (i, mut doc, _) = load_doc(conn, vault, id)?;
    let before = doc.nodes.len();
    doc.nodes.retain(|n| !keys.contains(&n.id));
    doc.edges
        .retain(|e| !keys.contains(&e.from_node) && !keys.contains(&e.to_node));
    let gone = before - doc.nodes.len();
    store(conn, vault, &i, &doc, now)?;
    Ok(gone)
}

/// Draw an arrow (02 §3.2): between two cards that are objects it becomes a link `relates_to` in the
/// record (`origin = canvas`); between other cards it stays an arrow of this file.
#[allow(clippy::too_many_arguments, reason = "an arrow's ends and sides")]
pub fn add_arrow(
    conn: &Connection,
    vault: &Path,
    id: &str,
    from: &str,
    to: &str,
    from_side: Option<&str>,
    to_side: Option<&str>,
    by: By<'_>,
    now: i64,
) -> Result<Arrow> {
    if from == to {
        return Err(Error::Invalid("an arrow joins two cards".into()));
    }
    for s in [from_side, to_side].into_iter().flatten() {
        if !format::SIDES.contains(&s) {
            return Err(Error::Invalid(format!(
                "a side is one of {}",
                format::SIDES.join(", ")
            )));
        }
    }
    let (i, mut doc, _) = load_doc(conn, vault, id)?;
    let a = doc
        .nodes
        .iter()
        .find(|n| n.id == from)
        .ok_or_else(|| Error::NotFound(from.to_string()))?;
    let b = doc
        .nodes
        .iter()
        .find(|n| n.id == to)
        .ok_or_else(|| Error::NotFound(to.to_string()))?;
    let (oa, ob) = (object_of(conn, a)?, object_of(conn, b)?);
    let key = format::new_key();
    let mut rest = Map::new();
    if let Some(s) = from_side {
        rest.insert("fromSide".into(), json!(s));
    }
    if let Some(s) = to_side {
        rest.insert("toSide".into(), json!(s));
    }
    let mut cx = Map::new();
    let mut link = None;
    if let (Some(oa), Some(ob)) = (&oa, &ob) {
        if oa != ob {
            let l = ensure_link(conn, oa, ob, "relates_to", id, by, now)?;
            cx.insert("link_id".into(), json!(l));
            rest.insert("label".into(), json!("relates_to"));
            link = Some(l);
        }
    }
    if matches!(by, By::Ai(_)) {
        cx.insert("created_by".into(), json!("ai"));
    }
    if !cx.is_empty() {
        rest.insert("cortex".into(), Value::Object(cx));
    }
    doc.edges.push(Edge {
        id: key.clone(),
        from_node: from.to_string(),
        to_node: to.to_string(),
        rest,
    });
    store(conn, vault, &i, &doc, now)?;
    Ok(Arrow {
        id: key,
        from: from.to_string(),
        to: to.to_string(),
        from_side: from_side.map(str::to_string),
        to_side: to_side.map(str::to_string),
        label: link.as_ref().map(|_| "relates_to".to_string()),
        rel: link.as_ref().map(|_| "relates_to".to_string()),
        link_id: link,
        created_by: if matches!(by, By::Ai(_)) {
            "ai"
        } else {
            "user"
        }
        .into(),
    })
}

fn ensure_link(
    conn: &Connection,
    a: &ObjectRef,
    b: &ObjectRef,
    rel: &str,
    canvas: &str,
    by: By<'_>,
    now: i64,
) -> Result<String> {
    if let Some(l) = conn
        .query_row(
            "SELECT id FROM links WHERE from_type = ?1 AND from_id = ?2 AND to_type = ?3 AND to_id = ?4 AND rel = ?5",
            params![a.kind, a.id, b.kind, b.id, rel],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(l);
    }
    let l = new_id("link");
    conn.execute(
        "INSERT INTO links(id, from_type, from_id, to_type, to_id, rel, origin, meta, created_at, created_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'canvas', ?7, ?8, ?9)",
        params![
            l,
            a.kind,
            a.id,
            b.kind,
            b.id,
            rel,
            json!({"canvas": canvas}).to_string(),
            now,
            if matches!(by, By::Ai(_)) { "ai" } else { "user" }
        ],
    )?;
    Ok(l)
}

/// Change the type of an arrow's link (click on its label, 02 §3.2).
pub fn set_rel(
    conn: &Connection,
    vault: &Path,
    id: &str,
    edge: &str,
    rel: &str,
    now: i64,
) -> Result<Arrow> {
    if !ARROW_RELS.contains(&rel) {
        return Err(Error::Invalid(format!(
            "an arrow is one of {}",
            ARROW_RELS.join(", ")
        )));
    }
    let (i, mut doc, _) = load_doc(conn, vault, id)?;
    let e = doc
        .edges
        .iter_mut()
        .find(|e| e.id == edge)
        .ok_or_else(|| Error::NotFound(format!("arrow {edge}")))?;
    let link = e.link_id().map(str::to_string).ok_or_else(|| {
        Error::Invalid("this arrow joins cards that are not in the record".into())
    })?;
    let (ft, fi, tt, ti): (String, String, String, String) = conn
        .query_row(
            "SELECT from_type, from_id, to_type, to_id FROM links WHERE id = ?1",
            [&link],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(link.clone()))?;
    let other: Option<String> = conn
        .query_row(
            "SELECT id FROM links WHERE from_type = ?1 AND from_id = ?2 AND to_type = ?3 AND to_id = ?4 AND rel = ?5 AND id <> ?6",
            params![ft, fi, tt, ti, rel, link],
            |r| r.get(0),
        )
        .optional()?;
    let new_link = match other {
        Some(o) => {
            // the pair already has a link of that type: this arrow becomes it
            conn.execute("DELETE FROM links WHERE id = ?1", [&link])?;
            o
        }
        None => {
            conn.execute(
                "UPDATE links SET rel = ?2 WHERE id = ?1",
                params![link, rel],
            )?;
            link
        }
    };
    let c = e.rest.entry("cortex").or_insert_with(|| json!({}));
    c["link_id"] = json!(new_link);
    e.rest.insert("label".into(), json!(rel));
    let arrow = Arrow {
        id: e.id.clone(),
        from: e.from_node.clone(),
        to: e.to_node.clone(),
        from_side: e
            .rest
            .get("fromSide")
            .and_then(Value::as_str)
            .map(str::to_string),
        to_side: e
            .rest
            .get("toSide")
            .and_then(Value::as_str)
            .map(str::to_string),
        label: Some(rel.to_string()),
        link_id: Some(new_link),
        rel: Some(rel.to_string()),
        created_by: "user".into(),
    };
    store(conn, vault, &i, &doc, now)?;
    Ok(arrow)
}

/// Delete an arrow: `Remove arrow only` (the link stays in the record) or `Remove link everywhere`
/// (the link goes, and every arrow on every board that stood for it).
pub fn remove_arrow(
    conn: &Connection,
    vault: &Path,
    id: &str,
    edge: &str,
    everywhere: bool,
    now: i64,
) -> Result<usize> {
    let (i, mut doc, _) = load_doc(conn, vault, id)?;
    let link = doc
        .edges
        .iter()
        .find(|e| e.id == edge)
        .ok_or_else(|| Error::NotFound(format!("arrow {edge}")))?
        .link_id()
        .map(str::to_string);
    doc.edges.retain(|e| e.id != edge);
    store(conn, vault, &i, &doc, now)?;
    let mut removed = 1;
    if everywhere {
        let Some(l) = link else {
            return Ok(removed);
        };
        conn.execute("DELETE FROM links WHERE id = ?1", [&l])?;
        for other in list(conn)? {
            let Ok((oi, mut od, _)) = load_doc(conn, vault, &other.id) else {
                continue;
            };
            let n = od.edges.len();
            od.edges.retain(|e| e.link_id() != Some(l.as_str()));
            if od.edges.len() != n {
                removed += n - od.edges.len();
                store(conn, vault, &oi, &od, now)?;
            }
        }
    }
    Ok(removed)
}

/// What a layout save did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Saved {
    /// The file's hash now.
    pub hash: String,
    /// The other version kept as `<slug>.conflict-<date>.canvas` (relative to the vault).
    pub conflict: Option<String>,
    /// The Inbox card about it.
    pub inbox: Option<String>,
}

/// Save the board as the app has it after moving, resizing or regrouping cards (layout only: no
/// ledger entry). `base` is the hash the app opened. When the file changed outside since then, the
/// app's version wins (it is the one saved last) and the other is kept as a conflict file reported in
/// the Inbox (02 §3.4). The words of cards that are records must be the records' words: words change
/// through [`edit_card`] only.
pub fn save_layout(
    conn: &Connection,
    vault: &Path,
    id: &str,
    doc: &Doc,
    base: &str,
    now: i64,
) -> Result<Saved> {
    let i = info(conn, id)?;
    let problems = format::validate(doc);
    if !problems.is_empty() {
        return Err(Error::Invalid(format!(
            "the board would not open elsewhere: {}",
            problems.join("; ")
        )));
    }
    for n in &doc.nodes {
        if let Some(rid) = n
            .cortex()
            .and_then(|c| c.get("record_id"))
            .and_then(Value::as_str)
        {
            let now_text: Option<String> = conn
                .query_row(
                    "WITH RECURSIVE v(id) AS (SELECT ?1 UNION SELECT r.id FROM records r JOIN v ON r.version_of = v.id) \
                     SELECT r.text FROM records r JOIN v ON v.id = r.id WHERE r.is_current = 1 LIMIT 1",
                    [rid],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(t) = now_text {
                if n.s("text").map(str::trim) != Some(t.trim()) {
                    return Err(Error::Invalid(
                        "words of a card change by editing the card".into(),
                    ));
                }
            }
        }
    }
    let (disk, h) = read(vault, &i.file)?;
    let mut conflict = None;
    let mut inbox = None;
    if hex::encode(h) != base {
        let stamp = jiff::Timestamp::from_millisecond(now)
            .map(|t| t.strftime("%Y-%m-%d-%H%M%S").to_string())
            .unwrap_or_default();
        let stem = i.file.trim_end_matches(".canvas");
        let rel = format!("{stem}.conflict-{stamp}.canvas");
        write_file(vault, &rel, &disk)?;
        let payload = json!({
            "canvas_id": id, "name": i.name, "kept": rel,
            "text": format!("{} changed in another app while you moved cards. Your version is on the board; the other one is kept as {rel}.", i.name),
        });
        let added = crate::inbox::add(
            conn,
            &crate::inbox::NewItem {
                kind: "canvas_conflict",
                object_type: Some("canvas"),
                object_id: Some(id),
                key: Some(&rel),
                payload: &payload,
                priority: 1,
                dedupe: crate::inbox::Dedupe::None,
            },
            now,
        )?;
        conflict = Some(rel);
        inbox = Some(added.id().to_string());
    }
    let hash = store(conn, vault, &i, doc, now)?;
    Ok(Saved {
        hash,
        conflict,
        inbox,
    })
}

/// Rename a board (the file keeps its name).
pub fn rename(conn: &Connection, id: &str, name: &str, now: i64) -> Result<Info> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Error::Invalid("a board name is 1 to 120 characters".into()));
    }
    info(conn, id)?;
    conn.execute(
        "UPDATE canvases SET name = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, name, now],
    )?;
    info(conn, id)
}

/// `Arrange` (02 §3.2): `time` (columns by month, oldest left), `phase` (frames split where nothing
/// happened for more than 14 days), `cluster` (a column per kind of object or folder) or `grid`.
/// Positions only; the app morphs the cards in 800 ms. Returns the new document.
pub fn arrange(conn: &Connection, vault: &Path, id: &str, by: &str, now: i64) -> Result<Value> {
    let (i, mut doc, _) = load_doc(conn, vault, id)?;
    let mut items: Vec<(usize, Option<i64>, String)> = Vec::new();
    for (k, n) in doc.nodes.iter().enumerate() {
        if n.kind == "group" {
            continue;
        }
        let o = object_of(conn, n)?;
        let (at, cluster) = match &o {
            Some(o) => {
                let l = superset::live(conn, o, None)?;
                let folder: Option<String> = conn
                    .query_row(
                        "SELECT f.name FROM folder_membership m JOIN folders f ON f.id = m.folder_id \
                          WHERE m.object_type = ?1 AND m.object_id = ?2 AND m.is_primary = 1",
                        params![o.kind, o.id],
                        |r| r.get(0),
                    )
                    .optional()?;
                (l.at, folder.unwrap_or_else(|| o.kind.clone()))
            }
            None => (None, n.kind.clone()),
        };
        items.push((k, at, cluster));
    }
    let gap = 40.0;
    let place = |doc: &mut Doc, k: usize, x: f64, y: f64| {
        doc.nodes[k].x = x;
        doc.nodes[k].y = y;
    };
    match by {
        "grid" => {
            let cols = (items.len() as f64).sqrt().ceil().max(1.0) as usize;
            for (j, (k, _, _)) in items.iter().enumerate() {
                place(
                    &mut doc,
                    *k,
                    (j % cols) as f64 * (CARD_W + gap),
                    (j / cols) as f64 * (200.0 + gap),
                );
            }
            doc.nodes
                .retain(|n| n.kind != "group" || n.cortex().is_none());
        }
        "time" | "phase" | "cluster" => {
            items.sort_by(|a, b| {
                a.1.unwrap_or(i64::MAX)
                    .cmp(&b.1.unwrap_or(i64::MAX))
                    .then(a.0.cmp(&b.0))
            });
            let buckets: Vec<(String, Vec<usize>)> = match by {
                "time" => {
                    let mut v: Vec<(String, Vec<usize>)> = Vec::new();
                    for (k, at, _) in &items {
                        let label = at
                            .and_then(|a| jiff::Timestamp::from_millisecond(a).ok())
                            .map_or_else(
                                || "No date".to_string(),
                                |t| t.strftime("%b %Y").to_string(),
                            );
                        match v.last_mut() {
                            Some((l, ks)) if *l == label => ks.push(*k),
                            _ => v.push((label, vec![*k])),
                        }
                    }
                    v
                }
                "phase" => {
                    fill::phases(&items.iter().map(|(k, at, _)| (*k, *at)).collect::<Vec<_>>())
                        .into_iter()
                        .collect()
                }
                _ => {
                    let mut v: Vec<(String, Vec<usize>)> = Vec::new();
                    let mut sorted: Vec<&(usize, Option<i64>, String)> = items.iter().collect();
                    sorted.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
                    for (k, _, c) in sorted {
                        match v.last_mut() {
                            Some((l, ks)) if l == c => ks.push(*k),
                            _ => v.push((c.clone(), vec![*k])),
                        }
                    }
                    v
                }
            };
            // frames made by an earlier arrange go; the person's own groups stay where they are
            let old_auto: Vec<String> = doc
                .nodes
                .iter()
                .filter(|n| {
                    n.kind == "group" && n.cortex().and_then(|c| c.get("arranged")).is_some()
                })
                .map(|n| n.id.clone())
                .collect();
            let mut x = 0.0;
            let mut frames = Vec::new();
            for (label, ks) in &buckets {
                let cols = if ks.len() > 8 { 2 } else { 1 };
                for (j, k) in ks.iter().enumerate() {
                    place(
                        &mut doc,
                        *k,
                        x + (j % cols) as f64 * (CARD_W + gap),
                        (j / cols) as f64 * (190.0),
                    );
                }
                let keys: Vec<String> = ks.iter().map(|k| doc.nodes[*k].id.clone()).collect();
                frames.push((label.clone(), keys));
                x += cols as f64 * (CARD_W + gap) + 120.0;
            }
            doc.nodes.retain(|n| !old_auto.contains(&n.id));
            if by != "time" {
                for (label, keys) in frames {
                    if let Some(g) = frame(&mut doc, &keys, &label, By::Person) {
                        if let Some(n) = doc.nodes.iter_mut().find(|n| n.id == g) {
                            n.set_cortex("arranged", json!(by));
                        }
                    }
                }
            }
        }
        other => {
            return Err(Error::Invalid(format!(
                "arrange by time, phase, cluster or grid, not {other}"
            )))
        }
    }
    store(conn, vault, &i, &doc, now)?;
    Ok(serde_json::to_value(&doc)?)
}

/// The file as it is (`cortex canvas export`): it already is the open format.
pub fn export(conn: &Connection, vault: &Path, id: &str) -> Result<(String, String)> {
    let i = info(conn, id)?;
    Ok((i.file.clone(), read(vault, &i.file)?.0))
}
