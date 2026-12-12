//! Client for any endpoint that speaks the `OpenAI` chat-completions format (`POST …/chat/completions`):
//! `OpenAI` itself, gateways, and local servers. Request building and answer parsing are pure and tested
//! against literal JSON. Whether a request leaves the machine follows from the address: only a literal
//! loopback address is local.

use super::pricing::Price;
use super::provider::{
    error_kind, is_loopback, url_host, Caps, HttpRequest, LlmRequest, LlmResponse, Provider,
    ProviderError, Stop, Transport, Usage,
};
use serde_json::{json, Value};
use std::sync::Arc;

/// How the answer format is requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaMode {
    /// `response_format: {type: "json_schema", …}`.
    JsonSchema,
    /// `response_format: {type: "json_object"}`; the schema is written into the system prompt.
    JsonObject,
    /// No `response_format`; schema in the system prompt, answer through the free-text parser.
    Text,
}

/// Settings of the client.
#[derive(Clone)]
pub struct OpenAiConfig {
    /// Name stored in `ai_accounts.provider` (`openai`, or the name the owner gave the endpoint).
    pub name: String,
    /// Base URL up to and including the version segment, e.g. `https://api.openai.com/v1`.
    pub base_url: String,
    /// API key; empty for servers without one.
    pub api_key: String,
    /// Model id, chosen by the owner.
    pub model: String,
    /// How to ask for JSON.
    pub schema_mode: SchemaMode,
    /// Send `max_completion_tokens` instead of `max_tokens` (newer `OpenAI` models).
    pub max_completion_tokens: bool,
    /// Send `store: false` so the provider keeps no copy (06 §6). Off for servers that refuse unknown fields.
    pub store_false: bool,
    /// Price from the price list.
    pub price: Option<Price>,
}

impl std::fmt::Debug for OpenAiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAiConfig")
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl OpenAiConfig {
    /// Defaults: JSON schema, `max_tokens`, `store: false`.
    #[must_use]
    pub fn new(
        name: &str,
        base_url: &str,
        api_key: &str,
        model: &str,
        price: Option<Price>,
    ) -> Self {
        Self {
            name: name.into(),
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            schema_mode: SchemaMode::JsonSchema,
            max_completion_tokens: false,
            store_false: true,
            price,
        }
    }
}

/// The client.
pub struct OpenAiCompatible {
    cfg: OpenAiConfig,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for OpenAiCompatible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAiCompatible")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

/// A schema name the format accepts (letters, digits, `_`, `-`, at most 64).
fn schema_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if s.is_empty() {
        "answer".into()
    } else {
        s
    }
}

impl OpenAiCompatible {
    /// A client that sends through `transport`.
    #[must_use]
    pub fn new(cfg: OpenAiConfig, transport: Arc<dyn Transport>) -> Self {
        Self { cfg, transport }
    }

    /// The HTTP request for a completion.
    #[must_use]
    pub fn build(&self, req: &LlmRequest) -> HttpRequest {
        let mut messages = vec![json!({"role": "system", "content": req.system})];
        messages.extend(
            req.messages
                .iter()
                .map(|m| json!({"role": m.role.as_str(), "content": m.content})),
        );
        let mut body = json!({
            "model": self.cfg.model,
            "messages": messages,
            "temperature": req.temperature,
        });
        let limit = if self.cfg.max_completion_tokens {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        body[limit] = json!(req.max_tokens);
        match (self.cfg.schema_mode, &req.schema) {
            (SchemaMode::JsonSchema, Some(schema)) => {
                body["response_format"] = json!({
                    "type": "json_schema",
                    "json_schema": {"name": schema_name(&req.schema_name), "schema": schema, "strict": false}
                });
            }
            (SchemaMode::JsonObject, _) | (SchemaMode::JsonSchema, None) => {
                body["response_format"] = json!({"type": "json_object"});
            }
            (SchemaMode::Text, _) => {}
        }
        if self.cfg.store_false {
            body["store"] = json!(false);
        }
        let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
        if !self.cfg.api_key.is_empty() {
            headers.push((
                "authorization".to_string(),
                format!("Bearer {}", self.cfg.api_key),
            ));
        }
        HttpRequest {
            url: format!(
                "{}/chat/completions",
                self.cfg.base_url.trim_end_matches('/')
            ),
            headers,
            body: body.to_string().into_bytes(),
        }
    }

    /// Read an answer.
    pub fn parse(
        status: u16,
        retry_after_s: Option<u64>,
        body: &[u8],
    ) -> Result<LlmResponse, ProviderError> {
        if !(200..300).contains(&status) {
            return Err(ProviderError::from_status(
                status,
                retry_after_s,
                &error_kind(body),
            ));
        }
        let v: Value =
            serde_json::from_slice(body).map_err(|e| ProviderError::Malformed(e.to_string()))?;
        let choice = v
            .pointer("/choices/0")
            .ok_or_else(|| ProviderError::Malformed("no choices".into()))?;
        let refused = choice
            .pointer("/message/refusal")
            .is_some_and(|r| !r.is_null());
        let stop = match choice.get("finish_reason").and_then(Value::as_str) {
            _ if refused => Stop::Refusal,
            Some("stop") => Stop::End,
            Some("length") => Stop::MaxTokens,
            Some("content_filter") => Stop::Refusal,
            _ => Stop::Other,
        };
        let text = choice
            .pointer("/message/content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let n = |p: &str| v.pointer(p).and_then(Value::as_u64).unwrap_or(0);
        Ok(LlmResponse {
            text,
            usage: Usage {
                tokens_in: n("/usage/prompt_tokens"),
                tokens_cached: n("/usage/prompt_tokens_details/cached_tokens"),
                tokens_cache_write: 0,
                tokens_out: n("/usage/completion_tokens"),
            },
            model: v
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            stop,
        })
    }
}

impl Provider for OpenAiCompatible {
    fn name(&self) -> &str {
        &self.cfg.name
    }
    fn model(&self) -> &str {
        &self.cfg.model
    }
    fn is_remote(&self) -> bool {
        !is_loopback(&self.cfg.base_url)
    }
    fn host(&self) -> String {
        url_host(&self.cfg.base_url)
    }
    fn price(&self) -> Option<Price> {
        self.cfg.price
    }
    fn caps(&self) -> Caps {
        Caps {
            json_schema: self.cfg.schema_mode == SchemaMode::JsonSchema,
            batch: false,
            prompt_cache: true,
        }
    }
    fn complete(&self, req: &LlmRequest) -> Result<LlmResponse, ProviderError> {
        let r = self
            .transport
            .post(&self.build(req))
            .map_err(ProviderError::Network)?;
        Self::parse(r.status, r.retry_after_s, &r.body)
    }
}

#[cfg(test)]
mod tests {
    use super::super::provider::{test_request, CannedTransport};
    use super::*;

    fn client(cfg: OpenAiConfig) -> OpenAiCompatible {
        OpenAiCompatible::new(cfg, Arc::new(CannedTransport::new(200, "{}")))
    }

    #[test]
    fn request_matches_the_chat_completions_format() {
        let schema =
            json!({"type": "object", "required": ["a"], "properties": {"a": {"type": "integer"}}});
        let c = client(OpenAiConfig::new(
            "openai",
            "https://api.openai.com/v1/",
            "TEST-KEY-NOT-REAL",
            "test-model",
            None,
        ));
        let h = c.build(&test_request(Some(schema.clone())));
        assert_eq!(h.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(h.header("authorization"), Some("Bearer TEST-KEY-NOT-REAL"));
        let want = json!({
            "model": "test-model",
            "messages": [
                {"role": "system", "content": "SYSTEM PROMPT"},
                {"role": "user", "content": "<records>\n<r id=\"r1\">hello</r>\n</records>"},
                {"role": "assistant", "content": "{bad"},
                {"role": "user", "content": "Return the corrected JSON only."}
            ],
            "temperature": 0.0,
            "max_tokens": 900,
            "response_format": {"type": "json_schema",
                "json_schema": {"name": "lesson_v2", "schema": schema, "strict": false}},
            "store": false
        });
        assert_eq!(h.json().unwrap(), want);
        assert!(c.is_remote() && c.caps().json_schema);
        assert!(!format!("{c:?}").contains("TEST-KEY-NOT-REAL"));
    }

    #[test]
    fn local_server_without_key_and_other_modes() {
        let mut cfg = OpenAiConfig::new(
            "lmstudio",
            "http://127.0.0.1:1234/v1",
            "",
            "local-model",
            None,
        );
        cfg.schema_mode = SchemaMode::Text;
        cfg.max_completion_tokens = true;
        cfg.store_false = false;
        let c = client(cfg.clone());
        let h = c.build(&test_request(Some(json!({"type": "object"}))));
        assert_eq!(h.header("authorization"), None);
        let b = h.json().unwrap();
        assert!(b.get("response_format").is_none() && b.get("store").is_none());
        assert_eq!(b["max_completion_tokens"], json!(900));
        assert!(b.get("max_tokens").is_none());
        assert!(!c.is_remote() && !c.caps().json_schema);
        assert_eq!((c.name(), c.host().as_str()), ("lmstudio", "127.0.0.1"));
        cfg.schema_mode = SchemaMode::JsonObject;
        let b = client(cfg)
            .build(&test_request(Some(json!({}))))
            .json()
            .unwrap();
        assert_eq!(b["response_format"], json!({"type": "json_object"}));
    }

    #[test]
    fn answer_usage_and_errors_are_read() {
        let body = r#"{
          "id": "chatcmpl-1", "object": "chat.completion", "model": "test-model-0001",
          "choices": [{"index": 0, "finish_reason": "stop",
                       "message": {"role": "assistant", "content": "{\"a\": 1}", "refusal": null}}],
          "usage": {"prompt_tokens": 500, "completion_tokens": 12, "total_tokens": 512,
                    "prompt_tokens_details": {"cached_tokens": 384}}
        }"#;
        let r = OpenAiCompatible::parse(200, None, body.as_bytes()).unwrap();
        assert_eq!(
            (r.text.as_str(), r.model.as_str(), r.stop),
            ("{\"a\": 1}", "test-model-0001", Stop::End)
        );
        assert_eq!(
            r.usage,
            Usage {
                tokens_in: 500,
                tokens_cached: 384,
                tokens_cache_write: 0,
                tokens_out: 12
            }
        );
        let cut = r#"{"choices":[{"finish_reason":"length","message":{"content":"{"}}]}"#;
        assert_eq!(
            OpenAiCompatible::parse(200, None, cut.as_bytes())
                .unwrap()
                .stop,
            Stop::MaxTokens
        );
        let refused =
            r#"{"choices":[{"finish_reason":"stop","message":{"content":null,"refusal":"no"}}]}"#;
        assert_eq!(
            OpenAiCompatible::parse(200, None, refused.as_bytes())
                .unwrap()
                .stop,
            Stop::Refusal
        );
        let rate = r#"{"error":{"message":"Rate limit reached","type":"requests","code":"rate_limit_exceeded"}}"#;
        assert_eq!(
            OpenAiCompatible::parse(429, Some(3), rate.as_bytes()),
            Err(ProviderError::Busy {
                status: 429,
                retry_after_s: Some(3)
            })
        );
        let bad = r#"{"error":{"message":"echo","type":"invalid_request_error"}}"#;
        assert_eq!(
            OpenAiCompatible::parse(400, None, bad.as_bytes())
                .unwrap_err()
                .to_string(),
            "HTTP 400: invalid_request_error"
        );
        assert!(matches!(
            OpenAiCompatible::parse(200, None, b"{}"),
            Err(ProviderError::Malformed(_))
        ));
    }
}
