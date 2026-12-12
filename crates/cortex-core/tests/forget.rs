//! Forget (06 §1.10–§1.11): an entry and its versions are destroyed, a tombstone per version is
//! sealed, what was derived only from it is retracted or archived, notes citing it go stale, the
//! other entries stay byte for byte, and the deep verify of the whole chain is still ok.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    missing_docs,
    reason = "tests"
)]

use cortex_core::clock::{Clock, SystemClock};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::Record;
use rusqlite::params;
use std::path::PathBuf;

fn base() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fg-tests");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::canonicalize(p).unwrap()
}

fn add(rec: &Record, ext: &str, text: &str) -> String {
    let mut w = rec.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &tx,
        "quick_capture",
        "Quick capture",
        None,
        SystemClock.now_ms(),
    )
    .unwrap();
    let st = store_batch(
        &tx,
        &l,
        &src,
        "quick_capture",
        "capture",
        &NormConversation {
            external_id: format!("c-{ext}"),
            ..NormConversation::default()
        },
        &[NormMessage {
            external_id: ext.into(),
            speaker: "user".into(),
            author: "human".into(),
            text: text.into(),
            ..NormMessage::default()
        }],
        Capture::Live,
    )
    .unwrap();
    tx.commit().unwrap();
    st.ids[0].clone()
}

#[test]
fn forget_destroys_the_entry_keeps_the_chain_and_cleans_what_hung_on_it() {
    let dir = tempfile::Builder::new()
        .prefix("f")
        .tempdir_in(base())
        .unwrap();
    let rec = Record::open(
        Some(&dir.path().join("rec")),
        &KeySource::File,
        &SystemClock,
    )
    .unwrap();
    let gone = add(&rec, "m1", "My bank PIN reminder is under the blue lamp.");
    let kept = add(&rec, "m2", "The build server is called atlas.");
    let now = SystemClock.now_ms();
    let (note, lesson) = {
        let w = rec.db.writer();
        let note = cortex_core::ids::new_id("note");
        w.execute("INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by) VALUES (?1, 'Home', 'home', 'b', 'generated', ?2, ?2, 'system')", params![note, now]).unwrap();
        for r in [&gone, &kept] {
            w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('note', ?1, ?2, ?3)", params![note, r, now]).unwrap();
        }
        let lesson = cortex_core::ids::new_id("les");
        w.execute("INSERT INTO lessons(id, title, kind, mistake, correction, rule, applies_when, never_when, severity, confidence, status, created_at, updated_at, created_by) VALUES (?1, 't', 'avoid', 'm', 'c', 'Never write the PIN down.', '', '', 'high', 0.5, 'active', ?2, ?2, 'rules')", params![lesson, now]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('lesson', ?1, ?2, ?3)", params![lesson, gone, now]).unwrap();
        (note, lesson)
    };
    let kept_before: (String, i64) = rec
        .db
        .writer()
        .query_row(
            "SELECT text, sealed_at FROM records WHERE id = ?1",
            [&kept],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    // the preview changes nothing
    let e = cortex_core::forget::preview(&rec.db.writer(), &gone).unwrap();
    assert_eq!(e.record, gone);
    assert_eq!(e.versions.len(), 1);
    assert_eq!((e.notes, e.derived_only_evidence), (1, 1));
    let seq = e.versions[0].1;
    // forget
    let f = {
        let mut w = rec.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &SystemClock).unwrap();
        let f = cortex_core::forget::forget(&tx, &l, &gone, now).unwrap();
        tx.commit().unwrap();
        f
    };
    assert_eq!(f.tombstones.len(), 1);
    assert!(f.forget_id.starts_with("frg_"));
    let w = rec.db.writer();
    let n: i64 = w
        .query_row("SELECT count(*) FROM records WHERE id = ?1", [&gone], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(n, 0, "the entry is gone");
    let (salt, rid, forgotten, by): (Option<Vec<u8>>, Option<String>, Option<i64>, Option<i64>) = w
        .query_row(
            "SELECT salt, record_id, forgotten_at, forgotten_by_seq FROM ledger_entries WHERE seq = ?1",
            [i64::try_from(seq).unwrap()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!((salt, rid), (None, None), "salt and link are cleared");
    assert!(forgotten.is_some());
    assert_eq!(by, Some(i64::try_from(f.tombstones[0]).unwrap()));
    let payloads: i64 = w
        .query_row(
            "SELECT count(*) FROM ledger_payloads WHERE seq = ?1",
            [i64::try_from(seq).unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(payloads, 0, "the sealed envelope is gone");
    let op: String = w
        .query_row(
            "SELECT op FROM ledger_entries WHERE seq = ?1",
            [i64::try_from(f.tombstones[0]).unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(op, "tombstone");
    let status: String = w
        .query_row("SELECT status FROM lessons WHERE id = ?1", [&lesson], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        status, "archived",
        "a lesson with only this evidence is archived"
    );
    let stale: i64 = w
        .query_row("SELECT stale FROM notes WHERE id = ?1", [&note], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(stale, 1);
    let kept_after: (String, i64) = w
        .query_row(
            "SELECT text, sealed_at FROM records WHERE id = ?1",
            [&kept],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        kept_after, kept_before,
        "the other entry stays byte for byte"
    );
    // a forgotten entry cannot be changed again, and the chain still verifies
    assert!(cortex_core::forget::preview(&w, &gone).is_err());
    let l = Ledger::load(&w, &SystemClock).unwrap();
    let rep = cortex_core::verify::verify(&w, &l, true).unwrap();
    assert_eq!(rep.result(), "ok", "{rep:?}");
}

#[test]
fn forgetting_an_imported_entry_with_a_claimed_date_keeps_the_chain_verifying() {
    // 06 §1.10: Forget clears the salt; `claimed_at` is bound by `entry_hash` and must stay
    let dir = tempfile::Builder::new()
        .prefix("fc")
        .tempdir_in(base())
        .unwrap();
    let rec = Record::open(
        Some(&dir.path().join("rec")),
        &KeySource::File,
        &SystemClock,
    )
    .unwrap();
    let claimed = SystemClock.now_ms() - 400 * 86_400_000;
    let gone = {
        let mut w = rec.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &SystemClock).unwrap();
        let src = cortex_core::record::ensure_source(
            &tx,
            "quick_capture",
            "Quick capture",
            None,
            SystemClock.now_ms(),
        )
        .unwrap();
        let st = store_batch(
            &tx,
            &l,
            &src,
            "quick_capture",
            "capture",
            &NormConversation {
                external_id: "c-imp".into(),
                ..NormConversation::default()
            },
            &[NormMessage {
                external_id: "imp1".into(),
                speaker: "user".into(),
                author: "human".into(),
                claimed_at_ms: Some(claimed),
                text: "An old exported thought about the garden shed.".into(),
                ..NormMessage::default()
            }],
            Capture::Import,
        )
        .unwrap();
        tx.commit().unwrap();
        st.ids[0].clone()
    };
    let seq: i64 = rec
        .db
        .writer()
        .query_row(
            "SELECT seq FROM ledger_entries WHERE record_id = ?1 AND claimed_at IS NOT NULL",
            [&gone],
            |r| r.get(0),
        )
        .expect("the import is sealed with its claimed date");
    {
        let mut w = rec.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &SystemClock).unwrap();
        cortex_core::forget::forget(&tx, &l, &gone, SystemClock.now_ms()).unwrap();
        tx.commit().unwrap();
    }
    let w = rec.db.writer();
    let kept: Option<i64> = w
        .query_row(
            "SELECT claimed_at FROM ledger_entries WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .unwrap();
    assert!(kept.is_some(), "claimed_at stays after Forget");
    let l = Ledger::load(&w, &SystemClock).unwrap();
    let rep = cortex_core::verify::verify(&w, &l, true).unwrap();
    assert_eq!(rep.result(), "ok", "{rep:?}");
}
