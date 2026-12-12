//! Capacities Markdown export (02 §1.1): one folder per object type (`Pages/`, `People/`,
//! `DailyNotes/`, `Weblinks/` …) with one note per object; the object type stands in the
//! frontmatter (`type: Person`). Every object is a document; the type goes to `meta.type`
//! (Collections build on it, 02 §4), the other fields to `meta.frontmatter`. A weblink names its
//! source, so its words count as quoted when the person answered "Mixed".

use super::text::{self, FileOptions};
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "capacities";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Type folders of an export.
const TYPE_DIRS: &[&str] = &[
    "Pages",
    "People",
    "DailyNotes",
    "Weblinks",
    "Books",
    "Projects",
    "Images",
    "PDFs",
    "Tags",
    "Organizations",
    "Meetings",
    "Questions",
    "Definitions",
    "Atomic notes",
];

/// Recognise an export: two or more type folders with notes, and a note whose frontmatter names
/// its `type`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let dirs = TYPE_DIRS
        .iter()
        .filter(|d| {
            s.dir_entries
                .iter()
                .any(|e| e.starts_with(&format!("{d}/")) && tc::has_ext(e, &["md"]))
        })
        .count();
    if dirs < 2 {
        return None;
    }
    let typed = s
        .dir_entries
        .iter()
        .filter(|e| tc::has_ext(e, &["md"]))
        .take(5)
        .any(|e| {
            tc::read_text(&s.path.join(e)).is_ok_and(|t| {
                let (front, _) = tc::split_front(&t);
                front.get("type").is_some_and(Value::is_string)
            })
        });
    typed.then_some(0.95)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let root = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(Path::new("."))
    };
    let mut out = Vec::new();
    for file in text::collect_files(path, &["md"]) {
        let content = tc::read_text(&file)?;
        let (mut front, body) = tc::split_front(&content);
        let rel = file
            .strip_prefix(root)
            .map_or_else(|_| text::stem(&file), |p| p.to_string_lossy().into_owned());
        let kind = front
            .remove("type")
            .and_then(|v| v.as_str().map(str::to_string))
            .or_else(|| {
                rel.split('/')
                    .next()
                    .filter(|_| rel.contains('/'))
                    .map(str::to_string)
            });
        let tags = tc::tags(front.remove("tags").as_ref());
        let mut claimed = None;
        for key in ["created", "createdAt", "date"] {
            if let Some(v) = front.remove(key) {
                let raw = v.as_str().map_or_else(|| v.to_string(), str::to_string);
                claimed = claimed.or_else(|| tc::date(&raw, opts, "frontmatter"));
            }
        }
        let mut body = body.to_string();
        let mut title = front
            .remove("title")
            .and_then(|v| v.as_str().map(str::to_string));
        if let Some(rest) = body.trim_start().strip_prefix("# ") {
            let (t, after) = rest.split_once('\n').unwrap_or((rest, ""));
            title = title.or_else(|| Some(t.trim().to_string()));
            body = after.to_string();
        }
        let mut meta = json!({"path": rel});
        if let Some(k) = &kind {
            meta["type"] = json!(k);
        }
        if k_is_daily(kind.as_deref()) {
            meta["daily_note"] = json!(text::stem(&file));
            claimed = claimed.or_else(|| tc::date(&text::stem(&file), opts, "daily_note"));
        }
        if !tags.is_empty() {
            meta["tags"] = json!(tags);
        }
        if !front.is_empty() {
            meta["frontmatter"] = Value::Object(front);
        }
        out.push(tc::doc(
            Doc {
                external_id: format!("obj:{}", text::doc_id(&opts.identity_path(&file))),
                title: title.or_else(|| Some(text::stem(&file))),
                body,
                claimed,
                meta,
            },
            opts,
        ));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}

fn k_is_daily(kind: Option<&str>) -> bool {
    kind.is_some_and(|k| k.eq_ignore_ascii_case("dailynote") || k == "DailyNotes")
}
