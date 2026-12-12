//! The phase-4 idea end to end, without a real AI (spec 10 phase 4 acceptance: "in Claude Code a
//! known lesson is handed in automatically"). The automatic stand-in for the owner's video:
//!
//! 1. A record with a known lesson, made through the lessons store as the detection would make it
//!    (candidate → lesson, with the person's own words as evidence) and then confirmed by the person
//!    (`POST /api/lessons/{id}/confirm` from a terminal).
//! 2. A running service (`cortex daemon`, port 7784, an invented home under `target/p4e/`).
//! 3. Claude Code's side of a session through the real hook client binary: `cortex hook
//!    session-start` and `cortex hook prompt` with the stdin JSON of 07 §3.2.
//! 4. Before the approval no memory leaves; the service opens a request, which is allowed the way
//!    the shell does it after Touch ID (`POST /api/agents/approvals/{id}` over the Unix socket).
//! 5. After it, the lesson's rule arrives in `additionalContext` within the time budget (07 §3.1:
//!    < 300 ms per hook, process start to exit), a `recall_log` row names the lesson and the
//!    lesson's trigger count went up.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stderr,
    clippy::too_many_lines,
    missing_docs,
    reason = "tests"
)]

use cortex_core::clock::{Clock, SystemClock};
use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
use cortex_core::keys::KeySource;
use cortex_core::lessons::store::{self, NewCandidate};
use cortex_core::lessons::{Draft, Evidence};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_cortex");
const PORT: &str = "7784";
const RULE: &str = "Use pnpm, never npm, to install packages in this repo.";
const RUN: &str = "run_00000000000000000000000e2e";
const WORDS: &str = "No, not npm! In this repo we always use pnpm to install packages.";

fn home(name: &str) -> PathBuf {
    let _ = Command::new(BIN).arg("--version").output(); // the first start is checked by macOS
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/p4e")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("home/.claude/projects")).unwrap();
    p.canonicalize().unwrap()
}

fn cmd(home: &Path) -> Command {
    let mut c = Command::new(BIN);
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home.join("home"))
        .env("CORTEX_HOME", home.join("rec"))
        .env("CORTEX_KEY_SOURCE", "file")
        .env("CORTEX_DEV", "1")
        .env("CORTEX_DISCOVERY_HOME", home.join("home"))
        .env("CORTEX_SERVICE_LABEL", "app.cortex.test-p4e")
        // spec 23: the test plays the app (debug builds with `dev-identity`, invented record only);
        // its `allow` still needs a Touch-ID proof signed with the app's key
        .env("CORTEX_DEV_CALLER", "app")
        .env("MallocSpaceEfficient", "1")
        .stdin(Stdio::null());
    c
}

fn hook(home: &Path, event: &str, input: &Value) -> (Output, Duration) {
    let mut c = cmd(home);
    c.args(["hook", event])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let t = Instant::now();
    let mut child = c.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (out, t.elapsed())
}

fn context(o: &Output) -> String {
    assert_eq!(o.status.code(), Some(0), "hooks always exit 0");
    let s = String::from_utf8_lossy(&o.stdout);
    if s.trim().is_empty() {
        return String::new();
    }
    let v: Value = serde_json::from_str(s.trim()).unwrap();
    v.pointer("/hookSpecificOutput/additionalContext")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// One request on the service's Unix socket (as the shell and the CLI send them).
fn uds(home: &Path, method: &str, path: &str, body: Option<&Value>, tty: bool) -> (u16, Value) {
    let mut s = std::os::unix::net::UnixStream::connect(home.join("rec/run/cortexd.sock")).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let payload = body.map(Value::to_string).unwrap_or_default();
    let tty = if tty { "x-cortex-tty: 1\r\n" } else { "" };
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\n{tty}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
        payload.len()
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let status = raw.split_whitespace().nth(1).unwrap().parse().unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let body = if head.to_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body;
        while let Some((size, tail)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if n == 0 || tail.len() < n {
                break;
            }
            out.push_str(&tail[..n]);
            rest = tail[n..].trim_start_matches("\r\n");
        }
        out
    } else {
        body.to_string()
    };
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

fn hex_of(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// The development key of the app's Touch-ID proofs (spec 23, tests/fixtures/la/).
fn dev_key() -> ring::signature::EcdsaKeyPair {
    let h = include_str!("fixtures/la/dev_key.pk8.hex").trim();
    let der: Vec<u8> = (0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap())
        .collect();
    ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
        &der,
        &ring::rand::SystemRandom::new(),
    )
    .unwrap()
}

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn daemon(home: &Path) -> Daemon {
    let d = Daemon(
        cmd(home)
            .args(["daemon", "--port", PORT])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while cmd(home)
        .args(["--json", "status"])
        .output()
        .unwrap()
        .status
        .code()
        != Some(0)
    {
        assert!(Instant::now() < deadline, "the test service did not start");
        std::thread::sleep(Duration::from_millis(200));
    }
    d
}

/// The record with the person's correction and the lesson the detection makes of it.
fn seed(home: &Path) -> String {
    let rec =
        cortex_core::Record::open(Some(&home.join("rec")), &KeySource::File, &SystemClock).unwrap();
    let mut w = rec.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let ledger = cortex_core::ledger::Ledger::load(&tx, &SystemClock).unwrap();
    let src = cortex_core::record::ensure_source(
        &tx,
        "claude_code",
        "Claude Code",
        None,
        SystemClock.now_ms(),
    )
    .unwrap();
    let conv = NormConversation {
        external_id: "old-session".into(),
        title: Some("Frontend set-up".into()),
        ..NormConversation::default()
    };
    let msgs = [
        NormMessage {
            external_id: "a1".into(),
            speaker: "assistant".into(),
            author: "machine".into(),
            text: "I'll run npm install to add the dependencies.".into(),
            ..NormMessage::default()
        },
        NormMessage {
            external_id: "u1".into(),
            speaker: "user".into(),
            author: "human".into(),
            text: WORDS.into(),
            ..NormMessage::default()
        },
    ];
    let st = store_batch(
        &tx,
        &ledger,
        &src,
        "claude_code",
        "import",
        &conv,
        &msgs,
        Capture::Import,
    )
    .unwrap();
    let words = st.ids[1].clone();
    let conv_id: String = tx
        .query_row(
            "SELECT conversation_id FROM records WHERE id = ?1",
            [&words],
            |r| r.get(0),
        )
        .unwrap();
    let draft = Draft {
        lesson: json!({
            "polarity": "negative", "category": "process", "title": "pnpm, not npm",
            "mistake": "Ran npm install in a pnpm repo.",
            "correction": "Use pnpm to install packages.",
            "rule": RULE,
            "applies_when": "installing or adding JavaScript packages, npm install, package manager",
            "never_when": "",
            "triggers": {"keywords": ["npm", "pnpm", "install", "package"], "tools": ["Bash"], "commands": ["npm install"], "file_globs": []},
            "scope": "global", "severity": "high", "confidence": 0.9, "examples": [], "evidence": [],
        }),
        evidence: vec![Evidence {
            record_id: words.clone(),
            role: "correction".into(),
            quote_start: 0,
            quote_end: WORDS.chars().count(),
        }],
        c: 0.9,
        by: "template",
        prompt_version: "lesson_template.v1",
    };
    let now = SystemClock.now_ms();
    // the merge run of the lessons step that makes the lesson (rules only, no model)
    tx.execute(
        "INSERT INTO derivation_runs(id, step, agent, mode, started_at, status) VALUES (?1, 'detect_lessons', 'cortex.lessons', 'no_ai', ?2, 'ok')",
        rusqlite::params![RUN, now],
    )
    .unwrap();
    let cand = store::add_candidate(
        &tx,
        &NewCandidate {
            moment_id: None,
            conversation_id: Some(&conv_id),
            source: "moment",
            draft: &draft,
            signals: &["explicit_no"],
            src: 1.0,
            occurred_at: now,
            replaces: None,
            run_id: None,
        },
        now,
    )
    .unwrap();
    let cand = store::candidate(&tx, &cand).unwrap().unwrap();
    let tok = cortex_core::ingest::chunk::Cl100k::new().unwrap();
    let lesson = store::create_lesson(&tx, &cand, &tok, RUN, now)
        .unwrap()
        .expect("a lesson with evidence");
    tx.commit().unwrap();
    lesson
}

#[test]
#[cfg_attr(
    not(feature = "dev-identity"),
    ignore = "spec 23: needs `--features cortex/dev-identity` (the test plays the signed app)"
)]
fn a_known_lesson_reaches_claude_code_through_the_hooks() {
    let home = home("lesson");
    let lesson = seed(&home);
    let _d = daemon(&home);

    // the person confirms the lesson (Lessons page or a terminal)
    let (st, v) = uds(
        &home,
        "POST",
        &format!("/api/lessons/{lesson}/confirm"),
        Some(&json!({})),
        true,
    );
    assert_eq!(st, 200, "{v}");
    let (_, v) = uds(&home, "GET", &format!("/api/lessons/{lesson}"), None, false);
    assert_eq!(v["lesson"]["rule"], RULE);
    assert_eq!(v["lesson"]["status"], "active", "{v}");
    let triggered_before = v["lesson"]["times_triggered"].as_i64().unwrap_or(0);

    let cwd = home.join("home/projects/shop");
    std::fs::create_dir_all(&cwd).unwrap();
    let start = |session: &str| {
        json!({"session_id": session, "transcript_path": "", "cwd": cwd, "hook_event_name": "SessionStart",
               "source": "startup", "permission_mode": "default"})
    };
    let prompt = |session: &str, text: &str| {
        json!({"session_id": session, "transcript_path": "", "cwd": cwd, "hook_event_name": "UserPromptSubmit",
               "permission_mode": "default", "prompt": text})
    };

    // before the approval: no memory leaves, the person is asked once, a request is open
    let (o, _) = hook(&home, "session-start", &start("s0"));
    assert_eq!(context(&o), "");
    let note: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(
        note["systemMessage"]
            .as_str()
            .unwrap()
            .contains("allow Claude Code"),
        "{note}"
    );
    let (o, _) = hook(
        &home,
        "prompt",
        &prompt("s0", "Add zod to the frontend with npm install, please."),
    );
    assert_eq!(context(&o), "", "nothing before the approval");
    let (st, open) = uds(&home, "GET", "/api/agents/approvals", None, false);
    assert_eq!(st, 200, "{open}");
    let req = open["requests"][0]["request"].as_str().unwrap().to_string();
    assert_eq!(open["requests"][0]["client"], "claude-code");
    assert_eq!(
        open["requests"][0]["reason"],
        "allow Claude Code to read from your CORTEX record"
    );

    // the shell after Touch ID: allow over the socket with a proof signed by the app's key (spec
    // 23 §3 rule 2; here the development key of tests/fixtures/la/)
    let (st, v) = uds(
        &home,
        "POST",
        &format!("/api/agents/approvals/{req}"),
        Some(&json!({"decision": "allow", "via": "touch_id"})),
        false,
    );
    assert_eq!(st, 401, "no allow without the Touch-ID proof: {v}");
    let key = dev_key();
    let (st, v) = uds(
        &home,
        "POST",
        "/api/la/key",
        Some(&json!({"public_key": hex_of(ring::signature::KeyPair::public_key(&key).as_ref())})),
        false,
    );
    assert_eq!(st, 200, "{v}");
    let purpose = format!("approval:{req}");
    let (_, c) = uds(
        &home,
        "POST",
        "/api/la/challenge",
        Some(&json!({"purpose": purpose})),
        false,
    );
    let nonce = c["nonce"].as_str().unwrap().to_string();
    let sig = key
        .sign(
            &ring::rand::SystemRandom::new(),
            format!("cortex-la-proof-v1\n{nonce}\n{purpose}").as_bytes(),
        )
        .unwrap();
    let (st, v) = uds(
        &home,
        "POST",
        &format!("/api/agents/approvals/{req}"),
        Some(
            &json!({"decision": "allow", "via": "touch_id", "la_proof": {"nonce": nonce, "signature": hex_of(sig.as_ref())}}),
        ),
        false,
    );
    assert_eq!((st, v["approval"].as_str()), (200, Some("approved")), "{v}");

    // a new Claude Code session: the brief at the start
    let (o, took) = hook(&home, "session-start", &start("s1"));
    let brief = context(&o);
    eprintln!("session-start {} ms:\n{brief}", took.as_millis());

    // prompts of fresh sessions: the rule arrives with every one, within the budget
    let mut times = Vec::new();
    for i in 0..10 {
        let (o, took) = hook(
            &home,
            "prompt",
            &prompt(
                &format!("p{i}"),
                "Add zod to the frontend with npm install, please.",
            ),
        );
        let c = context(&o);
        assert!(
            c.contains(RULE),
            "prompt {i}: the lesson is not in the context:\n{c}"
        );
        let short = format!("[L:{}]", &lesson[lesson.len() - 6..]);
        assert!(
            c.contains(&short),
            "the lesson is cited by its id ({short}):\n{c}"
        );
        assert!(c.starts_with("<cortex_memory"), "{c}");
        times.push(took);
    }
    times.sort();
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    eprintln!(
        "prompt hook, process start to exit: p50 {} ms, p95 {} ms",
        times[times.len() / 2].as_millis(),
        p95.as_millis()
    );
    assert!(
        p95 < Duration::from_millis(300),
        "p95 {p95:?} over the 300 ms budget (07 §3.1)"
    );
    // in the session that had the brief, the lesson is not repeated but named
    if brief.contains(RULE) {
        let (o, _) = hook(
            &home,
            "prompt",
            &prompt("s1", "Add zod to the frontend with npm install, please."),
        );
        let c = context(&o);
        assert!(!c.contains(RULE) || c.is_empty(), "{c}");
    }

    // the recall log names the lesson; its trigger count went up
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let (_, log) = uds(
            &home,
            "GET",
            "/api/recall-log?client=claude-code&limit=50",
            None,
            false,
        );
        let (_, l) = uds(&home, "GET", &format!("/api/lessons/{lesson}"), None, false);
        let rows = log["rows"].as_array().cloned().unwrap_or_default();
        let hooks: Vec<&Value> = rows.iter().filter(|r| r["channel"] == "hook").collect();
        let triggered = l["lesson"]["times_triggered"].as_i64().unwrap_or(0);
        if hooks.len() >= 10 && triggered >= triggered_before + 10 {
            let (_, one) = uds(
                &home,
                "GET",
                &format!("/api/recall-log/{}", hooks[0]["id"].as_str().unwrap()),
                None,
                false,
            );
            assert!(
                one.to_string().contains(&lesson),
                "the read names the lesson: {one}"
            );
            assert!(
                one.to_string().contains(RULE),
                "the exact text that went to the AI: {one}"
            );
            eprintln!(
                "recall_log rows (hook): {}, times_triggered {triggered_before} → {triggered}",
                hooks.len()
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "recall_log hook rows {} / times_triggered {triggered} (before {triggered_before})",
            hooks.len()
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // the owner's way to make a lesson (PROGRESS, phase 4, step 3) and the CLI commands that are
    // tools: each reaches its tool through the service's one tool door
    let cli = |args: &[&str]| {
        let o = cmd(&home).args(args).output().unwrap();
        (
            o.status.code().unwrap_or(-1),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
        )
    };
    let (code, out) = cli(&[
        "--json",
        "correct",
        "--mistake",
        "Pushed to main directly",
        "--fix",
        "Open a branch",
        "--rule",
        "Never push to main; open a branch.",
        "--severity",
        "critical",
    ]);
    assert_eq!(code, 0, "{out}");
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(
        v["created"], true,
        "--json prints the tool's structuredContent: {v}"
    );
    let (code, out) = cli(&["lessons", "--all"]);
    assert_eq!(code, 0);
    assert!(out.contains("Never push to main; open a branch."), "{out}");
    for (args, want) in [
        (&["ask", "pnpm", "or", "npm?"][..], 0),
        (
            &[
                "decide",
                "Package",
                "manager",
                "--decision",
                "pnpm",
                "--reasoning",
                "one lockfile",
            ],
            0,
        ),
        (&["directions", "--status", "open"], 0),
        (&["dead-ends", "npm"], 0),
        (
            &["timeline", "--from", "2026-01", "--granularity", "month"],
            0,
        ),
        (&["first", "pnpm"], 0),
        (&["next"], 0),
        (&["notes"], 0),
        (&["note", "No such note"], 4),
        (&["note", "new", "A note"], 6),
        (&["outcome", "dir_00000000000000000000000000", "worked"], 4),
        (&["tool", "search", "--json", r#"{"query": "pnpm"}"#], 0),
        (&["tool", "search", "{\"limit\": \"x\"}"], 2),
    ] {
        let (code, out) = cli(args);
        assert_eq!(code, want, "cortex {args:?}: {out}");
    }

    // Settings → AI agents shows Claude Code as allowed
    let (_, agents) = uds(&home, "GET", "/api/agents", None, false);
    assert!(agents["agents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["slug"] == "claude-code" && a["approval"] == "approved"));
}
