//! Heptabase export (02 §1.1): a folder with `Card Library/<title>.md` (one card each) and, where
//! the export has it, `All-Data.json` with `cards` (`id`, `title`, `createdTime`), `whiteboards`
//! and `cardInstances` (a card's place on a whiteboard). Every card is a document; its places go to
//! `meta.whiteboards` (`[{name, x, y}]`) and connections to `meta.connected_to`. Without the JSON
//! the cards come without positions and with the file's time (02: "sonst Notes ohne Positionen").

use super::text::{self, FileOptions};
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "heptabase";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise an export: a `Card Library/` with notes, or `All-Data.json` with cards.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let cards = s
        .dir_entries
        .iter()
        .any(|e| e.starts_with("Card Library/") && tc::has_ext(e, &["md"]));
    let data = s.dir_entries.iter().any(|e| e == "All-Data.json");
    (cards || data).then_some(if cards && data { 0.97 } else { 0.92 })
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let lib = path.join("Card Library");
    if !lib.is_dir() {
        return Err(text::not_a("a Heptabase export"));
    }
    let data: Value = std::fs::read(path.join("All-Data.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let arr = |k: &str| {
        data.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let boards: HashMap<String, String> = arr("whiteboards")
        .iter()
        .filter_map(|w| Some((s(w, "id")?, s(w, "name")?)))
        .collect();
    let by_title: HashMap<String, Value> = arr("cards")
        .into_iter()
        .filter_map(|c| Some((s(&c, "title")?, c)))
        .collect();
    let title_of: HashMap<String, String> = by_title
        .iter()
        .filter_map(|(t, c)| Some((s(c, "id")?, t.clone())))
        .collect();
    let mut out = Vec::new();
    for file in text::collect_files(&lib, &["md"]) {
        let content = tc::read_text(&file)?;
        let stem = text::stem(&file);
        let mut body = content.as_str();
        let mut title = stem.clone();
        if let Some(rest) = content.trim_start().strip_prefix("# ") {
            let (t, after) = rest.split_once('\n').unwrap_or((rest, ""));
            title = t.trim().to_string();
            body = after;
        }
        let card = by_title.get(&title).or_else(|| by_title.get(&stem));
        let id = card.and_then(|c| s(c, "id"));
        let mut meta = json!({"path": format!("Card Library/{}", file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))});
        if let Some(id) = &id {
            meta["card_id"] = json!(id);
            let places: Vec<Value> = arr("cardInstances")
                .iter()
                .filter(|i| s(i, "cardId").as_deref() == Some(id))
                .map(|i| {
                    json!({"whiteboard": s(i, "whiteboardId").and_then(|w| boards.get(&w).cloned()),
                           "x": i.get("x"), "y": i.get("y")})
                })
                .collect();
            if !places.is_empty() {
                meta["whiteboards"] = json!(places);
            }
            let linked: Vec<String> = arr("connections")
                .iter()
                .filter(|c| s(c, "beginId").as_deref() == Some(id))
                .filter_map(|c| title_of.get(&s(c, "endId")?).cloned())
                .collect();
            if !linked.is_empty() {
                meta["connected_to"] = json!(linked);
            }
        }
        let claimed = card
            .and_then(|c| s(c, "createdTime"))
            .and_then(|t| tc::rfc(&t, "createdTime"))
            .or_else(|| text::file_claimed(&file));
        out.push(tc::doc(
            Doc {
                external_id: id.map_or_else(|| format!("file:{stem}"), |i| format!("card:{i}")),
                title: Some(title),
                body: body.to_string(),
                claimed,
                meta,
            },
            opts,
        ));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
