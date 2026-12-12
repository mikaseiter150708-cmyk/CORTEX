//! One interface for chat/JSON completions (05 §2.3). Real clients build an HTTP request and parse the
//! answer; the bytes travel through a [`Transport`], so tests can feed literal JSON and never touch the
//! network. [`FakeProvider`] is the scripted stand-in for the steps and for the tests of the call
//! wrapper: it records what it was asked and how often.
//!
//! An [`LlmRequest`] carries a private pass that only the send gate hands out (`llm::call`); no code
//! outside this module tree can build one, so nothing reaches a provider around the gate.

use super::pricing::Price;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Mutex;

/// Who speaks in a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Our side.
    User,
    /// The model (only used to replay an invalid answer before the repair message, §3.4).
    Assistant,
}

impl Role {
    /// Wire spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Speaker.
    pub role: Role,
    /// Text.
    pub content: String,
}

/// Proof that a request went through the send gate. Private on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Passed(());

/// A completion request, already past the gate.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmRequest {
    /// System prompt: static per step, first in the request so provider caching applies.
    pub system: String,
    /// Turns; the first is the payload with `<context>`, `<records>` and `<task>`.
    pub messages: Vec<Message>,
    /// Output limit.
    pub max_tokens: u32,
    /// 0 for extraction, 0.3 for note prose (05 §0.3). Providers that no longer accept sampling
    /// parameters ignore it.
    pub temperature: f64,
    /// JSON schema of the answer.
    pub schema: Option<Value>,
    /// Name of the schema (`lesson.v2`), for providers that want one.
    pub schema_name: String,
    pass: Passed,
}

impl LlmRequest {
    /// Only the gate builds requests.
    pub(crate) fn passed(
        system: String,
        messages: Vec<Message>,
        max_tokens: u32,
        temperature: f64,
        schema: Option<Value>,
        schema_name: &str,
    ) -> Self {
        Self {
            system,
            messages,
            max_tokens,
            temperature,
            schema,
            schema_name: schema_name.to_string(),
            pass: Passed(()),
        }
    }

    /// Everything that leaves, as one text (system prompt and all turns), for checks and hashing.
    #[must_use]
    pub fn outgoing_text(&self) -> String {
        let mut s = self.system.clone();
        for m in &self.messages {
            s.push('\n');
            s.push_str(&m.content);
        }
        s
    }
}

/// Token counts of one call. `tokens_in` counts every prompt token that was read (at the full or the
/// cached price) and includes `tokens_cached`; tokens written to a provider cache are counted apart in
/// `tokens_cache_write`, so the cost formula of 05 §2.6 applies as written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Usage {
    /// Prompt tokens read, cached ones included.
    pub tokens_in: u64,
    /// Of those, served from the provider's cache.
    pub tokens_cached: u64,
    /// Prompt tokens written to the provider's cache.
    pub tokens_cache_write: u64,
    /// Output tokens.
    pub tokens_out: u64,
}

impl Usage {
    /// Add another call.
    pub fn add(&mut self, o: &Self) {
        self.tokens_in += o.tokens_in;
        self.tokens_cached += o.tokens_cached;
        self.tokens_cache_write += o.tokens_cache_write;
        self.tokens_out += o.tokens_out;
    }

    /// All tokens that count against a quota.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.tokens_in + self.tokens_cache_write + self.tokens_out
    }
}

/// Why the model stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Finished.
    End,
    /// Hit the output limit; the answer is cut off.
    MaxTokens,
    /// The provider declined to answer.
    Refusal,
    /// Anything else.
    Other,
}

/// A completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmResponse {
    /// The answer text (JSON, possibly wrapped in prose when the provider has no schema support).
    pub text: String,
    /// Tokens.
    pub usage: Usage,
    /// The model that answered, as the provider reports it.
    pub model: String,
    /// Stop reason.
    pub stop: Stop,
}

/// What a provider can go wrong with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// 429, 503, 529: wait and try again (own backoff, not a rung of the retry ladder).
    #[error("rate limited or overloaded (HTTP {status})")]
    Busy {
        /// HTTP status.
        status: u16,
        /// `retry-after` in seconds, when the provider sent it.
        retry_after_s: Option<u64>,
    },
    /// No connection, timeout.
    #[error("network: {0}")]
    Network(String),
    /// The key was refused (401, 403).
    #[error("the provider refused the credentials (HTTP {0})")]
    Auth(u16),
    /// Another HTTP error; the provider's error type, never its message text.
    #[error("HTTP {status}: {kind}")]
    Http {
        /// HTTP status.
        status: u16,
        /// Error type as the provider names it (`invalid_request_error`).
        kind: String,
    },
    /// The answer could not be read.
    #[error("unreadable answer: {0}")]
    Malformed(String),
}

impl ProviderError {
    /// Worth waiting and sending the same request again?
    #[must_use]
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::Busy { .. } | Self::Network(_))
    }

    /// From an HTTP status that is not 2xx.
    #[must_use]
    pub fn from_status(status: u16, retry_after_s: Option<u64>, kind: &str) -> Self {
        match status {
            429 | 503 | 529 => Self::Busy {
                status,
                retry_after_s,
            },
            401 | 403 => Self::Auth(status),
            _ => Self::Http {
                status,
                kind: kind.to_string(),
            },
        }
    }
}

/// What a provider supports (05 §2.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Caps {
    /// Takes a JSON schema for the answer. Without it the schema is written into the system prompt and
    /// the answer goes through the free-text parser.
    pub json_schema: bool,
    /// Has an asynchronous batch API with a discount.
    pub batch: bool,
    /// Caches a repeated prompt prefix.
    pub prompt_cache: bool,
}

/// A language model behind one interface.
pub trait Provider: Send + Sync {
    /// Provider name as stored in `ai_accounts.provider` (`anthropic`, `openai`, `ollama`, …).
    fn name(&self) -> &str;
    /// Model id.
    fn model(&self) -> &str;
    /// Does a request leave this machine? Only a loopback address counts as local (06 §6).
    fn is_remote(&self) -> bool;
    /// Host the request goes to, for the egress log.
    fn host(&self) -> String;
    /// Price per token, from the price list. `None`: unknown, a metered account will not send.
    fn price(&self) -> Option<Price>;
    /// Capabilities.
    fn caps(&self) -> Caps;
    /// Run one completion.
    fn complete(&self, req: &LlmRequest) -> Result<LlmResponse, ProviderError>;
}

/// An HTTP request as a client built it.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// Full URL.
    pub url: String,
    /// Headers (may hold the key: never logged, never printed).
    pub headers: Vec<(String, String)>,
    /// JSON body.
    pub body: Vec<u8>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("url", &self.url)
            .field("headers", &self.headers.len())
            .field("bytes", &self.body.len())
            .finish()
    }
}

impl HttpRequest {
    /// Header value by name (case-insensitive).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The body as JSON.
    pub fn json(&self) -> Result<Value, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }
}

/// An HTTP answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// Status.
    pub status: u16,
    /// `retry-after` header in seconds, if present.
    pub retry_after_s: Option<u64>,
    /// Body.
    pub body: Vec<u8>,
}

/// Carries requests. The real one is [`UreqTransport`]; tests use their own.
pub trait Transport: Send + Sync {
    /// POST the request, return status and body whatever the status is.
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse, String>;
}

/// Real network over `ureq`: 10 minutes timeout (long completions), answers capped at 8 MiB.
#[derive(Debug, Clone, Copy)]
pub struct UreqTransport {
    /// Timeout of one request in seconds.
    pub timeout_s: u64,
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self { timeout_s: 600 }
    }
}

const MAX_BODY: u64 = 8 * 1024 * 1024;

impl Transport for UreqTransport {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        use std::io::Read;
        let mut r = ureq::post(&req.url).timeout(std::time::Duration::from_secs(self.timeout_s));
        for (k, v) in &req.headers {
            r = r.set(k, v);
        }
        let resp = match r.send_bytes(&req.body) {
            Ok(resp) | Err(ureq::Error::Status(_, resp)) => resp,
            // the transport error text can hold the URL but never the key or the body
            Err(e) => return Err(e.kind().to_string()),
        };
        let status = resp.status();
        let retry_after_s = resp
            .header("retry-after")
            .and_then(|v| v.trim().parse().ok());
        let mut body = Vec::new();
        resp.into_reader()
            .take(MAX_BODY + 1)
            .read_to_end(&mut body)
            .map_err(|e| e.kind().to_string())?;
        if u64::try_from(body.len()).unwrap_or(u64::MAX) > MAX_BODY {
            return Err("answer larger than 8 MiB".into());
        }
        Ok(HttpResponse {
            status,
            retry_after_s,
            body,
        })
    }
}

/// Is this URL on the machine itself? Only the literal loopback addresses count (06 §6: Ollama is local
/// only on `127.0.0.1` / `::1`); a name like `localhost` can be pointed elsewhere and does not.
#[must_use]
pub fn is_loopback(url: &str) -> bool {
    matches!(url_host(url).as_str(), "127.0.0.1" | "[::1]" | "::1")
}

/// Host part of a URL (no scheme, port, path or credentials); empty when there is none.
#[must_use]
pub fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if let Some(end) = hostport.find(']') {
        return hostport[..=end].to_string();
    }
    hostport.split(':').next().unwrap_or("").to_lowercase()
}

/// The provider's error type from an error body (`{"error": {"type": …}}` or `{"error": "…"}`), never
/// the message, which can echo parts of the request.
#[must_use]
pub fn error_kind(body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    v.pointer("/error/type")
        .or_else(|| v.pointer("/error/code"))
        .and_then(Value::as_str)
        .unwrap_or("error")
        .to_string()
}

/// One call the fake saw.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenCall {
    /// The request as it would have left.
    pub request: LlmRequest,
}

/// A scripted provider: answers come from a queue, every request is kept. It never touches a network.
pub struct FakeProvider {
    name: String,
    model: String,
    remote: bool,
    price: Option<Price>,
    caps: Caps,
    script: Mutex<VecDeque<Result<LlmResponse, ProviderError>>>,
    seen: Mutex<Vec<SeenCall>>,
}

impl std::fmt::Debug for FakeProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeProvider")
            .field("name", &self.name)
            .field("model", &self.model)
            .field("remote", &self.remote)
            .field("calls", &self.calls())
            .finish_non_exhaustive()
    }
}

impl FakeProvider {
    /// A remote provider with schema support and prompt caching, no price yet.
    #[must_use]
    pub fn remote(name: &str, model: &str) -> Self {
        Self {
            name: name.into(),
            model: model.into(),
            remote: true,
            price: None,
            caps: Caps {
                json_schema: true,
                batch: true,
                prompt_cache: true,
            },
            script: Mutex::new(VecDeque::new()),
            seen: Mutex::new(Vec::new()),
        }
    }

    /// A provider on this machine (free).
    #[must_use]
    pub fn local(name: &str, model: &str) -> Self {
        Self {
            remote: false,
            price: Some(Price::FREE),
            caps: Caps {
                json_schema: true,
                batch: false,
                prompt_cache: false,
            },
            ..Self::remote(name, model)
        }
    }

    /// Set the price per token.
    #[must_use]
    pub fn with_price(mut self, price: Price) -> Self {
        self.price = Some(price);
        self
    }

    /// Set the capabilities.
    #[must_use]
    pub fn with_caps(mut self, caps: Caps) -> Self {
        self.caps = caps;
        self
    }

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Queue an answer text with the given usage.
    pub fn push_text(&self, text: &str, tokens_in: u64, tokens_out: u64) {
        let model = self.model.clone();
        Self::lock(&self.script).push_back(Ok(LlmResponse {
            text: text.to_string(),
            usage: Usage {
                tokens_in,
                tokens_out,
                ..Usage::default()
            },
            model,
            stop: Stop::End,
        }));
    }

    /// Queue a complete response.
    pub fn push(&self, r: Result<LlmResponse, ProviderError>) {
        Self::lock(&self.script).push_back(r);
    }

    /// How often it was called.
    #[must_use]
    pub fn calls(&self) -> usize {
        Self::lock(&self.seen).len()
    }

    /// Everything it was asked, in order.
    #[must_use]
    pub fn seen(&self) -> Vec<SeenCall> {
        Self::lock(&self.seen).clone()
    }

    /// All text that reached it, joined (to assert that something never did).
    #[must_use]
    pub fn seen_text(&self) -> String {
        Self::lock(&self.seen)
            .iter()
            .map(|c| c.request.outgoing_text())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Provider for FakeProvider {
    fn name(&self) -> &str {
        &self.name
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn is_remote(&self) -> bool {
        self.remote
    }
    fn host(&self) -> String {
        if self.remote {
            "fake.invalid".into()
        } else {
            "127.0.0.1".into()
        }
    }
    fn price(&self) -> Option<Price> {
        self.price
    }
    fn caps(&self) -> Caps {
        self.caps
    }
    fn complete(&self, req: &LlmRequest) -> Result<LlmResponse, ProviderError> {
        Self::lock(&self.seen).push(SeenCall {
            request: req.clone(),
        });
        Self::lock(&self.script)
            .pop_front()
            .unwrap_or_else(|| Err(ProviderError::Malformed("fake: script is empty".into())))
    }
}

/// A request for the unit tests of the real clients (inside the crate only).
#[cfg(test)]
pub(crate) fn test_request(schema: Option<Value>) -> LlmRequest {
    LlmRequest::passed(
        "SYSTEM PROMPT".into(),
        vec![
            Message {
                role: Role::User,
                content: "<records>\n<r id=\"r1\">hello</r>\n</records>".into(),
            },
            Message {
                role: Role::Assistant,
                content: "{bad".into(),
            },
            Message {
                role: Role::User,
                content: "Return the corrected JSON only.".into(),
            },
        ],
        900,
        0.0,
        schema,
        "lesson.v2",
    )
}

/// A transport that answers with a fixed response and keeps the request (unit tests of the clients).
#[cfg(test)]
pub(crate) struct CannedTransport {
    pub(crate) response: HttpResponse,
    pub(crate) seen: Mutex<Vec<HttpRequest>>,
}

#[cfg(test)]
impl CannedTransport {
    pub(crate) fn new(status: u16, body: &str) -> Self {
        Self {
            response: HttpResponse {
                status,
                retry_after_s: None,
                body: body.as_bytes().to_vec(),
            },
            seen: Mutex::new(Vec::new()),
        }
    }
}

#[cfg(test)]
impl Transport for CannedTransport {
    fn post(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        self.seen.lock().unwrap().push(req.clone());
        Ok(self.response.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_is_only_the_literal_addresses() {
        let table = [
            ("http://127.0.0.1:11434", true),
            ("http://127.0.0.1:11434/api/chat", true),
            ("http://[::1]:11434/api/chat", true),
            ("http://localhost:11434", false),
            ("http://127.0.0.1.example.com/", false),
            ("https://api.anthropic.com/v1/messages", false),
            ("http://user:pw@127.0.0.1:1/", true),
            ("http://127.0.0.1@evil.example/", false),
            ("http://192.168.1.20:11434", false),
            ("", false),
        ];
        for (url, want) in table {
            assert_eq!(is_loopback(url), want, "{url}");
        }
        assert_eq!(
            url_host("https://API.Example.com:8443/v1?x=1"),
            "api.example.com"
        );
    }

    #[test]
    fn statuses_map_to_errors() {
        assert!(ProviderError::from_status(429, Some(7), "rate_limit_error").is_transient());
        assert!(ProviderError::from_status(529, None, "overloaded_error").is_transient());
        assert!(ProviderError::from_status(503, None, "x").is_transient());
        assert_eq!(
            ProviderError::from_status(401, None, "x"),
            ProviderError::Auth(401)
        );
        let e = ProviderError::from_status(400, None, "invalid_request_error");
        assert!(!e.is_transient());
        assert_eq!(e.to_string(), "HTTP 400: invalid_request_error");
        assert_eq!(
            error_kind(
                br#"{"type":"error","error":{"type":"overloaded_error","message":"secret text"}}"#
            ),
            "overloaded_error"
        );
        assert_eq!(error_kind(b"<html>"), "error");
    }

    #[test]
    fn fake_records_calls_and_plays_its_script() {
        let f = FakeProvider::remote("anthropic", "m");
        assert_eq!(f.calls(), 0);
        f.push_text("{}", 10, 2);
        let r = f.complete(&test_request(None)).unwrap();
        assert_eq!(
            (r.text.as_str(), r.usage.tokens_in, r.usage.tokens_out),
            ("{}", 10, 2)
        );
        assert!(f.complete(&test_request(None)).is_err());
        assert_eq!(f.calls(), 2);
        assert!(f.seen_text().contains("SYSTEM PROMPT"));
        // keys never show up in debug output
        let h = HttpRequest {
            url: "https://x.invalid".into(),
            headers: vec![("x-api-key".into(), "KEY-VALUE".into())],
            body: b"BODY".to_vec(),
        };
        let d = format!("{h:?}");
        assert!(!d.contains("KEY-VALUE") && !d.contains("BODY"));
    }
}
