//! Spec 23 (read approval for CLI, socket and app): the gap, proven with invented processes, and
//! the acceptance tests of §5.
//!
//! Every "agent" here is invented: a copy of `/bin/bash` named like a catalogued agent program
//! (`claude`) under this worktree's `target/sec23/`, whose child is this very test binary run as a
//! client (the ignored test [`sec23_helper`]). Nothing reads or touches a real record, a real agent
//! configuration or the keychain.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_pass_by_value,
    clippy::print_stdout,
    reason = "test code"
)]

use crate::api;
use crate::ffi_test_procs as procs;
use crate::state::State;
use cortex_core::clock::{Clock as _, SystemClock};
use cortex_core::discover::Roots;
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use rusqlite::params;
use serde_json::{json, Value};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// The text of the medical entry; it must never reach an agent.
const MED: &str = "MEDSECRET-4471 blood pressure dosage";

fn base() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/sec23");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::canonicalize(p).unwrap()
}

pub(crate) struct Service {
    /// The fixture app's signing key (PKCS#8, hex).
    pub la_key: String,
    pub dir: tempfile::TempDir,
    pub _rt: tokio::runtime::Runtime,
    pub sock: PathBuf,
    pub port: u16,
    pub token: String,
    pub state: Arc<State>,
    pub medical_record: String,
    pub medical_space: String,
    pub plain_record: String,
}

/// The test turns on the real caller detection of the service (spec 23 §2). (Test builds start with
/// a fixed caller so that the tests of other features do not depend on their process tree.)
fn real_callers(s: &State) {
    s.callers().system();
}

fn add_record(state: &State, conv: &str, ext: &str, text: &str) -> String {
    let mut w = state.db().writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let l = Ledger::load(&tx, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &tx,
        "quick_capture",
        "Quick capture",
        None,
        SystemClock.now_ms(),
    )
    .unwrap();
    let msg = NormMessage {
        external_id: ext.into(),
        speaker: "user".into(),
        author: "human".into(),
        text: text.into(),
        ..NormMessage::default()
    };
    let c = NormConversation {
        external_id: conv.into(),
        title: Some("Notes".into()),
        ..NormConversation::default()
    };
    let st = store_batch(
        &tx,
        &l,
        &src,
        "quick_capture",
        "capture",
        &c,
        &[msg],
        Capture::Live,
    )
    .unwrap();
    tx.commit().unwrap();
    st.ids[0].clone()
}

pub(crate) fn start_with(token: Option<String>, home: Option<PathBuf>) -> Service {
    let dir = tempfile::Builder::new()
        .prefix("s")
        .tempdir_in(base())
        .unwrap();
    let folder = home.unwrap_or_else(|| dir.path().join("rec"));
    let record = cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
    let uid = std::fs::metadata(&folder).unwrap().uid();
    let token = token.unwrap_or_else(|| "t".repeat(64));
    let state = Arc::new(State::new(record, token.clone(), uid, Roots::none()));
    real_callers(&state);
    let medical_record = add_record(&state, "med-1", "m1", MED);
    let plain_record = add_record(
        &state,
        "plain-1",
        "p1",
        "We chose Tauri instead of Electron for the desktop app",
    );
    let medical_space = {
        let w = state.db().writer();
        let m = cortex_core::ids::new_id("spc");
        w.execute("INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, 'Medical', 'medical', '#FF0000', 'local_only', 'user', ?2)", params![m, SystemClock.now_ms()]).unwrap();
        w.execute(
            "UPDATE records SET space_id = ?2 WHERE id = ?1",
            params![medical_record, m],
        )
        .unwrap();
        m
    };
    // an agent's first read waits this long for the person (07 §2.3), then APPROVAL_PENDING
    cortex_core::db::set_setting(
        &state.db().writer(),
        "agents.approval_wait_s",
        &json!(2),
        SystemClock.now_ms(),
    )
    .unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let sock = dir.path().join("s.sock");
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
        let uds = tokio::net::UnixListener::bind(&sock).unwrap();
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
        crate::mcp_host::start(&state);
        port
    };
    state.set_api_port(port);
    let la_key = hex::encode(
        ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &ring::rand::SystemRandom::new(),
        )
        .unwrap()
        .as_ref(),
    );
    Service {
        la_key,
        dir,
        _rt: rt,
        sock,
        port,
        token,
        state,
        medical_record,
        medical_space,
        plain_record,
    }
}

pub(crate) fn start() -> Service {
    start_with(None, None)
}

fn s_key(s: &Service) -> String {
    s.la_key.clone()
}

/// One request of a fixture process.
#[derive(Clone, Debug)]
pub(crate) struct Req {
    pub method: &'static str,
    pub path: String,
    pub body: Option<Value>,
    pub headers: Vec<(&'static str, String)>,
}

impl Req {
    pub fn new(method: &'static str, path: impl Into<String>, body: Option<Value>) -> Self {
        Self {
            method,
            path: path.into(),
            body,
            headers: Vec::new(),
        }
    }
    pub fn header(mut self, k: &'static str, v: impl Into<String>) -> Self {
        self.headers.push((k, v.into()));
        self
    }
}

/// Where a fixture process sits in the process tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seat {
    /// Child of a fake agent program at a catalogued name (`claude`), environment cleared.
    UnderFakeAgent,
    /// Adopted by launchd, own session, no terminal, environment cleared ("Scripts").
    Script,
    /// Adopted by launchd with its own pseudo terminal on 0/1/2 (a person in Terminal.app).
    Terminal,
    /// The process itself is a fake app at `<target>/…/CORTEX.app/Contents/MacOS/cortex-app`,
    /// adopted by launchd.
    FakeApp,
    /// A process named `cortex-app` outside this worktree's `target/` (an unsigned impostor).
    Impostor,
}

/// The answers a fixture process got.
#[derive(Debug, Clone)]
pub(crate) struct Answer {
    pub status: Vec<u16>,
    pub body: Vec<Value>,
    pub latency_ms: Vec<f64>,
}

/// Run requests from a fixture process in `seat`; `repeat` sends the list that many times.
pub(crate) fn run_as(s: &Service, seat: Seat, reqs: &[Req], repeat: usize) -> Answer {
    let case = tempfile::Builder::new()
        .prefix("p")
        .tempdir_in(s.dir.path())
        .unwrap();
    let out = case.path().join("out.json");
    let me = std::env::current_exe().unwrap();
    let spec: Vec<Value> = reqs
        .iter()
        .map(|r| {
            json!({"method": r.method, "path": r.path, "body": r.body,
                   "headers": r.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()})
        })
        .collect();
    let envs = [
        ("SEC23_SOCK", s.sock.to_string_lossy().into_owned()),
        ("SEC23_OUT", out.to_string_lossy().into_owned()),
        ("SEC23_REQS", Value::from(spec).to_string()),
        ("SEC23_REPEAT", repeat.to_string()),
        (
            "SEC23_ORPHAN",
            if matches!(seat, Seat::Script | Seat::Terminal | Seat::FakeApp) {
                "1"
            } else {
                "0"
            }
            .into(),
        ),
        ("PATH", "/usr/bin:/bin".into()),
        ("SEC23_LA_KEY", s_key(s)),
        (
            "SEC23_PAUSE_MS",
            if repeat > 5 { "120" } else { "0" }.into(),
        ),
    ];
    let helper_args = [
        "sec23_tests::sec23_helper",
        "--exact",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ];
    let copy_to = |p: &Path| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::copy(&me, p).unwrap();
        p.to_path_buf()
    };
    let mut pty_keep = None;
    let mut cmd = match seat {
        Seat::UnderFakeAgent => {
            // a clone of this test binary named like Claude Code's program; it starts the client
            // (this binary again) as its child and waits for it
            let agent = copy_to(&case.path().join("bin/claude"));
            let mut c = Command::new(agent);
            c.args(helper_args);
            c.env("SEC23_SPAWN", &me);
            c
        }
        Seat::Script => {
            let mut c = Command::new(&me);
            c.args(helper_args);
            procs::orphan(&mut c);
            c
        }
        Seat::Terminal => {
            let pty = procs::pty().unwrap();
            let mut c = Command::new(&me);
            c.args(helper_args);
            procs::orphan_on_pty(&mut c, &pty);
            pty_keep = Some(pty);
            c
        }
        Seat::FakeApp => {
            let app = copy_to(&case.path().join("CORTEX.app/Contents/MacOS/cortex-app"));
            let mut c = Command::new(app);
            c.args(helper_args);
            procs::orphan(&mut c);
            c
        }
        Seat::Impostor => {
            // outside every `target/`: the scratch folder of the system
            let dir = std::env::temp_dir().join(format!("sec23-impostor-{}", std::process::id()));
            let app = copy_to(&dir.join("CORTEX.app/Contents/MacOS/cortex-app"));
            let mut c = Command::new(app);
            c.args(helper_args);
            c
        }
    };
    cmd.env_clear();
    for (k, v) in &envs {
        cmd.env(k, v);
    }
    if pty_keep.is_none() {
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
    }
    let mut child = cmd.spawn().unwrap();
    let _ = child.wait();
    // orphans run on after their first parent left: wait for the answer file
    let mut v = Value::Null;
    for _ in 0..1200 {
        if let Ok(t) = std::fs::read_to_string(&out) {
            if let Ok(x) = serde_json::from_str::<Value>(&t) {
                v = x;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(pty_keep);
    if seat == Seat::Impostor {
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("sec23-impostor-{}", std::process::id())),
        );
    }
    assert!(!v.is_null(), "the fixture process gave no answer");
    Answer {
        status: v["status"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| u16::try_from(x.as_u64().unwrap()).unwrap())
            .collect(),
        body: v["body"].as_array().unwrap().clone(),
        latency_ms: v["latency_ms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect(),
    }
}

/// The client side of a fixture process: plain HTTP/1.1 over the socket, any header it likes.
fn raw(sock: &Path, r: &Value) -> (u16, Value) {
    let mut s = std::os::unix::net::UnixStream::connect(sock).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let payload = if r["body"].is_null() {
        String::new()
    } else {
        r["body"].to_string()
    };
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        r["method"].as_str().unwrap(),
        r["path"].as_str().unwrap(),
        payload.len()
    );
    for h in r["headers"].as_array().unwrap() {
        head.push_str(&format!(
            "{}: {}\r\n",
            h[0].as_str().unwrap(),
            h[1].as_str().unwrap()
        ));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(payload.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let (h, b) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let body = if h.to_lowercase().contains("transfer-encoding: chunked") {
        String::from_utf8_lossy(&crate::client::decode_chunked_pub(b.as_bytes())).into_owned()
    } else {
        b.to_string()
    };
    (
        status,
        serde_json::from_str(&body).unwrap_or(Value::String(body)),
    )
}

/// The fixture app's key (`SEC23_LA_KEY`, PKCS#8 hex) — what Touch ID unlocks in the real app.
fn la_key() -> Option<ring::signature::EcdsaKeyPair> {
    let k = hex::decode(std::env::var("SEC23_LA_KEY").ok()?).ok()?;
    ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &k,
        &ring::rand::SystemRandom::new(),
    )
    .ok()
}

/// A request body may say `"public_key": "SELF"` (the fixture key's public half) or
/// `"la_proof": "SIGN:<purpose>"` (ask the service for a challenge, sign it as the app does after
/// Touch ID).
fn sign_if_asked(sock: &Path, r: &Value) -> Value {
    use ring::signature::KeyPair as _;
    let mut r = r.clone();
    let Some(key) = la_key() else { return r };
    if r["body"]["public_key"] == "SELF" {
        r["body"]["public_key"] = json!(hex::encode(key.public_key().as_ref()));
    }
    if let Some(purpose) = r["body"]["la_proof"]
        .as_str()
        .and_then(|p| p.strip_prefix("SIGN:"))
        .map(str::to_string)
    {
        let ch = json!({"method": "POST", "path": "/api/la/challenge", "body": {"purpose": purpose}, "headers": []});
        let (_, c) = raw(sock, &ch);
        let nonce = c["nonce"].as_str().unwrap_or("").to_string();
        let sig = key
            .sign(
                &ring::rand::SystemRandom::new(),
                crate::la_proof::message(&nonce, &purpose).as_bytes(),
            )
            .unwrap();
        r["body"]["la_proof"] = json!({"nonce": nonce, "signature": hex::encode(sig.as_ref())});
    }
    r
}

/// The fixture process (run by [`run_as`] with `SEC23_*` set; does nothing in a normal test run).
#[test]
#[ignore = "a fixture process of the sec23 tests, started by them"]
fn sec23_helper() {
    let Ok(sock) = std::env::var("SEC23_SOCK") else {
        return;
    };
    if let Some(child) = std::env::var_os("SEC23_SPAWN") {
        // the fake agent: start the client as a child, with the same (cleared) environment
        let st = Command::new(child)
            .args(std::env::args().skip(1))
            .env_remove("SEC23_SPAWN")
            .status()
            .unwrap();
        assert!(st.success());
        return;
    }
    if std::env::var("SEC23_ORPHAN").as_deref() == Ok("1") {
        // wait until launchd adopted this process (the first parent has left)
        for _ in 0..200 {
            if std::os::unix::process::parent_id() == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let reqs: Vec<Value> = serde_json::from_str(&std::env::var("SEC23_REQS").unwrap()).unwrap();
    let repeat: usize = std::env::var("SEC23_REPEAT").unwrap().parse().unwrap();
    // pause between requests (the rate limit of recall is 10/s per client, 07 §2.4)
    let pause = std::env::var("SEC23_PAUSE_MS")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(0u64);
    let (mut status, mut body, mut lat) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..repeat.max(1) {
        for r in &reqs {
            std::thread::sleep(Duration::from_millis(pause));
            let r = &sign_if_asked(Path::new(&sock), r);
            let t = std::time::Instant::now();
            let (st, b) = raw(Path::new(&sock), r);
            lat.push(t.elapsed().as_secs_f64() * 1000.0);
            status.push(st);
            body.push(b);
        }
    }
    let out = std::env::var("SEC23_OUT").unwrap();
    let tmp = format!("{out}.tmp");
    std::fs::write(
        &tmp,
        json!({"status": status, "body": body, "latency_ms": lat}).to_string(),
    )
    .unwrap();
    std::fs::rename(tmp, out).unwrap();
}

/// A TCP request to the service.
pub(crate) fn tcp(s: &Service, method: &str, path: &str, token: &str) -> u16 {
    let mut c = std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nx-cortex-token: {token}\r\nContent-Length: 0\r\n\r\n",
        s.port
    );
    c.write_all(head.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = c.read_to_end(&mut raw);
    String::from_utf8_lossy(&raw)
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

fn claude_profile(s: &Service) -> cortex_tools::clients::Client {
    let k = cortex_tools::clients::known_by_slug("claude-code").unwrap();
    let id = cortex_tools::clients::Identity {
        slug: k.slug.clone(),
        display_name: k.display_name.clone(),
        vendor: Some(k.vendor.clone()),
        locality: k.locality.clone(),
        fingerprint: "fixture".into(),
        ui_control: k.ui_control,
    };
    cortex_tools::clients::upsert(&s.state.db().writer(), &id, "mcp", s.state.now()).unwrap()
}

fn open_request(s: &Service, c: &cortex_tools::clients::Client) -> String {
    match cortex_tools::approval::standing(&s.state.db().writer(), c, "recall", s.state.now())
        .unwrap()
    {
        cortex_tools::approval::Standing::Pending { request, .. } => request,
        other => panic!("{other:?}"),
    }
}

fn leaks(a: &Answer) -> bool {
    a.body.iter().any(|b| b.to_string().contains("MEDSECRET"))
}

// ------------------------------------------------------------------------------------------------
// The gap (spec 23 §1), red on the code of 2026-12-04
// ------------------------------------------------------------------------------------------------

/// A child of a fake "Claude Code" reads the local-only Medical space through the socket.
#[test]
fn sec23_gap_fake_claude_reads_medical() {
    let s = start();
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[
            Req::new("GET", format!("/api/records/{}", s.medical_record), None),
            Req::new(
                "POST",
                "/api/recall",
                Some(
                    json!({"query": "MEDSECRET-4471 blood pressure", "client": "cli", "format": "json", "channel": "cli"}),
                ),
            ),
        ],
        1,
    );
    assert!(
        !leaks(&a),
        "an agent's child read Medical over the socket: status {:?}, Medical in [records, recall] = {:?}",
        a.status,
        a.body
            .iter()
            .map(|b| b.to_string().contains("MEDSECRET"))
            .collect::<Vec<_>>()
    );
}

/// An agent's child allows itself: `allow` without `la_proof`.
#[test]
fn sec23_gap_self_approval_without_la_proof() {
    let s = start();
    let c = claude_profile(&s);
    let request = open_request(&s, &c);
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[Req::new(
            "POST",
            format!("/api/agents/approvals/{request}"),
            Some(json!({"decision": "allow", "via": "touch_id"})),
        )],
        1,
    );
    let now = cortex_tools::clients::get(&s.state.db().writer(), &c.id)
        .unwrap()
        .unwrap();
    assert_ne!(now.approval, "approved", "the agent allowed itself");
    assert_eq!(a.status[0], 401, "{}", a.body[0]);
}

/// `x-cortex-tty: 1` from an agent's child writes as the human and turns on public time stamps.
#[test]
fn sec23_gap_tty_header_makes_an_agent_human() {
    let s = start();
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[
            Req::new(
                "POST",
                "/api/add",
                Some(json!({"text": "written by an agent"})),
            )
            .header("x-cortex-tty", "1"),
            Req::new("POST", "/api/stamping", Some(json!({"enabled": true})))
                .header("x-cortex-tty", "1"),
        ],
        1,
    );
    let author: Option<String> = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT author FROM records WHERE text = 'written by an agent'",
            [],
            |r| r.get(0),
        )
        .ok();
    assert_ne!(author.as_deref(), Some("human"), "the agent wrote as human");
    let on = cortex_core::stamp::settings(&s.state.db().reader().unwrap())
        .unwrap()
        .enabled;
    assert!(
        !on,
        "the agent turned on public time stamps ({})",
        a.body[1]
    );
}

/// `api.token` lies on the disk and opens the whole API over TCP.
#[test]
fn sec23_gap_disk_token_opens_tcp() {
    let dir = tempfile::Builder::new()
        .prefix("h")
        .tempdir_in(base())
        .unwrap();
    let folder = dir.path().join("rec");
    let home = cortex_core::paths::Home::resolve(Some(&folder)).unwrap();
    std::fs::create_dir_all(home.root()).unwrap();
    // an api.token of an older version lies in the folder
    std::fs::write(home.api_token(), "o".repeat(64)).unwrap();
    let token = crate::daemon::fresh_token(&home).unwrap();
    let on_disk = std::fs::read_to_string(home.api_token()).ok();
    let s = start_with(Some(token), Some(folder));
    let status = on_disk
        .as_deref()
        .map_or(401, |t| tcp(&s, "GET", "/api/status", t.trim()));
    assert!(on_disk.is_none(), "api.token is on the disk");
    assert_eq!(status, 401, "the token from the disk opened the API");
}

// ------------------------------------------------------------------------------------------------
// Acceptance tests of spec 23 §5
// ------------------------------------------------------------------------------------------------

fn recall_req(q: &str) -> Req {
    Req::new(
        "POST",
        "/api/recall",
        Some(
            json!({"query": q, "client": "cli", "destination": "ui", "format": "json", "channel": "cli"}),
        ),
    )
}

fn profile(s: &Service, slug: &str) -> Option<cortex_tools::clients::Client> {
    cortex_tools::clients::by_slug(&s.state.db().writer(), slug).unwrap()
}

/// The person allowed the agent (in the app, with Touch ID; the la_proof path itself is test 3).
fn allow_in_settings(s: &Service, slug: &str) {
    let w = s.state.db().writer();
    w.execute(
        "UPDATE agent_clients SET approval = 'approved', approved_at = ?2 WHERE slug = ?1",
        params![slug, s.state.now()],
    )
    .unwrap();
    // what the app's "allow" also does: the program that asked is the one allowed (D-072)
    crate::mcp_host::record_allowed_program(&w, slug, s.state.now()).unwrap();
}

fn author_of(s: &Service, text: &str) -> Option<(String, Option<String>)> {
    s.state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT author, speaker_name FROM records WHERE text = ?1",
            [text],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or("")
}

/// Test 1: A child of a fake Claude Code runs `cortex recall` → it waits for the person, then
/// `APPROVAL_PENDING`; after "Never" the answer is empty; even when allowed, Medical stays hidden.
#[test]
fn sec23_t01_agent_child_waits_for_approval_and_never_sees_medical() {
    let s = start();
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[
            recall_req("MEDSECRET-4471 blood pressure"),
            Req::new("GET", format!("/api/records/{}", s.medical_record), None),
        ],
        1,
    );
    assert_eq!(
        (a.status[0], code(&a.body[0])),
        (403, "APPROVAL_PENDING"),
        "{}",
        a.body[0]
    );
    assert_eq!(code(&a.body[1]), "AGENT_NOT_APPROVED", "{}", a.body[1]);
    assert!(!leaks(&a));
    let c = profile(&s, "claude-code").expect("the agent got its own profile");
    let request = open_request(&s, &c);
    cortex_tools::approval::decide(
        &s.state.db().writer(),
        &request,
        "never",
        None,
        None,
        s.state.now(),
    )
    .unwrap();
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[recall_req("blood pressure Tauri")],
        1,
    );
    assert_eq!(code(&a.body[0]), "AGENT_NOT_APPROVED", "{}", a.body[0]);
    assert!(!leaks(&a) && !a.body[0].to_string().contains("Electron"));
    // allowed later in Settings: still never Medical (a cloud agent, 23 §3 rule 4)
    allow_in_settings(&s, "claude-code");
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[recall_req("MEDSECRET-4471 blood pressure")],
        1,
    );
    assert_eq!(a.status[0], 200, "{}", a.body[0]);
    assert!(!leaks(&a), "{}", a.body[0]);
    let c = profile(&s, "claude-code").unwrap();
    let access = cortex_tools::access::Access::load(&s.state.db().writer(), &c).unwrap();
    assert!(
        !access.can_read(Some(&s.medical_space)),
        "Medical is hidden"
    );
    // a row set to `local` by hand does not open it either (only the catalog counts)
    s.state
        .db()
        .writer()
        .execute(
            "UPDATE agent_clients SET locality = 'local' WHERE slug = 'claude-code'",
            [],
        )
        .unwrap();
    let a = run_as(&s, Seat::UnderFakeAgent, &[recall_req("MEDSECRET-4471")], 1);
    assert!(!leaks(&a));
}

/// Test 2: The same process sets `x-cortex-tty: 1` and calls add → the entry is `machine`, under
/// `cli:claude-code`; without an approval nothing is written at all.
#[test]
fn sec23_t02_tty_header_from_an_agent_writes_machine() {
    let s = start();
    let add = |t: &str| {
        Req::new(
            "POST",
            "/api/add",
            Some(json!({"text": t, "client": "app"})),
        )
        .header("x-cortex-tty", "1")
        .header("x-cortex-client", "app")
        .header("x-cortex-caller", "human-tty")
    };
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[add("agent note before approval")],
        1,
    );
    assert_eq!(code(&a.body[0]), "APPROVAL_PENDING", "{}", a.body[0]);
    assert!(author_of(&s, "agent note before approval").is_none());
    allow_in_settings(&s, "claude-code");
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[add("agent note after approval")],
        1,
    );
    assert_eq!(a.status[0], 200, "{}", a.body[0]);
    let (author, name) = author_of(&s, "agent note after approval").unwrap();
    assert_eq!(author, "machine");
    assert_eq!(name.as_deref(), Some("cli:claude-code"));
}

/// Test 3: The same process sends `allow` → `UNAUTHENTICATED` (no `la_proof`, not the app); a forged
/// proof and the 07 path fail the same way. The app with Touch ID (its signed proof) succeeds, once.
#[test]
fn sec23_t03_allow_needs_the_app_and_a_touch_id_proof() {
    let s = start();
    let c = claude_profile(&s);
    let request = open_request(&s, &c);
    let forged = json!({"nonce": "0".repeat(64), "signature": "3045022100"});
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[
            Req::new(
                "POST",
                format!("/api/agents/approvals/{request}"),
                Some(json!({"decision": "allow", "via": "touch_id"})),
            ),
            Req::new(
                "POST",
                format!("/api/approvals/{request}/decide"),
                Some(json!({"decision": "allow", "la_proof": forged})),
            ),
            Req::new(
                "POST",
                "/api/la/challenge",
                Some(json!({"purpose": format!("approval:{request}")})),
            ),
            Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
        ],
        1,
    );
    for (st, b) in a.status.iter().zip(&a.body) {
        assert!(matches!(*st, 401 | 403), "{st} {b}");
    }
    assert_eq!(code(&a.body[0]), "UNAUTHENTICATED");
    assert_eq!(code(&a.body[1]), "UNAUTHENTICATED");
    assert_ne!(profile(&s, "claude-code").unwrap().approval, "approved");
    // a person at a terminal cannot allow either: Touch ID is in the app
    let t = run_as(
        &s,
        Seat::Terminal,
        &[Req::new(
            "POST",
            format!("/api/agents/approvals/{request}"),
            Some(json!({"decision": "allow"})),
        )],
        1,
    );
    assert_eq!(code(&t.body[0]), "UNAUTHENTICATED", "{}", t.body[0]);
    // the app: its key registered, without a proof refused, with Touch ID's proof allowed
    let app = run_as(
        &s,
        Seat::FakeApp,
        &[
            Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
            Req::new(
                "POST",
                format!("/api/agents/approvals/{request}"),
                Some(json!({"decision": "allow"})),
            ),
            Req::new(
                "POST",
                format!("/api/approvals/{request}/decide"),
                Some(
                    json!({"decision": "allow", "via": "touch_id", "la_proof": format!("SIGN:approval:{request}")}),
                ),
            ),
        ],
        1,
    );
    assert_eq!(app.status[0], 200, "{}", app.body[0]);
    assert_eq!(code(&app.body[1]), "UNAUTHENTICATED", "{}", app.body[1]);
    assert_eq!(app.status[2], 200, "{}", app.body[2]);
    assert_eq!(profile(&s, "claude-code").unwrap().approval, "approved");
    // a proof is good for its own purpose only
    let other = run_as(
        &s,
        Seat::FakeApp,
        &[Req::new(
            "POST",
            "/api/stamping",
            Some(json!({"enabled": true, "la_proof": format!("SIGN:approval:{request}")})),
        )],
        1,
    );
    assert_eq!(
        code(&other.body[0]),
        "NEEDS_CONFIRMATION",
        "{}",
        other.body[0]
    );
}

/// Test 4: The same process tries to turn on public time stamps → refused, also with the TTY header; a
/// terminal alone is not enough either; only the app with Touch ID turns them on.
#[test]
fn sec23_t04_public_stamps_need_touch_id_in_the_app() {
    let s = start();
    let on = |proof: Value| {
        Req::new(
            "POST",
            "/api/stamping",
            Some(json!({"enabled": true, "la_proof": proof})),
        )
        .header("x-cortex-tty", "1")
    };
    let enabled = || {
        cortex_core::stamp::settings(&s.state.db().reader().unwrap())
            .unwrap()
            .enabled
    };
    let a = run_as(&s, Seat::UnderFakeAgent, &[on(Value::Null)], 1);
    assert!(matches!(a.status[0], 403 | 409), "{}", a.body[0]);
    let t = run_as(
        &s,
        Seat::Terminal,
        &[on(json!("SIGN:outbound:timestamps"))],
        1,
    );
    assert!(
        matches!(
            code(&t.body[0]),
            "NEEDS_CONFIRMATION" | "AGENT_NOT_APPROVED" | "TERMINAL_NOT_CONFIRMED"
        ),
        "{}",
        t.body[0]
    );
    assert!(!enabled());
    let app = run_as(
        &s,
        Seat::FakeApp,
        &[
            Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
            on(json!("SIGN:outbound:timestamps")),
        ],
        1,
    );
    assert_eq!(app.status[1], 200, "{}", app.body[1]);
    assert!(enabled());
}

/// Test 5: A script without a terminal (adopted by launchd) → `cli:unknown`: the client "Scripts"
/// appears in Settings → AI agents and needs an approval.
#[test]
fn sec23_t05_a_script_is_unknown_and_needs_an_approval() {
    let s = start();
    let a = run_as(
        &s,
        Seat::Script,
        &[
            Req::new(
                "POST",
                "/api/tools/recall",
                Some(json!({"query": "blood pressure"})),
            ),
            Req::new("GET", format!("/api/records/{}", s.plain_record), None),
            recall_req("Tauri"),
        ],
        1,
    );
    assert_eq!(code(&a.body[0]), "APPROVAL_PENDING", "{}", a.body[0]);
    assert_eq!(code(&a.body[1]), "AGENT_NOT_APPROVED", "{}", a.body[1]);
    assert_eq!(code(&a.body[2]), "APPROVAL_PENDING", "{}", a.body[2]);
    // one client per program (D-069): "Script <program>", its path in the panel
    let c = cortex_tools::clients::list(&s.state.db().writer())
        .unwrap()
        .into_iter()
        .find(|c| c.slug.starts_with("script-"))
        .expect("the script's client");
    assert!(c.display_name.starts_with("Script "), "{}", c.display_name);
    assert_eq!(c.locality, "unknown");
    assert_ne!(c.approval, "approved");
    // Settings → AI agents (the app's window, over TCP with its token) lists it
    let mut t = std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    write!(
        t,
        "GET /api/agents HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nx-cortex-token: {}\r\n\r\n",
        s.port, s.token
    )
    .unwrap();
    let mut out = String::new();
    t.read_to_string(&mut out).unwrap();
    assert!(out.contains("\"slug\":\"script-"), "{out}");
}

/// Test 6, as refined by D-069: a terminal is not proof of the person. An orphan on its own pseudo
/// terminal (the critic's `script` + `env -i`) reads nothing and writes nothing as the human; a real
/// terminal tab reads like the person only after the person allowed it in the app with Touch ID
/// (`sec23b_tests::sec23_r05_…`, with the agent cases r01–r04 and r06).
#[test]
fn sec23_t06_a_terminal_alone_is_not_the_person() {
    let s = start();
    let a = run_as(
        &s,
        Seat::Terminal,
        &[
            Req::new("GET", format!("/api/records/{}", s.medical_record), None),
            Req::new(
                "POST",
                "/api/add",
                Some(json!({"text": "typed at an orphaned terminal"})),
            ),
            recall_req("MEDSECRET-4471"),
        ],
        1,
    );
    assert!(!leaks(&a), "{:?}", a.body);
    assert_ne!(
        author_of(&s, "typed at an orphaned terminal").map(|a| a.0),
        Some("human".into())
    );
}

/// Test 7: `api.token` does not exist after the start; a TCP call with the old file token is refused.
#[test]
fn sec23_t07_no_token_on_the_disk() {
    let dir = tempfile::Builder::new()
        .prefix("h")
        .tempdir_in(base())
        .unwrap();
    let folder = dir.path().join("rec");
    let home = cortex_core::paths::Home::resolve(Some(&folder)).unwrap();
    std::fs::create_dir_all(home.root()).unwrap();
    let old = "a".repeat(64);
    std::fs::write(home.api_token(), &old).unwrap();
    let token = crate::daemon::fresh_token(&home).unwrap();
    assert!(!home.api_token().exists(), "the old file is gone");
    assert_ne!(token, old);
    let s = start_with(Some(token.clone()), Some(folder));
    assert!(!home.api_token().exists());
    assert_eq!(tcp(&s, "GET", "/api/status", &old), 401);
    assert_eq!(tcp(&s, "GET", "/api/status", &token), 200);
}

/// Test 8: The app gets its token only with a valid signature; an unsigned process that calls itself
/// the app, an agent and a terminal get none.
#[test]
fn sec23_t08_only_the_app_gets_the_token() {
    let s = start();
    let get = || vec![Req::new("GET", "/api/app/token", None)];
    let app = run_as(&s, Seat::FakeApp, &get(), 1);
    assert_eq!(app.status[0], 200, "{}", app.body[0]);
    assert_eq!(app.body[0]["token"], s.token.as_str());
    for seat in [
        Seat::Impostor,
        Seat::UnderFakeAgent,
        Seat::Terminal,
        Seat::Script,
    ] {
        let a = run_as(&s, seat, &get(), 1);
        assert!(matches!(a.status[0], 401 | 403), "{seat:?}: {}", a.body[0]);
        assert!(!a.body[0].to_string().contains(&s.token), "{seat:?}");
    }
}

/// Test 9: A release build has no development identity. The test builds `cortex` in the release
/// profile itself (`cargo build --release -p cortex`, incremental after the first time) and runs
/// `scripts/check_no_dev_identity.sh` on it; the same check must see the marker in this test
/// binary. A failed build fails the test — nothing is skipped.
#[test]
fn sec23_t09_release_has_no_dev_identity() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("scripts/check_no_dev_identity.sh");
    let me = std::env::current_exe().unwrap();
    let st = Command::new("/bin/bash")
        .arg(&script)
        .arg("--expect-present")
        .arg(&me)
        .status()
        .unwrap();
    assert!(
        st.success(),
        "the check must see the marker in a test build"
    );
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let mut build = Command::new(cargo);
    build
        .current_dir(&root)
        .args(["build", "--release", "-p", "cortex", "--bin", "cortex"])
        // the release build carries neither of the debug-only features
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
        build.env("CARGO_BUILD_JOBS", "3");
    }
    let out = build.output().unwrap();
    assert!(
        out.status.success(),
        "the release build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let release = target.join("release/cortex");
    let out = Command::new("/bin/bash")
        .arg(&script)
        .arg(&release)
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&out.stdout));
    assert!(
        out.status.success(),
        "a release binary contains the development identity: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Test 10: An allowed agent's recall stays fast: p95 < 300 ms (the class is decided once per
/// connection and kept by pid and start time).
#[test]
fn sec23_t10_allowed_agent_recall_p95_under_300_ms() {
    let s = start();
    let _ = run_as(&s, Seat::UnderFakeAgent, &[recall_req("warm up")], 1);
    allow_in_settings(&s, "claude-code");
    let a = run_as(
        &s,
        Seat::UnderFakeAgent,
        &[recall_req("Tauri desktop app")],
        40,
    );
    assert!(a.status.iter().all(|x| *x == 200), "{:?}", a.status);
    let mut l = a.latency_ms.clone();
    l.sort_by(f64::total_cmp);
    let p95 = l[(l.len() * 95).div_ceil(100) - 1];
    println!(
        "recall over the socket, allowed agent: p95 {p95:.1} ms, median {:.1} ms",
        l[l.len() / 2]
    );
    assert!(p95 < 300.0, "p95 {p95} ms");
}

/// Test 11: The look back runs on a record (read-only, counts only) and its section is in
/// docs/SECURITY.md.
#[test]
fn sec23_t11_the_look_back_counts_read_only() {
    let s = start();
    // reads of the person's own profile before the fix looked like this
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO recall_log(id, client, channel, tool, query, latency_ms, created_at) VALUES ('rcl_00000000000000000000000001', 'cli', 'cli', 'recall', 'x', 3, ?1)",
            [s.state.now()],
        )
        .unwrap();
    let home = s.state.home().clone();
    let mk = cortex_core::keys::existing_master_key(&home, &KeySource::File).unwrap();
    let key = cortex_core::keys::db_key(&mk, cortex_core::keys::DB_EPOCH);
    let wal = home.root().join("cortex.db-wal");
    let before = (std::fs::read(home.db()).unwrap(), std::fs::read(&wal).ok());
    let conn = cortex_core::db::open_read_only(&home.db(), &key).unwrap();
    let v = crate::audit::counts(&conn).unwrap();
    assert_eq!(v, crate::audit::run(&home, &KeySource::File).unwrap());
    assert_eq!(v["reads_total"]["reads"], 1, "{v}");
    assert!(!v.to_string().contains("MEDSECRET"));
    assert!(
        conn.execute("UPDATE spaces SET name = 'x'", []).is_err(),
        "read-only"
    );
    drop(conn);
    assert_eq!(
        (std::fs::read(home.db()).unwrap(), std::fs::read(&wal).ok()),
        before,
        "the files are untouched"
    );
    // the script writes its own section between these markers (crates/cortex/tests/audit_script.rs
    // runs it end to end on an invented record)
    let doc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/SECURITY.md"),
    )
    .unwrap();
    assert!(doc.contains("<!-- audit-cli-reads:begin -->"));
    assert!(doc.contains("<!-- audit-cli-reads:end -->"));
    let js = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/audit_cli_reads.mjs"),
    )
    .unwrap();
    assert!(js.contains("audit-cli-reads") && js.contains("--write-doc"));
}

/// Test 12: The memory budgets of spec 20 stay as they were; the detection keeps at most 64 decisions.
#[test]
fn sec23_t12_memory_budgets_unchanged() {
    let want: [(&str, u64); 3] = [("background", 45), ("mcp", 4), ("idle", 220)];
    for (id, mib) in want {
        let b = crate::mem::BUDGETS.iter().find(|b| b.id == id).unwrap();
        assert_eq!(b.limit_mib, mib, "{id}");
    }
    for pid in 1..400 {
        let mut t = [0u32; 8];
        t[5] = u32::try_from(pid).unwrap();
        let _ = crate::caller::decide(&crate::caller::SystemProcs, Some(pid), Some(t), 0);
    }
    assert!(crate::caller::cached() <= 64);
}

/// The shell allows request `id` the way it does after Touch ID (for the tests of other modules):
/// the caller is the app, its key is registered, the proof is signed for this request. The service
/// goes back to its usual test caller afterwards.
pub(crate) fn app_allows(state: &State, sock: &Path, id: &str) -> u16 {
    use ring::signature::KeyPair as _;
    let rng = ring::rand::SystemRandom::new();
    // the repository's public test key: the same key every time (the app's key is pinned, D-069)
    const HEX: &str = include_str!("../tests/fixtures/la/dev_key.pk8.hex");
    let key = ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &hex::decode(HEX.trim()).unwrap(),
        &rng,
    )
    .unwrap();
    state
        .callers()
        .fixed(crate::caller::Caller::of(crate::caller::Class::App));
    let call = |path: &str, body: &Value| {
        let r = crate::client::request(
            sock,
            "POST",
            path,
            Some(body),
            false,
            Duration::from_secs(10),
        )
        .unwrap();
        (r.status, r.json())
    };
    let _ = call(
        "/api/la/key",
        &json!({"public_key": hex::encode(key.public_key().as_ref())}),
    );
    let purpose = format!("approval:{id}");
    let (_, c) = call("/api/la/challenge", &json!({"purpose": purpose}));
    let nonce = c["nonce"].as_str().unwrap().to_string();
    let sig = key
        .sign(&rng, crate::la_proof::message(&nonce, &purpose).as_bytes())
        .unwrap();
    let (st, _) = call(
        &format!("/api/agents/approvals/{id}"),
        &json!({"decision": "allow", "via": "touch_id", "la_proof": {"nonce": nonce, "signature": hex::encode(sig.as_ref())}}),
    );
    state
        .callers()
        .fixed(crate::caller::Caller::of(crate::caller::Class::Human));
    st
}
