//! The launcher `⌥Space` (02 §9, test 33; D-079) through the service as the app sends it: `+ idea`
//! saves and seals, `?` answers with a source, a search answers within 150 ms, an agent gets
//! nothing, and before the sign-in nothing of the record is reachable. (The window opening within
//! 100 ms is the shell's test, `app/src-tauri/src/launcher.rs`.)
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code"
)]

use crate::sec23_tests::{run_as, start, Req, Seat};
use serde_json::json;

#[test]
fn t33_capture_seals_ask_cites_search_is_quick() {
    let s = start();
    // `+ quiet launcher mode` from the launcher: the window's /api/add, as the person
    let add = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new(
            "POST",
            "/api/add",
            Some(
                json!({"text": "idea: a quiet launcher mode that shows only my own notes", "client": "launcher"}),
            ),
        )],
        1,
    );
    assert_eq!(add.status[0], 200, "{}", add.body[0]);
    let rec = &add.body[0];
    assert_eq!(rec["author"], "human");
    assert!(
        rec["seq"].as_i64().is_some(),
        "sealed: it has its ledger entry"
    );
    assert_eq!(rec["verified"], true, "Sealed 21:14 · verified");
    let id = rec["id"].as_str().unwrap().to_string();

    // a search: the entry and the matching commands, within 150 ms (ten key presses after the
    // window opened; its first request carries the service's one-time check of the caller)
    let reqs: Vec<Req> = [
        "",
        "q",
        "qu",
        "qui",
        "quie",
        "quiet",
        "quiet l",
        "quiet la",
        "quiet lau",
        "quiet laun",
        "quiet launcher",
    ]
    .iter()
    .map(|q| {
        Req::new(
            "GET",
            format!("/api/launcher?q={}", q.replace(' ', "%20")),
            None,
        )
    })
    .collect();
    let found = run_as(&s, Seat::FakeApp, &reqs, 1);
    for (i, st) in found.status.iter().enumerate() {
        assert_eq!(*st, 200, "{}", found.body[i]);
    }
    let last = found.body.last().unwrap();
    assert_eq!(last["mode"]["mode"], "search");
    assert!(
        last["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "record" && i["id"] == id.as_str()),
        "{last}"
    );
    let mut ms = found.latency_ms[1..].to_vec();
    ms.sort_by(f64::total_cmp);
    assert!(
        ms[ms.len() - 1] <= 150.0,
        "first results within 150 ms: {ms:?}"
    );
    let cmd = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new("GET", "/api/launcher?q=%3E%20seal", None)],
        1,
    );
    assert_eq!(cmd.body[0]["items"][0]["id"], "seal-now", "{}", cmd.body[0]);

    // `? …`: a short answer from the record with its source
    let ask = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new(
            "POST",
            "/api/launcher/ask",
            Some(json!({"question": "what was my idea about a quiet launcher mode?"})),
        )],
        1,
    );
    assert_eq!(ask.status[0], 200, "{}", ask.body[0]);
    let a = &ask.body[0];
    assert!(!a["answer"].as_str().unwrap().is_empty(), "{a}");
    let sources: Vec<&str> = a["citations"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            c["record_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r.as_str())
                .chain(c["id"].as_str())
        })
        .collect();
    assert!(
        sources.contains(&id.as_str()),
        "the answer cites the entry: {a}"
    );
    let sentences = a["answer"]
        .as_str()
        .unwrap()
        .matches(['.', '!', '?'])
        .count();
    assert!(sentences <= 4, "short: {a}");
    // no model in this record: an honest line, never "Closest passages" standing as the answer
    // (critic 8A G16); the model's answer is in builtin_tests.rs
    assert_eq!(a["mode"], "extractive", "{a}");
    assert_eq!(
        a["answer"],
        "No AI model answers your questions yet, so there is no written answer. These passages from your record come closest:"
    );

    // the launcher is the person's alone
    let agent = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[Req::new("GET", "/api/launcher?q=quiet", None)],
        1,
    );
    assert_ne!(agent.status[0], 200, "{}", agent.body[0]);
    assert!(!agent.body[0].to_string().contains("quiet launcher mode"));
}

/// Agent S, round 3: the `?` passages are shown to the person, so other people's names stand as
/// written; without a model they once came through as for a cloud model (`‹person:P1›`).
#[test]
fn the_launchers_passages_keep_other_peoples_names() {
    let s = start();
    let add = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new(
            "POST",
            "/api/add",
            Some(
                json!({"text": "Ask Jonas Weber about the relay capacity before the beta", "client": "launcher"}),
            ),
        )],
        1,
    );
    assert_eq!(add.status[0], 200, "{}", add.body[0]);
    {
        let w = s.state.db().writer();
        w.execute(
            "INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at) \
             VALUES (?1, 'person', 'Jonas Weber', 'jonas weber', 'system', 1, 1)",
            rusqlite::params![cortex_core::ids::new_id("ent")],
        )
        .unwrap();
    }
    let ask = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new(
            "POST",
            "/api/launcher/ask",
            Some(json!({"question": "who do I ask about the relay capacity?"})),
        )],
        1,
    );
    assert_eq!(ask.status[0], 200, "{}", ask.body[0]);
    let quotes = ask.body[0]["citations"].to_string();
    assert!(quotes.contains("Jonas Weber"), "{quotes}");
    assert!(!quotes.contains("person:P"), "{quotes}");
}

/// Spec 21: before the sign-in the lock guard answers every launcher and plugin route with 423
/// (deny by default; none of them is open while locked).
#[test]
fn launcher_and_plugins_are_closed_while_locked() {
    use axum::http::Method;
    for (m, p) in [
        (Method::GET, "/api/launcher"),
        (Method::POST, "/api/launcher/ask"),
        (Method::GET, "/api/plugins"),
        (Method::GET, "/api/plugins/commands"),
        (Method::POST, "/api/plugins/x/commands/y"),
    ] {
        assert!(!crate::lock::open_while_locked(&m, p), "{p}");
    }
}

/// 02 §10.1: the yes that lets a plugin run needs Touch ID in the app; without the proof the
/// service refuses, from the app's own socket too.
#[test]
fn plugin_grant_needs_touch_id() {
    let s = start();
    let a = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new(
            "POST",
            "/api/plugins/com.example.weekly-digest/grant",
            Some(json!({"files_hash": "x"})),
        )],
        1,
    );
    assert_ne!(a.status[0], 200, "{}", a.body[0]);
    assert!(a.body[0].to_string().contains("Touch ID"), "{}", a.body[0]);
}
