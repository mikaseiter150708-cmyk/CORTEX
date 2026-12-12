//! spec/06 tests 33–40: RFC 3161 against real responses (same decision as `openssl ts -verify`)
//! and `OpenTimestamps` against the official example file.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use cortex_verify::hash::hex32;
use cortex_verify::ots::{self, Attestation, DetachedFile};
use cortex_verify::tsa::{self, Anchor};
use der::DecodePem;
use std::process::Command;

const FX: &str = "tests/fixtures/tsa";
const DIGEST: &str = "6a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e";

fn read(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FX}/{name}")).unwrap()
}

fn digest() -> [u8; 32] {
    hex32(DIGEST).unwrap()
}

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

fn openssl_ok(resp: &[u8], anchor_pem: &str, chain: &str) -> Option<bool> {
    let dir = std::env::temp_dir().join(format!("cortex-tsa-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let r = dir.join("r.tsr");
    std::fs::write(&r, resp).ok()?;
    let out = Command::new(openssl_bin())
        .args(["ts", "-verify", "-data"])
        .arg(format!("{FX}/fingerprint.bin"))
        .arg("-in")
        .arg(&r)
        .args(["-CAfile", anchor_pem, "-untrusted"])
        .arg(format!("{FX}/{chain}"))
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).contains("Verification: OK"))
}

#[test]
fn pinned_anchors_all_load() {
    let a = tsa::pinned_anchors();
    let names: Vec<&str> = a.iter().map(|x| x.service.as_str()).collect();
    assert_eq!(names, ["freetsa", "digicert", "sectigo"]);
}

#[test]
fn real_responses_verify_like_openssl() {
    let anchors = tsa::pinned_anchors();
    for (svc, anchor) in [
        ("freetsa", "freetsa-root"),
        ("digicert", "digicert-root-g4"),
        ("sectigo", "sectigo-usertrust-rsa"),
    ] {
        let resp = read(&format!("{svc}.tsr"));
        let v = tsa::verify_response(&resp, &digest(), None, &anchors)
            .unwrap_or_else(|e| panic!("{svc}: {e}"));
        assert_eq!(v.anchor_service, svc);
        assert!(v.gen_time_rfc3339.starts_with("2026-12-02T"));
        if let Some(ok) = openssl_ok(
            &resp,
            &format!("certs/{anchor}.pem"),
            &format!("{svc}-chain.pem"),
        ) {
            assert!(ok, "openssl disagrees for {svc}");
        }
        // the nonce of the original request (0x4510BE48172F052C)
        assert!(
            tsa::verify_response(&resp, &digest(), Some(0x4510_BE48_172F_052C), &anchors).is_ok()
        );
    }
}

#[test]
fn wrong_nonce_and_foreign_imprint_fail() {
    let anchors = tsa::pinned_anchors();
    let resp = read("freetsa.tsr");
    let e = tsa::verify_response(&resp, &digest(), Some(42), &anchors).unwrap_err();
    assert!(e.to_string().contains("nonce"), "{e}");
    let mut other = digest();
    other[0] ^= 1;
    assert!(tsa::verify_response(&resp, &other, None, &anchors).is_err());
}

#[test]
fn flipped_bytes_never_give_another_valid_time() {
    let anchors = tsa::pinned_anchors();
    for svc in ["freetsa", "digicert"] {
        let resp = read(&format!("{svc}.tsr"));
        let ok = tsa::verify_response(&resp, &digest(), None, &anchors).unwrap();
        let (mut accepted_other, mut rejected) = (0, 0);
        for i in (0..resp.len()).step_by(3) {
            let mut r = resp.clone();
            r[i] ^= 0x01;
            match tsa::verify_response(&r, &digest(), None, &anchors) {
                Ok(v) if v != ok => accepted_other += 1,
                Ok(_) => {}
                Err(_) => rejected += 1,
            }
        }
        assert_eq!(accepted_other, 0, "{svc}");
        assert!(
            rejected > resp.len() / 6,
            "{svc}: most flips must be rejected"
        );
    }
}

#[test]
fn byte_in_tstinfo_flipped_is_invalid() {
    let anchors = tsa::pinned_anchors();
    let resp = read("freetsa.tsr");
    // the imprint sits inside TSTInfo: flip a byte of the stamped digest in place
    let pos = resp.windows(32).position(|w| w == digest()).unwrap();
    let mut r = resp.clone();
    r[pos + 5] ^= 0x80;
    assert!(tsa::verify_response(&r, &digest(), None, &anchors).is_err());
}

#[test]
fn root_inside_token_is_never_an_anchor() {
    // FreeTSA ships its root inside the token; without pinned anchors the stamp must fail.
    let resp = read("freetsa.tsr");
    assert!(tsa::verify_response(&resp, &digest(), None, &[]).is_err());
    // DigiCert's chain ends in a cross-signed G4 root; with only FreeTSA pinned it must fail too.
    let only_free: Vec<Anchor> = tsa::pinned_anchors()
        .into_iter()
        .filter(|a| a.service == "freetsa")
        .collect();
    assert!(tsa::verify_response(&read("digicert.tsr"), &digest(), None, &only_free).is_err());
}

#[test]
fn test_ca_valid_expired_and_noncritical() {
    let root = String::from_utf8(read("testca-root.pem")).unwrap();
    let anchors = tsa::anchors_from_pem(&root, "test").unwrap();
    let ok = read("testca-ok.tsr");
    assert!(tsa::verify_response(&ok, &digest(), None, &anchors).is_ok());
    let expired = read("testca-expired.tsr");
    let e = tsa::verify_response(&expired, &digest(), None, &anchors).unwrap_err();
    assert!(e.to_string().contains("not valid at genTime"), "{e}");
    let noncrit = x509_cert::Certificate::from_pem(read("testca-noncrit-chain.pem")).unwrap();
    let e = tsa::check_tsa_eku(&noncrit).unwrap_err();
    assert!(e.to_string().contains("critical"), "{e}");
    let okcert = x509_cert::Certificate::from_pem(read("testca-ok-chain.pem")).unwrap();
    assert!(tsa::check_tsa_eku(&okcert).is_ok());
}

#[test]
fn ots_hello_world_parses_round_trips_and_reaches_bitcoin() {
    let b = std::fs::read("tests/fixtures/ots/hello-world.txt.ots").unwrap();
    let f = DetachedFile::parse(&b).unwrap();
    let file = std::fs::read("tests/fixtures/ots/hello-world.txt").unwrap();
    assert_eq!(f.digest, cortex_verify::hash::sha256(&file));
    assert_eq!(f.serialize(), b, "serialization is byte-identical");
    let atts = f.timestamp.all_attestations();
    let (msg, _) = atts
        .iter()
        .find(|(_, a)| matches!(a, Attestation::Bitcoin { height: 358_391 }))
        .unwrap();
    let hdr = std::fs::read("tests/fixtures/ots/bitcoin-358391.hdr").unwrap();
    let h = ots::parse_header(&hdr).unwrap();
    assert!(h.pow_ok);
    assert_eq!(
        h.hash_hex,
        std::fs::read_to_string("tests/fixtures/ots/bitcoin-358391.hash").unwrap()
    );
    assert_eq!(h.merkle_root.as_slice(), msg.as_slice());
    // wrong Merkle root in the header → no match
    let mut bad = hdr.clone();
    bad[40] ^= 1;
    let hb = ots::parse_header(&bad).unwrap();
    assert_ne!(hb.merkle_root.as_slice(), msg.as_slice());
    assert!(!hb.pow_ok, "changing the header breaks its proof of work");
}

#[test]
fn ots_limits() {
    let mut b = ots::MAGIC.to_vec();
    b.extend_from_slice(&[1, 0x08]);
    b.extend_from_slice(&[0u8; 32]);
    b.extend(std::iter::repeat_n(0x08u8, 10_000));
    assert_eq!(DetachedFile::parse(&b), Err(ots::OtsError::Limits));
    assert_eq!(
        DetachedFile::parse(&vec![0u8; 2 << 20]),
        Err(ots::OtsError::Limits)
    );
    assert!(DetachedFile::parse(b"not ots").is_err());
}
