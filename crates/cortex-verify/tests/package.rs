//! spec/06 tests 43–49: proof packages end to end, through the library and the real binary.
//! The package proves TV entry 1 inside the TV-7 day block, stamped by the real `FreeTSA` response.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use base64::Engine;
use cortex_verify::envelope::Envelope;
use cortex_verify::hash::{self, EntryInput, Hash, ZERO};
use cortex_verify::ots::{Attestation, DetachedFile, Op, Timestamp};
use cortex_verify::proof::{
    self, BlockJson, ContentJson, EntryJson, MerkleJson, Options, Outcome, ProofJson, TimestampJson,
};
use cortex_verify::{merkle, README_TXT, VERIFY_PY};
use std::io::Write;
use std::process::Command;

fn salt() -> [u8; 32] {
    core::array::from_fn(|i| u8::try_from(i).unwrap())
}

fn env1() -> (Envelope, Vec<u8>) {
    let mut e = Envelope::record("Cafe\u{301} idea:\r\nsell proofs, not data.", "user");
    e.kind = Some("idea".into());
    e.source_kind = Some("manual".into());
    let b = e.encode().unwrap();
    (e, b)
}

fn chain() -> Vec<Hash> {
    let (_, env) = env1();
    let ch = hash::content_hash(&salt(), &env);
    let mut c = vec![eh(
        &ZERO,
        1,
        1_796_220_000_000_000,
        &ch,
        "01KBF5W4R0000000000000000A",
    )];
    for i in 2..=5u64 {
        let text = format!("entry {i}");
        let mut env = b"CXE2".to_vec();
        for (tag, v) in [(1u8, b"record".as_slice()), (2, text.as_bytes())] {
            env.push(tag);
            env.extend_from_slice(&u32::try_from(v.len()).unwrap().to_be_bytes());
            env.extend_from_slice(v);
        }
        let ch = hash::content_hash(&[u8::try_from(i).unwrap(); 32], &env);
        let prev = *c.last().unwrap();
        c.push(eh(
            &prev,
            i,
            1_796_220_000_000_000 + i64::try_from(i).unwrap() * 1_000_000,
            &ch,
            &format!("01KBF5W4R0000000000000{i:04}"),
        ));
    }
    c
}

fn eh(prev: &Hash, seq: u64, us: i64, ch: &Hash, id: &str) -> Hash {
    hash::entry_hash(&EntryInput {
        prev_hash: prev,
        seq,
        sealed_at_us: us,
        author: "human",
        content_hash: ch,
        op: "add",
        refers_to_seq: None,
        reaction: None,
        claimed_at_us: None,
        entry_id: id,
    })
}

struct Built {
    json: ProofJson,
    files: Vec<(String, Vec<u8>)>,
}

fn build(variant: &str, stamps: &[&str]) -> Built {
    let (e, env) = env1();
    let c = chain();
    let root = merkle::mth(&c);
    let fp = hash::fingerprint(&[0xbb; 32], &root);
    let ch = hash::content_hash(&salt(), &env);
    let reveal = variant == "reveal";
    let entry = EntryJson {
        entry_id: "01KBF5W4R0000000000000000A".into(),
        seq: 1,
        op: "add".into(),
        author: "human".into(),
        reaction: None,
        refers_to_seq: None,
        sealed_at_us: 1_796_220_000_000_000,
        sealed_at: "2026-12-02T14:00:00.000000Z".into(),
        claimed_at_us: None,
        claimed_at: None,
        prev_hash: hex::encode(ZERO),
        content_hash: hex::encode(ch),
        entry_hash: hex::encode(c[0]),
        salt: reveal.then(|| hex::encode(salt())),
        envelope_b64: reveal.then(|| base64::engine::general_purpose::STANDARD.encode(&env)),
        content: reveal.then(|| ContentJson::from_envelope(&e)),
    };
    let mut files = vec![("block/fingerprint.bin".to_string(), fp.to_vec())];
    let mut timestamps = Vec::new();
    for s in stamps {
        match *s {
            "freetsa" | "digicert" => {
                let f = format!("block/tsa-{s}.tsr");
                files.push((
                    f.clone(),
                    std::fs::read(format!("tests/fixtures/tsa/{s}.tsr")).unwrap(),
                ));
                let cf = format!("block/tsa-{s}-chain.pem");
                files.push((
                    cf.clone(),
                    std::fs::read(format!("tests/fixtures/tsa/{s}-chain.pem")).unwrap(),
                ));
                timestamps.push(TimestampJson {
                    kind: "rfc3161".into(),
                    service: (*s).into(),
                    file: f,
                    chain_file: Some(cf),
                    status: "confirmed".into(),
                    attested_time: None,
                    bitcoin: None,
                    renews: None,
                });
            }
            "ots-pending" => {
                let d = hash::stamped_digest(&fp);
                let nonce = Op::Append(vec![9; 16]);
                let m1 = nonce.apply(&d);
                let m2 = Op::Sha256.apply(&m1);
                let leaf = Timestamp {
                    msg: m2,
                    attestations: vec![Attestation::Pending {
                        uri: "https://a.pool.opentimestamps.org".into(),
                    }],
                    ops: vec![],
                };
                let mid = Timestamp {
                    msg: m1,
                    attestations: vec![],
                    ops: vec![(Op::Sha256, leaf)],
                };
                let ots = DetachedFile {
                    digest: d,
                    timestamp: Timestamp {
                        msg: d.to_vec(),
                        attestations: vec![],
                        ops: vec![(nonce, mid)],
                    },
                };
                files.push(("block/fingerprint.bin.ots".into(), ots.serialize()));
                timestamps.push(TimestampJson {
                    kind: "opentimestamps".into(),
                    service: "opentimestamps".into(),
                    file: "block/fingerprint.bin.ots".into(),
                    chain_file: None,
                    status: "pending".into(),
                    attested_time: None,
                    bitcoin: None,
                    renews: None,
                });
            }
            _ => {}
        }
    }
    files.push((
        "certificate.pdf".into(),
        b"%PDF-1.4\n% placeholder for the library test\n%%EOF\n".to_vec(),
    ));
    files.push(("verify.py".into(), VERIFY_PY.as_bytes().to_vec()));
    files.push(("README.txt".into(), README_TXT.as_bytes().to_vec()));
    let json = ProofJson {
        format: "cortex-proof".into(),
        version: 2,
        variant: variant.into(),
        created_at: "2026-12-03T08:00:00Z".into(),
        created_by: "CORTEX test".into(),
        entry,
        merkle: MerkleJson {
            algorithm: "rfc9162-sha256".into(),
            tree_size: 5,
            leaf_index: 0,
            audit_path: merkle::path(0, &c).iter().map(hex::encode).collect(),
            root: hex::encode(root),
        },
        block: BlockJson {
            day: "2026-12-02".into(),
            timezone: "Europe/Zurich".into(),
            first_seq: 1,
            last_seq: 5,
            block_salt: hex::encode([0xbb; 32]),
            fingerprint: hex::encode(fp),
            stamped_digest: hex::encode(hash::stamped_digest(&fp)),
        },
        timestamps,
        files: serde_json::Map::new(),
    };
    Built { json, files }
}

fn zip_of(b: &mut Built) -> Vec<u8> {
    proof::build_zip(&mut b.json, &b.files).unwrap()
}

fn run_bin(zip: &[u8], extra: &[&str]) -> (i32, String) {
    let dir =
        std::env::temp_dir().join(format!("cortex-pkg-{}-{}", std::process::id(), rand_name()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("p.zip");
    std::fs::write(&p, zip).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cortex-verify"))
        .arg(&p)
        .args(extra)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn rand_name() -> u64 {
    use rand::Rng;
    rand::thread_rng().gen()
}

#[test]
fn deterministic_and_small() {
    let a = zip_of(&mut build("reveal", &["freetsa", "digicert"]));
    let b = zip_of(&mut build("reveal", &["freetsa", "digicert"]));
    assert_eq!(a, b, "two exports of the same state are byte-identical");
    assert!(a.len() < 60 * 1024, "{} bytes", a.len());
    let names: Vec<String> = proof::read_package(&a)
        .unwrap()
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names[0], "proof.json");
}

#[test]
fn reveal_proof_valid_and_one_letter_breaks_it() {
    let zip = zip_of(&mut build("reveal", &["freetsa"]));
    let r = proof::verify(&zip, &Options::default());
    assert_eq!(r.result, Outcome::Valid, "{:#?}", r.checks);
    assert!(r
        .existed_no_later_than
        .as_deref()
        .unwrap()
        .starts_with("2026-12-02T16:35"));
    let (code, out) = run_bin(&zip, &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("VALID  This entry existed no later than 2026-12-02T16:35"));

    let mut bad = build("reveal", &["freetsa"]);
    if let Some(c) = bad.json.entry.content.as_mut() {
        c.text = c.text.replace("proofs", "proofz");
    }
    let (code, out) = run_bin(&zip_of(&mut bad), &[]);
    assert_eq!(code, 1, "{out}");

    let mut bad_env = build("reveal", &["freetsa"]);
    let mut env = base64::engine::general_purpose::STANDARD
        .decode(bad_env.json.entry.envelope_b64.as_ref().unwrap())
        .unwrap();
    let last = env.len() - 2;
    env[last] = b'X';
    bad_env.json.entry.envelope_b64 = Some(base64::engine::general_purpose::STANDARD.encode(env));
    bad_env.json.entry.content = None;
    assert_eq!(
        proof::verify(&zip_of(&mut bad_env), &Options::default()).result,
        Outcome::Invalid
    );
}

#[test]
fn sealed_proof_and_reveal_file() {
    let zip = zip_of(&mut build("sealed", &["digicert"]));
    let r = proof::verify(&zip, &Options::default());
    assert_eq!(r.result, Outcome::Valid, "{:#?}", r.checks);
    assert!(!r.content_revealed);
    let (_, env) = env1();
    let good = serde_json::json!({"format":"cortex-reveal","version":2,"entry_id":"01KBF5W4R0000000000000000A",
        "content_hash": hex::encode(hash::content_hash(&salt(), &env)), "salt": hex::encode(salt()),
        "envelope_b64": base64::engine::general_purpose::STANDARD.encode(&env)});
    let r = proof::verify(
        &zip,
        &Options {
            reveal: Some(good.to_string().into_bytes()),
            ..Options::default()
        },
    );
    assert_eq!(r.result, Outcome::Valid);
    assert!(r.content_revealed);
    let mut wrong = good.clone();
    wrong["salt"] = serde_json::Value::String(hex::encode([1u8; 32]));
    let r = proof::verify(
        &zip,
        &Options {
            reveal: Some(wrong.to_string().into_bytes()),
            ..Options::default()
        },
    );
    assert_eq!(r.result, Outcome::Invalid);
    // --text compares the given text with the sealed one
    let r = proof::verify(
        &zip,
        &Options {
            reveal: Some(good.to_string().into_bytes()),
            text: Some("Café idea:\nsell proofs, not data!".into()),
            ..Options::default()
        },
    );
    assert_eq!(r.result, Outcome::Invalid);
}

#[test]
fn tampered_package_parts_fail() {
    // a file whose hash no longer matches proof.json
    let mut b = build("reveal", &["freetsa"]);
    let zip = zip_of(&mut b);
    let mut files = proof::read_package(&zip).unwrap();
    for (n, d) in &mut files {
        if n == "README.txt" {
            d.extend_from_slice(b"one more line\n");
        }
    }
    let entries: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let r = proof::verify(
        &raw_zip(&entries, zip::CompressionMethod::Deflated),
        &Options::default(),
    );
    assert_eq!(r.result, Outcome::Invalid);
    assert!(r
        .checks
        .iter()
        .any(|c| c.id == "P1" && c.detail.contains("README.txt")));
    // a file not listed in proof.json
    let mut extra = entries.clone();
    extra.push(("notes.txt", b"hi"));
    assert_eq!(
        proof::verify(
            &raw_zip(&extra, zip::CompressionMethod::Stored),
            &Options::default()
        )
        .result,
        Outcome::Invalid
    );
    // block salt changed → fingerprint fails
    let mut b = build("reveal", &["freetsa"]);
    b.json.block.block_salt = hex::encode([0xbc; 32]);
    assert_eq!(
        proof::verify(&zip_of(&mut b), &Options::default()).result,
        Outcome::Invalid
    );
    // seq moved → position does not fit
    let mut b = build("reveal", &["freetsa"]);
    b.json.merkle.leaf_index = 1;
    assert_eq!(
        proof::verify(&zip_of(&mut b), &Options::default()).result,
        Outcome::Invalid
    );
    // author flipped → entry hash fails
    let mut b = build("reveal", &["freetsa"]);
    b.json.entry.author = "machine".into();
    assert_eq!(
        proof::verify(&zip_of(&mut b), &Options::default()).result,
        Outcome::Invalid
    );
}

fn raw_zip(entries: &[(&str, &[u8])], method: zip::CompressionMethod) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (n, d) in entries {
        w.start_file(
            *n,
            zip::write::SimpleFileOptions::default().compression_method(method),
        )
        .unwrap();
        w.write_all(d).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn zip_slip_and_bomb_are_unreadable_and_write_nothing() {
    let slip = raw_zip(
        &[("../../evil.txt", b"x"), ("proof.json", b"{}")],
        zip::CompressionMethod::Stored,
    );
    let (code, _) = run_bin(&slip, &[]);
    assert_eq!(code, 3);
    assert!(!std::path::Path::new("../../evil.txt").exists());
    let big = vec![0u8; 12 * 1024 * 1024];
    let bomb = raw_zip(
        &[("proof.json", b"{}"), ("block/zero.bin", &big)],
        zip::CompressionMethod::Deflated,
    );
    assert!(bomb.len() < 200 * 1024);
    let r = proof::verify(&bomb, &Options::default());
    assert_eq!(r.result, Outcome::Unreadable);
    assert_eq!(r.result.exit_code(), 3);
}

#[test]
fn pending_ots_only_is_incomplete_and_no_stamp_too() {
    let r = proof::verify(
        &zip_of(&mut build("reveal", &["ots-pending"])),
        &Options::default(),
    );
    assert_eq!(r.result, Outcome::Incomplete, "{:#?}", r.checks);
    assert!(r.checks.iter().any(|c| c.status == proof::Status::Pending));
    let (code, _) = run_bin(&zip_of(&mut build("reveal", &[])), &[]);
    assert_eq!(code, 2);
}

#[test]
fn unsupported_version_exit_4() {
    let mut b = build("reveal", &["freetsa"]);
    b.json.version = 3;
    let (code, _) = run_bin(&zip_of(&mut b), &[]);
    assert_eq!(code, 4);
}

/// A tree from `digest` to a Bitcoin attestation and a matching header with easy proof of work.
fn bitcoin_fixture(digest: &Hash) -> (DetachedFile, Vec<u8>) {
    let m = Op::Sha256.apply(&Op::Prepend(vec![1, 2, 3]).apply(digest));
    let leaf = Timestamp {
        msg: m.clone(),
        attestations: vec![Attestation::Bitcoin { height: 900_000 }],
        ops: vec![],
    };
    let p = Op::Prepend(vec![1, 2, 3]).apply(digest);
    let mid = Timestamp {
        msg: p,
        attestations: vec![],
        ops: vec![(Op::Sha256, leaf)],
    };
    let f = DetachedFile {
        digest: *digest,
        timestamp: Timestamp {
            msg: digest.to_vec(),
            attestations: vec![],
            ops: vec![(Op::Prepend(vec![1, 2, 3]), mid)],
        },
    };
    let mut hdr = vec![0u8; 80];
    hdr[0] = 2;
    hdr[36..68].copy_from_slice(&m);
    hdr[68..72].copy_from_slice(&1_796_230_000u32.to_le_bytes());
    hdr[72..76].copy_from_slice(&0x207f_ffffu32.to_le_bytes());
    for nonce in 0u32.. {
        hdr[76..80].copy_from_slice(&nonce.to_le_bytes());
        if cortex_verify::ots::parse_header(&hdr).unwrap().pow_ok {
            break;
        }
    }
    (f, hdr)
}

struct Mock {
    hdr: Vec<u8>,
}

impl proof::HeaderSource for Mock {
    fn name(&self) -> String {
        "mock".into()
    }
    fn block_hash(&self, _h: u64) -> Result<String, String> {
        Ok(cortex_verify::ots::parse_header(&self.hdr)
            .map_err(|e| e.to_string())?
            .hash_hex)
    }
    fn header(&self, _hash: &str) -> Result<Vec<u8>, String> {
        Ok(self.hdr.clone())
    }
    fn tip(&self) -> Result<u64, String> {
        Ok(900_010)
    }
}

#[test]
fn bitcoin_attestation_online_two_sources() {
    let mut b = build("reveal", &[]);
    let fp = hash::hex32(&b.json.block.fingerprint).unwrap();
    let (ots, hdr) = bitcoin_fixture(&hash::stamped_digest(&fp));
    b.files
        .insert(1, ("block/fingerprint.bin.ots".into(), ots.serialize()));
    b.files
        .insert(2, ("block/bitcoin-900000.hdr".into(), hdr.clone()));
    b.json.timestamps.push(TimestampJson {
        kind: "opentimestamps".into(),
        service: "opentimestamps".into(),
        file: "block/fingerprint.bin.ots".into(),
        chain_file: None,
        status: "confirmed".into(),
        attested_time: None,
        bitcoin: None,
        renews: None,
    });
    let zip = zip_of(&mut b);
    let offline = proof::verify(&zip, &Options::default());
    assert_eq!(offline.result, Outcome::Incomplete, "offline: SKIP only");
    let online = Options {
        online: vec![
            Box::new(Mock { hdr: hdr.clone() }),
            Box::new(Mock { hdr: hdr.clone() }),
        ],
        ..Options::default()
    };
    let r = proof::verify(&zip, &online);
    assert_eq!(r.result, Outcome::Valid, "{:#?}", r.checks);
    assert_eq!(r.attestations[0].bitcoin_height, Some(900_000));
    let mut other = hdr.clone();
    other[4] ^= 1;
    let disagree = Options {
        online: vec![Box::new(Mock { hdr }), Box::new(Mock { hdr: other })],
        ..Options::default()
    };
    assert_eq!(proof::verify(&zip, &disagree).result, Outcome::Invalid);
}

#[test]
fn verify_py_agrees() {
    let Ok(probe) = Command::new("python3").arg("--version").output() else {
        return;
    };
    if !probe.status.success() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cortex-py-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, variant, stamps, want) in [
        ("good", "reveal", vec!["freetsa"], 0),
        ("sealed", "sealed", vec!["digicert"], 0),
    ] {
        let p = dir.join(format!("{name}.zip"));
        std::fs::write(&p, zip_of(&mut build(variant, &stamps))).unwrap();
        let out = Command::new("python3")
            .arg("assets/verify.py")
            .arg(&p)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(want),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    let mut bad = build("reveal", &["freetsa"]);
    bad.json.entry.author = "machine".into();
    let p = dir.join("bad.zip");
    std::fs::write(&p, zip_of(&mut bad)).unwrap();
    let out = Command::new("python3")
        .arg("assets/verify.py")
        .arg(&p)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}
