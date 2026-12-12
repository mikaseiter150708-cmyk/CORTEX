//! Proof export (06 §5): one entry → deterministic `proof.zip` that `cortex-verify` checks
//! without CORTEX. Refuses open blocks and days with a red verify finding.

use crate::error::{Error, Result};
use base64::Engine;
use cortex_verify::envelope::Envelope;
use cortex_verify::hash::{self, Hash};
use cortex_verify::merkle;
use cortex_verify::proof::{
    BlockJson, ContentJson, EntryJson, MerkleJson, ProofJson, TimestampJson,
};
use rusqlite::{Connection, OptionalExtension};

/// Variant of 06 §5.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Content revealed.
    Reveal,
    /// Only the content hash.
    Sealed,
}

/// The exported package.
#[derive(Debug, Clone)]
pub struct Exported {
    /// `cortex-proof-<day>-<last 8 of entry_id>.zip`
    pub file_name: String,
    /// Zip bytes.
    pub bytes: Vec<u8>,
    /// The block has at least one confirmed stamp.
    pub stamped: bool,
}

type EntryRow = (
    String,
    String,
    String,
    Option<String>,
    Option<i64>,
    i64,
    Option<i64>,
    Vec<u8>,
    Vec<u8>,
    Vec<u8>,
    Option<Vec<u8>>,
);
type BlockRow = (
    String,
    String,
    i64,
    Option<i64>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    String,
);
type StampRow = (
    String,
    String,
    String,
    Option<Vec<u8>>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<Vec<u8>>,
    Option<String>,
);

fn us_text(ms: i64) -> String {
    jiff::Timestamp::from_microsecond(ms * 1000)
        .map_or_else(|_| ms.to_string(), |t| format!("{t:.6}"))
}

fn h32(v: &[u8]) -> Hash {
    let mut h = [0u8; 32];
    if v.len() == 32 {
        h.copy_from_slice(v);
    }
    h
}

/// Build the proof for `seq`. `created_at_ms` is written into `proof.json` (pass a fixed value
/// to get byte-identical exports of the same state).
#[allow(
    clippy::too_many_lines,
    reason = "collects entry, block, path and stamps into one package"
)]
pub fn export(
    conn: &Connection,
    seq: u64,
    variant: Variant,
    created_at_ms: i64,
) -> Result<Exported> {
    let seq_i = i64::try_from(seq).map_err(|_| Error::Invalid("seq".into()))?;
    let row: Option<EntryRow> = conn
        .query_row(
            "SELECT entry_id, op, author, reaction, refers_to_seq, sealed_at, claimed_at, prev_hash, content_hash, entry_hash, salt
               FROM ledger_entries WHERE seq = ?1",
            [seq_i],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?)),
        )
        .optional()?;
    let (entry_id, op, author, reaction, refers, sealed_at, claimed_at, prev, ch, eh, salt) =
        row.ok_or_else(|| Error::NotFound(format!("seq_{seq}")))?;
    let envelope: Option<Vec<u8>> = conn
        .query_row(
            "SELECT envelope FROM ledger_payloads WHERE seq = ?1",
            [seq_i],
            |r| r.get(0),
        )
        .optional()?;
    let block: BlockRow = conn.query_row(
        "SELECT day, tz_name, first_seq, last_seq, merkle_root, block_salt, fingerprint, status FROM blocks
          WHERE first_seq <= ?1 AND (last_seq >= ?1 OR last_seq IS NULL) ORDER BY first_seq DESC LIMIT 1",
        [seq_i],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
    )?;
    let (day, tz, first, last, root, bsalt, fp, status) = block;
    if status == "open" {
        return Err(Error::Invalid(
            "proof_not_ready: this entry is sealed tonight at 00:00".into(),
        ));
    }
    let red: Option<String> = conn
        .query_row(
            "SELECT d.status FROM ledger_verify_days d JOIN ledger_verifications v ON v.id = d.verification_id
              WHERE d.day = ?1 ORDER BY v.id DESC LIMIT 1",
            [&day],
            |r| r.get(0),
        )
        .optional()?;
    if red.as_deref() == Some("broken") {
        return Err(Error::Invalid(
            "This day failed verification. A proof would not hold.".into(),
        ));
    }
    let last = last.ok_or_else(|| Error::Invalid("sealed block without last_seq".into()))?;
    let leaves: Vec<Hash> = {
        let mut st = conn.prepare(
            "SELECT entry_hash FROM ledger_entries WHERE seq BETWEEN ?1 AND ?2 ORDER BY seq",
        )?;
        let rows = st.query_map([first, last], |r| r.get::<_, Vec<u8>>(0))?;
        rows.map(|r| r.map(|v| h32(&v)))
            .collect::<std::result::Result<_, _>>()?
    };
    let index =
        usize::try_from(seq_i - first).map_err(|_| Error::Invalid("seq before block".into()))?;
    let root = h32(&root.unwrap_or_default());
    let fp = h32(&fp.unwrap_or_default());
    if merkle::mth(&leaves) != root {
        return Err(Error::Invalid(
            "This day failed verification. A proof would not hold.".into(),
        ));
    }
    let reveal = variant == Variant::Reveal && salt.is_some() && envelope.is_some();
    let content = match (&envelope, reveal) {
        (Some(e), true) => Some(ContentJson::from_envelope(
            &Envelope::decode(e).map_err(|e| Error::Invalid(e.to_string()))?,
        )),
        _ => None,
    };
    let entry = EntryJson {
        entry_id: entry_id.clone(),
        seq,
        op,
        author,
        reaction,
        refers_to_seq: refers.map(|r| u64::try_from(r).unwrap_or(0)),
        sealed_at_us: sealed_at * 1000,
        sealed_at: us_text(sealed_at),
        claimed_at_us: claimed_at.map(|c| c * 1000),
        claimed_at: claimed_at.map(us_text),
        prev_hash: hex::encode(prev),
        content_hash: hex::encode(ch),
        entry_hash: hex::encode(eh),
        salt: if reveal {
            salt.as_ref().map(hex::encode)
        } else {
            None
        },
        envelope_b64: if reveal {
            envelope
                .as_ref()
                .map(|e| base64::engine::general_purpose::STANDARD.encode(e))
        } else {
            None
        },
        content,
    };
    let mut files: Vec<(String, Vec<u8>)> = vec![("block/fingerprint.bin".into(), fp.to_vec())];
    let mut timestamps = Vec::new();
    let mut stamped = false;
    let stamps: Vec<StampRow> = {
        let mut st = conn.prepare(
            "SELECT service, provider, status, token, attested_time, bitcoin_height, bitcoin_block_hash, bitcoin_header, tsa_chain_pem
               FROM block_timestamps WHERE day = ?1 AND status IN ('pending','confirmed') ORDER BY service DESC, provider",
        )?;
        let rows = st.query_map([&day], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for (service, provider, st, token, attested, height, bhash, header, chain) in stamps {
        let Some(token) = token else { continue };
        stamped |= st == "confirmed";
        if service == "rfc3161" {
            let f = format!("block/tsa-{provider}.tsr");
            files.push((f.clone(), token));
            let chain_file = chain.map(|c| {
                let n = format!("block/tsa-{provider}-chain.pem");
                files.push((n.clone(), c.into_bytes()));
                n
            });
            timestamps.push(TimestampJson {
                kind: "rfc3161".into(),
                service: provider,
                file: f,
                chain_file,
                status: st,
                attested_time: attested.map(us_text),
                bitcoin: None,
                renews: None,
            });
        } else {
            files.push(("block/fingerprint.bin.ots".into(), token));
            let bitcoin = match (height, bhash, header) {
                (Some(h), Some(bh), Some(hdr)) => {
                    let n = format!("block/bitcoin-{h}.hdr");
                    files.push((n.clone(), hdr));
                    Some(cortex_verify::proof::BitcoinJson {
                        height: u64::try_from(h).unwrap_or(0),
                        block_hash: bh,
                        header_file: n,
                    })
                }
                _ => None,
            };
            timestamps.push(TimestampJson {
                kind: "opentimestamps".into(),
                service: "opentimestamps".into(),
                file: "block/fingerprint.bin.ots".into(),
                chain_file: None,
                status: st,
                attested_time: attested.map(us_text),
                bitcoin,
                renews: None,
            });
        }
    }
    let stamped_digest = hash::stamped_digest(&fp);
    let first_u = u64::try_from(first).unwrap_or(0);
    let last_u = u64::try_from(last).unwrap_or(0);
    let mut json = ProofJson {
        format: "cortex-proof".into(),
        version: 2,
        variant: if reveal {
            "reveal".into()
        } else {
            "sealed".into()
        },
        created_at: jiff::Timestamp::from_millisecond(created_at_ms)
            .map_or_else(|_| String::new(), |t| t.to_string()),
        created_by: format!("CORTEX {} (macOS)", crate::VERSION),
        entry,
        merkle: MerkleJson {
            algorithm: "rfc9162-sha256".into(),
            tree_size: last_u - first_u + 1,
            leaf_index: seq - first_u,
            audit_path: merkle::path(index, &leaves)
                .iter()
                .map(hex::encode)
                .collect(),
            root: hex::encode(root),
        },
        block: BlockJson {
            day: day.clone(),
            timezone: tz,
            first_seq: first_u,
            last_seq: last_u,
            block_salt: hex::encode(bsalt.unwrap_or_default()),
            fingerprint: hex::encode(fp),
            stamped_digest: hex::encode(stamped_digest),
        },
        timestamps,
        files: serde_json::Map::new(),
    };
    // the entry's own witnesses (17 B3, test 9): checked by cortex-verify and by verify.py
    files.extend(crate::witness::for_proof(conn, seq_i)?);
    let pdf = crate::certificate::render(&json);
    files.push(("certificate.pdf".into(), pdf));
    files.push((
        "verify.py".into(),
        cortex_verify::VERIFY_PY.as_bytes().to_vec(),
    ));
    files.push((
        "README.txt".into(),
        cortex_verify::README_TXT.as_bytes().to_vec(),
    ));
    let bytes = cortex_verify::proof::build_zip(&mut json, &files)?;
    let tail: String = entry_id
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Ok(Exported {
        file_name: format!("cortex-proof-{day}-{tail}.zip"),
        bytes,
        stamped,
    })
}
