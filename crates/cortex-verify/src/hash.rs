//! Hash constructions of ledger v2 (spec/06 §1.3, §1.6, §1.7, §2.5). Byte-exact with
//! `reference/ref.py`; every function here is part of the public proof format.

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

/// A SHA-256 value.
pub type Hash = [u8; 32];

/// `prev_hash` of the genesis entry.
pub const ZERO: Hash = [0u8; 32];

const T_CONTENT: &[u8] = b"cortex:content:v2\0";
const T_ENTRY: &[u8] = b"cortex:entry:v2\0";
const T_FP: &[u8] = b"cortex:fingerprint:v2\0";

/// `H(x)`: SHA-256.
#[must_use]
pub fn sha256(data: &[u8]) -> Hash {
    Sha256::digest(data).into()
}

/// Text normalization of 06 §1.3 steps 2–4: drop a leading BOM, CRLF/CR to LF, Unicode NFC.
/// Nothing else is changed (no trimming).
#[must_use]
pub fn normalize(text: &str) -> String {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let t = t.replace("\r\n", "\n").replace('\r', "\n");
    t.nfc().collect()
}

/// 06 §1.3 step 1 + [`normalize`]: invalid UTF-8 becomes U+FFFD first.
#[must_use]
pub fn normalize_bytes(raw: &[u8]) -> String {
    normalize(&String::from_utf8_lossy(raw))
}

fn lp(h: &mut Sha256, b: &[u8]) {
    // Lengths above u32 never occur: envelopes are capped at 16 MiB of text (06 §1.4).
    let len = u32::try_from(b.len()).unwrap_or(u32::MAX);
    h.update(len.to_be_bytes());
    h.update(b);
}

/// `content_hash = H("cortex:content:v2\0" ‖ salt ‖ envelope)`.
#[must_use]
pub fn content_hash(salt: &[u8; 32], envelope: &[u8]) -> Hash {
    let mut h = Sha256::new();
    h.update(T_CONTENT);
    h.update(salt);
    h.update(envelope);
    h.finalize().into()
}

/// All inputs of `entry_hash` (06 §1.7).
#[derive(Debug, Clone, Copy)]
pub struct EntryInput<'a> {
    /// `entry_hash` of the previous entry, [`ZERO`] for the genesis.
    pub prev_hash: &'a Hash,
    /// Sequence number, starting at 1.
    pub seq: u64,
    /// Sealing time in µs since the epoch (UTC).
    pub sealed_at_us: i64,
    /// `human` | `machine` | `quoted` | `system`.
    pub author: &'a str,
    /// The entry's content hash.
    pub content_hash: &'a Hash,
    /// `add` | `amend` | `tombstone` | `outcome`.
    pub op: &'a str,
    /// Referenced earlier entry.
    pub refers_to_seq: Option<u64>,
    /// `kept` | `rejected` | `revised` | `followed`.
    pub reaction: Option<&'a str>,
    /// Date claimed by the source, µs.
    pub claimed_at_us: Option<i64>,
    /// Stable entry id (`led_…`).
    pub entry_id: &'a str,
}

/// `entry_hash` of 06 §1.7.
#[must_use]
pub fn entry_hash(e: &EntryInput<'_>) -> Hash {
    let mut h = Sha256::new();
    h.update(T_ENTRY);
    h.update(e.prev_hash);
    h.update(e.seq.to_be_bytes());
    h.update(e.sealed_at_us.to_be_bytes());
    lp(&mut h, e.author.as_bytes());
    h.update(e.content_hash);
    lp(&mut h, e.op.as_bytes());
    match e.refers_to_seq {
        None => h.update([0u8]),
        Some(v) => {
            h.update([1u8]);
            h.update(v.to_be_bytes());
        }
    }
    match e.reaction {
        None => h.update([0u8]),
        Some(v) => {
            h.update([1u8]);
            lp(&mut h, v.as_bytes());
        }
    }
    match e.claimed_at_us {
        None => h.update([0u8]),
        Some(v) => {
            h.update([1u8]);
            h.update(v.to_be_bytes());
        }
    }
    lp(&mut h, e.entry_id.as_bytes());
    h.finalize().into()
}

/// `fingerprint = H("cortex:fingerprint:v2\0" ‖ block_salt ‖ merkle_root)`.
#[must_use]
pub fn fingerprint(block_salt: &[u8; 32], merkle_root: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(T_FP);
    h.update(block_salt);
    h.update(merkle_root);
    h.finalize().into()
}

/// The value that is publicly stamped: `H(fingerprint)` (06 §2.5, §4.1).
#[must_use]
pub fn stamped_digest(fingerprint: &Hash) -> Hash {
    sha256(fingerprint)
}

/// Parse 64 lowercase or uppercase hex characters into a hash.
#[must_use]
pub fn hex32(s: &str) -> Option<Hash> {
    let v = hex::decode(s).ok()?;
    v.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_rules() {
        assert_eq!(normalize("\u{feff}a\r\nb\rc"), "a\nb\nc");
        assert_eq!(normalize("Cafe\u{301}"), "Caf\u{e9}");
        let once = normalize("x\r\n\u{feff}y e\u{301} ");
        assert_eq!(normalize(&once), once, "idempotent");
        assert_eq!(normalize(" keep  spaces \n"), " keep  spaces \n");
        assert_eq!(normalize_bytes(b"a\xffb"), "a\u{fffd}b");
    }
}
