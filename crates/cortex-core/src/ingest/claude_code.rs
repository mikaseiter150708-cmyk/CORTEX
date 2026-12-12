//! Claude Code (04 §15.1): `~/.claude/projects/<cwd>/<session>.jsonl`, sub-agents under
//! `<session>/subagents/`, auto-memory under `memory/*.md`. Read incrementally from a byte
//! offset; only complete lines (ending in `\n`) are consumed.

use super::{NormConversation, NormMessage};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_LINE: usize = 32 * 1024 * 1024;
const MACHINE_PREFIXES: &[&str] = &[
    "<system-reminder>",
    "<task-notification>",
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<command-name>",
    "<command-message>",
    "<command-args>",
    "Caveat: The messages below",
];

/// The projects folder: `$CLAUDE_CONFIG_DIR/projects` or `~/.claude/projects`.
#[must_use]
pub fn default_root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(d).join("projects"));
    }
    // Windows: %USERPROFILE%\.claude\projects (D-104)
    cortex_sys::user_home().map(|h| h.join(".claude").join("projects"))
}

/// Every importable file under `root`, oldest first (04 §0 rule 7): session JSONL files,
/// sub-agent JSONL files and memory markdown. `tool-results/` is skipped.
#[must_use]
pub fn list_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if p.file_name().is_some_and(|n| n == "tool-results") {
                    continue;
                }
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "jsonl")
                || (p.extension().is_some_and(|x| x == "md")
                    && p.parent()
                        .and_then(|x| x.file_name())
                        .is_some_and(|n| n == "memory"))
            {
                out.push(p);
            }
        }
    }
    out.sort_by_key(|p| {
        (
            std::fs::metadata(p).and_then(|m| m.modified()).ok(),
            p.clone(),
        )
    });
    out
}

/// What one read of a file produced.
#[derive(Debug, Default)]
pub struct Chunk {
    /// Conversation of the file.
    pub conversation: NormConversation,
    /// Messages in file order.
    pub messages: Vec<NormMessage>,
    /// New offset (after the last complete line).
    pub offset: u64,
    /// Lines of types that are skipped on purpose or unknown.
    pub skipped_types: u64,
    /// Broken lines.
    pub broken: u64,
}

fn ts(v: &Value) -> Option<i64> {
    v.get("timestamp")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .map(jiff::Timestamp::as_millisecond)
}

fn starts_machine(t: &str) -> bool {
    let s = t.trim_start();
    MACHINE_PREFIXES.iter().any(|p| s.starts_with(p))
}

fn between<'a>(t: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = t.find(open)? + open.len();
    let b = t[a..].find(close)? + a;
    Some(&t[a..b])
}

fn msg(
    ext: &str,
    part: u16,
    speaker: &str,
    author: &str,
    at: Option<i64>,
    text: String,
) -> NormMessage {
    NormMessage {
        external_id: ext.to_string(),
        part,
        speaker: speaker.into(),
        author: author.into(),
        claimed_at_ms: at,
        text,
        meta: serde_json::json!({}),
        ..NormMessage::default()
    }
}

fn tool_text(name: &str, input: &Value) -> String {
    let main = [
        "command",
        "file_path",
        "pattern",
        "url",
        "query",
        "prompt",
        "description",
    ]
    .iter()
    .find_map(|k| input.get(*k).and_then(Value::as_str));
    let mut t = match main {
        Some(m) => format!("{name}: {m}"),
        None => format!("{name}: {input}"),
    };
    if let Some(c) = input.get("content").and_then(Value::as_str) {
        t.push('\n');
        t.push_str(c);
    } else if let Some(n) = input.get("new_string").and_then(Value::as_str) {
        t.push('\n');
        t.push_str(n);
    }
    t
}

fn result_text(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

/// Map one JSONL event to messages. `sub` = the file is a sub-agent transcript.
#[allow(
    clippy::too_many_lines,
    reason = "one match arm per event type of 04 §15.1"
)]
fn map_line(v: &Value, sub: bool, conv: &mut NormConversation, out: &mut Vec<NormMessage>) -> bool {
    let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
    let uuid = v
        .get("uuid")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let at = ts(v);
    if let Some(cwd) = v.get("cwd").and_then(Value::as_str) {
        let cwd = v
            .pointer("/relocated/relocatedCwd")
            .and_then(Value::as_str)
            .unwrap_or(cwd);
        conv.project_path.get_or_insert_with(|| cwd.to_string());
    }
    let (human_speaker, human_author) = if sub {
        ("machine", "machine")
    } else {
        ("user", "human")
    };
    match ty {
        "custom-title" | "agent-name" => {
            if let Some(t) = v
                .get("customTitle")
                .or_else(|| v.get("agentName"))
                .and_then(Value::as_str)
            {
                conv.title = Some(t.to_string());
            }
            true
        }
        "summary" => {
            if conv.title.is_none() {
                conv.title = v.get("summary").and_then(Value::as_str).map(str::to_string);
            }
            true
        }
        "system" => {
            if v.get("subtype").and_then(Value::as_str) == Some("compact_boundary") {
                let t = v
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("Conversation compacted")
                    .to_string();
                let mut m = msg(&uuid, 0, "machine", "machine", at, t);
                m.kind_hint = Some("log".into());
                m.display_name = Some("compact_boundary".into());
                out.push(m);
                return true;
            }
            false
        }
        "user" => {
            if v.get("isMeta").and_then(Value::as_bool) == Some(true) {
                return false;
            }
            let content = v
                .pointer("/message/content")
                .cloned()
                .unwrap_or(Value::Null);
            if v.get("isCompactSummary").and_then(Value::as_bool) == Some(true) {
                let mut m = msg(&uuid, 0, "machine", "machine", at, result_text(&content));
                m.kind_hint = Some("log".into());
                m.meta = serde_json::json!({"compact_summary": true});
                out.push(m);
                return true;
            }
            let denial = v.get("toolDenialKind").is_some();
            match content {
                Value::String(s) => {
                    if let Some(name) = between(&s, "<command-name>", "</command-name>") {
                        let args = between(&s, "<command-args>", "</command-args>")
                            .unwrap_or("")
                            .trim();
                        let typed = if args.is_empty() {
                            name.trim().to_string()
                        } else {
                            format!("{} {args}", name.trim())
                        };
                        out.push(msg(&uuid, 0, human_speaker, human_author, at, typed));
                        let mut m = msg(&uuid, 1, "machine", "machine", at, s.clone());
                        m.kind_hint = Some("log".into());
                        out.push(m);
                    } else if starts_machine(&s) {
                        let mut m = msg(&uuid, 0, "machine", "machine", at, s);
                        m.kind_hint = Some("log".into());
                        out.push(m);
                    } else {
                        let mut m = msg(&uuid, 0, human_speaker, human_author, at, s.clone());
                        if s.trim_start().starts_with("[Request interrupted by user") {
                            m.reacts_to_previous = Some(("rejected".into(), 0.7));
                        }
                        conv.derived_title
                            .get_or_insert_with(|| s.chars().take(80).collect());
                        out.push(m);
                    }
                }
                Value::Array(items) => {
                    let mut text = Vec::new();
                    let mut part = 0u16;
                    for it in &items {
                        match it.get("type").and_then(Value::as_str) {
                            Some("text") => {
                                let t = it.get("text").and_then(Value::as_str).unwrap_or("");
                                if starts_machine(t) {
                                    let mut m = msg(
                                        &uuid,
                                        10 + part,
                                        "machine",
                                        "machine",
                                        at,
                                        t.to_string(),
                                    );
                                    m.kind_hint = Some("log".into());
                                    out.push(m);
                                    part += 1;
                                } else {
                                    text.push(t.to_string());
                                }
                            }
                            Some("image") => text.push("[image]".into()),
                            Some("tool_result") => {
                                let body = result_text(it.get("content").unwrap_or(&Value::Null));
                                let mut m = msg(&uuid, 20 + part, "machine", "machine", at, body);
                                if it.get("is_error").and_then(Value::as_bool) == Some(true) {
                                    m.kind_hint = Some("error".into());
                                }
                                m.display_name = Some("tool_result".into());
                                let denied = denial
                                    || m.text
                                        .trim_start()
                                        .starts_with("The user doesn't want to proceed");
                                if denied {
                                    m.reacts_to_previous = Some(("rejected".into(), 0.9));
                                }
                                out.push(m);
                                part += 1;
                            }
                            _ => {}
                        }
                    }
                    if !text.is_empty() {
                        let joined = text.join("\n");
                        conv.derived_title
                            .get_or_insert_with(|| joined.chars().take(80).collect());
                        out.push(msg(&uuid, 0, human_speaker, human_author, at, joined));
                    }
                }
                _ => return false,
            }
            true
        }
        "assistant" => {
            let model = v
                .pointer("/message/model")
                .and_then(Value::as_str)
                .map(str::to_string);
            if model.is_some() {
                conv.model.clone_from(&model);
            }
            let Some(items) = v.pointer("/message/content").and_then(Value::as_array) else {
                return false;
            };
            for (i, it) in items.iter().enumerate() {
                let part = u16::try_from(i).unwrap_or(u16::MAX);
                match it.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        let (sp, au) = if sub {
                            ("machine", "machine")
                        } else {
                            ("assistant", "machine")
                        };
                        let mut m = msg(
                            &uuid,
                            part,
                            sp,
                            au,
                            at,
                            it.get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        );
                        m.display_name.clone_from(&model);
                        out.push(m);
                    }
                    Some("tool_use") => {
                        let name = it.get("name").and_then(Value::as_str).unwrap_or("tool");
                        let mut m = msg(
                            &uuid,
                            part,
                            "machine",
                            "machine",
                            at,
                            tool_text(name, it.get("input").unwrap_or(&Value::Null)),
                        );
                        m.display_name = Some(name.to_string());
                        m.meta = serde_json::json!({"tool": name, "tool_use_id": it.get("id")});
                        out.push(m);
                    }
                    _ => {} // thinking is not imported (import_thinking = false)
                }
            }
            true
        }
        _ => false,
    }
}

/// Read complete lines of a session (or sub-agent) file from `offset`.
pub fn read_jsonl(path: &Path, offset: u64) -> std::io::Result<Chunk> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let start = if offset > len { 0 } else { offset };
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    let sub = path.components().any(|c| c.as_os_str() == "subagents");
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut chunk = Chunk {
        offset: start,
        ..Chunk::default()
    };
    let mut consumed = 0usize;
    let mut session: Option<String> = None;
    for line in buf.split_inclusive(|b| *b == b'\n') {
        if !line.ends_with(b"\n") {
            break; // incomplete last line stays for the next pass
        }
        consumed += line.len();
        if line.len() > MAX_LINE {
            chunk.broken += 1;
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            if !line.iter().all(u8::is_ascii_whitespace) {
                chunk.broken += 1;
            }
            continue;
        };
        if session.is_none() {
            session = v
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if !map_line(&v, sub, &mut chunk.conversation, &mut chunk.messages) {
            chunk.skipped_types += 1;
        }
    }
    chunk.offset = start + consumed as u64;
    let session = session.unwrap_or_else(|| stem.clone());
    if sub {
        let parent = path
            .parent()
            .and_then(Path::parent)
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned());
        chunk.conversation.external_id = format!("{session}/{stem}");
        chunk.conversation.meta = serde_json::json!({"parent_session": parent.unwrap_or(session)});
    } else {
        chunk.conversation.external_id = session;
        chunk.conversation.meta = serde_json::json!({});
    }
    Ok(chunk)
}

/// Memory markdown (04 §15.1): records `fact`/`human` per section, `meta.claude_memory` from the
/// frontmatter. The conversation is the file; sections are keyed by heading path + occurrence.
pub fn read_memory(path: &Path, root: &Path) -> std::io::Result<Chunk> {
    let raw = std::fs::read(path)?;
    let text = cortex_verify::hash::normalize_bytes(&raw);
    let (front, body) = split_frontmatter(&text);
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| jiff::Timestamp::try_from(t).ok())
        .map(jiff::Timestamp::as_millisecond);
    let mut conv = NormConversation {
        external_id: format!("memory:{rel}"),
        title: front
            .get("name")
            .cloned()
            .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned())),
        meta: serde_json::json!({"path": rel}),
        ..NormConversation::default()
    };
    if let Some(project_dir) = path.parent().and_then(Path::parent) {
        conv.meta["project_dir"] = serde_json::json!(project_dir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned()));
    }
    let mut messages = Vec::new();
    for (key, section) in sections(body) {
        let mut m = msg(&format!("{rel}#{key}"), 0, "user", "human", mtime, section);
        m.kind_hint = Some("fact".into());
        m.is_file = true;
        m.dedupe_extra = Some(hex::encode(
            &cortex_verify::hash::sha256(m.text.as_bytes())[..4],
        ));
        m.meta = serde_json::json!({"claude_memory": {"name": front.get("name"), "description": front.get("description"), "type": front.get("type")}, "section_key": key});
        messages.push(m);
    }
    Ok(Chunk {
        conversation: conv,
        messages,
        offset: raw.len() as u64,
        ..Chunk::default()
    })
}

fn split_frontmatter(text: &str) -> (std::collections::HashMap<String, String>, &str) {
    let mut map = std::collections::HashMap::new();
    let Some(rest) = text.strip_prefix("---\n") else {
        return (map, text);
    };
    let Some(end) = rest.find("\n---") else {
        return (map, text);
    };
    let mut in_meta = false;
    for line in rest[..end].lines() {
        if line.trim_start() == "metadata:" {
            in_meta = true;
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            if in_meta && line.starts_with(' ') && k == "type" {
                map.insert("type".into(), v.trim().trim_matches('"').to_string());
            } else if !line.starts_with(' ') {
                in_meta = false;
                map.insert(k.to_string(), v.trim().trim_matches('"').to_string());
            }
        }
    }
    let body = rest[end + 4..].trim_start_matches(['-', '\n']);
    (map, body)
}

/// Split markdown by headings level 1–3; sections under 200 characters merge with the next.
fn sections(body: &str) -> Vec<(String, String)> {
    let mut raw: Vec<(String, String)> = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_key = "_".to_string();
    let mut seen: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    for line in body.lines() {
        let level = line.chars().take_while(|c| *c == '#').count();
        if (1..=3).contains(&level) && line[level..].starts_with(' ') {
            if !cur.trim().is_empty() {
                raw.push((cur_key.clone(), cur.trim().to_string()));
            }
            cur.clear();
            path.truncate(level - 1);
            path.push(line[level..].trim().to_string());
            let base = path.join("/");
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            cur_key = format!("{base}#{n}");
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        raw.push((cur_key, cur.trim().to_string()));
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut carry: Option<(String, String)> = None;
    for (k, t) in raw {
        let (k, t) = match carry.take() {
            Some((ck, ct)) => (ck, format!("{ct}\n\n{t}")),
            None => (k, t),
        };
        if t.chars().count() < 200 {
            carry = Some((k, t));
        } else {
            out.push((k, t));
        }
    }
    if let Some(c) = carry {
        out.push(c);
    }
    out
}
