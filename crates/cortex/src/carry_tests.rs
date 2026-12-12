//! Carry over (spec 25), the acceptance tests of §10 that need the service: `carry_tNN_…` maps 1:1
//! to test NN of the spec's list (1–5 and 9 live in `cortex-core/tests/carry_over.rs`, 10 in
//! `cortex-tools/tests/contract.rs`). The service runs on an invented record under this
//! worktree's `target/sec23/` (the harness of the spec-23 tests); the pasteboard tests use a
//! private named pasteboard, never the person's clipboard.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code"
)]

use crate::caller::{Caller, Class};
use crate::carry_cli::{self, pasteboard};
use crate::sec23_tests::{run_as, start, Req, Seat, Service};
use cortex_core::clock::{Clock as _, SystemClock};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::ledger::Ledger;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A conversation of the person with an AI: `n` turns, the last 20 minutes ago (resting).
fn conversation(s: &Service, name: &str, n: usize) -> String {
    let now = SystemClock.now_ms();
    let start = now - 20 * 60_000 - i64::try_from(n).unwrap() * 1_000;
    let messages: Vec<NormMessage> = (0..n)
        .map(|i| {
            let user = i % 2 == 0;
            NormMessage {
                external_id: format!("{name}-{i}"),
                speaker: if user { "user" } else { "assistant" }.into(),
                author: if user { "human" } else { "machine" }.into(),
                claimed_at_ms: Some(start + i64::try_from(i).unwrap() * 1_000),
                text: if user {
                    format!("Turn {i}: make the tide table read the harbour gauge, step {i}.")
                } else {
                    format!("Done with step {i}: the gauge feeds the table now.")
                },
                ..NormMessage::default()
            }
        })
        .collect();
    let mut w = s.state.db().writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &tx,
        "chatgpt_export",
        "ChatGPT export",
        Some("fixture"),
        now,
    )
    .unwrap();
    let c = NormConversation {
        external_id: name.into(),
        title: Some(format!("Tide table {name}")),
        ..NormConversation::default()
    };
    let st = store_batch(
        &tx,
        &l,
        &src,
        "chatgpt_export",
        "openai",
        &c,
        &messages,
        Capture::Import,
    )
    .unwrap();
    let conv: String = tx
        .query_row(
            "SELECT conversation_id FROM records WHERE id = ?1",
            [&st.ids[0]],
            |r| r.get(0),
        )
        .unwrap();
    tx.commit().unwrap();
    conv
}

fn as_class(s: &Service, c: Class) {
    s.state.callers().fixed(Caller::of(c));
}

fn call(s: &Service, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let r = crate::client::request(&s.sock, method, path, body, false, Duration::from_secs(20))
        .unwrap();
    (r.status, r.json())
}

/// What the app's window sends: over TCP with its token (07 §7), the door the sheet uses.
fn window(s: &Service, path: &str, body: &Value) -> (u16, Value) {
    let r = ureq::post(&format!("http://127.0.0.1:{}{path}", s.port))
        .set("x-cortex-token", &s.token)
        .set("content-type", "application/json")
        .timeout(Duration::from_secs(20))
        .send_string(&body.to_string());
    let (code, r) = match r {
        Ok(r) => (r.status(), r),
        Err(ureq::Error::Status(code, r)) => (code, r),
        Err(e) => panic!("{e}"),
    };
    (
        code,
        serde_json::from_str(&r.into_string().unwrap()).unwrap(),
    )
}

fn carry_body(conv: &str, target: &str) -> Value {
    json!({"mode": "carry_over", "source_conversation": conv, "target": target})
}

fn ctx(s: &Service) -> crate::Ctx {
    crate::Ctx {
        sock: s.sock.clone(),
        json: true,
        pretty: false,
        quiet: true,
        timeout: Duration::from_secs(20),
        home: cortex_core::paths::Home::resolve(Some(s.state.home().root())).unwrap(),
        autostart: false,
    }
}

fn board() -> String {
    format!("app.cortex.test.carry.{}", cortex_core::ids::new_id("pb"))
}

/// Test 6: the text of the preview sheet is byte for byte the `recall_log` entry and the text that
/// is copied.
#[test]
fn carry_t06_preview_recall_log_and_copy_are_the_same_bytes() {
    let s = start();
    let conv = conversation(&s, "t06", 12);
    // the sheet asks exactly this (app/src/carry/api.ts), from the window, and shows `packed`
    let (st, v) = window(&s, "/api/tools/recall", &carry_body(&conv, "copy"));
    assert_eq!(st, 200, "{v}");
    let shown = v["packed"].as_str().unwrap().to_string();
    assert!(
        shown.starts_with("<cortex_memory source=\"carry_over\""),
        "{shown}"
    );
    assert!(shown.contains("LAST WORDS"));
    let rid = v["recall"].as_str().unwrap().to_string();
    let logged: (String, String, String, String) = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT packed_text, mode, tool, channel FROM recall_log WHERE id = ?1",
            [&rid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(logged.0.as_bytes(), shown.as_bytes(), "recall_log = sheet");
    assert_eq!(
        (logged.1.as_str(), logged.2.as_str(), logged.3.as_str()),
        ("carry_over", "carry_over", "ui")
    );
    // the copy puts these very bytes on the pasteboard, as text and as the concealed type
    let name = board();
    pasteboard::write_concealed(Some(&name), &shown).unwrap();
    let text = pasteboard::read_type(Some(&name), pasteboard::TYPE_TEXT).unwrap();
    let hidden = pasteboard::read_type(Some(&name), pasteboard::TYPE_CONCEALED).unwrap();
    pasteboard::release_named(&name).unwrap();
    assert_eq!(text.as_deref().map(str::as_bytes), Some(shown.as_bytes()));
    assert_eq!(hidden.as_deref().map(str::as_bytes), Some(shown.as_bytes()));
}

/// Test 7: no copy while the setting is off; with it on the block goes onto the pasteboard as the
/// concealed type.
#[test]
fn carry_t07_copy_needs_the_setting_and_is_concealed() {
    let s = start();
    as_class(&s, Class::Human);
    let conv = conversation(&s, "t07", 6);
    let (st, v) = call(&s, "GET", "/api/settings/carry.allow_copy", None);
    assert_eq!(
        (st, v["value"].clone()),
        (200, json!(false)),
        "off by default"
    );
    let name = board();
    let cx = ctx(&s);
    let args = carry_cli::Args {
        conversation: Some(conv.clone()),
        copy: true,
        pasteboard: Some(name.clone()),
        ..carry_cli::Args::default()
    };
    assert_eq!(carry_cli::run(&cx, &args), Err(6), "function off: exit 6");
    assert_eq!(
        pasteboard::read_type(Some(&name), pasteboard::TYPE_CONCEALED).unwrap(),
        None,
        "nothing was copied"
    );
    // turning it on lets text leave the Mac: a guarded action (D-071's settings guard for
    // `outbound` keys), only the signed app with a Touch-ID proof bound to this very value; turning
    // it off is free. (The test service waives proofs for a fixed caller, so the guard is asked
    // directly; `sec23` tests the proof path itself.)
    struct NoSpaces;
    impl crate::confirm::Lookup for NoSpaces {
        fn space(&self, _id: &str) -> Option<(String, bool, String)> {
            None
        }
    }
    let guard = |value: Value| {
        let params = [("key".to_string(), carry_cli::ALLOW_COPY.to_string())]
            .into_iter()
            .collect();
        crate::confirm::need(
            "PUT",
            "/api/settings/{key}",
            &params,
            &[],
            &json!({ "value": value }),
            &NoSpaces,
        )
        .unwrap()
        .map(|n| n.purpose)
    };
    let on = guard(json!(true)).expect("turning copying on needs Touch ID");
    assert!(on.starts_with("settings:carry.allow_copy:"), "{on}");
    assert_eq!(guard(json!(false)), None, "turning it off is free");
    // the person turned it on in the app
    cortex_core::db::set_setting(
        &s.state.db().writer(),
        carry_cli::ALLOW_COPY,
        &json!(true),
        s.state.now(),
    )
    .unwrap();
    assert_eq!(carry_cli::run(&cx, &args), Ok(()));
    let hidden = pasteboard::read_type(Some(&name), pasteboard::TYPE_CONCEALED)
        .unwrap()
        .unwrap();
    let text = pasteboard::read_type(Some(&name), pasteboard::TYPE_TEXT)
        .unwrap()
        .unwrap();
    pasteboard::release_named(&name).unwrap();
    assert_eq!(hidden, text);
    assert!(hidden.starts_with("<cortex_memory source=\"carry_over\""));
    // the copied block was built for a cloud model (§5): the log says remote, no local-only space
    let last: String = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT packed_text FROM recall_log WHERE mode = 'carry_over' ORDER BY created_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(last, hidden);
}

/// Test 8: p95 under 300 ms without "Refresh first" (over the socket, the cache defeated by a
/// different budget each time).
#[test]
fn carry_t08_p95_under_300_ms() {
    let s = start();
    as_class(&s, Class::App);
    let conv = conversation(&s, "t08", 400);
    let mut ms = Vec::new();
    for i in 0..40u32 {
        let mut b = carry_body(&conv, "copy");
        b["budget_tokens"] = json!(2_500 + i);
        let t = Instant::now();
        let (st, v) = call(&s, "POST", "/api/tools/recall", Some(&b));
        let took = t.elapsed();
        ms.push(took.as_secs_f64() * 1000.0);
        assert_eq!(st, 200, "{v}");
        assert_eq!(v["cache_hit"], false);
        // `recall` allows 10 calls a second per client (07 §2.4): pace like a person, not a burst
        std::thread::sleep(Duration::from_millis(110).saturating_sub(took));
    }
    ms.sort_by(f64::total_cmp);
    let p95 = ms[(ms.len() * 95).div_ceil(100) - 1];
    println!(
        "carry over, 400 records, uncached: p95 {p95:.1} ms, median {:.1} ms",
        ms[ms.len() / 2]
    );
    assert!(p95 < 300.0, "p95 {p95} ms");
}

/// Test 11: an agent without an approval (spec 23) gets no block, over the CLI's socket or MCP.
#[test]
fn carry_t11_an_agent_without_approval_gets_no_block() {
    let s = start();
    let conv = conversation(&s, "t11", 6);
    // `cortex carry <conv>` from a shell of a (fake) Claude Code: the same body as the CLI sends
    let body = carry_cli::body(&carry_cli::Args {
        conversation: Some(conv.clone()),
        ..carry_cli::Args::default()
    });
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[
            Req::new("POST", "/api/tools/recall", Some(body)),
            Req::new("GET", "/api/carry/suggestions", None),
            Req::new(
                "POST",
                format!("/api/carry/{conv}/refresh"),
                Some(json!({"confirm": true})),
            ),
        ],
        1,
    );
    assert_eq!(a.status[0], 403, "{}", a.body[0]);
    assert_eq!(
        a.body[0]["error"]["code"], "APPROVAL_PENDING",
        "{}",
        a.body[0]
    );
    for (i, b) in a.body.iter().enumerate() {
        let t = b.to_string();
        assert!(
            !t.contains("tide table") && !t.contains("LAST WORDS"),
            "answer {i}: {t}"
        );
        assert_ne!(a.status[i], 200, "answer {i}: {t}");
    }
    let jobs: i64 = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM jobs WHERE dedupe_key LIKE 'carry:%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(jobs, 0, "an agent cannot queue a refresh");
    // over MCP: the same agent's session, resource and prompt
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mcp = crate::mcp_host::server(&s.state);
    let answers = rt.block_on(async {
        let (sess, _) = mcp
            .initialize(
                cortex_tools::clients::Hello {
                    transport: "stdio".into(),
                    ..cortex_tools::clients::Hello::default()
                },
                &json!({"protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "claude-code", "version": "2.0"}}),
                None,
            )
            .await
            .unwrap();
        let mut out = Vec::new();
        for (id, method, params) in [
            (2, "resources/read", json!({"uri": format!("cortex://carry/{conv}")})),
            (3, "prompts/get", json!({"name": "continue_from", "arguments": {"conversation": conv}})),
            (4, "tools/call", json!({"name": "recall", "arguments": {"mode": "carry_over", "source_conversation": conv}})),
        ] {
            out.push(
                mcp.handle(
                    &sess,
                    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
                    None,
                )
                .await
                .unwrap(),
            );
        }
        out
    });
    for a in &answers {
        let t = a.to_string();
        assert!(
            !t.contains("tide table") && !t.contains("LAST WORDS"),
            "{t}"
        );
        assert!(
            a.get("error").is_some() || a["result"]["isError"] == true,
            "refused: {t}"
        );
        assert!(t.contains("APPROVAL") || t.contains("approv"), "{t}");
    }
}

/// Test 12: the memory budgets of spec 20 stay as they were, and the service does not link
/// AppKit (the pasteboard is opened only by `cortex carry --copy`, at that moment).
#[test]
fn carry_t12_memory_budgets_unchanged() {
    let want: [(&str, u64); 3] = [("background", 45), ("mcp", 4), ("idle", 220)];
    for (id, mib) in want {
        let b = crate::mem::BUDGETS.iter().find(|b| b.id == id).unwrap();
        assert_eq!(b.limit_mib, mib, "{id}");
    }
    let me = std::env::current_exe().unwrap();
    let out = std::process::Command::new("/usr/bin/otool")
        .arg("-L")
        .arg(&me)
        .output()
        .expect("otool");
    let libs = String::from_utf8_lossy(&out.stdout);
    assert!(libs.contains("libSystem"), "{libs}");
    assert!(!libs.contains("AppKit"), "the binary links AppKit: {libs}");
}
