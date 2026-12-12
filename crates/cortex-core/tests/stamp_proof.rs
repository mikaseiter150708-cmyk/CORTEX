//! spec/06 tests 41–45 end to end: seal a day, stamp it (local test TSA via OpenSSL, mocked
//! `OpenTimestamps` calendars), upgrade to Bitcoin, export proofs and check them with cortex-verify.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use cortex_core::clock::TestClock;
use cortex_core::db::{self, Db};
use cortex_core::ledger::Ledger;
use cortex_core::proof_export::{self, Variant};
use cortex_core::record::{self, NewRecord};
use cortex_core::{stamp, verify};
use cortex_verify::ots::{self, Attestation, DetachedFile, Op, Timestamp};
use cortex_verify::proof::{self as vproof, Options, Outcome};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// The test needs OpenSSL 3 (`-not_before`, `ts -verify`); macOS's `/usr/bin/openssl` is `LibreSSL`,
/// which may come first on PATH. `CORTEX_OPENSSL` wins, then Homebrew, then PATH.
fn openssl_bin() -> String {
    if let Ok(p) = std::env::var("CORTEX_OPENSSL") {
        return p;
    }
    for p in [
        "/opt/homebrew/bin/openssl",
        "/usr/local/opt/openssl@3/bin/openssl",
    ] {
        if std::path::Path::new(p).exists() {
            return p.to_string();
        }
    }
    "openssl".to_string()
}

const T0: i64 = 1_796_115_600_000;

fn sh(dir: &Path, args: &[&str]) {
    let out = Command::new(openssl_bin())
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "openssl {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A throw-away TSA: root + signer with critical timeStamping EKU.
fn test_tsa() -> (tempfile::TempDir, String) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    sh(
        p,
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "root.key",
            "-out",
            "root.pem",
            "-subj",
            "/CN=CORTEX Test Root",
            "-days",
            "3650",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign",
        ],
    );
    sh(
        p,
        &[
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "tsa.key",
            "-out",
            "tsa.csr",
            "-subj",
            "/CN=CORTEX Test TSA",
        ],
    );
    std::fs::write(p.join("tsa.ext"), "basicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=critical,timeStamping\n").unwrap();
    sh(
        p,
        &[
            "x509",
            "-req",
            "-in",
            "tsa.csr",
            "-CA",
            "root.pem",
            "-CAkey",
            "root.key",
            "-CAcreateserial",
            "-out",
            "tsa.pem",
            "-not_before",
            "20250101000000Z",
            "-not_after",
            "20350101000000Z",
            "-extfile",
            "tsa.ext",
        ],
    );
    std::fs::write(p.join("tsa.cnf"), "[ tsa ]\ndefault_tsa = c\n[ c ]\nserial = ./serial\ncrypto_device = builtin\nsigner_digest = sha256\ndefault_policy = 1.3.6.1.4.1.99999.1\ndigests = sha256\naccuracy = secs:1\nordering = no\ntsa_name = no\ness_cert_id_chain = no\ness_cert_id_alg = sha256\n").unwrap();
    std::fs::write(p.join("serial"), "01\n").unwrap();
    let root = std::fs::read_to_string(p.join("root.pem")).unwrap();
    (d, root)
}

struct MockNet {
    tsa_dir: PathBuf,
    calls: AtomicUsize,
    offline: bool,
    bitcoin_msg: Mutex<Option<Vec<u8>>>,
}

fn reply(commitment: &[u8], leaf: Attestation) -> Vec<u8> {
    // serialize a timestamp starting at `commitment` and cut off the detached-file header
    let m = Op::Append(vec![0xc0, 0xde]).apply(commitment);
    let t = Timestamp {
        msg: commitment.to_vec(),
        attestations: vec![],
        ops: vec![(
            Op::Append(vec![0xc0, 0xde]),
            Timestamp {
                msg: m,
                attestations: vec![leaf],
                ops: vec![],
            },
        )],
    };
    let d: [u8; 32] = commitment.try_into().unwrap();
    let full = DetachedFile {
        digest: d,
        timestamp: t,
    }
    .serialize();
    full[ots::MAGIC.len() + 2 + 32..].to_vec()
}

impl stamp::Net for MockNet {
    fn post(
        &self,
        url: &str,
        _ct: &str,
        _accept: &str,
        body: &[u8],
    ) -> Result<(u16, Vec<u8>), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.offline {
            return Err("network unreachable".into());
        }
        if url.ends_with("/digest") {
            let cal = url.trim_end_matches("/digest");
            return Ok((
                200,
                reply(
                    body,
                    Attestation::Pending {
                        uri: cal.to_string(),
                    },
                ),
            ));
        }
        let q = self.tsa_dir.join("q.tsq");
        std::fs::write(&q, body).unwrap();
        sh(
            &self.tsa_dir,
            &[
                "ts",
                "-reply",
                "-config",
                "tsa.cnf",
                "-section",
                "c",
                "-queryfile",
                "q.tsq",
                "-signer",
                "tsa.pem",
                "-inkey",
                "tsa.key",
                "-out",
                "r.tsr",
            ],
        );
        Ok((200, std::fs::read(self.tsa_dir.join("r.tsr")).unwrap()))
    }
    fn get(&self, url: &str, _accept: &str) -> Result<(u16, Vec<u8>), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        // upgrade: the calendar now knows a Bitcoin attestation for the commitment
        let hexmsg = url.rsplit('/').next().unwrap();
        let msg = hex::decode(hexmsg).unwrap();
        let m1 = Op::Append(vec![0xc0, 0xde]).apply(&msg);
        let m2 = Op::Sha256.apply(&m1);
        let leaf = Timestamp {
            msg: m2.clone(),
            attestations: vec![Attestation::Bitcoin { height: 900_000 }],
            ops: vec![],
        };
        let mid = Timestamp {
            msg: m1,
            attestations: vec![],
            ops: vec![(Op::Sha256, leaf)],
        };
        let t = Timestamp {
            msg: msg.clone(),
            attestations: vec![],
            ops: vec![(Op::Append(vec![0xc0, 0xde]), mid)],
        };
        let d: [u8; 32] = msg.clone().try_into().unwrap_or([0u8; 32]);
        let full = DetachedFile {
            digest: d,
            timestamp: t,
        }
        .serialize();
        *self.bitcoin_msg.lock().unwrap() = Some(m2);
        Ok((200, full[ots::MAGIC.len() + 2 + 32..].to_vec()))
    }
}

struct Hdrs(Vec<u8>);
impl stamp::Headers for Hdrs {
    fn header(&self, _h: u64) -> Result<(Vec<u8>, u64), String> {
        Ok((self.0.clone(), 900_010))
    }
}

fn header_for(root: &[u8]) -> Vec<u8> {
    let mut hdr = vec![0u8; 80];
    hdr[0] = 2;
    hdr[36..68].copy_from_slice(root);
    hdr[68..72].copy_from_slice(&1_796_230_000u32.to_le_bytes());
    hdr[72..76].copy_from_slice(&0x207f_ffffu32.to_le_bytes());
    for nonce in 0u32.. {
        hdr[76..80].copy_from_slice(&nonce.to_le_bytes());
        if ots::parse_header(&hdr).unwrap().pow_ok {
            break;
        }
    }
    hdr
}

fn sealed_day(clock: &TestClock) -> (tempfile::TempDir, Db, u64) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[3u8; 32]).unwrap();
    let mut seq = 0;
    {
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::with_tz("Europe/Zurich", clock).unwrap();
        l.ensure_genesis(&tx, "dev_TEST", None).unwrap();
        let src = record::ensure_source(&tx, "quick_capture", "Quick capture", None, T0).unwrap();
        for i in 0..40 {
            let text =
                format!("Idea {i}: order the merge queue by vector clocks, not by wall time.");
            let r = NewRecord {
                source_id: src.clone(),
                source_kind: "quick_capture".into(),
                dedupe_key: format!("k{i}"),
                speaker: "user".into(),
                author: "human".into(),
                kind: Some("idea".into()),
                text: text.clone(),
                text_for_fp: text,
                live: true,
                meta: serde_json::json!({}),
                ..NewRecord::default()
            };
            seq = record::write_record(&tx, &l, &r).unwrap().1.seq;
        }
        tx.commit().unwrap();
    }
    clock.advance(86_400_000);
    {
        let w = db.writer();
        Ledger::load(&w, clock).unwrap().seal_due(&w).unwrap();
    }
    (dir, db, seq)
}

#[test]
fn stamping_off_sends_nothing_and_offline_keeps_sealed() {
    let clock = TestClock::new(T0, 1000);
    let (_d, db, _) = sealed_day(&clock);
    let (tsa, _) = test_tsa();
    let net = MockNet {
        tsa_dir: tsa.path().to_path_buf(),
        calls: AtomicUsize::new(0),
        offline: false,
        bitcoin_msg: Mutex::new(None),
    };
    let w = db.writer();
    let run = stamp::stamp_block(&w, &net, &clock, "2026-12-01", false).unwrap();
    assert_eq!(
        net.calls.load(Ordering::SeqCst),
        0,
        "stamping is off: no request at all"
    );
    assert_eq!(run.confirmed.len(), 0);
    stamp::set_enabled(
        &w,
        true,
        Some(&["digicert".to_string(), "opentimestamps".to_string()]),
        T0,
    )
    .unwrap();
    let offline = MockNet {
        offline: true,
        ..net
    };
    let run = stamp::stamp_block(&w, &offline, &clock, "2026-12-01", false).unwrap();
    assert_eq!(run.failed.len(), 2);
    let st: String = w
        .query_row("SELECT status FROM blocks", [], |r| r.get(0))
        .unwrap();
    assert_eq!(st, "sealed");
}

#[test]
fn stamp_upgrade_export_and_verify() {
    let clock = TestClock::new(T0, 1000);
    let (_d, db, last_seq) = sealed_day(&clock);
    let (tsa, root_pem) = test_tsa();
    let net = MockNet {
        tsa_dir: tsa.path().to_path_buf(),
        calls: AtomicUsize::new(0),
        offline: false,
        bitcoin_msg: Mutex::new(None),
    };
    let anchors = cortex_verify::tsa::anchors_from_pem(&root_pem, "custom").unwrap();
    {
        let w = db.writer();
        db::set_setting(
            &w,
            "stamping.custom",
            &serde_json::json!({"url": "http://tsa.test/tsr", "anchor_pem": root_pem}),
            T0,
        )
        .unwrap();
        stamp::set_enabled(
            &w,
            true,
            Some(&["custom".to_string(), "opentimestamps".to_string()]),
            T0,
        )
        .unwrap();
        let run = stamp::stamp_block(&w, &net, &clock, "2026-12-01", false).unwrap();
        assert_eq!(run.confirmed, ["custom"], "{:?}", run.failed);
        assert_eq!(run.pending, ["opentimestamps"]);
        assert!(run.block_stamped);
        let st: String = w
            .query_row("SELECT status FROM blocks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(st, "stamped");
    }
    {
        let w = db.writer();
        let l = Ledger::load(&w, &clock).unwrap();
        let rep = verify::verify(&w, &l, true).unwrap();
        assert_eq!(rep.result(), "ok", "{:?}", rep.findings);
    }
    let w = db.writer();
    let p1 = proof_export::export(&w, 7, Variant::Reveal, T0 + 2 * 86_400_000).unwrap();
    let p2 = proof_export::export(&w, 7, Variant::Reveal, T0 + 2 * 86_400_000).unwrap();
    assert_eq!(p1.bytes, p2.bytes, "byte-identical exports");
    assert!(p1.bytes.len() < 60 * 1024, "{} bytes", p1.bytes.len());
    assert!(p1.file_name.starts_with("cortex-proof-2026-12-01-"));
    let opts = Options {
        extra_anchors: anchors.clone(),
        ..Options::default()
    };
    let r = vproof::verify(&p1.bytes, &opts);
    assert_eq!(r.result, Outcome::Valid, "{:#?}", r.checks);
    assert!(r.content_revealed);
    assert!(r
        .checks
        .iter()
        .any(|c| c.id == "P9" && c.status == vproof::Status::Pending));
    let sealed = proof_export::export(&w, last_seq, Variant::Sealed, T0).unwrap();
    let r = vproof::verify(&sealed.bytes, &opts);
    assert_eq!(r.result, Outcome::Valid);
    assert!(!r.content_revealed);
    // upgrade OpenTimestamps to Bitcoin
    let msg = {
        let tok: Vec<u8> = w
            .query_row(
                "SELECT token FROM block_timestamps WHERE service='opentimestamps'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let f = DetachedFile::parse(&tok).unwrap();
        let (m, _) = f.timestamp.all_attestations().into_iter().next().unwrap();
        Op::Sha256.apply(&Op::Append(vec![0xc0, 0xde]).apply(&m))
    };
    let done = stamp::upgrade_ots(&w, &net, &Hdrs(header_for(&msg)), &clock).unwrap();
    assert_eq!(done, ["2026-12-01"]);
    let p3 = proof_export::export(&w, 7, Variant::Reveal, T0).unwrap();
    let files: Vec<String> = vproof::read_package(&p3.bytes)
        .unwrap()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert!(
        files.contains(&"block/bitcoin-900000.hdr".to_string()),
        "{files:?}"
    );
    let r = vproof::verify(&p3.bytes, &opts);
    assert_eq!(r.result, Outcome::Valid, "{:#?}", r.checks);
    // the PDF is a real PDF
    let pdf = vproof::read_package(&p3.bytes)
        .unwrap()
        .into_iter()
        .find(|(n, _)| n == "certificate.pdf")
        .unwrap()
        .1;
    assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    assert!(pdf.len() < 30 * 1024);
}
