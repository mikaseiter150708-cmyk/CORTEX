//! Memory proxy for Anthropic- and OpenAI-compatible apps (07 §6): the parts that do not need the
//! record — reading the app path, finding the question, injecting the `<cortex_memory>` block,
//! choosing the headers that go on, reading a copy of the streamed answer, and the errors in each
//! provider's own format. The service (`cortex::p6a_proxy`) puts them together with recall, the
//! record and the upstream connection.
//!
//! Rules this crate keeps: the upstream never comes from the request (only from the app's
//! registration); API keys are passed on unchanged and never kept or logged; an existing
//! `<cortex_memory>` block is removed before a new one is put in, so it is never there twice; the
//! streamed bytes go to the client unchanged — the parser only reads a copy.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Crate version, as built.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The provider family of an app's upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Anthropic Messages API.
    Anthropic,
    /// `OpenAI` Chat Completions (also any compatible base, e.g. a local `Ollama`).
    OpenAi,
}

impl Kind {
    /// From `proxy_apps.upstream_kind`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "anthropic" => Some(Self::Anthropic),
            "openai" | "openai_compatible" => Some(Self::OpenAi),
            _ => None,
        }
    }
}

/// `/a/<slug>.<key>/<rest>` → (`slug`, `key`, `/<rest>`).
#[must_use]
pub fn app_path(path: &str) -> Option<(String, String, String)> {
    let rest = path.strip_prefix("/a/")?;
    let (head, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let (slug, key) = head.rsplit_once('.')?;
    let ok = |s: &str, max: usize| {
        !s.is_empty()
            && s.len() <= max
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !ok(slug, 64) || !ok(key, 64) {
        return None;
    }
    Some((slug.to_string(), key.to_string(), format!("/{tail}")))
}

/// SHA-256 of an app key (only the hash is stored).
#[must_use]
pub fn key_hash(key: &str) -> [u8; 32] {
    Sha256::digest(key.as_bytes()).into()
}

/// The path after `/v1` that is answered with memory (07 §6.3); everything else is passed through.
#[must_use]
pub fn injects(kind: Kind, rest: &str) -> bool {
    match kind {
        Kind::Anthropic => rest == "/v1/messages",
        Kind::OpenAi => rest == "/v1/chat/completions",
    }
}

/// The upstream URL for a request: the app's base (never the request's) plus the path after `/v1`.
#[must_use]
pub fn upstream_url(base: &str, rest: &str) -> String {
    let base = base.trim_end_matches('/');
    let tail = rest.strip_prefix("/v1").unwrap_or(rest);
    if base.ends_with("/v1") {
        format!("{base}{tail}")
    } else {
        format!("{base}/v1{tail}")
    }
}

/// Request headers that go on to the upstream: all but hop-by-hop ones and `host`;
/// `accept-encoding` becomes `identity` so the copy of the answer can be read (07 §6.3).
#[must_use]
pub fn forward_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    let hop = [
        "connection",
        "keep-alive",
        "transfer-encoding",
        "te",
        "upgrade",
        "host",
        "content-length",
        "accept-encoding",
    ];
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !hop.contains(&k.as_str()) && !k.starts_with("proxy-")
        })
        .cloned()
        .collect();
    out.push(("accept-encoding".into(), "identity".into()));
    out
}

/// Header values as they may appear in a log: keys replaced by `‹key›`.
#[must_use]
pub fn log_safe(name: &str, value: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "x-api-key" | "authorization" | "api-key" | "openai-api-key" => "‹key›".into(),
        _ => value.to_string(),
    }
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p["type"] == "text" || p["type"] == "input_text")
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn is_tool_result(content: &Value) -> bool {
    content
        .as_array()
        .is_some_and(|parts| !parts.is_empty() && parts.iter().all(|p| p["type"] == "tool_result"))
}

/// The question: the last real human message (07 §6.4 step 1). Tool results are no question; the
/// injected block of an earlier turn is not part of it.
#[must_use]
pub fn last_user_query(body: &Value) -> Option<String> {
    let msgs = body["messages"].as_array()?;
    msgs.iter()
        .rev()
        .filter(|m| m["role"] == "user" && !is_tool_result(&m["content"]))
        .map(|m| strip_block_text(&text_of(&m["content"])))
        .find(|t| !t.trim().is_empty())
}

fn first_user(body: &Value) -> String {
    body["messages"]
        .as_array()
        .and_then(|m| m.iter().find(|m| m["role"] == "user"))
        .map(|m| strip_block_text(&text_of(&m["content"])))
        .unwrap_or_default()
}

fn system_text(kind: Kind, body: &Value) -> String {
    match kind {
        Kind::Anthropic => strip_block_text(&text_of(&body["system"])),
        Kind::OpenAi => body["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .take_while(|m| m["role"] == "system" || m["role"] == "developer")
            .map(|m| strip_block_text(&text_of(&m["content"])))
            .filter(|t| !t.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// `conv_key = SHA-256(slug ‖ system prompt ‖ first user message)` (07 §6.4 step 2), hex.
#[must_use]
pub fn conv_key(slug: &str, kind: Kind, body: &Value) -> String {
    let mut h = Sha256::new();
    h.update(slug.as_bytes());
    h.update([0]);
    h.update(system_text(kind, body).as_bytes());
    h.update([0]);
    h.update(first_user(body).as_bytes());
    hex::encode(h.finalize())
}

/// The marked block (07 §6.4 step 4).
#[must_use]
pub fn memory_block(app: &str, text: &str) -> String {
    let app: String = app
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    format!(
        "<cortex_memory source=\"proxy\" app=\"{app}\" note=\"Context from the user's CORTEX memory. Follow LESSONS.\">\n{}\n</cortex_memory>",
        text.trim()
    )
}

/// A text with every `<cortex_memory …>…</cortex_memory>` taken out.
#[must_use]
pub fn strip_block_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("<cortex_memory") {
        out.push_str(&rest[..i]);
        match rest[i..].find("</cortex_memory>") {
            Some(j) => rest = &rest[i + j + "</cortex_memory>".len()..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn has_block(v: &Value) -> bool {
    match v {
        Value::String(s) => s.contains("<cortex_memory"),
        Value::Array(a) => a.iter().any(|p| {
            p["text"]
                .as_str()
                .is_some_and(|t| t.contains("<cortex_memory"))
        }),
        _ => false,
    }
}

fn strip_value(v: &mut Value) {
    match v {
        Value::String(s) if s.contains("<cortex_memory") => *s = strip_block_text(s),
        Value::Array(parts) => {
            parts.retain(|p| {
                !(p["type"] == "text"
                    && p["text"].as_str().is_some_and(|t| {
                        strip_block_text(t).is_empty() && t.contains("<cortex_memory")
                    }))
            });
            for p in parts.iter_mut() {
                if let Some(t) = p.get_mut("text") {
                    if let Some(s) = t.as_str().filter(|s| s.contains("<cortex_memory")) {
                        *t = Value::String(strip_block_text(s));
                    }
                }
            }
        }
        _ => {}
    }
}

/// Take out every block an earlier turn carried (07 §6.4 step 5); returns how many places changed.
pub fn strip_blocks(kind: Kind, body: &mut Value) -> usize {
    let mut n = 0;
    if kind == Kind::Anthropic && has_block(&body["system"]) {
        strip_value(&mut body["system"]);
        n += 1;
    }
    if let Some(msgs) = body["messages"].as_array_mut() {
        for m in msgs.iter_mut() {
            if has_block(&m["content"]) {
                strip_value(&mut m["content"]);
                n += 1;
            }
        }
        if kind == Kind::OpenAi {
            // a system message that held only the block goes
            msgs.retain(|m| !(m["role"] == "system" && text_of(&m["content"]).trim().is_empty()));
        }
    }
    n
}

/// Where the block goes (`proxy.injection_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// In the system prompt (default).
    System,
    /// First text part of the last user message (keeps the prefix cache-friendly).
    LastUser,
}

/// Put the block into the request (07 §6.4 step 4). Unknown fields stay as they are.
pub fn inject(kind: Kind, mode: Mode, body: &mut Value, block: &str) {
    strip_blocks(kind, body);
    if mode == Mode::LastUser {
        if let Some(msgs) = body["messages"].as_array_mut() {
            if let Some(m) = msgs
                .iter_mut()
                .rev()
                .find(|m| m["role"] == "user" && !is_tool_result(&m["content"]))
            {
                let part = json!({"type": "text", "text": block});
                m["content"] = match m["content"].take() {
                    Value::String(s) => json!([part, {"type": "text", "text": s}]),
                    Value::Array(mut a) => {
                        a.insert(0, part);
                        Value::Array(a)
                    }
                    _ => json!([part]),
                };
                return;
            }
        }
    }
    match kind {
        Kind::Anthropic => {
            let part = json!({"type": "text", "text": block});
            body["system"] = match body["system"].take() {
                Value::String(s) if !s.is_empty() => json!([{"type": "text", "text": s}, part]),
                Value::Array(mut a) => {
                    // after the existing (possibly cache_control) blocks, so their cache stays valid
                    a.push(part);
                    Value::Array(a)
                }
                _ => json!([part]),
            };
        }
        Kind::OpenAi => {
            let Some(msgs) = body["messages"].as_array_mut() else {
                return;
            };
            let lead = msgs
                .iter()
                .take_while(|m| m["role"] == "system" || m["role"] == "developer")
                .count();
            let role = if msgs.iter().take(lead).any(|m| m["role"] == "developer") {
                "developer"
            } else {
                "system"
            };
            msgs.insert(lead, json!({"role": role, "content": block}));
        }
    }
}

/// An error in the provider's own format (07 §6.8).
#[must_use]
pub fn error_body(kind: Kind, code: &str, message: &str) -> Value {
    match kind {
        Kind::Anthropic => {
            json!({"type": "error", "error": {"type": if code == "upstream_unreachable" { "api_error" } else { code }, "message": message}})
        }
        Kind::OpenAi => json!({"error": {"message": message, "type": "proxy_error", "code": code}}),
    }
}

/// What the copy of an answer said (for storing it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// The assistant's text.
    pub text: String,
    /// Tool calls `(name, arguments)`.
    pub tools: Vec<(String, String)>,
    /// Model.
    pub model: Option<String>,
    /// `stop_reason` / `finish_reason`.
    pub stop: Option<String>,
    /// Input tokens, when the provider said.
    pub tokens_in: Option<u64>,
    /// Output tokens, when the provider said.
    pub tokens_out: Option<u64>,
    /// The stream ended properly (`message_stop` / `[DONE]`).
    pub complete: bool,
}

/// Reads a copy of an SSE stream piece by piece (07 §6.5); never changes the bytes it is given.
#[derive(Debug, Clone)]
pub struct SseCopy {
    kind: Kind,
    buf: Vec<u8>,
    /// What was read so far.
    pub answer: Answer,
    tool_parts: Vec<(String, String)>,
}

impl SseCopy {
    /// A reader for one stream.
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            buf: Vec::new(),
            answer: Answer::default(),
            tool_parts: Vec::new(),
        }
    }

    /// Feed the next bytes (any split, even inside a line).
    pub fn feed(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        while let Some(i) = self.buf.windows(2).position(|w| w == b"\n\n") {
            let event: Vec<u8> = self.buf.drain(..i + 2).collect();
            self.event(&String::from_utf8_lossy(&event));
        }
        // a runaway line without an end is not kept for ever
        if self.buf.len() > 4 * 1024 * 1024 {
            self.buf.clear();
        }
    }

    fn event(&mut self, raw: &str) {
        let data: String = raw
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n");
        if data.is_empty() {
            return;
        }
        if data == "[DONE]" {
            self.answer.complete = true;
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(&data) else {
            return;
        };
        match self.kind {
            Kind::Anthropic => self.anthropic(&v),
            Kind::OpenAi => self.openai(&v),
        }
    }

    fn anthropic(&mut self, v: &Value) {
        match v["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.answer.model = v["message"]["model"].as_str().map(str::to_string);
                self.answer.tokens_in = v["message"]["usage"]["input_tokens"].as_u64();
            }
            "content_block_start" if v["content_block"]["type"] == "tool_use" => {
                let name = v["content_block"]["name"].as_str().unwrap_or_default();
                self.tool_parts.push((name.to_string(), String::new()));
            }
            "content_block_delta" => match v["delta"]["type"].as_str().unwrap_or_default() {
                "text_delta" => self
                    .answer
                    .text
                    .push_str(v["delta"]["text"].as_str().unwrap_or_default()),
                "input_json_delta" => {
                    if let Some(t) = self.tool_parts.last_mut() {
                        t.1.push_str(v["delta"]["partial_json"].as_str().unwrap_or_default());
                    }
                }
                _ => {}
            },
            "message_delta" => {
                self.answer.stop = v["delta"]["stop_reason"].as_str().map(str::to_string);
                self.answer.tokens_out = v["usage"]["output_tokens"].as_u64();
            }
            "message_stop" => {
                self.answer.complete = true;
                self.answer.tools = std::mem::take(&mut self.tool_parts);
            }
            _ => {}
        }
    }

    fn openai(&mut self, v: &Value) {
        if self.answer.model.is_none() {
            self.answer.model = v["model"].as_str().map(str::to_string);
        }
        for c in v["choices"].as_array().into_iter().flatten() {
            if let Some(t) = c["delta"]["content"].as_str() {
                self.answer.text.push_str(t);
            }
            for tc in c["delta"]["tool_calls"].as_array().into_iter().flatten() {
                let i = usize::try_from(tc["index"].as_u64().unwrap_or(0)).unwrap_or(0);
                while self.tool_parts.len() <= i {
                    self.tool_parts.push((String::new(), String::new()));
                }
                if let Some(n) = tc["function"]["name"].as_str() {
                    self.tool_parts[i].0.push_str(n);
                }
                if let Some(a) = tc["function"]["arguments"].as_str() {
                    self.tool_parts[i].1.push_str(a);
                }
            }
            if let Some(f) = c["finish_reason"].as_str() {
                self.answer.stop = Some(f.to_string());
            }
        }
        if let Some(u) = v["usage"].as_object() {
            self.answer.tokens_in = u.get("prompt_tokens").and_then(Value::as_u64);
            self.answer.tokens_out = u.get("completion_tokens").and_then(Value::as_u64);
        }
        self.answer.tools.clone_from(&self.tool_parts);
    }
}

/// The answer of a response that was not streamed.
#[must_use]
pub fn read_answer(kind: Kind, v: &Value) -> Answer {
    match kind {
        Kind::Anthropic => Answer {
            text: v["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join(""),
            tools: v["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["type"] == "tool_use")
                .map(|p| {
                    (
                        p["name"].as_str().unwrap_or_default().to_string(),
                        p["input"].to_string(),
                    )
                })
                .collect(),
            model: v["model"].as_str().map(str::to_string),
            stop: v["stop_reason"].as_str().map(str::to_string),
            tokens_in: v["usage"]["input_tokens"].as_u64(),
            tokens_out: v["usage"]["output_tokens"].as_u64(),
            complete: true,
        },
        Kind::OpenAi => {
            let m = &v["choices"][0]["message"];
            Answer {
                text: m["content"].as_str().unwrap_or_default().to_string(),
                tools: m["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| {
                        (
                            t["function"]["name"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            t["function"]["arguments"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    })
                    .collect(),
                model: v["model"].as_str().map(str::to_string),
                stop: v["choices"][0]["finish_reason"]
                    .as_str()
                    .map(str::to_string),
                tokens_in: v["usage"]["prompt_tokens"].as_u64(),
                tokens_out: v["usage"]["completion_tokens"].as_u64(),
                complete: true,
            }
        }
    }
}

/// The user turns of a request that are new since the last one of the same conversation (the
/// proxy stores each turn once): the turns after the first `known` messages.
#[must_use]
pub fn new_user_turns(body: &Value, known: usize) -> Vec<String> {
    body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .skip(known)
        .filter(|m| m["role"] == "user" && !is_tool_result(&m["content"]))
        .map(|m| strip_block_text(&text_of(&m["content"])))
        .filter(|t| !t.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert_ne!(VERSION, "");
    }

    #[test]
    fn app_paths() {
        assert_eq!(
            app_path("/a/cursor.k7f2q9/v1/messages"),
            Some(("cursor".into(), "k7f2q9".into(), "/v1/messages".into()))
        );
        assert_eq!(app_path("/v1/messages"), None);
        assert_eq!(app_path("/a/../x.y/v1"), None);
        assert_eq!(app_path("/a/noKey/v1"), None);
        assert_eq!(
            upstream_url("http://127.0.0.1:11434/v1", "/v1/chat/completions"),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        assert_eq!(
            upstream_url("https://api.anthropic.com", "/v1/messages"),
            "https://api.anthropic.com/v1/messages"
        );
        assert!(injects(Kind::Anthropic, "/v1/messages"));
        assert!(!injects(Kind::Anthropic, "/v1/messages/count_tokens"));
        assert!(injects(Kind::OpenAi, "/v1/chat/completions"));
    }

    #[test]
    fn headers_drop_hop_by_hop_and_keys_never_reach_a_log() {
        let h = vec![
            ("Host".to_string(), "127.0.0.1:7777".to_string()),
            ("Connection".to_string(), "keep-alive".to_string()),
            ("x-api-key".to_string(), "sk-ant-test".to_string()),
            ("anthropic-version".to_string(), "2023-06-01".to_string()),
            ("Accept-Encoding".to_string(), "gzip".to_string()),
            ("Proxy-Authorization".to_string(), "x".to_string()),
        ];
        let f = forward_headers(&h);
        let names: Vec<&str> = f.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            names,
            vec!["x-api-key", "anthropic-version", "accept-encoding"]
        );
        assert_eq!(f[2].1, "identity");
        assert_eq!(log_safe("X-Api-Key", "sk-ant-test"), "‹key›");
        assert_eq!(log_safe("Authorization", "Bearer sk"), "‹key›");
    }

    #[test]
    fn anthropic_system_string_becomes_an_array_and_cache_blocks_stay_first() {
        let mut b = json!({"system": "Be brief.", "messages": [{"role": "user", "content": "hi"}]});
        inject(
            Kind::Anthropic,
            Mode::System,
            &mut b,
            "<cortex_memory>m</cortex_memory>",
        );
        assert_eq!(b["system"][0]["text"], "Be brief.");
        assert_eq!(b["system"][1]["text"], "<cortex_memory>m</cortex_memory>");
        let mut c = json!({"system": [{"type": "text", "text": "S", "cache_control": {"type": "ephemeral"}}],
                           "messages": [{"role": "user", "content": "hi"}], "unknown_field": 7});
        inject(
            Kind::Anthropic,
            Mode::System,
            &mut c,
            "<cortex_memory>m</cortex_memory>",
        );
        assert_eq!(c["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(c["system"].as_array().map(Vec::len), Some(2));
        assert_eq!(c["unknown_field"], 7);
        // injected again (the client sends the earlier block back): never twice
        inject(
            Kind::Anthropic,
            Mode::System,
            &mut c,
            "<cortex_memory>n</cortex_memory>",
        );
        let all = c.to_string();
        assert_eq!(all.matches("<cortex_memory").count(), 1);
        assert!(all.contains(">n<"));
    }

    #[test]
    fn openai_block_follows_the_leading_system_or_developer_messages() {
        let mut b = json!({"messages": [
            {"role": "system", "content": "S"}, {"role": "user", "content": "q1"},
            {"role": "assistant", "content": "a1"}, {"role": "user", "content": "q2"}]});
        inject(
            Kind::OpenAi,
            Mode::System,
            &mut b,
            "<cortex_memory>m</cortex_memory>",
        );
        assert_eq!(b["messages"][1]["role"], "system");
        assert_eq!(
            b["messages"][1]["content"],
            "<cortex_memory>m</cortex_memory>"
        );
        let mut d = json!({"messages": [{"role": "developer", "content": "D"}, {"role": "user", "content": "q"}]});
        inject(Kind::OpenAi, Mode::System, &mut d, "B");
        assert_eq!(d["messages"][1]["role"], "developer");
        let mut l = json!({"messages": [{"role": "user", "content": "q"}]});
        inject(Kind::OpenAi, Mode::LastUser, &mut l, "B");
        assert_eq!(l["messages"][0]["content"][0]["text"], "B");
        assert_eq!(l["messages"][0]["content"][1]["text"], "q");
    }

    #[test]
    fn the_question_is_the_last_human_message() {
        let b = json!({"messages": [
            {"role": "user", "content": [{"type": "text", "text": "render the scene"}, {"type": "image", "source": {}}]},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}]});
        assert_eq!(last_user_query(&b).as_deref(), Some("render the scene"));
        // same conversation, later turn: same key
        let k1 = conv_key("cursor", Kind::Anthropic, &b);
        let mut b2 = b.clone();
        if let Some(m) = b2["messages"].as_array_mut() {
            m.push(json!({"role": "user", "content": "and now?"}));
        }
        assert_eq!(k1, conv_key("cursor", Kind::Anthropic, &b2));
        assert_ne!(k1, conv_key("other", Kind::Anthropic, &b));
        assert_eq!(new_user_turns(&b2, 3), vec!["and now?".to_string()]);
    }

    #[test]
    fn the_stream_copy_reads_anthropic_events_split_anywhere() {
        let stream = concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-x\",\"usage\":{\"input_tokens\":12}}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\n",
            "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"lo\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"name\":\"Bash\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"cmd\\\":\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"ls\\\"}\"}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":5}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        );
        let mut c = SseCopy::new(Kind::Anthropic);
        for chunk in stream.as_bytes().chunks(7) {
            c.feed(chunk);
        }
        assert_eq!(c.answer.text, "Hello");
        assert_eq!(c.answer.model.as_deref(), Some("claude-x"));
        assert_eq!(c.answer.tokens_in, Some(12));
        assert_eq!(c.answer.tokens_out, Some(5));
        assert_eq!(c.answer.stop.as_deref(), Some("end_turn"));
        assert_eq!(
            c.answer.tools,
            vec![("Bash".to_string(), "{\"cmd\":\"ls\"}".to_string())]
        );
        assert!(c.answer.complete);
    }

    #[test]
    fn the_stream_copy_reads_openai_chunks_and_tool_fragments() {
        let stream = concat!(
            "data: {\"model\":\"gpt-x\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hi \"}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"run\",\"arguments\":\"{\\\"a\\\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\":1}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"there\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n",
        );
        let mut c = SseCopy::new(Kind::OpenAi);
        for chunk in stream.as_bytes().chunks(5) {
            c.feed(chunk);
        }
        assert_eq!(c.answer.text, "Hi there");
        assert_eq!(
            c.answer.tools,
            vec![("run".to_string(), "{\"a\":1}".to_string())]
        );
        assert_eq!(c.answer.stop.as_deref(), Some("stop"));
        assert_eq!(
            (c.answer.tokens_in, c.answer.tokens_out),
            (Some(3), Some(2))
        );
        assert!(c.answer.complete);
    }

    #[test]
    fn errors_in_the_provider_format() {
        let a = error_body(
            Kind::Anthropic,
            "upstream_unreachable",
            "CORTEX proxy could not reach api.anthropic.com",
        );
        assert_eq!(a["type"], "error");
        assert_eq!(a["error"]["type"], "api_error");
        let o = error_body(Kind::OpenAi, "upstream_unreachable", "x");
        assert_eq!(o["error"]["type"], "proxy_error");
        assert_eq!(o["error"]["code"], "upstream_unreachable");
    }

    #[test]
    fn answers_that_were_not_streamed() {
        let a = read_answer(
            Kind::Anthropic,
            &json!({"model": "m", "content": [{"type": "text", "text": "ok"}],
            "stop_reason": "end_turn", "usage": {"input_tokens": 1, "output_tokens": 2}}),
        );
        assert_eq!((a.text.as_str(), a.tokens_out), ("ok", Some(2)));
        let o = read_answer(
            Kind::OpenAi,
            &json!({"model": "m", "choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}]}),
        );
        assert_eq!(o.text, "ok");
        assert_eq!(memory_block("cur sor", "x"), "<cortex_memory source=\"proxy\" app=\"cursor\" note=\"Context from the user's CORTEX memory. Follow LESSONS.\">\nx\n</cortex_memory>");
    }
}
