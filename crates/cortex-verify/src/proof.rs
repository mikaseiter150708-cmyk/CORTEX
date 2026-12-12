//! Proof package v2 (`cortex-proof`, 06 §5): the `proof.json` model, deterministic `proof.zip`
//! writing, and the checks P1–P9 of `cortex-verify` (06 §5.5).

use crate::envelope::Envelope;
use crate::hash::{self, hex32, Hash};
use crate::{merkle, ots, tsa};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

/// Format name.
pub const FORMAT: &str = "cortex-proof";
/// Largest unpacked package (P1).
pub const MAX_UNPACKED: u64 = 10 * 1024 * 1024;
const MAX_ENTRIES: usize = 64;

/// `proof.json` (06 §5.3). Field order is the serialization order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ProofJson {
    /// Always `cortex-proof`.
    pub format: String,
    /// Always 2.
    pub version: u32,
    /// `reveal` or `sealed`.
    pub variant: String,
    /// RFC 3339.
    pub created_at: String,
    /// e.g. `CORTEX 0.1.0 (macOS)`.
    pub created_by: String,
    /// The entry.
    pub entry: EntryJson,
    /// Inclusion proof.
    pub merkle: MerkleJson,
    /// The day block.
    pub block: BlockJson,
    /// Stamps.
    pub timestamps: Vec<TimestampJson>,
    /// File name → SHA-256 of every other file.
    pub files: serde_json::Map<String, serde_json::Value>,
}

/// `proof.json.entry`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EntryJson {
    /// `led_…`
    pub entry_id: String,
    /// Sequence.
    pub seq: u64,
    /// Operation.
    pub op: String,
    /// Author.
    pub author: String,
    /// Reaction.
    #[serde(default)]
    pub reaction: Option<String>,
    /// Referenced seq.
    #[serde(default)]
    pub refers_to_seq: Option<u64>,
    /// µs, normative.
    pub sealed_at_us: i64,
    /// RFC 3339 with 6 decimals.
    pub sealed_at: String,
    /// µs.
    #[serde(default)]
    pub claimed_at_us: Option<i64>,
    /// RFC 3339.
    #[serde(default)]
    pub claimed_at: Option<String>,
    /// hex
    pub prev_hash: String,
    /// hex
    pub content_hash: String,
    /// hex
    pub entry_hash: String,
    /// reveal only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salt: Option<String>,
    /// reveal only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope_b64: Option<String>,
    /// reveal only, readable copy
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<ContentJson>,
}

/// Readable copy of the envelope fields.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct ContentJson {
    /// 0x01
    pub payload_type: String,
    /// 0x02
    pub text: String,
    /// 0x03
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    /// 0x04
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// 0x05
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<String>,
    /// 0x06
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// 0x07
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 0x08
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_sha256: Option<String>,
    /// 0x09
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// 0x0A
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_entry_id: Option<String>,
    /// 0x0B
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// 0x0C as `[start, end, "human"|"machine"|"quoted"]`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorship_spans: Option<Vec<(u32, u32, String)>>,
}

impl ContentJson {
    /// Readable copy of an envelope.
    #[must_use]
    pub fn from_envelope(e: &Envelope) -> Self {
        Self {
            payload_type: e.payload_type.clone(),
            text: e.text.clone(),
            speaker: e.speaker.clone(),
            kind: e.kind.clone(),
            source_kind: e.source_kind.clone(),
            client: e.client.clone(),
            title: e.title.clone(),
            file_sha256: e.file_sha256.map(hex::encode),
            reason: e.reason.clone(),
            target_entry_id: e.target_entry_id.clone(),
            result: e.result.clone(),
            authorship_spans: (!e.authorship_spans.is_empty()).then(|| {
                e.authorship_spans
                    .iter()
                    .map(|s| (s.start, s.end, s.author.name().to_string()))
                    .collect()
            }),
        }
    }
}

/// `proof.json.merkle`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MerkleJson {
    /// `rfc9162-sha256`
    pub algorithm: String,
    /// Entries in the block.
    pub tree_size: u64,
    /// `seq - first_seq`.
    pub leaf_index: u64,
    /// hex hashes
    pub audit_path: Vec<String>,
    /// hex
    pub root: String,
}

/// `proof.json.block`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BlockJson {
    /// `YYYY-MM-DD`
    pub day: String,
    /// IANA zone of the ledger.
    pub timezone: String,
    /// First seq.
    pub first_seq: u64,
    /// Last seq.
    pub last_seq: u64,
    /// hex
    pub block_salt: String,
    /// hex
    pub fingerprint: String,
    /// hex
    pub stamped_digest: String,
}

/// One stamp.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TimestampJson {
    /// `opentimestamps` | `rfc3161` | `rfc3161-renewal`
    #[serde(rename = "type")]
    pub kind: String,
    /// Service id.
    pub service: String,
    /// File in the package.
    pub file: String,
    /// Chain PEM file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_file: Option<String>,
    /// `pending` | `confirmed`
    pub status: String,
    /// RFC 3339.
    #[serde(default)]
    pub attested_time: Option<String>,
    /// Bitcoin facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitcoin: Option<BitcoinJson>,
    /// Renewed token file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renews: Option<String>,
}

/// Bitcoin attestation facts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BitcoinJson {
    /// Height.
    pub height: u64,
    /// Display hash.
    pub block_hash: String,
    /// `block/bitcoin-<h>.hdr`
    pub header_file: String,
}

/// A `cortex-reveal` file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RevealJson {
    /// `cortex-reveal`
    pub format: String,
    /// 2
    pub version: u32,
    /// Entry.
    pub entry_id: String,
    /// hex
    pub content_hash: String,
    /// hex
    pub salt: String,
    /// b64
    pub envelope_b64: String,
}

fn is_stored(name: &str) -> bool {
    [".bin", ".hdr", ".tsr", ".ots", ".pdf"]
        .iter()
        .any(|e| name.ends_with(e))
}

/// Write a deterministic `proof.zip` (06 §5.2): `proof.json` first, then `files` in the given
/// order; every file's SHA-256 is entered into `json.files`.
pub fn build_zip(json: &mut ProofJson, files: &[(String, Vec<u8>)]) -> std::io::Result<Vec<u8>> {
    json.files = files
        .iter()
        .map(|(n, b)| {
            (
                n.clone(),
                serde_json::Value::String(hex::encode(hash::sha256(b))),
            )
        })
        .collect();
    let mut body = serde_json::to_string_pretty(json).map_err(std::io::Error::other)?;
    body.push('\n');
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut all: Vec<(&str, &[u8])> = vec![("proof.json", body.as_bytes())];
    all.extend(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    for (name, data) in all {
        let opts = zip::write::SimpleFileOptions::default()
            .last_modified_time(zip::DateTime::default())
            .unix_permissions(0o644);
        let opts = if is_stored(name) {
            opts.compression_method(zip::CompressionMethod::Stored)
        } else {
            opts.compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(9))
        };
        w.start_file(name, opts).map_err(std::io::Error::other)?;
        w.write_all(data)?;
    }
    Ok(w.finish().map_err(std::io::Error::other)?.into_inner())
}

/// Status of one check line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    /// Passed.
    Ok,
    /// Failed: the proof does not hold.
    Fail,
    /// Not checked (offline, not applicable).
    Skip,
    /// Waiting for confirmation.
    Pending,
}

impl Status {
    /// Text label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Fail => "FAIL",
            Self::Skip => "SKIP",
            Self::Pending => "PENDING",
        }
    }
}

/// One check line.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// `P1` … `P9`.
    pub id: String,
    /// Result.
    pub status: Status,
    /// Plain-English detail (no content of the entry).
    pub detail: String,
}

/// A confirmed attestation.
#[derive(Debug, Clone, Serialize)]
pub struct AttestationReport {
    /// `rfc3161` or `opentimestamps`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Service.
    pub service: String,
    /// Conservative "existed no later than", RFC 3339.
    pub time: String,
    /// Same as unix seconds.
    #[serde(skip)]
    pub unix: i64,
    /// Bitcoin height, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitcoin_height: Option<u64>,
}

/// Overall result and exit code (06 §5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// Exit 0.
    Valid,
    /// Exit 1.
    Invalid,
    /// Exit 2: pending, offline or no stamp.
    Incomplete,
    /// Exit 3.
    Unreadable,
    /// Exit 4.
    Unsupported,
}

impl Outcome {
    /// Process exit code.
    #[must_use]
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Valid => 0,
            Self::Invalid => 1,
            Self::Incomplete => 2,
            Self::Unreadable => 3,
            Self::Unsupported => 4,
        }
    }
}

/// The full report (`--json` output).
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Result.
    pub result: Outcome,
    /// Check lines.
    pub checks: Vec<Check>,
    /// Earliest proven time.
    pub existed_no_later_than: Option<String>,
    /// Confirmed attestations.
    pub attestations: Vec<AttestationReport>,
    /// Whether the content was revealed and matched.
    pub content_revealed: bool,
}

/// Where Bitcoin headers come from in `--online` mode.
pub trait HeaderSource {
    /// Name for messages.
    fn name(&self) -> String;
    /// Block hash (display hex) at a height.
    fn block_hash(&self, height: u64) -> Result<String, String>;
    /// 80-byte header for a block hash.
    fn header(&self, hash: &str) -> Result<Vec<u8>, String>;
    /// Current chain height.
    fn tip(&self) -> Result<u64, String>;
}

/// An Esplora-compatible explorer (`blockstream.info/api`, `mempool.space/api`).
pub struct Esplora(pub String);

impl Esplora {
    fn get(&self, path: &str) -> Result<String, String> {
        ureq::get(&format!("{}{path}", self.0))
            .set(
                "User-Agent",
                concat!("cortex-verify/", env!("CARGO_PKG_VERSION")),
            )
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .map_err(|e| e.to_string())?
            .into_string()
            .map_err(|e| e.to_string())
    }
}

impl HeaderSource for Esplora {
    fn name(&self) -> String {
        self.0.clone()
    }
    fn block_hash(&self, height: u64) -> Result<String, String> {
        Ok(self
            .get(&format!("/block-height/{height}"))?
            .trim()
            .to_string())
    }
    fn header(&self, hash: &str) -> Result<Vec<u8>, String> {
        hex::decode(self.get(&format!("/block/{hash}/header"))?.trim()).map_err(|e| e.to_string())
    }
    fn tip(&self) -> Result<u64, String> {
        self.get("/blocks/tip/height")?
            .trim()
            .parse()
            .map_err(|e: std::num::ParseIntError| e.to_string())
    }
}

/// Default explorers (06 §4.3).
#[must_use]
pub fn default_explorers() -> Vec<Box<dyn HeaderSource>> {
    vec![
        Box::new(Esplora("https://blockstream.info/api".into())),
        Box::new(Esplora("https://mempool.space/api".into())),
    ]
}

/// Options of a verification run.
#[derive(Default)]
pub struct Options {
    /// `--reveal` file contents.
    pub reveal: Option<Vec<u8>>,
    /// `--text`: compare with the revealed text.
    pub text: Option<String>,
    /// Extra anchors (`--ca`).
    pub extra_anchors: Vec<tsa::Anchor>,
    /// `--online`: at least two header sources.
    pub online: Vec<Box<dyn HeaderSource>>,
}

struct Ctx {
    checks: Vec<Check>,
}

impl Ctx {
    fn push(&mut self, id: &str, status: Status, detail: impl Into<String>) {
        self.checks.push(Check {
            id: id.into(),
            status,
            detail: detail.into(),
        });
    }
    fn failed(&self) -> bool {
        self.checks.iter().any(|c| c.status == Status::Fail)
    }
}

/// Read a package from memory with the P1 limits. Returns file name → bytes in archive order.
pub fn read_package(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not a ZIP file: {e}"))?;
    if z.len() > MAX_ENTRIES {
        return Err("too many files in the package".into());
    }
    let mut out = Vec::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let f = z
            .by_index(i)
            .map_err(|e| format!("unreadable entry: {e}"))?;
        let name = f
            .name()
            .map_err(|e| format!("unreadable file name: {e}"))?
            .to_string();
        if name.starts_with('/')
            || name.contains("..")
            || name.contains('\\')
            || name.contains(':')
            || f.is_symlink()
        {
            return Err(format!("unsafe path in package: {name}"));
        }
        if f.is_dir() {
            continue;
        }
        let mut buf = Vec::new();
        let left = MAX_UNPACKED.saturating_sub(total);
        f.take(left + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("unreadable entry {name}: {e}"))?;
        total += buf.len() as u64;
        if total > MAX_UNPACKED {
            return Err("package unpacks to more than 10 MiB".into());
        }
        out.push((name, buf));
    }
    Ok(out)
}

fn h32(s: &str, what: &str) -> Result<Hash, String> {
    hex32(s).ok_or_else(|| format!("{what} is not a 32-byte hex value"))
}

fn fmt_us(us: i64) -> String {
    jiff::Timestamp::from_microsecond(us).map_or_else(|_| us.to_string(), |t| format!("{t:.6}"))
}

fn fmt_s(s: i64) -> String {
    jiff::Timestamp::from_second(s).map_or_else(|_| s.to_string(), |t| t.to_string())
}

/// Verify a package (zip bytes) or a v1 proof (JSON bytes).
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "the check lines P1–P9 and W1 in their order, one place"
)]
pub fn verify(bytes: &[u8], opts: &Options) -> Report {
    let mut cx = Ctx { checks: Vec::new() };
    let empty = |result, checks| Report {
        result,
        checks,
        existed_no_later_than: None,
        attestations: vec![],
        content_revealed: false,
    };
    if !bytes.starts_with(b"PK") {
        return crate::v1::verify_json(bytes, &opts.extra_anchors);
    }
    let files = match read_package(bytes) {
        Ok(f) => f,
        Err(e) => {
            cx.push("P1", Status::Fail, e);
            return empty(Outcome::Unreadable, cx.checks);
        }
    };
    let get = |n: &str| {
        files
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.as_slice())
    };
    let Some(pj) = get("proof.json") else {
        cx.push("P1", Status::Fail, "proof.json is missing");
        return empty(Outcome::Unreadable, cx.checks);
    };
    let raw: serde_json::Value = match serde_json::from_slice(pj) {
        Ok(v) => v,
        Err(e) => {
            cx.push("P1", Status::Fail, format!("proof.json is not JSON: {e}"));
            return empty(Outcome::Unreadable, cx.checks);
        }
    };
    if raw.get("format").and_then(|v| v.as_str()) != Some(FORMAT)
        || raw.get("version").and_then(serde_json::Value::as_u64) != Some(2)
    {
        cx.push("P2", Status::Fail, "not a cortex-proof version 2 package");
        return empty(Outcome::Unsupported, cx.checks);
    }
    let p: ProofJson = match serde_json::from_value(raw) {
        Ok(p) => p,
        Err(e) => {
            cx.push(
                "P1",
                Status::Fail,
                format!("proof.json does not follow the schema: {e}"),
            );
            return empty(Outcome::Invalid, cx.checks);
        }
    };
    // P1: file list and hashes
    let mut p1 = Ok(());
    for (name, data) in &files {
        if name == "proof.json" {
            continue;
        }
        match p.files.get(name).and_then(|v| v.as_str()) {
            Some(h) if h == hex::encode(hash::sha256(data)) => {}
            Some(_) => p1 = Err(format!("{name} does not match its hash in proof.json")),
            None => p1 = Err(format!("{name} is not listed in proof.json")),
        }
    }
    for name in p.files.keys() {
        if get(name).is_none() {
            p1 = Err(format!("{name} is listed but missing"));
        }
    }
    match p1 {
        Ok(()) => cx.push(
            "P1",
            Status::Ok,
            format!("package intact, {} files", files.len()),
        ),
        Err(e) => cx.push("P1", Status::Fail, e),
    }
    cx.push("P2", Status::Ok, "cortex-proof version 2");
    let content_revealed = check_content(&p, opts, &mut cx);
    check_chain(&p, &mut cx);
    let fp = check_block(&p, get("block/fingerprint.bin"), &mut cx);
    let mut atts = Vec::new();
    if let Some(fp) = fp {
        let digest = hash::stamped_digest(&fp);
        check_stamps(&p, &digest, &get, opts, &mut cx, &mut atts);
    }
    check_witnesses(&p, &get, &mut cx);
    atts.sort_by_key(|a| a.unix);
    let result = if cx.failed() {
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
        checks: cx.checks,
        content_revealed,
    }
}

/// W1 (17 B3, test 9): the entry's own witnesses in `witnesses/witnesses.json`, checked again from
/// the package alone. A co-signature is checked against the entry hash of this proof with the key
/// it names; a DKIM witness against the archived mail and key record. A witness CORTEX recorded as
/// valid that does not check out here fails the package; one recorded as not valid is only listed
/// (it never counted). Kinds that need what the package does not carry (a Git repository, another
/// device) are listed as not re-checkable.
fn check_witnesses<'a>(p: &ProofJson, get: &dyn Fn(&str) -> Option<&'a [u8]>, cx: &mut Ctx) {
    let Some(raw) = get("witnesses/witnesses.json") else {
        return;
    };
    let doc: serde_json::Value = match serde_json::from_slice(raw) {
        Ok(v) => v,
        Err(e) => {
            cx.push(
                "W1",
                Status::Fail,
                format!("witnesses.json is not JSON: {e}"),
            );
            return;
        }
    };
    let entry_hash = hex::decode(&p.entry.entry_hash).unwrap_or_default();
    let empty = Vec::new();
    for w in doc["witnesses"].as_array().unwrap_or(&empty) {
        let kind = w["kind"].as_str().unwrap_or("?");
        let recorded = w["valid"].as_bool();
        let checked: Option<Result<(), String>> = match kind {
            "person_signature" => {
                let key =
                    hex::decode(w["details"]["key"].as_str().unwrap_or("")).unwrap_or_default();
                let sig = hex::decode(w["signature"].as_str().unwrap_or("")).unwrap_or_default();
                let signed = w["details"]["signed"].as_str().unwrap_or("");
                Some(if signed == p.entry.entry_hash {
                    crate::witness::ed25519::verify(&key, &entry_hash, &sig)
                        .map_err(|e| e.to_string())
                } else {
                    Err("signed another entry hash".into())
                })
            }
            "dkim" => {
                let d = w["details"]["domain"].as_str().unwrap_or("");
                let sel = w["details"]["selector"].as_str().unwrap_or("");
                let key = doc["dkim_keys"]
                    .as_array()
                    .unwrap_or(&empty)
                    .iter()
                    .find(|k| {
                        k["domain"].as_str() == Some(d) && k["selector"].as_str() == Some(sel)
                    });
                match (w["file"].as_str().and_then(get), key) {
                    (Some(mail), Some(k)) => Some(
                        crate::witness::dkim::verify(mail, k["txt"].as_str().unwrap_or(""))
                            .map_err(|e| e.to_string()),
                    ),
                    _ => None,
                }
            }
            _ => None,
        };
        let who = match kind {
            "person_signature" => format!(
                "co-signature of {}",
                w["details"]["person"]
                    .as_str()
                    .unwrap_or("a trusted person")
            ),
            "dkim" => format!(
                "DKIM signature of {}",
                w["details"]["domain"].as_str().unwrap_or("a mail domain")
            ),
            other => other.replace('_', " "),
        };
        match (checked, recorded) {
            (Some(Ok(())), Some(true)) => cx.push("W1", Status::Ok, format!("{who}: valid")),
            (Some(Err(e)), Some(true)) => {
                cx.push(
                    "W1",
                    Status::Fail,
                    format!("{who}: recorded as valid, but {e}"),
                );
            }
            (Some(Ok(())), _) => cx.push(
                "W1",
                Status::Skip,
                format!("{who}: checks out here, but was recorded as not valid and did not count"),
            ),
            (Some(Err(_)), _) => cx.push(
                "W1",
                Status::Skip,
                format!("{who}: recorded as not valid, does not count"),
            ),
            (None, _) => cx.push(
                "W1",
                Status::Skip,
                format!("{who}: listed; checking it needs more than this package holds"),
            ),
        }
    }
}

fn check_content(p: &ProofJson, opts: &Options, cx: &mut Ctx) -> bool {
    let reveal: Option<RevealJson> = match &opts.reveal {
        Some(b) => match serde_json::from_slice(b) {
            Ok(r) => Some(r),
            Err(e) => {
                cx.push("P3", Status::Fail, format!("reveal file is not valid: {e}"));
                return false;
            }
        },
        None => None,
    };
    let (salt, env_b64, from_reveal) = match (&p.entry.salt, &p.entry.envelope_b64, &reveal) {
        (_, _, Some(r)) => {
            if r.format != "cortex-reveal"
                || r.version != 2
                || r.entry_id != p.entry.entry_id
                || r.content_hash != p.entry.content_hash
            {
                cx.push("P3", Status::Fail, "reveal file belongs to another entry");
                return false;
            }
            (r.salt.clone(), r.envelope_b64.clone(), true)
        }
        (Some(s), Some(e), None) => (s.clone(), e.clone(), false),
        (None, None, None) => {
            if p.variant == "sealed" && p.entry.content.is_none() {
                cx.push(
                    "P3",
                    Status::Skip,
                    "content sealed: the proof shows that an entry existed, not what it said",
                );
            } else {
                cx.push(
                    "P3",
                    Status::Fail,
                    "variant and content fields do not agree",
                );
            }
            return false;
        }
        _ => {
            cx.push("P3", Status::Fail, "salt and envelope must come together");
            return false;
        }
    };
    if !from_reveal && (p.variant != "reveal" || p.entry.content.is_none()) {
        cx.push(
            "P3",
            Status::Fail,
            "variant and content fields do not agree",
        );
        return false;
    }
    let r = (|| -> Result<String, String> {
        let salt = h32(&salt, "salt")?;
        let env = base64::engine::general_purpose::STANDARD
            .decode(env_b64)
            .map_err(|e| format!("envelope is not base64: {e}"))?;
        let decoded = Envelope::decode(&env).map_err(|e| format!("envelope invalid: {e}"))?;
        if hex::encode(hash::content_hash(&salt, &env)) != p.entry.content_hash {
            return Err("content does not match the sealed content hash".into());
        }
        if let Some(c) = &p.entry.content {
            if *c != ContentJson::from_envelope(&decoded) {
                return Err("readable content differs from the sealed envelope".into());
            }
        }
        if let Some(t) = &opts.text {
            if hash::normalize(t) != decoded.text {
                return Err("the given text differs from the sealed text".into());
            }
        }
        Ok(format!(
            "content matches the sealed hash ({} characters)",
            decoded.text.chars().count()
        ))
    })();
    match r {
        Ok(d) => {
            cx.push("P3", Status::Ok, d);
            true
        }
        Err(e) => {
            cx.push("P3", Status::Fail, e);
            false
        }
    }
}

#[allow(
    clippy::many_single_char_names,
    reason = "short names mirror the spec formulas"
)]
fn check_chain(p: &ProofJson, cx: &mut Ctx) {
    let e = &p.entry;
    let r = (|| -> Result<String, String> {
        if fmt_us(e.sealed_at_us) != e.sealed_at {
            return Err("sealed_at text does not match sealed_at_us".into());
        }
        if e.claimed_at_us.map(fmt_us) != e.claimed_at {
            return Err("claimed_at text does not match claimed_at_us".into());
        }
        let prev = h32(&e.prev_hash, "prev_hash")?;
        let ch = h32(&e.content_hash, "content_hash")?;
        let eh = hash::entry_hash(&hash::EntryInput {
            prev_hash: &prev,
            seq: e.seq,
            sealed_at_us: e.sealed_at_us,
            author: &e.author,
            content_hash: &ch,
            op: &e.op,
            refers_to_seq: e.refers_to_seq,
            reaction: e.reaction.as_deref(),
            claimed_at_us: e.claimed_at_us,
            entry_id: &e.entry_id,
        });
        if hex::encode(eh) != e.entry_hash {
            return Err("entry hash does not recompute".into());
        }
        Ok(format!("entry #{} recomputes", e.seq))
    })();
    match r {
        Ok(d) => cx.push("P4", Status::Ok, d),
        Err(d) => cx.push("P4", Status::Fail, d),
    }
    let m = &p.merkle;
    let r = (|| -> Result<String, String> {
        if m.algorithm != "rfc9162-sha256" {
            return Err("unknown Merkle algorithm".into());
        }
        if !(p.block.first_seq..=p.block.last_seq).contains(&e.seq)
            || m.tree_size != p.block.last_seq - p.block.first_seq + 1
            || m.leaf_index != e.seq - p.block.first_seq
        {
            return Err("entry position does not fit the block".into());
        }
        let leaf = merkle::leaf(&h32(&e.entry_hash, "entry_hash")?);
        let path = m
            .audit_path
            .iter()
            .map(|h| h32(h, "audit path"))
            .collect::<Result<Vec<_>, _>>()?;
        if !merkle::verify_path(
            m.leaf_index,
            m.tree_size,
            &leaf,
            &path,
            &h32(&m.root, "root")?,
        ) {
            return Err("entry is not in this block".into());
        }
        Ok(format!(
            "entry {} of {} on {}",
            m.leaf_index + 1,
            m.tree_size,
            p.block.day
        ))
    })();
    match r {
        Ok(d) => cx.push("P5", Status::Ok, d),
        Err(d) => cx.push("P5", Status::Fail, d),
    }
}

fn check_block(p: &ProofJson, fp_file: Option<&[u8]>, cx: &mut Ctx) -> Option<Hash> {
    let b = &p.block;
    let fp = (|| -> Result<Hash, String> {
        let salt = h32(&b.block_salt, "block_salt")?;
        let root = h32(&p.merkle.root, "root")?;
        let fp = hash::fingerprint(&salt, &root);
        if hex::encode(fp) != b.fingerprint {
            return Err("fingerprint does not recompute".into());
        }
        if fp_file != Some(fp.as_slice()) {
            return Err("block/fingerprint.bin differs from the fingerprint".into());
        }
        Ok(fp)
    })();
    let fp = match fp {
        Ok(f) => {
            cx.push("P6", Status::Ok, format!("fingerprint {}", b.fingerprint));
            f
        }
        Err(e) => {
            cx.push("P6", Status::Fail, e);
            return None;
        }
    };
    if hex::encode(hash::stamped_digest(&fp)) == b.stamped_digest {
        cx.push(
            "P7",
            Status::Ok,
            format!("stamped value {}", b.stamped_digest),
        );
        Some(fp)
    } else {
        cx.push(
            "P7",
            Status::Fail,
            "stamped_digest is not SHA-256 of the fingerprint",
        );
        None
    }
}

fn check_stamps<'a>(
    p: &ProofJson,
    digest: &Hash,
    get: &dyn Fn(&str) -> Option<&'a [u8]>,
    opts: &Options,
    cx: &mut Ctx,
    atts: &mut Vec<AttestationReport>,
) {
    let mut anchors = tsa::pinned_anchors();
    anchors.extend(opts.extra_anchors.iter().cloned());
    if p.timestamps.is_empty() {
        cx.push(
            "P8",
            Status::Skip,
            "no public time stamp: sealed on the owner's Mac only",
        );
    }
    for t in &p.timestamps {
        let Some(file) = get(&t.file) else {
            cx.push("P8", Status::Fail, format!("{} is missing", t.file));
            continue;
        };
        match t.kind.as_str() {
            "rfc3161" | "rfc3161-renewal" => {
                if t.kind == "rfc3161-renewal" {
                    cx.push(
                        "P8",
                        Status::Skip,
                        format!("{}: renewal stamps are shown, not counted", t.file),
                    );
                    continue;
                }
                match tsa::verify_response(file, digest, None, &anchors) {
                    Ok(v) => {
                        cx.push(
                            "P8",
                            Status::Ok,
                            format!(
                                "RFC 3161 {} · {} · signed by {} · anchor {}",
                                t.service, v.gen_time_rfc3339, v.signer, v.anchor_service
                            ),
                        );
                        atts.push(AttestationReport {
                            kind: "rfc3161".into(),
                            service: t.service.clone(),
                            time: v.gen_time_rfc3339,
                            unix: v.gen_time,
                            bitcoin_height: None,
                        });
                    }
                    Err(e) => cx.push("P8", Status::Fail, format!("RFC 3161 {}: {e}", t.service)),
                }
            }
            "opentimestamps" => check_ots(t, file, digest, get, opts, cx, atts),
            other => cx.push("P8", Status::Fail, format!("unknown stamp type {other}")),
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "P9 walks pending, offline and online cases in order"
)]
fn check_ots<'a>(
    t: &TimestampJson,
    file: &[u8],
    digest: &Hash,
    get: &dyn Fn(&str) -> Option<&'a [u8]>,
    opts: &Options,
    cx: &mut Ctx,
    atts: &mut Vec<AttestationReport>,
) {
    let f = match ots::DetachedFile::parse(file) {
        Ok(f) => f,
        Err(e) => {
            cx.push("P9", Status::Fail, format!("{}: {e}", t.file));
            return;
        }
    };
    if f.digest != *digest {
        cx.push(
            "P9",
            Status::Fail,
            "OpenTimestamps file stamps a different value",
        );
        return;
    }
    let all = f.timestamp.all_attestations();
    let bitcoin: Vec<(Vec<u8>, u64)> = all
        .iter()
        .filter_map(|(m, a)| match a {
            ots::Attestation::Bitcoin { height } => Some((m.clone(), *height)),
            _ => None,
        })
        .collect();
    if bitcoin.is_empty() {
        let n = all
            .iter()
            .filter(|(_, a)| matches!(a, ots::Attestation::Pending { .. }))
            .count();
        cx.push(
            "P9",
            Status::Pending,
            format!("OpenTimestamps waits for Bitcoin ({n} calendars)"),
        );
        return;
    }
    for (msg, height) in bitcoin {
        let hdr_name = format!("block/bitcoin-{height}.hdr");
        let included = get(&hdr_name);
        if let Some(h) = included {
            match ots::parse_header(h) {
                Ok(hd) if hd.merkle_root.as_slice() == msg.as_slice() && hd.pow_ok => {}
                Ok(_) => {
                    cx.push(
                        "P9",
                        Status::Fail,
                        format!("Bitcoin header {height} does not contain this stamp"),
                    );
                    continue;
                }
                Err(e) => {
                    cx.push("P9", Status::Fail, format!("{hdr_name}: {e}"));
                    continue;
                }
            }
        }
        if opts.online.len() < 2 {
            let what = if included.is_some() {
                "included header matches and its proof of work holds"
            } else {
                "no header included"
            };
            cx.push(
                "P9",
                Status::Skip,
                format!("Bitcoin block {height}: {what}; not compared with the network (offline)"),
            );
            continue;
        }
        match online_header(&opts.online, height) {
            Ok(h) => {
                let hd = match ots::parse_header(&h) {
                    Ok(hd) => hd,
                    Err(e) => {
                        cx.push("P9", Status::Fail, e.to_string());
                        continue;
                    }
                };
                if hd.merkle_root.as_slice() != msg.as_slice() || !hd.pow_ok {
                    cx.push(
                        "P9",
                        Status::Fail,
                        format!("Bitcoin block {height} does not contain this stamp"),
                    );
                    continue;
                }
                if included.is_some_and(|i| i != h.as_slice()) {
                    cx.push(
                        "P9",
                        Status::Fail,
                        format!("included header {height} differs from the network"),
                    );
                    continue;
                }
                let unix = i64::from(hd.time) + 7200;
                cx.push(
                    "P9",
                    Status::Ok,
                    format!(
                        "Bitcoin block {height} ({}), block time {} + 2 h",
                        hd.hash_hex,
                        fmt_s(i64::from(hd.time))
                    ),
                );
                atts.push(AttestationReport {
                    kind: "opentimestamps".into(),
                    service: t.service.clone(),
                    time: fmt_s(unix),
                    unix,
                    bitcoin_height: Some(height),
                });
            }
            Err(e) => cx.push("P9", Status::Fail, e),
        }
    }
}

fn online_header(sources: &[Box<dyn HeaderSource>], height: u64) -> Result<Vec<u8>, String> {
    let mut seen: Option<Vec<u8>> = None;
    for s in sources.iter().take(2) {
        let hash = s
            .block_hash(height)
            .map_err(|e| format!("{}: {e}", s.name()))?;
        let h = s.header(&hash).map_err(|e| format!("{}: {e}", s.name()))?;
        let hd = ots::parse_header(&h).map_err(|e| e.to_string())?;
        if hd.hash_hex != hash {
            return Err(format!(
                "{} returned a header that does not hash to its block",
                s.name()
            ));
        }
        let tip = s.tip().map_err(|e| format!("{}: {e}", s.name()))?;
        if tip < height + 5 {
            return Err(format!(
                "Bitcoin block {height} has fewer than 6 confirmations"
            ));
        }
        match &seen {
            Some(prev) if *prev != h => return Err("the two Bitcoin sources disagree".into()),
            _ => seen = Some(h),
        }
    }
    seen.ok_or_else(|| "no Bitcoin source".into())
}
