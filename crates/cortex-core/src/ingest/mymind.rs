//! mymind export (02 §1.2): `cards.csv` (`id,type,title,url,content,note,tags,created`) with the
//! card files next to it (`files/<id>.*`). Every card is a conversation: what it holds from
//! elsewhere (an article, a quote, a link, an image's caption) is `quoted`, the person's own note
//! on it `human`; a card of type `Note` is the person's. Images are not read here (no OCR in the
//! importer); the file is named in `meta.files` and the Image importer can take it.

use super::text::{self, FileOptions};
use super::tools_common as tc;
use super::{NormConversation, Parsed, Sniff};
use crate::error::Result;
use serde_json::json;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "mymind";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

const HEADER: &str = "id,type,title,url,content,note,tags,created";

/// Recognise the export: `cards.csv` with mymind's header (in a folder, a ZIP or alone).
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let named = s.dir_entries.iter().any(|e| e == "cards.csv")
        || s.zip_entries.iter().any(|(n, _)| n.ends_with("cards.csv"));
    if named {
        return Some(0.95);
    }
    tc::first_line(&s.head)
        .filter(|l| l.starts_with(HEADER))
        .map(|_| 0.95)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse an export with the hub's zone for times without an offset.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let mut input = super::export_common::Input::open(path)?;
    let files: Vec<String> = input
        .entries
        .iter()
        .map(|e| e.name.clone())
        .filter(|n| n.contains("files/"))
        .collect();
    let i = if input.is_single_file() {
        Some(0)
    } else {
        input.by_base("cards.csv")
    };
    let i = i.ok_or_else(|| text::not_a("a mymind export"))?;
    let raw = input.read_all(i, tc::MAX_ENTRY)?.unwrap_or_default();
    let (content, _) = text::decode(&raw);
    let (header, rows) = tc::table(&content);
    if header.join(",").to_lowercase() != HEADER {
        return Err(text::not_a("a mymind export"));
    }
    let mut out = Vec::new();
    for r in rows {
        let g = |k: &str| {
            r.get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let Some(id) = g("id") else { continue };
        let kind = g("type").unwrap_or_else(|| "Note".into());
        let at = g("created").and_then(|t| tc::date(&t, opts, "created"));
        let tags: Vec<String> = g("tags")
            .map(|t| t.split(',').map(|x| x.trim().to_string()).collect())
            .unwrap_or_default();
        let own = kind.eq_ignore_ascii_case("note");
        let mut messages = Vec::new();
        if let Some(c) = g("content") {
            let voice = if own { tc::MINE } else { tc::QUOTED };
            messages.push(tc::item(
                format!("{id}#content"),
                voice,
                c,
                at.as_ref(),
                json!({"card_type": kind, "url": g("url")}),
            ));
        }
        if let Some(n) = g("note") {
            let mut meta = json!({"card_type": kind});
            if !messages.is_empty() {
                meta["relates_to_ext"] = json!(format!("{id}#content"));
            }
            messages.push(tc::item(
                format!("{id}#note"),
                tc::MINE,
                n,
                at.as_ref(),
                meta,
            ));
        }
        let own_files: Vec<&String> = files
            .iter()
            .filter(|f| super::export_common::base_name(f).starts_with(&format!("{id}.")))
            .collect();
        out.push(Parsed {
            conv: NormConversation {
                external_id: format!("card:{id}"),
                title: g("title").or_else(|| {
                    messages
                        .first()
                        .map(|m| super::export_common::short(&m.text, 60))
                }),
                meta: json!({"card_type": kind, "url": g("url"), "tags": tags, "files": own_files}),
                ..NormConversation::default()
            },
            messages,
        });
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
