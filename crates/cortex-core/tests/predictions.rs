//! Spec 24 (check dates for hypotheses, D-076): the acceptance tests of §8 on an invented record.
//! The commitment is an ordinary sealed record of the person; the four columns are parsed from its
//! text; the result is an ordinary outcome of the person; the count always has its base and never
//! reaches an AI. The model path runs against `llm::FakeProvider` only.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::directions::predict::{self, NewPrediction};
use cortex_core::directions::{self, store as dstore};
use cortex_core::directions_view::{self, DirectionPatch, Filter, NewDirection};
use cortex_core::ledger::Ledger;
use cortex_core::lessons::Deps;
use cortex_core::memory_view;
use cortex_core::recall::{self, RecallRequest};
use cortex_core::{inbox, record, Error};
use cortex_verify::envelope::Envelope;
use cortex_verify::hash::{self, EntryInput, ZERO};
use lessons_common::*;
use rusqlite::Connection;
use serde_json::{json, Value};

/// Run `f` in one write transaction with the ledger, as the service does.
fn write<T>(env: &Env, f: impl FnOnce(&Connection, &Ledger<'_>) -> T) -> T {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let ledger = Ledger::load(&tx, &env.clock).unwrap();
    let out = f(&tx, &ledger);
    tx.commit().unwrap();
    out
}

fn predict_new(
    env: &Env,
    prediction: &str,
    criterion: &str,
    by: &str,
    percent: Option<u8>,
) -> (String, i64) {
    write(env, |c, l| {
        predict::commit(
            c,
            l,
            &NewPrediction {
                prediction: prediction.into(),
                criterion: criterion.into(),
                check_by: by.into(),
                percent,
                ..NewPrediction::default()
            },
        )
        .unwrap()
    })
}

fn page(env: &Env, status: &str, today: &str) -> Value {
    let f = Filter::new(Some(status.into()), None, None, None, None, None)
        .unwrap()
        .on(today);
    directions_view::list(&env.db.reader().unwrap(), &f).unwrap()
}

fn card_of(env: &Env, kind: &str, direction: &str) -> String {
    env.text(
        "SELECT id FROM inbox_items WHERE kind = ?1 AND object_id = ?2 ORDER BY created_at DESC LIMIT 1",
        &[&kind, &direction],
    )
}

fn answer(env: &Env, card: &str, action: &str, value: Option<&str>) -> Result<Value, Error> {
    write(env, |c, l| predict::answer(c, l, card, action, value))
}

fn run(env: &Env, step: &str, deps: &Deps<'_>) -> Value {
    let job = env.queue(step, &json!({}));
    if step == directions::STEP_DIRECTIONS {
        directions::run_directions_job(&env.db, &env.clock, &job, deps).unwrap()
    } else {
        directions::run_outcomes_job(&env.db, &env.clock, &job, deps).unwrap()
    }
}

/// 2026-10-22, the day the invented record begins.
const DAY0: &str = "2026-10-22";

// ------------------------------------------------------------------------------------------------
// 1. the commitment passes `cortex verify`; the test vectors stay byte-identical
// ------------------------------------------------------------------------------------------------

#[test]
fn t1_the_commitment_is_an_ordinary_sealed_record_and_verify_passes() {
    let env = bare();
    let (dir, seq) = predict_new(
        &env,
        "The beta ships to outside users",
        "Ten people outside the team run it on their own Macs",
        "2027-06-30",
        Some(70),
    );
    env.verify_ok();
    // the entry: op add, author human, an ordinary record envelope, kind idea, source manual
    let (op, author, env_bytes): (String, String, Vec<u8>) = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT e.op, e.author, p.envelope FROM ledger_entries e JOIN ledger_payloads p ON p.seq = e.seq \
              WHERE e.seq = ?1",
            [seq],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((op.as_str(), author.as_str()), ("add", "human"));
    let e = Envelope::decode(&env_bytes).unwrap();
    assert_eq!(e.payload_type, "record");
    assert_eq!(e.kind.as_deref(), Some("idea"));
    assert_eq!(e.source_kind.as_deref(), Some("manual"));
    assert_eq!(e.speaker.as_deref(), Some("user"));
    assert_eq!(e.result, None);
    assert_eq!(
        e.text,
        "Prediction: The beta ships to outside users\nHolds if: Ten people outside the team run it on their own Macs\nCheck by: 2027-06-30\nProbability: 70 %"
    );
    // no new field: the envelope encodes back to the same bytes
    assert_eq!(e.encode().unwrap(), env_bytes);
    assert_eq!(
        env.text("SELECT kind FROM directions WHERE id = ?1", &[&dir]),
        "hypothesis"
    );
    // TV-1 and TV-2 of 06 §1.12 are unchanged
    let mut tv1 = Envelope::record("Cafe\u{301} idea:\r\nsell proofs, not data.", "user");
    tv1.kind = Some("idea".into());
    tv1.source_kind = Some("manual".into());
    let salt: [u8; 32] = core::array::from_fn(|i| u8::try_from(i).unwrap());
    let ch = hash::content_hash(&salt, &tv1.encode().unwrap());
    let entry = hash::entry_hash(&EntryInput {
        prev_hash: &ZERO,
        seq: 1,
        sealed_at_us: 1_796_220_000_000_000,
        author: "human",
        content_hash: &ch,
        op: "add",
        refers_to_seq: None,
        reaction: None,
        claimed_at_us: None,
        entry_id: "01KBF5W4R0000000000000000A",
    });
    assert_eq!(
        hex::encode(entry),
        "f426529659598cfb0f969b37c6b7815f9d9f13f5e7ee0c535fb72d6a8449af34"
    );
    // after a result, verify still passes (the outcome is an ordinary `op = outcome`)
    env.clock.set(T0 + 300 * DAY);
    write(&env, |c, l| predict::ask_due(c, l).unwrap());
    let card = card_of(&env, predict::INBOX_DUE, &dir);
    answer(&env, &card, "held", Some("It shipped in May.")).unwrap();
    env.verify_ok();
}

// ------------------------------------------------------------------------------------------------
// 2. every column stands word for word in the sealed text; no `Check by`, no columns
// ------------------------------------------------------------------------------------------------

#[test]
fn t2_each_column_is_quoted_from_the_sealed_text_and_nothing_else_sets_them() {
    let env = bare();
    let (dir, seq) = predict_new(
        &env,
        "Per-seat pricing doubles the trial conversions",
        "At least 8 % of trials convert in the first month",
        "2027-03-31",
        Some(35),
    );
    let row = env
        .objects(
            "SELECT commit_seq, resolve_by, criterion, probability FROM directions WHERE id = ?1",
            &[&dir],
        )
        .pop()
        .unwrap();
    let sealed = env.text("SELECT text FROM records WHERE ledger_seq = ?1", &[&seq]);
    assert_eq!(row["commit_seq"], seq);
    assert!(sealed.contains(&format!(
        "Check by: {}",
        row["resolve_by"].as_str().unwrap()
    )));
    assert!(sealed.contains(&format!("Holds if: {}", row["criterion"].as_str().unwrap())));
    let pct = (row["probability"].as_f64().unwrap() * 100.0).round() as u32;
    assert!(
        sealed.contains(&format!("Probability: {pct} %")),
        "{sealed}"
    );
    assert_eq!(
        env.num("SELECT ledger_seq FROM records WHERE text = ?1", &[&sealed]),
        seq
    );

    // a direction without Check by: no column at all
    let plain = write(&env, |c, l| {
        directions_view::add(
            c,
            l,
            &NewDirection {
                statement: "I suspect the cache causes the slow start".into(),
                kind: Some("hypothesis".into()),
                ..NewDirection::default()
            },
        )
        .unwrap()
    });
    let pid = plain["direction"]["id"].as_str().unwrap().to_string();
    assert_eq!(plain["direction"]["prediction"], Value::Null);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM directions WHERE id = ?1 AND commit_seq IS NULL AND resolve_by IS NULL \
               AND criterion IS NULL AND probability IS NULL",
            &[&pid]
        ),
        1
    );
    // a record of the person without `Check by` is no commitment: applying it is refused
    let half_seq = write(&env, |c, l| {
        let v = directions_view::add(
            c,
            l,
            &NewDirection {
                statement: "Prediction: the import gets faster".into(),
                kind: Some("hypothesis".into()),
                ..NewDirection::default()
            },
        )
        .unwrap();
        v["direction"]["first_seq"].as_i64().unwrap()
    });
    let err = write(&env, |c, _| {
        predict::apply(c, &pid, half_seq, env.now()).unwrap_err()
    });
    assert!(matches!(err, Error::Invalid(_)), "{err}");
    assert_eq!(
        env.num(
            "SELECT count(*) FROM directions WHERE commit_seq IS NOT NULL",
            &[]
        ),
        1
    );
    // the columns are only for a hypothesis
    let idea = write(&env, |c, l| {
        directions_view::add(
            c,
            l,
            &NewDirection {
                statement: "Ship a dark theme".into(),
                kind: Some("idea".into()),
                ..NewDirection::default()
            },
        )
        .unwrap()
    });
    let iid = idea["direction"]["id"].as_str().unwrap().to_string();
    let err = write(&env, |c, _| {
        predict::apply(c, &iid, seq, env.now()).unwrap_err()
    });
    assert!(err.to_string().contains("only a hypothesis"), "{err}");
    // the modal: Holds if without Check by, or a check date on an idea, is refused
    let err = write(&env, |c, l| {
        directions_view::add(
            c,
            l,
            &NewDirection {
                statement: "x".into(),
                kind: Some("hypothesis".into()),
                holds_if: Some("y".into()),
                ..NewDirection::default()
            },
        )
        .unwrap_err()
    });
    assert!(err.to_string().contains("Check by"), "{err}");
    let err = write(&env, |c, l| {
        directions_view::add(
            c,
            l,
            &NewDirection {
                statement: "x".into(),
                kind: Some("plan".into()),
                holds_if: Some("y".into()),
                check_by: Some("2027-01-01".into()),
                ..NewDirection::default()
            },
        )
        .unwrap_err()
    });
    assert!(err.to_string().contains("only a hypothesis"), "{err}");
    // a check date that is not after today is refused
    let err = write(&env, |c, l| {
        predict::commit(
            c,
            l,
            &NewPrediction {
                prediction: "a".into(),
                criterion: "b".into(),
                check_by: DAY0.into(),
                ..NewPrediction::default()
            },
        )
        .unwrap_err()
    });
    assert!(err.to_string().contains("after today"), "{err}");
    // the sealed words of a prediction are not edited by hand
    let err = write(&env, |c, l| {
        directions_view::update(
            c,
            l.clock.now_ms(),
            &dir,
            &DirectionPatch {
                statement: Some("Per-seat pricing triples conversions".into()),
                status: None,
            },
        )
        .unwrap_err()
    });
    assert!(err.to_string().contains("amend"), "{err}");
}

// ------------------------------------------------------------------------------------------------
// 3. J9: 0.95 sure against a committed hypothesis is no outcome, only a question
// ------------------------------------------------------------------------------------------------

#[test]
fn t3_j9_never_records_an_outcome_for_a_prediction_it_asks() {
    let env = bare();
    let pre = env.talk(
        "pre",
        None,
        T0 - 35 * DAY,
        &[("user", "notes for the release")],
        false,
    );
    let space = env.open_space(&pre, "Building", "all");
    let (dir, _) = write(&env, |c, l| {
        predict::commit(
            c,
            l,
            &NewPrediction {
                prediction: "The beta ships to ten outside users".into(),
                criterion: "Ten outside users run the beta".into(),
                check_by: "2027-06-30".into(),
                space: Some(space.clone()),
                ..NewPrediction::default()
            },
        )
        .unwrap()
    });
    let later = env.talk(
        "later",
        None,
        T0 - 2 * DAY,
        &[
            ("user", "the beta works now, ten outside users run it"),
            ("assistant", "Great."),
        ],
        false,
    );
    env.open_space(&later, "Building", "all");
    let entries = env.num("SELECT count(*) FROM ledger_entries", &[]);
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = env.deps(Some(&ai), None);
    fake.push_text(
        &json!({"directions":[],"dead_ends":[],"outcomes":[{"direction_ref":"Y1","result":"confirmed",
                "summary":"The beta shipped.","confidence":0.95,
                "evidence":[{"r":"r1","quote":"the beta works now, ten outside users run it"}]}]})
        .to_string(),
        500,
        100,
    );
    let d = run(&env, directions::STEP_OUTCOMES, &deps);
    assert_eq!(
        json!([d["matched"], d["outcomes"], d["asked"]]),
        json!([1, 0, 1]),
        "{d}"
    );
    assert_eq!(env.num("SELECT count(*) FROM outcomes", &[]), 0);
    assert_eq!(env.num("SELECT count(*) FROM ledger_entries", &[]), entries);
    assert_eq!(
        env.text("SELECT status FROM directions WHERE id = ?1", &[&dir]),
        "open"
    );
    let card = env
        .objects("SELECT * FROM inbox_items WHERE object_id = ?1", &[&dir])
        .pop()
        .unwrap();
    assert_eq!(card["kind"], predict::INBOX_DUE);
    let payload: Value = serde_json::from_str(card["payload_json"].as_str().unwrap()).unwrap();
    assert_eq!(payload["suggested"], "confirmed");
    assert_eq!(payload["confidence"], 0.95);

    // the store refuses an outcome of a model or an agent outright; the person's is recorded
    let draft = dstore::OutcomeDraft {
        direction_id: dir.clone(),
        result: "confirmed".into(),
        summary: String::new(),
        confidence: 0.99,
        evidence: vec![],
    };
    for by in ["ai", "agent"] {
        let r = write(&env, |c, l| {
            dstore::record_outcome(c, l, &draft, by, "test", None, env.now()).unwrap()
        });
        assert_eq!(r, dstore::Recorded::Skipped { why: "committed" });
    }
    // without a model the closest direction is asked about the same way (no outcome_check card)
    let d = run(&env, directions::STEP_OUTCOMES, &env.deps(None, None));
    assert_eq!(d["outcomes"], 0, "{d}");
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE kind = 'outcome_check'",
            &[]
        ),
        0
    );
    // the person answers the card: an ordinary outcome, detected_by = user
    let id = card["id"].as_str().unwrap();
    answer(&env, id, "held", None).unwrap();
    assert_eq!(
        env.text(
            "SELECT detected_by FROM outcomes WHERE direction_id = ?1",
            &[&dir]
        ),
        "user"
    );
    env.verify_ok();
}

// ------------------------------------------------------------------------------------------------
// 4. 500 recalls never carry a count or a hit rate
// ------------------------------------------------------------------------------------------------

#[test]
fn t4_five_hundred_recalls_never_carry_a_count_line_or_a_hit_rate() {
    let env = bare();
    env.talk(
        "talk",
        None,
        T0 - 30 * DAY,
        &[
            (
                "user",
                "my guess is the beta ships by June and pricing per seat works",
            ),
            ("assistant", "We will see in June whether the beta ships."),
            (
                "user",
                "I think that the sync engine holds up with ten users",
            ),
        ],
        false,
    );
    run(&env, directions::STEP_DIRECTIONS, &env.deps(None, None));
    let mut dirs = Vec::new();
    for (i, (p, c)) in [
        ("The beta ships by June", "Ten outside users run it"),
        (
            "Per-seat pricing doubles conversions",
            "Eight percent of trials convert",
        ),
        (
            "The sync engine holds up with ten users",
            "No conflict in a week of use",
        ),
        (
            "The forecast of signups is right",
            "Within ten signups of the forecast",
        ),
    ]
    .iter()
    .enumerate()
    {
        dirs.push(predict_new(&env, p, c, "2026-11-30", Some(40 + i as u8 * 10)).0);
    }
    env.clock.set(T0);
    write(&env, |c, l| predict::ask_due(c, l).unwrap());
    for (dir, a) in dirs.iter().zip(["held", "failed", "void"]) {
        let card = card_of(&env, predict::INBOX_DUE, dir);
        answer(&env, &card, a, Some("as it turned out")).unwrap();
    }
    let counts = page(&env, "due", "2026-12-01")["predictions"].clone();
    assert_eq!(counts["checked"], 3);
    let bad = regex::Regex::new(
        r"(?i)\b\d+\s+checked\b|\b\d+\s+(held|failed|void)\b|·\s*\d+\s+open|came true|hit rate|trefferquote|accuracy|\d+\s*(%|percent)\s+(of\s+)?(your\s+)?(predictions|forecasts|guesses)|(predictions|forecasts)\s+(were\s+)?(right|correct)",
    )
    .unwrap();
    let words = [
        "beta",
        "ship",
        "june",
        "pricing",
        "seat",
        "sync",
        "engine",
        "users",
        "forecast",
        "signups",
        "prediction",
        "held",
        "failed",
        "checked",
        "check",
        "date",
        "guess",
        "hit",
        "rate",
        "open",
        "how",
        "many",
        "were",
        "right",
        "count",
        "void",
    ];
    let clients = ["claude-code", "codex", "cursor", "chatgpt"];
    let reader = env.db.reader().unwrap();
    let engine = recall::Env {
        now_ms: env.now(),
        caches: None,
        embedder: None,
        tokens: &Words,
    };
    let mut seed: u64 = 0x2024_1206;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) as usize) % n
    };
    let mut nonempty = 0;
    for i in 0..500 {
        let len = 1 + next(6);
        let q: Vec<&str> = (0..len).map(|_| words[next(words.len())]).collect();
        let req = RecallRequest::new(&q.join(" "), clients[next(clients.len())]);
        let a = recall::recall(&reader, &engine, &req).unwrap();
        assert!(
            !bad.is_match(&a.text),
            "recall {i} ({}) carries a count:\n{}",
            q.join(" "),
            a.text
        );
        if a.text.contains("beta") || a.text.contains("seat") {
            nonempty += 1;
        }
    }
    // the predictions were findable; only the count stayed out
    assert!(nonempty > 0);
}

// ------------------------------------------------------------------------------------------------
// 5. after an amend the first version counts
// ------------------------------------------------------------------------------------------------

#[test]
fn t5_after_an_amend_the_first_sealed_version_still_counts() {
    let env = bare();
    let (dir, seq) = predict_new(
        &env,
        "The app starts in under a second",
        "Cold start below 1.0 s on an M1",
        "2027-02-28",
        Some(60),
    );
    let before = page(&env, "all", DAY0);
    // the person changes their estimate: an amend of the record, the old version stays visible
    let (rec, src, conv): (String, String, Option<String>) = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT id, source_id, conversation_id FROM records WHERE ledger_seq = ?1",
            [seq],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    write(&env, |c, l| {
        let text = "Prediction: The app starts in under a second\nHolds if: Cold start below 2.0 s on an M1\nCheck by: 2027-12-31\nProbability: 90 %";
        record::write_record(
            c,
            l,
            &record::NewRecord {
                source_id: src.clone(),
                source_kind: "manual".into(),
                dedupe_key: "amend-1".into(),
                conversation_id: conv.clone(),
                position: 1,
                speaker: "user".into(),
                author: "human".into(),
                kind: Some("idea".into()),
                text: text.into(),
                text_for_fp: text.into(),
                live: true,
                version_of: Some((rec.clone(), u64::try_from(seq).unwrap(), 1)),
                meta: json!({}),
                ..record::NewRecord::default()
            },
        )
        .unwrap()
    });
    env.verify_ok();
    assert_eq!(
        env.num(
            "SELECT count(*) FROM records WHERE version_of = ?1",
            &[&rec]
        ),
        1
    );
    // a rebuild of the derived columns reads the first version again
    write(&env, |c, _| predict::rederive(c, env.now()).unwrap());
    let row = env
        .objects(
            "SELECT commit_seq, resolve_by, criterion, probability FROM directions WHERE id = ?1",
            &[&dir],
        )
        .pop()
        .unwrap();
    assert_eq!(
        row,
        json!({"commit_seq": seq, "resolve_by": "2027-02-28", "criterion": "Cold start below 1.0 s on an M1",
               "probability": 0.6})
    );
    let after = page(&env, "all", DAY0);
    assert_eq!(after["predictions"], before["predictions"]);
    let d = &after["directions"][0];
    assert_eq!(d["prediction"]["check_by"], "2027-02-28");
    assert_eq!(d["prediction"]["amended"], true);
    assert_eq!(before["directions"][0]["prediction"]["amended"], false);
}

// ------------------------------------------------------------------------------------------------
// 6. the count equals an SQL reference and is never shown without its base
// ------------------------------------------------------------------------------------------------

#[test]
fn t6_the_count_equals_the_sql_reference_and_always_has_its_base() {
    let env = bare();
    let mut ids = Vec::new();
    for i in 0..9 {
        let by = if i < 6 { "2026-11-20" } else { "2027-05-31" };
        ids.push(
            predict_new(
                &env,
                &format!("Guess number {i} comes true"),
                &format!("Criterion {i} is met"),
                by,
                None,
            )
            .0,
        );
    }
    // a hypothesis without a date is not part of the count
    write(&env, |c, l| {
        directions_view::add(
            c,
            l,
            &NewDirection {
                statement: "I suspect the cache slows the start".into(),
                kind: Some("hypothesis".into()),
                ..NewDirection::default()
            },
        )
        .unwrap()
    });
    env.clock.set(T0);
    let asked = write(&env, |c, l| predict::ask_due(c, l).unwrap());
    assert_eq!(asked.len(), 6);
    // asked once: the heartbeat runs every minute
    assert!(write(&env, |c, l| predict::ask_due(c, l).unwrap()).is_empty());
    let due = |i: usize| card_of(&env, predict::INBOX_DUE, &ids[i]);
    answer(&env, &due(0), "held", Some("It did.")).unwrap();
    answer(&env, &due(1), "held", None).unwrap();
    answer(&env, &due(2), "failed", Some("Only six of ten.")).unwrap();
    answer(&env, &due(3), "void", Some("The plan changed.")).unwrap();
    // answered, then taken back: open again
    let fourth = due(4);
    answer(&env, &fourth, "held", None).unwrap();
    write(&env, |c, _| predict::undo(c, &fourth, env.now()).unwrap());
    // the person records "Tested" by hand: not a result of the prediction, it stays open
    write(&env, |c, l| {
        directions_view::record_outcome(
            c,
            l,
            &ids[6],
            &directions_view::NewOutcome {
                status: "tested".into(),
                text: "built a first version".into(),
                evidence: vec![],
            },
        )
        .unwrap()
    });
    // an answer twice is refused, an unknown answer too
    assert!(answer(&env, &due(0), "failed", None).is_err());
    assert!(answer(&env, &due(5), "maybe", None).is_err());

    let reference = |c: &Connection| -> Value {
        c.query_row(
            "WITH p AS (
               SELECT d.id, CASE WHEN d.status IN ('held','failed','dropped') AND o.detected_by = 'user'
                                 THEN d.status ELSE 'open' END AS bucket
                 FROM directions d LEFT JOIN outcomes o ON o.direction_id = d.id AND o.ledger_seq = d.outcome_seq
                WHERE d.commit_seq IS NOT NULL)
             SELECT sum(bucket <> 'open'), sum(bucket = 'held'), sum(bucket = 'failed'), sum(bucket = 'dropped'),
                    sum(bucket = 'open'), count(*) FROM p",
            [],
            |r| {
                Ok(json!({"checked": r.get::<_, i64>(0)?, "held": r.get::<_, i64>(1)?,
                          "failed": r.get::<_, i64>(2)?, "void": r.get::<_, i64>(3)?,
                          "open": r.get::<_, i64>(4)?, "total": r.get::<_, i64>(5)?}))
            },
        )
        .unwrap()
    };
    let v = page(&env, "due", "2026-12-01");
    let want = reference(&env.db.reader().unwrap());
    assert_eq!(v["predictions"], want);
    assert_eq!(
        want,
        json!({"checked": 4, "held": 2, "failed": 1, "void": 1, "open": 5, "total": 9})
    );
    let c: predict::Counts = predict::counts(&env.db.reader().unwrap(), "1 = 1", &[]).unwrap();
    // a number without its base is an error: the line names checked and open, and they add up
    let line = c.line();
    assert_eq!(line, "4 checked · 2 held · 1 failed · 1 void · 5 open");
    assert!(base_shown(&line), "{line}");
    assert!(!base_shown("2 held · 1 failed"));
    assert!(!base_shown("2 held"));
    assert_eq!(c.checked + c.open, c.total);
    assert_eq!(c.held + c.failed + c.void, c.checked);
    // the filter Due: open predictions whose date is past or within 14 days, oldest date first
    assert_eq!(v["counts"]["due"], 2);
    let shown: Vec<&str> = v["directions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert_eq!(shown, [ids[4].as_str(), ids[5].as_str()]);
    assert_eq!(v["directions"][0]["prediction"]["result"], "open");
    // fourteen days before the later date, those come in
    assert_eq!(page(&env, "due", "2027-05-17")["counts"]["due"], 5);
    assert_eq!(page(&env, "due", "2027-05-16")["counts"]["due"], 2);
}

/// The test of "a number never stands without its base": the line has the checked and the open
/// ones, and the parts add up.
fn base_shown(line: &str) -> bool {
    let n = |word: &str| -> Option<i64> {
        line.split(" · ")
            .find_map(|p| p.strip_suffix(&format!(" {word}")))
            .and_then(|x| x.trim().parse().ok())
    };
    match (n("checked"), n("held"), n("failed"), n("void"), n("open")) {
        (Some(c), Some(h), Some(f), Some(v), Some(_)) => c == h + f + v,
        _ => false,
    }
}

// ------------------------------------------------------------------------------------------------
// 7. two devices show the same count after the sync
// ------------------------------------------------------------------------------------------------

#[test]
fn t7_two_devices_show_the_same_count() {
    let env = bare();
    let mut ids = Vec::new();
    for (i, by) in ["2026-11-10", "2026-11-12", "2027-01-15"]
        .iter()
        .enumerate()
    {
        ids.push(
            predict_new(
                &env,
                &format!("Thing {i} happens"),
                "It is seen",
                by,
                Some(50),
            )
            .0,
        );
    }
    env.clock.set(T0);
    write(&env, |c, l| predict::ask_due(c, l).unwrap());
    answer(
        &env,
        &card_of(&env, predict::INBOX_DUE, &ids[0]),
        "failed",
        None,
    )
    .unwrap();
    // the record as a synced folder carries it: the same encrypted file on a second Mac
    let a = page(&env, "due", "2026-12-01");
    env.db
        .writer()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("cortex.db");
    let src: String = env
        .db
        .reader()
        .unwrap()
        .query_row("PRAGMA database_list", [], |r| r.get(2))
        .unwrap();
    std::fs::copy(&src, &copy).unwrap();
    let b_db = cortex_core::db::Db::open(&copy, &[5u8; 32]).unwrap();
    // device B derives the columns itself from the sealed texts
    {
        let w = b_db.writer();
        w.execute(
            "UPDATE directions SET resolve_by = NULL, criterion = NULL, probability = NULL",
            [],
        )
        .unwrap();
        predict::rederive(&w, T0).unwrap();
    }
    let f = Filter::new(Some("due".into()), None, None, None, None, None)
        .unwrap()
        .on("2026-12-01");
    let b = directions_view::list(&b_db.reader().unwrap(), &f).unwrap();
    assert_eq!(a["predictions"], b["predictions"]);
    assert_eq!(a["counts"]["due"], b["counts"]["due"]);
    assert_eq!(
        a["predictions"],
        json!({"checked": 1, "held": 0, "failed": 1, "void": 0, "open": 2, "total": 3})
    );
}

// ------------------------------------------------------------------------------------------------
// 8. `failed` writes exactly one dead end with the person's sentence
// ------------------------------------------------------------------------------------------------

#[test]
fn t8_failed_writes_exactly_one_dead_end_with_the_persons_reason() {
    let env = bare();
    let (dir, _) = predict_new(
        &env,
        "The survey gets 200 answers",
        "200 complete answers by the deadline",
        "2026-11-15",
        Some(55),
    );
    let (quiet, _) = predict_new(
        &env,
        "The old export keeps working",
        "No bug report about it",
        "2026-11-15",
        None,
    );
    env.clock.set(T0);
    write(&env, |c, l| predict::ask_due(c, l).unwrap());
    let card = card_of(&env, predict::INBOX_DUE, &dir);
    // the card says what was predicted, by when and since when
    let item = memory_view::inbox_item(&env.db.reader().unwrap(), &card).unwrap();
    assert_eq!(
        (item.head.as_str(), item.title.as_str()),
        ("PREDICTION", "Did it hold?")
    );
    assert_eq!(
        item.body["direction"]["criterion"],
        "200 complete answers by the deadline"
    );
    assert_eq!(item.body["direction"]["check_by"], "2026-11-15");
    assert!(item.body["direction"]["committed_at"].as_i64().is_some());
    let ids: Vec<&str> = item.actions.iter().map(|a| a.id).collect();
    assert_eq!(ids, ["held", "failed", "void"]);
    // the general Inbox route does not answer it without the ledger
    assert!(memory_view::resolve(
        &env.db.writer(),
        &card,
        "failed",
        None,
        &Words,
        env.now(),
        cortex_core::spaces_view::Opening::Refused
    )
    .is_err());

    answer(&env, &card, "failed", Some("Only 64 people answered.")).unwrap();
    let dead = env.objects("SELECT * FROM dead_ends WHERE direction_id = ?1", &[&dir]);
    assert_eq!(dead.len(), 1);
    assert_eq!(dead[0]["reason"], "Only 64 people answered.");
    assert_eq!(dead[0]["statement"], "The survey gets 200 answers");
    assert_eq!(dead[0]["created_by"], "user");
    assert_eq!(
        env.text("SELECT status FROM directions WHERE id = ?1", &[&dir]),
        "failed"
    );
    assert_eq!(
        env.text(
            "SELECT result FROM outcomes WHERE direction_id = ?1",
            &[&dir]
        ),
        "refuted"
    );
    // without a sentence the reason names the date and the criterion
    answer(
        &env,
        &card_of(&env, predict::INBOX_DUE, &quiet),
        "failed",
        None,
    )
    .unwrap();
    assert_eq!(
        env.text(
            "SELECT reason FROM dead_ends WHERE direction_id = ?1",
            &[&quiet]
        ),
        "Did not hold by 2026-11-15: No bug report about it"
    );
    assert_eq!(env.num("SELECT count(*) FROM dead_ends", &[]), 2);
    // taken back: the dead end goes, the prediction is open again, its card too
    write(&env, |c, _| predict::undo(c, &card, env.now()).unwrap());
    assert_eq!(
        env.num(
            "SELECT count(*) FROM dead_ends WHERE direction_id = ?1",
            &[&dir]
        ),
        0
    );
    assert_eq!(
        inbox::get(&env.db.reader().unwrap(), &card).unwrap().status,
        "open"
    );
    // void is stored as dropped and writes no dead end
    answer(&env, &card, "void", None).unwrap();
    assert_eq!(
        env.text("SELECT status FROM directions WHERE id = ?1", &[&dir]),
        "dropped"
    );
    assert_eq!(env.num("SELECT count(*) FROM dead_ends", &[]), 1);
    env.verify_ok();
}

// ------------------------------------------------------------------------------------------------
// 9. the extractor only writes cards; without a click there is no commitment
// ------------------------------------------------------------------------------------------------

#[test]
fn t9_the_extractor_only_suggests_and_nothing_is_committed_without_the_person() {
    let env = bare();
    let conv = env.talk(
        "plan",
        None,
        T0 - 30 * DAY,
        &[
            ("user", "I think that the beta ships by June."),
            ("assistant", "That leaves seven months."),
            (
                "user",
                "I suspect the cache is the reason for the slow start.",
            ),
        ],
        false,
    );
    let d = run(&env, directions::STEP_DIRECTIONS, &env.deps(None, None));
    assert_eq!(d["check_dates"], 1, "{d}");
    let hyp = env.text(
        "SELECT id FROM directions WHERE statement LIKE '%beta ships by June%'",
        &[],
    );
    let card = card_of(&env, predict::INBOX_SUGGEST, &hyp);
    // a card, nothing else: no commitment record, no column
    assert_eq!(
        env.num(
            "SELECT count(*) FROM directions WHERE commit_seq IS NOT NULL",
            &[]
        ),
        0
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM records r JOIN sources s ON s.id = r.source_id WHERE s.kind = 'manual'",
            &[]
        ),
        0
    );
    let item = memory_view::inbox_item(&env.db.reader().unwrap(), &card).unwrap();
    assert_eq!(item.title, "Add a check date?");
    assert_eq!(item.body["suggestion"]["check_by"], "2027-06-30");
    assert_eq!(item.body["time_words"], "by June");
    // the head is not the title again, and "Holds if" is a condition, not the statement repeated
    // (critic p5 item 12, D-098)
    assert_eq!(item.head, "PREDICTION");
    let statement = item.body["statement"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let holds = item.body["suggestion"]["holds_if"]
        .as_str()
        .unwrap_or_default();
    assert_ne!(holds, statement);
    assert!(!holds.to_lowercase().starts_with("i think"), "{holds}");
    assert!(holds.ends_with("on or before 30 Jun 2027."), "{holds}");
    // the hypothesis without a time reference gets no card
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE kind = ?1",
            &[&predict::INBOX_SUGGEST]
        ),
        1
    );
    // more runs ask nothing again, and still commit nothing
    run(&env, directions::STEP_DIRECTIONS, &env.deps(None, None));
    run(&env, directions::STEP_OUTCOMES, &env.deps(None, None));
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE kind = ?1",
            &[&predict::INBOX_SUGGEST]
        ),
        1
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM directions WHERE commit_seq IS NOT NULL",
            &[]
        ),
        0
    );
    // the person edits the fields and answers: now it is sealed
    let fields = json!({"prediction": "The beta ships by June", "holds_if": "Ten outside users run the beta",
                        "check_by": "2027-06-30", "probability": 65})
    .to_string();
    answer(&env, &card, "commit", Some(&fields)).unwrap();
    let row = env
        .objects(
            "SELECT commit_seq, resolve_by, criterion, probability, kind, first_seq FROM directions WHERE id = ?1",
            &[&hyp],
        )
        .pop()
        .unwrap();
    assert_eq!(row["resolve_by"], "2027-06-30");
    assert_eq!(row["criterion"], "Ten outside users run the beta");
    assert_eq!(row["probability"], 0.65);
    // the hypothesis keeps the day it first came up; the commitment is the later entry
    assert!(row["commit_seq"].as_i64().unwrap() > row["first_seq"].as_i64().unwrap());
    assert_eq!(
        env.num(
            "SELECT count(*) FROM records r JOIN sources s ON s.id = r.source_id WHERE s.kind = 'manual'",
            &[]
        ),
        1
    );
    // the answer cannot be taken back: the commitment is sealed
    assert!(write(&env, |c, _| predict::undo(c, &card, env.now())).is_err());
    let _ = conv;
    env.verify_ok();
}

// ------------------------------------------------------------------------------------------------
// 10. the RAM budgets of spec 20 are unchanged (the step adds no cache and no resident state)
// ------------------------------------------------------------------------------------------------

#[test]
fn t10_no_cache_or_resident_state_is_added() {
    // the page cache of a connection stays at 4 MiB (spec 20); the budgets themselves are pinned in
    // `cortex::mem::tests::the_budgets_are_those_of_the_spec`
    assert_eq!(cortex_core::db::CACHE_KIB, 4096);
    // the whole count is one query over the table, nothing kept between calls
    let env = bare();
    predict_new(&env, "a", "b", "2027-01-01", None);
    let c = predict::counts(&env.db.reader().unwrap(), "1 = 1", &[]).unwrap();
    assert_eq!(c.total, 1);
    assert_eq!(c.open, 1);
}
