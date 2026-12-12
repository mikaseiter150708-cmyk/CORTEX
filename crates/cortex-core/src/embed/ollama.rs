//! Ollama as embedding provider (04 S11, 05 §2.4): `POST {base}/api/embed` with
//! `{"model": "nomic-embed-text", "input": […]}`, answer `{"embeddings": [[…], …]}`.
//!
//! The HTTP call sits behind [`EmbedHttp`] so the tests answer with a prepared body; the real transport
//! is [`UreqHttp`]. Ollama counts as local only on `127.0.0.1` and `::1` (06 "What can leave this Mac");
//! any other host makes the provider remote and the gate of S11 applies.

use super::{Embedder, ProviderError, DIMS};
use crate::error::{Error, Result};

/// The HTTP call of a provider.
pub trait EmbedHttp: Send + Sync {
    /// POST a JSON body, return status and body.
    fn post_json(&self, url: &str, body: &[u8]) -> std::result::Result<(u16, Vec<u8>), String>;
}

/// Real HTTP (ureq, 120 s timeout, answer capped at 64 MiB, generic user agent).
#[derive(Debug, Default, Clone, Copy)]
pub struct UreqHttp;

/// Largest answer read: 64 inputs × 3072 values as JSON stay far below.
const MAX_BODY: u64 = 64 * 1024 * 1024;

impl EmbedHttp for UreqHttp {
    fn post_json(&self, url: &str, body: &[u8]) -> std::result::Result<(u16, Vec<u8>), String> {
        use std::io::Read;
        let r = ureq::post(url)
            .timeout(std::time::Duration::from_secs(120))
            .set("Content-Type", "application/json")
            .set("Accept", "application/json")
            .set(
                "User-Agent",
                concat!("cortex-embed/", env!("CARGO_PKG_VERSION")),
            )
            .send_bytes(body);
        let resp = match r {
            Ok(resp) | Err(ureq::Error::Status(_, resp)) => resp,
            Err(e) => return Err(e.to_string()),
        };
        let status = resp.status();
        let mut b = Vec::new();
        resp.into_reader()
            .take(MAX_BODY + 1)
            .read_to_end(&mut b)
            .map_err(|e| e.to_string())?;
        if u64::try_from(b.len()).unwrap_or(u64::MAX) > MAX_BODY {
            return Err("answer larger than 64 MiB".into());
        }
        Ok((status, b))
    }
}

/// Dimension and prefixes of the Ollama embedding models the spec names (04 S11, 05 §2.2). A tag
/// (`:latest`, `:v1.5`) does not matter.
#[must_use]
pub fn known_model(model: &str) -> Option<(usize, Option<&'static str>, Option<&'static str>)> {
    match model.split(':').next().unwrap_or(model) {
        "nomic-embed-text" => Some((768, Some("search_document: "), Some("search_query: "))),
        "bge-m3" => Some((1024, None, None)),
        _ => None,
    }
}

/// The host of an `http(s)://` URL, without user, port and brackets.
fn host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    let h = if let Some(v6) = hostport.strip_prefix('[') {
        v6.split(']').next()?
    } else {
        hostport.split(':').next()?
    };
    (!h.is_empty()).then_some(h)
}

/// Is this URL on this Mac? Only the literal addresses `127.0.0.1` and `::1` count (06); a name such
/// as `localhost` can be pointed elsewhere and does not.
#[must_use]
pub fn is_loopback(url: &str) -> bool {
    matches!(host(url), Some("127.0.0.1" | "::1"))
}

#[derive(serde::Deserialize)]
struct Answer {
    embeddings: Vec<Vec<f32>>,
}

/// Ollama embedding provider.
pub struct OllamaEmbedder {
    url: String,
    model: String,
    dim: usize,
    doc_prefix: Option<&'static str>,
    query_prefix: Option<&'static str>,
    remote: bool,
    http: Box<dyn EmbedHttp>,
}

impl std::fmt::Debug for OllamaEmbedder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OllamaEmbedder")
            .field("url", &self.url)
            .field("model", &self.model)
            .field("dim", &self.dim)
            .finish_non_exhaustive()
    }
}

impl OllamaEmbedder {
    /// Where Ollama listens by default.
    pub const DEFAULT_URL: &'static str = "http://127.0.0.1:11434";

    /// A provider for `model` at `base_url` over real HTTP. `dim` is only needed for models
    /// [`known_model`] does not know.
    pub fn new(base_url: &str, model: &str, dim: Option<usize>) -> Result<Self> {
        Self::with_http(base_url, model, dim, Box::new(UreqHttp))
    }

    /// The same with the HTTP call supplied (tests).
    pub fn with_http(
        base_url: &str,
        model: &str,
        dim: Option<usize>,
        http: Box<dyn EmbedHttp>,
    ) -> Result<Self> {
        let base = base_url.trim_end_matches('/');
        if host(base).is_none() {
            return Err(Error::Invalid(
                "the Ollama address must be an http(s) URL".into(),
            ));
        }
        if model.trim().is_empty() {
            return Err(Error::Invalid("the embedding model has no name".into()));
        }
        let known = known_model(model);
        let Some(dim) = dim.or(known.map(|k| k.0)) else {
            return Err(Error::Invalid(format!(
                "the dimension of the embedding model {model} is not known"
            )));
        };
        if !DIMS.contains(&dim) {
            return Err(Error::Invalid(format!(
                "embedding dimension {dim} is not supported"
            )));
        }
        Ok(Self {
            url: format!("{base}/api/embed"),
            model: model.to_string(),
            dim,
            doc_prefix: known.and_then(|k| k.1),
            query_prefix: known.and_then(|k| k.2),
            remote: !is_loopback(base),
            http,
        })
    }
}

/// The `error` text of an Ollama error body, shortened.
fn error_text(body: &[u8]) -> String {
    let text = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
        .unwrap_or_default();
    text.chars().take(200).collect()
}

impl Embedder for OllamaEmbedder {
    fn provider(&self) -> &'static str {
        "ollama"
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn dim(&self) -> usize {
        self.dim
    }
    fn doc_prefix(&self) -> Option<&str> {
        self.doc_prefix
    }
    fn query_prefix(&self) -> Option<&str> {
        self.query_prefix
    }
    fn is_remote(&self) -> bool {
        self.remote
    }

    fn embed(&self, inputs: &[String]) -> std::result::Result<Vec<Vec<f32>>, ProviderError> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let body = serde_json::json!({"model": self.model, "input": inputs}).to_string();
        let (status, answer) = self
            .http
            .post_json(&self.url, body.as_bytes())
            .map_err(|e| ProviderError::transient(format!("Ollama is not reachable: {e}")))?;
        if status != 200 {
            let text = error_text(&answer);
            let message = format!("Ollama answered {status}: {text}");
            return Err(if status == 429 || status >= 500 {
                ProviderError::transient(message)
            } else {
                ProviderError::permanent(message)
            });
        }
        let parsed: Answer = serde_json::from_slice(&answer)
            .map_err(|_| ProviderError::permanent("Ollama sent an answer without embeddings"))?;
        if parsed.embeddings.len() != inputs.len() {
            return Err(ProviderError::permanent(format!(
                "Ollama sent {} vectors for {} texts",
                parsed.embeddings.len(),
                inputs.len()
            )));
        }
        if let Some(bad) = parsed.embeddings.iter().find(|v| v.len() != self.dim) {
            return Err(ProviderError::permanent(format!(
                "the model {} gives {} values per vector, {} were expected",
                self.model,
                bad.len(),
                self.dim
            )));
        }
        Ok(parsed.embeddings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Sent = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

    /// Answers every call with a prepared status and body and keeps what was sent.
    struct FakeHttp {
        sent: Sent,
        answer: std::result::Result<(u16, Vec<u8>), String>,
    }

    impl EmbedHttp for FakeHttp {
        fn post_json(&self, url: &str, body: &[u8]) -> std::result::Result<(u16, Vec<u8>), String> {
            self.sent
                .lock()
                .unwrap()
                .push((url.to_string(), serde_json::from_slice(body).unwrap()));
            self.answer.clone()
        }
    }

    fn ollama(
        base: &str,
        model: &str,
        dim: Option<usize>,
        answer: std::result::Result<(u16, &str), &str>,
    ) -> (OllamaEmbedder, Sent) {
        let sent = Sent::default();
        let http = FakeHttp {
            sent: sent.clone(),
            answer: answer
                .map(|(s, b)| (s, b.as_bytes().to_vec()))
                .map_err(str::to_string),
        };
        (
            OllamaEmbedder::with_http(base, model, dim, Box::new(http)).unwrap(),
            sent,
        )
    }

    fn vectors(n: usize, dim: usize) -> String {
        let one = vec![0.25f32; dim];
        serde_json::json!({"model": "m", "embeddings": vec![one; n], "total_duration": 1})
            .to_string()
    }

    #[test]
    fn request_and_answer_of_api_embed() {
        let body = vectors(2, 768);
        let (o, sent) = ollama(
            "http://127.0.0.1:11434/",
            "nomic-embed-text",
            None,
            Ok((200, &body)),
        );
        assert_eq!(
            (o.provider(), o.model(), o.dim()),
            ("ollama", "nomic-embed-text", 768)
        );
        assert_eq!(o.doc_prefix(), Some("search_document: "));
        assert_eq!(o.query_prefix(), Some("search_query: "));
        assert!(!o.is_remote());
        let out = o
            .embed(&[
                "search_document: first".into(),
                "search_document: second".into(),
            ])
            .unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 768);
        assert!((out[1][767] - 0.25).abs() < f32::EPSILON);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "http://127.0.0.1:11434/api/embed");
        assert_eq!(
            sent[0].1,
            serde_json::json!({"model": "nomic-embed-text",
                "input": ["search_document: first", "search_document: second"]})
        );
    }

    #[test]
    fn a_query_gets_the_query_prefix() {
        let body = vectors(1, 768);
        let (o, sent) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "nomic-embed-text:v1.5",
            None,
            Ok((200, &body)),
        );
        assert_eq!(
            o.embed_query("where is the merge queue").unwrap().len(),
            768
        );
        assert_eq!(
            sent.lock().unwrap()[0].1["input"],
            serde_json::json!(["search_query: where is the merge queue"])
        );
    }

    #[test]
    fn bge_m3_has_no_prefix_and_1024_values() {
        let body = vectors(1, 1024);
        let (o, sent) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Ok((200, &body)),
        );
        assert_eq!(
            (o.dim(), o.doc_prefix(), o.query_prefix()),
            (1024, None, None)
        );
        o.embed_query("plain").unwrap();
        assert_eq!(
            sent.lock().unwrap()[0].1["input"],
            serde_json::json!(["plain"])
        );
    }

    #[test]
    fn nothing_is_sent_for_an_empty_batch() {
        let (o, sent) = ollama(OllamaEmbedder::DEFAULT_URL, "bge-m3", None, Err("unused"));
        assert_eq!(o.embed(&[]).unwrap(), Vec::<Vec<f32>>::new());
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn errors_are_sorted_into_retry_and_set_up() {
        let (o, _) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Err("connection refused"),
        );
        let e = o.embed(&["x".into()]).unwrap_err();
        assert!(e.transient);
        assert!(e.message.contains("not reachable"));

        let (o, _) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Ok((
                404,
                r#"{"error":"model \"bge-m3\" not found, try pulling it first"}"#,
            )),
        );
        let e = o.embed(&["x".into()]).unwrap_err();
        assert!(!e.transient);
        assert!(e.message.contains("404") && e.message.contains("try pulling it first"));

        for status in [429, 500, 503] {
            let (o, _) = ollama(
                OllamaEmbedder::DEFAULT_URL,
                "bge-m3",
                None,
                Ok((status, "busy")),
            );
            assert!(o.embed(&["x".into()]).unwrap_err().transient, "{status}");
        }
    }

    #[test]
    fn a_wrong_shape_is_refused() {
        // one vector for two texts
        let body = vectors(1, 1024);
        let (o, _) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Ok((200, &body)),
        );
        let e = o.embed(&["a".into(), "b".into()]).unwrap_err();
        assert!(!e.transient && e.message.contains("1 vectors for 2 texts"));
        // wrong dimension
        let body = vectors(1, 768);
        let (o, _) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Ok((200, &body)),
        );
        assert!(o.embed(&["a".into()]).unwrap_err().message.contains("768"));
        // no embeddings at all
        let (o, _) = ollama(OllamaEmbedder::DEFAULT_URL, "bge-m3", None, Ok((200, "{}")));
        assert!(!o.embed(&["a".into()]).unwrap_err().transient);
        let (o, _) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Ok((200, "<html>")),
        );
        assert!(!o.embed(&["a".into()]).unwrap_err().transient);
    }

    #[test]
    fn an_error_never_repeats_more_than_200_characters_of_the_answer() {
        let long = format!(r#"{{"error":"{}"}}"#, "x".repeat(5000));
        let (o, _) = ollama(
            OllamaEmbedder::DEFAULT_URL,
            "bge-m3",
            None,
            Ok((400, &long)),
        );
        assert!(o.embed(&["a".into()]).unwrap_err().message.len() < 260);
    }

    #[test]
    fn only_the_loopback_addresses_are_local() {
        for local in [
            "http://127.0.0.1:11434",
            "http://127.0.0.1",
            "http://[::1]:11434/",
            "https://user@127.0.0.1:1/x",
        ] {
            assert!(is_loopback(local), "{local}");
        }
        for remote in [
            "http://localhost:11434",
            "http://192.168.1.20:11434",
            "https://ollama.example.com",
            "http://127.0.0.1.example.com:11434",
            "http://example.com/127.0.0.1",
            "http://127.0.0.1@example.com",
            "ftp://127.0.0.1",
            "127.0.0.1:11434",
        ] {
            assert!(!is_loopback(remote), "{remote}");
        }
        let (o, _) = ollama("http://192.168.1.20:11434", "bge-m3", None, Err("unused"));
        assert!(o.is_remote());
    }

    #[test]
    fn an_unknown_model_needs_its_dimension() {
        let http = || -> Box<dyn EmbedHttp> {
            Box::new(FakeHttp {
                sent: Sent::default(),
                answer: Err("unused".into()),
            })
        };
        assert!(
            OllamaEmbedder::with_http(OllamaEmbedder::DEFAULT_URL, "mxbai", None, http()).is_err()
        );
        let o = OllamaEmbedder::with_http(OllamaEmbedder::DEFAULT_URL, "mxbai", Some(1024), http())
            .unwrap();
        assert_eq!((o.dim(), o.doc_prefix()), (1024, None));
        assert!(OllamaEmbedder::with_http(
            OllamaEmbedder::DEFAULT_URL,
            "mxbai",
            Some(1000),
            http()
        )
        .is_err());
        assert!(OllamaEmbedder::with_http("11434", "bge-m3", None, http()).is_err());
        assert!(OllamaEmbedder::with_http(OllamaEmbedder::DEFAULT_URL, " ", None, http()).is_err());
    }
}
