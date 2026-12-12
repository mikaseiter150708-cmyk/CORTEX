//! The gold set of 05 §20.4 for facts: invented conversations with the facts that should be learned
//! from them.
//!
//! - `demo/gold/facts/cases.jsonl` — `F01`–`F06`, one case per line: `{"id", "lang", "project"?,
//!   "records": [{"h", "speaker", "t", "text", "conv"?}], "expected": {"facts": [{"subject",
//!   "predicate", "object", "negated"?, "status"?, "valid_from"?, "valid_to"?}]}, "no_ai": {"facts":
//!   […], "note"}, "fake_llm": {"extract": [<one answer per conversation>]}}`.
//! - `demo/gold/facts/spec_cases.jsonl` — for the cases of the spec that expect facts (`G05`, `G06`,
//!   `G07`, `G11`; records and expectations stay in `demo/gold/G*.jsonl`): the subject of each
//!   expected fact and the scripted answers.
//!
//! `expected` is the truth for every mode; `no_ai` says what the path without a model can reach.
//! `fake_llm` holds the answers the scripted provider gives — written by hand, no model was ever
//! asked; the model test therefore checks the way through the pipeline (windows, handles, quote
//! check, §5.5, resolution, §7.2), not the judgement of a model.
//!
//! Metric (§20.4): an expected and an extracted fact pair when subject and predicate are equal and
//! the cosine of their objects is ≥ 0.85. Targets of phase 3 in API mode: precision ≥ 0.80, recall
//! ≥ 0.70.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "tests"
)]

mod facts_common;

use cortex_core::embed::{cosine, Embedder, FakeEmbedder};
use cortex_core::facts::Deps;
use facts_common::*;
use serde_json::{json, Value};
use std::path::Path;

fn lines(file: &str) -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../demo/gold")
        .join(file);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect()
}

/// Every case in one shape: the own ones as they are, the spec's with subjects and answers added.
fn cases() -> Vec<Value> {
    let mut out = lines("facts/cases.jsonl");
    for extra in lines("facts/spec_cases.jsonl") {
        let id = extra["id"].as_str().unwrap();
        let mut case = lines(&format!("{id}.jsonl")).pop().unwrap();
        let subjects = extra["subjects"].as_array().unwrap();
        let facts = case["expected"]["facts"].as_array_mut().unwrap();
        assert_eq!(
            facts.len(),
            subjects.len(),
            "{id}: one subject per expected fact"
        );
        for (f, s) in facts.iter_mut().zip(subjects) {
            f["subject"] = s.clone();
        }
        case["no_ai"] = extra["no_ai"].clone();
        case["fake_llm"]["extract"] = extra["fake_llm"]["extract"].clone();
        out.push(case);
    }
    out
}

fn month(ms: &Value) -> Option<String> {
    let t = jiff::Timestamp::from_millisecond(ms.as_i64()?).ok()?;
    Some(t.strftime("%Y-%m").to_string())
}

/// Run one case through J2 → J3 → J4 on a fresh record; the facts it left, as JSON objects in the
/// shape of an expectation.
fn run(case: &Value, with_model: bool) -> Vec<Value> {
    let env = bare_at("2025-08-01");
    let id = case["id"].as_str().unwrap();
    let records = case["records"].as_array().unwrap();
    let mut convs: Vec<&str> = Vec::new();
    for r in records {
        let c = r["conv"].as_str().unwrap_or("a");
        if !convs.contains(&c) {
            convs.push(c);
        }
    }
    let cwd = case["project"]
        .as_str()
        .map(|p| format!("/Users/lena/code/{p}"));
    let (fake, _account) = env.api();
    for conv in &convs {
        let mine: Vec<&Value> = records
            .iter()
            .filter(|r| r["conv"].as_str().unwrap_or("a") == *conv)
            .collect();
        let rows: Vec<(String, String)> = mine
            .iter()
            .map(|r| {
                let who = match r["speaker"].as_str().unwrap() {
                    "machine" => "out",
                    other => other,
                };
                (who.to_string(), r["text"].as_str().unwrap().to_string())
            })
            .collect();
        let times: Vec<i64> = mine.iter().map(|r| ms(r["t"].as_str().unwrap())).collect();
        let conv_id = env.talk_at(
            &format!("{id}-{conv}"),
            cwd.as_deref(),
            0,
            &rows,
            &times,
            false,
        );
        if with_model {
            env.open_space(&conv_id, "Gold", "all");
        }
    }
    if with_model {
        let answers = case["fake_llm"]["extract"].as_array().unwrap();
        assert_eq!(
            answers.len(),
            convs.len(),
            "{id}: one answer per conversation"
        );
        for a in answers {
            fake.push_text(&a.to_string(), 500, 200);
        }
        let ai = env.ai(&fake);
        let deps = Deps {
            tokens: &Words,
            ai: Some(&ai),
            embedder: None,
        };
        let (a, _, _) = env.all(&deps);
        assert_eq!(
            a["fallbacks"], 0,
            "{id}: every scripted answer is valid: {a}"
        );
        assert_eq!(
            fake.calls(),
            convs.len(),
            "{id}: one call per conversation, no judge, no confirmation"
        );
    } else {
        env.all(&Deps::no_ai(&Words));
        assert_eq!(fake.calls(), 0);
    }
    env.objects(
        "SELECT CASE WHEN e.is_self = 1 THEN 'user' ELSE e.name END AS subject, f.predicate, f.object_text, f.negated, \
                f.status, f.valid_from, f.valid_to \
           FROM facts f JOIN entities e ON e.id = f.subject_entity_id WHERE f.status <> 'retracted' \
          ORDER BY f.recorded_at, f.created_at, f.id",
        &[],
    )
    .into_iter()
    .map(|f| {
        json!({"subject": f["subject"], "predicate": f["predicate"], "object": f["object_text"],
               "negated": f["negated"] == 1, "status": f["status"],
               "valid_from": month(&f["valid_from"]), "valid_to": month(&f["valid_to"])})
    })
    .collect()
}

#[derive(Default, Debug)]
struct Score {
    expected: usize,
    extracted: usize,
    paired: usize,
    fields_right: usize,
    misses: Vec<String>,
    extras: Vec<String>,
    wrong_fields: Vec<String>,
}

impl Score {
    fn precision(&self) -> f64 {
        if self.extracted == 0 {
            1.0
        } else {
            self.paired as f64 / self.extracted as f64
        }
    }
    fn recall(&self) -> f64 {
        if self.expected == 0 {
            1.0
        } else {
            self.paired as f64 / self.expected as f64
        }
    }
    fn fields(&self) -> f64 {
        if self.paired == 0 {
            1.0
        } else {
            self.fields_right as f64 / self.paired as f64
        }
    }
}

fn close(embedder: &FakeEmbedder, a: &str, b: &str) -> bool {
    if a.to_lowercase() == b.to_lowercase() {
        return true;
    }
    let v = embedder
        .embed(&[a.to_lowercase(), b.to_lowercase()])
        .unwrap();
    cosine(&v[0], &v[1]) >= 0.85
}

/// Pair what was expected with what was extracted (§20.4) and add it to the score.
fn compare(
    score: &mut Score,
    id: &str,
    expected: &[Value],
    got: &[Value],
    embedder: &FakeEmbedder,
) {
    let mut free: Vec<&Value> = got.iter().collect();
    score.expected += expected.len();
    score.extracted += got.len();
    for e in expected {
        let hit = free.iter().position(|g| {
            g["subject"].as_str().unwrap().to_lowercase()
                == e["subject"].as_str().unwrap().to_lowercase()
                && g["predicate"] == e["predicate"]
                && g["negated"].as_bool() == Some(e["negated"].as_bool().unwrap_or(false))
                && close(
                    embedder,
                    g["object"].as_str().unwrap(),
                    e["object"].as_str().unwrap(),
                )
        });
        let Some(at) = hit else {
            score.misses.push(format!(
                "{id}: {} {} {}",
                e["subject"], e["predicate"], e["object"]
            ));
            continue;
        };
        let g = free.remove(at);
        score.paired += 1;
        let right = ["status", "valid_from", "valid_to"]
            .iter()
            .all(|k| e.get(*k).is_none_or(|want| want == &g[*k]));
        if right {
            score.fields_right += 1;
        } else {
            score
                .wrong_fields
                .push(format!("{id}: expected {e}, got {g}"));
        }
    }
    for g in free {
        score.extras.push(format!(
            "{id}: {} {} {}",
            g["subject"], g["predicate"], g["object"]
        ));
    }
}

#[test]
fn model_path_reaches_the_targets_of_20_4_on_the_gold_set() {
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let mut score = Score::default();
    let all = cases();
    assert_eq!(
        all.len(),
        10,
        "F01–F06 and the four cases of the spec that expect facts"
    );
    for case in &all {
        let id = case["id"].as_str().unwrap();
        let got = run(case, true);
        compare(
            &mut score,
            id,
            case["expected"]["facts"].as_array().unwrap(),
            &got,
            &embedder,
        );
    }
    println!(
        "facts gold, model path (scripted answers): expected {} extracted {} paired {} — precision {:.2}, recall {:.2}, fields {:.2}\n  misses: {:?}\n  extras: {:?}\n  wrong fields: {:?}",
        score.expected, score.extracted, score.paired, score.precision(), score.recall(), score.fields(), score.misses, score.extras, score.wrong_fields
    );
    assert_eq!(score.expected, 20);
    assert!(
        score.precision() >= 0.80,
        "precision {:.2} below the target 0.80",
        score.precision()
    );
    assert!(
        score.recall() >= 0.70,
        "recall {:.2} below the target 0.70",
        score.recall()
    );
    // the only miss is one the text cannot give a model: the folder of the project
    assert_eq!(
        score.misses,
        vec!["F02: \"harbor-app\" \"located_in\" \"/Users/lena/code/harbor-app\""]
    );
    assert!(score.extras.is_empty(), "{:?}", score.extras);
    assert!(
        score.wrong_fields.is_empty(),
        "status and dates: {:?}",
        score.wrong_fields
    );
}

#[test]
fn without_a_model_only_the_rule_facts_are_reached_and_nothing_false_is_stored() {
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let (mut truth, mut reachable) = (Score::default(), Score::default());
    for case in &cases() {
        let id = case["id"].as_str().unwrap();
        let got = run(case, false);
        compare(
            &mut truth,
            id,
            case["expected"]["facts"].as_array().unwrap(),
            &got,
            &embedder,
        );
        compare(
            &mut reachable,
            id,
            case["no_ai"]["facts"].as_array().unwrap(),
            &got,
            &embedder,
        );
    }
    println!(
        "facts gold, No AI: expected {} extracted {} paired {} — precision {:.2}, recall {:.2} (against what rules can reach: precision {:.2}, recall {:.2})\n  extras: {:?}",
        truth.expected, truth.extracted, truth.paired, truth.precision(), truth.recall(), reachable.precision(), reachable.recall(), truth.extras
    );
    // §2.2: no facts except the rule facts — so nothing false, and nothing that was said in prose
    assert!(
        truth.extras.is_empty(),
        "a fact nobody stated: {:?}",
        truth.extras
    );
    assert_eq!(
        (truth.paired, truth.expected),
        (5, 20),
        "the five rule facts of F02"
    );
    assert_eq!(
        (reachable.paired, reachable.expected, reachable.extracted),
        (5, 5, 5)
    );
    assert_eq!(reachable.wrong_fields, Vec::<String>::new());
}
