//! spec/06 tests 1–11: the normative test vectors TV-1 … TV-8 (§1.12, §2.4, §2.5, §4.4).
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use cortex_verify::envelope::Envelope;
use cortex_verify::hash::{self, EntryInput, Hash, ZERO};
use cortex_verify::{merkle, tsa};

fn h(s: &str) -> Hash {
    hash::hex32(s).unwrap()
}

fn tv1_envelope() -> Vec<u8> {
    let mut e = Envelope::record("Cafe\u{301} idea:\r\nsell proofs, not data.", "user");
    e.kind = Some("idea".into());
    e.source_kind = Some("manual".into());
    e.encode().unwrap()
}

fn salt() -> [u8; 32] {
    core::array::from_fn(|i| u8::try_from(i).unwrap())
}

fn entry(prev: &Hash, seq: u64, us: i64, author: &str, ch: &Hash, id: &str) -> Hash {
    hash::entry_hash(&EntryInput {
        prev_hash: prev,
        seq,
        sealed_at_us: us,
        author,
        content_hash: ch,
        op: "add",
        refers_to_seq: None,
        reaction: None,
        claimed_at_us: None,
        entry_id: id,
    })
}

/// TV-3 chain i = 1..7. Entries 2..7 use the reference's minimal envelope (no speaker), which the
/// hash functions accept as bytes; strict envelope rules are tested separately.
fn chain() -> Vec<Hash> {
    let ch1 = hash::content_hash(&salt(), &tv1_envelope());
    let mut c = vec![entry(
        &ZERO,
        1,
        1_796_220_000_000_000,
        "human",
        &ch1,
        "01KBF5W4R0000000000000000A",
    )];
    for i in 2..=7u64 {
        let text = format!("entry {i}");
        let mut env = b"CXE2".to_vec();
        for (tag, v) in [(1u8, b"record".as_slice()), (2, text.as_bytes())] {
            env.push(tag);
            env.extend_from_slice(&u32::try_from(v.len()).unwrap().to_be_bytes());
            env.extend_from_slice(v);
        }
        let ch = hash::content_hash(&[u8::try_from(i).unwrap(); 32], &env);
        let us = 1_796_220_000_000_000 + i64::try_from(i).unwrap() * 1_000_000;
        let prev = *c.last().unwrap();
        c.push(entry(
            &prev,
            i,
            us,
            "human",
            &ch,
            &format!("01KBF5W4R0000000000000{i:04}"),
        ));
    }
    c
}

#[test]
fn tv1_normalization_envelope_and_content_hash() {
    let n = hash::normalize("Cafe\u{301} idea:\r\nsell proofs, not data.");
    assert_eq!(
        hex::encode(n.as_bytes()),
        "436166c3a920696465613a0a73656c6c2070726f6f66732c206e6f7420646174612e"
    );
    let env = tv1_envelope();
    let ch = hash::content_hash(&salt(), &env);
    assert_eq!(
        hex::encode(ch),
        "96ed568a1a1be572fd683ac76164796601102a499f1671c5c2d2e8f8d672366c"
    );
    let mut flipped = env.clone();
    *flipped.last_mut().unwrap() ^= 1;
    assert_eq!(
        hex::encode(hash::content_hash(&salt(), &flipped)),
        "289bee9a76bc70485cf2811a6d5247575824c28f26b8e5b63e0085a2fe387ec6"
    );
    assert_eq!(
        Envelope::decode(&env).unwrap().kind.as_deref(),
        Some("idea")
    );
}

#[test]
fn tv2_entry_hashes() {
    let ch = hash::content_hash(&salt(), &tv1_envelope());
    let id = "01KBF5W4R0000000000000000A";
    assert_eq!(
        hex::encode(entry(&ZERO, 1, 1_796_220_000_000_000, "human", &ch, id)),
        "f426529659598cfb0f969b37c6b7815f9d9f13f5e7ee0c535fb72d6a8449af34"
    );
    assert_eq!(
        hex::encode(entry(&ZERO, 1, 1_796_220_000_000_001, "human", &ch, id)),
        "f4e03e5ad8f130e7456971f856ee6951a697e77d434fbf4b1ab82e9f68ba9c22"
    );
    assert_eq!(
        hex::encode(entry(&ZERO, 1, 1_796_220_000_000_000, "machine", &ch, id)),
        "9a513b5c5e809640ab31521296dbe4f5cad5fddb3b69f19e566fb668183802fe"
    );
}

#[test]
fn tv3_chain() {
    let want = [
        "f426529659598cfb0f969b37c6b7815f9d9f13f5e7ee0c535fb72d6a8449af34",
        "e9e7",
        "176d",
        "0baf",
        "e574",
        "bff6",
        "245afbff6ce19e237aac43c7e814cfbb00f53180bcd67cea0a8eead43aa50b25",
    ];
    let c = chain();
    for (got, w) in c.iter().zip(want) {
        assert!(
            hex::encode(got).starts_with(w),
            "{} vs {w}",
            hex::encode(got)
        );
    }
}

#[test]
fn tv4_ct_roots() {
    let leaves: Vec<Vec<u8>> = [
        "",
        "00",
        "10",
        "2021",
        "3031",
        "40414243",
        "5051525354555657",
        "606162636465666768696a6b6c6d6e6f",
    ]
    .iter()
    .map(|x| hex::decode(x).unwrap())
    .collect();
    assert_eq!(
        hex::encode(merkle::mth(&leaves[..3])),
        "aeb6bcfe274b70a14fb067a5e5578264db0fa9b51af5e0ba159158f329e06e77"
    );
    assert_eq!(
        hex::encode(merkle::mth(&leaves[..7])),
        "ddb89be403809e325750d3d263cd78929c2942b7942a34b77e122c9594a74c8c"
    );
    assert_eq!(
        hex::encode(merkle::mth(&leaves[..8])),
        "5dc9da79a70659a9ad559cb701ded9a2ab9d823aad2f4960cfe370eff4604328"
    );
    assert_eq!(
        hex::encode(merkle::mth::<Vec<u8>>(&[])),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn tv5_tv6_roots_and_path() {
    let c = chain();
    let roots = [
        (
            1,
            "ea844b1408fd560aea6c2f6d57505ac761e2bb5532296aa17409ca2d8af00049",
        ),
        (
            2,
            "f451cba99d2db450c12d189e8c2cca06c1b3ebdc77cbce9859b0d9d6103a1c4e",
        ),
        (
            3,
            "44d46dde03df6b5c7705844a64e724fea0f2df0462220d7ed5475ede556ee98c",
        ),
        (
            4,
            "f72bb9301c2e43128f3025afcb9daf5e421c879283f1814f92261148cdd170c4",
        ),
        (
            5,
            "d9d15bfc1c83eb88fae6ee0a6302d530c09ef07734fb650556db91630cd3f060",
        ),
        (
            7,
            "4e8aee430ca26a758d0c7d47ae39c252191d231d32b47fdc6f5a57c544848fca",
        ),
    ];
    for (n, r) in roots {
        assert_eq!(hex::encode(merkle::mth(&c[..n])), r, "n={n}");
    }
    let p = merkle::path(2, &c[..5]);
    let want = [
        "d66dd699cfc01361283c93d8e552be55b92c7eb955c7194645cf40e751220322",
        "f451cba99d2db450c12d189e8c2cca06c1b3ebdc77cbce9859b0d9d6103a1c4e",
        "4c3389496f6bc6bd9c9e73b762244c391e136aa7f511286aa5838c0f4d365cab",
    ];
    assert_eq!(p.iter().map(hex::encode).collect::<Vec<_>>(), want);
    let root_five = h(roots[4].1);
    assert!(merkle::verify_path(
        2,
        5,
        &merkle::leaf(&c[2]),
        &p,
        &root_five
    ));
    assert!(!merkle::verify_path(
        3,
        5,
        &merkle::leaf(&c[2]),
        &p,
        &root_five
    ));
}

#[test]
fn merkle_self_test_1_to_64() {
    let data: Vec<Hash> = (0..64u8).map(|i| hash::sha256(&[i])).collect();
    for n in 1..=64usize {
        let root = merkle::mth(&data[..n]);
        for m in 0..n {
            let p = merkle::path(m, &data[..n]);
            let leaf = merkle::leaf(&data[m]);
            assert!(
                merkle::verify_path(m as u64, n as u64, &leaf, &p, &root),
                "n={n} m={m}"
            );
            for (i, _) in p.iter().enumerate() {
                for bit in [0usize, 77, 255] {
                    let mut bad = p.clone();
                    bad[i][bit / 8] ^= 1 << (bit % 8);
                    assert!(!merkle::verify_path(m as u64, n as u64, &leaf, &bad, &root));
                }
            }
        }
    }
}

#[test]
fn tv7_fingerprint_and_stamped_digest() {
    let root = merkle::mth(&chain()[..5]);
    let fp = hash::fingerprint(&[0xbb; 32], &root);
    assert_eq!(
        hex::encode(fp),
        "363f047aed82e234afa3c1db14ad7efe1e59660e64e12d95c8a5dd84de4f4b32"
    );
    assert_eq!(
        hex::encode(hash::stamped_digest(&fp)),
        "6a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e"
    );
}

#[test]
fn tv8_timestamp_request() {
    let d = h("6a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e");
    assert_eq!(
        hex::encode(tsa::build_request(&d, None).unwrap()),
        "30390201013031300d0609608648016503040201050004206a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e0101ff"
    );
    let with = tsa::build_request(&d, Some(0x8000_0000_0000_0001)).unwrap();
    assert_eq!(
        with.len(),
        59 + 2 + 9,
        "nonce adds INTEGER(9 bytes) + header"
    );
}

#[test]
fn reference_python_agrees() {
    // CI step of 06 §1.12: ref.py recomputes the same vectors.
    let out = std::process::Command::new("python3")
        .arg("reference/check_vectors.py")
        .output();
    let Ok(out) = out else { return };
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["tv1_envelope"], hex::encode(tv1_envelope()));
    assert_eq!(v["tv3"].as_array().unwrap().len(), 7);
    let c = chain();
    for (i, x) in v["tv3"].as_array().unwrap().iter().enumerate() {
        assert_eq!(x.as_str().unwrap(), hex::encode(c[i]));
    }
    assert_eq!(
        v["tv7"][1],
        "6a98f4cf0435eca7b92a337ca97eed7913240b55badd46e449bc34ba1791286e"
    );
}

#[test]
fn salts_from_os_rng_are_unique() {
    use rand::RngCore;
    let mut seen = std::collections::HashSet::new();
    for _ in 0..100_000 {
        let mut s = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut s);
        assert_ne!(s, [0u8; 32]);
        assert!(seen.insert(s));
    }
}
