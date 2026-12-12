//! Readwise CSV export (04 §15.20): `Highlight, Book Title, Book Author, Amazon Book ID, Note,
//! Color, Tags, Location Type, Location, Highlighted at, Document tags`. Mapped like Kindle: the
//! highlight is `quoted`, its note `human` (linked `relates_to`); a book is one conversation shared
//! with Kindle (`book:<title>`, family `reading`), so a Kindle highlight that comes again through
//! Readwise is only an alias (04 test 35). The API form needs a token and the network and is not
//! built (D-079).

use super::text::{self, FileOptions};
use super::tools_common as tc;
use super::{NormConversation, Parsed, Sniff};
use crate::error::Result;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "readwise";
/// Dedupe family of the kind (cross-dedupe with Kindle).
pub const FAMILY: &str = "reading";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise the CSV by its header.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let l = tc::first_line(&s.head)?;
    (l.starts_with("highlight,book title,book author")).then_some(0.97)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's zone for times without an offset.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let raw = tc::read_entry(path, |n| tc::has_ext(n, &["csv"]))?;
    let (content, _) = text::decode(&raw);
    let (header, rows) = tc::table(&content);
    if !header.iter().any(|h| h == "Highlight") {
        return Err(text::not_a("a Readwise export"));
    }
    let mut books: BTreeMap<String, Parsed> = BTreeMap::new();
    let get = |r: &BTreeMap<String, String>, k: &str| {
        r.get(k)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    for r in &rows {
        let (Some(hl), Some(book)) = (get(r, "Highlight"), get(r, "Book Title")) else {
            continue;
        };
        let key = super::kindle::book_key(&book);
        let p = books.entry(key.clone()).or_insert_with(|| Parsed {
            conv: NormConversation {
                external_id: key,
                title: Some(book.clone()),
                meta: json!({"book": book, "author": get(r, "Book Author")}),
                ..NormConversation::default()
            },
            messages: Vec::new(),
        });
        let at = get(r, "Highlighted at").and_then(|t| tc::date(&t, opts, "highlighted_at"));
        let loc = get(r, "Location").unwrap_or_default();
        let ext = format!("{book}#{loc}#highlight#{}", text::sha8(&hl));
        let tags: Vec<String> = get(r, "Tags")
            .map(|t| {
                t.split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let meta = json!({"book": book, "location": loc, "location_type": get(r, "Location Type"),
                          "color": get(r, "Color"), "tags": tags, "quoted_author": get(r, "Book Author")});
        p.messages
            .push(tc::item(ext.clone(), tc::QUOTED, hl, at.as_ref(), meta));
        if let Some(note) = get(r, "Note") {
            let meta = json!({"book": book, "relates_to_ext": ext});
            p.messages.push(tc::item(
                format!("{ext}#note"),
                tc::MINE,
                note,
                at.as_ref(),
                meta,
            ));
        }
    }
    Ok(tc::versioned(books.into_values().collect(), PARSER_VERSION))
}
