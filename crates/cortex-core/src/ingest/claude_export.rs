//! Claude.ai export (04 §15.7): a ZIP (or its unpacked folder, or a bare `conversations.json`)
//! with `conversations.json` and, when present, `projects.json`, `memories.json` and `users.json`.
//! Branches over `parent_message_uuid` are kept: the chain that ends at the latest message is the
//! active path, the others are stored as inactive. Nothing is read from `users.json` except the
//! account id; names and e-mail addresses never leave that file.

use super::chatgpt_export::common::{
    self, layout, sha8, short, str_field, time_field, tool_text, Input, Placed, Role, Span,
    TreeNode, Warnings,
};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

/// `sources.kind`
pub const KIND: &str = "claude_export";
/// Source family for the cross-check of 04 §6.3 (`claude_export`, `browser_ext:claude`, `proxy:anthropic`).
pub const FAMILY: &str = "anthropic";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// The parent id Claude gives to the first message of a conversation.
const ROOT_PARENT: &str = "00000000-0000-4000-8000-000000000000";
/// A project document longer than this is split at paragraph borders (04 §2.1).
const DOC_PART_CHARS: usize = 12_000;
/// Part numbers: content blocks count from 0, the fallback text and attachments sit above them.
const PART_TEXT_FALLBACK: u16 = 900;
const PART_ATTACHMENT: u16 = 1000;

/// Recognise a candidate by content: a `conversations.json` whose first conversation has
/// `chat_messages` (04 §14.2). Confidence 0..1.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    common::sniff_conversations(
        s,
        "chat_messages",
        "mapping",
        &["users.json", "projects.json", "memories.json"],
    )
}

/// What went wrong with one conversation.
enum Unit {
    /// Not a conversation (no `uuid`, no `chat_messages`): `W_PARSE_UNIT`.
    Broken,
    /// The parent links run in a circle: `E_FORMAT_CYCLE`.
    Cycle,
}

fn read_json(input: &mut Input, base: &str, warn: &mut Warnings) -> Result<Option<Value>> {
    let Some(i) = input.by_base(base) else {
        return Ok(None);
    };
    let Some(bytes) = input.read_all(i, common::SIDE_FILE_MAX)? else {
        warn.add("W_FILE_TOO_LARGE");
        return Ok(None);
    };
    if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
        Ok(Some(v))
    } else {
        warn.add("W_PARSE_UNIT");
        Ok(None)
    }
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[][..], Vec::as_slice)
}

/// Text of a `tool_result` block: a string or a list of text blocks.
fn result_text(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Split a long document at paragraph borders into parts of at most `max` characters.
fn split_paragraphs(text: &str, max: usize) -> Vec<String> {
    if text.chars().count() <= max {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0_usize;
    for para in text.split("\n\n") {
        let len = para.chars().count();
        if cur_len > 0 && cur_len + len + 2 > max {
            out.push(std::mem::take(&mut cur));
            cur_len = 0;
        }
        if len > max {
            // One paragraph longer than a part: cut it hard, on character borders.
            let chars: Vec<char> = para.chars().collect();
            for piece in chars.chunks(max) {
                out.push(piece.iter().collect());
            }
            continue;
        }
        if cur_len > 0 {
            cur.push_str("\n\n");
            cur_len += 2;
        }
        cur.push_str(para);
        cur_len += len;
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// The pseudo path that makes the shared pipeline create a project named after a Claude project.
/// `NormConversation` has no project hint besides a path; the real hint is in `conv.meta.project_hint`.
fn project_path(uuid: &str, name: &str) -> Option<String> {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if c == '/' || c == '\\' { '-' } else { c })
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        return None;
    }
    Some(format!("/claude.ai/projects/{uuid}/{clean}"))
}

/// A Claude project as conversations need it.
struct Project {
    path: Option<String>,
    hint: Value,
}

/// `projects.json` → the project instruction and the knowledge documents (04 §15.7).
fn projects(v: &Value, out: &mut Vec<Parsed>, warn: &mut Warnings) -> HashMap<String, Project> {
    let mut map = HashMap::new();
    for p in items(v) {
        let Some(uuid) = str_field(p, "uuid") else {
            warn.add("W_PARSE_UNIT");
            continue;
        };
        let name = str_field(p, "name").unwrap_or("Project");
        let path = project_path(uuid, name);
        let hint = json!({
            "kind": "claude_project",
            "uuid": uuid,
            "name": name,
            "description": str_field(p, "description"),
        });
        let stamp = time_field(p, "updated_at").or_else(|| time_field(p, "created_at"));
        if let Some(t) = str_field(p, "prompt_template") {
            let mut meta = json!({"project_instruction": true});
            if let Some((_, Some(tz))) = &stamp {
                meta["tz"] = json!(tz);
            }
            out.push(Parsed {
                conv: NormConversation {
                    external_id: format!("project:{uuid}:instructions"),
                    title: Some(format!("{name} · project instructions")),
                    project_path: path.clone(),
                    meta: json!({"project_hint": hint, "started_at": stamp.as_ref().map(|s| s.0)}),
                    ..NormConversation::default()
                },
                messages: vec![NormMessage {
                    external_id: format!("project:{uuid}:prompt_template"),
                    speaker: "user".into(),
                    author: "human".into(),
                    claimed_at_ms: stamp.as_ref().map(|s| s.0),
                    text: t.to_string(),
                    kind_hint: Some("plan".into()),
                    dedupe_extra: Some(sha8(t)),
                    meta,
                    ..NormMessage::default()
                }],
            });
        }
        for d in items(p.get("docs").unwrap_or(&Value::Null)) {
            let (Some(doc), Some(content)) = (str_field(d, "uuid"), str_field(d, "content")) else {
                warn.add("W_PARSE_UNIT");
                continue;
            };
            let file = str_field(d, "filename").unwrap_or("document");
            let at = time_field(d, "created_at");
            let messages = split_paragraphs(content, DOC_PART_CHARS)
                .into_iter()
                .enumerate()
                .map(|(k, text)| {
                    let mut meta = json!({"file_name": file, "section": k, "whose_words": "mixed"});
                    if let Some((_, Some(tz))) = &at {
                        meta["tz"] = json!(tz);
                    }
                    NormMessage {
                        external_id: format!("project_doc:{doc}"),
                        part: u16::try_from(k).unwrap_or(u16::MAX),
                        speaker: "user".into(),
                        author: "human".into(),
                        claimed_at_ms: at.as_ref().map(|s| s.0),
                        dedupe_extra: Some(sha8(&text)),
                        text,
                        kind_hint: Some("file".into()),
                        is_file: true,
                        meta,
                        ..NormMessage::default()
                    }
                })
                .collect();
            out.push(Parsed {
                conv: NormConversation {
                    external_id: format!("project_doc:{doc}"),
                    title: Some(file.to_string()),
                    project_path: path.clone(),
                    meta: json!({
                        "project_hint": hint,
                        "file_name": file,
                        "whose_words": "mixed",
                        "authorship_question": "Project knowledge: whose words?",
                        "started_at": at.as_ref().map(|s| s.0),
                    }),
                    ..NormConversation::default()
                },
                messages,
            });
        }
        map.insert(uuid.to_string(), Project { path, hint });
    }
    map
}

/// `memories.json` → one record per memory text, written by Claude (04 §15.7).
fn memories(v: &Value, account: Option<&str>, known: &HashMap<String, Project>) -> Option<Parsed> {
    let mut messages = Vec::new();
    let mut push = |id: String, text: &str, project: Option<&str>| {
        if text.trim().is_empty() {
            return;
        }
        let mut meta = json!({"claude_memory": true});
        if let Some(p) = project {
            meta["project_uuid"] = json!(p);
            if let Some(k) = known.get(p) {
                meta["project_hint"] = k.hint.clone();
            }
        }
        messages.push(NormMessage {
            external_id: id,
            speaker: "assistant".into(),
            author: "machine".into(),
            display_name: Some("Claude memory".into()),
            text: text.to_string(),
            kind_hint: Some("fact".into()),
            dedupe_extra: Some(sha8(text)),
            meta,
            ..NormMessage::default()
        });
    };
    let list: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![v],
        _ => Vec::new(),
    };
    for (i, m) in list.into_iter().enumerate() {
        let n = if i == 0 {
            String::new()
        } else {
            format!(":{i}")
        };
        match m {
            Value::String(s) => push(format!("memory:item{n}"), s, None),
            Value::Object(_) => {
                for key in ["conversations_memory", "memory", "text", "content"] {
                    if let Some(t) = str_field(m, key) {
                        push(format!("memory:{key}{n}"), t, None);
                    }
                }
                if let Some(per) = m.get("project_memories").and_then(Value::as_object) {
                    for (project, text) in per {
                        if let Some(t) = text.as_str() {
                            push(format!("memory:project:{project}{n}"), t, Some(project));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if messages.is_empty() {
        return None;
    }
    Some(Parsed {
        conv: NormConversation {
            external_id: format!("memories:{}", account.unwrap_or("default")),
            title: Some("Claude memory".into()),
            meta: json!({"claude_memory": true, "account": account}),
            ..NormConversation::default()
        },
        messages,
    })
}

/// Fields every record of a message shares: parent, branch and time zone.
fn base_meta(m: &Value, placed: &Placed, tz: Option<&str>) -> Value {
    let mut meta = json!({});
    if let Some(p) = str_field(m, "parent_message_uuid").filter(|p| *p != ROOT_PARENT) {
        meta["parent_external_id"] = json!(p);
    }
    if !placed.active {
        meta["branch"] = json!("inactive");
        meta["branch_reason"] = json!(placed.reason);
        if let Some(s) = &placed.sibling_of {
            meta["sibling_of"] = json!(s);
        }
    }
    if let Some(tz) = tz {
        meta["tz"] = json!(tz);
    }
    meta
}

/// Map one `chat_messages` element (04 §15.7 mapping) to its records.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per content block type of 04 §15.7"
)]
fn map_message(
    id: &str,
    m: &Value,
    placed: &Placed,
    warn: &mut Warnings,
    out: &mut Vec<NormMessage>,
) -> Option<String> {
    let (speaker, author) = match str_field(m, "sender") {
        Some("human") => ("user", "human"),
        Some("assistant") => ("assistant", "machine"),
        _ => {
            warn.add("W_CONTENT_TYPE");
            ("machine", "machine")
        }
    };
    let stamp = time_field(m, "created_at");
    let at = stamp.as_ref().map(|s| s.0);
    let tz = stamp.as_ref().and_then(|s| s.1.as_deref());
    let reaction = (speaker == "assistant")
        .then(|| {
            placed
                .reaction
                .map(|(r, c)| (r.to_string(), c, "rules".to_string()))
        })
        .flatten();
    let files: Vec<&str> = items(m.get("files").unwrap_or(&Value::Null))
        .iter()
        .filter_map(|f| str_field(f, "file_name"))
        .collect();
    let attachments = items(m.get("attachments").unwrap_or(&Value::Null));
    let listed: Vec<Value> = attachments
        .iter()
        .map(|a| {
            json!({
                "name": str_field(a, "file_name"),
                "bytes": a.get("file_size").and_then(Value::as_u64),
                "mime": str_field(a, "file_type"),
                "role": "original",
            })
        })
        .collect();
    let own = |part: u16, text: String, out: &mut Vec<NormMessage>| {
        let mut meta = base_meta(m, placed, tz);
        if !files.is_empty() {
            meta["files"] = json!(files);
        }
        if !listed.is_empty() {
            meta["attachments"] = json!(listed);
        }
        out.push(NormMessage {
            external_id: id.to_string(),
            part,
            speaker: speaker.into(),
            author: author.into(),
            claimed_at_ms: at,
            dedupe_extra: Some(sha8(&text)),
            text,
            reaction_hint: reaction.clone(),
            meta,
            ..NormMessage::default()
        });
    };
    let mut first_text: Option<String> = None;
    for (i, b) in items(m.get("content").unwrap_or(&Value::Null))
        .iter()
        .enumerate()
    {
        let part = u16::try_from(i)
            .unwrap_or(u16::MAX)
            .min(PART_TEXT_FALLBACK - 1);
        match str_field(b, "type") {
            Some("text") => {
                let Some(t) = str_field(b, "text") else {
                    continue;
                };
                first_text.get_or_insert_with(|| t.to_string());
                own(part, t.to_string(), out);
            }
            Some("tool_use") => {
                let name = str_field(b, "name").unwrap_or("tool");
                let mut meta = base_meta(m, placed, tz);
                meta["tool"] = json!(name);
                meta["tool_use_id"] = json!(b.get("id"));
                out.push(NormMessage {
                    external_id: id.to_string(),
                    part,
                    speaker: "machine".into(),
                    author: "machine".into(),
                    display_name: Some(name.to_string()),
                    claimed_at_ms: at,
                    text: tool_text(name, b.get("input").unwrap_or(&Value::Null)),
                    meta,
                    ..NormMessage::default()
                });
            }
            Some("tool_result") => {
                let mut meta = base_meta(m, placed, tz);
                meta["tool"] = json!(b.get("name"));
                let failed = b.get("is_error").and_then(Value::as_bool) == Some(true);
                out.push(NormMessage {
                    external_id: id.to_string(),
                    part,
                    speaker: "machine".into(),
                    author: "machine".into(),
                    display_name: Some("tool_result".into()),
                    claimed_at_ms: at,
                    text: result_text(b.get("content").unwrap_or(&Value::Null)),
                    kind_hint: Some(if failed { "error" } else { "log" }.into()),
                    meta,
                    ..NormMessage::default()
                });
            }
            // thinking is not imported (setting `import_thinking`, default off)
            Some("thinking" | "redacted_thinking") => {}
            _ => {
                warn.add("W_CONTENT_TYPE");
                if let Some(t) = str_field(b, "text") {
                    let mut meta = base_meta(m, placed, tz);
                    meta["content_type"] = json!(b.get("type"));
                    out.push(NormMessage {
                        external_id: id.to_string(),
                        part,
                        speaker: "machine".into(),
                        author: "machine".into(),
                        claimed_at_ms: at,
                        text: t.to_string(),
                        kind_hint: Some("log".into()),
                        meta,
                        ..NormMessage::default()
                    });
                }
            }
        }
    }
    if first_text.is_none() {
        // Older exports carry the text only in `text`; a message with nothing but files keeps a
        // line naming them.
        let names: Vec<&str> = files
            .iter()
            .copied()
            .chain(attachments.iter().filter_map(|a| str_field(a, "file_name")))
            .collect();
        if let Some(t) = str_field(m, "text") {
            first_text = Some(t.to_string());
            own(PART_TEXT_FALLBACK, t.to_string(), out);
        } else if !names.is_empty() {
            own(
                PART_TEXT_FALLBACK,
                format!("[attachment: {}]", names.join(", ")),
                out,
            );
        }
    }
    for (j, a) in attachments.iter().enumerate() {
        let Some(content) = str_field(a, "extracted_content") else {
            continue;
        };
        // A pasted document: the person attached it, the words are someone else's until the
        // person says otherwise.
        let mut meta = base_meta(m, placed, tz);
        meta["file_name"] = json!(str_field(a, "file_name"));
        meta["file_size"] = json!(a.get("file_size").and_then(Value::as_u64));
        meta["file_type"] = json!(str_field(a, "file_type"));
        meta["attachment_of"] = json!(id);
        out.push(NormMessage {
            external_id: id.to_string(),
            part: PART_ATTACHMENT.saturating_add(u16::try_from(j).unwrap_or(u16::MAX)),
            speaker: "user".into(),
            author: "quoted".into(),
            display_name: str_field(a, "file_name").map(str::to_string),
            claimed_at_ms: at,
            text: content.to_string(),
            kind_hint: Some("file".into()),
            is_file: true,
            meta,
            ..NormMessage::default()
        });
    }
    (speaker == "user").then_some(first_text).flatten()
}

/// One element of `conversations.json` → one conversation with its messages.
fn conversation(v: &Value, known: &HashMap<String, Project>) -> std::result::Result<Parsed, Unit> {
    let id = str_field(v, "uuid").ok_or(Unit::Broken)?.to_string();
    let listed = v
        .get("chat_messages")
        .and_then(Value::as_array)
        .ok_or(Unit::Broken)?;
    let mut warn = Warnings::default();
    let msgs: Vec<&Value> = listed.iter().filter(|m| m.is_object()).collect();
    warn.add_n("W_PARSE_UNIT", (listed.len() - msgs.len()) as u64);
    // Without parent ids (older exports) the messages form one line in file order.
    let branching = msgs
        .iter()
        .any(|m| str_field(m, "parent_message_uuid").is_some());
    let ids: Vec<String> = msgs
        .iter()
        .enumerate()
        .map(|(i, m)| str_field(m, "uuid").map_or_else(|| format!("{id}:{i}"), str::to_string))
        .collect();
    let nodes: Vec<TreeNode> = msgs
        .iter()
        .enumerate()
        .map(|(i, m)| TreeNode {
            id: ids[i].clone(),
            parent: if branching {
                str_field(m, "parent_message_uuid").map(str::to_string)
            } else {
                i.checked_sub(1).map(|p| ids[p].clone())
            },
            role: match str_field(m, "sender") {
                Some("human") => Role::User,
                Some("assistant") => Role::Assistant,
                _ => Role::Other,
            },
            time: time_field(m, "created_at").map(|t| t.0),
            real: true,
        })
        .collect();
    let lay = layout(&nodes, None).map_err(|_| Unit::Cycle)?;
    warn.add_n(
        "W_PARSE_UNIT",
        lay.placed.iter().filter(|p| p.broken).count() as u64,
    );
    let mut conv = NormConversation {
        external_id: id.clone(),
        title: str_field(v, "name").map(str::to_string),
        ..NormConversation::default()
    };
    let mut messages = Vec::new();
    for &i in &lay.order {
        let said = map_message(&ids[i], msgs[i], &lay.placed[i], &mut warn, &mut messages);
        if let (true, Some(t)) = (lay.placed[i].active, said) {
            conv.derived_title.get_or_insert_with(|| short(&t, 80));
        }
    }
    let mut meta = json!({"url": format!("https://claude.ai/chat/{id}")});
    if let Some(a) = v.pointer("/account/uuid").and_then(Value::as_str) {
        meta["account"] = json!(a);
    }
    if let Some((t, tz)) = time_field(v, "created_at") {
        meta["started_at"] = json!(t);
        if let Some(tz) = tz {
            meta["tz"] = json!(tz);
        }
    }
    if let Some((t, _)) = time_field(v, "updated_at") {
        meta["ended_at"] = json!(t);
    }
    let project =
        str_field(v, "project_uuid").or_else(|| v.pointer("/project/uuid").and_then(Value::as_str));
    if let Some(p) = project {
        meta["project_uuid"] = json!(p);
        if let Some(k) = known.get(p) {
            conv.project_path.clone_from(&k.path);
            meta["project_hint"] = k.hint.clone();
        } else if let Some(name) = v.pointer("/project/name").and_then(Value::as_str) {
            conv.project_path = project_path(p, name);
            meta["project_hint"] = json!({"kind": "claude_project", "uuid": p, "name": name});
        }
    }
    if !warn.is_empty() {
        meta["warnings"] = warn.to_json();
    }
    conv.meta = meta;
    Ok(Parsed { conv, messages })
}

/// An export opened for reading.
struct Opened {
    input: Input,
    /// The entry that holds the chats.
    file: usize,
    /// Project instructions, project documents and Claude's memory, as conversations.
    side: Vec<Parsed>,
    known: HashMap<String, Project>,
    /// Counters that concern the whole input.
    warn: Warnings,
}

/// Open an export and read its side files (`projects.json`, `memories.json`, `users.json`).
fn open(path: &Path) -> Result<Opened> {
    let mut input = Input::open(path)?;
    let mut file_warn = Warnings::default();
    file_warn.add_n("W_ARCHIVE_UNSAFE_PATH", input.unsafe_paths);
    let file = input
        .by_base("conversations.json")
        .or_else(|| input.is_single_file().then_some(0))
        .ok_or_else(|| {
            Error::Invalid("E_FORMAT_UNKNOWN: no conversations.json in this export".into())
        })?;
    let mut out: Vec<Parsed> = Vec::new();
    let known = match read_json(&mut input, "projects.json", &mut file_warn)? {
        Some(v) if !input.is_single_file() => projects(&v, &mut out, &mut file_warn),
        _ => HashMap::new(),
    };
    if !input.is_single_file() {
        // Only the account id is taken from users.json; it tells two accounts apart.
        let account =
            read_json(&mut input, "users.json", &mut file_warn)?.and_then(|v| match items(&v) {
                [one] => str_field(one, "uuid").map(str::to_string),
                _ => None,
            });
        if let Some(v) = read_json(&mut input, "memories.json", &mut file_warn)? {
            out.extend(memories(&v, account.as_deref(), &known));
        }
    }
    Ok(Opened {
        input,
        file,
        side: out,
        known,
        warn: file_warn,
    })
}

fn not_a_list() -> Error {
    Error::Invalid("E_FORMAT_UNKNOWN: conversations.json is not a list of conversations".into())
}

fn nothing_read(units: u64, skipped: u64) -> Error {
    Error::Invalid(format!(
        "E_FORMAT_EMPTY: {units} conversations seen, {skipped} skipped, nothing could be read"
    ))
}

/// When a conversation started: the order conversations are handed on in.
fn started_at(p: &Parsed) -> Option<i64> {
    p.conv.meta.get("started_at").and_then(Value::as_i64)
}

/// Parse a Claude.ai export into the intermediate model: a ZIP, its unpacked folder or a bare
/// `conversations.json`. Never writes to the database and never unpacks to disk.
///
/// Project instructions, project documents and Claude's memory come back as conversations of
/// their own, then the chats, oldest first. Each conversation's own warning counters are in
/// `conv.meta.warnings`; counters that concern the whole input are in `conv.meta.file_warnings`
/// of the first one.
///
/// Everything is in memory at once: for a look at an export and for tests. An import goes through
/// [`parse_each`], which yields the same conversations in the same order.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    let Opened {
        mut input,
        file,
        side: mut out,
        known,
        warn: mut file_warn,
    } = open(path)?;
    let (mut units, mut skipped) = (0_u64, 0_u64);
    let res = common::for_each_item(input.reader(file)?, |v| {
        units += 1;
        match conversation(&v, &known) {
            Ok(p) => out.push(p),
            Err(Unit::Broken) => {
                skipped += 1;
                file_warn.add("W_PARSE_UNIT");
            }
            Err(Unit::Cycle) => {
                skipped += 1;
                file_warn.add("E_FORMAT_CYCLE");
            }
        }
    });
    if let Err(e) = res {
        common::stream_error(e)?;
        if units == 0 {
            return Err(not_a_list());
        }
        // The file is cut off or damaged after the conversations read so far.
        skipped += 1;
        file_warn.add("W_PARSE_UNIT");
    }
    common::drift(units, skipped, &mut file_warn);
    if out.is_empty() {
        return Err(nothing_read(units, skipped));
    }
    out.sort_by_key(started_at);
    common::attach_file_warnings(&mut out, &file_warn);
    Ok(out)
}

/// A place in the order conversations are handed on in.
enum Turn {
    /// A conversation made from a side file (already in memory).
    Side(usize),
    /// A chat of `conversations.json`.
    Chat(Span),
}

/// [`parse`] for an export of any size: the same conversations in the same order, handed to
/// `sink` one at a time and released before the next one is read.
///
/// The chats are read twice: once to count what is damaged and to note where each one lies and
/// when it started (whatever makes an export unusable is found here, before `sink` is called
/// for the first time), then again oldest first ([`Input::replay`]). The conversations made from
/// the side files are small and stay in memory until their turn. Memory beyond that: one chat,
/// and for a ZIP at most [`common::REPLAY_WINDOW`] of chats waiting for their turn.
pub fn parse_each(path: &Path, sink: &mut dyn FnMut(Parsed) -> Result<()>) -> Result<()> {
    let Opened {
        mut input,
        file,
        side,
        known,
        warn: mut file_warn,
    } = open(path)?;
    let mut turns: Vec<(Option<i64>, Turn)> = side
        .iter()
        .enumerate()
        .map(|(i, p)| (started_at(p), Turn::Side(i)))
        .collect();
    let (mut units, mut skipped) = (0_u64, 0_u64);
    let res = common::for_each_located(input.reader(file)?, |offset, len, v| {
        units += 1;
        match conversation(&v, &known) {
            Ok(p) => {
                let span = Span {
                    entry: file,
                    offset,
                    len,
                };
                turns.push((started_at(&p), Turn::Chat(span)));
            }
            Err(Unit::Broken) => {
                skipped += 1;
                file_warn.add("W_PARSE_UNIT");
            }
            Err(Unit::Cycle) => {
                skipped += 1;
                file_warn.add("E_FORMAT_CYCLE");
            }
        }
    });
    if let Err(e) = res {
        common::scan_error(e)?;
        if units == 0 {
            return Err(not_a_list());
        }
        // The file is cut off or damaged after the conversations read so far.
        skipped += 1;
        file_warn.add("W_PARSE_UNIT");
    }
    common::drift(units, skipped, &mut file_warn);
    if turns.is_empty() {
        return Err(nothing_read(units, skipped));
    }
    // oldest first; conversations of the same time keep their order (side files, then chats)
    turns.sort_by_key(|(started, _)| *started);
    let spans: Vec<Span> = turns
        .iter()
        .filter_map(|(_, t)| match t {
            Turn::Chat(s) => Some(*s),
            Turn::Side(_) => None,
        })
        .collect();
    let mut side: Vec<Option<Parsed>> = side.into_iter().map(Some).collect();
    let mut first = true;
    let mut hand_on = |mut p: Parsed| {
        if std::mem::take(&mut first) {
            common::attach_file_warnings(std::slice::from_mut(&mut p), &file_warn);
        }
        sink(p)
    };
    // the conversations of the side files that are due before the next chat (or after the last)
    let mut at = 0;
    let mut side_until_chat =
        |at: &mut usize, hand_on: &mut dyn FnMut(Parsed) -> Result<()>| -> Result<()> {
            while let Some((_, Turn::Side(i))) = turns.get(*at) {
                *at += 1;
                if let Some(p) = side.get_mut(*i).and_then(Option::take) {
                    hand_on(p)?;
                }
            }
            Ok(())
        };
    input.replay(&spans, |_, raw| {
        side_until_chat(&mut at, &mut hand_on)?;
        at += 1;
        let v: Value = serde_json::from_slice(raw).map_err(|_| common::changed())?;
        let p = conversation(&v, &known).map_err(|_| common::changed())?;
        drop(v);
        hand_on(p)
    })?;
    side_until_chat(&mut at, &mut hand_on)
}
