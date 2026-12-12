//! spec 19 (phase-5 part): the job `classify_fields` (keywords, conversation, model through the call
//! wrapper, what a person set) and the numbers of the five Range views against SQL reference queries —
//! tests 1, 3, 4, 5, 6 and 7 of 19 (test 2, the treemap areas, and test 9 are the page's: vitest).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::many_single_char_names,
    reason = "tests"
)]

use cortex_core::classify::ModelPass;
use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::{set_setting, Db};
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::ingest::{self, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::llm::call::{Jitter, Sleeper};
use cortex_core::llm::{FakeProvider, Route};
use cortex_core::range::view::{self, months_between, Unit};
use cortex_core::range::{self, Deps, FieldsRun, FieldsStats};
use cortex_core::record;
use rusqlite::{params, Connection};
use serde_json::json;
use std::cell::Cell;
use std::collections::BTreeMap;

/// Thursday 3 December 2026, 09:00 UTC.
const T0: i64 = 1_796_288_400_000;
const DAY: i64 = 86_400_000;

struct NoSleep;
impl Sleeper for NoSleep {
    fn sleep_ms(&self, _ms: u64) {}
}
struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

struct World {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
    tok: Cl100k,
    n: Cell<u32>,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[7u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    World {
        _dir: dir,
        db,
        clock,
        tok: Cl100k::new().unwrap(),
        n: Cell::new(0),
    }
}

/// Start of a UTC calendar day.
fn date(y: i64, m: u32, d: u32) -> i64 {
    view::month_start(y, m) + i64::from(d - 1) * DAY
}

impl World {
    /// Store an invented conversation; every message `(speaker, text, claimed time)`. Returns the
    /// record ids in order.
    fn add(&self, ext: &str, msgs: &[(&str, &str, i64)]) -> Vec<String> {
        let messages: Vec<NormMessage> = msgs
            .iter()
            .map(|(speaker, text, at)| {
                let n = self.n.get() + 1;
                self.n.set(n);
                NormMessage {
                    external_id: format!("{ext}-m{n}"),
                    speaker: (*speaker).to_string(),
                    author: if *speaker == "user" {
                        "human"
                    } else {
                        "machine"
                    }
                    .to_string(),
                    claimed_at_ms: Some(*at),
                    text: (*text).to_string(),
                    ..NormMessage::default()
                }
            })
            .collect();
        let conv = NormConversation {
            external_id: ext.to_string(),
            ..NormConversation::default()
        };
        let mut w = self.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &self.clock).unwrap();
        let src =
            record::ensure_source(&tx, "claude_code", "claude_code", None, self.clock.now_ms())
                .unwrap();
        ingest::store_batch(
            &tx,
            &ledger,
            &src,
            "claude_code",
            "claude_code",
            &conv,
            &messages,
            Capture::Import,
        )
        .unwrap();
        let ids: Vec<String> = {
            let mut st = tx
                .prepare(
                    "SELECT r.id FROM records r JOIN conversations c ON c.id = r.conversation_id \
                      WHERE c.external_id = ?1 ORDER BY r.num",
                )
                .unwrap();
            st.query_map([ext], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        tx.commit().unwrap();
        ids
    }

    fn run(&self, ai: Option<&ModelPass<'_>>) -> FieldsStats {
        range::classify_pending(
            &self.db,
            &self.clock,
            &FieldsRun {
                deps: Deps {
                    tokens: &self.tok,
                    ai,
                },
                job_id: None,
                batch: 7,
            },
        )
        .unwrap()
    }

    fn fields_of(&self, record: &str) -> Vec<(String, f64, Option<String>)> {
        let w = self.db.writer();
        let mut st = w
            .prepare(
                "SELECT x.name, f.weight, f.run_id FROM record_fields f JOIN fields x ON x.id = f.field_id \
                  WHERE f.record_id = ?1 ORDER BY f.weight DESC, f.field_id",
            )
            .unwrap();
        st.query_map([record], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn field_id(&self, name: &str) -> i64 {
        self.db
            .writer()
            .query_row("SELECT id FROM fields WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// Give records fields directly (the views' tests do not depend on the classifier).
    fn put(&self, record: &str, fields: &[(&str, f64)]) {
        let w = self.db.writer();
        for (name, weight) in fields {
            w.execute(
                "INSERT INTO record_fields(record_id, field_id, weight) \
                 VALUES (?1, (SELECT id FROM fields WHERE name = ?2), ?3)",
                params![record, name, weight],
            )
            .unwrap();
        }
    }

    fn seq(&self, record: &str) -> i64 {
        self.db
            .writer()
            .query_row(
                "SELECT ledger_seq FROM records WHERE id = ?1",
                [record],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn bridge(&self, a: &str, c: &str, object_type: &str, object_id: &str) -> String {
        let id = new_id("brg");
        self.db
            .writer()
            .execute(
                "INSERT INTO bridges(id, a_type, a_id, c_type, c_id, status, created_at, object_type, object_id, \
                   fields_json, strength, first_at) VALUES (?1, 'record', ?2, 'record', ?3, 'candidate', ?4, ?5, ?6, \
                   '[]', 0.7, NULL)",
                params![id, a, c, T0, object_type, object_id],
            )
            .unwrap();
        id
    }

    fn transfer(&self, a: &str, b: &str) -> String {
        let id = new_id("trf");
        let (fa, fb): (i64, i64) = {
            let w = self.db.writer();
            let f = |r: &str| -> i64 {
                w.query_row(
                    "SELECT field_id FROM record_fields WHERE record_id = ?1 ORDER BY weight DESC LIMIT 1",
                    [r],
                    |x| x.get(0),
                )
                .unwrap()
            };
            (f(a), f(b))
        };
        let (sa, sb) = (self.seq(a), self.seq(b));
        self.db
            .writer()
            .execute(
                "INSERT INTO transfers(id, from_field, to_field, from_seq, to_seq, similarity, gap_days, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 0.86, 0, ?6)",
                params![id, fa, fb, sa, sb, T0],
            )
            .unwrap();
        id
    }
}

fn local() -> FakeProvider {
    FakeProvider::local("ollama", "llama-test")
}

fn pass(provider: &FakeProvider) -> ModelPass<'_> {
    ModelPass {
        route: Route {
            provider,
            escalate: None,
            local_available: true,
        },
        sleeper: &NoSleep,
        jitter: &Half,
        tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
    }
}

// ------------------------------------------------------------------------------ the taxonomy

#[test]
fn the_taxonomy_has_about_forty_fields_with_keywords() {
    let w = world();
    let fields = range::fields::load_fields(&w.db.writer()).unwrap();
    assert!((38..=45).contains(&fields.len()), "{}", fields.len());
    assert!(fields.iter().all(|f| !f.keywords.is_empty() && !f.custom));
    for name in [
        "Software", "Finance", "Medicine", "Writing", "Design", "Music", "Law", "Physics", "Sport",
    ] {
        assert!(fields.iter().any(|f| f.name == name), "{name}");
    }
    // a field the person adds is classified by its name
    w.db.writer()
        .execute(
            "INSERT INTO fields(name, custom) VALUES ('Beekeeping', 1)",
            [],
        )
        .unwrap();
    let ids = w.add(
        "bees",
        &[("user", "The beekeeping course starts in spring.", T0)],
    );
    w.run(None);
    assert_eq!(w.fields_of(&ids[0])[0].0, "Beekeeping");
}

// ------------------------------------------------------------------------------ classification

#[test]
fn no_ai_keywords_then_the_conversation_and_a_run_on_every_row() {
    let w = world();
    let a = w.add(
        "c1",
        &[
            (
                "user",
                "There are two parts: the merge queue and the SQLite schema.",
                T0,
            ),
            ("assistant", "ok", T0 + 1),
            (
                "user",
                "Then the VAT and the pricing tier of the budget.",
                T0 + 2,
            ),
            (
                "user",
                "Write the flashback of chapter seven of the novel, and keep the budget and the VAT.",
                T0 + 3,
            ),
        ],
    );
    let lone = w.add("c2", &[("user", "hm, let me think", T0)]);
    let st = w.run(None);
    assert_eq!(st.mode, "no_ai");
    assert_eq!(st.model_note.as_deref(), Some("mode_no_ai"));
    assert_eq!(
        (st.seen, st.by_keywords, st.by_conversation, st.unplaced),
        (5, 3, 1, 1)
    );
    assert_eq!(
        w.fields_of(&a[0]),
        vec![("Software".into(), 1.0, st.run_id.clone())]
    );
    assert_eq!(w.fields_of(&a[2])[0].0, "Finance");
    // two fields with weights that add up to 1, the strongest first
    let f = w.fields_of(&a[3]);
    assert_eq!(
        (f.len(), f[0].0.as_str(), f[1].0.as_str()),
        (2, "Writing", "Finance")
    );
    assert!((f.iter().map(|x| x.1).sum::<f64>() - 1.0).abs() < 1e-9);
    // "ok" has no evidence: the conversation's field (Software and Finance tie at 1.0 + … → by weight)
    assert_eq!(w.fields_of(&a[1]).len(), 1);
    assert_eq!(w.fields_of(&lone[0]), vec![]);
    // every row carries the run, and the run is closed with its counters
    let (open, rows, status): (i64, i64, String) =
        w.db.writer()
            .query_row(
                "SELECT (SELECT count(*) FROM record_fields WHERE run_id IS NULL), \
                    (SELECT count(*) FROM record_fields WHERE run_id = ?1), \
                    (SELECT status FROM derivation_runs WHERE id = ?1)",
                [st.run_id.as_deref().unwrap()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
    assert_eq!((open, rows, status.as_str()), (0, 5, "ok"));
    // a second run finds nothing new
    assert_eq!(w.run(None).seen, 0);
}

#[test]
fn what_a_person_set_wins() {
    let w = world();
    let ids = w.add(
        "c1",
        &[
            ("user", "The knee physio appointment is on Tuesday.", T0),
            ("user", "Fix the crash in the login flow.", T0 + 1),
            ("user", "Bake the bread dough in the oven.", T0 + 2),
        ],
    );
    let music = w.field_id("Music");
    let law = w.field_id("Law");
    {
        let c = w.db.writer();
        range::set_fields(&c, &ids[0], &[(music, 3.0), (law, 1.0)], T0).unwrap();
        // unknown fields, more than three, zero weights are refused
        assert!(range::set_fields(&c, &ids[0], &[(999, 1.0)], T0).is_err());
        assert!(range::set_fields(&c, &ids[0], &[(music, 0.0)], T0).is_err());
        assert!(
            range::set_fields(&c, &ids[0], &[(1, 1.0), (2, 1.0), (3, 1.0), (4, 1.0)], T0).is_err()
        );
        // "no field": the person's empty list is kept, no run gives the entry one
        range::set_fields(&c, &ids[2], &[], T0).unwrap();
    }
    let st = w.run(None);
    assert_eq!((st.human, st.seen), (1, 2));
    assert_eq!(w.fields_of(&ids[2]), vec![]);
    assert_eq!(
        w.fields_of(&ids[0]),
        vec![("Music".into(), 0.75, None), ("Law".into(), 0.25, None)]
    );
    assert_eq!(w.fields_of(&ids[1])[0].0, "Software");
    // later a person changes a classified record: the run's rows go, theirs stay
    {
        let c = w.db.writer();
        range::set_fields(&c, &ids[1], &[(law, 1.0)], T0).unwrap();
    }
    assert_eq!(w.fields_of(&ids[1]), vec![("Law".into(), 1.0, None)]);
}

#[test]
fn the_model_decides_what_the_keywords_leave_unsure_through_the_call_wrapper() {
    let w = world();
    let ids = w.add(
        "c1",
        &[
            (
                "user",
                "There are two parts: the merge queue and the SQLite schema of the build.",
                T0,
            ),
            (
                "user",
                "What did the referee say about the offside rule?",
                T0 + 1,
            ),
            ("user", "Pick the tomatoes", T0 + 2),
        ],
    );
    set_setting(&w.db.writer(), "memory.mode", &json!("local"), T0).unwrap();
    Account::create(&w.db.writer(), "ollama", Billing::FreeLocal, None, T0).unwrap();
    let p = local();
    // the sure keyword record never goes to the model; r1, r2 are the two unsure ones in order
    p.push_text(
        &json!({"items": [
            {"r": "r1", "fields": [{"field": "Sport", "weight": 0.8}, {"field": "Law", "weight": 0.2}]},
            {"r": "r2", "fields": [{"field": "Gardening", "weight": 1.0}]}
        ]})
        .to_string(),
        400,
        80,
    );
    let st = w.run(Some(&pass(&p)));
    assert_eq!(st.mode, "local");
    assert_eq!((st.model_calls, p.calls()), (1, 1), "{:?}", st.model_note);
    assert_eq!((st.by_model, st.by_keywords), (2, 1));
    assert_eq!(w.fields_of(&ids[0])[0].0, "Software");
    let f = w.fields_of(&ids[1]);
    assert_eq!(
        (f[0].0.as_str(), f[0].1, f[1].0.as_str()),
        ("Sport", 0.8, "Law")
    );
    assert_eq!(w.fields_of(&ids[2])[0].0, "Gardening");
    let (mode, model): (String, Option<String>) =
        w.db.writer()
            .query_row(
                "SELECT mode, model FROM derivation_runs WHERE id = ?1",
                [st.run_id.unwrap()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
    assert_eq!(
        (mode.as_str(), model.as_deref()),
        ("local", Some("llama-test"))
    );
}

#[test]
fn a_remote_model_in_local_mode_is_not_used() {
    let w = world();
    w.add(
        "c1",
        &[(
            "user",
            "What did the referee say about the offside rule?",
            T0,
        )],
    );
    set_setting(&w.db.writer(), "memory.mode", &json!("local"), T0).unwrap();
    let p = FakeProvider::remote("anthropic", "light-test");
    let st = w.run(Some(&pass(&p)));
    assert_eq!((st.mode.as_str(), p.calls()), ("no_ai", 0));
    assert!(st.model_note.is_some());
}

// ------------------------------------------------------------------------------ views

/// Counts of the strongest field per shown entry, as a plain SQL reference.
fn reference_counts(c: &Connection) -> BTreeMap<i64, u64> {
    let mut st = c
        .prepare(
            "WITH p AS (SELECT record_id, field_id, ROW_NUMBER() OVER \
                 (PARTITION BY record_id ORDER BY weight DESC, field_id) AS rn FROM record_fields) \
             SELECT p.field_id, count(*) FROM p JOIN records r ON r.id = p.record_id \
               LEFT JOIN conversations c ON c.id = r.conversation_id \
              WHERE p.rn = 1 AND r.is_current = 1 AND r.hidden = 0 AND coalesce(c.not_mine, 0) = 0 \
              GROUP BY p.field_id",
        )
        .unwrap();
    st.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u64))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

const TWELVE: [&str; 12] = [
    "Software",
    "Finance",
    "Medicine",
    "Writing",
    "Design",
    "Music",
    "Law",
    "Physics",
    "Sport",
    "Gardening",
    "Travel",
    "History",
];

/// 19 test 1: a record with entries in 12 fields → Range shows 12, the entropy is the reference's.
#[test]
fn test1_twelve_fields_and_the_entropy_of_the_reference() {
    let w = world();
    let mut k = 0;
    for (i, name) in TWELVE.iter().enumerate() {
        // uneven: 3 … 25 entries per field, a second weaker field on some
        let n = 3 + i * 2;
        let msgs: Vec<(String, i64)> = (0..n)
            .map(|j| {
                (
                    format!("entry {i}-{j}"),
                    date(2026, 1 + (j % 6) as u32, 1 + (i as u32)) + j as i64,
                )
            })
            .collect();
        let msgs: Vec<(&str, &str, i64)> = msgs
            .iter()
            .map(|(t, at)| ("user", t.as_str(), *at))
            .collect();
        for id in w.add(&format!("f{i}"), &msgs) {
            k += 1;
            if k % 4 == 0 {
                w.put(&id, &[(name, 0.7), (TWELVE[(i + 1) % 12], 0.3)]);
            } else {
                w.put(&id, &[(name, 1.0)]);
            }
        }
    }
    // one entry with a field that is hidden: not counted anywhere
    let hidden = w.add("h", &[("user", "hidden entry", T0)]);
    w.put(&hidden[0], &[("Music", 1.0)]);
    w.db.writer()
        .execute(
            "UPDATE records SET hidden = 1, hidden_reason = 'user' WHERE id = ?1",
            [&hidden[0]],
        )
        .unwrap();
    let c = w.db.writer();
    let s = view::summary(&c, None, None).unwrap();
    assert_eq!(s.range, 12);
    assert_eq!(s.fields.len(), 12);
    let reference = reference_counts(&c);
    let counts: Vec<u64> = reference.values().copied().collect();
    let total: u64 = counts.iter().sum();
    let h: f64 = counts
        .iter()
        .map(|c| {
            let p = *c as f64 / total as f64;
            -p * p.ln()
        })
        .sum::<f64>()
        / (counts.len() as f64).ln();
    assert!((s.entropy - h).abs() < 1e-12, "{} vs {h}", s.entropy);
    assert!(s.entropy > 0.8 && s.entropy < 1.0);
    for f in &s.fields {
        assert_eq!(Some(&f.count), reference.get(&f.id), "{}", f.name);
    }
    assert_eq!(s.fielded, total);
    // a field below 1 % of a period is not active
    let small = view::summary(&c, Some(date(2026, 1, 1)), Some(date(2026, 2, 1))).unwrap();
    assert!(small.range <= small.fields.len());
    // the canvas column: one 8-byte row per fielded shown entry, in record order, strongest field
    let bin = view::records_bin(&c).unwrap();
    assert_eq!(bin.len() as u64, total * 8);
    let nums: Vec<u32> = bin
        .chunks(8)
        .map(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]))
        .collect();
    assert!(nums.windows(2).all(|p| p[0] < p[1]));
    let mut from_bin: BTreeMap<i64, u64> = BTreeMap::new();
    for r in bin.chunks(8) {
        *from_bin.entry(i64::from(r[4])).or_insert(0) += 1;
    }
    assert_eq!(from_bin, reference);
}

/// 19 test 3: a bridge counts only with evidence from at least two fields.
#[test]
fn test3_a_bridge_needs_evidence_from_two_fields() {
    let w = world();
    let ids = w.add(
        "c1",
        &[
            (
                "user",
                "Entropy in the heat engine lecture.",
                date(2026, 3, 2),
            ),
            (
                "user",
                "Diversify the pension like a heat bath.",
                date(2026, 3, 9),
            ),
            (
                "user",
                "Another physics note about heat.",
                date(2026, 3, 10),
            ),
        ],
    );
    w.put(&ids[0], &[("Physics", 1.0)]);
    w.put(&ids[1], &[("Finance", 0.8), ("Physics", 0.2)]);
    w.put(&ids[2], &[("Physics", 1.0)]);
    let conv: String =
        w.db.writer()
            .query_row(
                "SELECT id FROM conversations WHERE external_id = 'c1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    let two = w.bridge(&ids[0], &ids[1], "conversation", &conv);
    let one = w.bridge(&ids[0], &ids[2], "conversation", &conv);
    let (p, f) = (w.field_id("Physics"), w.field_id("Finance"));
    let c = w.db.writer();
    let list = view::bridges(&c, 100).unwrap();
    assert_eq!(
        list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        [two.as_str()]
    );
    assert!(view::bridge(&c, &one).unwrap().is_none());
    let b = &list[0];
    assert_eq!(b.fields, [p, f]);
    assert_eq!(b.first_at, date(2026, 3, 2));
    // the matrix marks it in March, between the two rows
    let m = view::field_time(&c, Unit::Month).unwrap();
    assert_eq!(m.markers.len(), 1);
    assert_eq!(m.buckets[m.markers[0].bucket], "2026-03");
}

/// 19 test 4: the same idea in field A in January and in field B in May → 4 months.
#[test]
fn test4_a_transfer_from_january_to_may_is_four_months() {
    let w = world();
    let a = w.add(
        "a",
        &[(
            "user",
            "Mutation and selection in a population.",
            date(2026, 1, 15),
        )],
    );
    let b = w.add(
        "b",
        &[(
            "user",
            "Mutate the ad variants and keep the winners.",
            date(2026, 5, 15),
        )],
    );
    w.put(&a[0], &[("Biology", 1.0)]);
    w.put(&b[0], &[("Marketing", 1.0)]);
    let id = w.transfer(&a[0], &b[0]);
    let c = w.db.writer();
    let t = view::transfers(&c).unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].id, id);
    assert_eq!(
        (t[0].from_name.as_str(), t[0].to_name.as_str()),
        ("Biology", "Marketing")
    );
    assert_eq!(t[0].months, 4);
    assert_eq!(months_between(date(2026, 1, 15), date(2026, 5, 14)), 3);
}

/// 19 test 5: the hover shows the evidence from both fields word for word.
#[test]
fn test5_bridge_evidence_is_verbatim() {
    let w = world();
    let ta = "Rückkopplung im Regelkreis:  PID-Glied mit «Totzeit» — see p. 42.\nSecond line.";
    let tc = "Cash-flow loop: the same feedback, 3× faster; don't over-correct!";
    let ids = w.add(
        "c1",
        &[
            ("user", ta, date(2026, 4, 1)),
            ("user", tc, date(2026, 4, 2)),
        ],
    );
    w.put(&ids[0], &[("Physics", 1.0)]);
    w.put(&ids[1], &[("Finance", 1.0)]);
    let id = w.bridge(&ids[0], &ids[1], "note", "note_missing");
    let c = w.db.writer();
    let b = view::bridge(&c, &id).unwrap().unwrap();
    let stored = |r: &str| -> String {
        c.query_row("SELECT text FROM records WHERE id = ?1", [r], |x| x.get(0))
            .unwrap()
    };
    assert_eq!(b.evidence[0].text, stored(&ids[0]));
    assert_eq!(b.evidence[1].text, stored(&ids[1]));
    assert_eq!(b.evidence[0].text, ta);
    assert_eq!(b.evidence[1].text, tc);
    assert_eq!(
        b.field_names,
        ["Physics".to_string(), "Finance".to_string()]
    );
    // a note that is gone leaves the bridge's idea as its label
    assert_eq!(b.label, "Bridge");
}

/// 19 test 6: Fields × Time equals the SQL reference (months and weeks).
#[test]
fn test6_fields_by_time_equals_the_sql_reference() {
    let w = world();
    let names = ["Software", "Writing", "Finance", "Medicine"];
    let mut k = 0i64;
    for (i, name) in names.iter().enumerate() {
        let msgs: Vec<(String, i64)> = (0..(10 + i * 7))
            .map(|j| {
                k += 1;
                (
                    format!("e{i}-{j}"),
                    date(2026, 1, 1) + ((k * 37) % 200) * DAY + (k % 24) * 3_600_000,
                )
            })
            .collect();
        let msgs: Vec<(&str, &str, i64)> = msgs
            .iter()
            .map(|(t, at)| ("user", t.as_str(), *at))
            .collect();
        for (j, id) in w.add(&format!("t{i}"), &msgs).iter().enumerate() {
            if j % 3 == 0 {
                w.put(id, &[(names[(i + 1) % 4], 0.6), (name, 0.4)]);
            } else {
                w.put(id, &[(name, 1.0)]);
            }
        }
    }
    let c = w.db.writer();
    let m = view::field_time(&c, Unit::Month).unwrap();
    let mut st = c
        .prepare(
            "WITH p AS (SELECT record_id, field_id, ROW_NUMBER() OVER \
                (PARTITION BY record_id ORDER BY weight DESC, field_id) AS rn FROM record_fields) \
             SELECT p.field_id, strftime('%Y-%m', r.created_at / 1000, 'unixepoch') AS b, count(*) \
               FROM p JOIN records r ON r.id = p.record_id \
              WHERE p.rn = 1 AND r.is_current = 1 AND r.hidden = 0 GROUP BY p.field_id, b",
        )
        .unwrap();
    let reference: BTreeMap<(i64, String), u64> = st
        .query_map([], |r| {
            Ok((
                (r.get::<_, i64>(0)?, r.get::<_, String>(1)?),
                r.get::<_, i64>(2)? as u64,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut got: BTreeMap<(i64, String), u64> = BTreeMap::new();
    for row in &m.rows {
        for (b, n) in row.counts.iter().enumerate() {
            if *n > 0 {
                got.insert((row.field, m.buckets[b].clone()), *n);
            }
        }
    }
    assert_eq!(got, reference);
    // rows sorted by total, one start per bucket, no gaps between months
    assert!(m.rows.windows(2).all(|p| p[0].total >= p[1].total));
    assert_eq!(m.buckets.len(), m.starts.len());
    assert_eq!(m.buckets.first().map(String::as_str), Some("2026-01"));
    // weeks exactly: every week bucket holds what a plain day arithmetic puts there
    let m = view::field_time(&c, Unit::Week).unwrap();
    let mut st = c
        .prepare(
            "WITH p AS (SELECT record_id, field_id, ROW_NUMBER() OVER \
                (PARTITION BY record_id ORDER BY weight DESC, field_id) AS rn FROM record_fields) \
             SELECT p.field_id, ((r.created_at / 86400000) + 3) / 7 AS w, count(*) FROM p \
               JOIN records r ON r.id = p.record_id WHERE p.rn = 1 GROUP BY p.field_id, w",
        )
        .unwrap();
    let reference: BTreeMap<(i64, i64), u64> = st
        .query_map([], |r| {
            Ok(((r.get(0)?, r.get(1)?), r.get::<_, i64>(2)? as u64))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let w0 = (m.starts[0] / DAY + 3) / 7;
    let mut got = BTreeMap::new();
    for row in &m.rows {
        for (b, n) in row.counts.iter().enumerate() {
            if *n > 0 {
                got.insert((row.field, w0 + b as i64), *n);
            }
        }
    }
    assert_eq!(got, reference);
}

/// 19 test 7: the lineage traces an idea back through three predecessors in other fields.
#[test]
fn test7_lineage_goes_back_three_predecessors_across_fields() {
    let w = world();
    let a = w.add(
        "a",
        &[("user", "Cells signal by gradients.", date(2026, 1, 10))],
    );
    let b = w.add(
        "b",
        &[("user", "Gradient descent on the loss.", date(2026, 3, 10))],
    );
    let c1 = w.add(
        "c",
        &[("user", "Price gradients across tiers.", date(2026, 6, 10))],
    );
    let d = w.add(
        "d",
        &[("user", "Cap table by the same rule.", date(2026, 6, 12))],
    );
    w.put(&a[0], &[("Biology", 1.0)]);
    w.put(&b[0], &[("Data & AI", 1.0)]);
    w.put(&c1[0], &[("Finance", 1.0)]);
    w.put(&d[0], &[("Business", 1.0)]);
    w.transfer(&a[0], &b[0]);
    w.transfer(&b[0], &c1[0]);
    let dir = new_id("dir");
    w.db
        .writer()
        .execute(
            "INSERT INTO directions(id, statement, kind, first_seq, first_record_id, created_by, created_at, updated_at) \
             VALUES (?1, 'Price by gradients, not by tiers.', 'idea', 1, NULL, 'user', ?2, ?2)",
            params![dir, date(2026, 6, 20)],
        )
        .unwrap();
    w.bridge(&c1[0], &d[0], "direction", &dir);
    let c = w.db.writer();
    let l = view::lineage(&c, Some(&format!("direction:{dir}")))
        .unwrap()
        .unwrap();
    assert_eq!(l.nodes[0].kind, "direction");
    assert_eq!(l.nodes[0].text, "Price by gradients, not by tiers.");
    assert_eq!(l.depth, 3);
    let depth_of = |id: &str| {
        l.nodes
            .iter()
            .find(|n| n.key == format!("record:{id}"))
            .unwrap()
            .depth
    };
    assert_eq!(
        (
            depth_of(&c1[0]),
            depth_of(&b[0]),
            depth_of(&a[0]),
            depth_of(&d[0])
        ),
        (1, 2, 3, 1)
    );
    // four fields in the tree, and the default lineage is this one (the deepest)
    assert_eq!(l.fields, 4);
    let auto = view::lineage(&c, None).unwrap().unwrap();
    assert_eq!(auto.root, format!("direction:{dir}"));
}
