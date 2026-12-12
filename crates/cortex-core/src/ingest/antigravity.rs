//! Google Antigravity (04 §15.4): `~/.gemini/antigravity/` with the agent's markdown artifacts
//! `brain/<conversation-uuid>/*.md` (task list, plan, walkthrough) and the chats themselves as
//! protobuf files `conversations/<uuid>.pb`.
//!
//! Only the readable parts are brought in. The artifacts become documents (`assistant` / `machine` /
//! `plan`, one record per section). The protobuf chats are probed without a schema; when they yield
//! no text the sub-source "conversations" is `not_readable` (`E_NOT_READABLE`) and the source is
//! `partial` — nothing is guessed.

pub(crate) use super::ai_cli_common as common;

pub use common::{pb_strings, Part, Scan};

use super::{Parsed, Sniff};
use crate::error::Result;
use common::{files_under, has_ext, name_of, pb_part, read_doc, rel, sort_oldest_first, Doc};
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "antigravity";
/// Dedupe family of `source_kinds`.
pub const FAMILY: &str = "antigravity";
/// Parser version (`records.meta.pv`).
pub const PARSER_VERSION: u32 = 1;

/// Hub text for the unreadable chats (04 §15.4).
pub const NOT_READABLE_TEXT: &str = "Antigravity stores its chats in a format CORTEX can't read yet. Your agent's plans and walkthroughs are brought in.";

fn uuid_like(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Recognise an Antigravity folder by its structure: artifacts under `brain/<uuid>/` and protobuf
/// chats under `conversations/`.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    let mut brain = 0usize;
    let mut chats = 0usize;
    for e in &s.dir_entries {
        let parts: Vec<&str> = e.split('/').collect();
        match parts.as_slice() {
            ["brain", id, file] if uuid_like(id) && has_ext(Path::new(file), "md") => brain += 1,
            ["conversations", file] if has_ext(Path::new(file), "pb") => chats += 1,
            _ => {}
        }
    }
    match (brain > 0, chats > 0) {
        (true, true) => Some(0.85),
        (true, false) => Some(0.6),
        (false, true) => Some(0.5),
        (false, false) => None,
    }
}

/// Parse an Antigravity folder (or one artifact file) into documents. The state of the unreadable
/// chats travels in `conv.meta.source`; [`scan`] returns it directly.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    Ok(scan(path)?.parsed)
}

/// Like [`parse`], with the sub-source states (`brain`, `conversations`) and warning counters.
pub fn scan(path: &Path) -> Result<Scan> {
    let mut scan = Scan::default();
    let md = std::fs::metadata(path)?;
    if !md.is_dir() {
        if has_ext(path, "pb") {
            scan.parts.push(pb_part(
                "conversations",
                &[path.to_path_buf()],
                NOT_READABLE_TEXT,
            ));
        } else {
            let folder = path.parent().map(name_of).unwrap_or_default();
            artifact(path, &format!("{folder}/{}", name_of(path)), &mut scan)?;
        }
        return Ok(scan);
    }
    let brain = path.join("brain");
    let files = files_under(&brain, 3, &|p| has_ext(p, "md"));
    let mut read = 0u64;
    for f in &files {
        // One unreadable artifact must not stop the others.
        match artifact(f, &rel(f, &brain), &mut scan) {
            Ok(true) => read += 1,
            Ok(false) => {}
            Err(_) => scan.warn("W_PARSE_UNIT"),
        }
    }
    if !files.is_empty() {
        scan.parts.push(Part {
            name: "brain".into(),
            status: "ok".into(),
            code: None,
            files: files.len() as u64,
            readable: read,
            message: None,
        });
    }
    let chats = files_under(&path.join("conversations"), 1, &|p| has_ext(p, "pb"));
    if !chats.is_empty() {
        let part = pb_part("conversations", &chats, NOT_READABLE_TEXT);
        if part.status == "readable_unmapped" {
            scan.warn_n("W_FORMAT_VARIANT", part.readable);
        }
        scan.parts.push(part);
    }
    sort_oldest_first(&mut scan.parsed);
    scan.stamp_parts();
    Ok(scan)
}

/// One artifact file → one document (`external_id = <uuid>/<file name>`).
fn artifact(path: &Path, id: &str, scan: &mut Scan) -> Result<bool> {
    let doc = Doc {
        external_id: id.to_string(),
        path,
        rel: format!("brain/{id}"),
        speaker: "assistant",
        author: "machine",
        kind: "plan",
    };
    let Some(mut parsed) = read_doc(&doc)? else {
        scan.warn("W_FILE_TOO_LARGE");
        return Ok(false);
    };
    if let Some(conversation) = id.split('/').next().filter(|c| uuid_like(c)) {
        parsed.conv.meta["conversation_id"] = serde_json::json!(conversation);
    }
    if parsed.messages.is_empty() {
        return Ok(false);
    }
    scan.parsed.push(parsed);
    Ok(true)
}
