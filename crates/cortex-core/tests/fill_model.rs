//! Canvas "Fill from question" with the person's model (02 §3.3, D-081): the dates still place the
//! cards, the model only names the phases, and a name stands only with a quote from a card of its own
//! phase. Without a model the proposal and the banner say "Laid out by rules".
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "a test"
)]

mod lessons_common;

use cortex_core::canvas::{self, fill};
use cortex_core::llm::call::Llm;
use cortex_core::recall::ask::AskModel;
use lessons_common::*;
use rusqlite::params;
use serde_json::json;

fn notes(env: &Env) -> String {
    let c = env.db.writer();
    let prj = cortex_core::ids::new_id("prj");
    c.execute(
        "INSERT INTO projects(id, name, slug, created_by, created_at) VALUES (?1, 'Fog Atlas', 'fog-atlas', 'user', 0)",
        [&prj],
    )
    .unwrap();
    // two bursts of work, forty days apart
    let titles = [
        (0, "Vector clocks or hybrid logical clocks"),
        (1, "Conflict rules for offline edits"),
        (2, "The device clock drifts on old phones"),
        (40, "Launch checklist for the beta"),
        (41, "Docs: getting started"),
        (42, "Beta feedback round one"),
    ];
    for (k, (d, t)) in titles.iter().enumerate() {
        let id = cortex_core::ids::new_id("note");
        c.execute(
            "INSERT INTO notes(id, title, slug, body_md, origin, project_id, created_at, updated_at, created_by) VALUES (?1, ?2, ?3, ?2, 'human', ?4, ?5, ?5, 'user')",
            params![id, t, format!("n-{k}"), prj, T0 + d * DAY],
        )
        .unwrap();
    }
    prj
}

#[test]
fn the_model_names_the_phases_and_a_name_without_its_quote_is_dropped() {
    let env = bare();
    notes(&env);
    let vault = tempfile::tempdir().unwrap();
    env.set("memory.mode", &json!("local"));
    {
        let w = env.db.writer();
        cortex_core::llm::builtin::ensure_account(&w, 0).unwrap();
    }
    let provider = cortex_core::llm::provider::FakeProvider::local(
        cortex_core::llm::builtin::NAME,
        "qwen-test",
    );
    // phase 1 is backed by a card of phase 1; phase 2 quotes a card of phase 1, so it keeps the rules' name
    provider.push_text(
        &json!({"phases": [
            {"phase": 1, "name": "Clocks and conflicts",
             "evidence": [{"r": "r1", "quote": "Vector clocks or hybrid logical clocks"}]},
            {"phase": 2, "name": "Moon landing",
             "evidence": [{"r": "r2", "quote": "Conflict rules for offline edits"}]}
        ]})
        .to_string(),
        200,
        60,
    );
    let w = env.db.writer();
    let b = canvas::create(&w, vault.path(), "Fog Atlas", "user", T0 + 50 * DAY)
        .unwrap()
        .id;
    let llm = Llm {
        conn: &w,
        clock: &env.clock,
        tok: &Words,
        sleeper: &env.naps,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let route = cortex_core::llm::Route {
        provider: &provider,
        escalate: None,
        local_available: true,
    };
    let p = fill::preview_with(
        &w,
        vault.path(),
        &b,
        "Lay out everything about Fog Atlas by phase",
        None,
        "user",
        T0 + 50 * DAY,
        Some(AskModel { llm: &llm, route }),
        None,
    )
    .unwrap();
    assert_eq!(p.cards.len(), 6);
    let labels: Vec<&str> = p
        .groups
        .iter()
        .map(|g| g["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(
        labels[0].starts_with("Phase 1 · Clocks and conflicts · "),
        "{labels:?}"
    );
    assert!(!labels[1].contains("Moon"), "{labels:?}");
    assert_eq!(p.model["made"]["by"], "model");
    assert_eq!(p.model["made"]["model"], "qwen-test");
    assert_eq!(provider.calls(), 1);
    // kept: the banner names the AI, because a model helped
    let kept = fill::keep(&w, vault.path(), &b, &p.fill_id, None, T0 + 50 * DAY + 1).unwrap();
    assert!(
        kept["text"]
            .as_str()
            .unwrap()
            .starts_with("Your AI laid out 6 cards"),
        "{kept}"
    );

    // without a model: rules, and said so
    let b2 = canvas::create(&w, vault.path(), "Fog Atlas 2", "user", T0 + 51 * DAY)
        .unwrap()
        .id;
    let r = fill::preview(
        &w,
        vault.path(),
        &b2,
        "Lay out everything about Fog Atlas by phase",
        None,
        "user",
        T0 + 51 * DAY,
    )
    .unwrap();
    assert_eq!(r.model["made"]["by"], "rules");
    let kept = fill::keep(&w, vault.path(), &b2, &r.fill_id, None, T0 + 51 * DAY + 1).unwrap();
    assert!(
        kept["text"]
            .as_str()
            .unwrap()
            .starts_with("Laid out by rules: 6 cards"),
        "{kept}"
    );
}
