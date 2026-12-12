//! Client for the Anthropic Messages API (`POST /v1/messages`), written against the HTTP interface:
//! [`Anthropic::build`] makes the request, [`Anthropic::parse`] reads the answer. Both are pure and
//! tested against literal JSON; the bytes only move through the [`Transport`] handed in.
//!
//! * The static system prompt is one block with a cache marker, in front of the varying records, so the
//!   provider's prompt cache applies (05 §2.3).
//! * The answer schema goes out as `output_config.format`; keywords the API does not take (numeric,
//!   length and array bounds) are removed from the copy that is sent and checked here after the answer.
//! * No sampling parameters: the current API version refuses `temperature`, so the request has none.
//! * The key is passed in by the caller (it lives in the keychain); it is never read from the
//!   environment, logged or printed.

use super::pricing::Price;
use super::provider::{
    error_kind, url_host, Caps, HttpRequest, LlmRequest, LlmResponse, Provider, ProviderError,
    Stop, Transport, Usage,
};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// API version sent with every request.
pub const API_VERSION: &str = "2026-10-21";
/// Default endpoint.
pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

/// Settings of the client.
#[derive(Clone)]
pub struct AnthropicConfig {
    /// API key.
    pub api_key: String,
    /// Model id, chosen by the owner in the settings.
    pub model: String,
    /// Endpoint without path.
    pub base_url: String,
    /// `output_config.effort`, when the owner set one (`low` … `max`); `None` leaves the model's default.
    pub effort: Option<String>,
    /// Let the provider route a declined request to another of its models. Off: the owner chose this
    /// model, and the budget guard prices by it.
    pub refusal_fallback: bool,
    /// Price from the price list.
    pub price: Option<Price>,
}

impl std::fmt::Debug for AnthropicConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnthropicConfig")
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl AnthropicConfig {
    /// Defaults for a key and a model.
    #[must_use]
    pub fn new(api_key: &str, model: &str, price: Option<Price>) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            base_url: DEFAULT_BASE_URL.into(),
            effort: None,
            refusal_fallback: false,
            price,
        }
    }
}

/// The client.
pub struct Anthropic {
    cfg: AnthropicConfig,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for Anthropic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Anthropic")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

const DROPPED: [&str; 13] = [
    "$id",
    "$schema",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "uniqueItems",
    "pattern",
];

/// The copy of a schema that is sent: without the keywords the API refuses, `oneOf` as `anyOf`, and
/// `additionalProperties: false` on every object. The full schema is still checked locally.
#[must_use]
pub fn wire_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                if DROPPED.contains(&k.as_str()) {
                    continue;
                }
                let key = if k == "oneOf" { "anyOf" } else { k.as_str() };
                let val = match k.as_str() {
                    // names in here are property names, not keywords
                    "properties" | "$defs" | "definitions" => match v {
                        Value::Object(props) => Value::Object(
                            props
                                .iter()
                                .map(|(n, s)| (n.clone(), wire_schema(s)))
                                .collect(),
                        ),
                        other => other.clone(),
                    },
                    "enum" | "const" | "required" | "default" => v.clone(),
                    _ => wire_schema(v),
                };
                out.insert(key.to_string(), val);
            }
            if out.contains_key("properties") || out.get("type") == Some(&json!("object")) {
                out.insert("additionalProperties".into(), Value::Bool(false));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(wire_schema).collect()),
        other => other.clone(),
    }
}

impl Anthropic {
    /// A client that sends through `transport`.
    #[must_use]
    pub fn new(cfg: AnthropicConfig, transport: Arc<dyn Transport>) -> Self {
        Self { cfg, transport }
    }

    /// The HTTP request for a completion.
    #[must_use]
    pub fn build(&self, req: &LlmRequest) -> HttpRequest {
        let mut body = json!({
            "model": self.cfg.model,
            "max_tokens": req.max_tokens,
            "system": [{
                "type": "text",
                "text": req.system,
                "cache_control": {"type": "ephemeral"}
            }],
            "messages": req.messages.iter()
                .map(|m| json!({"role": m.role.as_str(), "content": m.content}))
                .collect::<Vec<_>>(),
        });
        let mut output = Map::new();
        if let Some(schema) = &req.schema {
            output.insert(
                "format".into(),
                json!({"type": "json_schema", "schema": wire_schema(schema)}),
            );
        }
        if let Some(effort) = &self.cfg.effort {
            output.insert("effort".into(), json!(effort));
        }
        if !output.is_empty() {
            body["output_config"] = Value::Object(output);
        }
        let mut headers = vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("x-api-key".to_string(), self.cfg.api_key.clone()),
            ("anthropic-version".to_string(), API_VERSION.to_string()),
        ];
        if self.cfg.refusal_fallback {
            body["fallbacks"] = json!("default");
            headers.push((
                "anthropic-beta".to_string(),
                "server-side-fallback-2026-07-01".to_string(),
            ));
        }
        HttpRequest {
            url: format!("{}/v1/messages", self.cfg.base_url.trim_end_matches('/')),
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
        let stop = match v.get("stop_reason").and_then(Value::as_str) {
            Some("end_turn" | "stop_sequence") => Stop::End,
            Some("max_tokens") => Stop::MaxTokens,
            Some("refusal") => Stop::Refusal,
            _ => Stop::Other,
        };
        let blocks = v
            .get("content")
            .and_then(Value::as_array)
            .ok_or_else(|| ProviderError::Malformed("no content".into()))?;
        // thinking and other block types are skipped; only text is the answer
        let text: String = blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect();
        let n = |k: &str| {
            v.pointer(&format!("/usage/{k}"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let cached = n("cache_read_input_tokens");
        Ok(LlmResponse {
            text,
            usage: Usage {
                tokens_in: n("input_tokens") + cached,
                tokens_cached: cached,
                tokens_cache_write: n("cache_creation_input_tokens"),
                tokens_out: n("output_tokens"),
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

impl Provider for Anthropic {
    fn name(&self) -> &'static str {
        "anthropic"
    }
    fn model(&self) -> &str {
        &self.cfg.model
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn host(&self) -> String {
        url_host(&self.cfg.base_url)
    }
    fn price(&self) -> Option<Price> {
        self.cfg.price
    }
    fn caps(&self) -> Caps {
        Caps {
            json_schema: true,
            batch: true,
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

    fn client(t: Arc<dyn Transport>) -> Anthropic {
        Anthropic::new(
            AnthropicConfig::new("TEST-KEY-NOT-REAL", "claude-opus-5-5", None),
            t,
        )
    }

    #[test]
    fn request_matches_the_messages_api() {
        let schema = json!({
            "$id": "cortex/x.v1", "type": "object", "required": ["items"],
            "properties": {"items": {"type": "array", "maxItems": 3, "items": {
                "type": "object", "required": ["r", "conf"],
                "properties": {
                    "r": {"type": "string", "pattern": "^r[0-9]+$"},
                    "conf": {"type": "number", "minimum": 0, "maximum": 1},
                    "pattern": {"oneOf": [{"type": "string", "maxLength": 9}, {"type": "null"}]}
                }}}}
        });
        let c = client(Arc::new(CannedTransport::new(200, "{}")));
        let h = c.build(&test_request(Some(schema)));
        assert_eq!(h.url, "https://api.anthropic.com/v1/messages");
        assert_eq!(h.header("x-api-key"), Some("TEST-KEY-NOT-REAL"));
        assert_eq!(h.header("anthropic-version"), Some("2026-10-21"));
        assert_eq!(h.header("content-type"), Some("application/json"));
        assert_eq!(h.header("anthropic-beta"), None);
        let want = json!({
            "model": "claude-opus-5-5",
            "max_tokens": 900,
            "system": [{"type": "text", "text": "SYSTEM PROMPT", "cache_control": {"type": "ephemeral"}}],
            "messages": [
                {"role": "user", "content": "<records>\n<r id=\"r1\">hello</r>\n</records>"},
                {"role": "assistant", "content": "{bad"},
                {"role": "user", "content": "Return the corrected JSON only."}
            ],
            "output_config": {"format": {"type": "json_schema", "schema": {
                "type": "object", "required": ["items"], "additionalProperties": false,
                "properties": {"items": {"type": "array", "items": {
                    "type": "object", "required": ["r", "conf"], "additionalProperties": false,
                    "properties": {
                        "r": {"type": "string"},
                        "conf": {"type": "number"},
                        "pattern": {"anyOf": [{"type": "string"}, {"type": "null"}]}
                    }}}}
            }}}
        });
        assert_eq!(h.json().unwrap(), want);
        // no sampling parameter, no schema: no output_config at all
        let plain = c.build(&test_request(None)).json().unwrap();
        assert!(plain.get("temperature").is_none() && plain.get("output_config").is_none());
    }

    #[test]
    fn effort_and_fallback_are_opt_in() {
        let mut cfg = AnthropicConfig::new("TEST-KEY-NOT-REAL", "claude-opus-5-5", None);
        cfg.effort = Some("low".into());
        cfg.refusal_fallback = true;
        cfg.base_url = "https://gateway.example.test/".into();
        let c = Anthropic::new(cfg, Arc::new(CannedTransport::new(200, "{}")));
        let h = c.build(&test_request(None));
        assert_eq!(h.url, "https://gateway.example.test/v1/messages");
        assert_eq!(
            h.header("anthropic-beta"),
            Some("server-side-fallback-2026-07-01")
        );
        let b = h.json().unwrap();
        assert_eq!(b["output_config"], json!({"effort": "low"}));
        assert_eq!(b["fallbacks"], json!("default"));
        assert_eq!(c.host(), "gateway.example.test");
        assert!(!format!("{c:?}").contains("TEST-KEY-NOT-REAL"));
    }

    #[test]
    fn answer_and_usage_are_read() {
        let body = r#"{
          "id": "msg_01", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
          "content": [
            {"type": "thinking", "thinking": "", "signature": "sig"},
            {"type": "text", "text": "{\"items\":"},
            {"type": "text", "text": "[]}"}
          ],
          "stop_reason": "end_turn",
          "usage": {"input_tokens": 120, "cache_creation_input_tokens": 2000,
                    "cache_read_input_tokens": 1800, "output_tokens": 34}
        }"#;
        let r = Anthropic::parse(200, None, body.as_bytes()).unwrap();
        assert_eq!(r.text, "{\"items\":[]}");
        assert_eq!(r.model, "claude-opus-5-5");
        assert_eq!(r.stop, Stop::End);
        assert_eq!(
            r.usage,
            Usage {
                tokens_in: 1920,
                tokens_cached: 1800,
                tokens_cache_write: 2000,
                tokens_out: 34
            }
        );
        let cut = r#"{"content":[{"type":"text","text":"{\"a\":"}],"stop_reason":"max_tokens","usage":{}}"#;
        assert_eq!(
            Anthropic::parse(200, None, cut.as_bytes()).unwrap().stop,
            Stop::MaxTokens
        );
        let refused = r#"{"content":[],"stop_reason":"refusal","stop_details":{"type":"refusal","category":null},"usage":{"input_tokens":5,"output_tokens":0}}"#;
        let r = Anthropic::parse(200, None, refused.as_bytes()).unwrap();
        assert_eq!((r.stop, r.text.as_str()), (Stop::Refusal, ""));
    }

    #[test]
    fn errors_are_typed_and_carry_no_message_text() {
        let over = r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        assert_eq!(
            Anthropic::parse(529, None, over.as_bytes()),
            Err(ProviderError::Busy {
                status: 529,
                retry_after_s: None
            })
        );
        let rate = r#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#;
        assert_eq!(
            Anthropic::parse(429, Some(12), rate.as_bytes()),
            Err(ProviderError::Busy {
                status: 429,
                retry_after_s: Some(12)
            })
        );
        let bad = r#"{"type":"error","error":{"type":"invalid_request_error","message":"messages: echo of the prompt"}}"#;
        let e = Anthropic::parse(400, None, bad.as_bytes()).unwrap_err();
        assert_eq!(e.to_string(), "HTTP 400: invalid_request_error");
        assert_eq!(
            Anthropic::parse(401, None, b"{}"),
            Err(ProviderError::Auth(401))
        );
        assert!(matches!(
            Anthropic::parse(200, None, b"not json"),
            Err(ProviderError::Malformed(_))
        ));
        assert!(matches!(
            Anthropic::parse(200, None, b"{}"),
            Err(ProviderError::Malformed(_))
        ));
    }

    #[test]
    fn complete_goes_through_the_transport_only() {
        let body = r#"{"model":"claude-opus-5-5","content":[{"type":"text","text":"{}"}],"stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":1}}"#;
        let t = Arc::new(CannedTransport::new(200, body));
        let c = client(t.clone());
        let r = c.complete(&test_request(None)).unwrap();
        assert_eq!(r.text, "{}");
        assert_eq!(t.seen.lock().unwrap().len(), 1);
        assert!(c.is_remote());
        assert_eq!(c.name(), "anthropic");
    }
}
