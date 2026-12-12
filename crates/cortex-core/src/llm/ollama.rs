//! Client for Ollama (`POST /api/chat`), the local mode of 05 §2.4. Structured output goes through
//! `format: <JSON schema>`, with `options: {temperature, num_ctx}`. Ollama counts as local only on a
//! literal loopback address (06 §6); pointed anywhere else it is a remote provider like any other.
//!
//! Also here, as pure functions: reading the model list of `GET /api/tags` and the default models by
//! installed memory. Not here: the 30-second benchmark, and pausing on battery or CPU load — they belong
//! to the job runner.

use super::pricing::Price;
use super::provider::{
    is_loopback, url_host, Caps, HttpRequest, LlmRequest, LlmResponse, Provider, ProviderError,
    Stop, Transport, Usage,
};
use serde_json::{json, Value};
use std::sync::Arc;

/// Where Ollama listens by default.
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";

/// Settings of the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OllamaConfig {
    /// Base URL without path.
    pub base_url: String,
    /// Model tag (`llama3.1:8b`).
    pub model: String,
    /// Context window sent as `options.num_ctx`.
    pub num_ctx: u32,
}

impl OllamaConfig {
    /// The default address with the context size that fits the model.
    #[must_use]
    pub fn new(model: &str) -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.into(),
            model: model.into(),
            num_ctx: num_ctx_for(model),
        }
    }
}

/// `num_ctx` by model size (§2.4): 8192, for 14b and 32b models 16384.
#[must_use]
pub fn num_ctx_for(model: &str) -> u32 {
    if model.ends_with(":14b") || model.ends_with(":32b") {
        16384
    } else {
        8192
    }
}

/// Default models by installed memory in bytes (§2.4): `(tier_extract, tier_light)`. Sizes between the
/// steps of the table take the smaller step.
#[must_use]
pub fn default_models(mem_bytes: u64) -> (&'static str, &'static str) {
    const GB: u64 = 1024 * 1024 * 1024;
    if mem_bytes >= 48 * GB {
        ("qwen2.5:32b", "llama3.1:8b")
    } else if mem_bytes >= 24 * GB {
        ("qwen2.5:14b", "llama3.1:8b")
    } else {
        ("llama3.1:8b", "llama3.1:8b")
    }
}

/// Model tags from the body of `GET /api/tags`.
pub fn parse_tags(body: &[u8]) -> Result<Vec<String>, ProviderError> {
    let v: Value =
        serde_json::from_slice(body).map_err(|e| ProviderError::Malformed(e.to_string()))?;
    let models = v
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| ProviderError::Malformed("no models".into()))?;
    Ok(models
        .iter()
        .filter_map(|m| m.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect())
}

/// The client.
pub struct Ollama {
    cfg: OllamaConfig,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for Ollama {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ollama")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl Ollama {
    /// A client that sends through `transport`.
    #[must_use]
    pub fn new(cfg: OllamaConfig, transport: Arc<dyn Transport>) -> Self {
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
        let body = json!({
            "model": self.cfg.model,
            "messages": messages,
            "stream": false,
            "format": req.schema.clone().unwrap_or_else(|| json!("json")),
            "options": {
                "temperature": req.temperature,
                "num_ctx": self.cfg.num_ctx,
                "num_predict": req.max_tokens
            }
        });
        HttpRequest {
            url: format!("{}/api/chat", self.cfg.base_url.trim_end_matches('/')),
            headers: vec![("content-type".to_string(), "application/json".to_string())],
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
            // Ollama answers {"error": "<text>"}; the text is not passed on
            return Err(ProviderError::from_status(
                status,
                retry_after_s,
                "ollama_error",
            ));
        }
        let v: Value =
            serde_json::from_slice(body).map_err(|e| ProviderError::Malformed(e.to_string()))?;
        let text = v
            .pointer("/message/content")
            .and_then(Value::as_str)
            .ok_or_else(|| ProviderError::Malformed("no message".into()))?
            .to_string();
        let stop = match v.get("done_reason").and_then(Value::as_str) {
            Some("stop") => Stop::End,
            Some("length") => Stop::MaxTokens,
            _ => Stop::Other,
        };
        let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
        Ok(LlmResponse {
            text,
            usage: Usage {
                tokens_in: n("prompt_eval_count"),
                tokens_cached: 0,
                tokens_cache_write: 0,
                tokens_out: n("eval_count"),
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

impl Provider for Ollama {
    fn name(&self) -> &'static str {
        "ollama"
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
        Some(Price::FREE)
    }
    fn caps(&self) -> Caps {
        Caps {
            json_schema: true,
            batch: false,
            prompt_cache: false,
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

    #[test]
    fn request_matches_the_chat_api() {
        let schema = json!({"type": "object", "properties": {"a": {"type": "integer"}}});
        let c = Ollama::new(
            OllamaConfig::new("qwen2.5:14b"),
            Arc::new(CannedTransport::new(200, "{}")),
        );
        let h = c.build(&test_request(Some(schema.clone())));
        assert_eq!(h.url, "http://127.0.0.1:11434/api/chat");
        let want = json!({
            "model": "qwen2.5:14b",
            "messages": [
                {"role": "system", "content": "SYSTEM PROMPT"},
                {"role": "user", "content": "<records>\n<r id=\"r1\">hello</r>\n</records>"},
                {"role": "assistant", "content": "{bad"},
                {"role": "user", "content": "Return the corrected JSON only."}
            ],
            "stream": false,
            "format": schema,
            "options": {"temperature": 0.0, "num_ctx": 16384, "num_predict": 900}
        });
        assert_eq!(h.json().unwrap(), want);
        assert_eq!(
            c.build(&test_request(None)).json().unwrap()["format"],
            json!("json")
        );
        assert!(!c.is_remote());
        assert_eq!(c.price(), Some(Price::FREE));
    }

    #[test]
    fn only_loopback_is_local() {
        for (url, remote) in [
            ("http://127.0.0.1:11434", false),
            ("http://[::1]:11434", false),
            ("http://localhost:11434", true),
            ("http://gpu-box.lan:11434", true),
        ] {
            let c = Ollama::new(
                OllamaConfig {
                    base_url: url.into(),
                    model: "llama3.1:8b".into(),
                    num_ctx: 8192,
                },
                Arc::new(CannedTransport::new(200, "{}")),
            );
            assert_eq!(c.is_remote(), remote, "{url}");
        }
    }

    #[test]
    fn answer_and_usage_are_read() {
        let body = r#"{
          "model": "llama3.1:8b", "created_at": "2026-11-28T21:14:19Z",
          "message": {"role": "assistant", "content": "{\"a\": 1}"},
          "done": true, "done_reason": "stop",
          "total_duration": 5191566416, "prompt_eval_count": 612, "eval_count": 41
        }"#;
        let r = Ollama::parse(200, None, body.as_bytes()).unwrap();
        assert_eq!(
            (r.text.as_str(), r.model.as_str(), r.stop),
            ("{\"a\": 1}", "llama3.1:8b", Stop::End)
        );
        assert_eq!(
            r.usage,
            Usage {
                tokens_in: 612,
                tokens_out: 41,
                ..Usage::default()
            }
        );
        let cut = r#"{"message":{"content":"{"},"done":true,"done_reason":"length"}"#;
        assert_eq!(
            Ollama::parse(200, None, cut.as_bytes()).unwrap().stop,
            Stop::MaxTokens
        );
        let e = Ollama::parse(404, None, br#"{"error":"model 'x' not found"}"#).unwrap_err();
        assert_eq!(e.to_string(), "HTTP 404: ollama_error");
        assert!(Ollama::parse(503, None, b"").unwrap_err().is_transient());
        assert!(matches!(
            Ollama::parse(200, None, b"{}"),
            Err(ProviderError::Malformed(_))
        ));
    }

    #[test]
    fn tags_and_defaults_by_memory() {
        const GB: u64 = 1024 * 1024 * 1024;
        let tags =
            br#"{"models":[{"name":"llama3.1:8b","size":4661224676},{"name":"bge-m3:latest"}]}"#;
        assert_eq!(parse_tags(tags).unwrap(), ["llama3.1:8b", "bge-m3:latest"]);
        assert!(parse_tags(b"{}").is_err());
        let table = [
            (8, ("llama3.1:8b", "llama3.1:8b")),
            (16, ("llama3.1:8b", "llama3.1:8b")),
            (18, ("llama3.1:8b", "llama3.1:8b")),
            (24, ("qwen2.5:14b", "llama3.1:8b")),
            (32, ("qwen2.5:14b", "llama3.1:8b")),
            (36, ("qwen2.5:14b", "llama3.1:8b")),
            (48, ("qwen2.5:32b", "llama3.1:8b")),
            (128, ("qwen2.5:32b", "llama3.1:8b")),
        ];
        for (gb, want) in table {
            assert_eq!(default_models(gb * GB), want, "{gb} GB");
        }
        assert_eq!(num_ctx_for("llama3.1:8b"), 8192);
        assert_eq!(num_ctx_for("qwen2.5:32b"), 16384);
    }
}
