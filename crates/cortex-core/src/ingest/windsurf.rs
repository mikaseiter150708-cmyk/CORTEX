//! Windsurf (04 §15.6): what is readable and safe.
//!
//! - Memories and rules the person wrote: `~/.codeium/windsurf/memories/*.md` (`global_rules.md`),
//!   and per project `.windsurfrules` / `.windsurf/rules/*.md` → documents, `user` / `human` / `fact`.
//! - Cascade chats `cascade/*.pb` are protobuf; they are probed without a schema and reported as the
//!   sub-source "cascade" (`not_readable`, `E_NOT_READABLE`) when they yield no text.
//! - Conversations the person exported from Windsurf as Markdown: speaker changes at headings or
//!   bold prefixes such as `## User` / `## Cascade`.
//!
//! The formats are not documented by the vendor; everything here is tolerant and nothing is guessed.

use super::antigravity::common::{
    clean_title, files_under, first_heading, has_ext, head, mtime_ms, name_of, pb_part,
    read_capped, read_doc, rel, sort_oldest_first, title_from, Doc, Tally, MAX_LINE,
};
pub use super::antigravity::{Part, Scan};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "windsurf";
/// Dedupe family of `source_kinds`.
pub const FAMILY: &str = "windsurf";
/// Parser version (`records.meta.pv`).
pub const PARSER_VERSION: u32 = 1;

/// Hub text for the unreadable Cascade chats, with the way out (04 §15.6).
pub const NOT_READABLE_TEXT: &str = "Windsurf stores its chats in a format CORTEX can't read yet. You can export single conversations from Windsurf as Markdown and bring those in.";

const USER_NAMES: &[&str] = &["user", "you", "human", "user input", "user prompt"];
const AI_NAMES: &[&str] = &["cascade", "windsurf", "assistant", "ai", "cascade response"];

/// Who starts to speak at this line, and the text that follows the marker on the same line.
/// Markers: a heading (`## User`, `### Cascade:`) or a bold prefix (`**User:** …`, `**Cascade**`).
fn marker(line: &str) -> Option<(bool, bool, &str)> {
    let t = line.trim();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    let (name, rest) = if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
        let h = t[hashes..].trim();
        h.split_once(':').map_or((h, ""), |(n, r)| (n, r.trim()))
    } else {
        let inner = t.strip_prefix("**")?;
        let end = inner.find("**")?;
        (&inner[..end], inner[end + 2..].trim())
    };
    let rest = rest.strip_prefix(':').map_or(rest, str::trim);
    let name = name
        .trim_matches(|c: char| c == '*' || c == ':' || c.is_whitespace())
        .to_lowercase();
    if USER_NAMES.contains(&name.as_str()) {
        Some((true, false, rest))
    } else if AI_NAMES.contains(&name.as_str()) {
        Some((false, name.contains("cascade") || name == "windsurf", rest))
    } else {
        None
    }
}

/// Counts of speaker markers outside fenced code: (user, assistant, named Cascade/Windsurf).
fn marker_counts(text: &str) -> (usize, usize, usize) {
    let mut fenced = false;
    let (mut user, mut ai, mut named) = (0, 0, 0);
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        match marker(line) {
            Some((true, _, _)) => user += 1,
            Some((false, n, _)) => {
                ai += 1;
                named += usize::from(n);
            }
            None => {}
        }
    }
    (user, ai, named)
}

/// Recognise a Windsurf folder (memories, Cascade files, project rules) or an exported conversation.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if s.head.is_empty() && !s.dir_entries.is_empty() {
        let mut memories = false;
        let mut cascade = false;
        let mut rules = false;
        for e in &s.dir_entries {
            let parts: Vec<&str> = e.split('/').collect();
            match parts.as_slice() {
                ["memories", f] if has_ext(Path::new(f), "md") => memories = true,
                ["cascade", f] if has_ext(Path::new(f), "pb") => cascade = true,
                [".windsurfrules"] => rules = true,
                [".windsurf", "rules", f] if has_ext(Path::new(f), "md") => rules = true,
                _ => {}
            }
        }
        return match (memories, cascade, rules) {
            (true, true, _) => Some(0.85),
            (true, false, _) | (false, true, _) => Some(0.6),
            (false, false, true) => Some(0.5),
            (false, false, false) => None,
        };
    }
    if s.head.is_empty() || s.head.contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(&s.head)
        .or_else(|e| std::str::from_utf8(&s.head[..e.valid_up_to()]))
        .ok()?;
    let (user, ai, named) = marker_counts(text);
    if user > 0 && ai > 0 {
        return Some(if named > 0 { 0.7 } else { 0.3 });
    }
    // A rules file is free text; its name is the only sign, so this is a question, not a decision.
    (s.name == ".windsurfrules" && !text.trim().is_empty()).then_some(0.5)
}

/// Parse a Windsurf folder, a project folder with rules, a rules file or an exported conversation.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    Ok(scan(path)?.parsed)
}

/// Like [`parse`], with the sub-source states (`memories`, `rules`, `cascade`, `exports`).
pub fn scan(path: &Path) -> Result<Scan> {
    let mut scan = Scan::default();
    if !std::fs::metadata(path)?.is_dir() {
        if has_ext(path, "pb") {
            scan.parts
                .push(pb_part("cascade", &[path.to_path_buf()], NOT_READABLE_TEXT));
        } else if is_export(path) {
            export(path, &mut scan)?;
        } else {
            single_doc(path, &mut scan);
        }
        return Ok(scan);
    }
    let mut memories = files_under(&path.join("memories"), 1, &|p| has_ext(p, "md"));
    let global = path.join("global_rules.md");
    if global.is_file() {
        memories.push(global);
    }
    let mut read = 0u64;
    for f in &memories {
        let doc = Doc {
            external_id: rel(f, path),
            path: f,
            rel: rel(f, path),
            speaker: "user",
            author: "human",
            kind: "fact",
        };
        read += u64::from(push_doc(&doc, None, "memory", &mut scan));
    }
    part_ok("memories", memories.len(), read, &mut scan);

    let mut rules = files_under(&path.join(".windsurf").join("rules"), 1, &|p| {
        has_ext(p, "md")
    });
    let top = path.join(".windsurfrules");
    if top.is_file() {
        rules.push(top);
    }
    let mut read = 0u64;
    for f in &rules {
        read += u64::from(rules_doc(f, path, &mut scan));
    }
    part_ok("rules", rules.len(), read, &mut scan);

    let cascade = files_under(&path.join("cascade"), 1, &|p| has_ext(p, "pb"));
    if !cascade.is_empty() {
        let part = pb_part("cascade", &cascade, NOT_READABLE_TEXT);
        if part.status == "readable_unmapped" {
            scan.warn_n("W_FORMAT_VARIANT", part.readable);
        }
        scan.parts.push(part);
    }

    let exports: Vec<_> = files_under(path, 1, &|p| has_ext(p, "md"))
        .into_iter()
        .filter(|f| !memories.contains(f) && !rules.contains(f) && is_export(f))
        .collect();
    let mut read = 0u64;
    for f in &exports {
        read += u64::from(export(f, &mut scan).unwrap_or(false));
    }
    part_ok("exports", exports.len(), read, &mut scan);

    sort_oldest_first(&mut scan.parsed);
    scan.stamp_parts();
    Ok(scan)
}

fn part_ok(name: &str, files: usize, readable: u64, scan: &mut Scan) {
    if files > 0 {
        scan.parts.push(Part {
            name: name.to_string(),
            status: "ok".into(),
            code: None,
            files: files as u64,
            readable,
            message: None,
        });
    }
}

fn push_doc(doc: &Doc<'_>, project: Option<&Path>, what: &str, scan: &mut Scan) -> bool {
    match read_doc(doc) {
        Ok(Some(mut parsed)) if !parsed.messages.is_empty() => {
            parsed.conv.project_path = project.map(|p| p.to_string_lossy().into_owned());
            parsed.conv.meta["windsurf"] = serde_json::json!(what);
            scan.parsed.push(parsed);
            true
        }
        Ok(Some(_)) => false,
        Ok(None) => {
            scan.warn("W_FILE_TOO_LARGE");
            false
        }
        Err(_) => {
            scan.warn("W_PARSE_UNIT");
            false
        }
    }
}

/// Rules of one project (`.windsurfrules`, `.windsurf/rules/*.md`). The document id carries the
/// project folder so that two projects never share one document.
fn rules_doc(path: &Path, project: &Path, scan: &mut Scan) -> bool {
    let abs = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
    let doc = Doc {
        external_id: format!("{}/{}", abs.to_string_lossy(), rel(path, project)),
        path,
        rel: rel(path, project),
        speaker: "user",
        author: "human",
        kind: "fact",
    };
    push_doc(&doc, Some(&abs), "rules", scan)
}

/// One rules or memory file given on its own.
fn single_doc(path: &Path, scan: &mut Scan) -> bool {
    let name = name_of(path);
    let parent = path.parent().unwrap_or(path);
    if name == ".windsurfrules" {
        return rules_doc(path, parent, scan);
    }
    if parent.ends_with(".windsurf/rules") {
        let project = parent.parent().and_then(Path::parent).unwrap_or(parent);
        return rules_doc(path, project, scan);
    }
    let external_id = if parent.file_name().is_some_and(|d| d == "memories") {
        format!("memories/{name}")
    } else {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned()
    };
    let doc = Doc {
        external_id,
        path,
        rel: name,
        speaker: "user",
        author: "human",
        kind: "fact",
    };
    push_doc(&doc, None, "memory", scan)
}

fn is_export(path: &Path) -> bool {
    let h = head(path, 64 * 1024);
    let text = String::from_utf8_lossy(&h);
    let (user, ai, _) = marker_counts(&text);
    user > 0 && ai > 0
}

/// A conversation exported as Markdown. It has no times of its own: every record gets the file's
/// `mtime` (`W_NO_TIMESTAMPS`). The conversation id comes from the content, so moving or renaming
/// the file does not import it twice.
fn export(path: &Path, scan: &mut Scan) -> Result<bool> {
    let Some(raw) = read_capped(path, MAX_LINE as u64)? else {
        scan.warn("W_FILE_TOO_LARGE");
        return Ok(false);
    };
    let text = cortex_verify::hash::normalize_bytes(&raw);
    let mut turns: Vec<(bool, String)> = Vec::new();
    let mut preface = String::new();
    let mut fenced = false;
    for line in text.lines() {
        let fence_line = line.trim_start().starts_with("```");
        if !fenced && !fence_line {
            if let Some((user, _, rest)) = marker(line) {
                turns.push((user, rest.to_string()));
                continue;
            }
        }
        if fence_line {
            fenced = !fenced;
        }
        let target = turns.last_mut().map_or(&mut preface, |t| &mut t.1);
        target.push('\n');
        target.push_str(line);
    }
    let turns: Vec<(bool, String)> = turns
        .into_iter()
        .map(|(u, t)| (u, t.trim().to_string()))
        .filter(|(_, t)| !t.is_empty())
        .collect();
    let Some(first) = turns.first() else {
        return Ok(false);
    };
    let title = first_heading(&preface).map(|t| clean_title(&t));
    let seed = format!("{}\n{}", title.as_deref().unwrap_or(""), first.1);
    let id = format!(
        "export:{}",
        hex::encode(&cortex_verify::hash::sha256(seed.as_bytes())[..8])
    );
    let mut tally = Tally::default();
    tally.warn("W_NO_TIMESTAMPS");
    let mut conv = NormConversation {
        external_id: id.clone(),
        title,
        derived_title: turns.iter().find(|t| t.0).map(|t| title_from(&t.1)),
        meta: serde_json::json!({"windsurf": "export", "file": name_of(path)}),
        ..NormConversation::default()
    };
    tally.stamp(&mut conv.meta);
    let at = mtime_ms(path);
    let messages = turns
        .into_iter()
        .enumerate()
        .map(|(i, (user, text))| NormMessage {
            external_id: format!("{id}#{i}"),
            part: 0,
            speaker: if user { "user" } else { "assistant" }.into(),
            author: if user { "human" } else { "machine" }.into(),
            display_name: (!user).then(|| "Cascade".to_string()),
            claimed_at_ms: at,
            text,
            meta: serde_json::json!({"claimed_at_from": "mtime"}),
            ..NormMessage::default()
        })
        .collect();
    scan.absorb(&tally);
    scan.parsed.push(Parsed { conv, messages });
    Ok(true)
}
