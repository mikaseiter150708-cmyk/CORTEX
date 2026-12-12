//! Gemini CLI (04 §15.3): `~/.gemini/tmp/<project_hash>/` with auto-saved sessions
//! `chats/session-*.json`, the list of typed inputs `logs.json` and saved checkpoints
//! `checkpoint-<tag>.json` (`/chat save`, no timestamps).
//!
//! `<project_hash>` is the SHA-256 of the project path; a session is tied to a project by hashing
//! the folders CORTEX already knows ([`scan_with`]). One-shot parse; nothing is written.

use super::antigravity::common::{
    best_of, clean_title, ensure_object, epoch_ms, files_under, has_ext, json_head_keys, mtime_ms,
    name_of, read_capped, sha8, some_files, sort_oldest_first, title_from, tool_line, Tally,
    MAX_FILE,
};
pub use super::antigravity::{Part, Scan};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "gemini_cli";
/// Dedupe family of `source_kinds` (04 §6.3: together with Gemini Takeout and the browser capture).
pub const FAMILY: &str = "google";
/// Parser version (`records.meta.pv`).
pub const PARSER_VERSION: u32 = 1;

/// Text the CLI puts into the user turn itself.
const MACHINE_PREFIXES: &[&str] = &["This is the Gemini CLI", "<session_context>"];

fn injected(text: &str) -> bool {
    let s = text.trim_start();
    MACHINE_PREFIXES.iter().any(|p| s.starts_with(p))
}

fn is_gemini_file(path: &Path) -> bool {
    if !has_ext(path, "json") {
        return false;
    }
    let name = name_of(path);
    name == "logs.json"
        || name.starts_with("checkpoint")
        || path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d == "chats")
}

/// Recognise a session file, `logs.json`, a checkpoint or a Gemini CLI folder by content.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if s.head.is_empty() && !s.dir_entries.is_empty() {
        let hinted = s.dir_entries.iter().any(|e| {
            e.split('/')
                .any(|c| c == "chats" || c == "logs.json" || c.starts_with("checkpoint"))
        });
        if !hinted {
            return None;
        }
        let files = some_files(&s.path, 5, 8, &is_gemini_file);
        return best_of(&files, &sniff_head).map(|c| c.min(0.9));
    }
    sniff_head(&s.head)
}

fn sniff_head(head: &[u8]) -> Option<f32> {
    let text = String::from_utf8_lossy(head);
    let (root, keys) = json_head_keys(&text)?;
    let has = |k: &str| keys.iter().any(|x| x == k);
    match root {
        '{' if has("sessionId") && has("messages") && (has("projectHash") || has("startTime")) => {
            Some(0.95)
        }
        '[' if has("sessionId") && has("messageId") && has("message") => Some(0.8),
        // A checkpoint is the plain Gemini API history; other tools write the same shape.
        '[' if has("role") && has("parts") => Some(0.5),
        _ => None,
    }
}

/// Parse a session file, `logs.json`, a checkpoint or a folder with them. Sessions get no project
/// here (their folder is only known as a hash): `conv.meta.project_hint` says `Gemini <hash[0..8]>`.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    Ok(scan_with(path, &[])?.parsed)
}

/// Like [`parse`], with the warning counters of the whole scan.
pub fn scan(path: &Path) -> Result<Scan> {
    scan_with(path, &[])
}

/// Like [`scan`], and ties sessions to projects: `known_cwds` are the folders CORTEX already knows
/// (from Claude Code, Codex, vaults, settings); the one whose SHA-256 equals the session's
/// `projectHash` becomes the project path (04 §15.3).
pub fn scan_with(path: &Path, known_cwds: &[String]) -> Result<Scan> {
    let by_hash: BTreeMap<String, &str> = known_cwds
        .iter()
        .map(|c| {
            (
                hex::encode(cortex_verify::hash::sha256(c.as_bytes())),
                c.as_str(),
            )
        })
        .collect();
    let mut scan = Scan::default();
    let files = if std::fs::metadata(path)?.is_dir() {
        files_under(path, 5, &is_gemini_file)
    } else {
        vec![path.to_path_buf()]
    };
    let mut logs: Vec<(std::path::PathBuf, Value)> = Vec::new();
    let mut known = HashSet::new();
    for f in &files {
        let v = match read_capped(f, MAX_FILE) {
            Ok(Some(raw)) => serde_json::from_slice::<Value>(&raw).ok(),
            Ok(None) => {
                scan.warn("W_FILE_TOO_LARGE");
                continue;
            }
            Err(e) if files.len() == 1 => return Err(e.into()),
            Err(_) => None,
        };
        let Some(v) = v else {
            scan.warn("W_PARSE_UNIT");
            continue;
        };
        let parsed = match &v {
            Value::Object(o) if o.get("messages").is_some_and(Value::is_array) => {
                Some(session(f, &v))
            }
            Value::Array(a) if a.iter().any(|x| x.get("parts").is_some()) => Some(checkpoint(f, a)),
            Value::Array(a) if a.iter().any(|x| x.get("sessionId").is_some()) => {
                logs.push((f.clone(), v.clone()));
                None
            }
            _ => {
                scan.warn("W_FORMAT_VARIANT");
                None
            }
        };
        if let Some((mut p, tally)) = parsed {
            known.insert(p.conv.external_id.clone());
            tie_project(&mut p.conv, &by_hash);
            tally.stamp(&mut p.conv.meta);
            scan.absorb(&tally);
            scan.parsed.push(p);
        }
    }
    for (f, v) in &logs {
        for (mut p, tally) in typed_inputs(f, v, &known) {
            tie_project(&mut p.conv, &by_hash);
            tally.stamp(&mut p.conv.meta);
            scan.absorb(&tally);
            scan.parsed.push(p);
        }
    }
    sort_oldest_first(&mut scan.parsed);
    Ok(scan)
}

/// Project of a conversation: the known folder with this hash, else the hint `Gemini <hash[0..8]>`
/// (the hub then asks "Which folder is this?").
fn tie_project(conv: &mut NormConversation, by_hash: &BTreeMap<String, &str>) {
    let Some(hash) = conv
        .meta
        .get("project_hash")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return;
    };
    if let Some(cwd) = by_hash.get(&hash) {
        conv.project_path = Some((*cwd).to_string());
    } else {
        let short: String = hash.chars().take(8).collect();
        conv.meta["project_hint"] = serde_json::json!(format!("Gemini {short}"));
    }
}

/// The `<project_hash>` folder a file lies in (`<hash>/chats/x.json`, `<hash>/logs.json`).
fn hash_of_folder(path: &Path) -> Option<String> {
    path.ancestors()
        .skip(1)
        .take(2)
        .filter_map(|d| d.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .find(|n| n.len() == 64 && n.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Text of a `content` / `result` value: a string, parts with `text`, or a function response.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(text_of)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(o) => {
            if let Some(t) = o.get("text").and_then(Value::as_str) {
                return t.to_string();
            }
            if let Some(r) = o.get("functionResponse").and_then(|f| f.get("response")) {
                return ["output", "error", "content", "result"]
                    .iter()
                    .find_map(|k| r.get(*k))
                    .map_or_else(|| r.to_string(), text_of);
            }
            ["output", "llmContent", "returnDisplay"]
                .iter()
                .find_map(|k| o.get(*k))
                .map(text_of)
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn id_text(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per message type of 04 §15.3"
)]
fn session(path: &Path, v: &Value) -> (Parsed, Tally) {
    let mut tally = Tally::default();
    let sid = v
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || {
                path.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            },
            str::to_string,
        );
    let hash = v
        .get("projectHash")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| hash_of_folder(path));
    let mut conv = NormConversation {
        external_id: sid.clone(),
        meta: serde_json::json!({}),
        ..NormConversation::default()
    };
    if let Some(h) = hash {
        conv.meta["project_hash"] = serde_json::json!(h);
    }
    let mut out: Vec<NormMessage> = Vec::new();
    let mut last_at: Option<i64> = None;
    let mut units = 0u64;
    let mut broken = 0u64;
    for (i, m) in v
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        units += 1;
        let Some(ty) = m.get("type").and_then(Value::as_str) else {
            broken += 1;
            tally.warn("W_PARSE_UNIT");
            continue;
        };
        let id = id_text(m.get("id")).unwrap_or_else(|| format!("i{i}"));
        let ext = format!("{sid}#{id}");
        let stamp = m.get("timestamp").and_then(epoch_ms);
        let at = stamp.as_ref().map(|(ms, _)| *ms).or(last_at);
        let mut meta = serde_json::json!({});
        if let Some(tz) = stamp.as_ref().and_then(|(_, tz)| tz.clone()) {
            meta["tz"] = serde_json::json!(tz);
        }
        if stamp.is_none() && last_at.is_some() {
            meta["claimed_at_inherited"] = serde_json::json!(true);
        }
        if let Some((ms, _)) = stamp {
            last_at = Some(ms);
        }
        let text = m.get("content").map(text_of).unwrap_or_default();
        // The CLI rewrites the whole file on every message; a text can change under the same id.
        let msg = |part: u16, speaker: &str, author: &str, text: String| NormMessage {
            external_id: ext.clone(),
            part,
            speaker: speaker.into(),
            author: author.into(),
            claimed_at_ms: at,
            dedupe_extra: Some(sha8(&text)),
            text,
            meta: meta.clone(),
            ..NormMessage::default()
        };
        match ty {
            "user" => {
                if injected(&text) {
                    let mut x = msg(0, "machine", "machine", text);
                    x.kind_hint = Some("log".into());
                    out.push(x);
                } else {
                    conv.derived_title.get_or_insert_with(|| title_from(&text));
                    out.push(msg(0, "user", "human", text));
                }
            }
            "gemini" | "model" | "assistant" => {
                let model = m.get("model").and_then(Value::as_str).map(str::to_string);
                if conv.model.is_none() {
                    conv.model.clone_from(&model);
                }
                if !text.trim().is_empty() {
                    let mut x = msg(0, "assistant", "machine", text);
                    x.display_name.clone_from(&model);
                    out.push(x);
                }
                for (k, tc) in m
                    .get("toolCalls")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let part = u16::try_from(k + 1).unwrap_or(u16::MAX);
                    let mut x = msg(part, "machine", "machine", tool_call_text(tc));
                    let name = tc.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let status = tc.get("status").and_then(Value::as_str);
                    x.display_name = Some(name.to_string());
                    x.meta["tool"] = serde_json::json!(name);
                    x.meta["tool_call_id"] = tc.get("id").cloned().unwrap_or(Value::Null);
                    x.meta["status"] = serde_json::json!(status);
                    x.kind_hint = match status {
                        Some("error" | "failed") => Some("error".into()),
                        Some("success") => Some("log".into()),
                        _ => None,
                    };
                    if let Some((ms, _)) = tc.get("timestamp").and_then(epoch_ms) {
                        x.claimed_at_ms = Some(ms);
                    }
                    out.push(x);
                }
            }
            "info" | "warning" | "about" | "quit" | "compression" => {
                let mut x = msg(0, "machine", "machine", text);
                x.kind_hint = Some("log".into());
                x.display_name = Some(ty.to_string());
                out.push(x);
            }
            "error" => {
                let mut x = msg(0, "machine", "machine", text);
                x.kind_hint = Some("error".into());
                x.display_name = Some("error".into());
                out.push(x);
            }
            _ => tally.unknown_types += 1,
        }
    }
    tally.check_drift(units, broken);
    (
        Parsed {
            conv,
            messages: out,
        },
        tally,
    )
}

/// One record for a tool call: the call line, then what the tool returned.
fn tool_call_text(tc: &Value) -> String {
    let name = tc.get("name").and_then(Value::as_str).unwrap_or("tool");
    let mut t = tool_line(name, tc.get("args").unwrap_or(&Value::Null));
    let result = tc
        .get("result")
        .map(text_of)
        .filter(|r| !r.trim().is_empty())
        .or_else(|| {
            tc.get("resultDisplay")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    if let Some(r) = result {
        t.push('\n');
        t.push_str(&r);
    }
    t
}

/// A saved checkpoint: the plain API history `[{"role", "parts"}]` without any time. Every record
/// gets the file's `mtime` (`W_NO_TIMESTAMPS`, 04 §15.3).
fn checkpoint(path: &Path, items: &[Value]) -> (Parsed, Tally) {
    let mut tally = Tally::default();
    tally.warn("W_NO_TIMESTAMPS");
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tag = stem
        .strip_prefix("checkpoint-")
        .or_else(|| stem.strip_prefix("checkpoint"))
        .unwrap_or(&stem);
    let hash = hash_of_folder(path);
    let conv_id = format!("checkpoint:{}/{tag}", hash.as_deref().unwrap_or("-"));
    let mut conv = NormConversation {
        external_id: conv_id.clone(),
        title: (!tag.is_empty()).then(|| clean_title(tag)),
        meta: serde_json::json!({"from": "checkpoint"}),
        ..NormConversation::default()
    };
    if let Some(h) = hash {
        conv.meta["project_hash"] = serde_json::json!(h);
    }
    let at = mtime_ms(path);
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let role = item.get("role").and_then(Value::as_str).unwrap_or("");
        let Some(parts) = item.get("parts").and_then(Value::as_array) else {
            tally.warn("W_PARSE_UNIT");
            continue;
        };
        let ext = format!("{conv_id}#{i}");
        let msg = |part: u16, speaker: &str, author: &str, text: String| NormMessage {
            external_id: ext.clone(),
            part,
            speaker: speaker.into(),
            author: author.into(),
            claimed_at_ms: at,
            text,
            meta: serde_json::json!({"claimed_at_from": "mtime"}),
            ..NormMessage::default()
        };
        let texts: Vec<&str> = parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect();
        if !texts.is_empty() {
            let text = texts.join("\n");
            if role == "user" && !injected(&text) {
                conv.derived_title.get_or_insert_with(|| title_from(&text));
                out.push(msg(0, "user", "human", text));
            } else if role == "user" {
                let mut x = msg(0, "machine", "machine", text);
                x.kind_hint = Some("log".into());
                out.push(x);
            } else {
                out.push(msg(0, "assistant", "machine", text));
            }
        }
        for (k, p) in parts.iter().enumerate() {
            let part = u16::try_from(k + 1).unwrap_or(u16::MAX);
            if let Some(call) = p.get("functionCall") {
                let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
                let mut x = msg(
                    part,
                    "machine",
                    "machine",
                    tool_line(name, call.get("args").unwrap_or(&Value::Null)),
                );
                x.display_name = Some(name.to_string());
                x.meta["tool"] = serde_json::json!(name);
                out.push(x);
            } else if p.get("functionResponse").is_some() {
                let mut x = msg(part, "machine", "machine", text_of(p));
                x.display_name = Some("tool_result".into());
                out.push(x);
            }
        }
    }
    (
        Parsed {
            conv,
            messages: out,
        },
        tally,
    )
}

/// `logs.json`: what the person typed, per session; used only for sessions without a session file.
fn typed_inputs(path: &Path, v: &Value, known: &HashSet<String>) -> Vec<(Parsed, Tally)> {
    let hash = hash_of_folder(path);
    let mut order: Vec<String> = Vec::new();
    let mut sessions: BTreeMap<String, (Parsed, Tally)> = BTreeMap::new();
    for (i, e) in v.as_array().into_iter().flatten().enumerate() {
        let Some(sid) = e.get("sessionId").and_then(Value::as_str) else {
            continue;
        };
        if known.contains(sid) || e.get("type").and_then(Value::as_str).unwrap_or("user") != "user"
        {
            continue;
        }
        let Some(text) = e.get("message").and_then(Value::as_str) else {
            continue;
        };
        let (p, _) = sessions.entry(sid.to_string()).or_insert_with(|| {
            order.push(sid.to_string());
            let mut conv = NormConversation {
                external_id: sid.to_string(),
                meta: serde_json::json!({"from": "logs"}),
                ..NormConversation::default()
            };
            if let Some(h) = &hash {
                ensure_object(&mut conv.meta);
                conv.meta["project_hash"] = serde_json::json!(h);
            }
            (
                Parsed {
                    conv,
                    messages: Vec::new(),
                },
                Tally::default(),
            )
        });
        let id = id_text(e.get("messageId")).unwrap_or_else(|| format!("i{i}"));
        let stamp = e.get("timestamp").and_then(epoch_ms);
        let mut meta = serde_json::json!({"from": "logs"});
        if let Some(tz) = stamp.as_ref().and_then(|(_, tz)| tz.clone()) {
            meta["tz"] = serde_json::json!(tz);
        }
        let machine = injected(text);
        if !machine {
            p.conv.derived_title.get_or_insert_with(|| title_from(text));
        }
        p.messages.push(NormMessage {
            external_id: format!("{sid}#log{id}"),
            part: 0,
            speaker: if machine { "machine" } else { "user" }.into(),
            author: if machine { "machine" } else { "human" }.into(),
            claimed_at_ms: stamp.map(|(ms, _)| ms),
            text: text.to_string(),
            kind_hint: machine.then(|| "log".to_string()),
            meta,
            ..NormMessage::default()
        });
    }
    order
        .into_iter()
        .filter_map(|sid| sessions.remove(&sid))
        .collect()
}
