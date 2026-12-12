//! Logseq graph folder (02 §1.1, Logseq/Roam line): `logseq/config.edn`, `pages/*.md`,
//! `journals/YYYY_MM_DD.md`. Only `pages/` and `journals/` are read (never `logseq/bak/`, the
//! app's backups). Page properties (`key:: value` lines before the first block) go to
//! `meta.properties`; block properties `id:: <uuid>` are block ids (→ `meta.block_ids`, the line
//! leaves the text); `((uuid))` references stay in the text and are listed in `meta.block_refs`.
//! A journal's date comes from its file name, local in the hub's zone.

use super::text::{self, FileOptions};
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Map, Value};
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "logseq";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise a graph: `logseq/config.edn` next to `pages/` or `journals/`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let has = |p: &str| {
        s.dir_entries
            .iter()
            .any(|e| e == p || e.starts_with(&format!("{p}/")))
    };
    (has("logseq/config.edn") && (has("pages") || has("journals"))).then_some(0.97)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// `2026_03_03` (Logseq's default journal file name) → a date.
fn journal_date(stem: &str) -> Option<(i16, i8, i8)> {
    let p: Vec<&str> = stem.split(['_', '-']).collect();
    match p.as_slice() {
        [y, m, d] if y.len() == 4 => Some((y.parse().ok()?, m.parse().ok()?, d.parse().ok()?)),
        _ => None,
    }
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    if !path.join("logseq").is_dir() {
        return Err(text::not_a("a Logseq graph"));
    }
    let mut out = Vec::new();
    for dir in ["pages", "journals"] {
        let folder = path.join(dir);
        if !folder.is_dir() {
            continue;
        }
        for file in text::collect_files(&folder, &["md"]) {
            out.push(page(path, &file, dir == "journals", opts)?);
        }
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}

fn page(root: &Path, file: &Path, journal: bool, opts: &FileOptions<'_>) -> Result<Parsed> {
    static ID: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*id:: ([0-9a-fA-F-]{36})\s*$").ok());
    static REF: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\(\(([0-9a-fA-F-]{36})\)\)").ok());
    let content = tc::read_text(file)?;
    let stem = text::stem(file);
    let mut props = Map::new();
    let mut ids = Vec::new();
    let mut body = Vec::new();
    let mut head = true;
    for line in content.lines() {
        if head {
            if let Some((k, v)) = line
                .split_once(":: ")
                .filter(|(k, _)| !k.starts_with(['-', ' ', '\t']))
            {
                props.insert(k.trim().to_string(), json!(v.trim()));
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            head = false;
        }
        if let Some(c) = ID.as_ref().and_then(|re| re.captures(line)) {
            ids.push(c[1].to_lowercase());
            continue;
        }
        body.push(line.replace('\t', "  "));
    }
    let body = body.join("\n");
    let refs: Vec<String> = REF.as_ref().map_or_else(Vec::new, |re| {
        re.captures_iter(&body)
            .map(|c| c[1].to_lowercase())
            .collect()
    });
    let title = props
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| stem.replace("___", "/"), str::to_string);
    let rel = file
        .strip_prefix(root)
        .map_or_else(|_| stem.clone(), |p| p.to_string_lossy().into_owned());
    let mut meta = json!({"path": rel});
    let tags = tc::tags(props.get("tags"));
    if !tags.is_empty() {
        meta["tags"] = json!(tags);
    }
    if !props.is_empty() {
        meta["properties"] = Value::Object(props);
    }
    if !ids.is_empty() {
        meta["block_ids"] = json!(ids);
    }
    if !refs.is_empty() {
        meta["block_refs"] = json!(refs);
    }
    let mut claimed = None;
    if journal {
        if let Some(d) = journal_date(&stem) {
            meta["daily_note"] = json!(format!("{:04}-{:02}-{:02}", d.0, d.1, d.2));
            claimed = text::local_time(d, None, &opts.zone(), "daily_note");
        }
    }
    let claimed = claimed.or_else(|| text::file_claimed(file));
    Ok(tc::doc(
        Doc {
            external_id: format!("page:{rel}"),
            title: Some(title),
            body,
            claimed,
            meta,
        },
        opts,
    ))
}
