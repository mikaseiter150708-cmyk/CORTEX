//! Schema of spec/17 as migrated in V0013 (D-030): every activity source starts off, the ledger and the
//! blocks carry `hash_alg` = sha256, and it can never change after sealing.
#![allow(clippy::unwrap_used, reason = "tests")]

use cortex_core::clock::SystemClock;
use cortex_core::db::Db;
use cortex_core::ledger::Ledger;

#[test]
fn hash_alg_is_sealed_and_sources_start_off() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[3u8; 32]).unwrap();
    let w = db.writer();
    Ledger::load(&w, &SystemClock)
        .unwrap()
        .ensure_genesis(&w, "dev_TEST", None)
        .unwrap();
    let on: i64 = w
        .query_row(
            "SELECT count(*) FROM activity_sources_policy WHERE enabled = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(on, 0, "every new source is off by default (17 A)");
    let alg: String = w
        .query_row(
            "SELECT hash_alg FROM ledger_entries WHERE seq = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(alg, "sha256");
    let err = w
        .execute(
            "UPDATE ledger_entries SET hash_alg = 'sha3-256' WHERE seq = 1",
            [],
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("CORTEX_LEDGER_APPEND_ONLY"),
        "{err}"
    );
    // a witness must point at a real ledger entry
    assert!(w
        .execute(
            "INSERT INTO witnesses(id, ledger_seq, kind, evidence_ref) VALUES ('wit_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 999, 'dkim', 'x')",
            [],
        )
        .is_err());
    w.execute(
        "INSERT INTO witnesses(id, ledger_seq, kind, evidence_ref) VALUES ('wit_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 1, 'public_timestamp', 'blocks/genesis.ots')",
        [],
    )
    .unwrap();
}
