//! `OpenAI` Codex CLI (04 §15.2): rollout files `sessions/YYYY/MM/DD/rollout-<time>-<uuid>.jsonl`
//! (one JSON line per event: `{"timestamp", "type", "payload"}`), the older single-file form
//! `rollout-*.json` (`{"session", "items"}`) and the command history `history.jsonl` as a fallback
//! for sessions without a rollout file.
//!
//! One-shot parse of a file or a folder; nothing is written and nothing leaves the machine.

use super::antigravity::common::{
    best_of, ensure_object, epoch_ms, files_under, for_each_line, has_ext, head, json_head_keys,
    json_or_text, name_of, read_capped, rfc3339, some_files, title_from, tool_line, Tally,
    MAX_FILE,
};
pub use super::antigravity::{Part, Scan};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "codex_cli";
/// Dedupe family of `source_kinds` (04 §6.3).
pub const FAMILY: &str = "codex";
/// Parser version (`records.meta.pv`).
pub const PARSER_VERSION: u32 = 1;

/// Context that Codex injects into the user turn; these are the machine's words (04 §7.1).
const MACHINE_PREFIXES: &[&str] = &[
    "<environment_context>",
    "<user_instructions>",
    "<permissions instructions>",
    "<turn_aborted>",
    "<user_shell_command>",
    "<subagent_notification>",
    "<system-reminder>",
    "<INSTRUCTIONS>",
    "# AGENTS.md instructions",
];

/// Whether a user-turn text is injected context rather than something the person typed: one of the
/// known prefixes, or a block wrapped in a tag whose name is not HTML (`<some_context>…</some_context>`).
fn injected(text: &str) -> bool {
    let s = text.trim_start();
    if MACHINE_PREFIXES.iter().any(|p| s.starts_with(p)) {
        return true;
    }
    let Some(rest) = s.strip_prefix('<') else {
        return false;
    };
    let Some(end) = rest.find('>') else {
        return false;
    };
    let name = &rest[..end];
    !name.is_empty()
        && name.len() <= 40
        && (name.contains('_') || name.contains(' '))
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '-'))
        && s.contains(&format!("</{name}>"))
}

fn is_rollout(path: &Path) -> bool {
    let n = name_of(path);
    n.starts_with("rollout-") && (has_ext(path, "jsonl") || has_ext(path, "json"))
}

/// Recognise a rollout file, a history file or a Codex folder by content (04 §15.2).
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    if s.head.is_empty() && !s.dir_entries.is_empty() {
        let hinted = s.dir_entries.iter().any(|e| {
            let first = e.split('/').next().unwrap_or("");
            first == "sessions"
                || first.starts_with("rollout-")
                || (first.len() == 4 && first.chars().all(|c| c.is_ascii_digit()))
        });
        if !hinted {
            return None;
        }
        let files = some_files(&s.path, 6, 3, &is_rollout);
        return best_of(&files, &sniff_head).map(|c| c.min(0.9));
    }
    sniff_head(&s.head)
}

fn sniff_head(head: &[u8]) -> Option<f32> {
    let text = String::from_utf8_lossy(head);
    let first = text.lines().find(|l| !l.trim().is_empty())?.trim();
    if !first.starts_with('{') {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<Value>(first) {
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        if ty == "session_meta" && v.get("payload").is_some_and(Value::is_object) {
            return Some(0.95);
        }
        if v.get("timestamp").is_some()
            && v.get("payload").is_some()
            && matches!(ty, "response_item" | "event_msg" | "turn_context")
        {
            return Some(0.7);
        }
        if v.get("session_id").is_some() && v.get("ts").is_some() && v.get("text").is_some() {
            return Some(0.6);
        }
        if v.get("session").is_some_and(Value::is_object)
            && v.get("items").is_some_and(Value::is_array)
        {
            return Some(0.9);
        }
        return None;
    }
    // The old single-file form, pretty-printed or not.
    if let Some(('{', keys)) = json_head_keys(&text) {
        if keys.iter().any(|k| k == "session") && keys.iter().any(|k| k == "items") {
            return Some(0.9);
        }
    }
    // The first line can be longer than the sniffed head (long instructions in `session_meta`).
    let compact: String = first.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("\"type\":\"session_meta\"") && compact.contains("\"payload\":{") {
        return Some(0.9);
    }
    None
}

/// Parse a rollout file, a `history.jsonl` or a folder with sessions into conversations.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    Ok(scan(path)?.parsed)
}

/// Like [`parse`], with the warning counters of the whole scan.
pub fn scan(path: &Path) -> Result<Scan> {
    let mut scan = Scan::default();
    let md = std::fs::metadata(path)?;
    if !md.is_dir() {
        if is_history(path) {
            history(path, &HashSet::new(), &mut scan)?;
        } else if let Some((parsed, tally)) = parse_file(path)? {
            scan.absorb(&tally);
            scan.parsed.push(parsed);
        } else {
            scan.warn("W_FILE_TOO_LARGE");
        }
        return Ok(scan);
    }
    let mut known = HashSet::new();
    for f in files_under(path, 6, &is_rollout) {
        match parse_file(&f) {
            Ok(Some((parsed, tally))) => {
                scan.absorb(&tally);
                known.insert(parsed.conv.external_id.clone());
                scan.parsed.push(parsed);
            }
            Ok(None) => scan.warn("W_FILE_TOO_LARGE"),
            Err(_) => scan.warn("W_PARSE_UNIT"),
        }
    }
    let hist = path.join("history.jsonl");
    if hist.is_file() {
        history(&hist, &known, &mut scan)?;
    }
    Ok(scan)
}

fn is_history(path: &Path) -> bool {
    let h = head(path, 4096);
    let text = String::from_utf8_lossy(&h);
    text.lines()
        .next()
        .and_then(|l| serde_json::from_str::<Value>(l).ok())
        .is_some_and(|v| v.get("session_id").is_some() && v.get("text").is_some())
}

/// State of one session while its items are mapped.
struct Session {
    id: String,
    conv: NormConversation,
    out: Vec<NormMessage>,
    /// `event_msg` texts; used only when the file has no `response_item` messages (older variants).
    events: Vec<NormMessage>,
    has_items: bool,
    tally: Tally,
    seen_ids: HashSet<String>,
    last_at: Option<i64>,
}

/// Where and when one unit (line or item) of a session stands.
struct Unit {
    /// Line number (JSONL) or `i<index>` (old single-file form).
    key: String,
    at: Option<i64>,
    tz: Option<String>,
    inherited: bool,
    from_session: bool,
}

/// A message of one unit with its time and where that time comes from.
fn unit_message(
    ext: &str,
    part: u16,
    speaker: &str,
    author: &str,
    u: &Unit,
    text: String,
) -> NormMessage {
    let mut meta = serde_json::json!({"unit": u.key});
    if let Some(tz) = &u.tz {
        meta["tz"] = serde_json::json!(tz);
    }
    if u.inherited {
        meta["claimed_at_inherited"] = serde_json::json!(true);
    }
    if u.from_session {
        meta["claimed_at_from"] = serde_json::json!("session");
    }
    NormMessage {
        external_id: ext.to_string(),
        part,
        speaker: speaker.into(),
        author: author.into(),
        claimed_at_ms: u.at,
        text,
        meta,
        ..NormMessage::default()
    }
}

impl Session {
    fn new(id: String, file: &Path) -> Self {
        Session {
            id,
            conv: NormConversation {
                meta: serde_json::json!({"rollout": name_of(file)}),
                ..NormConversation::default()
            },
            out: Vec::new(),
            events: Vec::new(),
            has_items: false,
            tally: Tally::default(),
            seen_ids: HashSet::new(),
            last_at: None,
        }
    }

    /// Dedupe id of a unit: `<session>#<item.id>` when the item has an id that was not used before
    /// in this file, else `<session>#<line>` (04 §6.1).
    fn ext(&mut self, item: &Value, u: &Unit) -> String {
        match item.get("id").and_then(Value::as_str) {
            Some(id) if !id.is_empty() && self.seen_ids.insert(id.to_string()) => {
                format!("{}#{id}", self.id)
            }
            _ => format!("{}#{}", self.id, u.key),
        }
    }

    fn meta_line(&mut self, payload: &Value) {
        if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
            self.conv
                .project_path
                .get_or_insert_with(|| cwd.to_string());
        }
        ensure_object(&mut self.conv.meta);
        if let Some(v) = payload.get("cli_version").and_then(Value::as_str) {
            self.conv.meta["cli_version"] = serde_json::json!(v);
        }
        if let Some(git) = payload.get("git").filter(|g| g.is_object()) {
            let url = git
                .get("repository_url")
                .and_then(Value::as_str)
                .map(without_userinfo);
            self.conv.meta["git"] = serde_json::json!({
                "branch": git.get("branch"),
                "commit_hash": git.get("commit_hash"),
                "repository_url": url,
            });
        }
    }

    fn turn_context(&mut self, payload: &Value) {
        if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
            self.conv
                .project_path
                .get_or_insert_with(|| cwd.to_string());
        }
        if let Some(m) = payload.get("model").and_then(Value::as_str) {
            self.conv.model = Some(m.to_string());
        }
    }

    /// Map one response item (04 §15.2 table). Returns `false` for an unknown item type.
    fn item(&mut self, item: &Value, u: &Unit) -> bool {
        let ty = item.get("type").and_then(Value::as_str).unwrap_or("");
        match ty {
            "message" => {
                let ext = self.ext(item, u);
                self.message_item(item, &ext, u);
                true
            }
            "function_call" | "local_shell_call" | "custom_tool_call" | "web_search_call" => {
                let ext = self.ext(item, u);
                let (name, args) = match ty {
                    "function_call" => (
                        item.get("name").and_then(Value::as_str).unwrap_or("tool"),
                        json_or_text(item.get("arguments")),
                    ),
                    "custom_tool_call" => (
                        item.get("name").and_then(Value::as_str).unwrap_or("tool"),
                        json_or_text(item.get("input")),
                    ),
                    "local_shell_call" => (
                        "local_shell",
                        item.get("action").cloned().unwrap_or(Value::Null),
                    ),
                    _ => (
                        "web_search",
                        item.get("action").cloned().unwrap_or(Value::Null),
                    ),
                };
                let mut m = unit_message(&ext, 0, "machine", "machine", u, tool_line(name, &args));
                m.display_name = Some(name.to_string());
                m.meta["tool"] = serde_json::json!(name);
                if let Some(c) = item.get("call_id") {
                    m.meta["call_id"] = c.clone();
                }
                self.out.push(m);
                self.has_items = true;
                true
            }
            "function_call_output" | "custom_tool_call_output" => {
                let ext = self.ext(item, u);
                let (text, exit_code, failed) = tool_output(item.get("output"));
                let mut m = unit_message(&ext, 0, "machine", "machine", u, text);
                m.display_name = Some("tool_result".into());
                if let Some(c) = item.get("call_id") {
                    m.meta["call_id"] = c.clone();
                }
                if let Some(code) = exit_code {
                    m.meta["exit_code"] = serde_json::json!(code);
                }
                m.kind_hint = match (exit_code, failed) {
                    (Some(c), _) if c != 0 => Some("error".into()),
                    (_, true) => Some("error".into()),
                    (Some(_), false) => Some("log".into()),
                    (None, false) => None,
                };
                self.out.push(m);
                self.has_items = true;
                true
            }
            // Like `thinking` in Claude Code: not imported.
            "reasoning" => true,
            _ => false,
        }
    }

    fn message_item(&mut self, item: &Value, ext: &str, u: &Unit) {
        let role = item.get("role").and_then(Value::as_str).unwrap_or("");
        let mut texts: Vec<String> = Vec::new();
        match item.get("content") {
            Some(Value::String(s)) => texts.push(s.clone()),
            Some(Value::Array(parts)) => {
                for p in parts {
                    match p.get("type").and_then(Value::as_str) {
                        Some("input_image" | "image") => texts.push("[image]".into()),
                        _ => {
                            if let Some(t) = p
                                .get("text")
                                .or_else(|| p.get("refusal"))
                                .and_then(Value::as_str)
                            {
                                texts.push(t.to_string());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        self.has_items = true;
        match role {
            "assistant" => {
                let mut m = unit_message(ext, 0, "assistant", "machine", u, texts.join("\n"));
                m.display_name.clone_from(&self.conv.model);
                self.out.push(m);
            }
            "user" => {
                let mut human: Vec<String> = Vec::new();
                let mut part = 10u16;
                for t in texts {
                    if injected(&t) {
                        let mut m = unit_message(ext, part, "machine", "machine", u, t);
                        m.kind_hint = Some("log".into());
                        self.out.push(m);
                        part += 1;
                    } else {
                        human.push(t);
                    }
                }
                if !human.is_empty() {
                    let joined = human.join("\n");
                    if joined.trim() != "[image]" {
                        self.conv
                            .derived_title
                            .get_or_insert_with(|| title_from(&joined));
                    }
                    self.out
                        .push(unit_message(ext, 0, "user", "human", u, joined));
                }
            }
            // `developer` / `system`: instructions of the tool, never the person's words.
            _ => {
                let mut m = unit_message(ext, 0, "machine", "machine", u, texts.join("\n"));
                m.kind_hint = Some("log".into());
                m.display_name = Some(role.to_string());
                self.out.push(m);
            }
        }
    }

    fn event(&mut self, payload: &Value, u: &Unit) {
        let ty = payload.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(text) = payload.get("message").and_then(Value::as_str) else {
            return;
        };
        let ext = format!("{}#{}", self.id, u.key);
        match ty {
            "user_message" => {
                let m = if injected(text) {
                    let mut m = unit_message(&ext, 0, "machine", "machine", u, text.to_string());
                    m.kind_hint = Some("log".into());
                    m
                } else {
                    unit_message(&ext, 0, "user", "human", u, text.to_string())
                };
                self.events.push(m);
            }
            "agent_message" => {
                let mut m = unit_message(&ext, 0, "assistant", "machine", u, text.to_string());
                m.display_name.clone_from(&self.conv.model);
                self.events.push(m);
            }
            _ => {}
        }
    }

    fn finish(mut self, units: u64, broken: u64) -> (Parsed, Tally) {
        if !self.has_items && !self.events.is_empty() {
            self.out = std::mem::take(&mut self.events);
            ensure_object(&mut self.conv.meta);
            self.conv.meta["from"] = serde_json::json!("event_msg");
            if let Some(first) = self.out.iter().find(|m| m.author == "human") {
                self.conv.derived_title = Some(title_from(&first.text));
            }
        }
        self.tally.check_drift(units, broken);
        self.conv.external_id.clone_from(&self.id);
        self.tally.stamp(&mut self.conv.meta);
        (
            Parsed {
                conv: self.conv,
                messages: self.out,
            },
            self.tally,
        )
    }
}

/// Remove `user:password@` from a repository URL: tokens must not reach `conversations.meta`.
fn without_userinfo(url: &str) -> String {
    match (url.find("://"), url.find('@')) {
        (Some(scheme), Some(at)) if at > scheme && !url[scheme + 3..at].contains('/') => {
            format!("{}{}", &url[..scheme + 3], &url[at + 1..])
        }
        _ => url.to_string(),
    }
}

/// Text, exit code and failure flag of a tool output (a JSON string with `output` and
/// `metadata.exit_code`, an object, or plain text that starts with `Exit code: N`).
fn tool_output(v: Option<&Value>) -> (String, Option<i64>, bool) {
    let parsed = json_or_text(v);
    match &parsed {
        Value::Object(o) => {
            let exit = o
                .get("metadata")
                .and_then(|m| m.get("exit_code"))
                .or_else(|| o.get("exit_code"))
                .and_then(Value::as_i64);
            let failed = o.get("success").and_then(Value::as_bool) == Some(false);
            let text = ["output", "content", "stdout", "text"]
                .iter()
                .find_map(|k| o.get(*k).and_then(Value::as_str))
                .map_or_else(|| parsed.to_string(), str::to_string);
            (text, exit, failed)
        }
        Value::String(s) => {
            let exit = s
                .trim_start()
                .strip_prefix("Exit code: ")
                .and_then(|r| r.split_whitespace().next())
                .and_then(|n| n.parse::<i64>().ok());
            (s.clone(), exit, false)
        }
        Value::Null => (String::new(), None, false),
        other => (other.to_string(), None, false),
    }
}

/// The session id a rollout file name carries: the UUID at the end of the stem.
fn id_from_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tail: String = stem
        .chars()
        .rev()
        .take(36)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let uuid_like = tail.len() == 36
        && tail.chars().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        });
    if uuid_like {
        tail
    } else {
        stem
    }
}

/// Parse one rollout file. `Ok(None)`: the file is the old single-file form and too large.
fn parse_file(path: &Path) -> Result<Option<(Parsed, Tally)>> {
    let first = head(path, 64 * 1024);
    let first_line = first.split(|b| *b == b'\n').next().unwrap_or(&[]);
    let jsonl = first_line.len() >= 64 * 1024
        || serde_json::from_slice::<Value>(first_line)
            .is_ok_and(|v| v.get("type").is_some() && v.get("items").is_none());
    if jsonl {
        return parse_jsonl(path).map(Some);
    }
    let Some(raw) = read_capped(path, MAX_FILE)? else {
        return Ok(None);
    };
    match serde_json::from_slice::<Value>(&raw) {
        Ok(v) if v.get("items").is_some_and(Value::is_array) => Ok(Some(parse_single(path, &v))),
        // Not one JSON document either: read it line by line and count what is broken.
        _ => parse_jsonl(path).map(Some),
    }
}

fn parse_jsonl(path: &Path) -> Result<(Parsed, Tally)> {
    let mut s: Option<Session> = None;
    let mut units = 0u64;
    let mut broken = 0u64;
    let mut early = Tally::default();
    for_each_line(path, &mut |no, line, complete| {
        let Some(line) = line else {
            units += 1;
            broken += 1;
            early.warn("W_LINE_TOO_LONG");
            return;
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        units += 1;
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            // An unterminated last line is still being written; it is not broken.
            if complete {
                broken += 1;
                early.warn("W_PARSE_UNIT");
            } else {
                units -= 1;
            }
            return;
        };
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        let payload = v.get("payload").unwrap_or(&Value::Null);
        let session = s.get_or_insert_with(|| {
            let id = (ty == "session_meta")
                .then(|| payload.get("id").and_then(Value::as_str))
                .flatten()
                .filter(|i| !i.is_empty())
                .map_or_else(|| id_from_name(path), str::to_string);
            Session::new(id, path)
        });
        let stamp = v
            .get("timestamp")
            .and_then(|t| epoch_ms(t).or_else(|| t.as_str().and_then(rfc3339)));
        let unit = Unit {
            key: no.to_string(),
            at: stamp.as_ref().map(|(ms, _)| *ms).or(session.last_at),
            tz: stamp.as_ref().and_then(|(_, tz)| tz.clone()),
            inherited: stamp.is_none() && session.last_at.is_some(),
            from_session: false,
        };
        if let Some((ms, _)) = stamp {
            session.last_at = Some(ms);
        }
        let known = match ty {
            "session_meta" => {
                session.meta_line(payload);
                true
            }
            "turn_context" => {
                session.turn_context(payload);
                true
            }
            "response_item" => session.item(payload, &unit),
            "event_msg" => {
                session.event(payload, &unit);
                true
            }
            "compacted" => {
                if let Some(t) = payload.get("message").and_then(Value::as_str) {
                    let ext = format!("{}#{}", session.id, unit.key);
                    let mut m = unit_message(&ext, 0, "machine", "machine", &unit, t.to_string());
                    m.kind_hint = Some("log".into());
                    m.meta["compact_summary"] = serde_json::json!(true);
                    session.out.push(m);
                }
                true
            }
            _ => false,
        };
        if !known {
            session.tally.unknown_types += 1;
        }
    })?;
    let mut session = s.unwrap_or_else(|| Session::new(id_from_name(path), path));
    for (code, n) in early.warnings {
        *session.tally.warnings.entry(code).or_insert(0) += n;
    }
    Ok(session.finish(units, broken))
}

/// The old single-file form: `{"session": {"id", "timestamp", …}, "items": [response items]}`.
/// Items carry no time of their own, so every record gets the session's time (`W_NO_TIMESTAMPS`).
fn parse_single(path: &Path, v: &Value) -> (Parsed, Tally) {
    let meta = v.get("session").unwrap_or(&Value::Null);
    let id = meta
        .get("id")
        .and_then(Value::as_str)
        .filter(|i| !i.is_empty())
        .map_or_else(|| id_from_name(path), str::to_string);
    let mut s = Session::new(id, path);
    s.meta_line(meta);
    let stamp = meta.get("timestamp").and_then(epoch_ms);
    s.tally.warn("W_NO_TIMESTAMPS");
    let items = v.get("items").and_then(Value::as_array);
    let mut units = 0u64;
    for (i, item) in items.into_iter().flatten().enumerate() {
        units += 1;
        let unit = Unit {
            key: format!("i{i}"),
            at: stamp.as_ref().map(|(ms, _)| *ms),
            tz: stamp.as_ref().and_then(|(_, tz)| tz.clone()),
            inherited: false,
            from_session: stamp.is_some(),
        };
        // State snapshots between the items are bookkeeping, not conversation.
        if item.get("record_type").is_some() {
            continue;
        }
        if !s.item(item, &unit) {
            s.tally.unknown_types += 1;
        }
    }
    s.finish(units, 0)
}

/// `history.jsonl` (`{"session_id", "ts", "text"}`): what the person typed, as a fallback for
/// sessions that have no rollout file (`known` = sessions already read from rollout files).
fn history(path: &Path, known: &HashSet<String>, scan: &mut Scan) -> Result<()> {
    let mut sessions: BTreeMap<String, Parsed> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut occurrences: BTreeMap<(String, i64), u32> = BTreeMap::new();
    let mut tally = Tally::default();
    let mut units = 0u64;
    let mut broken = 0u64;
    for_each_line(path, &mut |no, line, complete| {
        let Some(line) = line else {
            units += 1;
            broken += 1;
            tally.warn("W_LINE_TOO_LONG");
            return;
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        units += 1;
        let parsed = serde_json::from_slice::<Value>(line).ok();
        let entry = parsed.as_ref().and_then(|v| {
            Some((
                v.get("session_id").and_then(Value::as_str)?,
                v.get("text").and_then(Value::as_str)?,
                v.get("ts").and_then(epoch_ms),
            ))
        });
        let Some((sid, text, stamp)) = entry else {
            if complete {
                broken += 1;
                tally.warn("W_PARSE_UNIT");
            }
            return;
        };
        if known.contains(sid) {
            return;
        }
        let at = stamp.map(|(ms, _)| ms);
        let n = occurrences
            .entry((sid.to_string(), at.unwrap_or(0)))
            .or_insert(0);
        *n += 1;
        let p = sessions.entry(sid.to_string()).or_insert_with(|| {
            order.push(sid.to_string());
            Parsed {
                conv: NormConversation {
                    external_id: sid.to_string(),
                    meta: serde_json::json!({"from": "history"}),
                    ..NormConversation::default()
                },
                messages: Vec::new(),
            }
        });
        let machine = injected(text);
        if !machine {
            p.conv.derived_title.get_or_insert_with(|| title_from(text));
        }
        p.messages.push(NormMessage {
            external_id: format!("{sid}#h{}.{n}", at.unwrap_or(0)),
            part: 0,
            speaker: if machine { "machine" } else { "user" }.into(),
            author: if machine { "machine" } else { "human" }.into(),
            claimed_at_ms: at,
            text: text.to_string(),
            kind_hint: machine.then(|| "log".to_string()),
            meta: serde_json::json!({"from": "history", "unit": no}),
            ..NormMessage::default()
        });
    })?;
    tally.check_drift(units, broken);
    scan.absorb(&tally);
    for sid in order {
        if let Some(mut p) = sessions.remove(&sid) {
            tally.stamp(&mut p.conv.meta);
            scan.parsed.push(p);
        }
    }
    Ok(())
}
