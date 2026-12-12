//! Roam Research JSON export (02 §1.1, Logseq/Roam line): an array of pages
//! `{"title","uid","create-time","edit-time","children":[{"string","uid","create-time","children"}]}`
//! with times in ms. Every page is a document: its blocks as an indented outline, block uids in
//! `meta.block_ids`, `((uid))` references in `meta.block_refs`. `claimed_at` is the page's
//! `create-time`, else its earliest block's; a daily page (`March 3rd, 2026`) is marked.

use super::text::FileOptions;
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "roam";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise an export by content: a JSON array of pages with `title` and blocks with `string`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let t = tc::head_text(&s.head)?;
    let t = t.trim_start();
    (t.starts_with('[')
        && t.contains("\"title\"")
        && t.contains("\"string\"")
        && (t.contains("\"create-time\"") || t.contains("\"edit-time\"")))
    .then_some(0.95)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

fn walk(
    blocks: Option<&Value>,
    depth: usize,
    lines: &mut Vec<String>,
    ids: &mut Vec<String>,
    first: &mut Option<i64>,
) {
    for b in blocks.and_then(Value::as_array).into_iter().flatten() {
        if let Some(s) = b.get("string").and_then(Value::as_str) {
            lines.push(format!("{}- {s}", "  ".repeat(depth)));
        }
        if let Some(u) = b.get("uid").and_then(Value::as_str) {
            ids.push(u.to_string());
        }
        if let Some(t) = b.get("create-time").and_then(Value::as_i64) {
            *first = Some(first.map_or(t, |f| f.min(t)));
        }
        walk(b.get("children"), depth + 1, lines, ids, first);
    }
}

/// `March 3rd, 2026` → the daily-page date.
fn daily(title: &str) -> Option<String> {
    const M: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (md, y) = title.split_once(", ")?;
    let (m, d) = md.split_once(' ')?;
    let mon = M.iter().position(|x| *x == m)? + 1;
    let d: u8 = d.trim_end_matches(char::is_alphabetic).parse().ok()?;
    let y: u16 = y.trim().parse().ok()?;
    Some(format!("{y:04}-{mon:02}-{d:02}"))
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    static REF: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\(\(([A-Za-z0-9_-]{6,})\)\)").ok());
    let v = tc::read_json(path, |n| tc::has_ext(n, &["json"]))?;
    let pages = v
        .as_array()
        .ok_or_else(|| super::text::not_a("a Roam export"))?;
    let mut out = Vec::new();
    for p in pages {
        let Some(title) = p.get("title").and_then(Value::as_str) else {
            continue;
        };
        let uid = p.get("uid").and_then(Value::as_str).unwrap_or(title);
        let (mut lines, mut ids, mut first) = (Vec::new(), Vec::new(), None);
        walk(p.get("children"), 0, &mut lines, &mut ids, &mut first);
        let body = lines.join("\n");
        let refs: Vec<String> = REF.as_ref().map_or_else(Vec::new, |re| {
            re.captures_iter(&body).map(|c| c[1].to_string()).collect()
        });
        let mut meta = json!({"page_uid": uid});
        if !ids.is_empty() {
            meta["block_ids"] = json!(ids);
        }
        if !refs.is_empty() {
            meta["block_refs"] = json!(refs);
        }
        if let Some(d) = daily(title) {
            meta["daily_note"] = json!(d);
        }
        let created = p.get("create-time").and_then(Value::as_i64).or(first);
        out.push(tc::doc(
            Doc {
                external_id: format!("page:{uid}"),
                title: Some(title.to_string()),
                body,
                claimed: created.map(|ms| tc::at_ms(ms, "create-time")),
                meta,
            },
            opts,
        ));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
