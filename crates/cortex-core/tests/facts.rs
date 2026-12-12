//! Entities and facts (05 §5–§7): the three jobs end to end on invented conversations — without a
//! model, and with the scripted provider for the model path. The examples of §5.7, §6.4 and §7.4 are
//! tests of their own.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::float_cmp,
    reason = "tests"
)]

mod facts_common;

use cortex_core::derive::{self, RunSpec};
use cortex_core::facts::reconcile::{self, Choice};
use cortex_core::facts::{resolve, store, Deps, EntityDraft, Evidence, FactDraft, Ref};
use cortex_core::llm::Mode;
use facts_common::*;
use serde_json::{json, Value};

fn no_ai() -> Deps<'static> {
    Deps::no_ai(&Words)
}

/// A run row for candidates a test writes itself.
fn test_run(env: &Env) -> String {
    derive::start(
        &env.db.writer(),
        &RunSpec {
            step: "extract_conv",
            agent: "test",
            mode: Mode::NoAi,
            provider: None,
            model: None,
            prompt_version: None,
            schema_version: None,
            scope: json!({}),
            job_id: None,
        },
        env.now(),
    )
    .unwrap()
}

/// The place of `quote` in a record, as evidence.
fn place(env: &Env, record: &str, quote: &str) -> Evidence {
    let text = env.text("SELECT text FROM records WHERE id = ?1", &[&record]);
    let at = text
        .find(quote)
        .unwrap_or_else(|| panic!("'{quote}' is not in '{text}'"));
    let start = i64::try_from(text[..at].chars().count()).unwrap();
    Evidence {
        record_id: record.to_string(),
        quote_start: Some(start),
        quote_end: Some(start + i64::try_from(quote.chars().count()).unwrap()),
    }
}

fn entity_candidate(
    env: &Env,
    run: &str,
    conv: &str,
    name: &str,
    kind: &str,
    ev: Evidence,
) -> String {
    let d = EntityDraft {
        name: name.into(),
        kind: kind.into(),
        known_id: None,
        aliases: vec![],
        description: None,
        evidence: vec![ev],
        mentions: 1,
    };
    store::add_entity_candidate(&env.db.writer(), conv, &d, "llm", run, env.now()).unwrap()
}

/// A fact candidate about the person, with the record as a whole as evidence.
fn fact_candidate(
    env: &Env,
    run: &str,
    conv: &str,
    record: &str,
    predicate: &str,
    object: &str,
    cue: &str,
    by: &str,
) -> String {
    let w = env.db.writer();
    let user = store::user_entity(&w, env.now()).unwrap();
    let d = FactDraft {
        subject: Ref::User,
        predicate: predicate.into(),
        object_text: object.into(),
        object: None,
        negated: false,
        valid_from: None,
        precision: "unknown".into(),
        valid_to: None,
        cue: cue.into(),
        confidence: 0.9,
        asserted_by: by.into(),
        evidence: vec![Evidence {
            record_id: record.into(),
            quote_start: None,
            quote_end: None,
        }],
    };
    store::add_fact_candidate(&w, conv, &d, &|_| Some(user.clone()), "llm", run, env.now())
        .unwrap()
        .unwrap()
}

fn fact_of(env: &Env, candidate: &str) -> Value {
    env.objects(
        "SELECT f.* FROM facts f JOIN fact_candidates c ON c.fact_id = f.id WHERE c.id = ?1",
        &[&candidate],
    )
    .pop()
    .expect("the candidate became a fact")
}

fn entity(env: &Env, name: &str) -> Value {
    env.objects("SELECT * FROM entities WHERE name = ?1", &[&name])
        .pop()
        .unwrap_or_else(|| panic!("no entity {name}"))
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn without_a_model_rules_read_resolution_scores_and_facts_carry_their_evidence() {
    let env = bare();
    let conv = env.talk(
        "drift",
        Some("/Users/lena/code/drift-film"),
        "2026-11-03T09:00:00Z",
        &[
            (
                "user",
                "der import bricht ab:\nimport numpy as np\nfrom pandas import DataFrame",
            ),
            ("assistant", "Zeig mir bitte die Datei und die Version."),
            ("user", "blender 4.2, die datei liegt in src/render.py"),
        ],
        false,
    );
    let before = env.originals();
    let (a, b, c) = env.all(&no_ai());
    assert_eq!(
        (a["conversations"].as_u64(), a["facts"].as_u64()),
        (Some(1), Some(3)),
        "{a}"
    );
    assert_eq!(a["windows"], 0);
    assert_eq!(b["created"], a["entities"], "nothing was known before: {b}");
    assert_eq!(
        (c["created"].as_u64(), c["duplicates"].as_u64()),
        (Some(3), Some(0)),
        "{c}"
    );
    let mut names: Vec<(String, String)> = env
        .rows("SELECT name, type FROM entities WHERE is_self = 0")
        .into_iter()
        .map(|r| {
            (
                r[0].as_str().unwrap().to_string(),
                r[1].as_str().unwrap().to_string(),
            )
        })
        .collect();
    names.sort();
    let want = |n: &str, k: &str| (n.to_string(), k.to_string());
    assert_eq!(
        names,
        vec![
            want("blender", "tool"),
            want("drift-film", "project"),
            want("numpy", "tool"),
            want("pandas", "tool"),
            want("src/render.py", "file")
        ]
    );
    assert_eq!(
        sorted(env.facts()),
        vec![
            "drift-film located_in /Users/lena/code/drift-film [active]",
            "drift-film uses numpy [active]",
            "drift-film uses pandas [active]",
        ]
    );
    // every object has its run, its evidence, and points at the record by id
    for f in env.objects("SELECT * FROM facts", &[]) {
        let run = env.run(f["run_id"].as_str().unwrap());
        assert_eq!(
            (
                run["step"].as_str(),
                run["mode"].as_str(),
                run["status"].as_str()
            ),
            (Some("reconcile_facts"), Some("no_ai"), Some("ok"))
        );
        assert_eq!(run["prompt_version"], "extract_rules.v1");
        assert_eq!(f["created_by"], "ai");
        assert_ne!(env.evidence("fact", f["id"].as_str().unwrap()).len(), 0);
    }
    let numpy_fact = env.text("SELECT id FROM facts WHERE object_text = 'numpy'", &[]);
    assert_eq!(
        env.evidence("fact", &numpy_fact),
        vec![("user".to_string(), "import numpy as np".to_string())]
    );
    let numpy = entity(&env, "numpy");
    assert_eq!(
        env.text(
            "SELECT object_entity_id FROM facts WHERE id = ?1",
            &[&numpy_fact]
        ),
        numpy["id"].as_str().unwrap()
    );
    assert_eq!(
        env.run(numpy["run_id"].as_str().unwrap())["step"],
        "resolve_entities"
    );
    assert_eq!(numpy["mention_count"], 1);
    assert_eq!(
        numpy["first_seen"],
        facts_common::ms("2026-11-03T09:00:00Z"),
        "record time, not job time"
    );
    let blender = entity(&env, "blender");
    assert_eq!(blender["aliases"], r#"["blender 4.2"]"#);
    assert_eq!(
        env.evidence("entity", blender["id"].as_str().unwrap()),
        vec![("user".to_string(), "blender 4.2".to_string())]
    );
    let project = entity(&env, "drift-film");
    assert_eq!(
        env.text("SELECT entity_id FROM projects", &[]),
        project["id"].as_str().unwrap(),
        "the project has its entity"
    );
    assert_eq!(env.run(a["run_id"].as_str().unwrap())["mode"], "no_ai");
    assert_eq!(
        env.num(
            "SELECT count(*) FROM entity_candidates WHERE status = 'pending'",
            &[]
        ),
        0
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM fact_candidates WHERE status <> 'created'",
            &[]
        ),
        0
    );
    assert_eq!(env.num("SELECT count(*) FROM inbox_items", &[]), 0);

    // nothing is due until the conversation grows; then only what is new is added
    assert_eq!(env.extract(&no_ai(), &json!({}))["conversations"], 0);
    env.more(
        "drift",
        Some("/Users/lena/code/drift-film"),
        3,
        &[("user", "jetzt auch:\nimport numpy\nimport scipy")],
    );
    let (a, b, c) = env.all(&no_ai());
    assert_eq!(a["conversations"], 1);
    assert_eq!(
        (b["created"].as_u64(), b["known"].as_u64()),
        (Some(1), Some(5)),
        "only scipy is new: {b}"
    );
    assert_eq!(
        (c["created"].as_u64(), c["duplicates"].as_u64()),
        (Some(1), Some(4)),
        "numpy twice: {c}"
    );
    let confidence = |id: &str| {
        env.objects("SELECT confidence FROM facts WHERE id = ?1", &[&id])[0]["confidence"]
            .as_f64()
            .unwrap()
    };
    assert!(
        (confidence(&numpy_fact) - 0.91).abs() < 1e-9,
        "a second place confirms: 1 - 0.3 * 0.3"
    );
    assert_eq!(env.evidence("fact", &numpy_fact).len(), 2);
    assert_eq!(entity(&env, "numpy")["mention_count"], 2);
    // the same reading again (05 §1.4) confirms nothing and adds nothing
    let (_, b, c) = (
        env.extract(&no_ai(), &json!({"conversation": conv})),
        env.resolve(&no_ai()),
        env.reconcile(&no_ai()),
    );
    assert_eq!(
        (
            b["created"].as_u64(),
            c["created"].as_u64(),
            c["duplicates"].as_u64()
        ),
        (Some(0), Some(0), Some(5))
    );
    assert!((confidence(&numpy_fact) - 0.91).abs() < 1e-9);
    assert_eq!(env.num("SELECT count(*) FROM facts", &[]), 4);
    assert_eq!(
        env.num("SELECT count(*) FROM entities WHERE is_self = 0", &[]),
        6
    );

    // no record was touched, the ledger holds
    assert_eq!(
        env.originals()[..before.len() - 1],
        before[..before.len() - 1]
    );
    env.verify_ok();
}

#[test]
fn example_5_7_through_the_model_path() {
    let env = bare();
    let blender = {
        let w = env.db.writer();
        store::create_entity(&w, "Blender", "tool", None, "ai", None, env.now()).unwrap()
    };
    let conv = env.talk(
        "studio",
        None,
        "2026-11-28T20:00:00Z",
        &[
            (
                "user",
                "ich bin seit märz bei der Clx Visuals GmbH, mach dort 3D und motion",
            ),
            ("assistant", "Spannend! Nutzt ihr Blender oder Cinema 4D?"),
            ("user", "blender 4.2, cinema haben wir rausgeworfen"),
        ],
        true,
    );
    env.open_space(&conv, "Business", "all");
    let (fake, _account) = env.api();
    // the output of §5.7; the known entity travels as E1 here (E77 in the spec's text)
    fake.push_text(
        r#"{"entities":[
 {"key":"e1","name":"Clx Visuals GmbH","type":"organization","known_id":null,"aliases":[],"evidence":[{"r":"r1","quote":"bei der Clx Visuals GmbH"}]},
 {"key":"e2","name":"Blender","type":"tool","known_id":"E1","aliases":["blender 4.2"],"evidence":[{"r":"r3","quote":"blender 4.2"}]},
 {"key":"e3","name":"Cinema 4D","type":"tool","known_id":null,"aliases":["cinema"],"evidence":[{"r":"r3","quote":"cinema haben wir rausgeworfen"}]}],
 "facts":[
 {"subject":"user","predicate":"works_at","object":{"text":"Clx Visuals GmbH","entity":"e1"},"valid_from":"2026-03-01","valid_from_precision":"month","temporal_cue":"since","confidence":0.95,"asserted_by":"user","evidence":[{"r":"r1","quote":"ich bin seit märz bei der Clx Visuals GmbH"}]},
 {"subject":"user","predicate":"role","object":{"text":"3D and motion at Clx Visuals GmbH","entity":"e1"},"valid_from":"2026-03-01","valid_from_precision":"month","temporal_cue":"since","confidence":0.85,"asserted_by":"user","evidence":[{"r":"r1","quote":"mach dort 3D und motion"}]},
 {"subject":"e1","predicate":"uses","object":{"text":"Blender 4.2","entity":"e2"},"valid_from":null,"valid_from_precision":"unknown","temporal_cue":"now","confidence":0.9,"asserted_by":"user","evidence":[{"r":"r3","quote":"blender 4.2"}]},
 {"subject":"e1","predicate":"uses","object":{"text":"Cinema 4D","entity":"e3"},"negated":true,"valid_from":null,"valid_from_precision":"unknown","temporal_cue":"no_longer","confidence":0.9,"asserted_by":"user","evidence":[{"r":"r3","quote":"cinema haben wir rausgeworfen"}]}],
 "carry_summary":"Der User arbeitet seit März 2026 bei Clx Visuals GmbH (3D, Motion). Werkzeug: Blender 4.2; Cinema 4D wurde abgeschafft."}"#,
        900,
        400,
    );
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        embedder: None,
    };
    let (a, b, c) = env.all(&deps);
    assert_eq!(
        fake.calls(),
        1,
        "one window, nothing to confirm, nothing to judge"
    );
    assert_eq!(
        (
            a["entities"].as_u64(),
            a["facts"].as_u64(),
            a["windows"].as_u64(),
            a["fallbacks"].as_u64()
        ),
        (Some(3), Some(4), Some(1), Some(0)),
        "{a}"
    );
    assert_eq!(
        (b["known"].as_u64(), b["created"].as_u64()),
        (Some(1), Some(2)),
        "{b}"
    );
    assert_eq!(c["created"], 4, "{c}");
    // what left: handles, the known entity under E1, never a real id
    let sent = fake.seen_text();
    assert!(
        sent.contains("<known_entities>\nE1 | Blender | tool\n</known_entities>"),
        "{sent}"
    );
    assert!(sent.contains(r#"<r id="r1" speaker="user""#));
    assert!(
        !sent.contains(&blender) && !sent.contains("rec_"),
        "no id leaves"
    );
    assert!(
        sent.contains("You are a component of CORTEX")
            && sent.contains("TASK: Extract the entities and atomic facts")
    );
    let run = env.run(a["run_id"].as_str().unwrap());
    assert_eq!(
        (
            run["mode"].as_str(),
            run["provider"].as_str(),
            run["model"].as_str()
        ),
        (Some("api"), Some("anthropic"), Some("test-model"))
    );
    assert_eq!(
        (
            run["prompt_version"].as_str(),
            run["schema_version"].as_str()
        ),
        (Some("extract.v3"), Some("extract.v3"))
    );
    assert_eq!(
        (run["tokens_in"].as_i64(), run["tokens_out"].as_i64()),
        (Some(900), Some(400))
    );
    assert!(run["cost_usd"].as_f64().unwrap() > 0.0);
    // candidates keep record ids, never handles
    for row in env.rows("SELECT evidence_json FROM fact_candidates UNION ALL SELECT evidence_json FROM entity_candidates") {
        let ev: Value = serde_json::from_str(row[0].as_str().unwrap()).unwrap();
        for e in ev.as_array().unwrap() {
            assert!(e["record_id"].as_str().unwrap().starts_with("rec_"));
            assert!(e.get("r").is_none());
        }
    }
    // entities
    let clx = entity(&env, "Clx Visuals GmbH");
    assert_eq!(clx["type"], "company", "03 calls an organization a company");
    let cinema = entity(&env, "Cinema 4D");
    assert_eq!(
        (cinema["type"].as_str(), cinema["aliases"].as_str()),
        (Some("tool"), Some(r#"["cinema"]"#))
    );
    assert_eq!(entity(&env, "Blender")["aliases"], r#"["blender 4.2"]"#);
    assert_eq!(
        env.num("SELECT count(*) FROM entities WHERE is_self = 0", &[]),
        3
    );
    assert_eq!(
        env.evidence("entity", clx["id"].as_str().unwrap()),
        vec![("user".to_string(), "bei der Clx Visuals GmbH".to_string())]
    );
    // facts
    assert_eq!(
        sorted(env.facts()),
        vec![
            "Clx Visuals GmbH uses Blender 4.2 [active]",
            "Clx Visuals GmbH uses NOT Cinema 4D [active]",
            "user role 3D and motion at Clx Visuals GmbH [active]",
            "user works_at Clx Visuals GmbH [active]",
        ]
    );
    let works = env
        .objects("SELECT * FROM facts WHERE predicate = 'works_at'", &[])
        .pop()
        .unwrap();
    assert_eq!(works["valid_from"], facts_common::ms("2026-03-01"));
    assert_eq!(
        (
            works["valid_from_precision"].as_str(),
            works["temporal_cue"].as_str()
        ),
        (Some("month"), Some("since"))
    );
    assert_eq!(
        (
            works["confidence"].as_f64(),
            works["asserted_by"].as_str(),
            works["created_by"].as_str()
        ),
        (Some(0.95), Some("user"), Some("ai"))
    );
    assert_eq!(works["object_entity_id"], clx["id"]);
    let records = env.records(&conv);
    let sealed = env.num(
        "SELECT sealed_at FROM records WHERE id = ?1",
        &[&records[0]],
    );
    assert_eq!(
        works["recorded_at"], sealed,
        "the seal time of the evidence, not the time of the job"
    );
    assert!(env.now() > sealed + 10 * 60_000);
    assert_eq!(
        env.evidence("fact", works["id"].as_str().unwrap()),
        vec![(
            "user".to_string(),
            "ich bin seit märz bei der Clx Visuals GmbH".to_string()
        )]
    );
    let gone = env
        .objects("SELECT * FROM facts WHERE negated = 1", &[])
        .pop()
        .unwrap();
    assert_eq!(
        (
            gone["temporal_cue"].as_str(),
            gone["object_entity_id"].as_str()
        ),
        (Some("no_longer"), cinema["id"].as_str())
    );
    assert_eq!(gone["subject_entity_id"], clx["id"]);
    // mentions link the records to the entities
    assert_eq!(
        env.num(
            "SELECT count(*) FROM entity_mentions WHERE entity_id = ?1 AND record_id = ?2",
            &[&blender, &records[2]]
        ),
        1
    );
    // has_version is deliberately not a fact of its own here (§5.7)
    assert_eq!(
        env.num(
            "SELECT count(*) FROM facts WHERE predicate = 'has_version'",
            &[]
        ),
        0
    );
}

#[test]
fn a_space_that_may_not_leave_goes_the_rule_way_and_nothing_is_sent() {
    let env = bare();
    // no space yet: counts as local_only (D-047); the provider is remote
    env.talk(
        "notes",
        None,
        "2026-11-05T09:00:00Z",
        &[("user", "import numpy as np")],
        false,
    );
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        embedder: None,
    };
    let a = env.extract(&deps, &json!({}));
    assert_eq!(fake.calls(), 0);
    assert_eq!(
        (a["fallbacks"].as_u64(), a["facts"].as_u64()),
        (Some(1), Some(1)),
        "{a}"
    );
    assert!(
        a["fallback_reason"]
            .as_str()
            .unwrap()
            .contains("allows at most"),
        "{a}"
    );
    assert_eq!(
        env.text("SELECT DISTINCT extracted_by FROM fact_candidates", &[]),
        "rule"
    );
    // the objects belong to a run that says no model saw them
    let run = env.run(a["no_ai_run_id"].as_str().unwrap());
    assert_eq!(
        (run["mode"].as_str(), run["output_count"].as_i64()),
        (Some("no_ai"), Some(2))
    );
    assert_eq!(
        env.text("SELECT DISTINCT run_id FROM fact_candidates", &[]),
        a["no_ai_run_id"].as_str().unwrap()
    );
    assert_eq!(env.run(a["run_id"].as_str().unwrap())["output_count"], 0);
}

#[test]
fn example_6_4_a_model_confirms_tauri_and_sara_goes_to_the_inbox() {
    let env = bare();
    let (tauri, sara_keller) = {
        let w = env.db.writer();
        let t = store::create_entity(&w, "Tauri", "tool", None, "ai", None, env.now()).unwrap();
        store::add_alias(&w, &t, "tauri 2", "extracted", env.now()).unwrap();
        (
            t,
            store::create_entity(&w, "Sara Keller", "person", None, "ai", None, env.now()).unwrap(),
        )
    };
    let conv = env.talk(
        "chat",
        None,
        "2026-11-10T09:00:00Z",
        &[
            ("user", "wir nehmen tauri v2 für die app"),
            ("other", "Sara kommt morgen vorbei"),
        ],
        false,
    );
    env.open_space(&conv, "Business", "all");
    let records = env.records(&conv);
    let run = test_run(&env);
    let c1 = entity_candidate(
        &env,
        &run,
        &conv,
        "tauri v2",
        "tool",
        place(&env, &records[0], "tauri v2"),
    );
    let c2 = entity_candidate(
        &env,
        &run,
        &conv,
        "Sara",
        "person",
        place(&env, &records[1], "Sara"),
    );
    let (fake, _account) = env.api();
    fake.push_text(
        r#"{"pairs":[{"pair":"p1","verdict":"same","confidence":0.95,"canonical_name":"Tauri","reason":"A version suffix of the same tool."},
                    {"pair":"p2","verdict":"unsure","confidence":0.4,"canonical_name":null,"reason":"Only a first name."}]}"#,
        300,
        80,
    );
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        embedder: None,
    };
    let b = env.resolve(&deps);
    assert_eq!(fake.calls(), 1, "both pairs in one call");
    assert_eq!(
        (
            b["merged_llm"].as_u64(),
            b["asked"].as_u64(),
            b["created"].as_u64()
        ),
        (Some(1), Some(1), Some(1)),
        "{b}"
    );
    let sent = fake.seen_text();
    assert!(sent.contains("pair: p1\nA: name: tauri v2 | type: tool\nA context: wir nehmen tauri v2 für die app\nB: name: Tauri | type: tool | aliases: tauri 2"), "{sent}");
    assert!(sent.contains("pair: p2\nA: name: Sara | type: person"));
    assert!(sent.contains(
        "TASK: Decide whether two entity descriptions refer to the same real-world thing."
    ));
    // tauri v2: norm of both is 'tauri', s_name 1.0, same type, no shared project, no embedding
    let merge = env
        .objects("SELECT * FROM entity_merges", &[])
        .pop()
        .unwrap();
    assert_eq!(
        (merge["kept_id"].as_str(), merge["method"].as_str()),
        (Some(tauri.as_str()), Some("llm"))
    );
    assert!(
        (merge["score"].as_f64().unwrap() - 0.55 / 0.65).abs() < 1e-9,
        "between 0.75 and 0.92: {merge}"
    );
    assert_eq!(
        env.run(merge["run_id"].as_str().unwrap())["prompt_version"],
        "er_confirm.v1"
    );
    assert_eq!(
        entity(&env, "Tauri")["aliases"],
        r#"["tauri 2","tauri v2"]"#
    );
    let merged = entity(&env, "tauri v2");
    assert_eq!(
        (merged["status"].as_str(), merged["merged_into"].as_str()),
        (Some("merged"), Some(tauri.as_str()))
    );
    assert_eq!(
        env.text(
            "SELECT entity_id FROM entity_candidates WHERE id = ?1",
            &[&c1]
        ),
        tauri
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM entity_mentions WHERE entity_id = ?1 AND record_id = ?2",
            &[&tauri, &records[0]]
        ),
        1
    );
    // Sara: only the first name matches — never merged without a "same"
    let sara = env.text(
        "SELECT entity_id FROM entity_candidates WHERE id = ?1",
        &[&c2],
    );
    assert_ne!(sara, sara_keller);
    let card = env.objects("SELECT * FROM inbox_items", &[]).pop().unwrap();
    assert_eq!(
        (
            card["kind"].as_str(),
            card["object_id"].as_str(),
            card["status"].as_str()
        ),
        (Some("entity_merge"), Some(sara.as_str()), Some("open"))
    );
    let payload: Value = serde_json::from_str(card["payload_json"].as_str().unwrap()).unwrap();
    assert_eq!(payload["question"], "Is Sara the same as Sara Keller?");
    assert_eq!(payload["buttons"], json!(["Same", "Different", "Skip"]));
    assert_eq!(
        payload["entity"]["context"],
        json!(["Sara kommt morgen vorbei"])
    );
    assert_eq!(payload["candidate"]["id"], sara_keller.as_str());

    // the person says "Same": a merge by the user; taking it back restores every row, and the pair
    // is never proposed again
    let w = env.db.writer();
    let id = resolve::user_same(&w, &sara_keller, &sara, env.now()).unwrap();
    let count = |e: &str| -> i64 {
        w.query_row(
            "SELECT count(*) FROM entity_mentions WHERE entity_id = ?1",
            [e],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!((count(&sara_keller), count(&sara)), (1, 0));
    let status: String = w
        .query_row("SELECT status FROM inbox_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "resolved");
    let method: String = w
        .query_row(
            "SELECT method FROM entity_merges WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(method, "user");
    assert!(!resolve::separated(&w, &sara, &sara_keller).unwrap());
    assert!(resolve::undo_merge(&w, id, env.now()).unwrap());
    assert!(
        !resolve::undo_merge(&w, id, env.now()).unwrap(),
        "only once"
    );
    assert_eq!((count(&sara_keller), count(&sara)), (0, 1));
    let (status, aliases): (String, String) = w
        .query_row("SELECT (SELECT status FROM entities WHERE id = ?1), (SELECT aliases FROM entities WHERE id = ?2)", [&sara, &sara_keller], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!((status.as_str(), aliases.as_str()), ("active", "[]"));
    assert!(resolve::separated(&w, &sara, &sara_keller).unwrap());
}

#[test]
fn resolution_without_a_model_merges_on_score_asks_in_the_inbox_and_merges_can_be_undone() {
    let env = bare();
    let a = env.talk(
        "a",
        Some("/Users/lena/code/app"),
        "2026-11-10T09:00:00Z",
        &[("user", "Tauri ist gesetzt")],
        false,
    );
    let b = env.talk(
        "b",
        Some("/Users/lena/code/app"),
        "2026-11-11T09:00:00Z",
        &[("user", "tauri v2 läuft jetzt")],
        false,
    );
    let c = env.talk(
        "c",
        None,
        "2026-11-12T09:00:00Z",
        &[("user", "Tauri App ist etwas anderes")],
        false,
    );
    let (ra, rb, rc) = (env.records(&a), env.records(&b), env.records(&c));
    let first = place(&env, &ra[0], "Tauri");
    let tauri = {
        let w = env.db.writer();
        let t = store::create_entity(&w, "Tauri", "tool", None, "ai", None, env.now()).unwrap();
        store::add_entity_evidence(&w, &t, &[first], env.now()).unwrap();
        t
    };
    let run = test_run(&env);
    // same project, same normal form, same type: 0.40 + 0.15 + 0.10 of 0.65 = 1.0 → merged at once
    let c1 = entity_candidate(
        &env,
        &run,
        &b,
        "tauri v2",
        "tool",
        place(&env, &rb[0], "tauri v2"),
    );
    // another name, no shared project: close, but not close enough → the person is asked
    let c2 = entity_candidate(
        &env,
        &run,
        &c,
        "Tauri App",
        "tool",
        place(&env, &rc[0], "Tauri App"),
    );
    // nothing like it → a new entity
    let c3 = entity_candidate(
        &env,
        &run,
        &c,
        "Houdini",
        "tool",
        place(&env, &rc[0], "anderes"),
    );
    let stats = env.resolve(&no_ai());
    assert_eq!(
        (
            stats["merged_auto"].as_u64(),
            stats["asked"].as_u64(),
            stats["created"].as_u64(),
            stats["candidates"].as_u64()
        ),
        (Some(1), Some(1), Some(2), Some(3)),
        "{stats}"
    );
    let status = |c: &str| env.text("SELECT status FROM entity_candidates WHERE id = ?1", &[&c]);
    assert_eq!(
        (
            status(&c1).as_str(),
            status(&c2).as_str(),
            status(&c3).as_str()
        ),
        ("merged", "asked", "created")
    );
    let merge = env
        .objects("SELECT * FROM entity_merges", &[])
        .pop()
        .unwrap();
    assert_eq!(merge["method"], "auto");
    assert!((merge["score"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(env.run(merge["run_id"].as_str().unwrap())["mode"], "no_ai");
    let t = entity(&env, "Tauri");
    assert_eq!(
        (t["aliases"].as_str(), t["mention_count"].as_i64()),
        (Some(r#"["tauri v2"]"#), Some(2))
    );
    assert_eq!(t["last_seen"], facts_common::ms("2026-11-11T09:00:00Z"));
    let moves: Vec<String> = env
        .rows("SELECT table_name FROM entity_merge_moves ORDER BY table_name")
        .into_iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        moves,
        vec!["entity_aliases", "entity_mentions", "provenance"]
    );
    let card: Value = serde_json::from_str(&env.text(
        "SELECT payload_json FROM inbox_items WHERE kind = 'entity_merge'",
        &[],
    ))
    .unwrap();
    assert_eq!(card["question"], "Is Tauri App the same as Tauri?");
    // a fact about the merged name hangs on the kept entity; undo hangs it back
    let merged = entity(&env, "tauri v2");
    let merged_id = merged["id"].as_str().unwrap().to_string();
    {
        let w = env.db.writer();
        assert!(resolve::undo_merge(&w, merge["id"].as_i64().unwrap(), env.now()).unwrap());
    }
    let t = entity(&env, "Tauri");
    assert_eq!(
        (t["aliases"].as_str(), t["mention_count"].as_i64()),
        (Some("[]"), Some(1))
    );
    let m = entity(&env, "tauri v2");
    assert_eq!(
        (
            m["status"].as_str(),
            m["merged_into"].clone(),
            m["mention_count"].as_i64()
        ),
        (Some("active"), Value::Null, Some(1))
    );
    assert_eq!(
        env.evidence("entity", &merged_id),
        vec![("user".to_string(), "tauri v2".to_string())]
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM entity_merges WHERE undone_at IS NOT NULL",
            &[]
        ),
        1
    );
    // the name is its own entity now: reading it again merges nothing
    entity_candidate(
        &env,
        &run,
        &b,
        "tauri v2",
        "tool",
        place(&env, &rb[0], "tauri v2"),
    );
    let again = env.resolve(&no_ai());
    assert_eq!(
        (again["known"].as_u64(), again["merged_auto"].as_u64()),
        (Some(1), Some(0)),
        "{again}"
    );
    assert_eq!(env.num("SELECT count(*) FROM entity_merges", &[]), 1);
    // the person answers the card: different — noted, question closed
    let studio = env.text(
        "SELECT entity_id FROM entity_candidates WHERE id = ?1",
        &[&c2],
    );
    {
        let w = env.db.writer();
        resolve::user_different(&w, &studio, &tauri, env.now()).unwrap();
        assert!(resolve::separated(&w, &tauri, &studio).unwrap());
    }
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE status = 'open'",
            &[]
        ),
        0
    );
}

#[test]
fn example_7_4_a_move_supersedes_and_the_past_stays_answerable() {
    let env = bare_at("2025-08-01");
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        embedder: None,
    };
    let first = env.talk(
        "home",
        None,
        "2025-08-02T10:00:00Z",
        &[("user", "ich wohne in zürich"), ("assistant", "Notiert.")],
        true,
    );
    env.open_space(&first, "Personal", "all");
    fake.push_text(
        r#"{"entities":[{"key":"e1","name":"Zürich","type":"place","known_id":null,"aliases":[],"evidence":[{"r":"r1","quote":"zürich"}]}],
            "facts":[{"subject":"user","predicate":"lives_in","object":{"text":"Zürich","entity":"e1"},"valid_from":null,"valid_from_precision":"unknown","temporal_cue":"none","confidence":0.95,"asserted_by":"user","evidence":[{"r":"r1","quote":"ich wohne in zürich"}]}],
            "carry_summary":"Der User wohnt in Zürich."}"#,
        200,
        100,
    );
    env.all(&deps);
    assert_eq!(env.facts(), vec!["user lives_in Zürich [active]"]);
    let second = env.talk(
        "move",
        None,
        "2026-10-14T18:00:00Z",
        &[("user", "wir sind im september nach winterthur gezogen")],
        true,
    );
    env.open_space(&second, "Personal", "all");
    fake.push_text(
        r#"{"entities":[{"key":"e1","name":"Winterthur","type":"place","known_id":null,"aliases":[],"evidence":[{"r":"r1","quote":"winterthur"}]}],
            "facts":[{"subject":"user","predicate":"lives_in","object":{"text":"Winterthur","entity":"e1"},"valid_from":"2026-09-01","valid_from_precision":"month","temporal_cue":"switched","confidence":0.95,"asserted_by":"user","evidence":[{"r":"r1","quote":"wir sind im september nach winterthur gezogen"}]}],
            "carry_summary":"Umzug nach Winterthur im September 2026."}"#,
        200,
        100,
    );
    let (_, _, c) = env.all(&deps);
    assert_eq!(fake.calls(), 2, "rule 1 of §7.2 settles it: no judge");
    assert_eq!(
        (
            c["superseded"].as_u64(),
            c["judged"].as_u64(),
            c["disputed"].as_u64()
        ),
        (Some(1), Some(0), Some(0)),
        "{c}"
    );
    assert_eq!(
        env.facts(),
        vec![
            "user lives_in Zürich [superseded]",
            "user lives_in Winterthur [active]"
        ]
    );
    let g = env
        .objects("SELECT * FROM facts WHERE object_text = 'Zürich'", &[])
        .pop()
        .unwrap();
    let f = env
        .objects("SELECT * FROM facts WHERE object_text = 'Winterthur'", &[])
        .pop()
        .unwrap();
    let day = |ms: i64| ms.div_euclid(DAY) * DAY;
    assert_eq!(
        day(g["recorded_at"].as_i64().unwrap()),
        facts_common::ms("2025-08-02")
    );
    assert_eq!(
        day(f["recorded_at"].as_i64().unwrap()),
        facts_common::ms("2026-10-14")
    );
    assert_eq!(
        g["valid_to"],
        facts_common::ms("2026-09-01"),
        "g.valid_to = f.valid_from"
    );
    assert_eq!(g["superseded_by"], f["id"]);
    assert_eq!(g["superseded_at"], f["recorded_at"]);
    assert_eq!(
        (f["valid_from"].as_i64(), f["valid_from_precision"].as_str()),
        (Some(facts_common::ms("2026-09-01")), Some("month"))
    );
    assert_eq!(
        g["valid_from"],
        Value::Null,
        "unknown: since at least the first evidence"
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM links WHERE rel = 'supersedes' AND from_id = ?1 AND to_id = ?2",
            &[&f["id"].as_str().unwrap(), &g["id"].as_str().unwrap()]
        ),
        1
    );
    assert_eq!(env.num("SELECT count(*) FROM inbox_items", &[]), 0);
    // the query of §7.1
    let w = env.db.writer();
    let objects = |d: i64, k: i64| -> Vec<String> {
        store::as_of(&w, d, k)
            .unwrap()
            .into_iter()
            .map(|f| f.object_text)
            .collect()
    };
    let june = facts_common::ms("2026-06-01");
    assert_eq!(objects(june, june), vec!["Zürich"], "as of 2026-06-01");
    assert_eq!(
        objects(env.now(), env.now()),
        vec!["Winterthur"],
        "standard recall: d = k = now"
    );
    assert_eq!(
        objects(facts_common::ms("2026-09-15"), env.now()),
        vec!["Winterthur"],
        "mid-September, as known today"
    );
    assert!(
        objects(
            facts_common::ms("2025-01-01"),
            facts_common::ms("2025-01-01")
        )
        .is_empty(),
        "before anything was known"
    );
}

#[test]
fn contradictions_without_a_model_go_to_the_inbox_and_the_persons_word_stands() {
    let env = bare();
    let conv = env.talk(
        "work",
        None,
        "2026-11-10T09:00:00Z",
        &[
            ("user", "ich arbeite bei Nordwind"),
            ("user", "ich arbeite bei Südlicht"),
            ("user", "ab jetzt bin ich bei Ostkap"),
            ("other", "sie ist doch bei Westhafen"),
            ("user", "privat nutze ich Blender"),
            ("user", "und auch Houdini"),
        ],
        false,
    );
    let r = env.records(&conv);
    let run = test_run(&env);
    let c1 = fact_candidate(
        &env, &run, &conv, &r[0], "works_at", "Nordwind", "none", "user",
    );
    let c2 = fact_candidate(
        &env,
        &run,
        &conv,
        &r[1],
        "works_at",
        "Südlicht",
        "none",
        "user",
    );
    // not functional: two tools are no conflict
    fact_candidate(&env, &run, &conv, &r[4], "uses", "Blender", "none", "user");
    fact_candidate(&env, &run, &conv, &r[5], "uses", "Houdini", "none", "user");
    let st = env.reconcile(&no_ai());
    assert_eq!(
        (st["created"].as_u64(), st["disputed"].as_u64()),
        (Some(4), Some(1)),
        "{st}"
    );
    assert_eq!(
        env.facts(),
        vec![
            "user works_at Nordwind [disputed]",
            "user works_at Südlicht [disputed]",
            "user uses Blender [active]",
            "user uses Houdini [active]",
        ],
        "the newer one does not win by itself (§2.2)"
    );
    let (old, new) = (fact_of(&env, &c1), fact_of(&env, &c2));
    let (old_id, new_id) = (
        old["id"].as_str().unwrap().to_string(),
        new["id"].as_str().unwrap().to_string(),
    );
    let card = env.objects("SELECT * FROM inbox_items", &[]).pop().unwrap();
    assert_eq!(
        (card["kind"].as_str(), card["object_id"].as_str()),
        (Some("conflict"), Some(new_id.as_str()))
    );
    let payload: Value = serde_json::from_str(card["payload_json"].as_str().unwrap()).unwrap();
    assert_eq!(payload["question"], "Which is true now?");
    assert_eq!(
        payload["buttons"],
        json!(["New is right", "Old is still right", "Both true", "Neither"])
    );
    assert_eq!(
        (
            payload["old"]["object"].as_str(),
            payload["new"]["object"].as_str()
        ),
        (Some("Nordwind"), Some("Südlicht"))
    );
    assert_eq!(
        payload["new"]["quotes"][0]["quote"],
        "ich arbeite bei Südlicht"
    );

    // the person: the new one is right
    {
        let w = env.db.writer();
        reconcile::resolve_conflict(&w, &new_id, &old_id, Choice::NewIsRight, env.now()).unwrap();
    }
    assert_eq!(
        env.facts()[..2],
        [
            "user works_at Nordwind [superseded]",
            "user works_at Südlicht [active]"
        ]
    );
    assert_eq!(fact_of(&env, &c2)["created_by"], "user");
    assert_eq!(
        env.num(
            "SELECT count(*) FROM human_overrides WHERE object_type = 'fact'",
            &[]
        ),
        2
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE status = 'open'",
            &[]
        ),
        0
    );

    // a later reading with the clearest cue there is does not overturn what the person set
    let c3 = fact_candidate(
        &env, &run, &conv, &r[2], "works_at", "Ostkap", "now", "user",
    );
    // and a quote of someone else never replaces the person's own statement
    let c4 = fact_candidate(
        &env,
        &run,
        &conv,
        &r[3],
        "works_at",
        "Westhafen",
        "switched",
        "quoted",
    );
    let st = env.reconcile(&no_ai());
    assert_eq!(
        (
            st["created"].as_u64(),
            st["disputed"].as_u64(),
            st["superseded"].as_u64()
        ),
        (Some(2), Some(2), Some(0)),
        "{st}"
    );
    let kept = fact_of(&env, &c2);
    assert_eq!(
        (
            kept["status"].as_str(),
            kept["created_by"].as_str(),
            kept["valid_to"].clone()
        ),
        (Some("active"), Some("user"), Value::Null)
    );
    assert_eq!(fact_of(&env, &c3)["status"], "disputed");
    let quoted = fact_of(&env, &c4);
    assert_eq!(
        (quoted["status"].as_str(), quoted["asserted_by"].as_str()),
        (Some("disputed"), Some("document"))
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM inbox_items WHERE status = 'open'",
            &[]
        ),
        1,
        "one question: about Ostkap"
    );

    // "old is still right": the new one is ignored for good — the same reading does not bring it back
    let ostkap = fact_of(&env, &c3)["id"].as_str().unwrap().to_string();
    {
        let w = env.db.writer();
        reconcile::resolve_conflict(&w, &ostkap, &new_id, Choice::OldIsStillRight, env.now())
            .unwrap();
    }
    assert_eq!(fact_of(&env, &c3)["status"], "retracted");
    let c5 = fact_candidate(
        &env, &run, &conv, &r[2], "works_at", "Ostkap", "now", "user",
    );
    let st = env.reconcile(&no_ai());
    assert_eq!(
        (st["dropped"].as_u64(), st["created"].as_u64()),
        (Some(1), Some(0)),
        "{st}"
    );
    assert_eq!(
        env.text("SELECT outcome FROM fact_candidates WHERE id = ?1", &[&c5]),
        "retracted_before"
    );
    assert_eq!(fact_of(&env, &c2)["status"], "active");
}

#[test]
fn the_judge_of_7_3_decides_what_no_rule_settles() {
    let env = bare();
    let conv = env.talk(
        "places",
        None,
        "2026-11-12T09:00:00Z",
        &[
            ("user", "mein büro ist in Basel"),
            ("user", "das büro ist in Luzern"),
            ("user", "und eins in Bern"),
            ("user", "und Chur"),
            ("user", "ich wohne in Aarau"),
            ("assistant", "Du wohnst also in Olten?"),
            ("user", "oder war es Thun"),
        ],
        false,
    );
    env.open_space(&conv, "Business", "all");
    let r = env.records(&conv);
    let run = test_run(&env);
    let (fake, _account) = env.api();
    let ai = env.ai(&fake);
    let deps = Deps {
        tokens: &Words,
        ai: Some(&ai),
        embedder: None,
    };
    let judgement = |relation: &str, confidence: f64, date: Value| {
        json!({"judgements": [{"pair": "p1", "relation": relation, "confidence": confidence, "valid_switch_date": date, "reason": "As the quotes say."}]}).to_string()
    };
    let basel = fact_candidate(
        &env,
        &run,
        &conv,
        &r[0],
        "located_in",
        "Basel",
        "none",
        "user",
    );
    let luzern = fact_candidate(
        &env,
        &run,
        &conv,
        &r[1],
        "located_in",
        "Luzern",
        "none",
        "user",
    );
    fake.push_text(
        &judgement("newer_replaces_older", 0.9, json!("2026-11-10")),
        300,
        60,
    );
    let st = env.reconcile(&deps);
    assert_eq!(
        (
            fake.calls(),
            st["judged"].as_u64(),
            st["superseded"].as_u64()
        ),
        (1, Some(1), Some(1)),
        "{st}"
    );
    let sent = fake.seen_text();
    assert!(sent.contains("pair: p1\nOLD: user located_in Basel\nOLD evidence (2026-11-12, user): mein büro ist in Basel\nNEW: user located_in Luzern\nNEW evidence (2026-11-12, user): das büro ist in Luzern"), "{sent}");
    assert!(sent.contains("TASK: You see pairs of facts about the user's world."));
    let (g, f) = (fact_of(&env, &basel), fact_of(&env, &luzern));
    assert_eq!(
        (
            g["status"].as_str(),
            g["valid_to"].as_i64(),
            g["superseded_by"].as_str()
        ),
        (
            Some("superseded"),
            Some(facts_common::ms("2026-11-10")),
            f["id"].as_str()
        )
    );
    assert_eq!(
        f["valid_from"],
        facts_common::ms("2026-11-10"),
        "the switch date the judge read from the evidence"
    );
    let judged = env.run(f["run_id"].as_str().unwrap());
    assert_eq!(
        (
            judged["mode"].as_str(),
            judged["prompt_version"].as_str(),
            judged["schema_version"].as_str()
        ),
        (
            Some("api"),
            Some("contradiction.v1"),
            Some("contradiction.v1")
        )
    );
    assert_eq!(
        env.run(g["run_id"].as_str().unwrap())["mode"],
        "no_ai",
        "the first fact needed no judge"
    );

    // both true at the same time: the predicate is multi-valued for this subject from now on
    let bern = fact_candidate(
        &env,
        &run,
        &conv,
        &r[2],
        "located_in",
        "Bern",
        "none",
        "user",
    );
    fake.push_text(
        &judgement("both_true_same_time", 0.85, Value::Null),
        300,
        60,
    );
    env.reconcile(&deps);
    assert_eq!(
        (
            fact_of(&env, &bern)["status"].as_str(),
            fact_of(&env, &luzern)["status"].as_str()
        ),
        (Some("active"), Some("active"))
    );
    assert_eq!(
        env.num(
            "SELECT multi_valued FROM predicate_overrides WHERE predicate = 'located_in'",
            &[]
        ),
        1
    );
    let chur = fact_candidate(
        &env,
        &run,
        &conv,
        &r[3],
        "located_in",
        "Chur",
        "none",
        "user",
    );
    env.reconcile(&deps);
    assert_eq!(
        (fake.calls(), fact_of(&env, &chur)["status"].as_str()),
        (2, Some("active")),
        "no further question"
    );

    // the newer one is wrong (an assistant's guess): stored, but retracted
    let aarau = fact_candidate(
        &env, &run, &conv, &r[4], "lives_in", "Aarau", "none", "user",
    );
    let olten = fact_candidate(
        &env,
        &run,
        &conv,
        &r[5],
        "lives_in",
        "Olten",
        "none",
        "assistant",
    );
    fake.push_text(
        &judgement("older_still_true_newer_wrong", 0.9, Value::Null),
        300,
        60,
    );
    let st = env.reconcile(&deps);
    assert_eq!(st["retracted"], 1, "{st}");
    let wrong = fact_of(&env, &olten);
    assert_eq!(wrong["status"], "retracted");
    assert!(wrong["invalidated_at"].as_i64().is_some());
    assert_eq!(fact_of(&env, &aarau)["status"], "active");

    // unclear: both disputed, the person is asked
    let thun = fact_candidate(&env, &run, &conv, &r[6], "lives_in", "Thun", "none", "user");
    fake.push_text(&judgement("conflict_unclear", 0.5, Value::Null), 300, 60);
    env.reconcile(&deps);
    assert_eq!(
        (
            fact_of(&env, &thun)["status"].as_str(),
            fact_of(&env, &aarau)["status"].as_str()
        ),
        (Some("disputed"), Some("disputed"))
    );
    let card: Value = serde_json::from_str(&env.text(
        "SELECT payload_json FROM inbox_items WHERE kind = 'conflict' AND status = 'open'",
        &[],
    ))
    .unwrap();
    assert_eq!(
        (card["question"].as_str(), card["reason"].as_str()),
        (Some("Which is true now?"), Some("As the quotes say."))
    );

    // an answer that stays invalid: the No-AI way of the step (both disputed, Inbox), nothing lost
    let fourth = fact_candidate(
        &env,
        &run,
        &conv,
        &r[6],
        "has_status",
        "active",
        "none",
        "user",
    );
    let fifth = fact_candidate(
        &env,
        &run,
        &conv,
        &r[6],
        "has_status",
        "paused",
        "none",
        "user",
    );
    for _ in 0..4 {
        fake.push_text("{\"judgements\": [{\"pair\": \"p7\"}]}", 100, 10);
    }
    let st = env.reconcile(&deps);
    assert_eq!(
        (st["fallbacks"].as_u64(), st["disputed"].as_u64()),
        (Some(1), Some(1)),
        "{st}"
    );
    assert_eq!(
        (
            fact_of(&env, &fourth)["status"].as_str(),
            fact_of(&env, &fifth)["status"].as_str()
        ),
        (Some("disputed"), Some("disputed"))
    );
    assert_eq!(
        env.run(fact_of(&env, &fifth)["run_id"].as_str().unwrap())["mode"],
        "no_ai"
    );
}

#[test]
fn a_paused_job_stops_and_continues_and_every_run_has_its_row() {
    let env = bare();
    for (i, name) in ["one", "two", "three"].into_iter().enumerate() {
        env.talk(
            name,
            None,
            &format!("2026-11-0{}T09:00:00Z", i + 2),
            &[("user", "import numpy as np")],
            false,
        );
    }
    let job = env.queue("extract_conv", &json!({}));
    env.db
        .writer()
        .execute("UPDATE jobs SET status = 'paused' WHERE id = ?1", [&job])
        .unwrap();
    let st = cortex_core::facts::run_extract_job(&env.db, &env.clock, &job, &no_ai()).unwrap();
    assert_eq!(
        (st["stopped"].as_bool(), st["conversations"].as_u64()),
        (Some(true), Some(0))
    );
    assert_eq!(env.run(st["run_id"].as_str().unwrap())["status"], "partial");
    assert_eq!(
        env.text("SELECT status FROM jobs WHERE id = ?1", &[&job]),
        "paused"
    );
    env.db
        .writer()
        .execute("UPDATE jobs SET status = 'running' WHERE id = ?1", [&job])
        .unwrap();
    let st = cortex_core::facts::run_extract_job(&env.db, &env.clock, &job, &no_ai()).unwrap();
    assert_eq!(
        (st["stopped"].as_bool(), st["conversations"].as_u64()),
        (Some(false), Some(3))
    );
    let row = env
        .objects(
            "SELECT status, progress, checkpoint FROM jobs WHERE id = ?1",
            &[&job],
        )
        .pop()
        .unwrap();
    assert_eq!(
        (row["status"].as_str(), row["progress"].as_f64()),
        (Some("done"), Some(1.0))
    );
    assert!(row["checkpoint"].as_str().unwrap().contains("\"done\":3"));
    // the same for the two jobs behind it
    for kind in ["resolve_entities", "reconcile_facts"] {
        let job = env.queue(kind, &json!({}));
        env.db
            .writer()
            .execute("UPDATE jobs SET status = 'paused' WHERE id = ?1", [&job])
            .unwrap();
        let run = |job: &str| {
            if kind == "resolve_entities" {
                cortex_core::facts::run_resolve_job(&env.db, &env.clock, job, &no_ai()).unwrap()
            } else {
                cortex_core::facts::run_reconcile_job(&env.db, &env.clock, job, &no_ai()).unwrap()
            }
        };
        let st = run(&job);
        assert_eq!(
            (st["stopped"].as_bool(), st["candidates"].as_u64()),
            (Some(true), Some(0)),
            "{kind}"
        );
        env.db
            .writer()
            .execute("UPDATE jobs SET status = 'running' WHERE id = ?1", [&job])
            .unwrap();
        let st = run(&job);
        assert_eq!(st["stopped"], false);
        assert!(st["candidates"].as_u64().unwrap() >= 3, "{kind}: {st}");
        assert_eq!(
            env.text("SELECT status FROM jobs WHERE id = ?1", &[&job]),
            "done"
        );
    }
    // three conversations said the same: one entity, one fact, three places
    assert_eq!(env.facts(), vec!["user uses numpy [active]"]);
    assert_eq!(entity(&env, "numpy")["mention_count"], 3);
    assert_eq!(
        env.num(
            "SELECT count(*) FROM provenance WHERE object_type = 'fact'",
            &[]
        ),
        3
    );
    // every run of the step is closed, and every derived row names one
    assert_eq!(
        env.num(
            "SELECT count(*) FROM derivation_runs WHERE status = 'running'",
            &[]
        ),
        0
    );
    assert_eq!(
        env.num("SELECT count(*) FROM facts WHERE run_id IS NULL", &[]),
        0
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM entities WHERE run_id IS NULL AND is_self = 0",
            &[]
        ),
        0
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM entity_candidates WHERE run_id IS NULL OR resolve_run_id IS NULL",
            &[]
        ),
        0
    );
    assert_eq!(
        env.num(
            "SELECT count(*) FROM fact_candidates WHERE run_id IS NULL OR reconcile_run_id IS NULL",
            &[]
        ),
        0
    );
}
