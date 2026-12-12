//! Read models of the Ledger screen (08 §5.12, 06 §2.2): day blocks with their seal state, the
//! entries of a day, the Author / Op filter, paging, withheld content and the last verify result.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ledger::Ledger;
use cortex_core::ledger_view::{day_entries, days, Filter};
use cortex_core::record::{self, NewRecord};
use cortex_core::{verify, Error};
use serde_json::Value;

/// 2026-12-01 10:00 Europe/Zurich
const T0: i64 = 1_796_115_600_000;
const DAY: i64 = 86_400_000;

struct Env {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[7u8; 32]).unwrap();
    let clock = TestClock::new(T0, 1_000);
    {
        let mut w = db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&tx, "dev_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD", None)
            .unwrap();
        tx.commit().unwrap();
    }
    Env {
        _dir: dir,
        db,
        clock,
    }
}

/// One record: the owner's own words, or an imported machine answer with a claimed date.
fn add(env: &Env, text: &str, machine: bool) -> (String, u64) {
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
        speaker: if machine { "assistant" } else { "user" }.into(),
        author: if machine { "machine" } else { "human" }.into(),
        actor: machine.then(|| "agent:claude-code".to_string()),
        claimed_at_ms: machine.then_some(T0 - 300 * DAY),
        text: text.into(),
        text_for_fp: text.into(),
        live: !machine,
        meta: serde_json::json!({}),
        ..NewRecord::default()
    };
    let (id, a) = record::write_record(&tx, &l, &r).unwrap();
    tx.commit().unwrap();
    (id, a.seq)
}

/// Move to the next day and seal what is due.
fn next_day(env: &Env) {
    env.clock.advance(DAY);
    let w = env.db.writer();
    Ledger::load(&w, &env.clock).unwrap().seal_due(&w).unwrap();
}

fn all() -> Filter {
    Filter::default()
}

fn view(env: &Env, f: &Filter) -> Value {
    days(&env.db.reader().unwrap(), f).unwrap()
}

fn entries(env: &Env, day: &str, f: &Filter, offset: i64, limit: i64) -> Vec<Value> {
    day_entries(&env.db.reader().unwrap(), day, f, offset, limit).unwrap()
}

/// Two days: day one sealed (genesis, 5 own entries, 1 machine answer), day two open (3 own).
fn two_days() -> Env {
    let env = setup();
    for i in 0..5 {
        add(
            &env,
            &format!("entry {i}: price per seat, not per project"),
            false,
        );
    }
    add(
        &env,
        "Panel data would let you\n  compare both cohorts.",
        true,
    );
    next_day(&env);
    for i in 0..3 {
        add(&env, &format!("second day {i}"), false);
    }
    env
}

#[test]
fn a_fresh_ledger_has_only_its_genesis() {
    let env = setup();
    let v = view(&env, &all());
    assert_eq!(v["total"], 1);
    assert_eq!(v["matching"], 1);
    assert_eq!(v["has_content"], false);
    assert_eq!(v["last_verify"], Value::Null);
    let d = v["days"].as_array().unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0]["day"], "2026-12-01");
    assert_eq!(d[0]["seal"], "open");
    assert_eq!(d[0]["fingerprint"], Value::Null);
    let e = entries(&env, "2026-12-01", &all(), 0, 50);
    assert_eq!(e.len(), 1);
    assert_eq!(e[0]["seq"], 1);
    assert_eq!(e[0]["author"], "system");
    assert_eq!(e[0]["reason"], "genesis");
    assert_eq!(e[0]["verified"], true);
}

#[test]
fn days_newest_first_with_seal_state_and_counts() {
    let env = two_days();
    let v = view(&env, &all());
    assert_eq!(v["total"], 10);
    assert_eq!(v["matching"], 10);
    assert_eq!(v["has_content"], true);
    let d = v["days"].as_array().unwrap();
    assert_eq!(d.len(), 2);
    assert_eq!(
        (&d[0]["day"], &d[0]["seal"]),
        (&"2026-12-02".into(), &"open".into())
    );
    assert_eq!(
        (d[0]["first_seq"].as_i64(), d[0]["last_seq"].as_i64()),
        (Some(8), Some(10))
    );
    assert_eq!(d[0]["entries"], 3);
    assert_eq!(
        (&d[1]["day"], &d[1]["seal"]),
        (&"2026-12-01".into(), &"sealed".into())
    );
    assert_eq!(d[1]["entries"], 7);
    assert_eq!(d[1]["matching"], 7);
    assert_eq!(d[1]["fingerprint"].as_str().unwrap().len(), 64);
    assert!(d[1]["sealed_at"].as_i64().is_some());
    assert_eq!(d[1]["services"], serde_json::json!([]));
}

#[test]
fn entries_of_a_day_newest_first_and_paged() {
    let env = two_days();
    let e = entries(&env, "2026-12-01", &all(), 0, 500);
    let seqs: Vec<i64> = e.iter().map(|x| x["seq"].as_i64().unwrap()).collect();
    assert_eq!(seqs, vec![7, 6, 5, 4, 3, 2, 1]);
    // the machine answer: client, claimed date, hollow seal, content in one line
    assert_eq!(e[0]["author"], "machine");
    assert_eq!(e[0]["client"], "agent:claude-code");
    assert_eq!(e[0]["claimed_at"], T0 - 300 * DAY);
    assert_eq!(e[0]["verified"], false);
    assert_eq!(
        e[0]["content"],
        "Panel data would let you compare both cohorts."
    );
    // the owner's entry: live, no claimed date
    assert_eq!(e[1]["author"], "human");
    assert_eq!(e[1]["claimed_at"], Value::Null);
    assert_eq!(e[1]["verified"], true);
    assert_eq!(e[1]["op"], "add");
    assert_eq!(e[1]["refers_to"], Value::Null);
    assert_eq!(e[1]["hash"].as_str().unwrap().len(), 64);
    assert!(e[1]["record_id"].as_str().unwrap().starts_with("rec_"));
    // pages do not overlap and end where the day ends
    let p1 = entries(&env, "2026-12-01", &all(), 0, 3);
    let p2 = entries(&env, "2026-12-01", &all(), 3, 3);
    let p3 = entries(&env, "2026-12-01", &all(), 6, 3);
    let paged: Vec<i64> = [p1, p2, p3]
        .concat()
        .iter()
        .map(|x| x["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(paged, seqs);
    // the other day holds only its own entries
    let e2 = entries(&env, "2026-12-02", &all(), 0, 500);
    assert_eq!(e2.len(), 3);
    assert_eq!(e2[0]["seq"], 10);
}

#[test]
fn filter_by_author_and_op() {
    let env = two_days();
    let machine = Filter::new(Some("machine".into()), None).unwrap();
    let v = view(&env, &machine);
    assert_eq!(v["total"], 10);
    assert_eq!(v["matching"], 1);
    let d = v["days"].as_array().unwrap();
    assert_eq!(d.len(), 1, "days without a match are left out");
    assert_eq!(d[0]["day"], "2026-12-01");
    assert_eq!(
        (d[0]["entries"].as_i64(), d[0]["matching"].as_i64()),
        (Some(7), Some(1))
    );
    let e = entries(&env, "2026-12-01", &machine, 0, 50);
    assert_eq!(e.len(), 1);
    assert_eq!(e[0]["seq"], 7);
    assert_eq!(
        entries(&env, "2026-12-02", &machine, 0, 50),
        [] as [Value; 0]
    );

    let human_add = Filter::new(Some("human".into()), Some("add".into())).unwrap();
    assert_eq!(view(&env, &human_add)["matching"], 8);
    let amend = Filter::new(None, Some("amend".into())).unwrap();
    let v = view(&env, &amend);
    assert_eq!(v["matching"], 0);
    assert_eq!(v["days"], serde_json::json!([]));
}

#[test]
fn unknown_day_and_unknown_filter_values_are_refused() {
    let env = two_days();
    let r = day_entries(&env.db.reader().unwrap(), "2020-01-01", &all(), 0, 10);
    assert!(matches!(r, Err(Error::NotFound(_))));
    assert!(matches!(
        Filter::new(Some("robot".into()), None),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        Filter::new(None, Some("delete".into())),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn a_requested_stamp_shows_as_pending_and_a_stamped_block_names_its_service() {
    let env = two_days();
    {
        let w = env.db.writer();
        w.execute(
            "INSERT INTO block_timestamps(id, day, service, provider, status, requested_at)
             VALUES ('tsp_TEST1', '2026-12-01', 'opentimestamps', 'calendar.test', 'pending', ?1)",
            [T0 + DAY],
        )
        .unwrap();
    }
    let v = view(&env, &all());
    assert_eq!(v["days"][1]["status"], "sealed");
    assert_eq!(v["days"][1]["seal"], "pending");
    {
        let w = env.db.writer();
        w.execute(
            "UPDATE blocks SET status = 'stamped', timestamp_token = x'01', timestamp_service = 'rfc3161',
               timestamped_at = ?1 WHERE day = '2026-12-01'",
            [T0 + DAY],
        )
        .unwrap();
    }
    let v = view(&env, &all());
    assert_eq!(v["days"][1]["seal"], "stamped");
    assert_eq!(v["days"][1]["services"], serde_json::json!(["rfc3161"]));
    assert_eq!(v["days"][1]["stamped_at"], T0 + DAY);
}

#[test]
fn content_of_a_record_taken_out_is_withheld() {
    let env = two_days();
    let (id, seq) = add(&env, "the neighbour's phone number", false);
    {
        let w = env.db.writer();
        w.execute(
            "UPDATE records SET hidden = 1, hidden_reason = 'not_mine' WHERE id = ?1",
            [&id],
        )
        .unwrap();
    }
    let e = entries(&env, "2026-12-02", &all(), 0, 50);
    let row = e.iter().find(|x| x["seq"].as_u64() == Some(seq)).unwrap();
    assert_eq!(row["hidden"], "not_mine");
    assert_eq!(row["content"], Value::Null);
    // its neighbours still show their words
    assert_eq!(e.last().unwrap()["content"], "second day 0");
}

#[test]
fn the_last_verification_marks_broken_days_and_entries() {
    let env = two_days();
    {
        let w = env.db.writer();
        let l = Ledger::load(&w, &env.clock).unwrap();
        assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
    }
    let v = view(&env, &all());
    assert_eq!(v["last_verify"]["result"], "ok");
    assert_eq!(v["last_verify"]["broken_seqs"], serde_json::json!([]));
    assert_eq!(v["days"][1]["verify"], "ok");

    {
        let w = env.db.writer();
        w.execute_batch("DROP TRIGGER payload_no_update;").unwrap();
        w.execute(
            "UPDATE ledger_payloads SET envelope = CAST(envelope || x'00' AS BLOB) WHERE seq = 3",
            [],
        )
        .unwrap();
        let l = Ledger::load(&w, &env.clock).unwrap();
        assert_eq!(verify::verify(&w, &l, false).unwrap().result(), "broken");
    }
    let v = view(&env, &all());
    assert_eq!(v["last_verify"]["result"], "broken");
    assert_eq!(v["last_verify"]["first_bad_seq"], 3);
    assert!(v["last_verify"]["broken_seqs"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!(3)));
    assert_eq!(v["days"][1]["verify"], "broken");
    // a payload that no longer decodes gives no content, the row itself stays
    let e = entries(&env, "2026-12-01", &all(), 0, 50);
    assert_eq!(e.len(), 7);
}

// ---------- a demo home for looking at the screen ----------

const OWN: &[&str] = &[
    "Price per seat, not per project. It scales with the team, not with my hours.",
    "The merge loop drops the last row when the batch size divides the total evenly.",
    "Decision: the harbour tour moves to Saturday, the forecast for Friday is rain.",
    "Remember to ask Noor for the survey export before the board meeting.",
    "I keep rewriting the intro. The second paragraph is the real beginning.",
    "The onboarding call ran 40 minutes over. Next time: agenda first, demo last.",
    "Idea: a weekly note that only lists what I changed my mind about.",
    "The cache key must include the locale, otherwise German users see English prices.",
    "Thesis plan: chapter three needs the panel data, not the cross-section.",
    "Three interviews done. All three said the same thing about the export button.",
    "Stop estimating in days. Estimate in open questions.",
    "The invoice template still shows the old address in the footer.",
    "Running log: 8 km along the river, left knee fine, new shoes need another week.",
    "We promised the pilot customers a changelog. Nobody owns it yet.",
    "A rule that only I follow is a preference, not a process.",
    "Draft for the newsletter: why we removed the dashboard nobody opened.",
];
const MACHINE: &[&str] = &[
    "Panel data would let you separate the cohort effect from the period effect; with one cross-section the two are confounded.",
    "The off-by-one is in the loop bound: `i < n - 1` skips the final element whenever the remainder is zero.",
    "Here is the changelog draft, grouped by what a customer would notice first.",
    "Both options hold. Per-seat pricing is easier to forecast; per-project pricing is easier to sell to agencies.",
    "I rewrote the intro in three variants. The shortest one starts with the second paragraph, as you suggested.",
    "The migration is safe to re-run: every statement checks for the column before adding it.",
    "Summary of the three interviews: export is found late, the label reads like a setting, two people looked under File.",
    "A locale-aware cache key fixes it. I added the locale and a test that fails without it.",
];

/// Not a check: writes an invented record of seven days into `$CORTEX_SEED_HOME`, with stamped,
/// pending, sealed and open blocks, an amended entry, capture events, an entry taken out and one
/// long day, so the Ledger screen can be looked at (docs/screenshots/phase3/ledger). The stamp
/// states are display rows only; nothing is sent anywhere. Run with
/// `CORTEX_SEED_HOME=<empty folder> cargo test -p cortex-core --test ledger_view seed_demo_home -- --ignored`.
#[test]
#[ignore = "writes a demo home for screenshots; needs CORTEX_SEED_HOME"]
fn seed_demo_home() {
    use cortex_core::clock::Clock;
    use cortex_core::keys::KeySource;
    use cortex_core::ledger::AppendRequest;
    use cortex_verify::envelope::Envelope;

    let Some(home) = std::env::var_os("CORTEX_SEED_HOME") else {
        return;
    };
    let now = cortex_core::clock::SystemClock.now_ms();
    let clock = TestClock::new(now - 7 * DAY, 0);
    // the first instant (within ten minutes) of the ledger day that holds `t`
    let day_start = |l: &Ledger<'_>, t: i64| -> i64 {
        let day = l.day(t);
        let mut s = t;
        while l.day(s - 600_000) == day {
            s -= 600_000;
        }
        s
    };
    let rec = {
        let probe = Ledger::with_tz(&cortex_core::ledger::system_tz_name(), &clock).unwrap();
        clock.set(day_start(&probe, now - 6 * DAY) + 8 * 3_600_000);
        cortex_core::Record::open(Some(std::path::Path::new(&home)), &KeySource::File, &clock)
            .unwrap()
    };
    let mut w = rec.db.writer();
    let mut n = 0usize;
    let mut amend: Option<(String, u64)> = None;
    let mut out: Option<(String, u64)> = None;
    for back in (0..=6).rev() {
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = Ledger::load(&tx, &clock).unwrap();
        let end = now - back * DAY;
        let start = day_start(&l, end);
        l.seal_due(&tx).unwrap();
        // the working day starts at 08:00 where the day is long enough
        let from = if end - start > 9 * 3_600_000 {
            start + 8 * 3_600_000
        } else {
            start
        };
        let count: i64 = match back {
            3 => 2600,
            0 => 9,
            _ => 24 + back * 7,
        };
        let own = record::ensure_source(&tx, "quick_capture", "Quick capture", None, from).unwrap();
        let cc = record::ensure_source(&tx, "claude_code", "Claude Code", None, from).unwrap();
        if back == 5 {
            cortex_core::live::set(&tx, &l, true, "user").unwrap();
        }
        for i in 0..count {
            clock.set(from + (end - from) * (i + 1) / (count + 1));
            n += 1;
            let machine = n % 3 == 2;
            let imported = n.is_multiple_of(5);
            let text = if machine {
                MACHINE[n % MACHINE.len()]
            } else {
                OWN[n % OWN.len()]
            };
            let r = NewRecord {
                source_id: if machine || imported {
                    cc.clone()
                } else {
                    own.clone()
                },
                source_kind: if machine || imported {
                    "claude_code"
                } else {
                    "quick_capture"
                }
                .into(),
                dedupe_key: cortex_core::ids::new_id("tst"),
                speaker: if machine { "assistant" } else { "user" }.into(),
                author: if machine { "machine" } else { "human" }.into(),
                actor: machine.then(|| "agent:claude-code".to_string()),
                claimed_at_ms: imported
                    .then(|| clock.now_ms() - (40 + i64::try_from(n % 300).unwrap()) * DAY),
                text: text.into(),
                text_for_fp: format!("{text} {n}"),
                live: !imported,
                meta: serde_json::json!({}),
                ..NewRecord::default()
            };
            let (id, a) = record::write_record(&tx, &l, &r).unwrap();
            if back == 2 && i == 3 {
                amend = Some((id.clone(), a.seq));
            }
            if back == 1 && i == 5 {
                out = Some((id, a.seq));
            }
            if back == 2 && i == 12 {
                // the owner corrects an entry: a new version, the old one stays sealed
                let (rid, seq) = amend.clone().unwrap();
                let fixed = "Price per seat, 400 a year, not per project. It scales with the team, not with my hours.";
                let r = NewRecord {
                    source_id: own.clone(),
                    source_kind: "quick_capture".into(),
                    dedupe_key: cortex_core::ids::new_id("tst"),
                    speaker: "user".into(),
                    author: "human".into(),
                    text: fixed.into(),
                    text_for_fp: fixed.into(),
                    live: true,
                    version_of: Some((rid, seq, 1)),
                    meta: serde_json::json!({}),
                    ..NewRecord::default()
                };
                record::write_record(&tx, &l, &r).unwrap();
            }
            if back == 2 && i == 18 {
                cortex_core::live::set(&tx, &l, false, "user").unwrap();
            }
            if back == 2 && i == 20 {
                cortex_core::live::set(&tx, &l, true, "user").unwrap();
            }
        }
        if back == 1 {
            // "Not mine": a dated tombstone, the entry itself stays in the chain
            let (rid, seq) = out.clone().unwrap();
            let target: String = tx
                .query_row(
                    "SELECT entry_id FROM ledger_entries WHERE seq = ?1",
                    [i64::try_from(seq).unwrap()],
                    |r| r.get(0),
                )
                .unwrap();
            l.append(
                &tx,
                &AppendRequest {
                    envelope: Envelope {
                        payload_type: "tombstone".into(),
                        reason: Some("not_mine".into()),
                        target_entry_id: Some(target),
                        ..Envelope::default()
                    },
                    op: "tombstone".into(),
                    author: "human".into(),
                    actor: None,
                    record_id: None,
                    object_id: None,
                    refers_to_seq: Some(seq),
                    reaction: None,
                    claimed_at_ms: None,
                    payload_json: Some(r#"{"type":"not_mine"}"#.into()),
                },
            )
            .unwrap();
            tx.execute(
                "UPDATE records SET hidden = 1, hidden_reason = 'not_mine' WHERE id = ?1",
                [&rid],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    // how the blocks look once stamping has run: three stamped, one waiting for Bitcoin, two local
    let days: Vec<String> = {
        let mut st = w
            .prepare("SELECT day FROM blocks WHERE status = 'sealed' ORDER BY day")
            .unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    for (i, day) in days.iter().enumerate() {
        if i < 3 {
            w.execute(
                "UPDATE blocks SET status = 'stamped', timestamp_token = x'01', timestamp_service = ?2,
                   timestamped_at = sealed_at + 4000 WHERE day = ?1",
                rusqlite::params![day, if i == 1 { "opentimestamps" } else { "rfc3161" }],
            )
            .unwrap();
        } else if i == 3 {
            w.execute(
                "INSERT INTO block_timestamps(id, day, service, provider, status, requested_at)
                 VALUES ('tsp_SEED1', ?1, 'opentimestamps', 'calendar.example', 'pending', ?2)",
                rusqlite::params![day, now - 2 * DAY],
            )
            .unwrap();
        }
    }
}
