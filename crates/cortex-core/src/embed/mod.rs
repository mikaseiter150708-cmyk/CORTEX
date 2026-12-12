//! Embeddings (04 S11, 05 §2.2, 03 §9.3): one provider interface, the step that turns pending chunks
//! into stored vectors, embedding generations for a change of model, and the vector search.
//!
//! - [`Embedder`] is the interface every provider sits behind. [`FakeEmbedder`] is the deterministic one
//!   for tests; [`OllamaEmbedder`] speaks `POST /api/embed`. The bundled ONNX model of the "No AI" mode
//!   is a third implementation of the same trait and is not built here.
//! - [`embed_pending`] is the job `embed` (and `reembed`): batches of 64 chunks, the context head, the
//!   speaker rule, the remote gate, vectors stored under an `embedding_sets` row.
//! - [`search`] is the vector search: exact cosine over one set, behind one function so an index can
//!   replace it.
//!
//! Embeddings are derived data: never in the ledger, rebuilt at any time (04 §0 rule 2).

pub mod ollama;
pub mod search;
pub mod step;

pub use ollama::{EmbedHttp, OllamaEmbedder, UreqHttp};
pub use search::{search, search_text, Hit, SearchOpts};
pub use step::{
    active_set, compact_to_int8, context_head, embed_pending, provider_from_settings,
    purge_retired, rechunk_report, run_job, sets, storage_advice, target_set, Between, EmbedRun,
    EmbedStats, EmbeddingSet, OutboundCheck, RechunkReport, StorageAdvice,
};

use std::sync::Mutex;

/// Chunks per provider call (04 S11).
pub const BATCH: usize = 64;
/// Dimensions `embedding_sets.dim` accepts (03 §9.3).
pub const DIMS: [usize; 7] = [256, 384, 512, 768, 1024, 1536, 3072];
/// Priority of the job `embed` (04 §3.2).
pub const PRIORITY: i64 = 30;
/// Priority of the job `reembed` (04 §3.2).
pub const PRIORITY_REEMBED: i64 = 10;
/// Reason of the blocked job when no provider is set up (04 S11).
pub const NO_PROVIDER: &str = "no_embedding_provider";
/// Reason of the blocked job when a remote provider is set up but the second check step of 06 is not
/// available: nothing is sent.
pub const NO_OUTBOUND_CHECK: &str = "no_outbound_check";

/// A provider did not deliver.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProviderError {
    /// Worth a retry later (not reachable, overloaded) — otherwise the set-up is wrong.
    pub transient: bool,
    /// Plain text; never contains the text that was sent.
    pub message: String,
}

impl ProviderError {
    /// An error that goes away by itself.
    #[must_use]
    pub fn transient(message: impl Into<String>) -> Self {
        Self {
            transient: true,
            message: message.into(),
        }
    }

    /// An error that needs a change of the set-up.
    #[must_use]
    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            transient: false,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// An embedding provider: text in, one vector per text out.
pub trait Embedder: Send + Sync {
    /// Provider name as stored in `embedding_sets.provider` (`ollama`, `onnx`, `openai`, …).
    fn provider(&self) -> &str;
    /// Model name as stored in `embedding_sets.model`.
    fn model(&self) -> &str;
    /// Length of every vector; one of [`DIMS`].
    fn dim(&self) -> usize;
    /// Put in front of every stored text (`search_document: ` for `nomic-embed-text`).
    fn doc_prefix(&self) -> Option<&str> {
        None
    }
    /// Put in front of every query (`search_query: `).
    fn query_prefix(&self) -> Option<&str> {
        None
    }
    /// Does the text leave this Mac? Decides the gate of 04 S11: a remote provider only ever sees
    /// records of spaces with `ai_access = 'all'`.
    fn is_remote(&self) -> bool;
    /// One vector per input, in order. The inputs are sent as given (prefixes already applied).
    fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, ProviderError>;
    /// The vector of a search query, with the query prefix.
    fn embed_query(&self, query: &str) -> Result<Vec<f32>, ProviderError> {
        let input = format!("{}{query}", self.query_prefix().unwrap_or_default());
        let mut out = self.embed(&[input])?;
        match (out.pop(), out.is_empty()) {
            (Some(v), true) => Ok(v),
            _ => Err(ProviderError::permanent(
                "the provider did not return exactly one vector",
            )),
        }
    }
}

/// Scale to length 1. `false` when the vector has no direction (all zero) or a value is not finite.
pub fn normalize(v: &mut [f32]) -> bool {
    let norm = v
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum::<f64>()
        .sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return false;
    }
    for x in v.iter_mut() {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a component of a unit vector fits f32"
        )]
        let y = (f64::from(*x) / norm) as f32;
        *x = y;
    }
    true
}

/// The stored form of a vector: little-endian `f32`, four bytes per value (04 S11).
#[must_use]
pub fn to_le_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

/// Read a stored vector back. `None` when the length is not a multiple of four.
#[must_use]
pub fn from_le_bytes(bytes: &[u8]) -> Option<Vec<f32>> {
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    Some(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
    )
}

/// Scalar quantisation to one signed byte per value (03 §9.3): `scale = max |x| / 127`.
#[must_use]
pub fn quantize(v: &[f32]) -> (Vec<u8>, f32) {
    let max = v.iter().fold(0f32, |m, x| m.max(x.abs()));
    if max <= 0.0 || !max.is_finite() {
        return (vec![0; v.len()], 0.0);
    }
    let scale = max / 127.0;
    let bytes = v
        .iter()
        .map(|x| {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "clamped to the range of i8"
            )]
            let q = (x / scale).round().clamp(-127.0, 127.0) as i8;
            q.to_le_bytes()[0]
        })
        .collect();
    (bytes, scale)
}

/// The approximate vector of a quantised one.
#[must_use]
pub fn dequantize(bytes: &[u8], scale: f32) -> Vec<f32> {
    bytes
        .iter()
        .map(|b| f32::from(i8::from_le_bytes([*b])) * scale)
        .collect()
}

/// Cosine similarity; 0 when the lengths differ or one side has no direction.
#[must_use]
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        dot += f64::from(*x) * f64::from(*y);
        na += f64::from(*x) * f64::from(*x);
        nb += f64::from(*y) * f64::from(*y);
    }
    let d = (na * nb).sqrt();
    if d <= 0.0 || !d.is_finite() {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, reason = "a cosine fits f32")]
    let c = (dot / d) as f32;
    c
}

/// A deterministic embedder for tests: the hashed set of a text's words, at unit length. Texts that
/// share words are close (how often a word occurs does not matter), the same text always gives the
/// same vector, and a different model name gives different vectors. Never touches the network; `remote` only says how the gate has to treat it.
#[derive(Debug)]
pub struct FakeEmbedder {
    model: String,
    dim: usize,
    remote: bool,
    doc_prefix: Option<String>,
    query_prefix: Option<String>,
    calls: Mutex<Vec<Vec<String>>>,
    failure: Mutex<Option<ProviderError>>,
}

impl FakeEmbedder {
    /// A local fake with the given model name and dimension.
    #[must_use]
    pub fn new(model: &str, dim: usize) -> Self {
        Self {
            model: model.to_string(),
            dim,
            remote: false,
            doc_prefix: None,
            query_prefix: None,
            calls: Mutex::new(Vec::new()),
            failure: Mutex::new(None),
        }
    }

    /// Treat it as a remote provider.
    #[must_use]
    pub fn remote(mut self) -> Self {
        self.remote = true;
        self
    }

    /// Give it prefixes, as `nomic-embed-text` has them.
    #[must_use]
    pub fn with_prefixes(mut self, doc: &str, query: &str) -> Self {
        self.doc_prefix = Some(doc.to_string());
        self.query_prefix = Some(query.to_string());
        self
    }

    /// Every batch it was asked to embed so far, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Make every following call fail with this error (`None` heals it).
    pub fn fail_with(&self, error: Option<ProviderError>) {
        *self
            .failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = error;
    }

    /// The vector of one text: every distinct word adds ±1 at a hashed position; then unit length.
    /// A text without a word gives the zero vector.
    #[must_use]
    pub fn vector(&self, text: &str) -> Vec<f32> {
        let mut v = vec![0f32; self.dim];
        if self.dim == 0 {
            return v;
        }
        let dim = u64::try_from(self.dim).unwrap_or(u64::MAX);
        let words: std::collections::BTreeSet<String> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        for word in words {
            // FNV-1a over the model name and the word
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for b in self.model.bytes().chain([0]).chain(word.bytes()) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            let at = usize::try_from((h >> 1) % dim).unwrap_or(0);
            v[at] += if h & 1 == 0 { 1.0 } else { -1.0 };
        }
        normalize(&mut v);
        v
    }
}

impl Embedder for FakeEmbedder {
    fn provider(&self) -> &'static str {
        "fake"
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn dim(&self) -> usize {
        self.dim
    }
    fn doc_prefix(&self) -> Option<&str> {
        self.doc_prefix.as_deref()
    }
    fn query_prefix(&self) -> Option<&str> {
        self.query_prefix.as_deref()
    }
    fn is_remote(&self) -> bool {
        self.remote
    }
    fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, ProviderError> {
        if let Some(e) = self
            .failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            return Err(e);
        }
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(inputs.to_vec());
        Ok(inputs.iter().map(|t| self.vector(t)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_bytes_round_trip_and_are_little_endian() {
        let v = vec![1.0f32, -0.5, 0.0, 3.25e-7, f32::MIN_POSITIVE];
        let b = to_le_bytes(&v);
        assert_eq!(b.len(), 20);
        assert_eq!(&b[..4], &[0x00, 0x00, 0x80, 0x3f], "1.0f32 little endian");
        assert_eq!(from_le_bytes(&b).unwrap(), v);
        assert!(from_le_bytes(&b[..7]).is_none());
    }

    #[test]
    fn normalize_gives_unit_length_and_refuses_what_has_no_direction() {
        let mut v = vec![3.0f32, 4.0];
        assert!(normalize(&mut v));
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
        assert!(!normalize(&mut [0.0, 0.0]));
        assert!(!normalize(&mut [1.0, f32::NAN]));
        assert!(!normalize(&mut [f32::INFINITY, 1.0]));
    }

    #[test]
    fn quantisation_keeps_the_direction() {
        let f = FakeEmbedder::new("m", 256);
        let v = f.vector("the merge queue orders changes by their vector clocks");
        let (q, scale) = quantize(&v);
        assert_eq!(q.len(), 256);
        assert!(scale > 0.0);
        let back = dequantize(&q, scale);
        assert!(cosine(&v, &back) > 0.999, "{}", cosine(&v, &back));
        assert_eq!(quantize(&[0.0, 0.0]), (vec![0, 0], 0.0));
        // the largest value maps to ±127
        let (q, _) = quantize(&[-1.0, 0.5]);
        assert_eq!(i8::from_le_bytes([q[0]]), -127);
        assert_eq!(i8::from_le_bytes([q[1]]), 64);
    }

    #[test]
    fn cosine_of_known_pairs() {
        assert!((cosine(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        assert!((cosine(&[1.0, 0.0], &[-2.0, 0.0]) + 1.0).abs() < 1e-6);
        assert!(cosine(&[1.0], &[1.0, 0.0]).abs() < f32::EPSILON);
        assert!(cosine(&[0.0, 0.0], &[1.0, 0.0]).abs() < f32::EPSILON);
    }

    #[test]
    fn the_fake_is_deterministic_unit_length_and_model_dependent() {
        let a = FakeEmbedder::new("fake-a", 384);
        let b = FakeEmbedder::new("fake-b", 384);
        let x = a.vector("Postgres migration fails on the staging database");
        assert_eq!(
            x,
            a.vector("postgres MIGRATION fails on the staging database")
        );
        assert_eq!(x.len(), 384);
        let len: f32 = x.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((len - 1.0).abs() < 1e-5);
        assert_ne!(
            x,
            b.vector("Postgres migration fails on the staging database")
        );
        // shared words are closer than no shared words
        let near = a.vector("the staging database migration");
        let far = a.vector("lunch menu for thursday");
        assert!(cosine(&x, &near) > cosine(&x, &far) + 0.2);
        assert!(a.vector("… !!! ---").iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_fake_records_its_calls_and_can_fail() {
        let f = FakeEmbedder::new("m", 256).with_prefixes("doc: ", "query: ");
        assert!(!f.is_remote());
        assert!(FakeEmbedder::new("m", 256).remote().is_remote());
        let out = f.embed(&["one".into(), "two".into()]).unwrap();
        assert_eq!(out.len(), 2);
        let q = f.embed_query("one").unwrap();
        assert_eq!(q, f.vector("query: one"));
        assert_eq!(
            f.calls(),
            vec![
                vec!["one".to_string(), "two".to_string()],
                vec!["query: one".to_string()]
            ]
        );
        f.fail_with(Some(ProviderError::transient("down")));
        assert_eq!(f.embed(&["x".into()]).unwrap_err().message, "down");
        assert!(f.embed_query("x").unwrap_err().transient);
        f.fail_with(None);
        assert!(f.embed(&["x".into()]).is_ok());
    }
}
