//! Frozen copy of the prototype's proof format `cortex-proof/1` (06 §3.5 point 4). Hashing here
//! must never change: it is what existing v1 proofs were made with.

use crate::proof::{AttestationReport, Check, Outcome, Report, Status};
use crate::{merkle, tsa};
use base64::Engine;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

type Hash = [u8; 32];

fn normalize_text(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").nfc().collect()
}

fn write_canonical(v: &Value, out: &mut String) {
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => out.push_str(&v.to_string()),
        Value::String(s) => out.push_str(&Value::String(normalize_text(s)).to_string()),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push(':');
                if let Some(x) = m.get(*k) {
                    write_canonical(x, out);
                }
            }
            out.push('}');
        }
    }
}

/// v1 canonical JSON.
#[must_use]
pub fn canonical_json(v: &Value) -> String {
    let mut s = String::new();
    write_canonical(v, &mut s);
    s
}

/// v1 `content_hash = SHA-256(salt ‖ canonical_json(content))`.
#[must_use]
pub fn content_hash(salt: &Hash, content: &Value) -> Hash {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(canonical_json(content).as_bytes());
    h.finalize().into()
}

/// v1 chained fields.
#[derive(Debug, Clone, Deserialize, PartialEq, serde::Serialize)]
pub struct EntryFields {
    /// seq
    pub seq: u64,
    /// id
    pub entry_id: String,
    /// RFC 3339 text
    pub sealed_at: String,
    /// op
    pub op: String,
    /// author
    pub author: String,
    /// reaction
    #[serde(default)]
    pub reaction: Option<String>,
    /// refers
    #[serde(default)]
    pub refers_to_seq: Option<u64>,
}

fn lp(h: &mut Sha256, s: &str) {
    h.update(u32::try_from(s.len()).unwrap_or(u32::MAX).to_be_bytes());
    h.update(s.as_bytes());
}

/// v1 `entry_hash`.
#[must_use]
pub fn entry_hash(prev: &Hash, f: &EntryFields, ch: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(b"cortex/entry/v1");
    h.update(prev);
    h.update(f.seq.to_be_bytes());
    lp(&mut h, &f.entry_id);
    lp(&mut h, &f.sealed_at);
    lp(&mut h, &f.op);
    lp(&mut h, &f.author);
    lp(&mut h, f.reaction.as_deref().unwrap_or(""));
    lp(
        &mut h,
        &f.refers_to_seq.map(|x| x.to_string()).unwrap_or_default(),
    );
    h.update(ch);
    h.finalize().into()
}

/// v1 `fingerprint = SHA-256(block_salt ‖ merkle_root)`.
#[must_use]
pub fn fingerprint(salt: &Hash, root: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(root);
    h.finalize().into()
}

#[derive(Deserialize)]
struct ProofEntry {
    #[serde(flatten)]
    fields: EntryFields,
    prev_hash: String,
    content_hash: String,
    entry_hash: String,
}

#[derive(Deserialize)]
struct ProofBlock {
    day: String,
    size: u64,
    leaf_index: u64,
    merkle_path: Vec<String>,
    merkle_root: String,
    block_salt: String,
    fingerprint: String,
}

#[derive(Deserialize)]
struct ProofStamp {
    service: String,
    token_b64: String,
}

#[derive(Deserialize)]
struct Proof {
    format: String,
    entry: ProofEntry,
    #[serde(default)]
    content: Option<Value>,
    #[serde(default)]
    salt: Option<String>,
    block: ProofBlock,
    #[serde(default)]
    stamps: Vec<ProofStamp>,
}

fn h32(s: &str) -> Result<Hash, String> {
    crate::hash::hex32(s).ok_or_else(|| "expected 32 bytes of hex".to_string())
}

/// Verify a v1 proof (JSON). The v1 token is checked against the v1 fingerprint itself.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "frozen prototype logic, kept in one place"
)]
pub fn verify_json(bytes: &[u8], extra: &[tsa::Anchor]) -> Report {
    let mut checks = Vec::new();
    let mut push = |id: &str, r: Result<String, String>| {
        let (status, detail) = match r {
            Ok(d) => (Status::Ok, d),
            Err(d) => (Status::Fail, d),
        };
        checks.push(Check {
            id: id.into(),
            status,
            detail,
        });
    };
    let p: Proof = match serde_json::from_slice::<Value>(bytes) {
        Ok(v) if v.get("format").and_then(Value::as_str) == Some("cortex-proof/1") => {
            match serde_json::from_value(v) {
                Ok(p) => p,
                Err(e) => {
                    push("P1", Err(format!("not a valid v1 proof: {e}")));
                    return Report {
                        result: Outcome::Invalid,
                        checks,
                        existed_no_later_than: None,
                        attestations: vec![],
                        content_revealed: false,
                    };
                }
            }
        }
        Ok(_) => {
            push("P2", Err("unknown proof format or version".into()));
            return Report {
                result: Outcome::Unsupported,
                checks,
                existed_no_later_than: None,
                attestations: vec![],
                content_revealed: false,
            };
        }
        Err(e) => {
            push("P1", Err(format!("not a ZIP package and not JSON: {e}")));
            return Report {
                result: Outcome::Unreadable,
                checks,
                existed_no_later_than: None,
                attestations: vec![],
                content_revealed: false,
            };
        }
    };
    push("P2", Ok(format!("{} (prototype format)", p.format)));
    let revealed = p.content.is_some() && p.salt.is_some();
    if let (Some(c), Some(s)) = (&p.content, &p.salt) {
        push(
            "P3",
            (|| {
                let ok = content_hash(&h32(s)?, c) == h32(&p.entry.content_hash)?;
                if ok {
                    Ok("revealed text matches the sealed content hash".to_string())
                } else {
                    Err("text does not match the sealed hash".to_string())
                }
            })(),
        );
    }
    push(
        "P4",
        (|| {
            let eh = entry_hash(
                &h32(&p.entry.prev_hash)?,
                &p.entry.fields,
                &h32(&p.entry.content_hash)?,
            );
            if hex::encode(eh) == p.entry.entry_hash {
                Ok(format!("entry #{} recomputes", p.entry.fields.seq))
            } else {
                Err("entry hash does not recompute".to_string())
            }
        })(),
    );
    push(
        "P5",
        (|| {
            // v1 leaves are the raw entry hashes, same RFC 9162 tree.
            let leaf = merkle::leaf(&h32(&p.entry.entry_hash)?);
            let path = p
                .block
                .merkle_path
                .iter()
                .map(|x| h32(x))
                .collect::<Result<Vec<_>, _>>()?;
            if merkle::verify_path(
                p.block.leaf_index,
                p.block.size,
                &leaf,
                &path,
                &h32(&p.block.merkle_root)?,
            ) {
                Ok(format!(
                    "leaf {} of {} in block {}",
                    p.block.leaf_index + 1,
                    p.block.size,
                    p.block.day
                ))
            } else {
                Err("entry is not in this block".to_string())
            }
        })(),
    );
    push(
        "P6",
        (|| {
            if hex::encode(fingerprint(
                &h32(&p.block.block_salt)?,
                &h32(&p.block.merkle_root)?,
            )) == p.block.fingerprint
            {
                Ok(p.block.fingerprint.clone())
            } else {
                Err("fingerprint does not recompute".to_string())
            }
        })(),
    );
    let mut anchors = tsa::pinned_anchors();
    anchors.extend(extra.iter().cloned());
    let mut atts = Vec::new();
    for s in &p.stamps {
        let r = (|| {
            if s.service != "rfc3161" {
                return Err(format!("unsupported stamp service {}", s.service));
            }
            let tok = base64::engine::general_purpose::STANDARD
                .decode(&s.token_b64)
                .map_err(|e| e.to_string())?;
            let fp = h32(&p.block.fingerprint)?;
            let v = tsa::verify_token(&tok, &fp, None, &anchors).map_err(|e| e.to_string())?;
            atts.push(AttestationReport {
                kind: "rfc3161".into(),
                service: v.anchor_service.clone(),
                time: v.gen_time_rfc3339.clone(),
                unix: v.gen_time,
                bitcoin_height: None,
            });
            Ok(format!(
                "RFC 3161 · {} · signed by {}",
                v.gen_time_rfc3339, v.signer
            ))
        })();
        push("P8", r);
    }
    atts.sort_by_key(|a| a.unix);
    let failed = checks.iter().any(|c| c.status == Status::Fail);
    let result = if failed {
        Outcome::Invalid
    } else if atts.is_empty() {
        Outcome::Incomplete
    } else {
        Outcome::Valid
    };
    Report {
        result,
        existed_no_later_than: atts.first().map(|a| a.time.clone()),
        attestations: atts,
        checks,
        content_revealed: revealed,
    }
}
