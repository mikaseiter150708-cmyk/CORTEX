//! Phase 6, item 21: Range numbers, bridges and transfers (spec 19 §1, §3, §4; tests 3, 4, 8 and the
//! numbers against SQL reference queries). The fields are set by hand here — the field classifier
//! belongs to phase 5.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::range_detect as range;
use lessons_common::*;
use rusqlite::params;
use serde_json::json;

fn tz() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::get("Europe/Zurich").unwrap()
}

fn fields(env: &Env) {
    // the migration seeds the field taxonomy (V0036); these tests use their own three fields
    env.exec("DELETE FROM fields", []);
    env.exec(
        "INSERT INTO fields(id, name) VALUES (1, 'Physics'), (2, 'Finance'), (3, 'Music')",
        [],
    );
}

fn put(env: &Env, record: &str, field: i64, w: f64) {
    env.exec(
        "INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, ?2, ?3)",
        params![record, field, w],
    );
}

fn recs(env: &Env, conv: &str) -> Vec<String> {
    env.rows(&format!(
        "SELECT id FROM records WHERE conversation_id = '{conv}' ORDER BY position, num"
    ))
    .iter()
    .map(|r| r[0].as_str().unwrap().to_string())
    .collect()
}

#[test]
fn bridges_need_evidence_from_two_fields() {
    let env = bare();
    fields(&env);
    let both = env.talk(
        "both",
        None,
        T0,
        &[
            (
                "user",
                "heat diffusion in a metal rod follows the same equation",
            ),
            (
                "user",
                "option prices could follow that diffusion equation too",
            ),
        ],
        false,
    );
    let one = env.talk(
        "one",
        None,
        T0 + HOUR,
        &[
            ("user", "the rod cools slowly"),
            ("user", "the rod is copper"),
        ],
        false,
    );
    let b = recs(&env, &both);
    put(&env, &b[0], 1, 0.9);
    put(&env, &b[1], 2, 0.8);
    put(&env, &b[1], 1, 0.2);
    for r in recs(&env, &one) {
        put(&env, &r, 1, 0.9);
    }
    // a note resting on records of two fields
    let note = "note_0000000000000000000000NOTE1";
    let o = recs(&env, &one);
    env.exec(
        "INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('note', ?1, ?2, ?4), ('note', ?1, ?3, ?4)",
        params![note, o[0], b[1], T0],
    );
    let w = env.db.writer();
    let (looked, stored) = range::detect_bridges(&w, env.now()).unwrap();
    assert_eq!((looked, stored), (3, 2));
    drop(w);
    let rows = env.rows(
        "SELECT object_type, object_id, fields_json, a_id, c_id FROM bridges ORDER BY object_type",
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0], "conversation");
    assert_eq!(rows[0][1], json!(both));
    assert_eq!(rows[0][2], json!("[\"Physics\",\"Finance\"]"));
    assert_eq!(rows[0][3], json!(b[0]));
    assert_eq!(rows[0][4], json!(b[1]));
    assert_eq!(rows[1][0], "note");
    // test 3: the one-field conversation is no bridge
    assert_eq!(
        env.num("SELECT count(*) FROM bridges WHERE object_id = ?1", &[&one]),
        0
    );
    // running again changes nothing but the numbers
    let w = env.db.writer();
    range::detect_bridges(&w, env.now()).unwrap();
    drop(w);
    assert_eq!(env.num("SELECT count(*) FROM bridges", &[]), 2);
}

#[test]
fn a_repeated_sentence_is_no_transfer_and_old_rows_of_it_go() {
    // a generated sentence repeated in two fields a month apart is a duplicate, not a carried idea
    // (agent S: 60,471 of 60,502 transfers on the demo record were such repeats)
    let env = bare();
    fields(&env);
    let t = 1_767_225_600_000_i64 + 14 * DAY;
    let same = "First, we keep the current plan and do not add anything new this week.";
    let a = env.talk_at(
        "a",
        None,
        &[("assistant".to_string(), same.to_string())],
        &|_| t,
        false,
    );
    let b = env.talk_at(
        "b",
        None,
        &[(
            "assistant".to_string(),
            format!("  {}", same.to_uppercase()),
        )],
        &|_| t + 30 * DAY,
        false,
    );
    let ra = recs(&env, &a)[0].clone();
    let rb = recs(&env, &b)[0].clone();
    put(&env, &ra, 1, 1.0);
    put(&env, &rb, 2, 1.0);
    let w = env.db.writer();
    let (_, stored, _) = range::detect_transfers(&w, env.now()).unwrap();
    assert_eq!(stored, 0);
    // a row an earlier run stored for the same pair goes on the next run
    w.execute(
        "INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at)
         SELECT 'trf_00000000000000000000000OLD', 1, 2, a.ledger_seq, b.ledger_seq, 1.0, 30, 0 FROM records a, records b
          WHERE a.id = ?1 AND b.id = ?2",
        params![ra, rb],
    )
    .unwrap();
    range::detect_transfers(&w, env.now()).unwrap();
    drop(w);
    assert_eq!(env.num("SELECT count(*) FROM transfers", &[]), 0);
}

#[test]
fn transfer_from_january_to_may() {
    let env = bare();
    fields(&env);
    let jan = 1_767_225_600_000_i64 + 14 * DAY; // 2026-01-15
    let may = jan + 120 * DAY; // mid-May
    let idea_a = "pricing options with the heat diffusion equation and a random walk of particles";
    let idea_b = "pricing options with the heat diffusion equation and a random walk of particles in markets";
    let a = env.talk_at(
        "jan",
        None,
        &[("user".to_string(), idea_a.to_string())],
        &|_| jan,
        false,
    );
    let b = env.talk_at(
        "may",
        None,
        &[("user".to_string(), idea_b.to_string())],
        &|_| may,
        false,
    );
    let c = env.talk_at(
        "same-field",
        None,
        &[("user".to_string(), idea_b.to_string())],
        &|_| may + DAY,
        false,
    );
    let ra = recs(&env, &a)[0].clone();
    let rb = recs(&env, &b)[0].clone();
    let rc = recs(&env, &c)[0].clone();
    put(&env, &ra, 1, 1.0);
    put(&env, &rb, 2, 1.0);
    put(&env, &rc, 2, 1.0);
    let w = env.db.writer();
    let (_, stored, method) = range::detect_transfers(&w, env.now()).unwrap();
    assert_eq!(method, "words");
    // A → B and A → C; B → C stays in one field
    assert_eq!(stored, 2);
    drop(w);
    let t = env.rows(
        "SELECT f1.name, f2.name, t.gap_days, t.similarity > 0.8 FROM transfers t
           JOIN fields f1 ON f1.id = t.from_field JOIN fields f2 ON f2.id = t.to_field ORDER BY t.gap_days",
    );
    assert_eq!(t[0], json!(["Physics", "Finance", 120, 1]));
    // 120 days: four months
    assert_eq!(t[0][2].as_i64().unwrap() / 30, 4);
    let w = env.db.writer();
    let (_, again, _) = range::detect_transfers(&w, env.now()).unwrap();
    assert_eq!(again, 0);
}

#[test]
fn metrics_match_reference_queries() {
    let env = bare();
    fields(&env);
    let c = env.talk(
        "m",
        None,
        T0,
        &[("user", "a"), ("user", "b"), ("user", "c"), ("user", "d")],
        false,
    );
    let r = recs(&env, &c);
    put(&env, &r[0], 1, 1.0);
    put(&env, &r[1], 1, 1.0);
    put(&env, &r[2], 2, 1.0);
    put(&env, &r[3], 3, 0.5);
    put(&env, &r[3], 2, 0.5);
    let now = env.now();
    let w = env.db.writer();
    range::detect_bridges(&w, now).unwrap();
    let m = range::metrics(&w, now, &tz()).unwrap();
    // reference: weights per field in the last 30 days, shares, entropy
    let shares: Vec<f64> = w
        .prepare(
            "SELECT sum(rf.weight) FROM record_fields rf JOIN records r ON r.id = rf.record_id
              WHERE r.created_at >= ?1 GROUP BY rf.field_id",
        )
        .unwrap()
        .query_map([now - 30 * DAY], |x| x.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let total: f64 = shares.iter().sum();
    let h: f64 = shares.iter().map(|w| -(w / total) * (w / total).ln()).sum();
    assert_eq!(m["range"]["active_30d"], 3);
    assert!((m["range"]["entropy_30d"].as_f64().unwrap() - h / 3f64.ln()).abs() < 1e-12);
    let nb: i64 = w
        .query_row(
            "SELECT count(*) FROM bridges WHERE object_id IS NOT NULL",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(m["bridges"]["new_this_month"], nb);
    assert_eq!(m["bridges"]["strongest"]["object"]["id"], json!(c));
    assert_eq!(m["transfers"]["count"], 0);
    assert_eq!(m["classified"], true);
}
