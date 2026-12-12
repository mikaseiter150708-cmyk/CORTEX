//! `ChatGPT` export (04 §15.8): a ZIP (or its unpacked folder, or a bare `conversations.json`) with
//! the message tree of every conversation. The active path is rebuilt from `current_node`; answers
//! that were regenerated and questions that were edited stay in the record as inactive branches.
//! `conversations.json` is read as a stream; [`parse_each`] hands the conversations on one at a
//! time and never holds the export in memory (04 §S2, 20 §3.2). Images are hashed inside the
//! archive and never unpacked to disk.

pub(super) use super::export_common as common;

use self::common::{
    layout, mime_of, sha8, short, str_field, unix_seconds_ms, Input, Placed, Role, Span, TreeNode,
    Warnings,
};
use super::{NormConversation, NormMessage, Parsed, Sniff};
use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// `sources.kind`
pub const KIND: &str = "chatgpt_export";
/// Source family for the cross-check of 04 §6.3 (`chatgpt_export`, `browser_ext:chatgpt`, `proxy:openai`).
pub const FAMILY: &str = "openai";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Recognise a candidate by content: a `conversations.json` whose first conversation has a
/// `mapping` (04 §14.2). Confidence 0..1.
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    common::sniff_conversations(
        s,
        "mapping",
        "chat_messages",
        &["chat.html", "user.json", "message_feedback.json"],
    )
}

/// What went wrong with one conversation.
enum Unit {
    /// Not a conversation (no id, no mapping): `W_PARSE_UNIT`.
    Broken,
    /// The walk from `current_node` to the root runs in a circle: `E_FORMAT_CYCLE`.
    Cycle,
    /// The archive itself failed (I/O, limits): the import stops.
    Hard(Error),
}

/// What the parser carries from conversation to conversation.
struct Cx {
    /// (conversation id, message id) → `kept` | `rejected` from `message_feedback.json`.
    feedback: HashMap<(String, String), &'static str>,
    /// Conversation ids listed in `shared_conversations.json`.
    shared: HashSet<String>,
    /// Second handle on the input, for attachments.
    assets: Input,
    /// File names of the input, sorted, to find `file-…` assets by their id.
    by_base: Vec<(String, usize)>,
    /// Entry index → (sha256, bytes), so one image is hashed once.
    hashed: HashMap<usize, (String, u64)>,
}

impl Cx {
    /// The entry whose file name starts with an asset id (`file-abc` → `file-abc.png`,
    /// `file-abc-photo.jpg`).
    fn asset(&self, id: &str) -> Option<usize> {
        if id.is_empty() {
            return None;
        }
        let start = self.by_base.partition_point(|(b, _)| b.as_str() < id);
        self.by_base[start..]
            .iter()
            .take_while(|(b, _)| b.starts_with(id))
            .find(|(b, _)| {
                let rest = &b[id.len()..];
                rest.is_empty() || rest.starts_with(['.', '-', '_'])
            })
            .map(|(_, i)| *i)
    }

    /// Describe one attachment for `meta.attachments`; its bytes stay in the archive, only the
    /// hash is taken.
    fn attachment(&mut self, pointer: &str, role: &str) -> Result<Value> {
        let id = pointer.rsplit('/').next().unwrap_or(pointer);
        let Some(i) = self.asset(id) else {
            return Ok(json!({"pointer": pointer, "role": role, "missing": true}));
        };
        let (sha, bytes) = if let Some(h) = self.hashed.get(&i) {
            h.clone()
        } else {
            let h = self.assets.sha256(i)?;
            self.hashed.insert(i, h.clone());
            h
        };
        let e = &self.assets.entries[i];
        Ok(json!({
            "name": e.base(),
            "entry": e.name,
            "pointer": pointer,
            "role": role,
            "sha256": sha,
            "bytes": bytes,
            "mime": mime_of(e.base()),
        }))
    }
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

/// `message_feedback.json` → explicit reactions (04 §7.3, confidence 1.0).
fn load_feedback(
    input: &mut Input,
    warn: &mut Warnings,
) -> Result<HashMap<(String, String), &'static str>> {
    let mut out = HashMap::new();
    let Some(v) = read_json(input, "message_feedback.json", warn)? else {
        return Ok(out);
    };
    for f in v.as_array().map_or(&[][..], Vec::as_slice) {
        let rating: String = str_field(f, "rating")
            .unwrap_or("")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let reaction = match rating.as_str() {
            "thumbsup" => "kept",
            "thumbsdown" => "rejected",
            _ => continue,
        };
        let (Some(conv), Some(msg)) = (
            str_field(f, "conversation_id"),
            str_field(f, "message_id").or_else(|| str_field(f, "id")),
        ) else {
            continue;
        };
        out.insert((conv.to_string(), msg.to_string()), reaction);
    }
    Ok(out)
}

/// `shared_conversations.json` → ids of conversations with a public link.
fn load_shared(input: &mut Input, warn: &mut Warnings) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    if let Some(v) = read_json(input, "shared_conversations.json", warn)? {
        for s in v.as_array().map_or(&[][..], Vec::as_slice) {
            if let Some(id) = str_field(s, "conversation_id") {
                out.insert(id.to_string());
            }
        }
    }
    Ok(out)
}

/// Custom instructions as the person wrote them: the raw fields when the export has them, else
/// the parts, else the wrapped profile text.
fn custom_text(content: &Value, metadata: &Value) -> String {
    let join = |a: Option<&str>, b: Option<&str>| {
        [a, b]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    if let Some(d) = metadata.get("user_context_message_data") {
        let t = join(
            str_field(d, "about_user_message"),
            str_field(d, "about_model_message"),
        );
        if !t.is_empty() {
            return t;
        }
    }
    let parts: Vec<&str> = content
        .get("parts")
        .and_then(Value::as_array)
        .map(|p| p.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if parts.iter().any(|p| !p.trim().is_empty()) {
        return parts.join("\n");
    }
    join(
        str_field(content, "user_profile"),
        str_field(content, "user_instructions"),
    )
}

/// The text of a message's content and the attachments it points to.
fn content_text(
    content: &Value,
    ctype: &str,
    from_user: bool,
    cx: &mut Cx,
    warn: &mut Warnings,
) -> Result<(String, Vec<Value>)> {
    let mut lines: Vec<String> = Vec::new();
    let mut atts = Vec::new();
    if let Some(parts) = content.get("parts").and_then(Value::as_array) {
        for p in parts {
            match p {
                Value::String(s) if !s.is_empty() => lines.push(s.clone()),
                Value::Object(_) => match p.get("content_type").and_then(Value::as_str) {
                    Some("image_asset_pointer") => {
                        lines.push(
                            if from_user {
                                "[image]"
                            } else {
                                "[image generated]"
                            }
                            .into(),
                        );
                        let pointer = p.get("asset_pointer").and_then(Value::as_str);
                        atts.push(cx.attachment(pointer.unwrap_or(""), "image")?);
                    }
                    Some("audio_transcription") => {
                        if let Some(t) = str_field(p, "text") {
                            lines.push(t.to_string());
                        }
                    }
                    Some("audio_asset_pointer" | "real_time_user_audio_video_asset_pointer") => {
                        lines.push("[audio]".into());
                    }
                    _ => warn.add("W_CONTENT_TYPE"),
                },
                _ => {}
            }
        }
    } else {
        if ctype == "system_error" {
            if let Some(n) = str_field(content, "name") {
                lines.push(format!("{n}:"));
            }
        }
        for k in ["title", "url", "text", "result", "summary"] {
            if let Some(t) = str_field(content, k) {
                lines.push(t.to_string());
            }
        }
    }
    Ok((lines.join("\n"), atts))
}

/// Uploaded files named in `metadata.attachments` that the content did not already point to.
fn uploaded(metadata: &Value, atts: &mut Vec<Value>, cx: &mut Cx) -> Result<()> {
    for a in metadata
        .get("attachments")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(id) = str_field(a, "id") else {
            continue;
        };
        if atts.iter().any(|x| {
            x.get("pointer")
                .and_then(Value::as_str)
                .is_some_and(|p| p.ends_with(id))
        }) {
            continue;
        }
        let mut found = cx.attachment(id, "original")?;
        if let Some(n) = str_field(a, "name") {
            found["name"] = json!(n);
        }
        if let Some(m) = str_field(a, "mime_type") {
            found["mime"] = json!(m);
        }
        atts.push(found);
    }
    Ok(())
}

/// Map one node's message (04 §15.8 table). `None`: not imported (system, hidden, thinking, empty).
#[allow(
    clippy::too_many_lines,
    reason = "one arm per role and content type of 04 §15.8"
)]
fn map_message(
    conv_id: &str,
    node: &TreeNode,
    m: &Value,
    placed: &Placed,
    cx: &mut Cx,
    warn: &mut Warnings,
    custom_done: &mut bool,
) -> Result<Option<NormMessage>> {
    let role = m
        .pointer("/author/role")
        .and_then(Value::as_str)
        .unwrap_or("");
    let null = Value::Null;
    let content = m.get("content").unwrap_or(&null);
    let ctype = str_field(content, "content_type").unwrap_or("text");
    let metadata = m.get("metadata").unwrap_or(&null);
    let mut meta = json!({"node": node.id});
    if let Some(p) = &node.parent {
        meta["parent_external_id"] = json!(format!("{conv_id}#{p}"));
    }
    if !placed.active {
        meta["branch"] = json!("inactive");
        meta["branch_reason"] = json!(placed.reason);
        if let Some(s) = &placed.sibling_of {
            meta["sibling_of"] = json!(format!("{conv_id}#{s}"));
        }
    }
    if ctype == "user_editable_context" {
        // The person's custom instructions: once per conversation at most, and one record for the
        // same text in every conversation (the id is the hash of the text).
        if role != "user" || *custom_done {
            return Ok(None);
        }
        let text = custom_text(content, metadata);
        if text.trim().is_empty() {
            return Ok(None);
        }
        *custom_done = true;
        let id = hex::encode(&cortex_verify::hash::sha256(text.trim().as_bytes())[..8]);
        meta["custom_instructions"] = json!(true);
        return Ok(Some(NormMessage {
            external_id: format!("custom_instructions:{id}"),
            speaker: "user".into(),
            author: "human".into(),
            claimed_at_ms: node.time,
            text,
            kind_hint: Some("plan".into()),
            meta,
            ..NormMessage::default()
        }));
    }
    let hidden = metadata
        .get("is_visually_hidden_from_conversation")
        .and_then(Value::as_bool)
        == Some(true);
    if role == "system" || hidden || matches!(ctype, "thoughts" | "reasoning_recap") {
        return Ok(None);
    }
    let known = matches!(
        ctype,
        "text"
            | "multimodal_text"
            | "code"
            | "execution_output"
            | "tether_browsing_display"
            | "tether_quote"
            | "system_error"
    );
    if !known {
        warn.add("W_CONTENT_TYPE");
    }
    let (mut text, mut atts) = content_text(content, ctype, role == "user", cx, warn)?;
    uploaded(metadata, &mut atts, cx)?;
    if text.trim().is_empty() {
        let names: Vec<&str> = atts.iter().filter_map(|a| str_field(a, "name")).collect();
        if names.is_empty() {
            return Ok(None);
        }
        text = format!("[attachment: {}]", names.join(", "));
    }
    let recipient = str_field(m, "recipient").filter(|r| *r != "all");
    let model = str_field(metadata, "model_slug");
    // A person's words are only what a known content type of the user role carries; anything
    // unknown is kept as machine text and counted, so it is never passed off as the person's.
    let (speaker, author, kind) = match (role, ctype) {
        ("user", "text" | "multimodal_text") => ("user", "human", None),
        ("assistant", "code") => ("machine", "machine", Some("code")),
        ("assistant", _) if recipient.is_some() => ("machine", "machine", Some("code")),
        ("assistant", _) => ("assistant", "machine", None),
        (_, "system_error") => ("machine", "machine", Some("error")),
        _ => ("machine", "machine", None),
    };
    let display_name = match (speaker, role) {
        ("assistant", _) => model.map(str::to_string),
        (_, "assistant") => recipient.map(str::to_string),
        _ => m
            .pointer("/author/name")
            .and_then(Value::as_str)
            .map(str::to_string),
    };
    if let Some(mo) = model {
        meta["model"] = json!(mo);
    }
    if ctype != "text" {
        meta["content_type"] = json!(ctype);
    }
    if let Some(r) = recipient {
        meta["recipient"] = json!(r);
    }
    if let Some(l) = str_field(content, "language") {
        meta["language"] = json!(l);
    }
    if !atts.is_empty() {
        meta["attachments"] = Value::Array(atts);
    }
    let reaction_hint = (speaker == "assistant")
        .then(|| {
            cx.feedback
                .get(&(conv_id.to_string(), node.id.clone()))
                .map(|r| ((*r).to_string(), 1.0, "source".to_string()))
                .or_else(|| {
                    placed
                        .reaction
                        .map(|(r, c)| (r.to_string(), c, "rules".to_string()))
                })
        })
        .flatten();
    // The hash of the text joins the dedupe key, so a message that reads differently in a newer
    // export becomes a new version instead of an exact duplicate (04 §6.4).
    let dedupe_extra = (speaker != "machine").then(|| sha8(&text));
    Ok(Some(NormMessage {
        external_id: format!("{conv_id}#{}", node.id),
        speaker: speaker.into(),
        author: author.into(),
        display_name,
        claimed_at_ms: node.time,
        text,
        kind_hint: kind.map(str::to_string),
        reaction_hint,
        meta,
        dedupe_extra,
        ..NormMessage::default()
    }))
}

/// One element of `conversations.json` → one conversation with its messages.
fn conversation(v: &Value, cx: &mut Cx) -> std::result::Result<Parsed, Unit> {
    let id = str_field(v, "conversation_id")
        .or_else(|| str_field(v, "id"))
        .ok_or(Unit::Broken)?
        .to_string();
    let mapping = v
        .get("mapping")
        .and_then(Value::as_object)
        .ok_or(Unit::Broken)?;
    let mut warn = Warnings::default();
    let mut nodes = Vec::with_capacity(mapping.len());
    let mut bodies: Vec<Option<&Value>> = Vec::with_capacity(mapping.len());
    for (key, node) in mapping {
        let message = node.get("message").filter(|m| m.is_object());
        let role = message.map_or(Role::Other, |m| {
            let hidden = m
                .pointer("/metadata/is_visually_hidden_from_conversation")
                .and_then(Value::as_bool)
                == Some(true);
            let context = m.pointer("/content/content_type").and_then(Value::as_str)
                == Some("user_editable_context");
            match m.pointer("/author/role").and_then(Value::as_str) {
                Some("user") if !hidden && !context => Role::User,
                Some("assistant") => Role::Assistant,
                _ => Role::Other,
            }
        });
        nodes.push(TreeNode {
            id: key.clone(),
            parent: node
                .get("parent")
                .and_then(Value::as_str)
                .map(str::to_string),
            role,
            time: message
                .and_then(|m| m.get("create_time"))
                .and_then(unix_seconds_ms),
            real: message.is_some(),
        });
        bodies.push(message);
    }
    let current = str_field(v, "current_node");
    let lay = layout(&nodes, current).map_err(|_| Unit::Cycle)?;
    let lost = lay
        .placed
        .iter()
        .zip(&nodes)
        .filter(|(p, n)| p.broken && n.real)
        .count();
    warn.add_n("W_PARSE_UNIT", lost as u64);
    let mut conv = NormConversation {
        external_id: id.clone(),
        title: str_field(v, "title").map(str::to_string),
        model: str_field(v, "default_model_slug").map(str::to_string),
        ..NormConversation::default()
    };
    let mut messages = Vec::new();
    let mut custom_done = false;
    for &i in &lay.order {
        let Some(m) = bodies[i] else { continue };
        let placed = &lay.placed[i];
        let mapped = map_message(&id, &nodes[i], m, placed, cx, &mut warn, &mut custom_done)
            .map_err(Unit::Hard)?;
        let Some(nm) = mapped else { continue };
        if placed.active {
            if nm.speaker == "user" && nm.kind_hint.is_none() {
                conv.derived_title
                    .get_or_insert_with(|| short(&nm.text, 80));
            }
            if conv.model.is_none() && nm.speaker == "assistant" {
                conv.model.clone_from(&nm.display_name);
            }
        }
        messages.push(nm);
    }
    let mut meta = json!({"url": format!("https://chatgpt.com/c/{id}")});
    if let Some(t) = v.get("create_time").and_then(unix_seconds_ms) {
        meta["started_at"] = json!(t);
    }
    if let Some(t) = v.get("update_time").and_then(unix_seconds_ms) {
        meta["ended_at"] = json!(t);
    }
    if let Some(c) = current {
        meta["current_node"] = json!(c);
    }
    if v.get("is_archived").and_then(Value::as_bool) == Some(true) {
        meta["archived"] = json!(true);
    }
    if let Some(g) = str_field(v, "gizmo_id") {
        meta["gizmo_id"] = json!(g);
    }
    if cx.shared.contains(&id) {
        meta["shared"] = json!(true);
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
    /// Entries that hold conversations (`conversations.json`, or the parts of a split export).
    files: Vec<usize>,
    cx: Cx,
    /// Counters that concern the whole input.
    warn: Warnings,
}

/// Open an export and read its small side files (feedback, shared links, the list of images).
fn open(path: &Path) -> Result<Opened> {
    let mut input = Input::open(path)?;
    let mut file_warn = Warnings::default();
    file_warn.add_n("W_ARCHIVE_UNSAFE_PATH", input.unsafe_paths);
    let mut files = input.find(|e| common::is_conversations(e.base()));
    if files.is_empty() && input.is_single_file() {
        files.push(0);
    }
    if files.is_empty() {
        return Err(Error::Invalid(
            "E_FORMAT_UNKNOWN: no conversations.json in this export".into(),
        ));
    }
    let feedback = load_feedback(&mut input, &mut file_warn)?;
    let shared = load_shared(&mut input, &mut file_warn)?;
    let assets = input.reopen()?;
    let mut by_base: Vec<(String, usize)> = assets
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.base().to_string(), i))
        .collect();
    by_base.sort();
    Ok(Opened {
        input,
        files,
        cx: Cx {
            feedback,
            shared,
            assets,
            by_base,
            hashed: HashMap::new(),
        },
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

/// Parse a `ChatGPT` export into the intermediate model: a ZIP, its unpacked folder or a bare
/// `conversations.json`. Never writes to the database and never unpacks to disk.
///
/// Conversations come back oldest first. Each conversation's own warning counters are in
/// `conv.meta.warnings`; counters that concern the whole input (`E_FORMAT_CYCLE`, `W_PARSE_UNIT`,
/// `W_ARCHIVE_UNSAFE_PATH`, `E_FORMAT_DRIFT`) are in `conv.meta.file_warnings` of the first one.
///
/// Everything is in memory at once: for a look at an export and for tests. An import goes through
/// [`parse_each`], which yields the same conversations in the same order.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    let Opened {
        mut input,
        files,
        mut cx,
        warn: mut file_warn,
    } = open(path)?;
    let mut out: Vec<Parsed> = Vec::new();
    let (mut units, mut skipped) = (0_u64, 0_u64);
    for i in files {
        let reader = input.reader(i)?;
        let mut hard: Option<Error> = None;
        let before = units;
        let res = common::for_each_item(reader, |v| {
            units += 1;
            if hard.is_some() {
                return;
            }
            match conversation(&v, &mut cx) {
                Ok(p) => out.push(p),
                Err(Unit::Broken) => {
                    skipped += 1;
                    file_warn.add("W_PARSE_UNIT");
                }
                Err(Unit::Cycle) => {
                    skipped += 1;
                    file_warn.add("E_FORMAT_CYCLE");
                }
                Err(Unit::Hard(e)) => hard = Some(e),
            }
        });
        if let Some(e) = hard {
            return Err(e);
        }
        if let Err(e) = res {
            common::stream_error(e)?;
            if units == before {
                return Err(not_a_list());
            }
            // The file is cut off or damaged after the conversations read so far.
            skipped += 1;
            file_warn.add("W_PARSE_UNIT");
        }
    }
    common::drift(units, skipped, &mut file_warn);
    if out.is_empty() {
        return Err(nothing_read(units, skipped));
    }
    out.sort_by_key(started_at);
    common::attach_file_warnings(&mut out, &file_warn);
    Ok(out)
}

/// [`parse`] for an export of any size: the same conversations in the same order, handed to
/// `sink` one at a time and released before the next one is read.
///
/// The export is read twice. The first pass goes through every conversation once, counts what is
/// damaged and notes where each one lies and when it started; whatever makes an export unusable
/// is found here, before `sink` is called for the first time. The second pass reads them again
/// oldest first ([`Input::replay`]). Memory: one conversation, and for a ZIP at most
/// [`common::REPLAY_WINDOW`] of conversations waiting for their turn.
pub fn parse_each(path: &Path, sink: &mut dyn FnMut(Parsed) -> Result<()>) -> Result<()> {
    let Opened {
        mut input,
        files,
        mut cx,
        warn: mut file_warn,
    } = open(path)?;
    let mut found: Vec<(Option<i64>, Span)> = Vec::new();
    let (mut units, mut skipped) = (0_u64, 0_u64);
    for entry in files {
        let reader = input.reader(entry)?;
        let mut hard: Option<Error> = None;
        let before = units;
        let res = common::for_each_located(reader, |offset, len, v| {
            units += 1;
            if hard.is_some() {
                return;
            }
            match conversation(&v, &mut cx) {
                Ok(p) => found.push((started_at(&p), Span { entry, offset, len })),
                Err(Unit::Broken) => {
                    skipped += 1;
                    file_warn.add("W_PARSE_UNIT");
                }
                Err(Unit::Cycle) => {
                    skipped += 1;
                    file_warn.add("E_FORMAT_CYCLE");
                }
                Err(Unit::Hard(e)) => hard = Some(e),
            }
        });
        if let Some(e) = hard {
            return Err(e);
        }
        if let Err(e) = res {
            common::scan_error(e)?;
            if units == before {
                return Err(not_a_list());
            }
            // The file is cut off or damaged after the conversations read so far.
            skipped += 1;
            file_warn.add("W_PARSE_UNIT");
        }
    }
    common::drift(units, skipped, &mut file_warn);
    if found.is_empty() {
        return Err(nothing_read(units, skipped));
    }
    // oldest first; conversations of the same time keep their order in the file
    found.sort_by_key(|(started, _)| *started);
    let spans: Vec<Span> = found.into_iter().map(|(_, s)| s).collect();
    let mut first = true;
    input.replay(&spans, |_, raw| {
        let v: Value = serde_json::from_slice(raw).map_err(|_| common::changed())?;
        let mut p = match conversation(&v, &mut cx) {
            Ok(p) => p,
            Err(Unit::Hard(e)) => return Err(e),
            Err(Unit::Broken | Unit::Cycle) => return Err(common::changed()),
        };
        drop(v);
        if std::mem::take(&mut first) {
            common::attach_file_warnings(std::slice::from_mut(&mut p), &file_warn);
        }
        sink(p)
    })
}
