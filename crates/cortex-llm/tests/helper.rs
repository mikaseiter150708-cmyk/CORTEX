//! The helper process `cortex-llm` from outside (spec 22 §4, §5, §7): the acceptance tests of §10
//! that are about the process itself — test 3 (no network), test 9 (memory pressure, the helper's
//! side), test 12 (no texts in logs, the helper's side) — and its life cycle (60 s idle rule, ended
//! by the service). The debug binary runs with its scripted stand-in engine (`--test-engine`), so
//! no model file is needed; the sandbox, the socket and the pressure watch are the real ones.
// the sandbox and the socket pair are macOS's; on Windows the helper refuses to run (D-104)
#![cfg(target_os = "macos")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code"
)]

use cortex_llm::proto::{self, Reply, Request, Turn};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Helper {
    child: Child,
    sock: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn(extra: &[&str], env: &[(&str, &str)], stderr: Stdio) -> Helper {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cortex-llm"));
    cmd.arg("--test-engine")
        .args(extra)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(env.iter().copied())
        .stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs)))
        .stdout(Stdio::null())
        .stderr(stderr);
    let child = cmd.spawn().unwrap();
    let reader = BufReader::new(ours.try_clone().unwrap());
    ours.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut h = Helper {
        child,
        sock: ours,
        reader,
    };
    match h.read() {
        Reply::Ready { .. } => {}
        other => panic!("first line {other:?}"),
    }
    h
}

impl Helper {
    fn send(&mut self, r: &Request) {
        self.sock.write_all(proto::line(r).as_bytes()).unwrap();
    }
    fn read(&mut self) -> Reply {
        let mut line = String::new();
        self.reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        self.reader.read_line(&mut line).unwrap();
        serde_json::from_str(line.trim()).unwrap_or_else(|_| panic!("unreadable {line:?}"))
    }
    fn gone_within(&mut self, limit: Duration) -> Option<Duration> {
        let t = Instant::now();
        while t.elapsed() < limit {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return Some(t.elapsed());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

fn complete(id: u64, text: &str) -> Request {
    Request::Complete {
        id,
        system: format!("You sort entries. {text}"),
        messages: vec![Turn {
            role: "user".into(),
            content: text.into(),
        }],
        max_tokens: 64,
        temperature: 0.0,
        grammar: Some("root ::= \"{}\"".into()),
        stream: true,
    }
}

/// Spec 22 test 3: the helper holds no socket but its Unix socket (`lsof`), and a network attempt
/// fails at the sandbox — a TCP connection to a port that is listening is refused with `EPERM`.
#[test]
fn t22_03_no_network_for_cortex_llm() {
    let mut h = spawn(&[], &[], Stdio::null());
    let pid = h.child.id().to_string();
    let inet = Command::new("/usr/sbin/lsof")
        .args(["-n", "-P", "-a", "-p", &pid, "-i"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&inet.stdout).trim().is_empty(),
        "internet sockets: {}",
        String::from_utf8_lossy(&inet.stdout)
    );
    let unix = Command::new("/usr/sbin/lsof")
        .args(["-n", "-P", "-a", "-p", &pid, "-U"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&unix.stdout).contains("unix"),
        "its one Unix socket is there"
    );
    // a port that answers: a refusal can only come from the sandbox
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    h.send(&Request::ProbeNetwork { id: 9, port });
    match h.read() {
        Reply::Probe { blocked, errno, .. } => {
            assert!(blocked, "the sandbox refused it (errno {errno})");
            assert_eq!(errno, 1, "EPERM");
        }
        other => panic!("{other:?}"),
    }
    // and the probe itself opened nothing that stayed
    let inet = Command::new("/usr/sbin/lsof")
        .args(["-n", "-P", "-a", "-p", &pid, "-i"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&inet.stdout).trim(), "");
}

/// Spec 22 test 9 (the helper's side): at a simulated pressure `warn` the helper ends within 2 s.
#[test]
fn t22_09_memory_pressure_ends_the_helper_within_2_s() {
    let dir = tempfile::tempdir().unwrap();
    let level = dir.path().join("pressure");
    std::fs::write(&level, "normal").unwrap();
    let level_s = level.to_string_lossy().into_owned();
    let mut h = spawn(
        &[],
        &[("CORTEX_LLM_PRESSURE_FILE", level_s.as_str())],
        Stdio::null(),
    );
    h.send(&complete(1, "ein Eintrag"));
    assert!(matches!(h.read(), Reply::Delta { .. } | Reply::Done { .. }));
    std::fs::write(&level, "warn").unwrap();
    let took = h.gone_within(Duration::from_secs(2));
    assert!(
        took.is_some(),
        "still running 2 s after the pressure warning"
    );
}

/// Spec 22 test 12 (the helper's side): marker words of the prompts appear nowhere but in the
/// answer on the socket — not on standard error, not in a temp file.
#[test]
fn t22_12_no_texts_in_logs_of_the_helper() {
    let dir = tempfile::tempdir().unwrap();
    let err = dir.path().join("stderr.log");
    let tmp = dir.path().join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let marker = "QUARZZEBRA4711";
    let tmp_s = tmp.to_string_lossy().into_owned();
    let mut h = spawn(
        &[],
        &[("TMPDIR", tmp_s.as_str()), ("CORTEX_LLM_TEST_REPLY", "{}")],
        Stdio::from(std::fs::File::create(&err).unwrap()),
    );
    h.send(&complete(
        1,
        &format!("Notiz über {marker} und das Projekt {marker}"),
    ));
    loop {
        if let Reply::Done { text, .. } = h.read() {
            assert!(!text.contains(marker));
            break;
        }
    }
    h.send(&Request::Count {
        id: 2,
        text: marker.into(),
    });
    assert!(matches!(h.read(), Reply::Counted { .. }));
    h.send(&Request::Shutdown);
    assert!(h.gone_within(Duration::from_secs(5)).is_some());
    let logged = std::fs::read_to_string(&err).unwrap();
    assert!(!logged.contains(marker), "stderr: {logged}");
    for f in walk(&tmp) {
        let b = std::fs::read(&f).unwrap_or_default();
        assert!(
            !String::from_utf8_lossy(&b).contains(marker),
            "temp file {}",
            f.display()
        );
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Spec 22 §4: the helper ends by itself after its idle time without a request (60 s in the
/// product; 1 s here), and at once when the service goes away.
#[test]
fn the_helper_ends_when_idle_and_when_the_service_goes() {
    let mut h = spawn(&["--idle-secs", "1"], &[], Stdio::null());
    assert!(h.gone_within(Duration::from_secs(4)).is_some(), "idle");
    let mut h = spawn(&[], &[], Stdio::null());
    let _ = h.sock.shutdown(std::net::Shutdown::Both);
    assert!(
        h.gone_within(Duration::from_secs(3)).is_some(),
        "socket closed"
    );
}

/// A release helper never takes the stand-in engine, and it refuses arguments it does not know
/// (no `--listen`, no port).
#[test]
fn the_helper_refuses_unknown_arguments() {
    let out = Command::new(env!("CARGO_BIN_EXE_cortex-llm"))
        .args(["--model", "/nonexistent.gguf", "--listen", "127.0.0.1:8080"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
