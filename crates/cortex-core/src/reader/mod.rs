//! Reader and Daily Review (02 §8, 15 A4): articles saved into the record, read in the CORTEX look,
//! highlighted and annotated; every day a few highlights come back, and any of them can become a
//! cloze card in Learn.
//!
//! **Saving** (§8.1): a page is loaded only when the person clicks Save ([`Fetcher`]; the real one is
//! [`crate::ingest::web::fetch`]), or handed in as HTML, text or PDF. Readability extracts the text;
//! **every paragraph is a record** (`speaker = other`, `author = quoted`, source `reader`), the
//! article an entity of type `article` with its `reader_items` row; the cleaned original stays in
//! the encrypted database.
//!
//! **Highlighting** (§8.3): a highlight is the person's act, sealed as a record of its own with
//! `author = human` whose content is the marked words in quotation marks and their source
//! (`“…” — Title · address`); the paragraph it marks stays `quoted`, and the `highlights` row anchors
//! it to the paragraph and character range. A margin note is the person's own record, linked
//! `relates_to` to the highlight.
//!
//! **Connected** (§8.2): own entries that match a paragraph. Without an embedder the similarity is
//! lexical (cosine over content stems); the spec's 0.7 is for embeddings, the lexical stand-in uses
//! [`LEXICAL_MIN`] (D-078).
//!
//! **Daily Review** (§8.4): weight `age × (1 + connected_new) × strength`, drawn without replacement
//! with the date as seed, kept for the day; `Keep`, `Less often`, `Turn into card` (a Learn cloze,
//! accepted at once: the person asked for it), `Done`.
#![allow(
    clippy::format_push_string,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::format_collect,
    reason = "texts built up from parts, steps of the spec kept in one function, SQL rows as tuples"
)]

pub mod review;

use crate::error::{Error, Result};
use crate::ids::new_id;
use crate::ingest::{self, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use crate::notebooks::text;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

/// `sources.kind` of the Reader.
pub const KIND: &str = "reader";
/// Its dedupe family.
pub const FAMILY: &str = "reading";
/// Lowest lexical similarity for CONNECTED and "Since then you thought" (stand-in for 0.7 on
/// embeddings, D-078).
pub const LEXICAL_MIN: f64 = 0.2;
/// Most entries in CONNECTED (02 §8.2).
pub const CONNECTED_MAX: usize = 5;
/// The conversation that holds highlights and margin notes.
pub const MARKS_CONVERSATION: &str = "reader-highlights";
/// A paragraph is at most this long (a longer block is split at sentences).
pub const MAX_PARAGRAPH: usize = 4_000;

/// Loads a page the person asked for.
pub trait Fetcher {
    /// The page's HTML and its final address.
    fn fetch(&self, url: &str) -> Result<(String, String)>;
}

/// The real fetcher (one request to the address the person typed, 04 §15.29).
#[derive(Debug, Default, Clone, Copy)]
pub struct WebFetcher;

impl Fetcher for WebFetcher {
    fn fetch(&self, url: &str) -> Result<(String, String)> {
        let p = crate::ingest::web::fetch(url, true, &crate::clock::SystemClock)?;
        let (html, _) = crate::ingest::text::decode(&p.body);
        Ok((html, p.url))
    }
}

/// A saved article.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `ent_…` (the article entity).
    pub id: String,
    /// Title.
    pub title: String,
    /// Address.
    pub url: Option<String>,
    /// Site.
    pub site: Option<String>,
    /// `article`, `pdf`, `newsletter`.
    pub kind: String,
    /// When it was saved.
    pub saved_at: i64,
    /// 0–1.
    pub progress: f64,
    /// Last read paragraph.
    pub position: i64,
    /// Paragraphs.
    pub paragraphs: u32,
    /// Highlights.
    pub highlights: u32,
    /// `conv_…`
    pub conversation_id: Option<String>,
}

/// A paragraph with its highlights.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Paragraph {
    /// Position.
    pub i: usize,
    /// `rec_…`
    pub record_id: String,
    /// The text.
    pub text: String,
    /// A heading (`## …` in the extract).
    pub heading: bool,
    /// Highlights on it.
    pub highlights: Vec<HighlightOut>,
}

/// A highlight.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HighlightOut {
    /// `hl_…`
    pub id: String,
    /// The article.
    pub item_id: String,
    /// Article title.
    pub title: String,
    /// Address.
    pub url: Option<String>,
    /// The paragraph.
    pub paragraph_id: String,
    /// Characters.
    pub start: usize,
    /// Characters, exclusive.
    pub end: usize,
    /// The marked words.
    pub text: String,
    /// The highlight's record.
    pub record_id: String,
    /// Its ledger entry (`author = human`).
    pub ledger_seq: Option<i64>,
    /// Daily Review strength.
    pub strength: f64,
    /// Margin notes.
    pub notes: Vec<MarginNote>,
    /// The Learn card it became.
    pub card_note_id: Option<String>,
    /// When.
    pub created_at: i64,
}

/// A margin note.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MarginNote {
    /// `rec_…` (the person's own record).
    pub record_id: String,
    /// The text.
    pub text: String,
    /// When.
    pub created_at: i64,
}

/// The article with its paragraphs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Article {
    /// The item.
    pub item: Item,
    /// Paragraphs in order.
    pub paragraphs: Vec<Paragraph>,
}

fn invalid(m: impl Into<String>) -> Error {
    Error::Invalid(m.into())
}

/// Paragraphs of extracted Markdown: blocks between blank lines, headings kept as their own block;
/// a block longer than [`MAX_PARAGRAPH`] is split at sentences.
#[must_use]
pub fn paragraphs(markdown: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    let flush = |cur: &mut Vec<&str>, out: &mut Vec<String>| {
        let t = cur.join("\n").trim().to_string();
        cur.clear();
        if t.is_empty() {
            return;
        }
        if t.len() <= MAX_PARAGRAPH {
            out.push(t);
            return;
        }
        let mut part = String::new();
        for (a, b) in text::split(&t) {
            if part.len() + (b - a) > MAX_PARAGRAPH && !part.is_empty() {
                out.push(std::mem::take(&mut part).trim().to_string());
            }
            part.push_str(&t[a..b]);
            part.push(' ');
        }
        if !part.trim().is_empty() {
            out.push(part.trim().to_string());
        }
    };
    for line in markdown.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            flush(&mut cur, &mut out);
        } else if l.starts_with('#') {
            flush(&mut cur, &mut out);
            cur.push(l);
            flush(&mut cur, &mut out);
        } else {
            cur.push(l);
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn sha8(s: &str) -> String {
    use sha2::Digest as _;
    hex::encode(&sha2::Sha256::digest(s.as_bytes())[..4])
}

fn item_by_url(conn: &Connection, url: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT entity_id FROM reader_items WHERE url = ?1 ORDER BY saved_at LIMIT 1",
            [url],
            |r| r.get(0),
        )
        .optional()?)
}

/// What a save stores.
struct NewArticle<'a> {
    url: Option<&'a str>,
    title: String,
    site: Option<String>,
    kind: &'a str,
    paragraphs: Vec<(String, Value)>,
    snapshot: Option<String>,
    claimed: Option<i64>,
}

fn store(conn: &Connection, ledger: &Ledger<'_>, a: &NewArticle<'_>, now: i64) -> Result<Item> {
    if let Some(u) = a.url {
        if let Some(id) = item_by_url(conn, u)? {
            return item(conn, &id);
        }
    }
    if a.paragraphs.is_empty() {
        return Err(invalid(
            "No readable text on this page. Save it as a file, or paste its text.",
        ));
    }
    let src = crate::record::ensure_source(conn, KIND, "Reader", None, now)?;
    let all: String = a.paragraphs.iter().map(|p| p.0.as_str()).collect();
    let key = a.url.map_or_else(
        || format!("reader:{}", sha8(&all)),
        ingest::web::normalize_url,
    );
    let msgs: Vec<NormMessage> = a
        .paragraphs
        .iter()
        .enumerate()
        .map(|(i, (t, meta))| {
            let mut m = meta.clone();
            m["reader"] = json!({"p": i, "url": a.url});
            NormMessage {
                external_id: format!("{key}#p{i}"),
                part: 0,
                speaker: "other".into(),
                author: "quoted".into(),
                display_name: a.site.clone(),
                claimed_at_ms: a.claimed,
                text: t.clone(),
                meta: m,
                is_file: true,
                dedupe_extra: Some(format!("{i}:{}", sha8(t))),
                ..NormMessage::default()
            }
        })
        .collect();
    let conv = NormConversation {
        external_id: key.clone(),
        title: Some(a.title.clone()),
        meta: json!({"reader": true, "url": a.url}),
        ..NormConversation::default()
    };
    let st = ingest::store_batch(
        conn,
        ledger,
        &src,
        KIND,
        FAMILY,
        &conv,
        &msgs,
        Capture::Import,
    )?;
    if usize::try_from(st.excluded).unwrap_or(usize::MAX) == msgs.len() {
        return Err(invalid(
            "An exclusion rule of yours keeps this page out of the record.",
        ));
    }
    let conv_id: Option<String> = conn
        .query_row(
            "SELECT id FROM conversations WHERE conv_key = ?1",
            [format!("{FAMILY}:{key}")],
            |r| r.get(0),
        )
        .optional()?;
    let ent =
        crate::facts::store::create_entity(conn, &a.title, "article", None, "reader", None, now)?;
    conn.execute(
        "INSERT INTO reader_items(entity_id, conversation_id, url, site, kind, saved_at, title, snapshot_html) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![ent, conv_id, a.url, a.site, a.kind, now, a.title, a.snapshot],
    )?;
    item(conn, &ent)
}

/// Save HTML (a page loaded by [`save_url`], a dropped `.html` file, a page from Research).
/// Must run inside `BEGIN IMMEDIATE`.
pub fn save_html(
    conn: &Connection,
    ledger: &Ledger<'_>,
    html: &str,
    url: Option<&str>,
    now: i64,
) -> Result<Item> {
    let page = ingest::web::extract(html);
    let url_n = url.map(ingest::web::normalize_url);
    let title = page
        .title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| url_n.clone())
        .unwrap_or_else(|| "Untitled article".into());
    let site = page.site_name.clone().or_else(|| {
        url_n.as_deref().map(|u| {
            u.split("://")
                .nth(1)
                .unwrap_or(u)
                .split('/')
                .next()
                .unwrap_or("")
                .trim_start_matches("www.")
                .to_string()
        })
    });
    let paras: Vec<(String, Value)> = paragraphs(&page.markdown)
        .into_iter()
        .map(|p| {
            (
                p,
                json!({"author": page.byline, "published_at": page.published_at}),
            )
        })
        .collect();
    store(
        conn,
        ledger,
        &NewArticle {
            url: url_n.as_deref(),
            title,
            site,
            kind: "article",
            paragraphs: paras,
            snapshot: Some(ingest::web::snapshot(html)),
            claimed: None,
        },
        now,
    )
}

/// Save a page by its address: loaded once, now (the person clicked Save, 02 §0.3). Must run
/// inside `BEGIN IMMEDIATE` — load the page first with [`Fetcher::fetch`] outside a transaction and
/// call [`save_html`] when the time between matters.
pub fn save_url(
    conn: &Connection,
    ledger: &Ledger<'_>,
    fetcher: &dyn Fetcher,
    url: &str,
    now: i64,
) -> Result<Item> {
    let u = url.trim();
    if !(u.starts_with("http://") || u.starts_with("https://")) {
        return Err(invalid("a page is saved by its http(s) address"));
    }
    if let Some(id) = item_by_url(conn, &ingest::web::normalize_url(u))? {
        return item(conn, &id);
    }
    let (html, final_url) = fetcher.fetch(u)?;
    save_html(conn, ledger, &html, Some(&final_url), now)
}

/// Save plain text or Markdown (pasted, or a `.txt`/`.md` file).
pub fn save_text(
    conn: &Connection,
    ledger: &Ledger<'_>,
    title: &str,
    body: &str,
    now: i64,
) -> Result<Item> {
    let paras: Vec<(String, Value)> = paragraphs(body)
        .into_iter()
        .map(|p| (p, json!({})))
        .collect();
    let t = title.trim();
    store(
        conn,
        ledger,
        &NewArticle {
            url: None,
            title: if t.is_empty() {
                paras
                    .first()
                    .map_or_else(|| "Untitled".into(), |p| p.0.chars().take(80).collect())
            } else {
                t.chars().take(200).collect()
            },
            site: None,
            kind: "article",
            paragraphs: paras,
            snapshot: None,
            claimed: None,
        },
        now,
    )
}

/// Save a file dropped on the Reader: `.html`/`.htm`, `.txt`/`.md`, `.pdf` (text and page numbers).
pub fn save_file(conn: &Connection, ledger: &Ledger<'_>, path: &Path, now: i64) -> Result<Item> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();
    match ext.as_str() {
        "html" | "htm" => {
            let (html, _) = crate::ingest::text::decode(&std::fs::read(path)?);
            save_html(conn, ledger, &html, None, now)
        }
        "txt" | "md" | "markdown" => {
            let (t, _) = crate::ingest::text::decode(&std::fs::read(path)?);
            save_text(conn, ledger, &name, &t, now)
        }
        "pdf" => {
            let parsed = ingest::pdf::parse(path)?;
            let mut paras = Vec::new();
            let mut title = None;
            for p in parsed {
                title = title.or(p.conv.title.clone());
                for m in p.messages {
                    let page = m.meta.get("location").cloned().unwrap_or(Value::Null);
                    for para in paragraphs(&m.text) {
                        paras.push((para, json!({"location": page})));
                    }
                }
            }
            store(
                conn,
                ledger,
                &NewArticle {
                    url: None,
                    title: title.unwrap_or(name),
                    site: None,
                    kind: "pdf",
                    paragraphs: paras,
                    snapshot: None,
                    claimed: None,
                },
                now,
            )
        }
        _ => Err(invalid(
            "The Reader takes web pages, HTML, text, Markdown and PDF files.",
        )),
    }
}

/// One item.
pub fn item(conn: &Connection, id: &str) -> Result<Item> {
    conn.query_row(
        "SELECT i.entity_id, coalesce(i.title, e.name), i.url, i.site, i.kind, i.saved_at, i.progress, i.position, \
           (SELECT count(*) FROM records r WHERE r.conversation_id = i.conversation_id AND r.is_current = 1 AND r.hidden = 0), \
           (SELECT count(*) FROM highlights h WHERE h.reader_item_id = i.entity_id), i.conversation_id \
         FROM reader_items i JOIN entities e ON e.id = i.entity_id WHERE i.entity_id = ?1",
        [id],
        |r| {
            Ok(Item {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                site: r.get(3)?,
                kind: r.get(4)?,
                saved_at: r.get(5)?,
                progress: r.get(6)?,
                position: r.get(7)?,
                paragraphs: r.get(8)?,
                highlights: r.get(9)?,
                conversation_id: r.get(10)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("reader item {id}")))
}

/// The library, newest first.
pub fn list(conn: &Connection, limit: usize) -> Result<Vec<Item>> {
    let mut st = conn.prepare(
        "SELECT entity_id FROM reader_items ORDER BY saved_at DESC, entity_id DESC LIMIT ?1",
    )?;
    let ids: Vec<String> = st
        .query_map([i64::try_from(limit.clamp(1, 1_000)).unwrap_or(200)], |r| {
            r.get(0)
        })?
        .collect::<std::result::Result<_, _>>()?;
    ids.iter().map(|i| item(conn, i)).collect()
}

const HL_SELECT: &str = "SELECT h.id, h.reader_item_id, coalesce(i.title, ''), i.url, \
   json_extract(h.anchor_json, '$.record'), json_extract(h.anchor_json, '$.start'), json_extract(h.anchor_json, '$.end'), \
   coalesce(json_extract(h.anchor_json, '$.quote'), r.text), h.record_id, r.ledger_seq, h.strength, h.card_note_id, h.created_at \
   FROM highlights h JOIN reader_items i ON i.entity_id = h.reader_item_id JOIN records r ON r.id = h.record_id";

fn hl_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<HighlightOut> {
    Ok(HighlightOut {
        id: r.get(0)?,
        item_id: r.get(1)?,
        title: r.get(2)?,
        url: r.get(3)?,
        paragraph_id: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        start: usize::try_from(r.get::<_, Option<i64>>(5)?.unwrap_or(0)).unwrap_or(0),
        end: usize::try_from(r.get::<_, Option<i64>>(6)?.unwrap_or(0)).unwrap_or(0),
        text: r.get(7)?,
        record_id: r.get(8)?,
        ledger_seq: r.get(9)?,
        strength: r.get(10)?,
        notes: Vec::new(),
        card_note_id: r.get(11)?,
        created_at: r.get(12)?,
    })
}

fn with_notes(conn: &Connection, mut h: HighlightOut) -> Result<HighlightOut> {
    let mut st = conn.prepare_cached(
        "SELECT r.id, r.text, r.created_at FROM links l JOIN records r ON r.id = l.from_id \
          WHERE l.to_type = 'highlight' AND l.to_id = ?1 AND l.from_type = 'record' AND l.rel = 'relates_to' \
          ORDER BY r.created_at",
    )?;
    h.notes = st
        .query_map([&h.id], |r| {
            Ok(MarginNote {
                record_id: r.get(0)?,
                text: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(h)
}

/// One highlight.
pub fn highlight(conn: &Connection, id: &str) -> Result<HighlightOut> {
    let h = conn
        .query_row(&format!("{HL_SELECT} WHERE h.id = ?1"), [id], hl_row)
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("highlight {id}")))?;
    with_notes(conn, h)
}

/// An article with its paragraphs and highlights.
pub fn article(conn: &Connection, id: &str) -> Result<Article> {
    let it = item(conn, id)?;
    let mut st = conn.prepare(
        "SELECT id, text FROM records WHERE conversation_id = ?1 AND is_current = 1 AND hidden = 0 \
          ORDER BY position, num",
    )?;
    let rows: Vec<(String, String)> = st
        .query_map([&it.conversation_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut hs = conn.prepare(&format!(
        "{HL_SELECT} WHERE h.reader_item_id = ?1 ORDER BY h.created_at"
    ))?;
    let all: Vec<HighlightOut> = hs
        .query_map([id], hl_row)?
        .collect::<std::result::Result<_, _>>()?;
    let mut paragraphs = Vec::new();
    for (i, (rid, t)) in rows.into_iter().enumerate() {
        let mut highlights = Vec::new();
        for h in all.iter().filter(|h| h.paragraph_id == rid) {
            highlights.push(with_notes(conn, h.clone())?);
        }
        paragraphs.push(Paragraph {
            i,
            heading: t.starts_with('#'),
            text: t.trim_start_matches('#').trim().to_string(),
            record_id: rid,
            highlights,
        });
    }
    Ok(Article {
        item: it,
        paragraphs,
    })
}

/// Reading progress: a layout change, no ledger entry (02 §0.2 rule 2).
pub fn set_progress(
    conn: &Connection,
    id: &str,
    progress: f64,
    position: i64,
    now: i64,
) -> Result<()> {
    if !(0.0..=1.0).contains(&progress) || position < 0 {
        return Err(invalid("progress is 0–1, position a paragraph"));
    }
    let n = conn.execute(
        "UPDATE reader_items SET progress = max(progress, ?2), position = ?3, \
           read_at = CASE WHEN ?2 >= 0.98 THEN coalesce(read_at, ?4) ELSE read_at END WHERE entity_id = ?1",
        params![id, progress, position, now],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("reader item {id}")));
    }
    Ok(())
}

fn marks_conversation() -> NormConversation {
    NormConversation {
        external_id: MARKS_CONVERSATION.into(),
        title: Some("Reader: highlights and notes".into()),
        meta: json!({"reader": true}),
        ..NormConversation::default()
    }
}

/// Highlight `start..end` (characters) of a paragraph. The highlight is a record of the person
/// (`author = human`) holding the marked words in quotation marks and their source; the paragraph
/// stays `quoted` (02 §8.3). Must run inside `BEGIN IMMEDIATE`.
pub fn add_highlight(
    conn: &Connection,
    ledger: &Ledger<'_>,
    item_id: &str,
    paragraph: &str,
    start: usize,
    end: usize,
    now: i64,
) -> Result<HighlightOut> {
    let it = item(conn, item_id)?;
    let para: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT text, conversation_id FROM records WHERE id = ?1 AND is_current = 1",
            [paragraph],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((ptext, conv)) = para else {
        return Err(Error::NotFound(format!("paragraph {paragraph}")));
    };
    if conv != it.conversation_id {
        return Err(invalid("the paragraph is not part of this article"));
    }
    let chars: Vec<char> = ptext.chars().collect();
    if start >= end || end > chars.len() {
        return Err(invalid(format!(
            "the range {start}..{end} lies outside the paragraph ({} characters)",
            chars.len()
        )));
    }
    // trim spaces at the edges of the selection
    let (mut a, mut b) = (start, end);
    while a < b && chars[a].is_whitespace() {
        a += 1;
    }
    while b > a && chars[b - 1].is_whitespace() {
        b -= 1;
    }
    let marked: String = chars[a..b].iter().collect();
    if marked.split_whitespace().count() == 0 {
        return Err(invalid("mark some words"));
    }
    let id = new_id("hl");
    let src = crate::record::ensure_source(conn, KIND, "Reader", None, now)?;
    // the sealed content is the marked words and their source (02 §8.3); the words are quoted
    let sealed = format!(
        "\u{201c}{marked}\u{201d} \u{2014} {}{}",
        it.title,
        it.url
            .as_deref()
            .map(|u| format!(" \u{b7} {u}"))
            .unwrap_or_default()
    );
    let msg = NormMessage {
        external_id: id.clone(),
        speaker: "user".into(),
        author: "human".into(),
        display_name: None,
        text: sealed,
        meta: json!({"highlight": {"id": id, "of": paragraph, "start": a, "end": b,
                     "item": item_id, "title": it.title, "url": it.url}, "quoted": true}),
        dedupe_extra: Some(id.clone()),
        ..NormMessage::default()
    };
    let st = ingest::store_batch(
        conn,
        ledger,
        &src,
        KIND,
        FAMILY,
        &marks_conversation(),
        &[msg],
        Capture::Live,
    )?;
    let rec =
        st.ids.first().cloned().ok_or_else(|| {
            invalid("an exclusion rule of yours keeps this text out of the record")
        })?;
    conn.execute(
        "INSERT INTO highlights(id, reader_item_id, record_id, anchor_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            item_id,
            rec,
            json!({"record": paragraph, "start": a, "end": b, "quote": marked}).to_string(),
            now
        ],
    )?;
    highlight(conn, &id)
}

/// A margin note on a highlight: the person's own record, linked `relates_to` (02 §8.3). Must run
/// inside `BEGIN IMMEDIATE`.
pub fn add_note(
    conn: &Connection,
    ledger: &Ledger<'_>,
    highlight_id: &str,
    body: &str,
    now: i64,
) -> Result<HighlightOut> {
    let h = highlight(conn, highlight_id)?;
    let t = body.trim();
    if t.is_empty() {
        return Err(invalid("write the note first"));
    }
    if t.chars().count() > 10_000 {
        return Err(invalid("a margin note is at most 10,000 characters"));
    }
    let src = crate::record::ensure_source(conn, KIND, "Reader", None, now)?;
    let msg = NormMessage {
        external_id: new_id("mrg"),
        speaker: "user".into(),
        author: "human".into(),
        text: t.to_string(),
        meta: json!({"margin_note": {"highlight": highlight_id, "item": h.item_id}}),
        ..NormMessage::default()
    };
    let st = ingest::store_batch(
        conn,
        ledger,
        &src,
        KIND,
        FAMILY,
        &marks_conversation(),
        &[msg],
        Capture::Live,
    )?;
    let rec =
        st.ids.first().cloned().ok_or_else(|| {
            invalid("an exclusion rule of yours keeps this text out of the record")
        })?;
    conn.execute(
        "INSERT OR IGNORE INTO links(id, from_type, from_id, to_type, to_id, rel, origin, created_at, created_by) \
         VALUES (?1, 'record', ?2, 'highlight', ?3, 'relates_to', 'user', ?4, 'user')",
        params![new_id("link"), rec, highlight_id, now],
    )?;
    highlight(conn, highlight_id)
}

/// Highlights, newest first: all, or those whose words or margin notes hold `query`, or made
/// since `since` (ms). For MCP `highlights` and the CLI.
pub fn highlights(
    conn: &Connection,
    query: Option<&str>,
    since: Option<i64>,
    limit: usize,
) -> Result<Vec<HighlightOut>> {
    let mut st = conn.prepare(&format!(
        "{HL_SELECT} WHERE h.created_at >= ?1 ORDER BY h.created_at DESC, h.id DESC"
    ))?;
    let all: Vec<HighlightOut> = st
        .query_map([since.unwrap_or(0)], hl_row)?
        .collect::<std::result::Result<_, _>>()?;
    let words: Vec<String> = query.map(text::stems).unwrap_or_default();
    let mut out = Vec::new();
    for h in all {
        let h = with_notes(conn, h)?;
        if !words.is_empty() {
            let mut have: HashSet<String> = text::stems(&h.text).into_iter().collect();
            have.extend(text::stems(&h.title));
            for n in &h.notes {
                have.extend(text::stems(&n.text));
            }
            if !words.iter().all(|w| have.contains(w)) {
                continue;
            }
        }
        out.push(h);
        if out.len() >= limit.clamp(1, 500) {
            break;
        }
    }
    Ok(out)
}

/// Lexical similarity of two texts: cosine over their content stems.
#[must_use]
pub fn similarity(a: &str, b: &str) -> f64 {
    let x: HashSet<String> = text::stems(a).into_iter().collect();
    let y: HashSet<String> = text::stems(b).into_iter().collect();
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss, reason = "small counts")]
    {
        x.iter().filter(|w| y.contains(*w)).count() as f64 / ((x.len() * y.len()) as f64).sqrt()
    }
}

/// An own entry that matches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connected {
    /// `rec_…`
    pub record_id: String,
    /// The text (first 280 characters).
    pub text: String,
    /// When.
    pub created_at: i64,
    /// Conversation title.
    pub conversation: Option<String>,
    /// Similarity.
    pub score: f64,
}

/// Own entries (the person's and their AIs', not other Reader text) that match `text`, best first;
/// `after`: only entries made after this moment.
pub fn connected(
    conn: &Connection,
    text_in: &str,
    after: Option<i64>,
    max: usize,
) -> Result<Vec<Connected>> {
    let mut words: Vec<String> = text_in
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4 && !crate::recall::query::is_stop(&w.to_lowercase()))
        .map(str::to_lowercase)
        .collect();
    words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    words.dedup();
    words.truncate(10);
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let fq = words
        .iter()
        .map(|w| format!("\"{}\"", w.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ");
    let mut st = conn.prepare_cached(
        "SELECT r.id, r.text, r.created_at, c.title FROM fts_records f JOIN records r ON r.num = f.rowid \
           JOIN sources s ON s.id = r.source_id LEFT JOIN conversations c ON c.id = r.conversation_id \
          WHERE fts_records MATCH ?1 AND r.is_current = 1 AND r.hidden = 0 AND r.author IN ('human','machine') \
            AND s.kind <> 'reader' AND coalesce(c.not_mine, 0) = 0 AND r.created_at > ?2 \
          ORDER BY bm25(fts_records) LIMIT 200",
    )?;
    let rows: Vec<(String, String, i64, Option<String>)> = st
        .query_map(params![fq, after.unwrap_or(i64::MIN)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut out: Vec<Connected> = rows
        .into_iter()
        .map(|(id, t, at, conv)| Connected {
            score: similarity(text_in, &t),
            record_id: id,
            text: t.chars().take(280).collect(),
            created_at: at,
            conversation: conv,
        })
        .filter(|c| c.score >= LEXICAL_MIN)
        .collect();
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.created_at.cmp(&a.created_at))
    });
    let mut out = once_per_text(out);
    out.truncate(max);
    Ok(out)
}

/// The same words said again (a repeated dialogue, a pasted line) show once in CONNECTED: the best
/// and newest of them, which the order already puts first.
fn once_per_text(v: Vec<Connected>) -> Vec<Connected> {
    let mut seen = std::collections::HashSet::new();
    v.into_iter()
        .filter(|c| seen.insert(c.text.trim().to_lowercase()))
        .collect()
}

/// CONNECTED for a paragraph (02 §8.2): up to five own entries, with their dates.
pub fn connected_to(conn: &Connection, paragraph: &str) -> Result<Vec<Connected>> {
    let t: String = conn
        .query_row("SELECT text FROM records WHERE id = ?1", [paragraph], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("paragraph {paragraph}")))?;
    connected(conn, &t, None, CONNECTED_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_split_on_blank_lines_and_headings() {
        let p = paragraphs("# Title\nFirst line\nsame block\n\nSecond.\n## Sub\nThird.");
        assert_eq!(
            p,
            vec![
                "# Title",
                "First line\nsame block",
                "Second.",
                "## Sub",
                "Third."
            ]
        );
    }

    #[test]
    fn connected_shows_the_same_words_once() {
        let c = |id: &str, t: &str, at: i64| Connected {
            score: 0.5,
            record_id: id.into(),
            text: t.into(),
            created_at: at,
            conversation: None,
        };
        let v = once_per_text(vec![
            c("a", "The provider needs two weeks' notice.", 3),
            c("b", "the provider needs two weeks' notice. ", 2),
            c("c", "Fieldbook works without a signal.", 1),
        ]);
        let ids: Vec<&str> = v.iter().map(|x| x.record_id.as_str()).collect();
        assert_eq!(ids, ["a", "c"]);
    }

    #[test]
    fn lexical_similarity() {
        assert!(similarity("The sync server keeps a log", "a log the sync server keeps") > 0.99);
        assert!(similarity("sync server", "banana bread recipe") < 0.01);
    }
}
