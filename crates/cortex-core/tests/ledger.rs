//! spec/06 tests 12–30 and 51, 03 §23 migration tests: the ledger in a real `SQLCipher` database.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use cortex_core::clock::TestClock;
use cortex_core::db::{self, Db};
use cortex_core::ledger::{ledger_day, AppendRequest, Ledger, LedgerError};
use cortex_core::record::{self, NewRecord};
use cortex_core::verify;
use cortex_core::Error;
use cortex_verify::envelope::Envelope;
use rusqlite::{params, Connection};

/// 2026-12-01 10:00 Europe/Zurich
const T0: i64 = 1_796_115_600_000;
const KEY: [u8; 32] = [9u8; 32];

type Cols = (String, Option<String>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>);

struct Env {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &KEY).unwrap();
    let clock = TestClock::new(T0, 1_000);
    {
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
        l.ensure_genesis(&tx, "dev_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", None)
            .unwrap();
        tx.commit().unwrap();
    }
    Env {
        _dir: dir,
        db,
        clock,
    }
}

fn add(env: &Env, text: &str) -> (String, u64) {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let src = record::ensure_source(&tx, "quick_capture", "Quick capture", None, T0).unwrap();
    let r = NewRecord {
        source_id: src,
        source_kind: "quick_capture".into(),
        dedupe_key: cortex_core::ids::new_id("tst"),
        speaker: "user".into(),
        author: "human".into(),
        text: text.into(),
        text_for_fp: text.into(),
        live: true,
        meta: serde_json::json!({}),
        ..NewRecord::default()
    };
    let (id, a) = record::write_record(&tx, &l, &r).unwrap();
    tx.commit().unwrap();
    (id, a.seq)
}

fn verify(env: &Env, triggers: bool) -> verify::VerifyReport {
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    verify::verify(&w, &l, triggers).unwrap()
}

fn seal_today(env: &Env) {
    // move to the next day and seal the open block
    env.clock.advance(86_400_000);
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    l.seal_due(&w).unwrap();
}

fn chain_of(n: usize) -> Env {
    let env = setup();
    for i in 0..n {
        add(
            &env,
            &format!("entry {i}: the merge loop drops the last row"),
        );
    }
    env
}

#[test]
fn fresh_ledger_is_green_and_sealing_works() {
    let env = chain_of(20);
    assert_eq!(verify(&env, true).result(), "ok");
    seal_today(&env);
    let r = verify(&env, true);
    assert_eq!(r.result(), "ok", "{:?}", r.findings);
    assert_eq!(r.entries_checked, 21);
    let w = env.db.writer();
    let (status, n): (String, i64) = w
        .query_row("SELECT status, entry_count FROM blocks", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!((status.as_str(), n), ("sealed", 21));
}

fn drop_trigger(env: &Env, name: &str) {
    env.db
        .writer()
        .execute_batch(&format!("DROP TRIGGER {name};"))
        .unwrap();
}

#[test]
fn t12_payload_byte_changed_is_v6() {
    let env = chain_of(5);
    drop_trigger(&env, "payload_no_update");
    env.db
        .writer()
        .execute(
            "UPDATE ledger_payloads SET envelope = CAST(envelope || x'00' AS BLOB) WHERE seq = 3",
            [],
        )
        .unwrap();
    let r = verify(&env, false);
    assert!(r.red("V6"), "{:?}", r.findings);
    assert_eq!(r.first_bad_seq, Some(3));
}

#[test]
fn t13_t15_author_and_time_changed_are_v5() {
    let env = chain_of(5);
    drop_trigger(&env, "ledger_bu_forget_only");
    env.db
        .writer()
        .execute(
            "UPDATE ledger_entries SET author = 'machine', actor = 'x' WHERE seq = 2",
            [],
        )
        .unwrap();
    assert!(verify(&env, false).red("V5"));
    let env = chain_of(5);
    drop_trigger(&env, "ledger_bu_forget_only");
    env.db
        .writer()
        .execute(
            "UPDATE ledger_entries SET sealed_at = sealed_at + 1 WHERE seq = 4",
            [],
        )
        .unwrap();
    let r = verify(&env, false);
    assert!(r.red("V5"));
    assert_eq!(r.first_bad_seq, Some(4));
}

#[test]
fn t14_tombstone_turned_into_add_is_v5() {
    let env = chain_of(3);
    {
        let mut w = env.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &env.clock).unwrap();
        let target: String = tx
            .query_row(
                "SELECT entry_id FROM ledger_entries WHERE seq = 2",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let env_t = Envelope {
            payload_type: "tombstone".into(),
            reason: Some("not_mine".into()),
            target_entry_id: Some(target),
            ..Envelope::default()
        };
        let req = AppendRequest {
            envelope: env_t,
            op: "tombstone".into(),
            author: "human".into(),
            actor: None,
            record_id: None,
            object_id: None,
            refers_to_seq: Some(2),
            reaction: None,
            claimed_at_ms: None,
            payload_json: Some(r#"{"type":"not_mine"}"#.into()),
        };
        l.append(&tx, &req).unwrap();
        // a second tombstone with the same reason is refused
        assert!(matches!(
            l.append(&tx, &req),
            Err(LedgerError::AlreadyTombstoned(2))
        ));
        tx.commit().unwrap();
    }
    assert_eq!(verify(&env, false).result(), "ok");
    drop_trigger(&env, "ledger_bu_forget_only");
    env.db.writer().execute("UPDATE ledger_entries SET op = 'add', refers_to_seq = NULL, object_type = 'system', payload_json = NULL WHERE op = 'tombstone'", []).unwrap();
    let w = env.db.writer();
    let ops: i64 = w
        .query_row(
            "SELECT count(*) FROM ledger_entries WHERE op = 'tombstone'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    drop(w);
    assert_eq!(ops, 0);
    assert!(verify(&env, false).red("V5"));
}

#[test]
fn t16_deleted_entry_is_v2_and_t17_swapped_is_v4() {
    let env = chain_of(6);
    {
        let w = env.db.writer();
        w.execute_batch("DROP TRIGGER ledger_bd_never; DROP TRIGGER payload_delete_only_forget; PRAGMA foreign_keys = OFF;").unwrap();
        w.execute("DELETE FROM ledger_payloads WHERE seq = 4", [])
            .unwrap();
        w.execute("DELETE FROM ledger_entries WHERE seq = 4", [])
            .unwrap();
    }
    assert!(verify(&env, false).red("V2"));

    let env = chain_of(6);
    {
        let w = env.db.writer();
        w.execute_batch("DROP TRIGGER ledger_bu_forget_only; PRAGMA foreign_keys = OFF;")
            .unwrap();
        // swap hashes and content of #3 and #4 but keep seq order
        let cols = "entry_id, record_id, content_hash, salt, prev_hash, entry_hash";
        let a: Cols = w
            .query_row(
                &format!("SELECT {cols} FROM ledger_entries WHERE seq = 3"),
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .unwrap();
        let b: Cols = w
            .query_row(
                &format!("SELECT {cols} FROM ledger_entries WHERE seq = 4"),
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .unwrap();
        w.execute(
            "UPDATE ledger_entries SET entry_id = 'led_TMP00000000000000000000000' WHERE seq = 3",
            [],
        )
        .unwrap();
        for (seq, x) in [(4, &a), (3, &b)] {
            w.execute(
                "UPDATE ledger_entries SET entry_id = ?2, record_id = ?3, content_hash = ?4, salt = ?5, prev_hash = ?6, entry_hash = ?7 WHERE seq = ?1",
                params![seq, x.0, x.1, x.2, x.3, x.4, if seq == 4 { vec![0u8; 32] } else { x.5.clone() }],
            )
            .unwrap();
        }
        w.execute(
            "UPDATE ledger_entries SET entry_hash = ?1 WHERE seq = 4",
            [a.5],
        )
        .unwrap();
    }
    assert!(verify(&env, false).red("V4"));
}

#[test]
fn t18_t19_block_root_or_salt_changed_is_v12() {
    for col in ["merkle_root", "block_salt"] {
        let env = chain_of(4);
        seal_today(&env);
        drop_trigger(&env, "blocks_bu_write_once");
        env.db
            .writer()
            .execute(&format!("UPDATE blocks SET {col} = zeroblob(32)"), [])
            .unwrap();
        let r = verify(&env, false);
        assert!(r.red("V12"), "{col}: {:?}", r.findings);
    }
}

#[test]
fn t20_dropped_trigger_is_v1_restored_and_logged() {
    let env = chain_of(2);
    drop_trigger(&env, "ledger_bd_never");
    let r = verify(&env, true);
    assert!(r.red("V1"));
    assert!(r.triggers_restored);
    let w = env.db.writer();
    let n: i64 = w
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND name='ledger_bd_never'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
    let env_bytes: Vec<u8> = w
        .query_row(
            "SELECT envelope FROM ledger_payloads ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        Envelope::decode(&env_bytes).unwrap().reason.as_deref(),
        Some("triggers_restored")
    );
    drop(w);
    let again = verify(&env, true);
    assert!(
        !again.red("V1") && again.result() == "ok",
        "{:?}",
        again.findings
    );
}

#[test]
fn t21_record_text_changed_is_v14() {
    let env = chain_of(1);
    let (id, _) = add(&env, "the launch is on 14 April");
    drop_trigger(&env, "records_bu_immutable");
    env.db
        .writer()
        .execute(
            "UPDATE records SET text = 'the launch is on 15 April' WHERE id = ?1",
            [&id],
        )
        .unwrap();
    assert!(verify(&env, false).red("V14"));
}

fn code(e: rusqlite::Result<usize>) -> String {
    Error::Db(e.unwrap_err()).trigger_code().unwrap_or_default()
}

#[test]
fn t22_to_t25_triggers_refuse() {
    let env = chain_of(3);
    let w = env.db.writer();
    assert_eq!(
        code(w.execute(
            "UPDATE ledger_entries SET entry_hash = zeroblob(32) WHERE seq = 2",
            []
        )),
        "CORTEX_LEDGER_APPEND_ONLY"
    );
    assert_eq!(
        code(w.execute("DELETE FROM ledger_entries WHERE seq = 3", [])),
        "CORTEX_LEDGER_APPEND_ONLY"
    );
    assert_eq!(
        code(w.execute("UPDATE ledger_entries SET salt = NULL WHERE seq = 2", [])),
        "CORTEX_LEDGER_APPEND_ONLY"
    );
    assert_eq!(
        code(w.execute(
            "UPDATE ledger_payloads SET envelope = x'00' WHERE seq = 2",
            []
        )),
        "CORTEX_LEDGER_APPEND_ONLY"
    );
    drop(w);
    // open -> stamped skips sealed
    let w = env.db.writer();
    let e = w.execute(
        "UPDATE blocks SET status='stamped', last_seq=3, entry_count=3, merkle_root=zeroblob(32), block_salt=zeroblob(32),
           fingerprint=zeroblob(32), sealed_at=1, timestamp_token=x'01', timestamp_service='rfc3161', timestamped_at=1",
        [],
    );
    assert_eq!(code(e), "CORTEX_BLOCK_IMMUTABLE");
    drop(w);
    seal_today(&env);
    let w = env.db.writer();
    w.execute("UPDATE blocks SET status='stamped', timestamp_token=x'01', timestamp_service='rfc3161', timestamped_at=1", []).unwrap();
    assert_eq!(
        code(w.execute("UPDATE blocks SET status='sealed'", [])),
        "CORTEX_BLOCK_IMMUTABLE"
    );
    assert_eq!(
        code(w.execute("DELETE FROM blocks", [])),
        "CORTEX_BLOCK_IMMUTABLE"
    );
    // insert out of chain
    let e = w.execute(
        "INSERT INTO ledger_entries(seq, entry_id, object_type, op, author, content_hash, salt, sealed_at, prev_hash, entry_hash)
         VALUES (99, 'led_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD', 'system', 'add', 'system', zeroblob(32), randomblob(32), 1, zeroblob(32), randomblob(32))",
        [],
    );
    assert_eq!(code(e), "CORTEX_LEDGER_SEQ");
}

#[test]
fn t26_append_is_atomic() {
    let env = chain_of(2);
    {
        let mut w = env.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &env.clock).unwrap();
        let src = record::ensure_source(&tx, "quick_capture", "Quick capture", None, T0).unwrap();
        let r = NewRecord {
            source_id: src,
            source_kind: "quick_capture".into(),
            dedupe_key: "crash".into(),
            speaker: "user".into(),
            author: "human".into(),
            text: "x".into(),
            text_for_fp: "x".into(),
            meta: serde_json::json!({}),
            ..NewRecord::default()
        };
        record::write_record(&tx, &l, &r).unwrap();
        // crash: the transaction is dropped without COMMIT
    }
    let w = env.db.writer();
    let (recs, led): (i64, i64) = w
        .query_row(
            "SELECT (SELECT count(*) FROM records), (SELECT count(*) FROM ledger_entries)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((recs, led), (2, 3));
}

#[test]
fn t27_clock_back_is_clamped_and_logged() {
    let env = chain_of(2);
    let head: i64 = env
        .db
        .writer()
        .query_row("SELECT max(sealed_at) FROM ledger_entries", [], |r| {
            r.get(0)
        })
        .unwrap();
    env.clock.set(head - 3_600_000);
    add(&env, "after the clock jumped back");
    let w = env.db.writer();
    let last: i64 = w
        .query_row(
            "SELECT sealed_at FROM ledger_entries ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(last, head, "clamped to the head");
    let skew: i64 = w.query_row("SELECT count(*) FROM ledger_payloads WHERE instr(envelope, CAST('clock_skew' AS BLOB)) > 0", [], |r| r.get(0)).unwrap();
    assert_eq!(skew, 1);
    drop(w);
    assert_eq!(verify(&env, false).result(), "ok");
}

#[test]
fn t28_day_boundaries_and_dst() {
    let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap();
    // 2026-03-29 has 23 h: 23:59:59.999 CEST = 21:59:59.999Z
    let spring = jiff::Timestamp::from_second(1_774_821_600)
        .unwrap()
        .as_millisecond(); // 2026-03-29T22:00:00Z
    assert_eq!(ledger_day(&tz, spring - 1), "2026-03-29");
    assert_eq!(ledger_day(&tz, spring), "2026-03-30");
    // 2026-10-25 has 25 h: midnight CET = 23:00Z
    let autumn = jiff::Timestamp::from_second(1_792_969_200)
        .unwrap()
        .as_millisecond(); // 2026-10-25T23:00:00Z
    assert_eq!(ledger_day(&tz, autumn - 1), "2026-10-25");
    assert_eq!(ledger_day(&tz, autumn), "2026-10-26");
    assert_eq!(ledger_day(&tz, autumn - 25 * 3_600_000), "2026-10-25");
    // a new day's first entry seals the previous day in the same transaction
    let env = chain_of(2);
    env.clock.advance(86_400_000);
    add(&env, "next day");
    let w = env.db.writer();
    let states: Vec<String> = w
        .prepare("SELECT status FROM blocks ORDER BY day")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(states, ["sealed", "open"]);
}

#[test]
fn t29_ledger_zone_is_fixed_at_genesis() {
    let env = setup();
    let w = env.db.writer();
    db::set_setting(&w, "ledger.timezone", &serde_json::json!("Asia/Tokyo"), T0).unwrap();
    assert_eq!(Ledger::load(&w, &env.clock).unwrap().tz_name, "Asia/Tokyo");
}

#[test]
fn t30_late_sealing_after_three_days() {
    let env = setup();
    for _ in 0..3 {
        add(&env, "a day of work");
        env.clock.advance(86_400_000);
    }
    env.clock.advance(3 * 86_400_000);
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(
        l.seal_due(&w).unwrap().len(),
        1,
        "the earlier days were sealed by the next day's first entry"
    );
    let n: i64 = w
        .query_row(
            "SELECT count(*) FROM blocks WHERE status = 'sealed'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 3);
    drop(w);
    assert_eq!(verify(&env, true).result(), "ok");
}

#[test]
fn t51_sqlcipher_canary_and_wrong_key() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("cortex.db");
    let canary = "CANARY-7f3e9a1b-never-in-plaintext";
    {
        let db = Db::open(&p, &KEY).unwrap();
        db.writer()
            .execute(
                "INSERT INTO settings(key, value, updated_at) VALUES ('canary', json_quote(?1), 1)",
                [canary],
            )
            .unwrap();
        db.writer()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
    for f in ["cortex.db", "cortex.db-wal"] {
        if let Ok(b) = std::fs::read(dir.path().join(f)) {
            assert!(
                !b.windows(canary.len()).any(|w| w == canary.as_bytes()),
                "{f} holds plaintext"
            );
        }
    }
    assert!(matches!(Db::open(&p, &[1u8; 32]), Err(Error::DbKey)));
    let c = Connection::open(&p).unwrap();
    assert!(
        c.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r
            .get::<_, i64>(0))
            .is_err(),
        "unkeyed open fails"
    );
}

#[test]
fn migrations_pragmas_and_tamper() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("cortex.db");
    {
        let db = Db::open(&p, &KEY).unwrap();
        assert_eq!(db.schema_version().unwrap(), db::latest_version());
        let w = db.writer();
        let jm: String = w
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        let fk: i64 = w
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        let sd: i64 = w
            .query_row("PRAGMA secure_delete", [], |r| r.get(0))
            .unwrap();
        let av: i64 = w.query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).unwrap();
        let uv: i64 = w
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            (jm.as_str(), fk, sd, av, uv),
            ("wal", 1, 1, 2, i64::from(db::latest_version()))
        );
        let tables: i64 = w
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(tables > 140);
        w.execute(
            "UPDATE schema_migrations SET checksum = zeroblob(32) WHERE version = 3",
            [],
        )
        .unwrap();
    }
    assert!(matches!(
        Db::open(&p, &KEY),
        Err(Error::MigrationTampered(3))
    ));
    let mode =
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&p).unwrap().permissions())
            & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn amend_line_and_references() {
    let env = setup();
    let (id, seq) = add(&env, "price is 400");
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &env.clock).unwrap();
    let src = record::ensure_source(&tx, "quick_capture", "Quick capture", None, T0).unwrap();
    let v2 = NewRecord {
        source_id: src,
        source_kind: "quick_capture".into(),
        dedupe_key: "v2".into(),
        speaker: "user".into(),
        author: "human".into(),
        text: "price is 4000".into(),
        text_for_fp: "price is 4000".into(),
        version_of: Some((id.clone(), seq, 1)),
        meta: serde_json::json!({}),
        ..NewRecord::default()
    };
    record::write_record(&tx, &l, &v2).unwrap();
    let mut v3 = v2.clone();
    v3.dedupe_key = "v3".into();
    let err = record::write_record(&tx, &l, &v3).unwrap_err();
    assert!(
        matches!(err, Error::Ledger(LedgerError::NotLatestVersion(_))),
        "{err}"
    );
    tx.commit().unwrap();
    drop(w);
    let r = verify(&env, true);
    assert_eq!(r.result(), "ok", "{:?}", r.findings);
}
