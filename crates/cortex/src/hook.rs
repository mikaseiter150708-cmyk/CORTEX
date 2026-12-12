//! `cortex hook <event>` (07 §3.1): what Claude Code runs. Thin by rule (20 §3.1): no database, no
//! index, no model — read stdin, ask the service over its Unix socket, print its answer.
//!
//! 1. stdin is read completely, at most 1 MB (more: nothing is printed).
//! 2. The JSON is parsed tolerantly (unknown fields pass through to the service).
//! 3. `POST /api/hooks/<event>` with the hook JSON and `client = "claude-code"`; a hard deadline of
//!    250 ms for connecting and answering together.
//! 4. A 200 answer is already the stdout JSON; it is printed as it is.
//! 5. Any failure (no service, deadline, locked, bad input, panic): nothing on stdout, a line in
//!    `hooks.log` (event, kind of failure, duration — never the prompt). The service is not started
//!    here; when it cannot be reached a `launchctl kickstart` is spawned and not waited for.
//!
//! The exit code is always 0: CORTEX never blocks Claude Code (no exit 2, no `decision: "block"`,
//! no `continue: false`).

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Hard deadline of one hook for connecting and answering (07 §3.1 step 3).
pub const DEADLINE: Duration = Duration::from_millis(250);
/// Largest stdin accepted (07 §3.1 step 1).
pub const MAX_STDIN: usize = 1 << 20;
/// Largest answer accepted from the service.
const MAX_ANSWER: usize = 256 * 1024;
/// `hooks.log` is cut over to `hooks.log.1` above this size.
const MAX_LOG: u64 = 1 << 20;

/// The service route of an event, from any spelling Claude Code or a person might use.
#[must_use]
pub fn route(event: &str) -> Option<&'static str> {
    Some(match crate::hooks_install::normalize(event)? {
        "session-start" => "session_start",
        "prompt" => "prompt",
        "pre-tool" => "pre_tool",
        "stop" => "stop",
        _ => "session_end",
    })
}

/// How a hook ended (for the log line; never content).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The service answered with context; the number of bytes printed.
    Context(usize),
    /// The service answered with nothing to add.
    Empty,
    /// The hook did not ask (e.g. `stop_hook_active`).
    Skipped,
    /// Something failed; the kind (`unavailable`, `timeout`, `locked`, `status_500`, `stdin_too_large`, …).
    Failed(String),
}

impl Outcome {
    fn word(&self) -> String {
        match self {
            Self::Context(_) => "context".into(),
            Self::Empty => "empty".into(),
            Self::Skipped => "skipped".into(),
            Self::Failed(k) => k.clone(),
        }
    }
}

/// Run one hook: `stdin` in, stdout text out (or nothing). Never panics outward.
pub fn run(event: &str, sock: &Path, stdin: &mut dyn Read) -> (Option<String>, Outcome) {
    let Some(route) = route(event) else {
        return (None, Outcome::Failed("unknown_event".into()));
    };
    let mut buf = Vec::new();
    if stdin
        .take(u64::try_from(MAX_STDIN).unwrap_or(u64::MAX) + 1)
        .read_to_end(&mut buf)
        .is_err()
    {
        return (None, Outcome::Failed("stdin".into()));
    }
    if buf.len() > MAX_STDIN {
        return (None, Outcome::Failed("stdin_too_large".into()));
    }
    let mut input: Value = if buf.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&buf) {
            Ok(v @ Value::Object(_)) => v,
            _ => return (None, Outcome::Failed("parse".into())),
        }
    };
    // 07 §3.6: a Stop hook that Claude Code runs because of a stop hook ends at once
    if route == "stop" && input.get("stop_hook_active").and_then(Value::as_bool) == Some(true) {
        return (None, Outcome::Skipped);
    }
    input["client"] = json!("claude-code");
    if let Some(d) = std::env::var_os("CLAUDE_PROJECT_DIR").filter(|d| !d.is_empty()) {
        input["claude_project_dir"] = json!(d.to_string_lossy());
    }
    match request(sock, &format!("/api/hooks/{route}"), &input, DEADLINE) {
        Ok((200, body)) => {
            let text = String::from_utf8_lossy(&body).trim().to_string();
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(m)) if !m.is_empty() => {
                    let n = text.len();
                    (Some(text), Outcome::Context(n))
                }
                Ok(Value::Object(_) | Value::Null) => (None, Outcome::Empty),
                _ => (None, Outcome::Failed("bad_answer".into())),
            }
        }
        Ok((202 | 204, _)) => (None, Outcome::Empty),
        Ok((423, _)) => (None, Outcome::Failed("locked".into())),
        Ok((st, _)) => (None, Outcome::Failed(format!("status_{st}"))),
        Err(kind) => (None, Outcome::Failed(kind)),
    }
}

/// One HTTP/1.1 request over the socket within `deadline` (connect + write + read together).
/// Returns the status and body, or the kind of failure.
pub fn request(
    sock: &Path,
    path: &str,
    body: &Value,
    deadline: Duration,
) -> Result<(u16, Vec<u8>), String> {
    let start = Instant::now();
    let left = || {
        deadline
            .checked_sub(start.elapsed())
            .filter(|d| !d.is_zero())
    };
    let mut s = UnixStream::connect(sock).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
            "unavailable".to_string()
        }
        _ => "connect".to_string(),
    })?;
    let payload = body.to_string();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\nUser-Agent: cortex-hook/{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        cortex_core::VERSION,
        payload.len()
    );
    // macOS refuses a new timeout (EINVAL) on a socket the peer already closed; the read that
    // follows then returns what is buffered and the end, so that refusal is not an error
    let timeout = |s: &UnixStream| -> Result<(), String> {
        let l = left().ok_or("timeout")?;
        let _ = s.set_write_timeout(Some(l));
        let _ = s.set_read_timeout(Some(l));
        Ok(())
    };
    timeout(&s)?;
    s.write_all(head.as_bytes())
        .and_then(|()| s.write_all(payload.as_bytes()))
        .map_err(|_| "write".to_string())?;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        timeout(&s)?;
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > MAX_ANSWER {
                    return Err("answer_too_large".into());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err("timeout".into())
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err("read".into()),
        }
    }
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("bad_response")?;
    let headtext = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status = headtext
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let mut body = raw[split + 4..].to_vec();
    if headtext
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        body = dechunk(&body);
    }
    Ok((status, body))
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(nl) = b.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&b[..nl])
                .trim()
                .split(';')
                .next()
                .unwrap_or("0"),
            16,
        )
        .unwrap_or(0);
        b = &b[nl + 2..];
        if size == 0 || b.len() < size {
            break;
        }
        out.extend_from_slice(&b[..size]);
        b = b.get(size + 2..).unwrap_or(&[]);
    }
    out
}

/// Where `hooks.log` goes: next to the service's log (`~/Library/Logs/CORTEX`, or `<record>/logs`
/// for a record named by `--home` / `CORTEX_HOME`).
#[must_use]
pub fn log_dir(home: &cortex_core::paths::Home, explicit_home: bool) -> PathBuf {
    if explicit_home || std::env::var_os("CORTEX_HOME").is_some() {
        return home.root().join("logs");
    }
    std::env::var_os("HOME").map_or_else(
        || home.root().join("logs"),
        |h| PathBuf::from(h).join("Library/Logs/CORTEX"),
    )
}

/// One line in `hooks.log`: time, event, outcome, duration. Never stdin, prompt or answer.
pub fn log(dir: &Path, event: &str, outcome: &Outcome, elapsed: Duration) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("hooks.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG) {
        let _ = std::fs::rename(&path, dir.join("hooks.log.1"));
    }
    let ts = jiff::Timestamp::now().to_string();
    let bytes = match outcome {
        Outcome::Context(n) => *n,
        _ => 0,
    };
    let line = json!({
        "ts": ts,
        "event": route(event).unwrap_or("unknown"),
        "outcome": outcome.word(),
        "ms": u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        "bytes": bytes,
    });
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// When the service cannot be reached: start it through launchd in the background (07 §3.1 step 5).
/// Only for the person's own record (the launchd service serves that one); never waited for.
pub fn kickstart(explicit_home: bool) {
    if explicit_home || std::env::var_os("CORTEX_HOME").is_some() {
        return;
    }
    let uid = std::env::var_os("HOME")
        .and_then(|h| std::fs::metadata(h).ok())
        .map_or(501, |m| std::os::unix::fs::MetadataExt::uid(&m));
    let target = format!("gui/{uid}/{}", crate::service::label());
    let _ = std::process::Command::new("/bin/launchctl")
        .args(["kickstart", &target])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// The whole of `cortex hook <event>`: always exit 0.
#[allow(clippy::print_stdout, reason = "the hook's answer is its stdout")]
pub fn main(event: &str, home: &cortex_core::paths::Home, explicit_home: bool) -> u8 {
    let start = Instant::now();
    let sock = home.socket();
    let res = std::panic::catch_unwind(|| run(event, &sock, &mut std::io::stdin().lock()));
    let outcome = match res {
        Ok((out, outcome)) => {
            if let Some(text) = out {
                let mut o = std::io::stdout().lock();
                let _ = o.write_all(text.as_bytes());
                let _ = o.write_all(b"\n");
                let _ = o.flush();
            }
            outcome
        }
        Err(_) => Outcome::Failed("panic".into()),
    };
    if outcome == Outcome::Failed("unavailable".into()) {
        kickstart(explicit_home);
    }
    log(
        &log_dir(home, explicit_home),
        event,
        &outcome,
        start.elapsed(),
    );
    0
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn routes_of_every_spelling() {
        assert_eq!(route("session-start"), Some("session_start"));
        assert_eq!(route("SessionStart"), Some("session_start"));
        assert_eq!(route("UserPromptSubmit"), Some("prompt"));
        assert_eq!(route("pre_tool"), Some("pre_tool"));
        assert_eq!(route("PreToolUse"), Some("pre_tool"));
        assert_eq!(route("Stop"), Some("stop"));
        assert_eq!(route("session_end"), Some("session_end"));
        assert_eq!(route("Notification"), None);
    }

    #[test]
    fn without_a_service_nothing_is_printed_and_it_is_quick() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("none.sock");
        let t = Instant::now();
        let (out, o) = run(
            "prompt",
            &sock,
            &mut br#"{"session_id":"s","prompt":"how do I render the turntable"}"#.as_slice(),
        );
        assert_eq!(out, None);
        assert_eq!(o, Outcome::Failed("unavailable".into()));
        assert!(t.elapsed() < Duration::from_millis(50), "{:?}", t.elapsed());
    }

    #[test]
    fn bad_input_and_huge_input_print_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("none.sock");
        let (out, o) = run("prompt", &sock, &mut b"not json".as_slice());
        assert_eq!((out, o), (None, Outcome::Failed("parse".into())));
        let big = vec![b' '; MAX_STDIN + 10];
        let (out, o) = run("prompt", &sock, &mut big.as_slice());
        assert_eq!((out, o), (None, Outcome::Failed("stdin_too_large".into())));
        let (out, o) = run("boot", &sock, &mut b"{}".as_slice());
        assert_eq!((out, o), (None, Outcome::Failed("unknown_event".into())));
    }

    #[test]
    fn an_active_stop_hook_ends_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (out, o) = run(
            "stop",
            &dir.path().join("x.sock"),
            &mut br#"{"stop_hook_active":true}"#.as_slice(),
        );
        assert_eq!((out, o), (None, Outcome::Skipped));
    }

    #[test]
    fn a_service_that_does_not_answer_is_cut_off_at_the_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("slow.sock");
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let t = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_millis(600));
            drop(s);
        });
        let start = Instant::now();
        let (out, o) = run(
            "prompt",
            &sock,
            &mut br#"{"prompt":"a prompt that is long enough"}"#.as_slice(),
        );
        let took = start.elapsed();
        assert_eq!((out, o), (None, Outcome::Failed("timeout".into())));
        assert!(
            took >= DEADLINE && took < DEADLINE + Duration::from_millis(80),
            "{took:?}"
        );
        t.join().unwrap();
    }

    #[test]
    fn a_locked_record_or_an_error_prints_nothing() {
        for (status, kind) in [(423, "locked"), (500, "status_500")] {
            let dir = tempfile::tempdir().unwrap();
            let sock = dir.path().join("s.sock");
            let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let mut b = [0u8; 4096];
                let _ = s.read(&mut b);
                let body = r#"{"error":{"code":"CORTEX_LOCKED","message":"cortex is locked"}}"#;
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
            let (out, o) = run(
                "session-start",
                &sock,
                &mut br#"{"session_id":"s","source":"startup"}"#.as_slice(),
            );
            assert_eq!((out, o), (None, Outcome::Failed(kind.into())));
            t.join().unwrap();
        }
    }

    #[test]
    fn the_log_line_holds_no_content() {
        let dir = tempfile::tempdir().unwrap();
        log(
            dir.path(),
            "prompt",
            &Outcome::Context(42),
            Duration::from_millis(7),
        );
        let text = std::fs::read_to_string(dir.path().join("hooks.log")).unwrap();
        let v: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(v["event"], "prompt");
        assert_eq!(v["outcome"], "context");
        assert_eq!(v["ms"], 7);
        assert_eq!(v.as_object().unwrap().len(), 5);
    }
}
