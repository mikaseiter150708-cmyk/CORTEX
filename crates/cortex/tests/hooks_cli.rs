//! The `cortex` binary as Claude Code and a person use it: hooks end to end (process start to exit)
//! against a real service, fail-open without one, the installer round trip on an invented Claude Code
//! settings file, and the exit codes of 07 §4.2.
//!
//! Everything lives in a short temporary folder (an invented home, a record with a key file, port
//! 7794); the launchd label is a test label, so nothing here can reach the person's service or
//! `~/.claude`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stderr,
    clippy::too_many_lines,
    missing_docs,
    reason = "tests"
)]

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_cortex");

/// The first start of a freshly linked binary is checked by macOS and takes seconds; that is not
/// the hook's time, so every test starts the binary once before it measures anything.
fn warm() {
    static WARM: std::sync::Once = std::sync::Once::new();
    WARM.call_once(|| {
        let _ = Command::new(BIN).arg("--version").output();
    });
}

/// A fresh invented home for one test, removed when the test ends. It lives in a short temporary
/// folder, not under `target/`: the service's socket path (`<home>/rec/run/cortexd.sock`) must stay
/// under the 104 bytes macOS allows, and a checkout or worktree with a long path would exceed it.
struct TestHome {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl std::ops::Deref for TestHome {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

fn hk(name: &str) -> TestHome {
    warm();
    let tmp = std::env::temp_dir();
    // a long `TMPDIR` (some sandboxes set one) would break the socket path again
    let base = if tmp.as_os_str().len() <= 60 {
        tmp
    } else {
        PathBuf::from("/tmp")
    };
    let dir = tempfile::Builder::new()
        .prefix(&format!("ck{}", &name[..1]))
        .tempdir_in(base)
        .unwrap();
    let path = dir.path().canonicalize().unwrap();
    assert!(
        path.join("rec/run/cortexd.sock").as_os_str().len() <= 100,
        "{} is too long for a socket path",
        path.display()
    );
    TestHome { _dir: dir, path }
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
        .env("CORTEX_SERVICE_LABEL", "app.cortex.test-hk")
        // spec 23: the test service answers every connection as the person at a terminal, whatever
        // process tree the test runs in (debug builds with `dev-identity`, invented record only)
        .env("CORTEX_DEV_CALLER", "human-tty")
        .env("MallocSpaceEfficient", "1")
        .stdin(Stdio::null());
    c
}

fn run(home: &Path, args: &[&str], stdin: Option<&str>) -> (Output, Duration) {
    let mut c = cmd(home);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin.is_some() {
        c.stdin(Stdio::piped());
    }
    let start = Instant::now();
    let mut child = c.spawn().unwrap();
    if let Some(i) = stdin {
        let mut s = child.stdin.take().unwrap();
        s.write_all(i.as_bytes()).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    (out, start.elapsed())
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn daemon(home: &Path) -> Daemon {
    std::fs::create_dir_all(home.join("home/.claude/projects")).unwrap();
    let child = cmd(home)
        .args(["daemon", "--port", "7794"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let d = Daemon(child);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (o, _) = run(home, &["--json", "status"], None);
        if code(&o) == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "the test service did not start");
        std::thread::sleep(Duration::from_millis(200));
    }
    d
}

fn p95(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[(v.len() * 95).div_ceil(100) - 1]
}

/// p95 of 20 runs of one hook, process start to exit.
fn hook_p95(home: &Path, ev: &str) -> Duration {
    let mut t = Vec::new();
    for _ in 0..20 {
        let (o, took) = run(home, &["hook", ev], Some(&hook_input(ev)));
        assert_eq!(code(&o), 0);
        t.push(took);
    }
    p95(t)
}

/// More runnable threads than cores: a wall-clock measurement then times the scheduler.
const OVERLOADED: f64 = 1.0;

/// The one-minute load average per core (`sysctl -n vm.loadavg` prints `{ 3.21 2.10 1.90 }`).
fn load_per_core() -> f64 {
    let out = Command::new("/usr/sbin/sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let one: f64 = out
        .split_whitespace()
        .find_map(|w| w.parse().ok())
        .unwrap_or(0.0);
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    #[allow(clippy::cast_precision_loss, reason = "a core count")]
    let c = cores as f64;
    one / c
}

/// The service's own p95 for a hook event, in ms (`GET /api/hooks/metrics` on its socket; spec 23:
/// the token lives only in the service's memory, so the test asks like the CLI does).
fn service_p95_ms(home: &Path, ev: &str) -> u64 {
    use std::io::Read;
    let mut s = cortex_sys::link::connect(&home.join("rec/run/cortexd.sock")).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "GET /api/hooks/metrics HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, "{}"));
    let body = if head.to_lowercase().contains("transfer-encoding: chunked") {
        body.split("\r\n").nth(1).unwrap_or("{}").to_string()
    } else {
        body.to_string()
    };
    let m: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    // the service names the events as the hooks send them (`prompt`, `pre-tool`, …)
    let key = m
        .as_object()
        .and_then(|o| o.keys().find(|k| k.replace('_', "-") == ev).cloned())
        .expect("the service names a time for every hook event");
    m[key]["p95_ms"].as_u64().unwrap()
}

fn hook_input(event: &str) -> String {
    match event {
        "session-start" => json!({"session_id": "hk-1", "transcript_path": "", "cwd": "/tmp", "hook_event_name": "SessionStart", "source": "startup"}),
        "prompt" => json!({"session_id": "hk-1", "cwd": "/tmp", "hook_event_name": "UserPromptSubmit", "prompt": "how do we render the turntable at 4K?"}),
        "pre-tool" => json!({"session_id": "hk-1", "cwd": "/tmp", "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": "rm -rf build"}}),
        "stop" => json!({"session_id": "hk-1", "transcript_path": "", "hook_event_name": "Stop", "stop_hook_active": false}),
        _ => json!({"session_id": "hk-1", "transcript_path": "", "hook_event_name": "SessionEnd", "reason": "other"}),
    }
    .to_string()
}

fn assert_hook_output(event: &str, o: &Output) {
    assert_eq!(code(o), 0, "{event}: hooks always exit 0");
    let out = String::from_utf8_lossy(&o.stdout);
    if !out.trim().is_empty() {
        let v: Value = serde_json::from_str(out.trim()).unwrap();
        assert!(v.is_object(), "{event}: {out}");
        assert_ne!(v["decision"], "block");
        assert_ne!(v["continue"], false);
    }
}

#[test]
fn hooks_fail_open_quickly_without_a_service() {
    let home = hk("noservice");
    for ev in ["session-start", "prompt", "pre-tool", "stop", "session-end"] {
        let (o, took) = run(&home, &["hook", ev], Some(&hook_input(ev)));
        assert_eq!(code(&o), 0, "{ev}");
        assert!(o.stdout.is_empty(), "{ev}: {:?}", o.stdout);
        assert!(took < Duration::from_millis(300), "{ev}: {took:?}");
    }
    // nonsense on stdin, an unknown event: still exit 0 and silent
    let (o, _) = run(&home, &["hook", "prompt"], Some("{not json"));
    assert_eq!((code(&o), o.stdout.len()), (0, 0));
    let (o, _) = run(&home, &["hook", "Notification"], Some("{}"));
    assert_eq!((code(&o), o.stdout.len()), (0, 0));
    // every failure is one line in hooks.log without content
    let log = std::fs::read_to_string(home.join("rec/logs/hooks.log")).unwrap();
    assert!(log.lines().count() >= 7);
    assert!(
        !log.contains("turntable"),
        "the prompt never reaches the log"
    );
    assert!(log.contains("\"outcome\":\"unavailable\""));
}

#[test]
#[cfg_attr(
    not(feature = "dev-identity"),
    ignore = "spec 23: needs `--features cortex/dev-identity` to pin the caller of the test service"
)]
fn hooks_against_a_running_service_stay_within_the_time_budget() {
    let home = hk("service");
    let _d = daemon(&home);
    // contract: exit 0, stdout empty or a non-blocking JSON object
    for ev in ["session-start", "prompt", "pre-tool", "stop", "session-end"] {
        let (o, _) = run(&home, &["hook", ev], Some(&hook_input(ev)));
        assert_hook_output(ev, &o);
    }
    // an active stop hook ends at once
    let (o, _) = run(
        &home,
        &["hook", "stop"],
        Some(r#"{"session_id":"x","stop_hook_active":true}"#),
    );
    assert_hook_output("stop", &o);
    // time, process start to exit (07 §5: prompt < 300 ms p95, stop < 20 ms). The wall clock of a
    // process start is the machine's as much as the hook's: with more runnable threads than cores
    // (parallel builds), it measures the scheduler. So (D-067): a p95 over its budget counts only on
    // a machine that is not overloaded; under measured overload the round runs once more, and if it
    // is still over, the service's own time for the event (`GET /api/hooks/metrics`) is held to the
    // same budget instead and the report says so. The budgets themselves are unchanged.
    let mut report = Vec::new();
    for ev in ["session-start", "prompt", "pre-tool", "stop", "session-end"] {
        // the debug binary's own start is part of it; the release target for stop is 20 ms
        let budget = Duration::from_millis(if ev == "stop" { 60 } else { 300 });
        let mut p = hook_p95(&home, ev);
        let mut note = String::new();
        if p >= budget {
            let load = load_per_core();
            assert!(
                load > OVERLOADED,
                "{ev}: p95 {p:?} over {budget:?} at load {load:.2} per core"
            );
            p = hook_p95(&home, ev);
            if p >= budget {
                let svc = service_p95_ms(&home, ev);
                let own = if ev == "stop" { 20 } else { 300 };
                assert!(
                    svc < own,
                    "{ev}: service p95 {svc} ms over {own} ms (wall clock {p:?} at load {load:.2} per core)"
                );
                note = format!(
                    " (machine overloaded, {load:.1} per core: wall clock not judged; service p95 {svc} ms)"
                );
            }
        }
        // the service's own time is held to the budget every time (it is the machine's least)
        let svc = service_p95_ms(&home, ev);
        let own = if ev == "stop" { 20 } else { 300 };
        assert!(svc < own, "{ev}: service p95 {svc} ms over {own} ms");
        report.push(format!(
            "{ev} p95 {} ms, service {svc} ms{note}",
            p.as_millis()
        ));
    }
    eprintln!("hook timings (debug build): {}", report.join(" · "));
    // exit codes against the running service
    let (o, _) = run(&home, &["--json", "search", "anything"], None);
    assert_eq!(code(&o), 0);
    // the person at an interactive terminal writes as the human (07 §4.1): `correct` and `decide`
    let (o, _) = run(
        &home,
        &[
            "--json",
            "correct",
            "--mistake",
            "Pushed to main",
            "--fix",
            "Open a branch",
            "--rule",
            "Never push to main.",
        ],
        None,
    );
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let rec = v["record"].as_str().unwrap().to_string();
    let (o, _) = run(
        &home,
        &[
            "--json",
            "tool",
            "open_entry",
            &json!({"id": rec}).to_string(),
        ],
        None,
    );
    let e: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(e["entry"]["author"], "human", "{e}");
    // forget: the effects, then "Touch ID in the app" (exit 6); nothing is changed from a terminal
    let (o, _) = run(&home, &["--json", "forget", &rec, "--yes"], None);
    assert_eq!(code(&o), 6, "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains("\"effects\"") && out.contains("NEEDS_CONFIRMATION"),
        "{out}"
    );
    let (o, _) = run(
        &home,
        &[
            "--json",
            "tool",
            "open_entry",
            &json!({"id": rec}).to_string(),
        ],
        None,
    );
    assert_eq!(code(&o), 0, "the entry is still there");
    let (o, _) = run(&home, &["verify"], None);
    assert_eq!(code(&o), 0, "the chain verifies");
    let (o, _) = run(&home, &["--json", "--pretty", "status"], None);
    assert_eq!(code(&o), 0);
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("\n  "),
        "pretty JSON"
    );
    let (o, _) = run(
        &home,
        &["--json", "open", "rec_01JFA2000000000000000000000"],
        None,
    );
    assert_eq!(code(&o), 4, "{}", String::from_utf8_lossy(&o.stdout));
    let (o, _) = run(&home, &["verify"], None);
    assert_eq!(code(&o), 0);
    let (o, _) = run(&home, &["-q", "status"], None);
    assert_eq!((code(&o), o.stdout.len()), (0, 0));
    // routes other packages bring: 0 once they are in the service, 6 before
    for args in [
        &["recall", "render the turntable"][..],
        &["lessons", "--all"],
        &["tool", "list"],
        &["agents", "list"],
        &["config", "list"],
    ] {
        let (o, _) = run(&home, args, None);
        assert!(matches!(code(&o), 0 | 6), "{args:?}: {}", code(&o));
    }
    let (o, _) = run(&home, &["config", "path"], None);
    assert_eq!(code(&o), 0);
    assert!(String::from_utf8_lossy(&o.stdout)
        .trim()
        .ends_with("cortex.toml"));

    // the service's own numbers
    let (o, _) = run(&home, &["--json", "hooks", "test"], None);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["service"], true, "{v}");
    assert_eq!(v["hooks"].as_array().unwrap().len(), 5, "{v}");
    for h in v["hooks"].as_array().unwrap() {
        assert_eq!(h["exit"], 0, "{h}");
        assert!(
            h["problem"].is_null() || h["problem"].as_str().unwrap().starts_with("slower"),
            "{h}"
        );
    }
}

#[test]
fn installer_round_trip_on_an_invented_settings_file() {
    let home = hk("install");
    let settings = home.join("home/.claude/settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let original = r#"{
  "model": "opus",
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "/usr/local/bin/guard.sh"
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "say done"
          }
        ]
      }
    ]
  },
  "statusLine": {
    "type": "command",
    "command": "line.sh"
  }
}
"#;
    std::fs::write(&settings, original).unwrap();
    let s = settings.to_str().unwrap();
    // without a terminal and without --yes: the diff, exit 6, nothing written
    let (o, _) = run(&home, &["hooks", "install", "--settings", s], None);
    assert_eq!(code(&o), 6, "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).contains('+'));
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), original);
    // dry run: the diff, exit 0, nothing written
    let (o, _) = run(
        &home,
        &["hooks", "install", "--settings", s, "--dry-run"],
        None,
    );
    assert_eq!(code(&o), 0);
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), original);
    // install
    let (o, _) = run(
        &home,
        &["--json", "hooks", "install", "--settings", s, "--yes"],
        None,
    );
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["changed"], true);
    let backup = PathBuf::from(v["backup"].as_str().unwrap());
    assert!(backup.starts_with(home.join("rec/backups/config/claude-code")));
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), original);
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(after["model"], "opus");
    assert_eq!(after["statusLine"]["command"], "line.sh");
    assert_eq!(after["hooks"]["Stop"][0]["hooks"][0]["command"], "say done");
    let ours = after["hooks"]["Stop"][1]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    // the stable link on the Mac; on Windows the program itself (D-104)
    let bin = if cfg!(windows) {
        PathBuf::from(BIN)
    } else {
        home.join("rec/bin/cortex")
    };
    assert_eq!(ours, format!("\"{}\" hook stop", bin.display()));
    assert_eq!(
        after["hooks"]["PreToolUse"].as_array().unwrap().len(),
        1,
        "pre-tool is off by default"
    );
    // status: all installed, pre-tool off
    let (o, _) = run(&home, &["--json", "hooks", "status", "--settings", s], None);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    // a second install changes nothing
    let (o, _) = run(
        &home,
        &["--json", "hooks", "install", "--settings", s, "--yes"],
        None,
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["changed"], false);
    // somebody edits our prompt entry: status sees it, --fix repairs it
    let mut edited = after.clone();
    edited["hooks"]["UserPromptSubmit"][0]["hooks"][0]["timeout"] = json!(99);
    std::fs::write(&settings, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
    let (o, _) = run(&home, &["--json", "hooks", "status", "--settings", s], None);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["state"] == "changed"));
    let (o, _) = run(
        &home,
        &["hooks", "status", "--settings", s, "--fix", "--yes"],
        None,
    );
    assert_eq!(code(&o), 0);
    let (o, _) = run(&home, &["--json", "hooks", "status", "--settings", s], None);
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["ok"],
        true
    );
    // with pre-tool, then uninstall: byte for byte the original
    let (o, _) = run(
        &home,
        &[
            "hooks",
            "install",
            "--settings",
            s,
            "--events",
            "session-start,prompt,pre-tool,stop,session-end",
            "--yes",
        ],
        None,
    );
    assert_eq!(code(&o), 0);
    let mid: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(mid["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
    let (o, _) = run(
        &home,
        &["hooks", "uninstall", "--settings", s, "--yes"],
        None,
    );
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), original);
    // a file that is not JSON is never touched
    std::fs::write(&settings, "{ broken").unwrap();
    let (o, _) = run(&home, &["hooks", "install", "--settings", s, "--yes"], None);
    assert_eq!(code(&o), 2);
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{ broken");
    // a missing file is created; uninstall leaves an empty object
    let fresh = home.join("home/proj/.claude/settings.json");
    let f = fresh.to_str().unwrap();
    let (o, _) = run(&home, &["hooks", "install", "--settings", f, "--yes"], None);
    assert_eq!(code(&o), 0);
    let (o, _) = run(
        &home,
        &["hooks", "uninstall", "--settings", f, "--yes"],
        None,
    );
    assert_eq!(code(&o), 0);
    assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "{}\n");
    // "disableAllHooks" is reported and kept
    std::fs::write(&settings, r#"{"disableAllHooks": true}"#).unwrap();
    let (o, _) = run(&home, &["hooks", "install", "--settings", s, "--yes"], None);
    assert_eq!(code(&o), 0);
    assert!(String::from_utf8_lossy(&o.stderr).contains("disableAllHooks"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v["disableAllHooks"], true);
}

#[test]
fn exit_codes_of_the_command_line() {
    let home = hk("exits");
    // usage: 2
    let (o, _) = run(&home, &["no-such-command"], None);
    assert_eq!(code(&o), 2);
    let (o, _) = run(&home, &["hooks", "boot"], None);
    assert_eq!(code(&o), 2);
    let (o, _) = run(
        &home,
        &[
            "hooks",
            "install",
            "--events",
            "boot",
            "--settings",
            "/tmp/x/settings.json",
        ],
        None,
    );
    assert_eq!(code(&o), 2);
    // later phases: 6, with the phase named
    let (o, _) = run(&home, &["completions", "zsh"], None);
    assert_eq!(code(&o), 0);
    let z = String::from_utf8_lossy(&o.stdout);
    assert!(
        z.starts_with("#compdef cortex") && z.contains("forget) compadd --"),
        "{z}"
    );
    let (o, _) = run(&home, &["--json", "proxy", "status"], None);
    assert_eq!(code(&o), 6, "proxy belongs to phase 6");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["error"]["code"], "FEATURE_DISABLED");
    // forget asks the service for the effects first: without one, 3
    let (o, _) = run(&home, &["--json", "forget", "rec_1"], None);
    assert_eq!(code(&o), 3);
    // phase 7: backup needs its target folder (2); export without a service is 3
    let (o, _) = run(&home, &["--json", "backup"], None);
    assert_eq!(code(&o), 2);
    let (o, _) = run(&home, &["--json", "export"], None);
    assert_eq!(code(&o), 3);
    // no service for this record: 3, and no attempt to start the person's launchd service
    let (o, took) = run(&home, &["--json", "status"], None);
    assert_eq!(code(&o), 3);
    assert!(took < Duration::from_secs(2), "{took:?}");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["error"]["code"], "CORTEX_UNAVAILABLE");
    // help is not an error
    let (o, _) = run(&home, &["--help"], None);
    assert_eq!(code(&o), 0);
    let help = String::from_utf8_lossy(&o.stdout);
    for c in [
        "recall", "lessons", "hooks", "hook", "tool", "agents", "config", "lock", "logs",
    ] {
        assert!(help.contains(&format!("\n  {c} ")), "help lists {c}");
    }
}
