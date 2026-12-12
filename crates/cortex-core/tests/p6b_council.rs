//! Phase 6, items 12–15: the Pulse hero data (12 §4), Council (13 §1, tests 1–9), the model router
//! (13 §1.3, tests 9–11), the Pipeline and Constellation data (13 §2.1, §2.2, tests 13 and 19). Every
//! model is a scripted member; nothing is sent anywhere.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::items_after_statements,
    clippy::similar_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::council::views::{self, Scripted};
use cortex_core::council::{self, router, Member, Outcome, Request};
use cortex_core::db::set_setting;
use cortex_core::ids::new_id;
use cortex_core::pulse_hero;
use lessons_common::*;
use rusqlite::params;
use serde_json::json;
use std::sync::atomic::AtomicBool;

fn tz() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::get("Europe/Zurich").unwrap()
}

fn record_with_plan(env: &Env) {
    env.talk(
        "plan",
        None,
        T0,
        &[
            (
                "user",
                "the zebracorn launch budget is 4000 francs for the print run",
            ),
            ("assistant", "noted: zebracorn launch budget 4000 francs"),
        ],
        false,
    );
    env.exec(
        "INSERT INTO lessons(id, title, rule, never_when, severity, confidence, created_at, updated_at, created_by, scope)
         VALUES ('les_000000000000000000000000RM', 'No rm in build', 'Never run rm -rf in the build folder.', '', 'high', 0.9, ?1, ?1, 'test', 'global')",
        params![T0],
    );
}

fn run(env: &Env, req: &Request, members: &[&dyn Member], abort: &AtomicBool) -> council::Ran {
    let w = env.db.writer();
    let e = council::Env {
        conn: &w,
        clock: &env.clock,
        tokens: &Words,
        abort,
    };
    council::run(&e, req, members).unwrap()
}

fn simple(q: &str) -> Request {
    let mut r = Request::new(q, "mcp:claude-code");
    r.decompose = Some(false);
    r
}

#[test]
fn all_eight_stages_one_block_and_origins() {
    let env = bare();
    record_with_plan(&env);
    let a = Scripted::new(
        "claude",
        false,
        "The zebracorn launch budget is 4000 francs.",
    );
    let b = Scripted::new("gpt", false, "The zebracorn launch budget is 4000 francs.");
    let c = Scripted::new("local", true, "The zebracorn launch budget is 4000 francs.");
    let ran = run(
        &env,
        &simple("What is the zebracorn launch budget?"),
        &[&a, &b, &c],
        &AtomicBool::new(false),
    );
    let Outcome::Done {
        agreement,
        sentences,
        answer_md,
    } = &ran.outcome
    else {
        panic!("{:?}", ran.outcome)
    };
    assert_eq!(agreement, "agreed");
    assert!(!sentences.is_empty());
    for s in sentences {
        assert!(["claude", "gpt", "local"].contains(&s.model.as_str()));
        assert_eq!(s.agreed_by, "3/3");
    }
    // the sentence rests on the memory item that holds the budget
    assert!(sentences.iter().any(|s| !s.sources.is_empty()));
    assert!(answer_md.contains("[claude"));
    // test 1: all eight stages, in order
    let stages: Vec<String> = env
        .rows(&format!(
            "SELECT stage FROM council_steps WHERE run_id = '{}' ORDER BY created_at, rowid",
            ran.run_id
        ))
        .iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    let mut order: Vec<&str> = Vec::new();
    for s in &stages {
        if order.last() != Some(&s.as_str()) {
            order.push(s);
        }
    }
    assert_eq!(order, views::STAGES);
    // test 2: byte-identical block, the hash stored with the run
    let blocks: Vec<String> = [&a, &b, &c]
        .iter()
        .flat_map(|m| m.seen.lock().unwrap().clone())
        .collect();
    assert!(blocks.len() >= 9);
    assert!(blocks.iter().all(|x| x == &blocks[0]));
    assert!(blocks[0].contains("zebracorn"));
    let stored = env.text(
        "SELECT hex(recall_hash) FROM council_runs WHERE id = ?1",
        &[&ran.run_id],
    );
    assert_eq!(stored.to_lowercase(), ran.recall_hash.clone().unwrap());
    use sha2::Digest;
    assert_eq!(
        hex::encode(sha2::Sha256::digest(blocks[0].as_bytes())),
        ran.recall_hash.clone().unwrap()
    );
    // test 19: the view (= `cortex council --json`) says the same
    let v = views::run_view(&env.db.reader().unwrap(), &ran.run_id).unwrap();
    assert_eq!(v["status"], "done");
    assert_eq!(v["agreement"], "agreed");
    assert_eq!(v["columns"].as_array().unwrap().len(), 8);
    assert!(v["columns"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["reached"] == true));
    let h = v["header"].as_str().unwrap();
    assert!(h.starts_with("COUNCIL · CALL "), "{h}");
    assert!(
        h.contains("· 3 STREAMS · 3 MODELS · 3 KEPT · 0 DECLINED ·"),
        "{h}"
    );
    assert_eq!(v["answer_md"].as_str().unwrap(), answer_md);
    // LEARN: three observations
    assert_eq!(
        env.num(
            "SELECT sum(trials) FROM model_scores WHERE task_kind = ?1",
            &[&ran.task_kind]
        ),
        3
    );
}

#[test]
fn over_budget_sends_nothing_and_abort_shows_what_was_paid() {
    let env = bare();
    record_with_plan(&env);
    let a = Scripted::new("claude", false, "x");
    let b = Scripted::new("gpt", false, "y");
    let mut req = simple("What is the zebracorn launch budget?");
    req.max_cost_usd = Some(0.000_001);
    let ran = run(&env, &req, &[&a, &b], &AtomicBool::new(false));
    assert!(matches!(ran.outcome, Outcome::OverBudget { .. }));
    assert!(a.seen.lock().unwrap().is_empty() && b.seen.lock().unwrap().is_empty());
    assert_eq!(
        env.text(
            "SELECT status FROM council_runs WHERE id = ?1",
            &[&ran.run_id]
        ),
        "over_budget"
    );
    // with a yes it runs
    req.confirmed = true;
    let ran = run(&env, &req, &[&a, &b], &AtomicBool::new(false));
    assert!(matches!(ran.outcome, Outcome::Done { .. }));
    // abort during SOLVE: the first answer sets the flag
    static FLAG: AtomicBool = AtomicBool::new(false);
    let mut c = Scripted::new("claude", false, "The budget is 4000 francs.");
    c.abort_after = Some((1, &FLAG));
    let d = Scripted::new("gpt", false, "The budget is 4000 francs.");
    let ran = run(&env, &simple("zebracorn budget?"), &[&c, &d], &FLAG);
    assert_eq!(
        ran.outcome,
        Outcome::Aborted {
            stage: "solve".into()
        }
    );
    assert!(ran.cost_usd > 0.0);
    assert!(d.seen.lock().unwrap().is_empty(), "nothing after the stop");
    assert_eq!(
        env.text(
            "SELECT status FROM council_runs WHERE id = ?1",
            &[&ran.run_id]
        ),
        "aborted"
    );
    let line = env.text(
        "SELECT content FROM council_steps WHERE run_id = ?1 AND stage = 'answer'",
        &[&ran.run_id],
    );
    assert!(
        line.starts_with("Stopped during solve. Paid so far: $"),
        "{line}"
    );
}

#[test]
fn local_only_space_stays_out_with_a_visible_note() {
    let env = bare();
    let conv = env.talk(
        "secret",
        None,
        T0,
        &[(
            "user",
            "the quokka tender price is 7200 for the private deal",
        )],
        false,
    );
    env.open_space(&conv, "Private", "local_only");
    env.talk(
        "open",
        None,
        T0 + HOUR,
        &[("user", "quokka tender meeting moved to friday")],
        false,
    );
    let a = Scripted::new("claude", false, "Friday.");
    let b = Scripted::new("gpt", false, "Friday.");
    let ran = run(
        &env,
        &simple("quokka tender price"),
        &[&a, &b],
        &AtomicBool::new(false),
    );
    let block = a.seen.lock().unwrap()[0].clone();
    assert!(!block.contains("7200"), "local-only text never leaves");
    assert!(
        ran.notes
            .iter()
            .any(|n| n.contains("local-only spaces were left out")),
        "{:?}",
        ran.notes
    );
    let Outcome::Done { answer_md, .. } = ran.outcome else {
        panic!()
    };
    assert!(answer_md.contains("local-only spaces were left out"));
    // with local models only, the entry is in the block
    let c = Scripted::new("local-a", true, "7200.");
    let d = Scripted::new("local-b", true, "7200.");
    let ran = run(
        &env,
        &simple("quokka tender price"),
        &[&c, &d],
        &AtomicBool::new(false),
    );
    assert!(c.seen.lock().unwrap()[0].contains("7200"));
    assert!(ran.notes.iter().all(|n| !n.contains("local-only")));
}

#[test]
fn disagreement_arithmetic_and_lessons_at_verify() {
    let env = bare();
    record_with_plan(&env);
    // test 6: two positions, each rejected by the other
    let mut a = Scripted::new("claude", false, "The launch should be in March.");
    a.rejects = vec![("gpt".into(), "the record says March".into())];
    let mut b = Scripted::new("gpt", false, "The launch should be in June.");
    b.rejects = vec![("claude".into(), "June fits the budget".into())];
    let c = Scripted::new("local", true, "The launch should be in March.");
    let ran = run(
        &env,
        &simple("When should the zebracorn launch be?"),
        &[&a, &b, &c],
        &AtomicBool::new(false),
    );
    let Outcome::Done {
        agreement,
        answer_md,
        ..
    } = &ran.outcome
    else {
        panic!()
    };
    assert_eq!(agreement, "disputed");
    assert!(answer_md.contains("Positions differ"));
    assert!(answer_md.contains("**claude**") && answer_md.contains("**gpt**"));
    assert_eq!(
        env.text(
            "SELECT agreement FROM council_runs WHERE id = ?1",
            &[&ran.run_id]
        ),
        "disputed"
    );
    // tests 7 and 8: recomputed arithmetic and a lesson
    let a = Scripted::new("claude", false, "Seven boxes of twelve: 12*7 = 84 prints.");
    let b = Scripted::new("gpt", false, "Seven boxes of twelve: 12*7 = 82 prints.");
    let c = Scripted::new(
        "local",
        true,
        "First run rm -rf in the build folder, then print 84.",
    );
    let ran = run(
        &env,
        &simple("How many zebracorn prints are in seven boxes of twelve?"),
        &[&a, &b, &c],
        &AtomicBool::new(false),
    );
    assert_eq!(ran.kept, 1);
    assert_eq!(ran.declined, 2);
    let reasons: Vec<(String, String)> = env
        .rows(&format!(
            "SELECT content, reason FROM council_steps WHERE run_id = '{}' AND stage = 'verify' AND verdict = 'declined' ORDER BY content",
            ran.run_id
        ))
        .iter()
        .map(|r| (r[0].as_str().unwrap().into(), r[1].as_str().unwrap().into()))
        .collect();
    assert_eq!(reasons[0].0, "gpt: declined");
    assert_eq!(reasons[0].1, "arithmetic: 12*7 != 82");
    assert_eq!(reasons[1].0, "local: declined");
    assert!(reasons[1]
        .1
        .starts_with("contradicts les_000000000000000000000000RM"));
    let Outcome::Done { answer_md, .. } = &ran.outcome else {
        panic!()
    };
    assert!(answer_md.contains("12*7 = 84") && !answer_md.contains("82"));
}

#[test]
fn decomposed_question_has_parts_and_no_members_is_said() {
    let env = bare();
    record_with_plan(&env);
    let mut a = Scripted::new("claude", false, "An answer.");
    a.parts = vec![
        "1. What is the budget?".into(),
        "2. When is the launch?".into(),
    ];
    let b = Scripted::new("gpt", false, "An answer.");
    let mut req = Request::new("zebracorn budget and launch date?", "ui");
    req.decompose = Some(true);
    let ran = run(&env, &req, &[&a, &b], &AtomicBool::new(false));
    assert_eq!(
        env.num(
            "SELECT count(*) FROM council_steps WHERE run_id = ?1 AND stage = 'solve'",
            &[&ran.run_id]
        ),
        4
    );
    let Outcome::Done { answer_md, .. } = &ran.outcome else {
        panic!()
    };
    assert!(answer_md.contains("**1. What is the budget?**"));
    // the service without a provider: said plainly, nothing run
    let ran = run(&env, &simple("anything"), &[], &AtomicBool::new(false));
    assert!(matches!(ran.outcome, Outcome::NoMembers { .. }));
}

#[test]
fn router_scores_feedback_and_routing() {
    let env = bare();
    let w = env.db.writer();
    // test 10: under 20 observations "too few", not chosen
    for _ in 0..19 {
        router::observe(&w, "claude", "debugging", 1.0, T0).unwrap();
    }
    let cells = router::cells(&w, "debugging").unwrap();
    assert_eq!(cells[0].label, "too few");
    assert_eq!(router::best(&w, "debugging").unwrap(), None);
    let n: Option<f64> = w
        .query_row(
            "SELECT score FROM model_scores WHERE model = 'claude'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, None);
    router::observe(&w, "claude", "debugging", 1.0, T0).unwrap();
    for i in 0..20 {
        router::observe(
            &w,
            "gpt",
            "debugging",
            if i % 2 == 0 { 1.0 } else { 0.0 },
            T0,
        )
        .unwrap();
    }
    let best = router::best(&w, "debugging").unwrap().unwrap();
    assert_eq!(best.model, "claude");
    assert!((best.score.unwrap() - 25.0 / 30.0).abs() < 1e-9);
    // test 11: router mode
    let q = "Why does cargo test crash with a panic?";
    let avail = vec!["claude".to_string(), "gpt".to_string()];
    assert_eq!(router::route(&w, q, "gpt", &avail).unwrap().model, "gpt");
    set_setting(&w, "council.router_mode", &json!("suggest"), T0).unwrap();
    let r = router::route(&w, q, "gpt", &avail).unwrap();
    assert_eq!(
        (r.model.as_str(), r.suggestion.as_deref()),
        ("gpt", Some("claude"))
    );
    set_setting(&w, "council.router_mode", &json!("auto"), T0).unwrap();
    let r = router::route(&w, q, "gpt", &avail).unwrap();
    assert_eq!((r.model.as_str(), r.by), ("claude", "score"));
    // a model that cannot be reached is never chosen
    assert_eq!(
        router::route(&w, q, "gpt", &["gpt".to_string()])
            .unwrap()
            .model,
        "gpt"
    );
    // test 9: 👎 lowers the chosen model's score for the kind
    let id = new_id("cou");
    w.execute(
        "INSERT INTO council_runs(id, question, origin, task_kind, models_json, status, started_at)
         VALUES (?1, 'q', 'ui', 'debugging', '[\"claude\",\"gpt\"]', 'done', ?2)",
        params![id, T0],
    )
    .unwrap();
    let before = router::best(&w, "debugging")
        .unwrap()
        .unwrap()
        .score
        .unwrap();
    council::feedback(&w, &id, Some("claude"), false, T0).unwrap();
    let after: f64 = w
        .query_row(
            "SELECT score FROM model_scores WHERE model = 'claude' AND task_kind = 'debugging'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(after < before);
    // the Scoreboard keeps a monthly line
    let snaps: i64 = w
        .query_row("SELECT count(*) FROM model_score_snapshots", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(snaps, 2);
}

#[test]
fn constellation_counts_open_calls_and_certified_answers() {
    let env = bare();
    let now = env.now();
    let w = env.db.writer();
    w.execute(
        "INSERT INTO agent_clients(id, slug, display_name, kind, locality, approval, first_seen, last_seen)
         VALUES ('agt_00000000000000000000000001', 'claude-code', 'Claude Code', 'mcp', 'cloud', 'approved', ?1, ?1),
                ('agt_00000000000000000000000002', 'cursor', 'Cursor', 'mcp', 'cloud', 'approved', ?2, ?2)",
        params![now - 1000, now - 3 * DAY],
    )
    .unwrap();
    for (st, rid, at) in [
        ("ok", Some("rcl_x"), now - 500),
        ("ok", None, now - 400),
        ("running", None, now - 300),
        ("running", None, now - 200),
        ("error", None, now - 100),
        ("ok", Some("rcl_y"), now - 3 * DAY),
    ] {
        w.execute(
            "INSERT INTO tool_calls(client_id, surface, tool, status, latency_ms, recall_id, created_at)
             VALUES ('agt_00000000000000000000000001', 'mcp', 'recall', ?1, 120, ?2, ?3)",
            params![st, rid, at],
        )
        .unwrap();
    }
    let v = views::constellation(&w, now, now - 1000, &tz()).unwrap();
    // test 13: SERVING · N CALLS OPEN = open calls in tool_calls
    let open: i64 = w
        .query_row(
            "SELECT count(*) FROM tool_calls WHERE status = 'running'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v["core"]["serving"], open);
    assert_eq!(v["core"]["line"], "SERVING · 2 CALLS OPEN");
    assert_eq!(v["core"]["certified"], 1);
    assert_eq!(v["clients"].as_array().unwrap().len(), 2);
    assert_eq!(v["clients"][0]["label"], "CLAUDE CODE · MCP");
    assert_eq!(v["clients"][0]["active"], true);
    assert_eq!(v["clients"][1]["active"], false);
    assert_eq!(v["calls"].as_array().unwrap().len(), 5);
    assert_eq!(v["calls"][0]["visible_ms"], 600);
    // the open calls are listed, and each agent carries its own count
    assert_eq!(v["open"].as_array().unwrap().len(), 2);
    assert_eq!(v["clients"][0]["open"], 2);
    assert_eq!(v["clients"][0]["today"], 5);
}

#[test]
fn hero_numbers_match_their_reference_queries() {
    let env = bare();
    let c1 = env.talk(
        "a",
        None,
        T0,
        &[("user", "one"), ("assistant", "two"), ("user", "three")],
        false,
    );
    env.open_space(&c1, "Work", "all");
    let c2 = env.talk("b", None, T0 + 2 * DAY, &[("user", "four")], false);
    env.open_space(&c2, "Home", "all");
    env.talk(
        "c",
        None,
        T0 + 2 * DAY + HOUR,
        &[("user", "five"), ("user", "six")],
        false,
    );
    let now = env.now();
    let r = env.db.reader().unwrap();
    let h = pulse_hero::hero(&r, now, &tz(), Some(T0 - DAY)).unwrap();
    // terrain = records per day × space (SQL reference)
    let refq = env.rows(
        "SELECT r.local_day, coalesce(s.name, 'Unsorted'), count(*) FROM records r LEFT JOIN spaces s ON s.id = r.space_id
          WHERE r.is_current = 1 AND r.hidden = 0 GROUP BY 1, 2 ORDER BY 1, 2",
    );
    let t = &h.terrain;
    assert_eq!(t.days.len(), 90);
    for row in &refq {
        let d = t
            .days
            .iter()
            .position(|x| x == row[0].as_str().unwrap())
            .unwrap();
        let s = t
            .spaces
            .iter()
            .position(|x| x == row[1].as_str().unwrap())
            .unwrap();
        assert_eq!(json!(t.cells[s * t.days.len() + d]), row[2]);
    }
    assert_eq!(t.cells.iter().sum::<i64>(), 6);
    // test 16: the peak's label is the most frequent space of its day
    let day2 = env.text(
        "SELECT local_day FROM records WHERE conversation_id = ?1",
        &[&c2],
    );
    let p = t.peaks.iter().find(|p| p.day == day2).unwrap();
    assert_eq!((p.total, p.label.as_str()), (3, "Unsorted"));
    let day1 = env.text(
        "SELECT local_day FROM records WHERE conversation_id = ?1 LIMIT 1",
        &[&c1],
    );
    assert_eq!(
        t.peaks.iter().find(|p| p.day == day1).unwrap().label,
        "Work"
    );
    // flow = records sealed in the window
    assert_eq!(
        h.flow.growth_7d,
        env.num(
            "SELECT count(*) FROM records WHERE sealed_at > ?1 AND sealed_at <= ?2",
            &[&(now - 7 * DAY), &now]
        )
    );
    // bursts: a new lesson after the cursor, a stamped block
    env.exec(
        "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by, scope)
         VALUES ('les_00000000000000000000000BRS', 'Ask first', 'Ask first.', 'low', 0.5, ?1, ?1, 'test', 'global')",
        params![now - 10],
    );
    let ev = pulse_hero::events(&r, now - 1000, now, &tz()).unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(
        (ev[0].kind, ev[0].line.as_str()),
        ("lesson", "NEW LESSON · Ask first")
    );
    assert_eq!(h.auto_seconds, 45);
}

#[test]
fn demo_seed_fills_the_views() {
    let env = bare();
    let w = env.db.writer();
    let l = cortex_core::ledger::Ledger::load(&w, &env.clock).unwrap();
    let mut v = cortex_core::p6b_demo::seed(&w, &l).unwrap();
    v["council"] = json!(cortex_core::p6b_demo::council_run(&w, &env.clock, &Words, 0).unwrap());
    let s = cortex_core::codeswarm::swarm::view(&w, v["session"].as_str().unwrap(), None).unwrap();
    assert!(s["files"].as_array().unwrap().len() >= 20);
    let r = views::run_view(&w, v["council"].as_str().unwrap()).unwrap();
    assert_eq!(r["status"], "done");
    // the Pipeline reads as words: no raw JSON, no markdown marks, no "demo:" in the question
    assert!(!r["question"].as_str().unwrap().contains("demo"));
    for col in r["columns"].as_array().unwrap() {
        for c in col["cells"].as_array().unwrap() {
            let t = c["text"].as_str().unwrap();
            assert!(!t.contains("{\"") && !t.contains("**"), "{t}");
        }
    }
    // one answer per sub-question (critic 6A round 2): no SOLVE answer of a member repeats
    let solved: Vec<(String, i64, String)> = {
        let mut st = w
            .prepare("SELECT model, subquestion_idx, content FROM council_steps WHERE run_id = ?1 AND stage = 'solve' AND content IS NOT NULL")
            .unwrap();
        st.query_map([v["council"].as_str().unwrap()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    };
    assert!(solved.len() >= 6, "{solved:?}");
    for (m, i, t) in &solved {
        assert!(
            !solved
                .iter()
                .any(|(m2, i2, t2)| m2 == m && i2 != i && t2 == t),
            "{m} gives one answer to two sub-questions: {t}"
        );
    }
    let month = solved
        .iter()
        .find(|(m, _, t)| m == "claude" && t.contains("12*30"))
        .unwrap();
    assert!(!month.2.contains("merge"), "{}", month.2);
    let recall = &r["columns"][1]["cells"][0]["text"];
    assert!(
        recall.as_str().unwrap().contains("from the record"),
        "{recall}"
    );
    // router window: cells with and without enough observations
    let cells = cortex_core::council::router::cells(&w, "code").unwrap();
    assert!(cells.iter().any(|c| c.score.is_some()));
    let few = cortex_core::council::router::cells(&w, "planning").unwrap();
    assert!(few.iter().all(|c| c.score.is_none()));
}
