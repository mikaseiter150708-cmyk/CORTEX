//! Phase 7, agent A (D-100): "What can leave this Mac" against the settings registry and the code's
//! network callers (01 T-03, T-04), every setting surviving a restart (08 §5.31), the Chrome
//! extension's pairing and doors (04 §15.30, 07 §7), the permissions matrix and the login item.
//! The service runs on an invented record in a temporary folder.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::case_sensitive_file_extension_comparisons,
    reason = "tests"
)]

use crate::state::State;
use crate::{api, client};
use cortex_core::clock::SystemClock;
use cortex_core::discover::Roots;
use cortex_core::keys::KeySource;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

struct Service {
    rt: tokio::runtime::Runtime,
    sock: PathBuf,
    port: u16,
    state: Arc<State>,
}

/// The service on the record in `folder` (made when missing), with the socket and 127.0.0.1.
fn service(dir: &Path) -> Service {
    let folder = dir.join("rec");
    let record = cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
    let uid = cortex_sys::uid();
    let state = Arc::new(State::new(record, "t".repeat(64), uid, Roots::none()));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let sock = dir.join("s.sock");
    let _ = std::fs::remove_file(&sock);
    let inner = api::router(state.clone());
    let uds_app = inner.clone().layer(axum::middleware::from_fn_with_state(
        state.clone(),
        api::uds_guard::<State>,
    ));
    let tcp_app = inner.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        api::tcp_guard::<State>,
    ));
    let port = {
        let _g = rt.enter();
        let uds = crate::local::bind(&sock).unwrap();
        let std_tcp = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        std_tcp.set_nonblocking(true).unwrap();
        let port = std_tcp.local_addr().unwrap().port();
        let tcp = tokio::net::TcpListener::from_std(std_tcp).unwrap();
        rt.spawn(async move {
            let _ = axum::serve(
                uds,
                uds_app.into_make_service_with_connect_info::<api::Peer>(),
            )
            .await;
        });
        rt.spawn(async move {
            let _ = axum::serve(
                tcp,
                tcp_app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });
        port
    };
    state.set_api_port(port);
    Service {
        rt,
        sock,
        port,
        state,
    }
}

impl Service {
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let r = client::request(
            &self.sock,
            method,
            path,
            body.as_ref(),
            true,
            Duration::from_secs(30),
        )
        .unwrap();
        (r.status, r.json())
    }
    fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let (st, v) = self.call(method, path, body);
        assert_eq!(st, 200, "{method} {path}: {v}");
        v
    }
    /// A request over 127.0.0.1 with the given headers (the extension's door).
    fn tcp(&self, path: &str, headers: &[(&str, &str)], body: &Value) -> (u16, Value) {
        use std::io::{Read as _, Write as _};
        let mut c = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let body = body.to_string();
        let mut head = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n",
            self.port,
            body.len()
        );
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        c.write_all(head.as_bytes()).unwrap();
        c.write_all(body.as_bytes()).unwrap();
        let mut raw = Vec::new();
        let _ = c.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw).to_string();
        let code = text
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let json = text.split_once("\r\n\r\n").map_or("", |x| x.1).to_string();
        (
            code,
            serde_json::from_str(&json).unwrap_or(Value::String(text)),
        )
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // the runtime goes first: its tasks hold the state and with it the database
        let rt = std::mem::replace(
            &mut self.rt,
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
        );
        rt.shutdown_timeout(Duration::from_secs(5));
    }
}

fn dir() -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/p7a");
    std::fs::create_dir_all(&base).unwrap();
    // without `crates/cortex/../..`: the socket's path must stay under the Unix limit
    let base = base.canonicalize().unwrap();
    tempfile::Builder::new()
        .prefix("t")
        .tempdir_in(base)
        .unwrap()
}

fn way<'a>(v: &'a Value, id: &str) -> &'a Value {
    v["ways"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == id)
        .unwrap_or_else(|| panic!("no row {id} in {v}"))
}

/// A value of each registered setting that is not its default (what a person might switch to).
fn other_value(key: &str, default: &Value) -> Option<Value> {
    Some(match key {
        // held in memory for one hour by design (D-070), never stored
        "log.include_content" => return None,
        "memory.mode" => json!("local"),
        "memory.local_engine" => json!("ollama"),
        "memory.builtin.model" => json!(cortex_core::models::catalog().models.first()?.name),
        "memory.builtin.tier" => json!("small"),
        "onboarding.completed_at" => json!(1_765_000_000_000_i64),
        "setup.completed_version" => json!("0.1.0"),
        "research.web.provider" => {
            json!({"kind": "searxng", "url": "https://search.invented.example"})
        }
        "reader.review.count" => json!(7),
        // an absolute path on this system (`/tmp/…` is not absolute on Windows)
        "vault.path" => json!(if cfg!(windows) {
            r"C:\invented-vault"
        } else {
            "/tmp/invented-vault"
        }),
        "council.max_cost_usd" => json!(1.25),
        _ => match default.as_bool() {
            Some(b) => json!(!b),
            None => panic!("no other value known for {key}: add one here"),
        },
    })
}

/// 01 T-04 and the agreement the critic missed: a fresh record shows every way off (or "each time
/// you click"), every `outbound` key of the registry is the switch of one row, and switching a key
/// on turns exactly its row on. The agents' row reads the same number Today reads.
#[test]
fn outbound_rows_follow_the_registry_and_the_switches() {
    let d = dir();
    let s = service(d.path());
    let v = s.ok("GET", "/api/outbound", None);
    let ways = v["ways"].as_array().unwrap();
    assert!(ways.len() >= 16, "{v}");
    for w in ways {
        assert!(
            ["off", "click", "later"].contains(&w["state"].as_str().unwrap()),
            "fresh record: {} is {}",
            w["name"],
            w["state"]
        );
        for f in ["name", "sends", "target", "where"] {
            assert!(!w[f].as_str().unwrap_or("").is_empty(), "{f} of {w}");
        }
    }
    assert_eq!(v["on"], 0);
    // every outbound key is the switch of exactly one row; no row names a key the registry lacks
    for k in crate::ship_api::KEYS.iter().filter(|k| k.outbound) {
        let rows: Vec<&Value> = ways
            .iter()
            .filter(|w| w["keys"].as_array().unwrap().iter().any(|x| x == k.key))
            .collect();
        assert_eq!(
            rows.len(),
            1,
            "{} is switched in {} rows",
            k.key,
            rows.len()
        );
    }
    for w in ways {
        for key in w["keys"].as_array().unwrap() {
            let k = crate::ship_api::KEYS
                .iter()
                .find(|k| k.key == key)
                .unwrap_or_else(|| panic!("{key} is not registered"));
            assert!(k.outbound, "{key} is listed but not marked outbound");
        }
    }
    // switched on through /api/settings: the row says on
    for (key, value, row) in [
        ("research.web", json!(true), "research_web"),
        ("carry.allow_copy", json!(true), "carry_copy"),
        ("updates.check", json!(true), "updates"),
        ("reader.agent_fetch", json!(true), "agent_fetch"),
        ("studio.voice.external", json!(true), "studio_voice"),
        ("memory.mode", json!("api"), "ai_provider"),
    ] {
        s.ok(
            "PUT",
            &format!("/api/settings/{key}"),
            Some(json!({"value": value})),
        );
        let v = s.ok("GET", "/api/outbound", None);
        assert_eq!(way(&v, row)["state"], "on", "{key} → {row}: {v}");
    }
    let v = s.ok("GET", "/api/outbound", None);
    assert_eq!(v["on"], 6);
    // an AI read the record: the agents' row is on and names the number Today shows
    let now = s.state.now();
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO recall_log(id, client, channel, tool, latency_ms, created_at) VALUES (?1, 'claude-code', 'mcp', 'recall', 9, ?2)",
            rusqlite::params![cortex_core::ids::new_id("rcl"), now - 60_000],
        )
        .unwrap();
    // the person's own search in the window is not an AI reading
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO recall_log(id, client, channel, tool, latency_ms, created_at) VALUES (?1, 'cortex-ui', 'ui', 'search', 9, ?2)",
            rusqlite::params![cortex_core::ids::new_id("rcl"), now - 60_000],
        )
        .unwrap();
    let v = s.ok("GET", "/api/outbound", None);
    let agents = way(&v, "agents");
    assert_eq!(agents["state"], "on", "{agents}");
    let today = cortex_core::alive::brief::agent_reads(
        &s.state.db().reader().unwrap(),
        now - 86_400_000,
        s.state.now(),
    )
    .unwrap();
    assert_eq!(today, 1);
    assert!(
        agents["target"]
            .as_str()
            .unwrap()
            .contains("1 entry read by your AIs"),
        "{agents}"
    );
    // switched off again: off
    s.ok(
        "PUT",
        "/api/settings/research.web",
        Some(json!({"value": false})),
    );
    assert_eq!(
        way(&s.ok("GET", "/api/outbound", None), "research_web")["state"],
        "off"
    );
}

/// 01 T-03: every place in the code that opens a connection belongs to a row of the list (or talks
/// only to 127.0.0.1). A new caller without a row turns this test red.
#[test]
fn every_network_caller_in_the_code_has_a_row() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // file → the row it belongs to (`local`: 127.0.0.1 only)
    let callers: &[(&str, &str)] = &[
        ("crates/cortex-core/src/models.rs", "model_download"),
        ("crates/cortex-core/src/stamp.rs", "timestamps"),
        ("crates/cortex-core/src/research/web.rs", "research_web"),
        ("crates/cortex-core/src/llm/provider.rs", "ai_provider"),
        ("crates/cortex-core/src/embed/ollama.rs", "ai_provider"),
        ("crates/cortex-core/src/activity/imap.rs", "imap"),
        ("crates/cortex-core/src/ingest/web.rs", "page_fetch"),
        ("crates/cortex-core/src/plugins/host.rs", "plugin"),
        ("crates/cortex/src/plugins_api.rs", "plugin"),
        ("crates/cortex/src/p6a_proxy.rs", "proxy"),
        ("crates/cortex/src/ship_cli.rs", "local"),
        ("crates/cortex-verify/src/proof.rs", "explorer"),
        ("crates/cortex-llm/src/ffi/sandbox.rs", "local"),
        ("app/src-tauri/src/live.rs", "local"),
        // agent B wires the updater (tauri-plugin-updater) in the shell
        ("app/src-tauri/src/updates.rs", "updates"),
        ("app/src-tauri/src/main.rs", "updates"),
    ];
    let needles = [
        "ureq::",
        "TcpStream::connect",
        "reqwest::",
        "tauri_plugin_updater",
    ];
    let mut found = Vec::new();
    let mut stack = vec![root.join("crates"), root.join("app/src-tauri/src")];
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            let path = e.path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_dir() {
                if !["tests", "target", "vendor", "examples", "benches"].contains(&name.as_str()) {
                    stack.push(path);
                }
                continue;
            }
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name == "build.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // only the code before the file's test module counts
            let code = text.split("#[cfg(test)]").next().unwrap_or("");
            if needles.iter().any(|n| code.contains(n)) {
                found.push(cortex_sys::slash(path.strip_prefix(&root).unwrap()));
            }
        }
    }
    let d = dir();
    let s = service(d.path());
    let v = s.ok("GET", "/api/outbound", None);
    for f in &found {
        let row = callers
            .iter()
            .find(|(file, _)| file == f)
            .map(|(_, r)| *r)
            .unwrap_or_else(|| {
                panic!("{f} opens a connection but has no row in What can leave this Mac")
            });
        if row == "local" || row == "plugin" {
            // plugins get one row each once one has a granted domain
            continue;
        }
        let _ = way(&v, row);
    }
    assert!(found.len() >= 10, "the scan found too little: {found:?}");
}

/// 08 §5.31: every switch of the registry is kept by the service and is still set after a
/// restart; the view settings (theme, palette, motion) as well.
#[test]
fn every_setting_survives_a_restart() {
    let d = dir();
    let mut want = Vec::new();
    {
        let s = service(d.path());
        let list = s.ok("GET", "/api/settings", None);
        let defaults: Vec<(String, Value)> = list["settings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| (x["key"].as_str().unwrap().to_string(), x["default"].clone()))
            .collect();
        assert_eq!(defaults.len(), crate::ship_api::KEYS.len());
        for (k, def) in &defaults {
            let Some(v) = other_value(k, def) else {
                continue;
            };
            assert_ne!(&v, def, "{k}");
            let got = s.ok(
                "PUT",
                &format!("/api/settings/{k}"),
                Some(json!({"value": v})),
            );
            assert_eq!(got["value"], v, "{k}");
            want.push((k.clone(), v));
        }
        s.ok(
            "PUT",
            "/api/ui/view",
            Some(json!({"theme": "paper", "palette": "lava", "motion": "calm"})),
        );
    }
    let s = service(d.path());
    for (k, v) in &want {
        let got = s.ok("GET", &format!("/api/settings/{k}"), None);
        assert_eq!(&got["value"], v, "{k} after the restart");
    }
    let view = s.ok("GET", "/api/ui/view", None);
    assert_eq!(view["theme"], "paper", "{view}");
    assert_eq!(view["motion"], "calm", "{view}");
    assert!(want.len() + 1 >= crate::ship_api::KEYS.len());
}

/// 04 §15.30, 07 §7: the extension pairs with a code from the app, saves a page with its own token
/// and sends chat turns only while Record Live is on. The app's token does not open its doors and
/// no other origin gets in.
#[test]
fn the_extension_pairs_saves_a_page_and_sends_chat_turns() {
    let d = dir();
    let s = service(d.path());
    let ext = "abcdefghijklmnopabcdefghijklmnop";
    let origin = format!("chrome-extension://{ext}");
    // no code open yet
    let (st, _) = s.tcp(
        "/api/ext/pair",
        &[("Origin", &origin)],
        &json!({"code": "000000"}),
    );
    assert_eq!(st, 400);
    let code = s.ok("POST", "/api/extension/code", None);
    let c = code["code"].as_str().unwrap().to_string();
    assert_eq!(c.len(), 6);
    assert_eq!(code["port"], json!(s.port));
    // a web page cannot pair, nor can a wrong code
    let (st, _) = s.tcp(
        "/api/ext/pair",
        &[("Origin", "https://invented.example")],
        &json!({"code": c}),
    );
    assert_eq!(st, 403);
    let wrong = if c == "123456" { "654321" } else { "123456" };
    let (st, _) = s.tcp(
        "/api/ext/pair",
        &[("Origin", &origin)],
        &json!({"code": wrong}),
    );
    assert_eq!(st, 400);
    let (st, v) = s.tcp("/api/ext/pair", &[("Origin", &origin)], &json!({"code": c}));
    assert_eq!(st, 200, "{v}");
    let token = v["token"].as_str().unwrap().to_string();
    // the code is used up
    let (st, _) = s.tcp("/api/ext/pair", &[("Origin", &origin)], &json!({"code": c}));
    assert_eq!(st, 400);
    let bearer = format!("Bearer {token}");
    let page = json!({"url": "https://invented.example/tide-tables",
        "html": "<html><head><title>Tide tables of the invented harbour</title></head><body><article><h1>Tide tables</h1><p>The harbour gauge reads the water every ten minutes and the table follows it.</p><p>Spring tides come two days after the full moon.</p></article></body></html>"});
    // the app's token is not the extension's
    let (st, _) = s.tcp(
        "/api/ext/save",
        &[
            ("Origin", &origin),
            ("Authorization", &format!("Bearer {}", "t".repeat(64))),
        ],
        &page,
    );
    assert_eq!(st, 401);
    // another extension with the right token is refused too
    let (st, _) = s.tcp(
        "/api/ext/save",
        &[
            (
                "Origin",
                "chrome-extension://zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
            ),
            ("Authorization", &bearer),
        ],
        &page,
    );
    assert_eq!(st, 401);
    let (st, v) = s.tcp(
        "/api/ext/save",
        &[("Origin", &origin), ("Authorization", &bearer)],
        &page,
    );
    assert_eq!(st, 200, "{v}");
    assert!(
        v["item"]["title"]
            .as_str()
            .unwrap()
            .starts_with("Tide tables"),
        "{v}"
    );
    let items = s.ok("GET", "/api/reader", None);
    assert!(
        items.to_string().contains("invented.example/tide-tables"),
        "{items}"
    );
    // chat turns: not while Record Live is off
    let turns = json!({"site": "claude.ai", "conversation_id": "6c1f0a52-invented", "url": "https://claude.ai/chat/6c1f0a52-invented",
        "title": "Tide pricing", "messages": [
            {"index": 0, "role": "user", "text": "Make the middle tier cheaper", "observed_at": "2026-12-02T15:40:12.120Z"},
            {"index": 1, "role": "assistant", "text": "The middle tier now costs 12 a month.", "observed_at": "2026-12-02T15:40:20.000Z"}]});
    let (st, v) = s.tcp(
        "/api/ext/ingest",
        &[("Origin", &origin), ("Authorization", &bearer)],
        &turns,
    );
    assert_eq!(st, 409, "{v}");
    s.ok("POST", "/api/live", Some(json!({"on": true})));
    let (st, v) = s.tcp(
        "/api/ext/ingest",
        &[("Origin", &origin), ("Authorization", &bearer)],
        &turns,
    );
    assert_eq!((st, v["accepted"].clone()), (200, json!(2)), "{v}");
    let (st, v) = s.tcp(
        "/api/ext/ingest",
        &[("Origin", &origin), ("Authorization", &bearer)],
        &turns,
    );
    assert_eq!(
        (st, v["accepted"].clone(), v["duplicates"].clone()),
        (200, json!(0), json!(2)),
        "{v}"
    );
    let live: i64 = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM records r JOIN sources so ON so.id = r.source_id WHERE so.kind = 'browser_ext_claude'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(live, 2);
    // paired: the row says so; revoked: the token is dead
    let v = s.ok("GET", "/api/outbound", None);
    assert_eq!(way(&v, "extension")["state"], "on");
    // the row says when the extension last handed something over (agent S)
    assert!(
        way(&v, "extension")["last_used"]
            .as_i64()
            .is_some_and(|t| t > 0),
        "{v}"
    );
    assert_eq!(
        s.ok("GET", "/api/extension", None)["paired"][0]["extension_id"],
        ext
    );
    s.ok("POST", "/api/extension/revoke", None);
    let (st, _) = s.tcp(
        "/api/ext/save",
        &[("Origin", &origin), ("Authorization", &bearer)],
        &page,
    );
    assert_eq!(st, 401);
}

/// 08 §5.31 Permissions: the matrix agent × space; a sealed space takes no reading right.
#[test]
fn the_permissions_matrix_reads_and_writes() {
    let d = dir();
    let s = service(d.path());
    let now = s.state.now();
    let agent = cortex_core::ids::new_id("agt");
    let (open, sealed) = (
        cortex_core::ids::new_id("spc"),
        cortex_core::ids::new_id("spc"),
    );
    {
        let w = s.state.db().writer();
        w.execute(
            "INSERT INTO agent_clients(id, slug, display_name, kind, locality, approval, first_seen) VALUES (?1, 'invented-agent', 'Invented Agent', 'mcp', 'cloud', 'approved', ?2)",
            rusqlite::params![agent, now],
        )
        .unwrap();
        for (id, name, access) in [(&open, "Work", "all"), (&sealed, "Medical", "none")] {
            w.execute(
                "INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, ?2, lower(?2), '#FFFFFF', ?3, 'user', ?4)",
                rusqlite::params![id, name, access, now],
            )
            .unwrap();
        }
    }
    let m = s.ok("GET", "/api/permissions", None);
    let mine = |m: &Value| -> Value {
        m["clients"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "Invented Agent")
            .cloned()
            .unwrap()
    };
    assert_eq!(mine(&m)["approval"], "approved");
    assert!(m["spaces"].as_array().unwrap().len() >= 3);
    // agent S: a read through a hook is in the recall log only; the list says when it was, as
    // "What can leave this Mac" does (not "never" beside "1 entry read by your AIs")
    assert_eq!(mine(&m)["last_read_at"], Value::Null);
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO recall_log(id, client, client_id, channel, tool, latency_ms, created_at) VALUES (?1, 'invented-agent', ?2, 'hook', 'hook:UserPromptSubmit', 3, ?3)",
            rusqlite::params![cortex_core::ids::new_id("rcl"), agent, now - 5_000],
        )
        .unwrap();
    let m = s.ok("GET", "/api/permissions", None);
    assert_eq!(mine(&m)["last_read_at"], now - 5_000, "{m}");
    let out = s.ok("GET", "/api/outbound", None);
    assert_eq!(way(&out, "agents")["last_used"], now - 5_000);
    // a hook's row that names the agent by its slug only
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO recall_log(id, client, channel, tool, latency_ms, created_at) VALUES (?1, 'invented-agent', 'hook', 'hook:SessionStart', 3, ?2)",
            rusqlite::params![cortex_core::ids::new_id("rcl"), now - 1_000],
        )
        .unwrap();
    let m = s.ok("GET", "/api/permissions", None);
    assert_eq!(mine(&m)["last_read_at"], now - 1_000, "{m}");
    s.ok(
        "PUT",
        "/api/permissions",
        Some(json!({"client": agent, "space": open, "access": "write"})),
    );
    let (st, _) = s.call(
        "PUT",
        "/api/permissions",
        Some(json!({"client": agent, "space": sealed, "access": "read"})),
    );
    assert_eq!(st, 400);
    let m = s.ok("GET", "/api/permissions", None);
    assert_eq!(mine(&m)["access"][&open], "write");
}

/// 08 §5.31 General "Start at login": the launch agent appears and goes again (invented folders).
#[test]
fn start_at_login_writes_and_removes_the_launch_agent() {
    let d = dir();
    let agents = d.path().join("LaunchAgents");
    let app = d.path().join("Applications/CORTEX.app");
    crate::ship_api::apply_login_item(true, &agents, &app).unwrap();
    let plist = std::fs::read_to_string(agents.join(crate::ship_api::LOGIN_ITEM)).unwrap();
    assert!(
        plist.contains("CORTEX.app") && plist.contains("--background"),
        "{plist}"
    );
    assert!(plist.contains("<key>RunAtLoad</key><true/>"));
    crate::ship_api::apply_login_item(false, &agents, &app).unwrap();
    assert!(!agents.join(crate::ship_api::LOGIN_ITEM).exists());
    // off when it is not there: nothing to do, no error
    crate::ship_api::apply_login_item(false, &agents, &app).unwrap();
}

/// 07 §1.5, §8.7 (agent S): `POST /api/service/restart?after_update=1` copies the database to
/// `backups/pre-update-<version>.db`, keeps the newest three copies and asks the daemon to end
/// (launchd starts it again); without `after_update` no copy is made; over 127.0.0.1 nothing
/// happens.
#[test]
fn a_restart_before_an_update_copies_the_database_and_keeps_three() {
    let d = dir();
    let s = service(d.path());
    let backups = d.path().join("rec/backups");
    std::fs::create_dir_all(&backups).unwrap();
    // four copies from earlier updates, oldest first
    let day = std::time::Duration::from_secs(86_400);
    let now = std::time::SystemTime::now();
    for (i, v) in ["0.0.1", "0.0.2", "0.0.3", "0.0.4"].iter().enumerate() {
        let p = backups.join(format!("pre-update-{v}.db"));
        std::fs::write(&p, b"old").unwrap();
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(now - day * u32::try_from(10 - i).unwrap())
            .unwrap();
    }
    let woke = |s: &Service| {
        s.rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(3), s.state.gate().restart.notified())
                .await
                .is_ok()
        })
    };
    // over TCP (the page's door): refused, no copy
    let (st, _) = s.tcp(
        "/api/service/restart?after_update=1",
        &[("authorization", &format!("Bearer {}", "t".repeat(64)))],
        &json!({}),
    );
    assert_ne!(st, 200);
    let mine = backups.join(format!("pre-update-{}.db", cortex_core::VERSION));
    assert!(!mine.exists());
    // on the socket
    let v = s.ok("POST", "/api/service/restart?after_update=1", None);
    assert_eq!(v["restarting"], true, "{v}");
    assert_eq!(v["pre_update_copy"], mine.to_string_lossy().as_ref(), "{v}");
    assert!(
        std::fs::metadata(&mine).unwrap().len() > 4096,
        "a whole database"
    );
    assert!(woke(&s), "the daemon is told to end");
    let mut left: Vec<String> = std::fs::read_dir(&backups)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("pre-update-"))
        .collect();
    left.sort();
    assert_eq!(
        left,
        vec![
            "pre-update-0.0.3.db".to_string(),
            "pre-update-0.0.4.db".to_string(),
            format!("pre-update-{}.db", cortex_core::VERSION),
        ]
    );
    // a plain restart makes no copy
    std::fs::remove_file(&mine).unwrap();
    let v = s.ok("POST", "/api/service/restart", None);
    assert_eq!(v["pre_update_copy"], Value::Null, "{v}");
    assert!(!mine.exists());
    assert!(woke(&s));
}

/// Agent S (B's finding): a `cortex` call that the running service holds while it waits for the
/// person's approval says that it waits for approval, not "the CORTEX service is not running";
/// a call the service is merely slow with says it did not answer in time. A missing socket is
/// still "nobody listens".
#[cfg(unix)]
#[test]
fn a_call_held_for_approval_says_so_and_not_that_the_service_is_down() {
    use std::io::{BufRead as _, Write as _};
    let d = dir();
    for waiting in [1u64, 0] {
        let sock = d.path().join(format!("f{waiting}.sock"));
        let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        std::thread::spawn(move || {
            for c in listener.incoming() {
                let Ok(mut c) = c else { continue };
                std::thread::spawn(move || {
                    let mut first = String::new();
                    let mut r = std::io::BufReader::new(c.try_clone().unwrap());
                    r.read_line(&mut first).unwrap_or(0);
                    if first.starts_with("GET /api/status ") {
                        let body = json!({"approvals_waiting": waiting}).to_string();
                        let _ = write!(
                            c,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    } else {
                        // the held call: no answer while the client waits
                        std::thread::sleep(Duration::from_secs(5));
                    }
                });
            }
        });
        let e = client::request(
            &sock,
            "POST",
            "/api/add",
            Some(&json!({"text": "an invented note"})),
            false,
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(client::connected_but_silent(&e), "{e:?}");
        let v = client::silent_error(&sock, Duration::from_secs(30));
        let msg = v["error"]["message"].as_str().unwrap();
        assert!(!msg.contains("not running"), "{v}");
        if waiting > 0 {
            assert_eq!(v["error"]["code"], "APPROVAL_PENDING", "{v}");
            assert!(msg.contains("waiting for you to allow"), "{v}");
            assert_eq!(crate::error::ApiError::exit_code("APPROVAL_PENDING"), 5);
        } else {
            assert_eq!(v["error"]["code"], "TIMEOUT", "{v}");
            assert!(msg.contains("did not answer within 30 s"), "{v}");
        }
    }
    let gone = client::request(
        &d.path().join("none.sock"),
        "GET",
        "/api/health",
        None,
        false,
        Duration::from_millis(300),
    )
    .unwrap_err();
    assert!(!client::connected_but_silent(&gone));
    // the real service reports the count
    let s = service(d.path());
    let st = s.ok("GET", "/api/status", None);
    assert_eq!(st["approvals_waiting"], 0, "{st}");
}
