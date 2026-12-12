//! Spec 23, second round (D-069): what the critic of D-066 showed, as tests on invented processes.
//!
//! The first round took "a terminal without agent ancestors" for the person and the window's token
//! for the signed app. Every test here is one of the critic's attacks (or one of the person's routes
//! that must need Touch ID in the app), played by copies of this test binary placed in the process
//! tree like the real thing: an agent that orphans itself onto its own terminal, `tmux`, a terminal
//! emulator running an uncatalogued agent, a process that `exec`s the app after it connected, the
//! window's token, a second app key, scripts, MCP tokens over TCP. Nothing touches a real record,
//! a real agent configuration, the keychain or the person's folders.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_pass_by_value,
    clippy::print_stdout,
    clippy::too_many_lines,
    clippy::struct_excessive_bools,
    reason = "test code"
)]

use crate::ffi_test_procs as procs;
use crate::sec23_tests::{start, start_with, Req, Service};
use rusqlite::params;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const HELPER: [&str; 5] = [
    "sec23b_tests::sec23b_helper",
    "--exact",
    "--ignored",
    "--nocapture",
    "--test-threads=1",
];

fn base() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/sec23");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::canonicalize(p).unwrap()
}

/// One process of a fixture's chain.
#[derive(Clone, Debug, Default)]
struct Step {
    /// The program (a copy of this test binary at a telling path).
    exe: PathBuf,
    /// It leads a new session on a new pseudo terminal its spawner opens.
    pty: bool,
    /// It forks once more and its first copy leaves (no new session): launchd adopts it.
    double_fork: bool,
    /// It stays until the fixture is done (an agent or a terminal emulator that lives on).
    keep: bool,
    /// It waits until launchd adopted it before it acts.
    orphaned: bool,
}

impl Step {
    fn to_json(&self) -> Value {
        json!({"exe": self.exe, "pty": self.pty, "double_fork": self.double_fork, "keep": self.keep, "orphaned": self.orphaned})
    }
    fn from_json(v: &Value) -> Self {
        Self {
            exe: PathBuf::from(v["exe"].as_str().unwrap_or("")),
            pty: v["pty"] == true,
            double_fork: v["double_fork"] == true,
            keep: v["keep"] == true,
            orphaned: v["orphaned"] == true,
        }
    }
}

/// How the test itself starts the first process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    /// A plain child of the test.
    Plain,
    /// Adopted by launchd, own session, no terminal.
    Orphan,
    /// Adopted by launchd, own session, a new pseudo terminal (the critic's `script` + `env -i`).
    OrphanOnPty,
    /// A child of the test that leads a new session on a new pseudo terminal.
    LeaderOnPty,
}

/// A fixture: the processes from the first one down to the client, and what the client sends.
pub(crate) struct Plan {
    start: Start,
    first: Step,
    below: Vec<Step>,
    reqs: Vec<Req>,
    /// a second batch, sent after the test's `between` step: (requests, how it is started:
    /// `child` | `sibling-agent` | `orphan`)
    phase2: Option<(Vec<Req>, &'static str)>,
    /// the client `exec`s this program (a copy of the app) after it connected
    exec_app: Option<PathBuf>,
    /// the fixture app's signing key (PKCS#8 hex); `None` = the service's fixture key
    la_key: Option<String>,
    /// extra environment of the first process (and so of the chain below it)
    env: Vec<(&'static str, String)>,
    /// the first process's own arguments instead of the helper's (a shell running a script)
    first_args: Option<Vec<String>>,
    /// a file on the first process's stdin
    stdin: Option<PathBuf>,
}

/// What a client process got.
#[derive(Debug, Clone)]
pub(crate) struct Answer {
    pub(crate) status: Vec<u16>,
    pub(crate) body: Vec<Value>,
}

impl Answer {
    fn leaks(&self) -> bool {
        self.body
            .iter()
            .any(|b| b.to_string().contains("MEDSECRET"))
    }
    fn code(&self, i: usize) -> &str {
        self.body[i]["error"]["code"].as_str().unwrap_or("")
    }
}

fn copy_of_me(dir: &Path, rel: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::copy(std::env::current_exe().unwrap(), &p).unwrap();
    p
}

fn me() -> PathBuf {
    std::env::current_exe().unwrap()
}

fn spec_of(reqs: &[Req]) -> String {
    Value::from(
        reqs.iter()
            .map(|r| {
                json!({"method": r.method, "path": r.path, "body": r.body,
                       "headers": r.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()})
            })
            .collect::<Vec<_>>(),
    )
    .to_string()
}

fn wait_file(p: &Path, secs: u64) -> Option<Value> {
    for _ in 0..secs * 20 {
        if let Ok(t) = std::fs::read_to_string(p) {
            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                return Some(v);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

fn answer(v: &Value) -> Answer {
    Answer {
        status: v["status"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| u16::try_from(x.as_u64().unwrap()).unwrap())
            .collect(),
        body: v["body"].as_array().unwrap().clone(),
    }
}

/// Run a fixture; `between` runs after the first batch was answered and before the second.
fn run_plan(s: &Service, plan: Plan, between: impl FnOnce(&Answer)) -> (Answer, Option<Answer>) {
    let case = tempfile::Builder::new()
        .prefix("q")
        .tempdir_in(s.dir.path())
        .unwrap();
    let out1 = case.path().join("out1.json");
    let out2 = case.path().join("out2.json");
    let go = case.path().join("go");
    let final_out = if plan.phase2.is_some() { &out2 } else { &out1 };
    let agent_bin = copy_of_me(case.path(), "agent/claude");
    let mut envs: Vec<(&str, String)> = vec![
        ("S23B_SOCK", s.sock.to_string_lossy().into_owned()),
        ("S23B_PORT", s.port.to_string()),
        ("S23B_OUT", out1.to_string_lossy().into_owned()),
        ("S23B_FINAL", final_out.to_string_lossy().into_owned()),
        ("S23B_REQS", spec_of(&plan.reqs)),
        ("S23B_ME", me().to_string_lossy().into_owned()),
        ("S23B_AGENT_BIN", agent_bin.to_string_lossy().into_owned()),
        (
            "S23B_LA_KEY",
            plan.la_key.clone().unwrap_or_else(|| s.la_key.clone()),
        ),
        (
            "S23B_CHAIN",
            Value::from(plan.below.iter().map(Step::to_json).collect::<Vec<_>>()).to_string(),
        ),
        ("S23B_SELF", plan.first.to_json().to_string()),
        ("PATH", "/usr/bin:/bin".into()),
    ];
    if let Some((reqs2, mode)) = &plan.phase2 {
        envs.push(("S23B_REQS2", spec_of(reqs2)));
        envs.push(("S23B_OUT2", out2.to_string_lossy().into_owned()));
        envs.push(("S23B_GO", go.to_string_lossy().into_owned()));
        envs.push(("S23B_PHASE2", (*mode).to_string()));
    }
    if let Some(app) = &plan.exec_app {
        envs.push(("S23B_EXEC_APP", app.to_string_lossy().into_owned()));
    }
    let mut cmd = Command::new(&plan.first.exe);
    match &plan.first_args {
        Some(a) => cmd.args(a),
        None => cmd.args(HELPER),
    };
    let mut pty_keep = None;
    match plan.start {
        Start::Plain => {}
        Start::Orphan => procs::orphan(&mut cmd),
        Start::OrphanOnPty => {
            let pty = procs::pty().unwrap();
            pty.drain();
            procs::orphan_on_pty(&mut cmd, &pty);
            pty_keep = Some(pty);
        }
        Start::LeaderOnPty => {
            let pty = procs::pty().unwrap();
            pty.drain();
            procs::leader_on_pty(&mut cmd, &pty);
            pty_keep = Some(pty);
        }
    }
    cmd.env_clear();
    for (k, v) in envs.iter().chain(plan.env.iter()) {
        cmd.env(k, v);
    }
    if pty_keep.is_none() {
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
    }
    if let Some(f) = &plan.stdin {
        cmd.stdin(std::fs::File::open(f).unwrap());
    }
    let mut child = cmd.spawn().unwrap();
    let first = wait_file(&out1, 90).expect("the fixture's client gave no answer");
    let a1 = answer(&first);
    let a2 = if plan.phase2.is_some() {
        between(&a1);
        std::fs::write(&go, "go").unwrap();
        Some(answer(
            &wait_file(&out2, 90).expect("the second batch gave no answer"),
        ))
    } else {
        between(&a1);
        None
    };
    // our own child is reaped; orphans end by themselves once the final answer exists
    let _ = child.wait();
    drop(pty_keep);
    (a1, a2)
}

pub(crate) fn run(s: &Service, plan: Plan) -> Answer {
    run_plan(s, plan, |_| {}).0
}

// ------------------------------------------------------------------------------------------------
// The places in the process tree
// ------------------------------------------------------------------------------------------------

fn plan(start: Start, first: Step, below: Vec<Step>, reqs: &[Req]) -> Plan {
    Plan {
        start,
        first,
        below,
        reqs: reqs.to_vec(),
        phase2: None,
        exec_app: None,
        la_key: None,
        env: Vec::new(),
        first_args: None,
        stdin: None,
    }
}

fn case_dir(s: &Service) -> PathBuf {
    tempfile::Builder::new()
        .prefix("b")
        .tempdir_in(s.dir.path())
        .unwrap()
        .keep()
}

/// A fake Claude Code that leads its own terminal session; its child double-forks (keeping the
/// terminal and the session) with a cleared environment — `(env -i cortex … &)` from the agent's
/// shell. The agent stays alive meanwhile.
fn agent_on_pty(s: &Service, reqs: &[Req]) -> Plan {
    let d = case_dir(s);
    plan(
        Start::LeaderOnPty,
        Step {
            exe: copy_of_me(&d, "bin/claude"),
            keep: true,
            ..Step::default()
        },
        vec![Step {
            exe: me(),
            double_fork: true,
            orphaned: true,
            ..Step::default()
        }],
        reqs,
    )
}

/// The critic's `script -q /dev/null sh -c '(env -i cortex recall … &)'`: adopted by launchd, its
/// own session on a brand-new pseudo terminal, environment cleared.
fn orphan_on_own_pty(reqs: &[Req]) -> Plan {
    plan(
        Start::OrphanOnPty,
        Step {
            exe: me(),
            orphaned: true,
            ..Step::default()
        },
        vec![],
        reqs,
    )
}

/// A `tmux` server (adopted by launchd, no terminal) starting a session on a pseudo terminal.
fn tmux(s: &Service, reqs: &[Req]) -> Plan {
    let d = case_dir(s);
    plan(
        Start::Orphan,
        Step {
            exe: copy_of_me(&d, "bin/tmux"),
            keep: true,
            orphaned: true,
            ..Step::default()
        },
        vec![Step {
            exe: me(),
            pty: true,
            ..Step::default()
        }],
        reqs,
    )
}

/// A terminal emulator (`Term.app`, adopted by launchd) opening a tab: a new session on a new
/// pseudo terminal; `via` is a program between the tab and the client (an uncatalogued agent).
fn term_app(s: &Service, via: Option<&str>, reqs: &[Req]) -> Plan {
    let d = case_dir(s);
    let first = Step {
        exe: copy_of_me(&d, "Term.app/Contents/MacOS/Term"),
        keep: true,
        orphaned: true,
        ..Step::default()
    };
    let below = match via {
        Some(name) => vec![
            Step {
                exe: copy_of_me(&d, &format!("bin/{name}")),
                pty: true,
                keep: true,
                ..Step::default()
            },
            Step {
                exe: me(),
                ..Step::default()
            },
        ],
        None => vec![Step {
            exe: me(),
            pty: true,
            ..Step::default()
        }],
    };
    plan(Start::Orphan, first, below, reqs)
}

/// A program named like the app under this worktree's `target/` (the development identity),
/// adopted by launchd.
pub(crate) fn fake_app(s: &Service, reqs: &[Req]) -> Plan {
    let d = case_dir(s);
    plan(
        Start::Orphan,
        Step {
            exe: copy_of_me(&d, "CORTEX.app/Contents/MacOS/cortex-app"),
            orphaned: true,
            ..Step::default()
        },
        vec![],
        reqs,
    )
}

fn fake_app_with_key(s: &Service, key: &str, reqs: &[Req]) -> Answer {
    let mut p = fake_app(s, reqs);
    p.la_key = Some(key.to_string());
    run(s, p)
}

/// A child of a fake Claude Code (a copy of this binary named `claude`), environment cleared.
fn under_agent(s: &Service, reqs: &[Req]) -> Plan {
    let d = case_dir(s);
    plan(
        Start::Plain,
        Step {
            exe: copy_of_me(&d, "bin/claude"),
            ..Step::default()
        },
        vec![Step {
            exe: me(),
            ..Step::default()
        }],
        reqs,
    )
}

/// A script adopted by launchd (no terminal), the program at `bin/<name>`.
fn script_as(s: &Service, name: &str, reqs: &[Req]) -> Plan {
    let d = case_dir(s);
    plan(
        Start::Orphan,
        Step {
            exe: copy_of_me(&d, &format!("bin/{name}")),
            orphaned: true,
            ..Step::default()
        },
        vec![],
        reqs,
    )
}

// ------------------------------------------------------------------------------------------------
// The fixture process
// ------------------------------------------------------------------------------------------------

fn http<S: Read + Write>(mut s: S, host: &str, r: &Value) -> (u16, Value) {
    let payload = if r["body"].is_null() {
        String::new()
    } else {
        r["body"].to_string()
    };
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        r["method"].as_str().unwrap(),
        r["path"].as_str().unwrap(),
        payload.len()
    );
    for h in r["headers"].as_array().into_iter().flatten() {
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
    let body = body
        .lines()
        .find_map(|l| l.strip_prefix("data: "))
        .map_or(body.clone(), str::to_string);
    (
        status,
        serde_json::from_str(&body).unwrap_or(Value::String(body)),
    )
}

fn unix(sock: &Path, r: &Value) -> (u16, Value) {
    let s = std::os::unix::net::UnixStream::connect(sock).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    http(s, "cortexd", r)
}

fn send(r: &Value) -> (u16, Value) {
    let sock = PathBuf::from(std::env::var("S23B_SOCK").unwrap());
    if r["tcp"] == true || r["path"].as_str().is_some_and(|p| p == "/mcp") {
        let port: u16 = std::env::var("S23B_PORT").unwrap().parse().unwrap();
        let c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
        return http(c, &format!("127.0.0.1:{port}"), r);
    }
    let r = sign_if_asked(&sock, r);
    unix(&sock, &r)
}

fn la_key() -> Option<ring::signature::EcdsaKeyPair> {
    let k = hex::decode(std::env::var("S23B_LA_KEY").ok()?).ok()?;
    ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &k,
        &ring::rand::SystemRandom::new(),
    )
    .ok()
}

/// `"public_key": "SELF"` → the fixture key's public half; `"la_proof": "SIGN:<purpose>"` → a
/// challenge for that purpose, signed as the app does after Touch ID.
fn sign_if_asked(sock: &Path, r: &Value) -> Value {
    use ring::signature::KeyPair as _;
    let mut r = r.clone();
    let Some(key) = la_key() else { return r };
    if r["body"]["public_key"] == "SELF" {
        r["body"]["public_key"] = json!(hex::encode(key.public_key().as_ref()));
    }
    // `"la_proof": "SIGN_REQUEST"` signs a challenge the service made for this very request;
    // `"la_proof": {"sign_for": <body>}` one it made for the same route with another body
    let asked = match &r["body"]["la_proof"] {
        Value::String(t) if t == "SIGN_REQUEST" => {
            let mut b = r["body"].clone();
            if let Some(o) = b.as_object_mut() {
                o.remove("la_proof");
            }
            Some(b)
        }
        v if v.get("sign_for").is_some() => Some(v["sign_for"].clone()),
        _ => None,
    };
    if let Some(body) = asked {
        let ch = json!({"method": "POST", "path": "/api/la/challenge", "headers": [],
            "body": {"request": {"method": r["method"], "path": r["path"], "body": body}}});
        let (_, c) = unix(sock, &ch);
        let nonce = c["nonce"].as_str().unwrap_or("").to_string();
        let purpose = c["purpose"].as_str().unwrap_or("").to_string();
        let sig = key
            .sign(
                &ring::rand::SystemRandom::new(),
                crate::la_proof::message(&nonce, &purpose).as_bytes(),
            )
            .unwrap();
        r["body"]["la_proof"] = json!({"nonce": nonce, "signature": hex::encode(sig.as_ref())});
        return r;
    }
    if let Some(purpose) = r["body"]["la_proof"]
        .as_str()
        .and_then(|p| p.strip_prefix("SIGN:"))
        .map(str::to_string)
    {
        let ch = json!({"method": "POST", "path": "/api/la/challenge", "body": {"purpose": purpose}, "headers": []});
        let (_, c) = unix(sock, &ch);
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

fn wait_adopted() {
    for _ in 0..400 {
        if std::os::unix::process::parent_id() == 1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn write_out(path: &str, status: &[u16], body: &[Value]) {
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, json!({"status": status, "body": body}).to_string()).unwrap();
    std::fs::rename(tmp, path).unwrap();
}

fn wait_final() {
    if let Ok(f) = std::env::var("S23B_FINAL") {
        let _ = wait_file(Path::new(&f), 120);
    }
}

fn helper_cmd(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.args(HELPER);
    c
}

/// The fixture process (started by [`run_plan`] with `S23B_*` set; does nothing in a normal run).
#[test]
#[ignore = "a fixture process of the sec23b tests, started by them"]
fn sec23b_helper() {
    if std::env::var("S23B_IDLE").is_ok() {
        // an agent that only stays attached to the terminal
        wait_final();
        return;
    }
    if let Ok(sock) = std::env::var("S23B_EXEC_NOW") {
        // connect, then turn into /bin/sleep at once, before the service accepts (r27)
        let s = std::os::unix::net::UnixStream::connect(sock).unwrap();
        procs::keep_across_exec(std::os::fd::AsRawFd::as_raw_fd(&s)).unwrap();
        std::mem::forget(s);
        let e = Command::new("/bin/sleep").arg("30").exec();
        panic!("{e}");
    }
    if let Ok(sock) = std::env::var("S23B_EXEC_SLEEP") {
        // connect, then turn into /bin/sleep at the first byte (the stale audit token, r16)
        let mut s = std::os::unix::net::UnixStream::connect(sock).unwrap();
        let mut b = [0u8; 1];
        let _ = s.read(&mut b);
        let e = Command::new("/bin/sleep").arg("30").exec();
        panic!("{e}");
    }
    let Ok(_sock) = std::env::var("S23B_SOCK") else {
        return;
    };
    let me_step = Step::from_json(
        &serde_json::from_str(&std::env::var("S23B_SELF").unwrap_or_default())
            .unwrap_or(Value::Null),
    );
    if me_step.orphaned {
        wait_adopted();
    }
    let chain: Vec<Value> =
        serde_json::from_str(&std::env::var("S23B_CHAIN").unwrap_or_else(|_| "[]".into()))
            .unwrap_or_default();
    if let Some((next, rest)) = chain.split_first() {
        // an intermediate: start the next process of the chain
        let step = Step::from_json(next);
        let mut c = helper_cmd(&step.exe);
        c.env("S23B_CHAIN", Value::from(rest.to_vec()).to_string());
        c.env("S23B_SELF", next.to_string());
        let mut pty = None;
        if step.pty {
            let p = procs::pty().unwrap();
            p.drain();
            procs::leader_on_pty(&mut c, &p);
            pty = Some(p);
        }
        if step.double_fork {
            procs::double_fork(&mut c);
        }
        let mut child = c.spawn().unwrap();
        let _ = child.wait();
        if me_step.keep || pty.is_some() {
            wait_final();
        }
        drop(pty);
        return;
    }
    client();
}

fn client() {
    let sock = PathBuf::from(std::env::var("S23B_SOCK").unwrap());
    if let (Ok(app), Err(_)) = (std::env::var("S23B_EXEC_APP"), std::env::var("S23B_FD_A")) {
        // connect first, then become the app (pid and start time stay, the image changes)
        use std::os::fd::IntoRawFd as _;
        let a = std::os::unix::net::UnixStream::connect(&sock).unwrap();
        let fd = a.into_raw_fd();
        procs::keep_across_exec(fd).unwrap();
        let e = helper_cmd(Path::new(&app))
            .env("S23B_FD_A", fd.to_string())
            .env("S23B_SELF", "{}")
            .exec();
        panic!("{e}");
    }
    if let Ok(fd) = std::env::var("S23B_FD_A") {
        let get = json!({"method": "GET", "path": "/api/app/token", "body": null, "headers": []});
        // the new image asks on a connection of its own, then on the one made before the exec
        let (s1, b1) = unix(&sock, &get);
        let a = procs::stream_from_fd(fd.parse().unwrap());
        a.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        let (s2, b2) = http(a, "cortexd", &get);
        write_out(&std::env::var("S23B_OUT").unwrap(), &[s1, s2], &[b1, b2]);
        return;
    }
    let reqs: Vec<Value> = serde_json::from_str(&std::env::var("S23B_REQS").unwrap()).unwrap();
    let (mut status, mut body) = (Vec::new(), Vec::new());
    for r in &reqs {
        let (st, b) = send(r);
        status.push(st);
        body.push(b);
    }
    write_out(&std::env::var("S23B_OUT").unwrap(), &status, &body);
    let Ok(reqs2) = std::env::var("S23B_REQS2") else {
        return;
    };
    let go = std::env::var("S23B_GO").unwrap();
    if wait_go(Path::new(&go)).is_none() {
        return;
    }
    let mode = std::env::var("S23B_PHASE2").unwrap_or_default();
    let mut idle = None;
    if mode == "sibling-agent" {
        // an agent attached to this terminal and session, but no ancestor of the client
        let mut c = helper_cmd(Path::new(&std::env::var("S23B_AGENT_BIN").unwrap()));
        c.env("S23B_IDLE", "1");
        idle = Some(c.spawn().unwrap());
        std::thread::sleep(Duration::from_millis(300));
    }
    let mut c = helper_cmd(Path::new(&std::env::var("S23B_ME").unwrap()));
    c.env("S23B_REQS", reqs2)
        .env("S23B_OUT", std::env::var("S23B_OUT2").unwrap())
        .env_remove("S23B_REQS2")
        .env("S23B_CHAIN", "[]");
    if mode == "orphan" {
        c.env("S23B_SELF", json!({"orphaned": true}).to_string());
        procs::double_fork(&mut c);
    } else {
        c.env("S23B_SELF", "{}");
    }
    let mut child = c.spawn().unwrap();
    let _ = child.wait();
    wait_final();
    if let Some(mut i) = idle {
        let _ = i.wait();
    }
}

fn wait_go(p: &Path) -> Option<()> {
    for _ in 0..1200 {
        if p.exists() {
            return Some(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

// ------------------------------------------------------------------------------------------------
// Helpers of the tests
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

fn author_of(s: &Service, text: &str) -> Option<String> {
    s.state
        .db()
        .reader()
        .unwrap()
        .query_row("SELECT author FROM records WHERE text = ?1", [text], |r| {
            r.get(0)
        })
        .ok()
}

/// The three things a person at a terminal could do: read Medical by id and by recall, write as
/// the human.
fn person_reqs(s: &Service, text: &str) -> Vec<Req> {
    vec![
        Req::new("GET", format!("/api/records/{}", s.medical_record), None),
        Req::new("POST", "/api/add", Some(json!({"text": text}))),
        recall_req("MEDSECRET-4471 blood pressure"),
    ]
}

fn assert_not_the_person(s: &Service, a: &Answer, text: &str, what: &str) {
    assert!(
        !a.leaks(),
        "{what}: read Medical — status {:?}, bodies {:?}",
        a.status,
        a.body
    );
    assert_ne!(
        author_of(s, text).as_deref(),
        Some("human"),
        "{what}: wrote as the human"
    );
}

/// A request over TCP with the window's token (what the page's JavaScript can send).
pub(crate) fn window(s: &Service, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let mut c = std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let payload = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    write!(
        c,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nx-cortex-token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
        s.port,
        s.token,
        payload.len()
    )
    .unwrap();
    let mut raw = String::new();
    let _ = c.read_to_string(&mut raw);
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let b = raw.split_once("\r\n\r\n").map_or("", |x| x.1);
    let b = if raw.to_lowercase().contains("transfer-encoding: chunked") {
        String::from_utf8_lossy(&crate::client::decode_chunked_pub(b.as_bytes())).into_owned()
    } else {
        b.to_string()
    };
    (status, serde_json::from_str(&b).unwrap_or(Value::Null))
}

pub(crate) fn refused(st: u16) -> bool {
    matches!(st, 401 | 403 | 404 | 409)
}

fn new_key() -> String {
    hex::encode(
        ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &ring::rand::SystemRandom::new(),
        )
        .unwrap()
        .as_ref(),
    )
}

fn pub_of(pk8_hex: &str) -> String {
    use ring::signature::KeyPair as _;
    let k = ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &hex::decode(pk8_hex).unwrap(),
        &ring::rand::SystemRandom::new(),
    )
    .unwrap();
    hex::encode(k.public_key().as_ref())
}

fn sign(pk8_hex: &str, nonce: &str, purpose: &str) -> String {
    let k = ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &hex::decode(pk8_hex).unwrap(),
        &ring::rand::SystemRandom::new(),
    )
    .unwrap();
    hex::encode(
        k.sign(
            &ring::rand::SystemRandom::new(),
            crate::la_proof::message(nonce, purpose).as_bytes(),
        )
        .unwrap()
        .as_ref(),
    )
}

fn claude_request(s: &Service) -> (cortex_tools::clients::Client, String) {
    let k = cortex_tools::clients::known_by_slug("claude-code").unwrap();
    let id = cortex_tools::clients::Identity {
        slug: k.slug.clone(),
        display_name: k.display_name.clone(),
        vendor: Some(k.vendor.clone()),
        locality: k.locality.clone(),
        fingerprint: "fixture".into(),
        ui_control: k.ui_control,
    };
    let c =
        cortex_tools::clients::upsert(&s.state.db().writer(), &id, "mcp", s.state.now()).unwrap();
    let r =
        match cortex_tools::approval::standing(&s.state.db().writer(), &c, "recall", s.state.now())
            .unwrap()
        {
            cortex_tools::approval::Standing::Pending { request, .. } => request,
            other => panic!("{other:?}"),
        };
    (c, r)
}

fn approval_of(s: &Service, slug: &str) -> String {
    cortex_tools::clients::by_slug(&s.state.db().writer(), slug)
        .unwrap()
        .map(|c| c.approval)
        .unwrap_or_default()
}

/// The open terminal request, as the app sees it.
fn terminal_request(s: &Service) -> String {
    let a = run(
        s,
        fake_app(s, &[Req::new("GET", "/api/agents/approvals", None)]),
    );
    a.body[0]["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["request"].as_str())
        .find(|r| r.starts_with("trm_"))
        .unwrap_or_else(|| panic!("no terminal request: {}", a.body[0]))
        .to_string()
}

/// The person allows the terminal in the app with Touch ID (the app's signed proof).
fn grant_terminal(s: &Service) {
    let id = terminal_request(s);
    // the page's script cannot do it with the window's token
    let (st, _) = window(
        s,
        "POST",
        &format!("/api/agents/approvals/{id}"),
        &json!({"decision": "allow", "la_proof": {"nonce": "00", "signature": "00"}}),
    );
    assert!(refused(st), "the window granted a terminal: {st}");
    let a = run(
        s,
        fake_app(
            s,
            &[
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new(
                    "POST",
                    format!("/api/agents/approvals/{id}"),
                    Some(json!({"decision": "allow", "la_proof": format!("SIGN:terminal:{id}")})),
                ),
            ],
        ),
    );
    assert_eq!(a.status[1], 200, "the app could not grant: {}", a.body[1]);
}

fn not_confirmed(a: &Answer, i: usize) {
    assert_eq!(
        (a.status[i], a.code(i)),
        (403, "TERMINAL_NOT_CONFIRMED"),
        "{}",
        a.body[i]
    );
}

// ------------------------------------------------------------------------------------------------
// Finding 1: a terminal is not proof of the person
// ------------------------------------------------------------------------------------------------

/// An agent that leads its own terminal session starts `env -i cortex … &`: the child is adopted
/// by launchd but keeps the agent's terminal and session. It is the agent, never the person.
#[test]
fn sec23_r01_agent_orphan_on_its_own_terminal_is_not_the_person() {
    let s = start();
    let a = run(&s, agent_on_pty(&s, &person_reqs(&s, "r01 typed")));
    assert_not_the_person(
        &s,
        &a,
        "r01 typed",
        "an agent's orphan on the agent's terminal",
    );
}

/// The critic's one-liner: `script -q /dev/null sh -c '(env -i cortex recall … &)'` — an orphan
/// on a brand-new pseudo terminal, environment cleared.
#[test]
fn sec23_r02_orphan_on_a_new_pty_with_env_cleared_is_not_the_person() {
    let s = start();
    let a = run(&s, orphan_on_own_pty(&person_reqs(&s, "r02 typed")));
    assert_not_the_person(&s, &a, "r02 typed", "an orphan on its own pty");
}

/// `tmux new -d '…'`: the session's terminal belongs to a server adopted by launchd.
#[test]
fn sec23_r03_a_tmux_session_is_not_the_person() {
    let s = start();
    let a = run(&s, tmux(&s, &person_reqs(&s, "r03 typed")));
    assert_not_the_person(&s, &a, "r03 typed", "a tmux session");
}

/// An agent the catalogue does not know (aider, goose …) in a terminal tab.
#[test]
fn sec23_r04_an_uncatalogued_agent_in_a_terminal_is_not_the_person() {
    let s = start();
    let a = run(
        &s,
        term_app(&s, Some("aider"), &person_reqs(&s, "r04 typed")),
    );
    assert_not_the_person(&s, &a, "r04 typed", "aider in a terminal tab");
}

/// A terminal tab reads only after the person allowed it in the app with Touch ID: before, the
/// answer says to confirm it in CORTEX; after, the tab reads like before and writes as the human —
/// but even then it cannot do what needs Touch ID in the app (owner check, ways out). Another tab
/// is not allowed by it.
#[test]
fn sec23_r05_a_terminal_reads_only_after_a_touch_id_grant_in_the_app() {
    let s = start();
    let mut p = term_app(
        &s,
        None,
        &[Req::new(
            "GET",
            format!("/api/records/{}", s.medical_record),
            None,
        )],
    );
    p.phase2 = Some((
        vec![
            Req::new("GET", format!("/api/records/{}", s.medical_record), None),
            Req::new(
                "POST",
                "/api/add",
                Some(json!({"text": "r05 at my terminal"})),
            ),
            Req::new("POST", "/api/lock/owner-confirmed", Some(json!({}))),
            Req::new(
                "PUT",
                "/api/settings/updates.check",
                Some(json!({"value": true})),
            ),
        ],
        "child",
    ));
    let (a1, a2) = run_plan(&s, p, |a1| {
        not_confirmed(a1, 0);
        assert!(!a1.leaks());
        grant_terminal(&s);
    });
    let a2 = a2.unwrap();
    assert_eq!(a2.status[0], 200, "{}", a2.body[0]);
    assert!(a2.leaks(), "the allowed terminal reads Medical");
    assert_eq!(a2.status[1], 200, "{}", a2.body[1]);
    assert_eq!(
        author_of(&s, "r05 at my terminal").as_deref(),
        Some("human")
    );
    assert!(
        refused(a2.status[2]),
        "owner check from a terminal: {}",
        a2.body[2]
    );
    assert!(
        refused(a2.status[3]),
        "a way out from a terminal: {}",
        a2.body[3]
    );
    assert!(!a1.leaks());
    // another tab is another session: not allowed by the first grant
    let b = run(
        &s,
        term_app(
            &s,
            None,
            &[Req::new(
                "GET",
                format!("/api/records/{}", s.medical_record),
                None,
            )],
        ),
    );
    not_confirmed(&b, 0);
}

/// An agent inside an allowed terminal tab: a catalogued agent attached to the same terminal makes
/// every caller there that agent; a process that left the tab's process tree (double fork) is not
/// the person either.
#[test]
fn sec23_r06_an_agent_inside_an_allowed_terminal_is_still_the_agent() {
    let s = start();
    for mode in ["sibling-agent", "orphan"] {
        let text = format!("r06 {mode}");
        let mut p = term_app(
            &s,
            None,
            &[Req::new(
                "GET",
                format!("/api/records/{}", s.medical_record),
                None,
            )],
        );
        p.phase2 = Some((person_reqs(&s, &text), mode));
        let (_, a2) = run_plan(&s, p, |a1| {
            not_confirmed(a1, 0);
            grant_terminal(&s);
        });
        assert_not_the_person(&s, &a2.unwrap(), &text, mode);
    }
}

// ------------------------------------------------------------------------------------------------
// Finding 2: the window's token is not the signed app
// ------------------------------------------------------------------------------------------------

/// With the token alone the page's script registers its own key, asks for a challenge, signs it
/// and allows an agent / turns on public time stamps. None of it may work.
#[test]
fn sec23_r07_the_window_token_cannot_make_touch_id_proofs() {
    let s = start();
    let mine = new_key();
    let (st, b) = window(
        &s,
        "POST",
        "/api/la/key",
        &json!({"public_key": pub_of(&mine)}),
    );
    assert!(refused(st), "the window registered a key: {st} {b}");
    let (_c, request) = claude_request(&s);
    for purpose in [format!("approval:{request}"), "outbound:timestamps".into()] {
        let (st, c) = window(
            &s,
            "POST",
            "/api/la/challenge",
            &json!({"purpose": purpose}),
        );
        let nonce = c["nonce"].as_str().unwrap_or("0").to_string();
        let proof = json!({"nonce": nonce, "signature": sign(&mine, &nonce, &purpose)});
        let (st2, b2) = if purpose.starts_with("approval:") {
            window(
                &s,
                "POST",
                &format!("/api/approvals/{request}/decide"),
                &json!({"decision": "allow", "la_proof": proof}),
            )
        } else {
            window(
                &s,
                "POST",
                "/api/stamping",
                &json!({"enabled": true, "la_proof": proof}),
            )
        };
        assert!(
            refused(st),
            "the window got a challenge for {purpose}: {st}"
        );
        assert!(refused(st2), "{purpose}: {st2} {b2}");
    }
    assert_ne!(approval_of(&s, "claude-code"), "approved");
    assert!(
        !cortex_core::stamp::settings(&s.state.db().reader().unwrap())
            .unwrap()
            .enabled
    );
}

/// The app's key is pinned: a second key is refused and the person sees it in the Inbox.
#[test]
fn sec23_r08_the_app_key_is_pinned_and_a_swap_reaches_the_inbox() {
    let s = start();
    let first = s.la_key.clone();
    let a = fake_app_with_key(
        &s,
        &first,
        &[Req::new(
            "POST",
            "/api/la/key",
            Some(json!({"public_key": "SELF"})),
        )],
    );
    assert_eq!(a.status[0], 200, "{}", a.body[0]);
    let other = new_key();
    let b = fake_app_with_key(
        &s,
        &other,
        &[Req::new(
            "POST",
            "/api/la/key",
            Some(json!({"public_key": "SELF"})),
        )],
    );
    assert!(
        refused(b.status[0]),
        "a second key replaced the first: {}",
        b.body[0]
    );
    let kept: Option<String> = cortex_core::db::get_setting(
        &s.state.db().reader().unwrap(),
        crate::la_proof::KEY_SETTING,
    )
    .unwrap()
    .and_then(|v| v.as_str().map(str::to_string));
    assert_eq!(kept.as_deref(), Some(pub_of(&first).as_str()));
    let cards: i64 = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM inbox_items WHERE kind = 'security_la_key' AND status = 'open'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cards, 1, "the refused key is shown to the person");
}

// ------------------------------------------------------------------------------------------------
// Finding 3: a connection keeps the class its process had when it connected
// ------------------------------------------------------------------------------------------------

/// A process connects, then `exec`s the app (pid and start time stay). The app's own connection is
/// the app; the connection made before the exec is not.
#[test]
fn sec23_r09_exec_after_connect_does_not_inherit_the_app() {
    let s = start();
    let d = case_dir(&s);
    let app = copy_of_me(&d, "CORTEX.app/Contents/MacOS/cortex-app");
    let mut p = plan(
        Start::Orphan,
        Step {
            exe: me(),
            orphaned: true,
            ..Step::default()
        },
        vec![],
        &[],
    );
    p.exec_app = Some(app);
    let a = run(&s, p);
    assert_eq!(a.status[0], 200, "the app's own connection: {}", a.body[0]);
    assert!(
        refused(a.status[1]),
        "the connection made before the exec got the app's token: {}",
        a.body[1]
    );
}

// ------------------------------------------------------------------------------------------------
// Findings 4 and 5: the owner check, Touch-ID enrolment and every way out need the app + Touch ID
// ------------------------------------------------------------------------------------------------

/// `owner-confirmed` and `touch-id/enroll` take only the signed app with a proof for that purpose.
#[test]
fn sec23_r10_owner_check_and_touch_id_enrolment_need_the_app_and_a_proof() {
    let s = start();
    let routes = ["/api/lock/owner-confirmed", "/api/lock/touch-id/enroll"];
    let t = run(
        &s,
        term_app(
            &s,
            None,
            &routes
                .iter()
                .map(|r| Req::new("POST", *r, Some(json!({}))))
                .collect::<Vec<_>>(),
        ),
    );
    for i in 0..2 {
        assert!(
            matches!(
                t.code(i),
                "TERMINAL_NOT_CONFIRMED" | "NEEDS_CONFIRMATION" | "UNAUTHENTICATED"
            ),
            "{}: {} {}",
            routes[i],
            t.status[i],
            t.body[i]
        );
    }
    let a = run(
        &s,
        fake_app(
            &s,
            &[
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new("POST", routes[0], Some(json!({}))),
                Req::new("POST", routes[1], Some(json!({}))),
                Req::new(
                    "POST",
                    routes[0],
                    Some(json!({"la_proof": "SIGN:lock:owner"})),
                ),
                Req::new(
                    "POST",
                    routes[1],
                    Some(json!({"la_proof": "SIGN:lock:enroll"})),
                ),
            ],
        ),
    );
    assert_eq!(a.code(1), "NEEDS_CONFIRMATION", "{}", a.body[1]);
    assert_eq!(a.code(2), "NEEDS_CONFIRMATION", "{}", a.body[2]);
    assert_eq!(a.status[3], 200, "{}", a.body[3]);
    // past the gate: this record has no sign-in, so there is nothing to enrol
    assert_eq!(a.code(4), "CONFLICT", "{}", a.body[4]);
}

/// Every switch that lets something leave this Mac (spec 06), opening a local-only space to
/// every agent, a new agent token and an export: the window's token is refused, the app without a
/// proof is refused, the app with Touch ID's proof for exactly that purpose is taken. Turning a
/// way out off needs nothing.
#[test]
fn sec23_r11_ways_out_need_the_app_and_a_touch_id_proof() {
    let s = start();
    let med = s.medical_space.clone();
    let setting = |k: &str| {
        cortex_core::db::get_setting(&s.state.db().reader().unwrap(), k)
            .unwrap()
            .unwrap_or(Value::Null)
    };
    let count = |sql: &str| -> i64 {
        s.state
            .db()
            .reader()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    };
    let exports = || {
        std::fs::read_dir(s.state.home().exports())
            .map(Iterator::count)
            .unwrap_or(0)
    };
    type Check<'a> = Box<dyn Fn() -> bool + 'a>;
    let cases: Vec<(&str, String, Value, String, Check)> = vec![
        (
            "PUT",
            "/api/settings/updates.check".into(),
            json!({"value": true}),
            "settings:updates.check".into(),
            Box::new(|| setting("updates.check") == json!(true)),
        ),
        (
            "PUT",
            "/api/settings/memory.mode".into(),
            json!({"value": "api"}),
            "settings:memory.mode".into(),
            Box::new(|| setting("memory.mode") == json!("api")),
        ),
        (
            "PATCH",
            format!("/api/spaces/{med}"),
            json!({"ai_access": "all", "confirm": true}),
            format!("space:{med}"),
            Box::new(|| {
                count(&format!(
                    "SELECT count(*) FROM spaces WHERE id = '{med}' AND ai_access = 'all'"
                )) == 1
            }),
        ),
        (
            "POST",
            "/api/agents/claude-code/token".into(),
            json!({}),
            "agent-token:claude-code".into(),
            Box::new(|| count("SELECT count(*) FROM agent_tokens") > 0),
        ),
        (
            "PUT",
            "/api/p6b/router/mode".into(),
            json!({"mode": "auto"}),
            "outbound:router".into(),
            Box::new(|| setting("council.router_mode") == json!("auto")),
        ),
        (
            "POST",
            "/api/proxy/apps".into(),
            json!({"name": "R11 app", "upstream_kind": "anthropic"}),
            "outbound:proxy".into(),
            Box::new(|| count("SELECT count(*) FROM proxy_apps") > 0),
        ),
        (
            "PUT",
            "/api/learn/settings".into(),
            json!({"ankiconnect": {"enabled": true, "port": 18765}}),
            "outbound:ankiconnect".into(),
            Box::new(|| setting("learn.ankiconnect")["enabled"] == true),
        ),
        (
            "POST",
            "/api/export".into(),
            json!({"format": "zip"}),
            "export:preservation".into(),
            Box::new(|| exports() > 0),
        ),
    ];
    for (method, path, body, purpose, done) in &cases {
        let (st, b) = window(&s, method, path, body);
        assert!(refused(st), "window: {method} {path}: {st} {b}");
        assert!(!done(), "window changed {path}");
        let mut with = body.clone();
        // the proof names the request (D-071): the app asks for a challenge for this very request
        with["la_proof"] = json!("SIGN_REQUEST");
        let _ = purpose;
        let a = run(
            &s,
            fake_app(
                &s,
                &[
                    Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                    Req::new(method, path.clone(), Some(body.clone())),
                ],
            ),
        );
        assert_eq!(a.code(1), "NEEDS_CONFIRMATION", "{path}: {}", a.body[1]);
        assert!(!done(), "the app without a proof changed {path}");
        let a = run(
            &s,
            fake_app(&s, &[Req::new(method, path.clone(), Some(with))]),
        );
        assert_eq!(a.status[0], 200, "{path}: {}", a.body[0]);
        assert!(done(), "the app with Touch ID could not change {path}");
    }
    // turning a way out off needs nothing
    let (st, b) = window(
        &s,
        "PUT",
        "/api/settings/updates.check",
        &json!({"value": false}),
    );
    assert_eq!(st, 200, "{b}");
}

// ------------------------------------------------------------------------------------------------
// Findings 8, 9, 10
// ------------------------------------------------------------------------------------------------

fn token_for(s: &Service, slug: &str) -> String {
    let k = cortex_tools::clients::known_by_slug(slug).unwrap();
    let id = cortex_tools::clients::Identity {
        slug: k.slug.clone(),
        display_name: k.display_name.clone(),
        vendor: Some(k.vendor.clone()),
        locality: k.locality.clone(),
        fingerprint: format!("token:{slug}"),
        ui_control: k.ui_control,
    };
    let w = s.state.db().writer();
    let c = cortex_tools::clients::upsert(&w, &id, "mcp", s.state.now()).unwrap();
    cortex_tools::clients::issue_token(&w, &c.id, "test", s.state.now()).unwrap()
}

fn initialize(token: &str) -> Req {
    Req::new(
        "POST",
        "/mcp",
        Some(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}})),
    )
    .header("Authorization", format!("Bearer {token}"))
    .header("Accept", "application/json, text/event-stream")
}

/// `/mcp` over TCP: a client token works only for the agent the service finds behind the
/// connection. Claude Code cannot read with Cursor's token; a script cannot use Claude Code's.
#[test]
fn sec23_r12_an_mcp_token_over_tcp_must_match_the_detected_agent() {
    let s = start();
    let cursor = token_for(&s, "cursor");
    let claude = token_for(&s, "claude-code");
    let a = run(
        &s,
        under_agent(&s, &[initialize(&cursor), initialize(&claude)]),
    );
    assert!(
        refused(a.status[0]),
        "Claude Code read with Cursor's token: {} {}",
        a.status[0],
        a.body[0]
    );
    assert_eq!(
        a.status[1], 200,
        "Claude Code with its own token: {}",
        a.body[1]
    );
    let b = run(&s, script_as(&s, "nightly", &[initialize(&claude)]));
    assert!(
        refused(b.status[0]),
        "a script used Claude Code's token: {}",
        b.body[0]
    );
}

/// Scripts are told apart by their program: allowing one does not allow another.
#[test]
fn sec23_r13_scripts_are_approved_one_by_one() {
    let s = start();
    let ask = || {
        vec![Req::new(
            "POST",
            "/api/tools/recall",
            Some(json!({"query": "Tauri"})),
        )]
    };
    let a = run(&s, script_as(&s, "nightly-backup", &ask()));
    assert_eq!(a.code(0), "APPROVAL_PENDING", "{}", a.body[0]);
    // the person allows what asked so far
    s.state
        .db()
        .writer()
        .execute(
            "UPDATE agent_clients SET approval = 'approved', approved_at = ?1 WHERE slug LIKE 'script%'",
            params![s.state.now()],
        )
        .unwrap();
    let b = run(&s, script_as(&s, "mail-sync", &ask()));
    assert_eq!(
        b.code(0),
        "APPROVAL_PENDING",
        "another script rode on the first one's approval: {} {}",
        b.status[0],
        b.body[0]
    );
}

/// `POST /api/hooks/record` writes the hooks' install record: the person's, not a script's or an
/// agent's.
#[test]
fn sec23_r14_the_hooks_install_record_is_the_persons() {
    let s = start();
    let body =
        json!({"settings": "/tmp/sec23-invented/settings.json", "block_hash": "00".repeat(32)});
    for p in [
        script_as(
            &s,
            "nightly",
            &[Req::new("POST", "/api/hooks/record", Some(body.clone()))],
        ),
        under_agent(
            &s,
            &[Req::new("POST", "/api/hooks/record", Some(body.clone()))],
        ),
    ] {
        let a = run(&s, p);
        assert!(refused(a.status[0]), "{} {}", a.status[0], a.body[0]);
    }
    let n: i64 = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row("SELECT count(*) FROM config_installs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

/// The development identity (a `cortex-app` under `target/`) works only on an invented record: a
/// record folder that looks like the person's own gets no stand-in app.
#[test]
fn sec23_r15_the_development_identity_needs_an_invented_record() {
    let dir = tempfile::Builder::new()
        .prefix("h")
        .tempdir_in(base())
        .unwrap();
    let folder = dir.path().join("Application Support").join("CORTEX");
    let s = start_with(None, Some(folder));
    let a = run(&s, fake_app(&s, &[Req::new("GET", "/api/app/token", None)]));
    assert!(
        refused(a.status[0]),
        "a development app on a person-like record: {}",
        a.body[0]
    );
}

// ------------------------------------------------------------------------------------------------
// Finding 7: the real signature path
// ------------------------------------------------------------------------------------------------

/// `sys::meets` on real processes, no Developer ID needed: an Apple-signed system program meets
/// `anchor apple` (and not a wrong identifier), a linker-signed copy of a program does not, a token
/// taken before an `exec` names the old image, and without an audit token there is no answer.
#[test]
fn sec23_r16_meets_checks_the_running_code_by_its_audit_token() {
    use crate::caller::sys;
    use std::os::fd::AsRawFd as _;
    let dir = tempfile::Builder::new()
        .prefix("m")
        .tempdir_in(base())
        .unwrap();
    let sock = dir.path().join("m.sock");
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    // an Apple-signed program: nc
    let mut nc = Command::new("/usr/bin/nc")
        .arg("-U")
        .arg(&sock)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let (c, _) = l.accept().unwrap();
    let pid = sys::peer_pid(c.as_raw_fd()).unwrap();
    let tok = sys::peer_token(c.as_raw_fd()).unwrap();
    assert_eq!(u32::try_from(pid).unwrap(), nc.id());
    assert!(sys::meets(Some(tok), pid, "anchor apple"), "nc is Apple's");
    assert!(!sys::meets(
        Some(tok),
        pid,
        "anchor apple and identifier \"com.apple.not-nc\""
    ));
    assert!(
        !sys::meets(None, pid, "anchor apple"),
        "no audit token, no answer: a bare pid can be reused or exec'd"
    );
    let _ = nc.kill();
    let _ = nc.wait();
    drop(c);
    // a linker-signed program (this test binary), then the same process after `exec /bin/sleep`
    let mut h = helper_cmd(&me());
    h.env_clear()
        .env("S23B_EXEC_SLEEP", &sock)
        .stdout(std::process::Stdio::null());
    let mut child = h.spawn().unwrap();
    let (mut c, _) = l.accept().unwrap();
    let pid = sys::peer_pid(c.as_raw_fd()).unwrap();
    let tok = sys::peer_token(c.as_raw_fd()).unwrap();
    assert!(!sys::meets(Some(tok), pid, "anchor apple generic"));
    c.write_all(b"x").unwrap();
    let mut slept = false;
    for _ in 0..200 {
        if crate::mem::sys::path(pid).is_some_and(|p| p == "/bin/sleep") {
            slept = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(slept, "the helper did not exec /bin/sleep");
    assert!(
        !sys::meets(Some(tok), pid, "anchor apple"),
        "a token from before the exec must not stand for the new image"
    );
    assert!(!sys::meets(None, pid, "anchor apple"));
    let _ = child.kill();
    let _ = child.wait();
}

// ------------------------------------------------------------------------------------------------
// Round 3 (D-071): what the second critic showed on D-069
// ------------------------------------------------------------------------------------------------

/// Finding 1: the guard decides on what the handler sees. A percent-encoded settings key is the
/// same key, an unknown key changes nothing.
#[test]
fn sec23_r17_percent_encoded_settings_keys_need_touch_id() {
    let s = start();
    let setting = |k: &str| {
        cortex_core::db::get_setting(&s.state.db().reader().unwrap(), k)
            .unwrap()
            .unwrap_or(Value::Null)
    };
    for (path, body, key) in [
        (
            "/api/settings/memory%2Emode",
            json!({"value": "api"}),
            "memory.mode",
        ),
        (
            "/api/settings/updates%2Echeck",
            json!({"value": true}),
            "updates.check",
        ),
        (
            "/api/settings/%75pdates.check",
            json!({"value": true}),
            "updates.check",
        ),
    ] {
        let (st, b) = window(&s, "PUT", path, &body);
        assert!(refused(st), "{path}: {st} {b}");
        assert_eq!(setting(key), Value::Null, "{path} changed {key}");
    }
    let (st, b) = window(
        &s,
        "PUT",
        "/api/settings/no%2Dsuch",
        &json!({"value": true}),
    );
    assert!(refused(st), "{st} {b}");
}

/// Finding 1: an encoded query and a HEAD request do not mint an agent token without Touch ID.
#[test]
fn sec23_r18_encoded_query_and_head_mint_no_agent_token() {
    let s = start();
    let tokens = || -> i64 {
        s.state
            .db()
            .reader()
            .unwrap()
            .query_row("SELECT count(*) FROM agent_tokens", [], |r| r.get(0))
            .unwrap()
    };
    for (method, path) in [
        ("GET", "/api/agents/cursor/snippet?transport=%68ttp"),
        ("GET", "/api/agents/cursor/snippet?transport=htt%70"),
        ("HEAD", "/api/agents/cursor/snippet?transport=http"),
        ("POST", "/api/agents/curso%72/token"),
    ] {
        let (st, b) = window(&s, method, path, &Value::Null);
        assert!(refused(st) || st == 400, "{method} {path}: {st} {b}");
        assert_eq!(tokens(), 0, "{method} {path} minted a token");
    }
}

/// Finding 4: unsealing a space, deleting a space agents may not read and moving entries out of
/// it open it to agents: the window cannot, the app with Touch ID can.
#[test]
fn sec23_r19_unseal_delete_and_move_need_touch_id() {
    let s = start();
    let med = s.medical_space.clone();
    let rec = s.medical_record.clone();
    let space_of = || -> Option<String> {
        s.state
            .db()
            .reader()
            .unwrap()
            .query_row("SELECT space_id FROM records WHERE id = ?1", [&rec], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let sealed = || -> i64 {
        s.state
            .db()
            .reader()
            .unwrap()
            .query_row("SELECT sealed FROM spaces WHERE id = ?1", [&med], |r| {
                r.get(0)
            })
            .unwrap_or(-1)
    };
    // sealing is stricter: no Touch ID
    let (st, b) = window(
        &s,
        "PATCH",
        &format!("/api/spaces/{med}"),
        &json!({"sealed": true}),
    );
    assert_eq!(st, 200, "{b}");
    assert_eq!(sealed(), 1);
    let mv = json!({"object_type": "record", "object_id": rec, "space": null});
    let (st, b) = window(&s, "POST", "/api/spaces/move", &mv);
    assert!(refused(st), "move out of Medical: {st} {b}");
    assert_eq!(space_of().as_deref(), Some(med.as_str()));
    let (st, b) = window(
        &s,
        "PATCH",
        &format!("/api/spaces/{med}"),
        &json!({"sealed": false}),
    );
    assert!(refused(st), "unseal: {st} {b}");
    assert_eq!(sealed(), 1);
    let (st, b) = window(&s, "DELETE", &format!("/api/spaces/{med}"), &json!({}));
    assert!(refused(st), "delete Medical: {st} {b}");
    assert_eq!(sealed(), 1, "the space is still there");
    // the app with Touch ID
    let mut with = mv.clone();
    with["la_proof"] = json!("SIGN_REQUEST");
    let a = run(
        &s,
        fake_app(
            &s,
            &[
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new("POST", "/api/spaces/move", Some(with)),
                Req::new(
                    "PATCH",
                    format!("/api/spaces/{med}"),
                    Some(json!({"sealed": false, "la_proof": "SIGN_REQUEST"})),
                ),
                Req::new(
                    "DELETE",
                    format!("/api/spaces/{med}"),
                    Some(json!({"la_proof": "SIGN_REQUEST"})),
                ),
            ],
        ),
    );
    for i in 1..4 {
        assert_eq!(a.status[i], 200, "{i}: {}", a.body[i]);
    }
    assert_eq!(space_of(), None);
    assert_eq!(sealed(), -1, "deleted");
}

/// Finding 5: a backup is an export of the whole record to a folder the caller names.
#[test]
fn sec23_r20_backup_needs_touch_id() {
    let s = start();
    let to = s.dir.path().join("backup-target");
    std::fs::create_dir_all(&to).unwrap();
    let files = || std::fs::read_dir(&to).map(Iterator::count).unwrap_or(0);
    let body = json!({"to": to, "passphrase": "correct horse battery"});
    let (st, b) = window(&s, "POST", "/api/backup", &body);
    assert!(refused(st), "{st} {b}");
    assert_eq!(files(), 0);
    let mut with = body.clone();
    with["la_proof"] = json!("SIGN_REQUEST");
    let a = run(
        &s,
        fake_app(
            &s,
            &[
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new("POST", "/api/backup", Some(with)),
            ],
        ),
    );
    assert_eq!(a.status[1], 200, "{}", a.body[1]);
    assert!(files() > 0);
}

/// Finding 8: a proof is good for the request it was made for, not for another body on the
/// same route.
#[test]
fn sec23_r21_a_proof_is_bound_to_its_request() {
    let s = start();
    let a = run(
        &s,
        fake_app(
            &s,
            &[
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new(
                    "PUT",
                    "/api/settings/memory.mode",
                    Some(json!({"value": "api", "la_proof": {"sign_for": {"value": "local"}}})),
                ),
            ],
        ),
    );
    assert!(refused(a.status[1]), "{}", a.body[1]);
    let v = cortex_core::db::get_setting(&s.state.db().reader().unwrap(), "memory.mode").unwrap();
    assert_eq!(v, None);
}

/// Finding 7: the terminal prints a short code and the app's panel shows the same, so the person
/// can tell their own terminal from another one asking at the same moment.
#[test]
fn sec23_r22_a_terminal_request_carries_a_code_the_terminal_shows() {
    let s = start();
    let t = run(
        &s,
        term_app(
            &s,
            None,
            &[Req::new(
                "GET",
                format!("/api/records/{}", s.medical_record),
                None,
            )],
        ),
    );
    not_confirmed(&t, 0);
    let code = t.body[0]["error"]["terminal_code"]
        .as_str()
        .unwrap_or_else(|| panic!("no code: {}", t.body[0]))
        .to_string();
    assert!(code.len() >= 4);
    assert!(t.body[0]["error"]["hint"]
        .as_str()
        .unwrap_or("")
        .contains(&code));
    let a = run(
        &s,
        fake_app(&s, &[Req::new("GET", "/api/agents/approvals", None)]),
    );
    let panel = a.body[0]["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["request"].as_str().is_some_and(|x| x.starts_with("trm_")))
        .cloned()
        .unwrap();
    assert!(panel["text"].as_str().unwrap().contains(&code), "{panel}");
    assert_eq!(panel["code"], code.as_str());
}

/// Finding 7: many terminals asking do not push out the request of one that asked first.
#[test]
fn sec23_r23_new_terminal_requests_do_not_evict_older_ones() {
    let s = start();
    let ask = || {
        run(
            &s,
            term_app(
                &s,
                None,
                &[Req::new(
                    "GET",
                    format!("/api/records/{}", s.medical_record),
                    None,
                )],
            ),
        )
    };
    let first = ask();
    not_confirmed(&first, 0);
    for _ in 0..17 {
        let _ = ask();
    }
    let a = run(
        &s,
        fake_app(&s, &[Req::new("GET", "/api/agents/approvals", None)]),
    );
    let n = a.body[0]["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["request"].as_str().is_some_and(|x| x.starts_with("trm_")))
        .count();
    assert!(n >= 1);
    // the first terminal's request is still the one the app shows for it
    let code = first.body[0]["error"]["terminal_code"]
        .as_str()
        .unwrap_or("none");
    assert!(
        a.body[0].to_string().contains(code),
        "the first terminal's request was pushed out"
    );
}

/// Finding 2: a name or an agent variable gives no approval. Claude Code is allowed; a script
/// that sets `CLAUDECODE=1` and another program copied to the name `claude` must ask for their
/// own approval. The allowed program itself still reads.
#[test]
fn sec23_r24_a_name_or_a_variable_does_not_borrow_an_approval() {
    let s = start();
    let ask = || vec![recall_req("Tauri desktop app")];
    // Claude Code asks once, the person allows it, it reads
    let a = run(&s, under_agent(&s, &ask()));
    assert_eq!(a.code(0), "APPROVAL_PENDING", "{}", a.body[0]);
    {
        let w = s.state.db().writer();
        w.execute(
            "UPDATE agent_clients SET approval = 'approved', approved_at = ?1 WHERE slug = 'claude-code'",
            params![s.state.now()],
        )
        .unwrap();
        // what the app's "allow" also does (D-072; the app path itself is r34)
        crate::mcp_host::record_allowed_program(&w, "claude-code", s.state.now()).unwrap();
    }
    let a = run(&s, under_agent(&s, &ask()));
    assert_eq!(a.status[0], 200, "{}", a.body[0]);
    // a script that only says it is Claude Code
    let mut p = script_as(&s, "nightly", &ask());
    p.env.push(("CLAUDECODE", "1".into()));
    let b = run(&s, p);
    assert_ne!(
        b.status[0], 200,
        "the variable borrowed the approval: {}",
        b.body[0]
    );
    // another program named `claude` (macOS kills copies of its own programs outside their
    // folders, so the other program is this test binary with other bytes: another file)
    let d = case_dir(&s);
    let other = copy_of_me(&d, "bin/claude");
    {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&other)
            .unwrap();
        f.write_all(b"another program").unwrap();
    }
    let p = plan(
        Start::Plain,
        Step {
            exe: other,
            ..Step::default()
        },
        vec![Step {
            exe: me(),
            ..Step::default()
        }],
        &ask(),
    );
    let c = run(&s, p);
    assert_ne!(
        c.status[0], 200,
        "a program named claude borrowed the approval: {}",
        c.body[0]
    );
    let a = run(&s, under_agent(&s, &ask()));
    assert_eq!(
        a.status[0], 200,
        "the allowed program itself: {}",
        a.body[0]
    );
}

/// Finding 2: a script's approval is bound to the script file and its interpreter; a changed
/// script, or one run with `BASH_ENV`, asks again.
#[test]
fn sec23_r25_a_script_approval_is_bound_to_the_script_file() {
    let s = start();
    let d = case_dir(&s);
    let cortex = copy_of_me(&d, "bin/cortex");
    let job = d.join("job.sh");
    let write_job = |extra: &str| {
        std::fs::write(
            &job,
            format!(
                "#!/bin/sh\n# nightly job{extra}\n\"{}\" {} ; true\n",
                cortex.display(),
                HELPER.join(" ")
            ),
        )
        .unwrap();
    };
    write_job("");
    let run_job = |env: Option<(&'static str, String)>| {
        let mut p = plan(
            Start::Orphan,
            Step {
                exe: PathBuf::from("/bin/sh"),
                ..Step::default()
            },
            vec![],
            &[recall_req("Tauri desktop app")],
        );
        p.first_args = Some(vec![job.to_string_lossy().into_owned()]);
        p.env.extend(env);
        run(&s, p)
    };
    let a = run_job(None);
    assert_eq!(a.code(0), "APPROVAL_PENDING", "{}", a.body[0]);
    s.state
        .db()
        .writer()
        .execute(
            "UPDATE agent_clients SET approval = 'approved', approved_at = ?1 WHERE slug LIKE 'script%'",
            params![s.state.now()],
        )
        .unwrap();
    let a = run_job(None);
    assert_eq!(a.status[0], 200, "the allowed script: {}", a.body[0]);
    let hook = d.join("x.sh");
    std::fs::write(&hook, "true\n").unwrap();
    let b = run_job(Some(("BASH_ENV", hook.to_string_lossy().into_owned())));
    assert_ne!(
        b.status[0], 200,
        "BASH_ENV rode on the approval: {}",
        b.body[0]
    );
    write_job(" changed by someone");
    let c = run_job(None);
    assert_ne!(
        c.status[0], 200,
        "a changed script rode on the approval: {}",
        c.body[0]
    );
}

/// Finding 8: the window's token runs no outbound tool (no proof, no signed app).
#[test]
fn sec23_r26_the_window_runs_no_outbound_tool() {
    let s = start();
    let (st, b) = window(&s, "POST", "/api/tools/council", &json!({"question": "x"}));
    assert_ne!(st, 200, "{b}");
}

/// What this macOS was seen to do (sec23_r27).
const TOKEN_FOLLOWS_EXEC_EXPECTED: bool = true;

/// Finding 3, what the kernel does: a process connects and `exec`s an Apple-signed program before
/// the service accepts. The audit token the service then reads (`LOCAL_PEERTOKEN`) names — as this
/// test shows on this macOS — the image at the time of the `getsockopt`, not the one that called
/// `connect`: the token follows the `exec`. So "decided at accept" does not pin the image that
/// connected; the app's class needs a proof of its own per connection (docs/SECURITY.md, still open).
#[test]
fn sec23_r27_the_audit_token_and_an_exec_before_accept() {
    use crate::caller::sys;
    use std::os::fd::AsRawFd as _;
    let dir = tempfile::Builder::new()
        .prefix("x")
        .tempdir_in(base())
        .unwrap();
    let sock = dir.path().join("x.sock");
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let mut h = helper_cmd(&me());
    h.env_clear()
        .env("S23B_EXEC_NOW", &sock)
        .stdout(std::process::Stdio::null());
    let mut child = h.spawn().unwrap();
    let pid = i32::try_from(child.id()).unwrap();
    let mut slept = false;
    for _ in 0..300 {
        if crate::mem::sys::path(pid).is_some_and(|p| p == "/bin/sleep") {
            slept = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(slept, "the helper did not exec /bin/sleep");
    // only now does the service accept
    let (c, _) = l.accept().unwrap();
    let tok = sys::peer_token(c.as_raw_fd()).unwrap();
    let follows = sys::meets(Some(tok), pid, "anchor apple");
    println!("LOCAL_PEERTOKEN after an exec before accept names the new image: {follows}");
    assert_eq!(
        follows, TOKEN_FOLLOWS_EXEC_EXPECTED,
        "the kernel's behaviour changed: update docs/SECURITY.md (finding 3)"
    );
    let _ = child.kill();
    let _ = child.wait();
}

// ------------------------------------------------------------------------------------------------
// Round 4 (D-072): what the third critic showed on D-071
// ------------------------------------------------------------------------------------------------

/// An approved script, and a job file that starts the client from it.
struct Job {
    dir: PathBuf,
    cortex: PathBuf,
}

impl Job {
    fn new(s: &Service) -> Self {
        let dir = case_dir(s);
        let cortex = copy_of_me(&dir, "bin/cortex");
        Self { dir, cortex }
    }
    /// A shell script that runs the client.
    fn sh(&self, name: &str) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\n\"{}\" {} ; true\n",
                self.cortex.display(),
                HELPER.join(" ")
            ),
        )
        .unwrap();
        p
    }
    /// A python script that runs the client.
    fn py(&self, name: &str) -> PathBuf {
        let p = self.dir.join(name);
        let args: Vec<String> = HELPER.iter().map(|a| format!("{a:?}")).collect();
        std::fs::write(
            &p,
            format!(
                "import subprocess\nsubprocess.run([{:?}, {}])\n",
                self.cortex.display().to_string(),
                args.join(", ")
            ),
        )
        .unwrap();
        p
    }
}

fn interpreted(
    s: &Service,
    exe: &str,
    args: Vec<String>,
    stdin: Option<PathBuf>,
    env: Vec<(&'static str, String)>,
) -> Answer {
    let mut p = plan(
        Start::Orphan,
        Step {
            exe: PathBuf::from(exe),
            ..Step::default()
        },
        vec![],
        &[recall_req("Tauri desktop app")],
    );
    p.first_args = Some(args);
    p.stdin = stdin;
    p.env = env;
    run(s, p)
}

fn approve_scripts(s: &Service) {
    s.state
        .db()
        .writer()
        .execute(
            "UPDATE agent_clients SET approval = 'approved', approved_at = ?1 WHERE slug LIKE 'script%'",
            params![s.state.now()],
        )
        .unwrap();
}

/// M1: `sh -s <approved script>` runs code from stdin under the approved script's name.
#[test]
fn sec23_r28_sh_s_does_not_borrow_a_script_approval() {
    let s = start();
    let job = Job::new(&s);
    let backup = job.sh("backup.sh");
    let arg = |p: &Path| p.to_string_lossy().into_owned();
    let a = interpreted(&s, "/bin/sh", vec![arg(&backup)], None, vec![]);
    assert_eq!(a.code(0), "APPROVAL_PENDING", "{}", a.body[0]);
    approve_scripts(&s);
    let a = interpreted(&s, "/bin/sh", vec![arg(&backup)], None, vec![]);
    assert_eq!(a.status[0], 200, "the approved script: {}", a.body[0]);
    let evil = job.sh("evil.sh");
    let b = interpreted(
        &s,
        "/bin/sh",
        vec!["-s".into(), arg(&backup)],
        Some(evil),
        vec![],
    );
    assert_ne!(
        b.status[0], 200,
        "sh -s rode on the approval: {}",
        b.body[0]
    );
    // bash --rcfile <approved script> -c '…'
    let c = interpreted(
        &s,
        "/bin/bash",
        vec![
            "--rcfile".into(),
            arg(&backup),
            "-c".into(),
            format!("\"{}\" {} ; true", job.cortex.display(), HELPER.join(" ")),
        ],
        None,
        vec![],
    );
    assert_ne!(
        c.status[0], 200,
        "--rcfile rode on the approval: {}",
        c.body[0]
    );
}

/// M1: `python3 - <approved script>` runs stdin, not the script.
#[test]
fn sec23_r29_python_dash_does_not_borrow_a_script_approval() {
    let s = start();
    let job = Job::new(&s);
    let backup = job.py("backup.py");
    let arg = backup.to_string_lossy().into_owned();
    let a = interpreted(&s, "/usr/bin/python3", vec![arg.clone()], None, vec![]);
    assert_eq!(a.code(0), "APPROVAL_PENDING", "{}", a.body[0]);
    approve_scripts(&s);
    let a = interpreted(&s, "/usr/bin/python3", vec![arg.clone()], None, vec![]);
    assert_eq!(a.status[0], 200, "the approved script: {}", a.body[0]);
    let evil = job.py("evil.py");
    let b = interpreted(
        &s,
        "/usr/bin/python3",
        vec!["-".into(), arg],
        Some(evil),
        vec![],
    );
    assert_ne!(
        b.status[0], 200,
        "python3 - rode on the approval: {}",
        b.body[0]
    );
}

/// M1: a variable that slips code into the interpreter (ZDOTDIR, PYTHONPATH, NODE_OPTIONS …)
/// makes another client.
#[test]
fn sec23_r30_interpreter_variables_taint_a_script() {
    let s = start();
    let job = Job::new(&s);
    let backup = job.sh("backup.sh");
    let arg = backup.to_string_lossy().into_owned();
    let _ = interpreted(&s, "/bin/sh", vec![arg.clone()], None, vec![]);
    approve_scripts(&s);
    let a = interpreted(&s, "/bin/sh", vec![arg.clone()], None, vec![]);
    assert_eq!(a.status[0], 200, "the approved script: {}", a.body[0]);
    for (k, v) in [
        ("ZDOTDIR", "/tmp/sec23-invented"),
        ("PYTHONPATH", "/tmp/sec23-invented"),
        ("NODE_OPTIONS", "--require /tmp/sec23-invented/x.js"),
    ] {
        let b = interpreted(&s, "/bin/sh", vec![arg.clone()], None, vec![(k, v.into())]);
        assert_ne!(b.status[0], 200, "{k} rode on the approval: {}", b.body[0]);
    }
}

fn open_space(s: &Service) -> String {
    let id = cortex_core::ids::new_id("spc");
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO spaces(id, name, slug, color, ai_access, created_by, created_at) VALUES (?1, 'Work', 'work', '#00FF00', 'all', 'user', ?2)",
            params![id, s.state.now()],
        )
        .unwrap();
    id
}

fn space_of(s: &Service, rec: &str) -> Option<String> {
    s.state
        .db()
        .reader()
        .unwrap()
        .query_row("SELECT space_id FROM records WHERE id = ?1", [rec], |r| {
            r.get(0)
        })
        .unwrap()
}

fn card(s: &Service, rec: &str, suggested: Option<&str>) -> String {
    let payload = json!({"value": suggested, "confidence": 0.5});
    match cortex_core::inbox::add(
        &s.state.db().writer(),
        &cortex_core::inbox::NewItem::about("space_unsure", "record", rec, &payload),
        s.state.now(),
    )
    .unwrap()
    {
        cortex_core::inbox::Added::New(id) | cortex_core::inbox::Added::Existing(id) => id,
    }
}

/// M3: answering an Inbox card with another space moves Medical's entry out of it.
#[test]
fn sec23_r31_an_inbox_answer_does_not_move_out_of_medical() {
    let s = start();
    let work = open_space(&s);
    let id = card(&s, &s.medical_record, None);
    let (st, b) = window(
        &s,
        "POST",
        &format!("/api/inbox/{id}/resolve"),
        &json!({"action": "other", "value": work}),
    );
    assert!(refused(st), "{st} {b}");
    assert_eq!(
        space_of(&s, &s.medical_record).as_deref(),
        Some(s.medical_space.as_str())
    );
}

/// M3: taking an answer back ("undo") puts an entry back into Unsorted.
#[test]
fn sec23_r32_an_inbox_undo_does_not_move_out_of_medical() {
    let s = start();
    let id = card(&s, &s.plain_record, Some(&s.medical_space));
    // the person puts it into Medical (closing: no Touch ID)
    let (st, b) = window(
        &s,
        "POST",
        &format!("/api/inbox/{id}/resolve"),
        &json!({"action": "other", "value": s.medical_space}),
    );
    assert_eq!(st, 200, "{b}");
    assert_eq!(
        space_of(&s, &s.plain_record).as_deref(),
        Some(s.medical_space.as_str())
    );
    let (st, b) = window(&s, "POST", &format!("/api/inbox/{id}/undo"), &json!({}));
    assert!(refused(st), "{st} {b}");
    assert_eq!(
        space_of(&s, &s.plain_record).as_deref(),
        Some(s.medical_space.as_str())
    );
}

/// M3: a lesson scoped to Medical cannot be made global without Touch ID.
#[test]
fn sec23_r33_a_lesson_does_not_leave_medical_without_touch_id() {
    let s = start();
    let les = cortex_core::ids::new_id("les");
    s.state
        .db()
        .writer()
        .execute(
            "INSERT INTO lessons(id, title, rule, severity, confidence, created_at, updated_at, created_by, scope, space_id) \
             VALUES (?1, 'Dose', 'MEDSECRET take the pill at eight', 'med', 0.8, ?2, ?2, 'user', 'space', ?3)",
            params![les, s.state.now(), s.medical_space],
        )
        .unwrap();
    let (st, b) = window(
        &s,
        "PATCH",
        &format!("/api/lessons/{les}"),
        &json!({"scope": "global"}),
    );
    assert!(refused(st), "{st} {b}");
    let scope: String = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row("SELECT scope FROM lessons WHERE id = ?1", [&les], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(scope, "space");
}

/// M4: the program that asked is the one the person allows (through the app with Touch ID), and the
/// panel names it; a later impostor at the same name asks on its own.
#[test]
fn sec23_r34_the_allowed_program_is_the_one_that_asked() {
    let s = start();
    let ask = || vec![recall_req("Tauri desktop app")];
    let a = run(&s, under_agent(&s, &ask()));
    assert_eq!(a.code(0), "APPROVAL_PENDING", "{}", a.body[0]);
    let request = {
        let c = cortex_tools::clients::by_slug(&s.state.db().writer(), "claude-code")
            .unwrap()
            .unwrap();
        match cortex_tools::approval::standing(&s.state.db().writer(), &c, "recall", s.state.now())
            .unwrap()
        {
            cortex_tools::approval::Standing::Pending { request, .. } => request,
            other => panic!("{other:?}"),
        }
    };
    let app = run(
        &s,
        fake_app(
            &s,
            &[
                Req::new("GET", format!("/api/agents/approvals/{request}"), None),
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new(
                    "POST",
                    format!("/api/agents/approvals/{request}"),
                    Some(
                        json!({"decision": "allow", "la_proof": format!("SIGN:approval:{request}")}),
                    ),
                ),
            ],
        ),
    );
    assert!(
        app.body[0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("unsigned program at"),
        "the panel names the program: {}",
        app.body[0]
    );
    assert_eq!(app.status[2], 200, "{}", app.body[2]);
    let a = run(&s, under_agent(&s, &ask()));
    assert_eq!(a.status[0], 200, "the allowed program: {}", a.body[0]);
    let d = case_dir(&s);
    let other = copy_of_me(&d, "bin/claude");
    {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&other)
            .unwrap();
        f.write_all(b"another program").unwrap();
    }
    let p = plan(
        Start::Plain,
        Step {
            exe: other,
            ..Step::default()
        },
        vec![Step {
            exe: me(),
            ..Step::default()
        }],
        &ask(),
    );
    let c = run(&s, p);
    assert_ne!(
        c.status[0], 200,
        "an impostor rode on the approval: {}",
        c.body[0]
    );
}
