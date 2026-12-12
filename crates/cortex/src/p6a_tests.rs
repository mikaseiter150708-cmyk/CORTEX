//! The routes of phase 6a over a real Unix socket, and the memory proxy end to end against an
//! invented upstream on 127.0.0.1 (never a real provider). The record is temporary.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    reason = "tests"
)]

use crate::state::State;
use crate::{api, client};
use axum::routing::post;
use axum::Router;
use cortex_core::clock::SystemClock;
use cortex_core::discover::Roots;
use cortex_core::keys::KeySource;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Service {
    _dir: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    sock: PathBuf,
    state: Arc<State>,
}

fn service() -> Service {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("rec");
    let record = cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
    let uid = std::fs::metadata(&folder).unwrap().uid();
    let state = Arc::new(State::new(record, "t".repeat(64), uid, Roots::none()));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let sock = dir.path().join("s.sock");
    let app = api::router(state.clone()).layer(axum::middleware::from_fn_with_state(
        state.clone(),
        api::uds_guard,
    ));
    {
        let _g = rt.enter();
        let uds = tokio::net::UnixListener::bind(&sock).unwrap();
        rt.spawn(async move {
            let _ = axum::serve(uds, app.into_make_service_with_connect_info::<api::Peer>()).await;
        });
    }
    Service {
        _dir: dir,
        rt,
        sock,
        state,
    }
}

impl Service {
    fn call_as(&self, person: bool, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let r = client::request(
            &self.sock,
            method,
            path,
            body.as_ref(),
            person,
            Duration::from_secs(30),
        )
        .unwrap();
        (r.status, r.json())
    }
    fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let (status, v) = self.call_as(true, method, path, body);
        assert_eq!(status, 200, "{method} {path}: {v}");
        v
    }
}

#[test]
fn the_routes_answer_and_only_the_person_writes() {
    let s = service();
    // capture: the person only
    let (st, v) = s.call_as(
        false,
        "POST",
        "/api/capture",
        Some(json!({"text": "an agent's line"})),
    );
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["error"]["code"], "NEEDS_CONFIRMATION");
    let c = s.ok(
        "POST",
        "/api/capture",
        Some(json!({"text": "Call the printer about the poster"})),
    );
    assert_eq!(c["kind"], "entry");
    assert!(c["record_id"].as_str().unwrap().starts_with("rec_"));
    let d = s.ok(
        "POST",
        "/api/capture",
        Some(json!({"text": "note Buy milk"})),
    );
    assert_eq!(d["kind"], "daily");
    // today: written on demand, read back, marked seen
    assert_eq!(s.ok("GET", "/api/today", None)["brief"], Value::Null);
    let b = s.ok("POST", "/api/today/write", None)["brief"].clone();
    assert_eq!(b["new_counts"]["records"], json!(2));
    let day = b["day"].as_str().unwrap().to_string();
    assert_eq!(
        s.ok("GET", &format!("/api/today?day={day}"), None)["brief"]["day"],
        json!(day)
    );
    assert_eq!(
        s.ok("POST", "/api/today/seen", Some(json!({"day": day})))["ok"],
        json!(true)
    );
    // a full consolidation run
    let rep = s.ok("POST", "/api/sleep/run", None);
    assert_eq!(rep["tasks"].as_array().unwrap().len(), 12);
    assert_eq!(
        s.ok("GET", "/api/sleep/status", None)["last_day"],
        json!(day)
    );
    // looking back on a young record
    assert_eq!(s.ok("GET", "/api/lookback", None)["too_early"], json!(true));
    // write editor: new, open, save, stale save = 409 with both texts
    let n = s.ok(
        "POST",
        "/api/write/notes",
        Some(json!({"title": "Pricing", "body": "Per seat."})),
    );
    let id = n["id"].as_str().unwrap().to_string();
    let o = s.ok("GET", &format!("/api/write/notes/{id}"), None);
    assert_eq!(o["version"], json!(1));
    let saved = s.ok(
        "PUT",
        &format!("/api/write/notes/{id}"),
        Some(json!({"title": "Pricing", "body": "Per seat, yearly.", "base": 1})),
    );
    assert_eq!(saved["result"], "saved");
    let (st, v) = s.call_as(
        true,
        "PUT",
        &format!("/api/write/notes/{id}"),
        Some(json!({"title": "Pricing", "body": "Other.", "base": 1})),
    );
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["error"]["theirs"], json!("Per seat, yearly."));
    assert_eq!(
        s.ok("GET", &format!("/api/write/notes/{id}/versions"), None)["versions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        s.ok("GET", "/api/write/suggest?q=pri", None)["notes"][0]["id"],
        json!(id)
    );
    // energy: nothing used yet → no reliable estimate, never a number
    let e = s.ok("GET", "/api/energy", None);
    assert_eq!(
        e["today"]["energy"]["status"],
        json!("no_reliable_estimate")
    );
    // the replay needs a model: it says so and counts its cases
    let (st, v) = s.call_as(true, "POST", "/api/eval/replay", None);
    assert_eq!(v["error"]["code"], "FEATURE_DISABLED", "{st} {v}");
    assert_eq!(v["error"]["cases"], json!(0));
    assert_eq!(s.ok("GET", "/api/eval/runs", None)["runs"], json!([]));
    let (st, _) = s.call_as(
        true,
        "POST",
        "/api/eval/longmemeval",
        Some(json!({"file": "../x.json"})),
    );
    assert_eq!(st, 403);
    // strength of an object that does not exist
    let (st, _) = s.call_as(true, "GET", "/api/strength/lesson/les_none", None);
    assert_eq!(st, 404);
}

/// An invented upstream: remembers every body it got, answers with a fixed SSE stream.
fn upstream(rt: &tokio::runtime::Runtime, seen: Arc<Mutex<Vec<Value>>>, status: u16) -> u16 {
    let _g = rt.enter();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = Router::new().route(
        "/v1/messages",
        post(move |body: axum::body::Bytes| {
            let seen = seen.clone();
            async move {
                seen.lock()
                    .unwrap()
                    .push(serde_json::from_slice(&body).unwrap_or(Value::Null));
                let sse = SSE.to_string();
                (
                    axum::http::StatusCode::from_u16(status).unwrap(),
                    [("content-type", "text/event-stream")],
                    sse,
                )
            }
        }),
    );
    let l = tokio::net::TcpListener::from_std(listener).unwrap();
    rt.spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    port
}

const SSE: &str = concat!(
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"invented-model\",\"usage\":{\"input_tokens\":9}}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"This render takes hours. \"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Shall I start it?\"}}\n\n",
    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":8}}\n\n",
    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
);

/// A plain HTTP/1.1 POST over TCP; returns status, headers (lower-case) and body.
fn post_raw(port: u16, path: &str, body: &str) -> (u16, Vec<(String, String)>, String) {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nx-api-key: sk-invented-test-key\r\nanthropic-version: 2023-06-01\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, rest) = text.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let chunked = headers
        .iter()
        .any(|(k, v)| k == "transfer-encoding" && v.contains("chunked"));
    let body = if chunked {
        unchunk(rest)
    } else {
        rest.to_string()
    };
    (status, headers, body)
}

fn unchunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = s.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 {
            break;
        }
        out.push_str(&rest[..n]);
        s = &rest[n + 2..];
    }
    out
}

fn header<'a>(h: &'a [(String, String)], k: &str) -> Option<&'a str> {
    h.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

#[test]
fn the_proxy_injects_memory_streams_unchanged_and_stores_the_turns() {
    let s = service();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let up = upstream(&s.rt, seen.clone(), 200);
    // a rule the memory should carry
    {
        let w = s.state.db().writer();
        w.execute(
            "INSERT INTO lessons(id, title, rule, applies_when, severity, confidence, created_at, updated_at, created_by) \
             VALUES ('les_01JFAAAAAAAAAAAAAAAAAAAAAA', 'Ask first', 'Ask before starting a long render.', 'render', \
                     'critical', 0.9, 1, 1, 'user')",
            [],
        )
        .unwrap();
    }
    // the app, registered by the person: the key is shown once
    let reg = s.ok(
        "POST",
        "/api/proxy/apps",
        Some(json!({"name": "Invented App", "upstream_kind": "anthropic", "upstream_base": format!("http://127.0.0.1:{up}")})),
    );
    let base = reg["base_url"].as_str().unwrap().to_string();
    let path_prefix = base
        .trim_start_matches("http://127.0.0.1:7777")
        .trim_end_matches('/')
        .to_string();
    let (st, _) = s.call_as(
        false,
        "POST",
        "/api/proxy/apps",
        Some(json!({"name": "X", "upstream_kind": "anthropic"})),
    );
    assert_eq!(st, 409, "agents do not register apps");
    // the proxy on its own port
    let pport = {
        let _g = s.rt.enter();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        let l = tokio::net::TcpListener::from_std(l).unwrap();
        let router = crate::p6a_proxy::proxy_router(s.state.clone());
        s.rt.spawn(async move {
            let _ = axum::serve(l, router).await;
        });
        port
    };
    let req = json!({"model": "invented-model", "max_tokens": 64, "stream": true,
                     "system": "Be brief.",
                     "messages": [{"role": "user", "content": "please render the drift scene now"}]})
    .to_string();
    // not approved yet: passed on without memory, the approval is asked for
    let (st, h, body) = post_raw(pport, &format!("{path_prefix}/v1/messages"), &req);
    assert_eq!(st, 200);
    assert_eq!(
        header(&h, "x-cortex-memory"),
        Some("skipped; reason=not_approved")
    );
    assert_eq!(body, SSE, "the stream is passed on unchanged");
    assert!(seen.lock().unwrap()[0]
        .to_string()
        .find("cortex_memory")
        .is_none());
    {
        let w = s.state.db().writer();
        let n = w
            .execute(
                "UPDATE agent_clients SET approval = 'approved' WHERE slug = 'proxy:invented-app'",
                [],
            )
            .unwrap();
        assert_eq!(n, 1);
    }
    let (st, h, body) = post_raw(pport, &format!("{path_prefix}/v1/messages"), &req);
    assert_eq!(st, 200);
    let mem = header(&h, "x-cortex-memory").unwrap();
    assert!(mem.starts_with("injected; recall=rcl_"), "{mem}");
    assert_eq!(body, SSE);
    let got = seen.lock().unwrap()[1].clone();
    assert_eq!(got["system"][0]["text"], "Be brief.");
    let block = got["system"][1]["text"].as_str().unwrap();
    assert!(block.starts_with("<cortex_memory source=\"proxy\" app=\"invented-app\""));
    assert!(
        block.contains("Ask before starting a long render."),
        "{block}"
    );
    assert_eq!(got["model"], "invented-model");
    // stored after the answer: the user turn once, the answer each time, the key never
    std::thread::sleep(Duration::from_millis(800));
    let r = s.state.db().reader().unwrap();
    let (users, answers): (i64, i64) = r
        .query_row(
            "SELECT sum(speaker = 'user'), sum(speaker = 'assistant') FROM records r JOIN sources s ON s.id = r.source_id \
              WHERE s.kind = 'proxy_anthropic'",
            [],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .unwrap();
    assert_eq!((users, answers), (1, 2));
    let all: String = r
        .query_row(
            "SELECT group_concat(text, ' ') || group_concat(meta, ' ') FROM records",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert!(all.contains("Shall I start it?"));
    assert!(
        !all.contains("sk-invented-test-key"),
        "API keys are never stored"
    );
    assert!(!all.contains("<cortex_memory"), "the block is never stored");
    let injected: i64 = r
        .query_row(
            "SELECT COALESCE(sum(injected), 0) FROM proxy_stats",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(injected, 1);
    drop(r);
    // a wrong key is an unknown app; strict mode refuses it in the provider's format
    {
        let w = s.state.db().writer();
        cortex_core::db::set_setting(&w, "proxy.strict", &json!(true), 0).unwrap();
    }
    let (st, _, body) = post_raw(pport, "/a/invented-app.wrongkey/v1/messages", &req);
    assert_eq!(st, 403);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["type"],
        "error"
    );
    let list = s.ok("GET", "/api/proxy/apps", None);
    assert_eq!(list["apps"][0]["slug"], "invented-app");
    assert_eq!(list["enabled"], json!(false), "off by default");
}

#[test]
fn an_unreachable_upstream_answers_502_in_the_provider_format() {
    let s = service();
    // a port nobody listens on
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let reg = s.ok(
        "POST",
        "/api/proxy/apps",
        Some(json!({"name": "Local", "upstream_kind": "openai_compatible", "upstream_base": format!("http://127.0.0.1:{dead}/v1")})),
    );
    let prefix = reg["base_url"]
        .as_str()
        .unwrap()
        .trim_start_matches("http://127.0.0.1:7777")
        .to_string();
    let pport = {
        let _g = s.rt.enter();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        let l = tokio::net::TcpListener::from_std(l).unwrap();
        let router = crate::p6a_proxy::proxy_router(s.state.clone());
        s.rt.spawn(async move {
            let _ = axum::serve(l, router).await;
        });
        port
    };
    let (st, _, body) = post_raw(
        pport,
        &format!("{prefix}/chat/completions"),
        &json!({"model": "m", "messages": [{"role": "user", "content": "hi"}]}).to_string(),
    );
    assert_eq!(st, 502);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["error"]["code"], "upstream_unreachable");
    assert_eq!(v["error"]["type"], "proxy_error");
    // a non-https remote upstream is refused at registration
    let (st, _) = s.call_as(
        true,
        "POST",
        "/api/proxy/apps",
        Some(json!({"name": "Plain", "upstream_kind": "openai_compatible", "upstream_base": "http://example.invalid/v1"})),
    );
    assert_eq!(st, 400);
}
