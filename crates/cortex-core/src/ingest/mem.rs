//! Mem export (02 §1.2): JSON `{"mems":[{"id","title","markdown","created_at","updated_at",
//! "collections"}]}` (a bare array is read too). Every mem is a document with its
//! `created_at`; collections go to `meta.collections`. The export shape is the one of the fixture
//! (`tests/fixtures/ingest/mem/`); Mem's real export is to be checked against it when one is at
//! hand (D-079).

use super::text::FileOptions;
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "mem";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise an export by content: mems with `markdown` and `created_at`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let t = tc::head_text(&s.head)?;
    (t.contains("\"markdown\"")
        && t.contains("\"created_at\"")
        && (t.contains("\"mems\"") || t.trim_start().starts_with('[')))
    .then_some(if t.contains("\"mems\"") { 0.95 } else { 0.7 })
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let v = tc::read_json(path, |n| tc::has_ext(n, &["json"]))?;
    let items = v
        .get("mems")
        .or(Some(&v))
        .and_then(Value::as_array)
        .ok_or_else(|| super::text::not_a("a Mem export"))?;
    let mut out = Vec::new();
    for m in items {
        let (Some(id), Some(md)) = (
            m.get("id").and_then(Value::as_str),
            m.get("markdown").and_then(Value::as_str),
        ) else {
            continue;
        };
        let title = m.get("title").and_then(Value::as_str).map(str::to_string);
        let mut meta = json!({"mem_id": id});
        if let Some(c) = m
            .get("collections")
            .filter(|c| c.as_array().is_some_and(|a| !a.is_empty()))
        {
            meta["collections"] = c.clone();
        }
        if let Some(u) = m.get("updated_at") {
            meta["updated"] = u.clone();
        }
        out.push(tc::doc(
            Doc {
                external_id: format!("mem:{id}"),
                title: title.or_else(|| Some(super::export_common::short(md, 60))),
                body: md.to_string(),
                claimed: m
                    .get("created_at")
                    .and_then(Value::as_str)
                    .and_then(|t| tc::rfc(t, "created_at")),
                meta,
            },
            opts,
        ));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
