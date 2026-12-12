//! Tagging schemas (05 §17.5): rules without a model, the estimate and the yes before a large run,
//! batches through the call wrapper, tags with their run, and the reconciliation of a second run.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::missing_panics_doc,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::folders::Deps;
use cortex_core::inbox;
use cortex_core::jobs;
use cortex_core::llm::budget::{Account, Billing};
use cortex_core::llm::pricing::Price;
use cortex_core::llm::FakeProvider;
use cortex_core::schemas::{self, run_schema_job, Scope};
use lessons_common::{bare, Env, Words, T0};
use serde_json::{json, Value};

/// One invented conversation: five entries of the person the schema "Art" looks at (two of them
/// name a mistake in words its rule knows), one answer of the AI and one entry that is too short.
fn record() -> (Env, String, Vec<String>) {
    let env = bare();
    let conv = env.talk(
        "release-woche",
        None,
        T0,
        &[
            ("user", "der build ist schon wieder kaputt bitte reparieren"),
            ("assistant", "ok ich schaue nach dem fehler im build"),
            ("user", "was wäre wenn wir die preise pro seat staffeln"),
            (
                "user",
                "sollen wir das release auf freitag verschieben oder nicht",
            ),
            ("user", "there is a bug in the export of the invoice"),
            ("user", "danke das passt so für heute abend"),
            ("user", "ok"),
        ],
        false,
    );
    env.open_space(&conv, "Studio", "all");
    let ids: Vec<String> = env
        .rows("SELECT id FROM records WHERE speaker = 'user' ORDER BY id")
        .into_iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    (env, conv, ids)
}

fn art(env: &Env) -> String {
    let w = env.db.writer();
    schemas::define(&w, &schemas::builtin()[0], "system", env.now()).unwrap()
}

fn run(env: &Env, deps: &Deps<'_>, payload: &Value) -> (String, Value) {
    let job = env.queue("run_schema", payload);
    let st = run_schema_job(&env.db, &env.clock, &job, deps).unwrap();
    (job, st)
}

fn labels(env: &Env, schema: &str, record: &str) -> Vec<String> {
    schemas::labels_of(&env.db.writer(), schema, "record", record).unwrap()
}

/// An account with room for the expensive test model.
fn rich(env: &Env) {
    let w = env.db.writer();
    Account::create(&w, "anthropic", Billing::Metered, Some(100_000.0), T0).unwrap();
}

fn answer(tags: &[(&str, &str, f64)]) -> String {
    let tags: Vec<Value> = tags
        .iter()
        .map(|(r, label, c)| json!({"r": r, "labels": [label], "confidence": c}))
        .collect();
    json!({ "tags": tags }).to_string()
}

#[test]
fn without_a_model_only_the_rules_tag() {
    let (env, _, ids) = record();
    let before = env.originals();
    let schema = art(&env);
    // the schema is stored with its labels and one tag per label
    assert_eq!(
        env.num(
            "SELECT count(*) FROM schema_labels WHERE schema_id = ?1",
            &[&schema]
        ),
        4
    );
    assert_eq!(
        env.rows("SELECT name FROM tags ORDER BY name"),
        [
            json!(["Art/decision"]),
            json!(["Art/idea"]),
            json!(["Art/mistake"]),
            json!(["Art/question"])
        ]
    );
    {
        let w = env.db.writer();
        assert!(
            schemas::define(&w, &schemas::builtin()[0], "user", env.now()).is_err(),
            "the name is taken"
        );
        assert_eq!(schemas::list(&w).unwrap().len(), 1);
    }
    let deps = Deps::no_ai(&Words);
    let (job, st) = run(&env, &deps, &json!({"schema": schema}));
    assert_eq!(
        (
            st["objects"].as_u64(),
            st["by_rule"].as_u64(),
            st["left_for_model"].as_u64(),
            st["new"].as_u64()
        ),
        (Some(5), Some(2), Some(3), Some(2)),
        "{st}"
    );
    assert_eq!(labels(&env, &schema, &ids[0]), ["mistake"]);
    assert_eq!(labels(&env, &schema, &ids[3]), ["mistake"]);
    assert_eq!(labels(&env, &schema, &ids[1]), Vec::<String>::new());
    // tags carry the run, the run carries the schema; the 03 view `tag_runs` shows it
    let run_id = st["run_id"].as_str().unwrap();
    let row = env.run(run_id);
    assert_eq!(
        (
            row["step"].as_str(),
            row["mode"].as_str(),
            row["schema_id"].as_str(),
            row["status"].as_str()
        ),
        (
            Some("run_schema"),
            Some("no_ai"),
            Some(schema.as_str()),
            Some("ok")
        )
    );
    assert_eq!(row["prompt_version"], "tag_rules.v1");
    assert_eq!(
        env.num(
            "SELECT count(*) FROM tag_runs WHERE schema_id = ?1",
            &[&schema]
        ),
        1
    );
    assert_eq!(
        env.num("SELECT count(*) FROM taggings WHERE run_id = ?1 AND created_by = 'rules' AND confidence = 1", &[&run_id]),
        2
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM provenance WHERE object_type = 'tagging'",
            &[]
        ),
        2
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM schema_run_items WHERE run_id = ?1 AND decided_by = 'rules'",
            &[&run_id]
        ),
        2
    );
    assert_eq!(st["coverage"]["objects"], 5);
    assert!((st["coverage"]["coverage"].as_f64().unwrap() - 0.4).abs() < 1e-9);
    assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "done");
    assert_eq!(env.originals(), before);

    // a schema without any rule needs a model: nothing happens, and the job says so
    let mood = {
        let w = env.db.writer();
        schemas::define(&w, &schemas::builtin()[1], "system", env.now()).unwrap()
    };
    let (job, st) = run(&env, &deps, &json!({"schema": mood}));
    assert_eq!(
        (
            st["needs_model"].as_bool(),
            st["objects"].as_u64(),
            st["run_id"].is_null()
        ),
        (Some(true), Some(0), true)
    );
    assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "done");
    // a scope: nothing of this conversation lies before the record began
    let w = env.db.writer();
    let none = schemas::coverage(
        &w,
        &schema,
        &Scope {
            to: Some(T0 - 1),
            ..Scope::default()
        },
    )
    .unwrap();
    assert_eq!(none.objects, 0);
}

#[test]
fn a_small_run_goes_to_the_model_in_one_batch_and_a_second_run_is_reconciled() {
    let (env, _, ids) = record();
    let schema = art(&env);
    let (provider, _) = env.api();
    // the three entries no rule decides, in the order of their ids
    provider.push_text(
        &answer(&[
            ("r1", "idea", 0.9),
            ("r2", "question", 0.4),
            ("r3", "none", 0.7),
        ]),
        300,
        45,
    );
    let ai = env.ai(&provider);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
    };
    // small: $0.05 at most, no yes needed
    let plan = {
        let w = env.db.writer();
        schemas::plan(
            &w,
            &schemas::get(&w, &schema).unwrap(),
            &Scope::default(),
            &deps,
        )
        .unwrap()
    };
    assert_eq!((plan.objects, plan.by_rule, plan.for_model), (5, 2, 3));
    let est = plan.estimate.unwrap();
    assert_eq!((est.calls, est.needs_confirmation()), (1, false));
    let (_, st) = run(&env, &deps, &json!({"schema": schema}));
    assert_eq!(provider.calls(), 1, "{st}");
    assert_eq!(
        (
            st["by_rule"].as_u64(),
            st["by_model"].as_u64(),
            st["none"].as_u64(),
            st["new"].as_u64()
        ),
        (Some(2), Some(3), Some(1), Some(4)),
        "{st}"
    );
    let sent = provider.seen()[0].request.clone();
    assert!(sent.system.contains("fits best (exactly one label),"));
    let text = sent.outgoing_text();
    assert!(text.contains("<schema>") && text.contains("A new idea or possibility."));
    assert!(text.contains("preise pro seat") && text.contains("danke das passt"));
    // what a rule decided is not sent, nor what the schema does not look at
    assert!(
        !text.contains("kaputt") && !text.contains("ich schaue nach") && !text.contains("invoice")
    );
    assert_eq!(labels(&env, &schema, &ids[1]), ["idea"]);
    assert_eq!(labels(&env, &schema, &ids[2]), ["question"]);
    assert_eq!(labels(&env, &schema, &ids[4]), Vec::<String>::new());
    let run1 = st["run_id"].as_str().unwrap().to_string();
    let row = env.run(&run1);
    assert_eq!(
        (
            row["mode"].as_str(),
            row["model"].as_str(),
            row["schema_id"].as_str(),
            row["prompt_version"].as_str()
        ),
        (
            Some("api"),
            Some("test-model"),
            Some(schema.as_str()),
            Some("tag_apply.v1")
        )
    );
    assert!(row["cost_usd"].as_f64().unwrap() > 0.0 && row["approved_at"].is_null());
    assert_eq!(
        env.num(
            "SELECT count(*) FROM taggings WHERE run_id = ?1 AND created_by = 'ai'",
            &[&run1]
        ),
        2
    );
    // coverage: 2 by rule + idea at 0.9 of 5; the question at 0.4 is "low confidence"
    let cov = &st["coverage"];
    assert_eq!(
        (
            cov["objects"].as_u64(),
            cov["tagged"].as_u64(),
            cov["none"].as_u64(),
            cov["low"].as_u64()
        ),
        (Some(5), Some(3), Some(1), Some(1))
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE kind = 'reprocess_summary'",
            &[]
        ),
        0
    );

    // the person corrects one entry by hand; then the schema changes and runs again
    {
        let w = env.db.writer();
        schemas::set_label(&w, &schema, "record", &ids[4], &["decision"], env.now()).unwrap();
        assert!(schemas::set_label(&w, &schema, "record", &ids[4], &["nope"], env.now()).is_err());
        let mut def = schemas::get(&w, &schema).unwrap().definition;
        def.labels[0].description = "A new idea, a what-if.".into();
        assert_eq!(schemas::update(&w, &schema, &def, env.now()).unwrap(), 2);
    }
    provider.push_text(
        &answer(&[
            ("r1", "decision", 0.8),
            ("r2", "question", 0.9),
            ("r3", "none", 0.6),
        ]),
        300,
        45,
    );
    let (_, st) = run(&env, &deps, &json!({"schema": schema}));
    assert_eq!(provider.calls(), 2, "{st}");
    // §1.4 for tags: paired stays (higher confidence), new is added, only-old leaves the current state
    assert_eq!(
        (
            st["new"].as_u64(),
            st["kept"].as_u64(),
            st["retired"].as_u64()
        ),
        (Some(1), Some(3), Some(1)),
        "{st}"
    );
    assert_eq!(labels(&env, &schema, &ids[1]), ["decision"]);
    assert_eq!(labels(&env, &schema, &ids[2]), ["question"]);
    let run2 = st["run_id"].as_str().unwrap().to_string();
    assert_eq!(
        env.rows("SELECT g.confidence, g.run_id FROM taggings g JOIN tags t ON t.id = g.tag_id WHERE t.name = 'Art/question'"),
        [json!([0.9, run1])],
        "the tagging stays the one of the first run"
    );
    // what the person set is not touched, although the run said "none"
    assert_eq!(labels(&env, &schema, &ids[4]), ["decision"]);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM taggings WHERE created_by = 'user'",
            &[]
        ),
        1
    );
    // nothing is lost: the first run's word is still there, and the two runs can be compared
    let w = env.db.writer();
    let cmp = schemas::compare_runs(&w, &[&run1], &[&run2]).unwrap();
    assert_eq!((cmp.objects, cmp.agree), (5, 4));
    assert!(
        cmp.line().starts_with("Runs agree on 80 %")
            && cmp.line().contains("decision \u{2194} idea (1)"),
        "{}",
        cmp.line()
    );
    let cards = inbox::list(
        &w,
        &inbox::Filter {
            kind: Some(schemas::INBOX_SUMMARY),
            ..inbox::Filter::default()
        },
        env.now(),
    )
    .unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].payload["title"],
        "Reprocessing found 1 new tags, retired 1"
    );
}

fn expensive() -> FakeProvider {
    FakeProvider::remote("anthropic", "test-model")
        .with_price(Price::per_million(1_000.0, 5_000.0, None, None))
}

#[test]
fn a_large_run_waits_for_the_yes() {
    let (env, _, ids) = record();
    let schema = art(&env);
    rich(&env);
    env.api();
    let provider = expensive();
    let ai = env.ai(&provider);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
    };
    // no yes: the job stops with its estimate, nothing is sent, nothing is written
    let (job, st) = run(&env, &deps, &json!({"schema": schema}));
    let waiting = &st["waiting_approval"];
    assert!(
        waiting["headline"].as_str().unwrap().starts_with('$'),
        "{st}"
    );
    assert_eq!(
        (
            waiting["objects"].as_u64(),
            waiting["by_rule"].as_u64(),
            waiting["for_model"].as_u64()
        ),
        (Some(5), Some(2), Some(3))
    );
    assert!(waiting["estimate"]["cost"].as_f64().unwrap() > 0.5);
    assert_eq!(waiting["estimate"]["reasons"], json!(["cost"]));
    let estimate_id = waiting["estimate_id"].as_str().unwrap().to_string();
    assert_eq!(provider.calls(), 0);
    assert_eq!(env.num("SELECT count(*) FROM taggings", &[]), 0);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM derivation_runs WHERE step = 'run_schema'",
            &[]
        ),
        0
    );
    assert_eq!(
        env.text(
            "SELECT status FROM run_estimates WHERE id = ?1",
            &[&estimate_id]
        ),
        "pending"
    );
    {
        let w = env.db.writer();
        let j = jobs::get(&w, &job).unwrap();
        assert_eq!(
            (j.status.as_str(), j.error_code.as_deref()),
            ("waiting_approval", Some("E_NEEDS_CONFIRMATION"))
        );
        // the yes: back into the queue
        assert!(schemas::approve(&w, &job, true, env.now()).unwrap());
        assert!(
            schemas::approve(&w, &job, true, env.now()).is_err(),
            "it no longer waits"
        );
        assert_eq!(jobs::claim(&w, "test", env.now()).unwrap().unwrap().id, job);
    }
    provider.push_text(
        &answer(&[
            ("r1", "idea", 0.9),
            ("r2", "question", 0.8),
            ("r3", "none", 0.7),
        ]),
        300,
        45,
    );
    let st = run_schema_job(&env.db, &env.clock, &job, &deps).unwrap();
    assert_eq!(provider.calls(), 1, "{st}");
    assert_eq!(
        (st["by_rule"].as_u64(), st["by_model"].as_u64()),
        (Some(2), Some(3))
    );
    assert_eq!(labels(&env, &schema, &ids[1]), ["idea"]);
    assert_eq!(
        env.text(
            "SELECT status FROM run_estimates WHERE id = ?1",
            &[&estimate_id]
        ),
        "approved"
    );
    let row = env.run(st["run_id"].as_str().unwrap());
    assert!(
        !row["approved_at"].is_null()
            && row["estimate_json"].as_str().unwrap().contains("\"cost\"")
    );
    assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "done");
}

#[test]
fn a_yes_given_with_the_start_runs_at_once_and_a_no_cancels() {
    let (env, _, _) = record();
    let schema = art(&env);
    rich(&env);
    env.api();
    let provider = expensive();
    let ai = env.ai(&provider);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
    };
    // no
    let (job, st) = run(&env, &deps, &json!({"schema": schema}));
    assert!(!st["waiting_approval"].is_null());
    {
        let w = env.db.writer();
        assert!(!schemas::approve(&w, &job, false, env.now()).unwrap());
        assert_eq!(jobs::get(&w, &job).unwrap().status, "cancelled");
    }
    assert_eq!(
        env.rows("SELECT status FROM run_estimates"),
        [json!(["declined"])]
    );
    assert_eq!(provider.calls(), 0);
    // yes with the start (the dialog's button, `--yes`)
    provider.push_text(
        &answer(&[
            ("r1", "idea", 0.9),
            ("r2", "question", 0.8),
            ("r3", "none", 0.7),
        ]),
        300,
        45,
    );
    let (job, st) = run(&env, &deps, &json!({"schema": schema, "confirmed": true}));
    assert!(st["waiting_approval"].is_null(), "{st}");
    assert_eq!((provider.calls(), st["by_model"].as_u64()), (1, Some(3)));
    assert_eq!(
        env.rows("SELECT status FROM run_estimates ORDER BY created_at"),
        [json!(["declined"]), json!(["approved"])]
    );
    assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "done");
}

#[test]
fn the_budget_stops_a_run_and_a_paused_job_stops_too() {
    let (env, _, ids) = record();
    let schema = art(&env);
    {
        // one cent a month
        let w = env.db.writer();
        Account::create(&w, "anthropic", Billing::Metered, Some(0.01), T0).unwrap();
    }
    let (provider, _) = env.api();
    let ai = env.ai(&provider);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
    };
    let (job, st) = run(&env, &deps, &json!({"schema": schema}));
    assert!(st["waiting_budget"].is_string(), "{st}");
    assert_eq!(provider.calls(), 0);
    // the rules were free: their tags are there; the run is partial, the job waits
    assert_eq!(labels(&env, &schema, &ids[0]), ["mistake"]);
    assert_eq!(env.run(st["run_id"].as_str().unwrap())["status"], "partial");
    let w = env.db.writer();
    let j = jobs::get(&w, &job).unwrap();
    assert_eq!(
        (j.status.as_str(), j.error_code.as_deref()),
        ("waiting_budget", Some("E_BUDGET"))
    );
    drop(w);
    // paused before it starts: nothing is read
    let job = env.queue("run_schema", &json!({"schema": schema}));
    jobs::set_state(&env.db.writer(), &job, "pause").unwrap();
    let st = run_schema_job(&env.db, &env.clock, &job, &Deps::no_ai(&Words)).unwrap();
    assert_eq!(
        (st["stopped"].as_bool(), st["objects"].as_u64()),
        (Some(true), Some(0))
    );
    assert_eq!(jobs::get(&env.db.writer(), &job).unwrap().status, "paused");
}
