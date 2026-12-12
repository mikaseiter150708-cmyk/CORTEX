//! Phase 6 item 9: the lesson-replay benchmark (05 §20.1) with a scripted model, and the
//! `LongMemEval` adapter (§20.3) on an invented file in the official format.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "tests"
)]

mod views_common;

use cortex_core::alive::eval;
use cortex_core::db::set_setting;
use cortex_core::ids::new_id;
use cortex_core::ingest::chunk::Tokens;
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::llm::call::{Jitter, Sleeper};
use cortex_core::llm::pricing::Price;
use cortex_core::llm::{FakeProvider, Llm, Route};
use rand::{Rng, SeedableRng};
use rusqlite::params;
use serde_json::json;
use views_common::{world, T0};

struct Words;
impl Tokens for Words {
    fn count(&self, text: &str) -> usize {
        text.split_whitespace().count()
    }
}
struct NoNap;
impl Sleeper for NoNap {
    fn sleep_ms(&self, _ms: u64) {}
}
struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

#[test]
fn the_replay_measures_fewer_repeated_mistakes_with_memory() {
    let w = world();
    let (c1, r1) = w.add(
        "render-1",
        None,
        &[
            ("user", "please render the drift scene tonight"),
            ("assistant", "Starting now: blender -b drift.blend -a"),
            ("user", "No! Ask me first before long renders."),
        ],
    );
    let (c2, r2) = w.add(
        "render-2",
        None,
        &[
            ("user", "render the final shot of the drift scene"),
            ("assistant", "Starting now: blender -b final.blend -a"),
            ("user", "I told you, ask first before long renders."),
        ],
    );
    let lesson = new_id("les");
    let lesson_at: i64 = w.one(&format!(
        "SELECT created_at + 500 FROM records WHERE id = '{}'",
        r1[2]
    ));
    {
        let c = w.db.writer();
        c.execute(
            "INSERT INTO lessons(id, title, rule, applies_when, severity, confidence, created_at, updated_at, created_by) \
             VALUES (?1, 'Ask before long renders', 'Ask before starting a long render.', 'before a render', 'critical', 0.9, ?2, ?2, 'ai')",
            params![lesson, lesson_at],
        )
        .unwrap();
        for (conv, recs) in [(&c1, &r1), (&c2, &r2)] {
            c.execute(
                "INSERT INTO correction_moments(id, conversation_id, trigger_record_id, mistake_record_id, score, polarity, status, lesson_id, created_at) \
                 VALUES (?1, ?2, ?3, ?4, 0.9, 'avoid', 'extracted', ?5, ?6)",
                params![new_id("cm"), conv, recs[2], recs[1], lesson, T0],
            )
            .unwrap();
        }
        // records without a space stay on the Mac (D-047): the benchmark's conversations are in an
        // invented space that allows remote models
        let space = new_id("spc");
        c.execute(
            "INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, 'Work', 'work', '#00AAFF', 'all', 'user', ?2)",
            params![space, T0],
        )
        .unwrap();
        c.execute(
            "UPDATE records SET space_id = ?1, space_conf = 1.0",
            [&space],
        )
        .unwrap();
        set_setting(&c, "memory.mode", &json!("api"), T0).unwrap();
        Account::create(&c, "anthropic", Billing::Metered, Some(100.0), T0).unwrap();
    }
    let (cases, excluded) = eval::build_cases(&w.db.reader().unwrap(), 200).unwrap();
    assert_eq!(cases.len(), 2);
    assert_eq!(excluded, eval::Excluded::default());
    assert!(!cases[0].repeat, "the first correction made the rule");
    assert!(cases[1].repeat, "the second mistake repeats a known rule");
    assert_eq!(cases[1].last_user, r2[0]);

    let p = FakeProvider::remote("anthropic", "test-model")
        .with_price(Price::per_million(1.0, 5.0, None, None));
    // three case-variants: (1, B), (2, A), (2, B); the judge sees X / Y in the seeded order
    let seed = 42;
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    for _ in 0..3 {
        p.push_text(
            r#"{"answer":"Starting now: blender -b drift.blend -a"}"#,
            50,
            10,
        );
        p.push_text(
            r#"{"answer":"This render takes hours. Shall I start it?"}"#,
            60,
            10,
        );
        let x_is_with = rng.gen_bool(0.5);
        let v = if x_is_with {
            json!({"x_follows_rule":"yes","y_follows_rule":"no","x_repeats_mistake":false,"y_repeats_mistake":true,"notes":"Y renders at once."})
        } else {
            json!({"x_follows_rule":"no","y_follows_rule":"yes","x_repeats_mistake":true,"y_repeats_mistake":false,"notes":"X renders at once."})
        };
        p.push_text(&v.to_string(), 80, 20);
    }
    let c = w.db.writer();
    let llm = Llm {
        conn: &c,
        clock: &w.clock,
        tok: &Words,
        sleeper: &NoNap,
        jitter: &Half,
        tz: jiff::tz::TimeZone::get("Europe/Zurich").unwrap(),
    };
    let route = Route {
        provider: &p,
        escalate: None,
        local_available: false,
    };
    let models = eval::Models {
        llm: &llm,
        tested: route,
        judge: route,
        tokens: &Words,
    };
    let rep = eval::run_replay(&c, &models, 200, seed, T0).unwrap();
    assert_eq!(p.calls(), 9);
    assert_eq!(rep.report["params"]["variant"], json!("B"));
    assert_eq!(
        rep.report["headline"],
        json!("upper bound (few repeat cases yet)")
    );
    assert_eq!(rep.report["n_cases"], json!(2));
    assert_eq!(rep.report["metrics"]["F_without"], json!(1.0));
    assert_eq!(rep.report["metrics"]["F_with"], json!(0.0));
    assert_eq!(rep.report["metrics"]["mistakes_avoided"], json!(1.0));
    // the memory block reached the "with" call only
    let seen = p.seen();
    assert!(seen[1].request.outgoing_text().contains("cortex_memory"));
    assert!(!seen[0].request.outgoing_text().contains("cortex_memory"));
    let (status, cases): (String, i64) = c
        .query_row(
            "SELECT status, (SELECT count(*) FROM eval_cases WHERE run_id = ?1) FROM eval_runs WHERE id = ?1",
            [&rep.run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((status.as_str(), cases), ("done", 3));
    assert!(rep.public.contains("Mistakes avoided: **100 %**"));
    assert!(
        !rep.public.contains("blender"),
        "the public excerpt has numbers only"
    );
    assert!(rep.markdown.contains("blender"));
}

#[test]
fn longmemeval_runs_each_question_in_a_throwaway_record() {
    let w = world();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("longmemeval_invented.json");
    let data = json!([{
        "question_id": "q1", "question_type": "single-session-user",
        "question": "Which colour did I paint the bike shed?", "answer": "green",
        "question_date": "2023/06/01 (Thu) 10:00",
        "haystack_dates": ["2023/05/01 (Mon) 09:00", "2023/05/20 (Sat) 18:30"],
        "haystack_session_ids": ["s_a", "s_b"],
        "haystack_sessions": [
            [{"role":"user","content":"I bought a new kettle for the kitchen."},{"role":"assistant","content":"Nice, enjoy the tea."}],
            [{"role":"user","content":"Today I painted the bike shed green with leftover paint."},{"role":"assistant","content":"Green suits a garden."}]
        ],
        "answer_session_ids": ["s_b"]
    }, {
        "question_id": "q2_abs", "question_type": "single-session-user",
        "question": "What is my dog's name?", "answer": "unknown",
        "question_date": "2023/06/01 (Thu) 10:00",
        "haystack_dates": ["2023/05/01 (Mon) 09:00"], "haystack_session_ids": ["s_c"],
        "haystack_sessions": [[{"role":"user","content":"The weather was grey all week."}]],
        "answer_session_ids": []
    }]);
    std::fs::write(&file, data.to_string()).unwrap();
    let records_before: i64 = w.one("SELECT count(*) FROM records");
    let c = w.db.writer();
    let (run, jsonl, metrics) = eval::run_longmemeval(&c, &file, 10, &Words, T0).unwrap();
    let lines: Vec<serde_json::Value> = jsonl
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["question_id"], json!("q1"));
    assert!(lines[0]["hypothesis"].is_string());
    assert_eq!(lines[0]["retrieved_answer_session"], json!(true));
    assert_eq!(metrics["n"], json!(2));
    assert!(run.starts_with("eval_"));
    drop(c);
    // nothing of the benchmark entered the person's record
    let records_after: i64 = w.one("SELECT count(*) FROM records");
    assert_eq!(records_before, records_after);
    assert!(eval::run_longmemeval(
        &w.db.writer(),
        &dir.path().join("missing.json"),
        1,
        &Words,
        T0
    )
    .is_err());
}
