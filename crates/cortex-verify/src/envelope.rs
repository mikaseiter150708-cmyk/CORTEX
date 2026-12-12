//! The `CXE2` envelope (06 §1.4): tag-length-value fields, ascending tags, each at most once.
//! Encoding validates and normalizes; decoding is strict and rejects anything not produced by
//! [`Envelope::encode`] (unknown, duplicate or unordered tags, wrong value lists, bad spans).

use crate::hash::normalize;
use thiserror::Error;

const MAGIC: &[u8; 4] = b"CXE2";
/// Maximum text size, 16 MiB (06 §1.4).
pub const MAX_TEXT: usize = 16 * 1024 * 1024;

/// Allowed `payload_type` values.
pub const PAYLOAD_TYPES: &[&str] = &[
    "record",
    "note_version",
    "reaction",
    "outcome",
    "tombstone",
    "system",
];
/// Allowed `speaker` values.
pub const SPEAKERS: &[&str] = &["user", "assistant", "machine", "other"];
/// Allowed record kinds.
pub const KINDS: &[&str] = &[
    "question",
    "answer",
    "code",
    "error",
    "decision",
    "idea",
    "fact",
    "plan",
    "correction",
    "praise",
    "file",
    "log",
];
/// Allowed outcome results.
pub const RESULTS: &[&str] = &["tested", "held", "failed", "dropped"];
/// Allowed `reason` codes: 06 §1.1 plus the ingestion events of 04 §S9 (D-017).
pub const REASONS: &[&str] = &[
    "forget",
    "not_mine",
    "excluded",
    "tombstone_revoked",
    "genesis",
    "capture_paused",
    "capture_resumed",
    "timezone_change",
    "clock_skew",
    "chain_break_acknowledged",
    "restored_from_backup",
    "v1_bridge",
    "triggers_restored",
    "import_started",
    "import_finished",
    "exclusion_rule",
    "file_moved",
];

/// Why an envelope is invalid.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EnvelopeError {
    /// Missing `CXE2` magic.
    #[error("envelope does not start with CXE2")]
    Magic,
    /// Truncated field.
    #[error("envelope is truncated")]
    Truncated,
    /// Tag outside 0x01..=0x0C.
    #[error("unknown tag 0x{0:02x}")]
    UnknownTag(u8),
    /// Tags not strictly ascending (duplicate or wrong order).
    #[error("tag 0x{0:02x} out of order or repeated")]
    Order(u8),
    /// Required field missing.
    #[error("required field {0} missing")]
    Missing(&'static str),
    /// An optional field written with length 0.
    #[error("field {0} is empty")]
    Empty(&'static str),
    /// Value outside its list or not valid UTF-8/ASCII.
    #[error("field {0} has an invalid value")]
    InvalidField(&'static str),
    /// Text not in normal form.
    #[error("field {0} is not normalized")]
    NotNormalized(&'static str),
    /// Authorship spans malformed.
    #[error("authorship spans are malformed")]
    Spans,
    /// Text too large.
    #[error("text exceeds 16 MiB")]
    TooLarge,
}

/// Authorship of a passage: 1 human, 2 machine, 3 quoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanAuthor {
    /// Your words.
    Human = 1,
    /// Machine words.
    Machine = 2,
    /// Quoted words.
    Quoted = 3,
}

impl SpanAuthor {
    /// Name as used in proof JSON.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Machine => "machine",
            Self::Quoted => "quoted",
        }
    }
    fn from_code(c: u8) -> Option<Self> {
        match c {
            1 => Some(Self::Human),
            2 => Some(Self::Machine),
            3 => Some(Self::Quoted),
            _ => None,
        }
    }
}

/// A passage `[start, end)` in byte offsets of `text`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Start byte.
    pub start: u32,
    /// End byte (exclusive).
    pub end: u32,
    /// Who wrote it.
    pub author: SpanAuthor,
}

/// Decoded envelope fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Envelope {
    /// 0x01
    pub payload_type: String,
    /// 0x02, normalized
    pub text: String,
    /// 0x03
    pub speaker: Option<String>,
    /// 0x04
    pub kind: Option<String>,
    /// 0x05
    pub source_kind: Option<String>,
    /// 0x06
    pub client: Option<String>,
    /// 0x07, normalized
    pub title: Option<String>,
    /// 0x08
    pub file_sha256: Option<[u8; 32]>,
    /// 0x09
    pub reason: Option<String>,
    /// 0x0A
    pub target_entry_id: Option<String>,
    /// 0x0B
    pub result: Option<String>,
    /// 0x0C
    pub authorship_spans: Vec<Span>,
}

fn ascii_id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && v.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.' | b'/' | b'@')
        })
}

fn check_list(name: &'static str, v: &str, list: &[&str]) -> Result<(), EnvelopeError> {
    if list.contains(&v) {
        Ok(())
    } else {
        Err(EnvelopeError::InvalidField(name))
    }
}

impl Envelope {
    /// A record envelope with normalized text.
    #[must_use]
    pub fn record(text: &str, speaker: &str) -> Self {
        Self {
            payload_type: "record".into(),
            text: normalize(text),
            speaker: Some(speaker.into()),
            ..Self::default()
        }
    }

    /// A system envelope; `pairs` become sorted `key=value` lines (06 §1.4).
    #[must_use]
    pub fn system(reason: &str, pairs: &[(&str, String)]) -> Self {
        let mut p: Vec<(&str, &String)> = pairs.iter().map(|(k, v)| (*k, v)).collect();
        p.sort_by(|a, b| a.0.cmp(b.0));
        let text = p
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            payload_type: "system".into(),
            text,
            reason: Some(reason.into()),
            ..Self::default()
        }
    }

    /// Check all rules of 06 §1.4.
    pub fn validate(&self) -> Result<(), EnvelopeError> {
        check_list("payload_type", &self.payload_type, PAYLOAD_TYPES)?;
        if self.text.len() > MAX_TEXT {
            return Err(EnvelopeError::TooLarge);
        }
        if normalize(&self.text) != self.text {
            return Err(EnvelopeError::NotNormalized("text"));
        }
        if let Some(s) = &self.speaker {
            check_list("speaker", s, SPEAKERS)?;
        }
        if let Some(k) = &self.kind {
            check_list("kind", k, KINDS)?;
        }
        for (name, v) in [
            ("source_kind", &self.source_kind),
            ("client", &self.client),
            ("target_entry_id", &self.target_entry_id),
        ] {
            if let Some(v) = v {
                if !ascii_id(v) {
                    return Err(EnvelopeError::InvalidField(name));
                }
            }
        }
        if let Some(t) = &self.title {
            if t.is_empty() {
                return Err(EnvelopeError::Empty("title"));
            }
            if normalize(t) != *t {
                return Err(EnvelopeError::NotNormalized("title"));
            }
        }
        if let Some(r) = &self.reason {
            check_list("reason", r, REASONS)?;
        }
        if let Some(r) = &self.result {
            check_list("result", r, RESULTS)?;
        }
        match self.payload_type.as_str() {
            "record" if self.speaker.is_none() => return Err(EnvelopeError::Missing("speaker")),
            "note_version" if self.title.is_none() => return Err(EnvelopeError::Missing("title")),
            "tombstone" | "system" if self.reason.is_none() => {
                return Err(EnvelopeError::Missing("reason"))
            }
            "outcome" if self.result.is_none() => return Err(EnvelopeError::Missing("result")),
            "reaction" | "outcome" | "tombstone" if self.target_entry_id.is_none() => {
                return Err(EnvelopeError::Missing("target_entry_id"))
            }
            "tombstone" if !self.text.is_empty() => {
                return Err(EnvelopeError::InvalidField("text"))
            }
            _ => {}
        }
        self.check_spans()
    }

    fn check_spans(&self) -> Result<(), EnvelopeError> {
        if self.authorship_spans.is_empty() {
            return Ok(());
        }
        let len = u32::try_from(self.text.len()).map_err(|_| EnvelopeError::Spans)?;
        let mut at = 0u32;
        for s in &self.authorship_spans {
            if s.start != at || s.end <= s.start || !self.text.is_char_boundary(s.end as usize) {
                return Err(EnvelopeError::Spans);
            }
            at = s.end;
        }
        if at == len {
            Ok(())
        } else {
            Err(EnvelopeError::Spans)
        }
    }

    /// Validate and serialize.
    pub fn encode(&self) -> Result<Vec<u8>, EnvelopeError> {
        self.validate()?;
        let mut out = Vec::with_capacity(self.text.len() + 64);
        out.extend_from_slice(MAGIC);
        let mut put = |tag: u8, v: &[u8]| {
            out.push(tag);
            let len = u32::try_from(v.len()).unwrap_or(u32::MAX);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(v);
        };
        put(0x01, self.payload_type.as_bytes());
        put(0x02, self.text.as_bytes());
        let opt = [
            (0x03u8, &self.speaker),
            (0x04, &self.kind),
            (0x05, &self.source_kind),
            (0x06, &self.client),
            (0x07, &self.title),
        ];
        for (tag, v) in opt {
            if let Some(v) = v {
                put(tag, v.as_bytes());
            }
        }
        if let Some(f) = &self.file_sha256 {
            put(0x08, f);
        }
        for (tag, v) in [
            (0x09u8, &self.reason),
            (0x0A, &self.target_entry_id),
            (0x0B, &self.result),
        ] {
            if let Some(v) = v {
                put(tag, v.as_bytes());
            }
        }
        if !self.authorship_spans.is_empty() {
            let mut b = Vec::with_capacity(self.authorship_spans.len() * 9);
            for s in &self.authorship_spans {
                b.extend_from_slice(&s.start.to_be_bytes());
                b.extend_from_slice(&s.end.to_be_bytes());
                b.push(s.author as u8);
            }
            put(0x0C, &b);
        }
        Ok(out)
    }

    /// Strict decoding (verify step V7 / P3).
    pub fn decode(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        let rest = bytes
            .strip_prefix(MAGIC.as_slice())
            .ok_or(EnvelopeError::Magic)?;
        let mut env = Self::default();
        let (mut have_type, mut have_text) = (false, false);
        let mut last = 0u8;
        let mut p = rest;
        while !p.is_empty() {
            if p.len() < 5 {
                return Err(EnvelopeError::Truncated);
            }
            let tag = p[0];
            let len = u32::from_be_bytes([p[1], p[2], p[3], p[4]]) as usize;
            let v = p.get(5..5 + len).ok_or(EnvelopeError::Truncated)?;
            p = &p[5 + len..];
            if !(0x01..=0x0C).contains(&tag) {
                return Err(EnvelopeError::UnknownTag(tag));
            }
            if tag <= last {
                return Err(EnvelopeError::Order(tag));
            }
            last = tag;
            let s = |name: &'static str| -> Result<String, EnvelopeError> {
                String::from_utf8(v.to_vec()).map_err(|_| EnvelopeError::InvalidField(name))
            };
            let nonempty = |name: &'static str| -> Result<String, EnvelopeError> {
                if v.is_empty() {
                    Err(EnvelopeError::Empty(name))
                } else {
                    s(name)
                }
            };
            match tag {
                0x01 => {
                    env.payload_type = nonempty("payload_type")?;
                    have_type = true;
                }
                0x02 => {
                    env.text = s("text")?;
                    have_text = true;
                }
                0x03 => env.speaker = Some(nonempty("speaker")?),
                0x04 => env.kind = Some(nonempty("kind")?),
                0x05 => env.source_kind = Some(nonempty("source_kind")?),
                0x06 => env.client = Some(nonempty("client")?),
                0x07 => env.title = Some(nonempty("title")?),
                0x08 => {
                    env.file_sha256 = Some(
                        v.try_into()
                            .map_err(|_| EnvelopeError::InvalidField("file_sha256"))?,
                    );
                }
                0x09 => env.reason = Some(nonempty("reason")?),
                0x0A => env.target_entry_id = Some(nonempty("target_entry_id")?),
                0x0B => env.result = Some(nonempty("result")?),
                _ => {
                    if v.is_empty() || v.len() % 9 != 0 {
                        return Err(EnvelopeError::Spans);
                    }
                    let (spans, _) = v.as_chunks::<9>();
                    for c in spans {
                        env.authorship_spans.push(Span {
                            start: u32::from_be_bytes([c[0], c[1], c[2], c[3]]),
                            end: u32::from_be_bytes([c[4], c[5], c[6], c[7]]),
                            author: SpanAuthor::from_code(c[8]).ok_or(EnvelopeError::Spans)?,
                        });
                    }
                }
            }
        }
        if !have_type {
            return Err(EnvelopeError::Missing("payload_type"));
        }
        if !have_text {
            return Err(EnvelopeError::Missing("text"));
        }
        env.validate()?;
        Ok(env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tlv(tag: u8, v: &[u8]) -> Vec<u8> {
        let mut o = vec![tag];
        o.extend_from_slice(&u32::try_from(v.len()).unwrap_or(0).to_be_bytes());
        o.extend_from_slice(v);
        o
    }

    #[test]
    fn rejects_unknown_duplicate_and_unordered_tags() {
        let base = [
            b"CXE2".to_vec(),
            tlv(1, b"record"),
            tlv(2, b"x"),
            tlv(3, b"user"),
        ]
        .concat();
        assert!(Envelope::decode(&base).is_ok());
        let unknown = [base.clone(), tlv(0x0D, b"z")].concat();
        assert_eq!(
            Envelope::decode(&unknown),
            Err(EnvelopeError::UnknownTag(0x0D))
        );
        let dup = [
            b"CXE2".to_vec(),
            tlv(1, b"record"),
            tlv(2, b"x"),
            tlv(2, b"y"),
            tlv(3, b"user"),
        ]
        .concat();
        assert_eq!(Envelope::decode(&dup), Err(EnvelopeError::Order(2)));
        let order = [
            b"CXE2".to_vec(),
            tlv(2, b"x"),
            tlv(1, b"record"),
            tlv(3, b"user"),
        ]
        .concat();
        assert_eq!(Envelope::decode(&order), Err(EnvelopeError::Order(1)));
        let empty_opt = [base.clone(), tlv(4, b"")].concat();
        assert_eq!(
            Envelope::decode(&empty_opt),
            Err(EnvelopeError::Empty("kind"))
        );
        let bad_kind = [base, tlv(4, b"poem")].concat();
        assert_eq!(
            Envelope::decode(&bad_kind),
            Err(EnvelopeError::InvalidField("kind"))
        );
        let not_nfc = [
            b"CXE2".to_vec(),
            tlv(1, b"record"),
            tlv(2, "e\u{301}".as_bytes()),
            tlv(3, b"user"),
        ]
        .concat();
        assert_eq!(
            Envelope::decode(&not_nfc),
            Err(EnvelopeError::NotNormalized("text"))
        );
    }

    #[test]
    fn spans_must_cover_text() {
        let mut e = Envelope::record("abcdef", "user");
        e.authorship_spans = vec![
            Span {
                start: 0,
                end: 2,
                author: SpanAuthor::Human,
            },
            Span {
                start: 2,
                end: 6,
                author: SpanAuthor::Quoted,
            },
        ];
        let b = e.encode().unwrap_or_default();
        assert_eq!(Envelope::decode(&b).ok(), Some(e.clone()));
        e.authorship_spans[1].end = 5;
        assert_eq!(e.encode(), Err(EnvelopeError::Spans));
    }

    #[test]
    fn system_text_is_sorted_pairs() {
        let e = Envelope::system(
            "genesis",
            &[
                ("timezone", "Europe/Zurich".into()),
                ("app_version", "1.0.0".into()),
            ],
        );
        assert_eq!(e.text, "app_version=1.0.0\ntimezone=Europe/Zurich");
        assert!(e.encode().is_ok());
    }
}
