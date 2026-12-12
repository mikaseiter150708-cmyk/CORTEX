//! v1 bridge (06 §3.5): a synthetic v1 record built with the frozen v1 schema and v1 hashing is
//! verified with the v1 rules, a tampered copy turns red, and the bridge takes every record over
//! without new ledger entries while the v2 genesis carries the v1 head.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use cortex_core::clock::TestClock;
use cortex_core::keys::KeySource;
use cortex_core::v1_bridge;
use cortex_verify::{merkle, v1};
use rusqlite::{params, Connection};
use serde_json::json;
use std::path::Path;

const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const T0: i64 = 1_796_205_600_000; // 2 Dec 2026 10:00 UTC

fn rfc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.to_string())
        .unwrap_or_default()
}

/// Three records: two captured live (claimed = sealed), one imported with an old date.
fn make_v1(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("db.key"), KEY).unwrap();
    let c = Connection::open(dir.join("cortex.db")).unwrap();
    c.execute_batch(&format!("PRAGMA key = \"x'{KEY}'\";"))
        .unwrap();
    c.execute_batch(include_str!("fixtures/v1/001_init.sql"))
        .unwrap();
    // the v1 schema seeds its own rows (e.g. a `manual` source), so use the ids we get back
    c.execute(
        "INSERT INTO sources(kind, label) VALUES ('claude_code', 'Claude Code')",
        [],
    )
    .unwrap();
    let src = c.last_insert_rowid();
    c.execute(
        "INSERT INTO conversations(source_id, external_id, title, started_at) VALUES (?1, 's1', 'Test', ?2)",
        params![src, rfc(T0)],
    )
    .unwrap();
    let conv = c.last_insert_rowid();
    let rows = [
        (
            "user",
            "human",
            rfc(T0),
            rfc(T0),
            "Order the merge queue by vector clocks.",
        ),
        (
            "assistant",
            "machine",
            rfc(T0 + 60_000),
            rfc(T0 + 60_000),
            "Here is the plan.",
        ),
        (
            "user",
            "human",
            rfc(T0 - 86_400_000 * 30),
            rfc(T0 + 120_000),
            "An old note from last month.",
        ),
    ];
    let mut prev = [0u8; 32];
    let mut hashes = Vec::new();
    for (i, (speaker, author, claimed, sealed, text)) in rows.iter().enumerate() {
        c.execute(
            "INSERT INTO records(conversation_id, source_id, speaker, author, text, created_at, hash, ledger_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![conv, src, speaker, author, text, claimed, format!("h{i}"), i64::try_from(i + 1).unwrap()],
        )
        .unwrap();
        let salt = [u8::try_from(i).unwrap() + 1; 32];
        let content = json!({"v": 1, "source": "claude_code", "thread": "s1", "speaker": speaker,
            "author": author, "claimed_at": claimed, "text": text});
        let ch = v1::content_hash(&salt, &content);
        let f = v1::EntryFields {
            seq: u64::try_from(i + 1).unwrap(),
            entry_id: format!("ent_{i:016}"),
            sealed_at: sealed.clone(),
            op: "add".into(),
            author: (*author).into(),
            reaction: None,
            refers_to_seq: None,
        };
        let eh = v1::entry_hash(&prev, &f, &ch);
        c.execute(
            "INSERT INTO ledger_entries(seq, entry_id, record_id, op, author, content_hash, salt, sealed_at, claimed_at, prev_hash, entry_hash)
             VALUES (?1, ?2, ?3, 'add', ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![i64::try_from(i + 1).unwrap(), f.entry_id, i64::try_from(i + 1).unwrap(), author,
                ch.to_vec(), salt.to_vec(), sealed, claimed, prev.to_vec(), eh.to_vec()],
        )
        .unwrap();
        prev = eh;
        hashes.push(eh);
    }
    let leaves: Vec<&[u8]> = hashes.iter().map(<[u8; 32]>::as_slice).collect();
    let root = merkle::mth(&leaves);
    let bsalt = [9u8; 32];
    let fp = v1::fingerprint(&bsalt, &root);
    c.execute(
        "INSERT INTO blocks(day, first_seq, last_seq, size, merkle_root, block_salt, fingerprint, sealed_at)
         VALUES ('2026-12-02', 1, 3, 3, ?1, ?2, ?3, ?4)",
        params![root.to_vec(), bsalt.to_vec(), fp.to_vec(), rfc(T0 + 200_000)],
    )
    .unwrap();
    hex::encode(prev)
}

#[test]
fn v1_record_verifies_with_v1_rules() {
    let t = tempfile::tempdir().unwrap();
    let head = make_v1(&t.path().join("v1"));
    let r = v1_bridge::verify_folder(&t.path().join("v1"), &t.path().join("scratch")).unwrap();
    assert!(r.ok, "{:?}", r.problems);
    assert_eq!((r.entries, r.blocks, r.head_seq), (3, 1, 3));
    assert_eq!(r.head_hash, head);
    // the source folder is untouched and the scratch copy is gone
    assert!(t.path().join("v1/cortex.db").exists());
    assert!(!t.path().join("scratch").exists());
}

#[test]
fn changed_words_turn_v1_verify_red() {
    let t = tempfile::tempdir().unwrap();
    make_v1(&t.path().join("v1"));
    let c = v1_bridge::open_v1(&t.path().join("v1"), false).unwrap();
    c.execute_batch(
        "DROP TRIGGER records_words_immutable; UPDATE records SET text = 'changed' WHERE id = 2;",
    )
    .unwrap();
    let r = v1_bridge::verify_v1(&c).unwrap();
    assert!(!r.ok);
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("#2") && p.contains("changed after sealing")),
        "{:?}",
        r.problems
    );
}

#[test]
fn bridge_takes_every_record_over_without_new_entries() {
    let t = tempfile::tempdir().unwrap();
    let head = make_v1(&t.path().join("v1"));
    let home = t.path().join("v2");
    let clock = TestClock::new(T0 + 86_400_000, 10);
    let rep =
        v1_bridge::bridge(&t.path().join("v1"), Some(&home), &KeySource::File, &clock).unwrap();
    assert!(rep.v1.ok);
    assert_eq!(
        (rep.records, rep.skipped, rep.verified, rep.conversations),
        (3, 0, 2, 1)
    );
    assert!(home.join("ledger-v1.db").exists());
    assert!(!home.join("v1-import-tmp").exists());
    // a second bridge into the same folder is refused
    assert!(
        v1_bridge::bridge(&t.path().join("v1"), Some(&home), &KeySource::File, &clock).is_err()
    );
    // the v2 record: one genesis entry, three records sealed on v1, the head in the settings
    let rec = cortex_core::Record::open(Some(&home), &KeySource::File, &clock).unwrap();
    let r = rec.db.reader().unwrap();
    let entries: i64 = r
        .query_row("SELECT count(*) FROM ledger_entries", [], |x| x.get(0))
        .unwrap();
    assert_eq!(entries, 1);
    let v1_sealed: i64 = r
        .query_row(
            "SELECT count(*) FROM records WHERE ledger_seq IS NULL AND json_extract(meta, '$.sealed_on') = 'cortex-v1'",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(v1_sealed, 3);
    let setting: String = r
        .query_row(
            "SELECT value FROM settings WHERE key = 'v1_bridge'",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert!(setting.contains(&head));
    // the old note keeps its claimed date; live ones have none
    let claimed: i64 = r
        .query_row(
            "SELECT count(*) FROM records WHERE claimed_at IS NOT NULL",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(claimed, 1);
}
