//! The gold set of 05 §20.4 for lessons: invented conversations in `demo/gold/*.jsonl` with what
//! should be learned from them.
//!
//! - `G01`–`G12`: the twelve cases of the spec ("Tests & Abnahme").
//! - `L01`–`L07`: corrections that must become lessons.
//! - `N01`–`N10`: look-alikes that must not.
//! - `R01`, `R02`: repeated corrections that must end as one lesson.
//!
//! One line per case: `{"id", "lang", "project"?, "space"?, "records": [{"h", "speaker", "t", "text",
//! "tool"?, "conv"?}], "expected": {"lessons": […], "facts": […], …}, "moments"?, "no_ai"?,
//! "fake_llm": {"detect": […], "merge": […]}}`. `expected` is the truth for every mode. `no_ai` says
//! what the path without a model makes of the case where that differs (with the reason). `fake_llm`
//! holds the answers the scripted provider gives in the model test — written by hand, no model was
//! ever asked; that test therefore checks the way through the pipeline (windows, handles, quote
//! check, merging, severity), not the judgement of a model.
//!
//! Two tests: the No-AI path is measured and reported (precision, recall, false positives); the model
//! path asserts the values of test case 24. The set was written next to the rules it tests — it is a
//! regression set, not an independent measurement.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "tests"
)]

mod lessons_common;

use cortex_core::embed::{cosine, FakeEmbedder};
use lessons_common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// The cases of the spec that must give no lesson (test case 24).
const SPEC_NEGATIVES: [&str; 6] = ["G03", "G05", "G07", "G10", "G11", "G12"];

fn cases() -> Vec<Value> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/gold");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        for line in std::fs::read_to_string(&f)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            let case =
                serde_json::from_str::<Value>(line).map_err(|e| format!("{}: {e}", f.display()));
            out.push(case.unwrap());
        }
    }
    out
}

fn ms(t: &str) -> i64 {
    t.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// Store the conversations of a case as an import; returns their ids in the order of the file.
fn import(env: &Env, case: &Value) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    let mut by_conv: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for r in case["records"].as_array().unwrap() {
        let conv = r["conv"].as_str().unwrap_or("a").to_string();
        if !order.contains(&conv) {
            order.push(conv.clone());
        }
        by_conv.entry(conv).or_default().push(r);
    }
    let cwd = case["project"]
        .as_str()
        .map(|p| format!("/Users/lena/code/{p}"));
    let mut ids = Vec::new();
    for conv in order {
        let records = &by_conv[&conv];
        let rows: Vec<(String, String)> = records
            .iter()
            .map(|r| {
                let who = match (r["speaker"].as_str().unwrap(), r["tool"].as_str()) {
                    ("machine", Some(tool)) => format!("tool:{tool}"),
                    ("machine", None) => "out".to_string(),
                    (other, _) => other.to_string(),
                };
                (who, r["text"].as_str().unwrap().to_string())
            })
            .collect();
        let times: Vec<i64> = records
            .iter()
            .map(|r| ms(r["t"].as_str().unwrap()))
            .collect();
        // an import: sealed after the fact, and the conversation is at rest
        let after = times.iter().max().unwrap() + 15 * 60_000;
        env.clock.set(env.now().max(after));
        let name = format!("{}-{conv}", case["id"].as_str().unwrap());
        ids.push(env.talk_at(&name, cwd.as_deref(), &rows, &|i| times[i], false));
    }
    ids
}

fn active(env: &Env) -> Vec<Value> {
    env.objects(
        "SELECT * FROM lessons WHERE status = 'active' ORDER BY created_at, id",
        &[],
    )
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

#[derive(Default, Debug)]
struct Tally {
    expected: usize,
    produced: usize,
    paired: usize,
    paired_strict: usize,
    severity_ok: usize,
    scope_ok: usize,
    false_pos_cases: Vec<String>,
    missed: Vec<String>,
    extra: Vec<String>,
}

impl Tally {
    fn precision(&self, paired: usize) -> f64 {
        if self.produced == 0 {
            1.0
        } else {
            paired as f64 / self.produced as f64
        }
    }
    fn recall(&self, paired: usize) -> f64 {
        paired as f64 / self.expected.max(1) as f64
    }
}

/// The scores of the signal stage the spec gives (test case 25), read from the stored moments.
fn check_scores(env: &Env, case: &Value) {
    let id = case["id"].as_str().unwrap();
    let wanted: Vec<f64> = case["moments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["score"].as_f64())
        .collect();
    if wanted.is_empty() {
        return;
    }
    let got: Vec<f64> = env
        .rows("SELECT score FROM correction_moments ORDER BY created_at, id")
        .iter()
        .map(|r| r[0].as_f64().unwrap())
        .collect();
    assert_eq!(got.len(), wanted.len(), "{id}: moments");
    for (g, w) in got.iter().zip(&wanted) {
        assert!((g - w).abs() <= 0.001, "{id}: score {g}, expected {w}");
    }
}

#[test]
fn no_ai_path_precision_and_recall_on_the_gold_set() {
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let mut tally = Tally::default();
    let mut lines = Vec::new();
    for case in cases() {
        let id = case["id"].as_str().unwrap().to_string();
        let env = bare();
        import(&env, &case);
        let (detected, merged) = env.both(&env.deps(None, Some(&embedder)));
        assert!(detected["waiting_budget"].is_null() && merged["waiting_budget"].is_null());
        check_scores(&env, &case);
        let produced = active(&env);
        let expected = case["expected"]["lessons"].as_array().unwrap();
        // what this path is known to make of the case: exact rules, so a change is noticed
        let known = case["no_ai"]["lessons"].as_array().unwrap_or(expected);
        assert_eq!(
            produced.len(),
            known.len(),
            "{id}: lessons without a model: {produced:#?}"
        );
        for (p, k) in produced.iter().zip(known) {
            assert_eq!(p["kind"], k["polarity"], "{id}");
            if case["no_ai"].is_object() {
                assert_eq!(p["rule"], k["rule"], "{id}");
                if let Some(n) = k["times_corrected"].as_i64() {
                    assert_eq!(p["times_corrected"], n, "{id}");
                }
                if let Some(s) = k["severity"].as_str() {
                    assert_eq!(p["severity"], s, "{id}");
                }
            }
            // every template lesson shows that it is raw, and has its evidence

            assert_eq!(
                (p["created_by"].as_str(), p["reviewed"].as_i64()),
                (Some("rules"), Some(0)),
                "{id}"
            );
            assert!(
                env.evidence(p["id"].as_str().unwrap())
                    .iter()
                    .any(|(who, quote)| who == "user" && !quote.is_empty()),
                "{id}: no words of the person as evidence"
            );
        }
        // no single template reading is surer than 0.4 (§8.7)
        assert!(
            env.rows("SELECT c FROM lesson_candidates")
                .iter()
                .all(|r| r[0].as_f64().unwrap() <= 0.4 + 1e-6),
            "{id}"
        );
        // pairing by case and polarity; "strict" also wants the expected key words in the rule
        let mut free: Vec<&Value> = produced.iter().collect();
        let mut paired = 0;
        let mut strict = 0;
        for e in expected {
            let at = free.iter().position(|p| {
                p["kind"] == e["polarity"]
                    && texts(&e["keywords"]).iter().all(|k| {
                        p["rule"]
                            .as_str()
                            .unwrap()
                            .to_lowercase()
                            .contains(&k.to_lowercase())
                    })
            });
            let at_any = at.or_else(|| free.iter().position(|p| p["kind"] == e["polarity"]));
            match at_any {
                Some(i) => {
                    paired += 1;
                    strict += usize::from(at.is_some());
                    free.remove(i);
                }
                None => tally.missed.push(id.clone()),
            }
        }
        if !free.is_empty() {
            tally.extra.push(format!("{id} ({})", free.len()));
        }
        if expected.is_empty() && !produced.is_empty() {
            tally.false_pos_cases.push(id.clone());
        }
        tally.expected += expected.len();
        tally.produced += produced.len();
        tally.paired += paired;
        tally.paired_strict += strict;
        lines.push(format!(
            "{id:<4} expected {} · produced {} · paired {paired} · with the key words {strict}",
            expected.len(),
            produced.len()
        ));
    }
    println!(
        "\nNo-AI path on the gold set (pairing by case and polarity; a real embedding model is"
    );
    println!(
        "needed for the spec's pairing by cosine >= 0.80):\n{}",
        lines.join("\n")
    );
    println!(
        "lessons expected {} · produced {} · paired {} (precision {:.3}, recall {:.3})",
        tally.expected,
        tally.produced,
        tally.paired,
        tally.precision(tally.paired),
        tally.recall(tally.paired)
    );
    println!(
        "paired with the expected key words in the rule {} (precision {:.3}, recall {:.3})",
        tally.paired_strict,
        tally.precision(tally.paired_strict),
        tally.recall(tally.paired_strict)
    );
    println!(
        "missed: {:?} · extra: {:?} · false positives in negative cases: {:?}",
        tally.missed, tally.extra, tally.false_pos_cases
    );

    // what the spec demands of every mode: no lesson in its negative cases
    for id in SPEC_NEGATIVES {
        assert!(
            !tally.false_pos_cases.iter().any(|c| c == id),
            "{id} gave a lesson"
        );
    }
    // the spec names no precision or recall for the No-AI path; these are the measured values, kept
    // so that a change of the rules shows up here
    assert_eq!(
        (
            tally.expected,
            tally.produced,
            tally.paired,
            tally.paired_strict
        ),
        (12, 13, 11, 9)
    );
    assert_eq!(
        tally.missed,
        ["L07"],
        "a correction said as a statement needs a model"
    );
    assert_eq!(
        tally.false_pos_cases,
        ["N09"],
        "a fact with 'never' in it looks like a rule"
    );
    assert_eq!(
        tally.extra,
        ["N09 (1)", "R02 (1)"],
        "two wordings of one wish stay two lessons"
    );
}

#[test]
fn model_path_reaches_the_values_of_test_case_24_with_scripted_answers() {
    let embedder = FakeEmbedder::new("fake-e5", 384);
    let mut tally = Tally::default();
    for case in cases() {
        let id = case["id"].as_str().unwrap().to_string();
        let env = bare();
        let (fake, _account) = env.api();
        let convs = import(&env, &case);
        for c in &convs {
            env.open_space(c, case["space"].as_str().unwrap_or("Building"), "all");
        }
        let detect = case["fake_llm"]["detect"].as_array().unwrap();
        let merge = case["fake_llm"]["merge"].as_array().unwrap();
        for answer in detect.iter().chain(merge) {
            fake.push_text(&answer.to_string(), 1_200, 250);
        }
        let ai = env.ai(&fake);
        let (detected, merged) = env.both(&env.deps(Some(&ai), Some(&embedder)));
        assert_eq!(
            fake.calls(),
            detect.len() + merge.len(),
            "{id}: calls to the model"
        );
        assert_eq!(
            (detected["fallbacks"].as_i64(), merged["fallbacks"].as_i64()),
            (Some(0), Some(0)),
            "{id}: {detected} {merged}"
        );
        check_scores(&env, &case);
        if let Some(moments) = case["moments"].as_array() {
            let got =
                env.rows("SELECT status, polarity FROM correction_moments ORDER BY created_at, id");
            let want: Vec<Value> = moments
                .iter()
                .map(|m| json!([m["status"], m["polarity"]]))
                .collect();
            assert_eq!(got, want, "{id}: moments");
        }
        let produced = active(&env);
        let expected = case["expected"]["lessons"].as_array().unwrap();
        // pairing as in §20.4: embedding cosine >= 0.80 on the rule (here: the fake embedder)
        let mut free: Vec<&Value> = produced.iter().collect();
        for e in expected {
            let want = embedder.vector(e["rule"].as_str().unwrap());
            let at = free.iter().position(|p| {
                p["kind"] == e["polarity"]
                    && cosine(&want, &embedder.vector(p["rule"].as_str().unwrap())) >= 0.80
            });
            let Some(i) = at else {
                tally.missed.push(id.clone());
                continue;
            };
            let p = free.remove(i);
            tally.paired += 1;
            tally.severity_ok += usize::from(
                texts(&e["severity"]).contains(&p["severity"].as_str().unwrap().to_string()),
            );
            tally.scope_ok += usize::from(p["scope"] == e["scope"]);
            assert!(
                texts(&e["category"]).contains(&p["category"].as_str().unwrap().to_string()),
                "{id}: category"
            );
            for c in texts(&e["commands"]) {
                assert!(
                    p["triggers"].as_str().unwrap().contains(&c),
                    "{id}: trigger command {c}"
                );
            }
            if let Some(n) = e["times_corrected"].as_i64() {
                assert_eq!(p["times_corrected"], n, "{id}");
            }
            assert_eq!(p["created_by"], "ai", "{id}");
            assert!(
                !env.evidence(p["id"].as_str().unwrap()).is_empty(),
                "{id}: evidence"
            );
        }
        if expected.is_empty() && !produced.is_empty() {
            tally.false_pos_cases.push(id.clone());
        }
        tally.expected += expected.len();
        tally.produced += produced.len();
        // nothing of the originals changed
        env.verify_ok();
    }
    println!(
        "\nModel path with scripted answers: expected {} · produced {} · paired {} (precision {:.3}, recall {:.3}) · \
         severity as expected {} · scope as expected {}",
        tally.expected,
        tally.produced,
        tally.paired,
        tally.precision(tally.paired),
        tally.recall(tally.paired),
        tally.severity_ok,
        tally.scope_ok
    );
    // test case 24 and the targets of §20.4 for the API mode
    assert!(tally.precision(tally.paired) >= 0.85, "{tally:?}");
    assert!(tally.recall(tally.paired) >= 0.80, "{tally:?}");
    assert!(
        tally.severity_ok as f64 / tally.paired as f64 >= 0.70,
        "{tally:?}"
    );
    assert_eq!(
        tally.false_pos_cases,
        Vec::<String>::new(),
        "no lesson in any negative case"
    );
}
