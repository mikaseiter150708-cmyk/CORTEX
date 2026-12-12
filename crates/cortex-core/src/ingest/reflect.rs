//! Reflect export (02 §1.2): JSON `{"notes":[{"id","subject","text","created_at","updated_at",
//! "daily_at","tags"}]}`. Every note is a document; a daily note (`daily_at`) is marked and dated
//! by its day when it has no creation time. The export shape is the one of the fixture
//! (`tests/fixtures/ingest/reflect/`), to be checked against a real export (D-079).

use super::text::FileOptions;
use super::tools_common::{self as tc, Doc};
use super::{Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::Path;

/// `sources.kind`.
pub const KIND: &str = "reflect";
/// Dedupe family of the kind.
pub const FAMILY: &str = "notes";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise an export by content: `notes` with `subject`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let t = tc::head_text(&s.head)?;
    (t.trim_start().starts_with('{') && t.contains("\"notes\"") && t.contains("\"subject\""))
        .then_some(0.93)
}

/// Parse with the defaults.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with the hub's choices.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    let v = tc::read_json(path, |n| tc::has_ext(n, &["json"]))?;
    let notes = v
        .get("notes")
        .and_then(Value::as_array)
        .ok_or_else(|| super::text::not_a("a Reflect export"))?;
    let mut out = Vec::new();
    for n in notes {
        let s = |k: &str| n.get(k).and_then(Value::as_str);
        let (Some(id), Some(body)) = (s("id"), s("text").or_else(|| s("markdown"))) else {
            continue;
        };
        let mut meta = json!({"note_id": id});
        let tags = tc::tags(n.get("tags"));
        if !tags.is_empty() {
            meta["tags"] = json!(tags);
        }
        if let Some(d) = s("daily_at") {
            meta["daily_note"] = json!(d);
        }
        let claimed = s("created_at")
            .and_then(|t| tc::rfc(t, "created_at"))
            .or_else(|| s("daily_at").and_then(|d| tc::date(d, opts, "daily_note")));
        out.push(tc::doc(
            Doc {
                external_id: format!("note:{id}"),
                title: s("subject").map(str::to_string),
                body: body.to_string(),
                claimed,
                meta,
            },
            opts,
        ));
    }
    Ok(tc::versioned(out, PARSER_VERSION))
}
