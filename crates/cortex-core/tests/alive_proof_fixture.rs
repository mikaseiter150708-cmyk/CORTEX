//! Phase 6 item 4: the static proof verifier page (06 §5.6) checks the same packages as
//! `cortex-verify`. This test makes an invented sealed day and its proofs; with
//! `CORTEX_WRITE_FIXTURES=1` it writes them to `app/src/alive/fixtures/`, where the page's own test
//! reads them. Without it, it checks the committed fixtures with `cortex-verify`, so both verifiers
//! agree on the same bytes.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ledger::Ledger;
use cortex_core::proof_export::{self, Variant};
use cortex_core::record::{self, NewRecord};
use cortex_verify::proof::{self as vproof, Options, Outcome, Status};
use std::path::PathBuf;

const T0: i64 = 1_796_115_600_000;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/alive/fixtures")
}

fn check(bytes: &[u8], revealed: bool) {
    let r = vproof::verify(bytes, &Options::default());
    assert_eq!(
        r.result,
        Outcome::Incomplete,
        "no stamps in the fixture: {:?}",
        r.checks
    );
    for id in ["P1", "P2", "P4", "P5", "P6", "P7"] {
        let c = r.checks.iter().find(|c| c.id == id).unwrap();
        assert_eq!(c.status, Status::Ok, "{id}: {}", c.detail);
    }
    let p3 = r.checks.iter().find(|c| c.id == "P3").unwrap();
    assert_eq!(p3.status, if revealed { Status::Ok } else { Status::Skip });
}

#[test]
fn the_page_fixtures_are_valid_proofs() {
    if std::env::var("CORTEX_WRITE_FIXTURES").as_deref() == Ok("1") {
        let clock = TestClock::new(T0, 10);
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("cortex.db"), &[3u8; 32]).unwrap();
        let mut seq = 0;
        {
            let mut w = db.writer();
            let tx = w
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
            l.ensure_genesis(&tx, "dev_TEST", None).unwrap();
            let src =
                record::ensure_source(&tx, "quick_capture", "Quick capture", None, T0).unwrap();
            for i in 0..5 {
                let text = format!("Invented idea {i}: a café sign that changes with the weather.");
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
            Ledger::load(&w, &clock).unwrap().seal_due(&w).unwrap();
        }
        let w = db.writer();
        let reveal = proof_export::export(&w, seq - 2, Variant::Reveal, T0 + 86_400_000).unwrap();
        let sealed = proof_export::export(&w, seq, Variant::Sealed, T0 + 86_400_000).unwrap();
        std::fs::create_dir_all(fixtures()).unwrap();
        std::fs::write(fixtures().join("proof-reveal.zip"), &reveal.bytes).unwrap();
        std::fs::write(fixtures().join("proof-sealed.zip"), &sealed.bytes).unwrap();
    }
    check(
        &std::fs::read(fixtures().join("proof-reveal.zip")).unwrap(),
        true,
    );
    check(
        &std::fs::read(fixtures().join("proof-sealed.zip")).unwrap(),
        false,
    );
}
