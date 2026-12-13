//! Agent approval in the shell (07 §2.3 steps 3–4, contract `docs/api/agents.md`).
//!
//! When an AI agent first asks for content of the record, the service opens a request and sends
//! `agent.approval_requested`. The shell listens to the service's event stream on the Unix socket
//! and shows its own native panel — not a page: the window may be closed (spec 20: no web view
//! while nobody looks), and 08 has no approval screen in the page. The panel says who wants to read
//! and where the passages go ("Claude Code wants to read from your record. Passages it reads will
//! be sent to Anthropic. …") with three buttons:
//!
//! * **Allow with Touch ID** → `LAContext.evaluatePolicy(.deviceOwnerAuthentication)` with the
//!   reason "allow Claude Code to read from your CORTEX record" (Touch ID, the login password on a
//!   Mac without a sensor). Only after success the shell asks the service for a one-time value,
//!   signs it with its own key ([`crate::la_key`], spec 23 §3 rule 2) and posts
//!   `POST /api/agents/approvals/{id} {"decision":"allow","via":"touch_id","la_proof":{…}}` — over
//!   the Unix socket; the service takes `allow` only from the signed app with a valid proof. A cancelled or wrong finger shows the
//!   panel again (three rounds at most); the request stays open for its ten minutes.
//! * **Not now** → `{"decision":"not_now"}`: this call is refused, the next request comes after
//!   ten minutes at the earliest (no popup storm).
//! * **Never** → `{"decision":"never"}`: refused until the person changes it in Settings; the
//!   agent's hooks give no more context.
//!
//! A request made while the app was closed (the service starts it with
//! `open -g -j cortex://approve?request=…`) or while the record was locked is not lost: on every
//! (re)connection to the event stream and after an unlock the shell asks for the open requests
//! (`GET /api/agents/approvals`).
//!
//! The Mac is behind the traits [`Biometrics`] and [`Service`] of the lock and [`Panel`] here; the
//! tests use fakes.

use crate::lock::{Biometrics, Service, Verdict};
use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::Mutex;

/// What the person chose in the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    windows,
    allow(dead_code, reason = "Windows has no native panel yet (D-104)")
)]
pub enum Choice {
    /// "Allow with Touch ID".
    Allow,
    /// "Not now".
    NotNow,
    /// "Never".
    Never,
}

/// The native panel.
pub trait Panel: Send + Sync {
    /// Shows the panel for `panel` (the service's `GET /api/agents/approvals/{id}`); `None` when it
    /// could not be shown.
    fn ask(&self, panel: &Value, touch_id: bool) -> Option<Choice>;
}

/// Rounds of "Allow" whose owner check failed before the shell gives up on a request.
const ROUNDS: usize = 3;
/// Requests remembered as handled (bounded, 20 §3.2).
const REMEMBERED: usize = 64;

/// The approval part of the shell.
pub struct Approvals {
    bio: Box<dyn Biometrics>,
    signer: Box<dyn crate::la_key::Signer>,
    panel: Box<dyn Panel>,
    service: Box<dyn Service>,
    /// requests shown or being shown: the same request never gets two panels
    handled: Mutex<Vec<String>>,
    /// one panel at a time
    busy: Mutex<()>,
}

/// An agent's approval (`apv_…`) or a terminal that wants to read (`trm_…`, D-069).
fn valid(id: &str) -> bool {
    (id.starts_with("apv_") || id.starts_with("trm_"))
        && id.len() < 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// What the proof of an "Allow" is for: the request it answers.
fn purpose_of(id: &str) -> String {
    if id.starts_with("trm_") {
        format!("terminal:{id}")
    } else {
        format!("approval:{id}")
    }
}

impl Approvals {
    /// The approval part around the Mac (or fakes).
    pub fn new(
        bio: Box<dyn Biometrics>,
        signer: Box<dyn crate::la_key::Signer>,
        panel: Box<dyn Panel>,
        service: Box<dyn Service>,
    ) -> Self {
        Self {
            bio,
            signer,
            panel,
            service,
            handled: Mutex::new(Vec::new()),
            busy: Mutex::new(()),
        }
    }

    fn claim(&self, id: &str) -> bool {
        let mut h = self
            .handled
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if h.iter().any(|x| x == id) {
            return false;
        }
        if h.len() >= REMEMBERED {
            h.remove(0);
        }
        h.push(id.to_string());
        true
    }

    fn decide(&self, id: &str, body: &Value) -> Value {
        match self
            .service
            .call("POST", &format!("/api/agents/approvals/{id}"), body)
        {
            Some((200, v)) => {
                json!({"ok": true, "request": id, "decision": body["decision"], "approval": v["approval"]})
            }
            Some((_, v)) => json!({"ok": false, "request": id, "code": v["error"]["code"]}),
            None => json!({"ok": false, "request": id, "code": "NOT_AVAILABLE"}),
        }
    }

    /// Shows the panel for one request and sends the person's answer. `{ok, request, decision}` or
    /// `{ok: false, code}`.
    pub fn handle(&self, id: &str) -> Value {
        if !valid(id) {
            return json!({"ok": false, "code": "INVALID_ARGUMENT"});
        }
        if !self.claim(id) {
            return json!({"ok": false, "request": id, "code": "ALREADY_SHOWN"});
        }
        let _one = self
            .busy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some((200, panel)) =
            self.service
                .call("GET", &format!("/api/agents/approvals/{id}"), &Value::Null)
        else {
            return json!({"ok": false, "request": id, "code": "NOT_FOUND"});
        };
        let touch_id = self.bio.available();
        let reason = panel["reason"]
            .as_str()
            .unwrap_or("allow this app to read from your CORTEX record")
            .to_string();
        for _ in 0..ROUNDS {
            match self.panel.ask(&panel, touch_id) {
                None => return json!({"ok": false, "request": id, "code": "NOT_SHOWN"}),
                Some(Choice::NotNow) => return self.decide(id, &json!({"decision": "not_now"})),
                Some(Choice::Never) => return self.decide(id, &json!({"decision": "never"})),
                Some(Choice::Allow) => match self.bio.evaluate(true, &reason) {
                    Verdict::Ok => {
                        let via = if touch_id { "touch_id" } else { "password" };
                        let Some(proof) =
                            crate::la_key::proof(&*self.signer, &*self.service, &purpose_of(id))
                        else {
                            return json!({"ok": false, "request": id, "code": "NO_KEY"});
                        };
                        return self.decide(
                            id,
                            &json!({"decision": "allow", "la_proof": proof, "via": via}),
                        );
                    }
                    // no owner check possible at all: nothing to allow with
                    Verdict::NotAvailable => {
                        return json!({"ok": false, "request": id, "code": "NOT_AVAILABLE"})
                    }
                    Verdict::Cancelled | Verdict::NoMatch | Verdict::Lockout => {}
                },
            }
        }
        json!({"ok": false, "request": id, "code": "CANCELLED"})
    }

    /// The requests still open in the service (after a start, a reconnection or an unlock).
    pub fn open_requests(&self) -> Vec<String> {
        match self
            .service
            .call("GET", "/api/agents/approvals", &Value::Null)
        {
            Some((200, v)) => v["requests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r["request"].as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// What the shell does with one event of the service: the request ids to show.
    pub fn on_event(&self, kind: &str, data: &str) -> Vec<String> {
        match kind {
            "agent.approval_requested" => {
                let v: Value = serde_json::from_str(data).unwrap_or(Value::Null);
                match v["request"].as_str() {
                    Some(r) => vec![r.to_string()],
                    // an older service without a request id: look for open ones
                    None => self.open_requests(),
                }
            }
            "lock.state" => {
                let v: Value = serde_json::from_str(data).unwrap_or(Value::Null);
                if v["locked"] == false {
                    self.open_requests()
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }
}

/// Reads a server-sent event stream (already de-chunked) and calls `on(event, data)` per event.
/// Ends at the end of the stream or on a read error.
pub fn read_events(mut r: impl BufRead, mut on: impl FnMut(&str, &str)) {
    let mut kind = String::new();
    let mut data = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        match r.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if !data.is_empty() || !kind.is_empty() {
                on(if kind.is_empty() { "message" } else { &kind }, &data);
            }
            kind.clear();
            data.clear();
        } else if let Some(k) = l.strip_prefix("event:") {
            kind = k.trim().to_string();
        } else if let Some(d) = l.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(d.strip_prefix(' ').unwrap_or(d));
        }
        // `id:`, `retry:` and `:` comments (keep-alives) need nothing
    }
}

/// The body of a chunked HTTP/1.1 answer as a reader (the event stream arrives chunked).
pub struct Dechunk<R: BufRead> {
    inner: R,
    left: usize,
    done: bool,
}

impl<R: BufRead> Dechunk<R> {
    /// Around the reader positioned after the answer's head.
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            left: 0,
            done: false,
        }
    }
}

impl<R: BufRead> std::io::Read for Dechunk<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.done {
            return Ok(0);
        }
        if self.left == 0 {
            let mut size = String::new();
            // the CRLF after the previous chunk, then the size line
            while size.trim().is_empty() {
                size.clear();
                if self.inner.read_line(&mut size)? == 0 {
                    self.done = true;
                    return Ok(0);
                }
            }
            let hex = size.trim().split(';').next().unwrap_or("0");
            self.left = usize::from_str_radix(hex, 16)
                .map_err(|_| std::io::Error::other("bad chunk size"))?;
            if self.left == 0 {
                self.done = true;
                return Ok(0);
            }
        }
        let n = buf.len().min(self.left);
        let got = self.inner.read(&mut buf[..n])?;
        if got == 0 {
            self.done = true;
        }
        self.left -= got;
        Ok(got)
    }
}

/// One connection to the event stream on the socket: shows panels for the requests that arrive,
/// returns when the stream ends. `show` runs a request (on another thread, so the stream is read
/// on while a panel is open).
pub fn follow(
    sock: &std::path::Path,
    approvals: &Approvals,
    show: &dyn Fn(String),
) -> std::io::Result<()> {
    use std::io::Write as _;
    // only the app's own service is listened to (D-113): a stranger on the path shows no panel
    let (mut s, _) = crate::peer::connect(sock, &crate::peer::expected())
        .ok_or_else(|| std::io::Error::other("the socket's peer is not the CORTEX service"))?;
    // the service sends a keep-alive every 15 s: a minute of silence is a dead stream
    s.set_read_timeout(Some(std::time::Duration::from_secs(60)))?;
    write!(
        s,
        "GET /api/events HTTP/1.1\r\nHost: cortexd\r\nUser-Agent: cortex-app\r\nAccept: text/event-stream\r\n\r\n"
    )?;
    let mut r = std::io::BufReader::new(s);
    let mut head = String::new();
    let mut chunked = false;
    let mut status = 0u16;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 {
            return Ok(());
        }
        if status == 0 {
            status = l
                .split_whitespace()
                .nth(1)
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
        }
        if l.to_ascii_lowercase()
            .starts_with("transfer-encoding: chunked")
        {
            chunked = true;
        }
        head.push_str(&l);
        if l == "\r\n" || l == "\n" {
            break;
        }
    }
    if status != 200 {
        return Err(std::io::Error::other(format!("event stream: {status}")));
    }
    // a request that came while nobody listened
    for id in approvals.open_requests() {
        show(id);
    }
    let mut on = |kind: &str, data: &str| {
        for id in approvals.on_event(kind, data) {
            show(id);
        }
    };
    if chunked {
        read_events(std::io::BufReader::new(Dechunk::new(r)), &mut on);
    } else {
        read_events(r, &mut on);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub use mac::NativePanel;

/// Windows (D-104): no native panel in this version; a request waits for the person in the
/// window's own approval list ("could not be shown" here).
#[cfg(windows)]
pub struct NativePanel;

#[cfg(windows)]
impl NativePanel {
    /// The panel of this app.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the same call as on the Mac, where the panel keeps the handle"
    )]
    pub fn new(_app: tauri::AppHandle) -> Self {
        Self
    }
}

#[cfg(windows)]
impl Panel for NativePanel {
    fn ask(&self, _panel: &Value, _touch_id: bool) -> Option<Choice> {
        None
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Choice, Panel};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertStyle, NSApplication};
    use objc2_foundation::NSString;
    use serde_json::Value;

    /// `NSAlert` on the main thread, in front of other apps (the app may run in the background).
    pub struct NativePanel {
        app: tauri::AppHandle,
    }

    impl NativePanel {
        /// The panel of this app.
        pub fn new(app: tauri::AppHandle) -> Self {
            Self { app }
        }
    }

    impl Panel for NativePanel {
        fn ask(&self, panel: &Value, touch_id: bool) -> Option<Choice> {
            let name = panel["display_name"]
                .as_str()
                .unwrap_or("An AI agent")
                .to_string();
            let text = panel["text"].as_str().unwrap_or("").to_string();
            let title = format!("{name} wants to read from your record.");
            let info = text
                .strip_prefix(&title)
                .map_or(text.as_str(), str::trim_start)
                .to_string();
            let allow = if touch_id {
                "Allow with Touch ID"
            } else {
                "Allow with Password"
            };
            let (tx, rx) = std::sync::mpsc::channel();
            self.app
                .run_on_main_thread(move || {
                    let Some(mtm) = MainThreadMarker::new() else {
                        let _ = tx.send(None);
                        return;
                    };
                    // `activate()` needs macOS 14; the app supports 13 (tauri.conf.json)
                    #[allow(deprecated, reason = "activate() is macOS 14+, the app runs on 13")]
                    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
                    let alert = NSAlert::new(mtm);
                    alert.setAlertStyle(NSAlertStyle::Informational);
                    alert.setMessageText(&NSString::from_str(&title));
                    alert.setInformativeText(&NSString::from_str(&info));
                    alert.addButtonWithTitle(&NSString::from_str(allow));
                    alert.addButtonWithTitle(&NSString::from_str("Not now"));
                    alert.addButtonWithTitle(&NSString::from_str("Never"));
                    let answer = match alert.runModal() {
                        1000 => Some(Choice::Allow),
                        1001 => Some(Choice::NotNow),
                        1002 => Some(Choice::Never),
                        _ => None,
                    };
                    let _ = tx.send(answer);
                })
                .ok()?;
            rx.recv().ok().flatten()
        }
    }
}

/// Starts the listener: one thread that follows the event stream and reconnects with a growing
/// pause (2 s … 60 s) while the service is away; each panel runs on its own short thread.
pub fn watch(sock: std::path::PathBuf, approvals: std::sync::Arc<Approvals>) {
    std::thread::spawn(move || {
        let mut pause = 2u64;
        loop {
            let a = approvals.clone();
            let show = move |id: String| {
                let a = a.clone();
                std::thread::spawn(move || {
                    let _ = a.handle(&id);
                });
            };
            let t = std::time::Instant::now();
            let _ = follow(&sock, &approvals, &show);
            // a stream that ran for a while was healthy: start the pauses again
            pause = if t.elapsed().as_secs() > 60 {
                2
            } else {
                (pause * 2).min(60)
            };
            std::thread::sleep(std::time::Duration::from_secs(pause));
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::assert_is_empty,
        clippy::format_push_string,
        reason = "test code"
    )]
    use super::*;
    use std::sync::Arc;

    #[derive(Default)]
    struct Log(Mutex<Vec<String>>);
    impl Log {
        fn push(&self, s: String) {
            self.0.lock().unwrap().push(s);
        }
        fn all(&self) -> Vec<String> {
            self.0.lock().unwrap().clone()
        }
    }

    struct FakeBio {
        sensor: bool,
        verdicts: Mutex<Vec<Verdict>>,
        log: Arc<Log>,
    }
    impl Biometrics for FakeBio {
        fn available(&self) -> bool {
            self.sensor
        }
        fn domain(&self) -> Option<Vec<u8>> {
            None
        }
        fn evaluate(&self, owner: bool, reason: &str) -> Verdict {
            self.log.push(format!("evaluate owner={owner} {reason}"));
            let mut v = self.verdicts.lock().unwrap();
            if v.is_empty() {
                Verdict::Ok
            } else {
                v.remove(0)
            }
        }
    }

    struct FakePanel {
        choices: Mutex<Vec<Option<Choice>>>,
        log: Arc<Log>,
    }
    impl Panel for FakePanel {
        fn ask(&self, panel: &Value, touch_id: bool) -> Option<Choice> {
            self.log.push(format!(
                "panel {} touch_id={touch_id}",
                panel["text"].as_str().unwrap_or("")
            ));
            let mut c = self.choices.lock().unwrap();
            if c.is_empty() {
                None
            } else {
                c.remove(0)
            }
        }
    }

    /// The service's approval routes, with the socket rule: `allow` comes from here only.
    struct FakeService {
        log: Arc<Log>,
        open: Mutex<Vec<String>>,
    }
    impl Service for FakeService {
        fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
            self.log.push(format!("{method} {path} {body}"));
            match (method, path) {
                ("GET", "/api/agents/approvals") => {
                    let open = self.open.lock().unwrap();
                    Some((
                        200,
                        json!({"requests": open.iter().map(|r| json!({"request": r})).collect::<Vec<_>>()}),
                    ))
                }
                ("GET", p) if p.starts_with("/api/agents/approvals/apv_") => {
                    let id = p.rsplit('/').next().unwrap();
                    if self.open.lock().unwrap().iter().any(|r| r == id) {
                        Some((
                            200,
                            json!({"request": id, "client": "claude-code", "display_name": "Claude Code",
                            "text": "Claude Code wants to read from your record. Passages it reads will be sent to Anthropic.",
                            "reason": "allow Claude Code to read from your CORTEX record"}),
                        ))
                    } else {
                        Some((404, json!({"error": {"code": "NOT_FOUND"}})))
                    }
                }
                ("POST", p) if p.starts_with("/api/agents/approvals/apv_") => {
                    let id = p.rsplit('/').next().unwrap();
                    self.open.lock().unwrap().retain(|r| r != id);
                    let approval = match body["decision"].as_str() {
                        Some("allow") => "approved",
                        Some("never") => "denied",
                        _ => "pending",
                    };
                    Some((200, json!({"client": "claude-code", "approval": approval})))
                }
                ("POST", "/api/la/challenge") => Some((
                    200,
                    json!({"nonce": "n1", "purpose": body["purpose"], "expires_at": 0}),
                )),
                _ => None,
            }
        }
    }

    struct FakeSigner;
    impl crate::la_key::Signer for FakeSigner {
        fn public_key(&self) -> Option<Vec<u8>> {
            Some(vec![4; 65])
        }
        fn sign(&self, msg: &[u8]) -> Option<Vec<u8>> {
            Some(msg.iter().take(2).copied().collect())
        }
    }

    struct World {
        a: Approvals,
        log: Arc<Log>,
    }

    fn world(sensor: bool, choices: Vec<Option<Choice>>, verdicts: Vec<Verdict>) -> World {
        let log = Arc::new(Log::default());
        let a = Approvals::new(
            Box::new(FakeBio {
                sensor,
                verdicts: Mutex::new(verdicts),
                log: log.clone(),
            }),
            Box::new(FakeSigner),
            Box::new(FakePanel {
                choices: Mutex::new(choices),
                log: log.clone(),
            }),
            Box::new(FakeService {
                log: log.clone(),
                open: Mutex::new(vec!["apv_1".into(), "apv_2".into()]),
            }),
        );
        World { a, log }
    }

    /// The decisions sent (the challenge of the Touch-ID proof is not one).
    fn posts(log: &Log) -> Vec<String> {
        log.all()
            .into_iter()
            .filter(|l| l.starts_with("POST /api/agents/approvals"))
            .collect()
    }

    /// The signed proof the shell sends with "allow" (spec 23 §3 rule 2): `cortex-la-proof-v1\n…`
    /// begins with "co", which the fake signer returns as its signature.
    const PROOF: &str = r#""la_proof":{"nonce":"n1","signature":"636f"}"#;

    #[test]
    fn allow_asks_for_the_owner_with_the_reason_and_posts_only_after_success() {
        let w = world(true, vec![Some(Choice::Allow)], vec![Verdict::Ok]);
        let r = w.a.handle("apv_1");
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["approval"], "approved");
        let log = w.log.all();
        let panel = log
            .iter()
            .position(|l| l.starts_with("panel Claude Code wants to read"))
            .unwrap();
        let check = log
            .iter()
            .position(|l| {
                l == "evaluate owner=true allow Claude Code to read from your CORTEX record"
            })
            .unwrap();
        let challenge = log
            .iter()
            .position(|l| l.starts_with("POST /api/la/challenge"))
            .unwrap();
        let post = log
            .iter()
            .position(|l| l.starts_with("POST /api/agents"))
            .unwrap();
        assert!(
            panel < check && check < challenge && challenge < post,
            "{log:?}"
        );
        assert_eq!(
            posts(&w.log),
            vec![format!(
                r#"POST /api/agents/approvals/apv_1 {{"decision":"allow",{PROOF},"via":"touch_id"}}"#
            )]
        );
        assert!(log.iter().any(|l| l.ends_with("touch_id=true")));
    }

    #[test]
    fn a_failed_finger_shows_the_panel_again_and_never_allows() {
        let w = world(
            true,
            vec![
                Some(Choice::Allow),
                Some(Choice::Allow),
                Some(Choice::Allow),
            ],
            vec![Verdict::NoMatch, Verdict::Cancelled, Verdict::Lockout],
        );
        let r = w.a.handle("apv_1");
        assert_eq!(r["code"], "CANCELLED");
        assert!(
            posts(&w.log).is_empty(),
            "nothing allowed without the owner"
        );
        assert_eq!(
            w.log
                .all()
                .iter()
                .filter(|l| l.starts_with("panel"))
                .count(),
            3
        );
        // a cancel and then Not now: the person changed their mind
        let w = world(
            true,
            vec![Some(Choice::Allow), Some(Choice::NotNow)],
            vec![Verdict::Cancelled],
        );
        assert_eq!(w.a.handle("apv_1")["decision"], "not_now");
        assert_eq!(
            posts(&w.log),
            vec![r#"POST /api/agents/approvals/apv_1 {"decision":"not_now"}"#]
        );
    }

    #[test]
    fn not_now_and_never_need_no_finger() {
        let w = world(true, vec![Some(Choice::NotNow)], vec![]);
        assert_eq!(w.a.handle("apv_1")["decision"], "not_now");
        let w2 = world(true, vec![Some(Choice::Never)], vec![]);
        let r = w2.a.handle("apv_2");
        assert_eq!(
            (r["decision"].as_str(), r["approval"].as_str()),
            (Some("never"), Some("denied"))
        );
        for w in [&w, &w2] {
            assert!(!w.log.all().iter().any(|l| l.starts_with("evaluate")));
        }
    }

    #[test]
    fn without_a_sensor_the_password_allows_and_says_so() {
        let w = world(false, vec![Some(Choice::Allow)], vec![Verdict::Ok]);
        w.a.handle("apv_1");
        assert!(w.log.all().iter().any(|l| l.ends_with("touch_id=false")));
        assert_eq!(
            posts(&w.log),
            vec![format!(
                r#"POST /api/agents/approvals/apv_1 {{"decision":"allow",{PROOF},"via":"password"}}"#
            )]
        );
        // no owner check possible at all: nothing is sent
        let w = world(
            false,
            vec![Some(Choice::Allow)],
            vec![Verdict::NotAvailable],
        );
        assert_eq!(w.a.handle("apv_1")["code"], "NOT_AVAILABLE");
        assert!(posts(&w.log).is_empty());
    }

    #[test]
    fn one_panel_per_request_and_gone_requests_show_nothing() {
        let w = world(
            true,
            vec![Some(Choice::NotNow), Some(Choice::NotNow)],
            vec![],
        );
        w.a.handle("apv_1");
        assert_eq!(w.a.handle("apv_1")["code"], "ALREADY_SHOWN");
        assert_eq!(w.a.handle("apv_9")["code"], "NOT_FOUND");
        assert_eq!(w.a.handle("../lock")["code"], "INVALID_ARGUMENT");
        assert_eq!(
            w.log
                .all()
                .iter()
                .filter(|l| l.starts_with("panel"))
                .count(),
            1
        );
        // the panel could not be shown: nothing decided
        let w = world(true, vec![None], vec![]);
        assert_eq!(w.a.handle("apv_1")["code"], "NOT_SHOWN");
        assert!(posts(&w.log).is_empty());
    }

    #[test]
    fn events_and_unlocks_name_the_requests_to_show() {
        let w = world(true, vec![], vec![]);
        assert_eq!(
            w.a.on_event(
                "agent.approval_requested",
                r#"{"request":"apv_7","client":"cursor"}"#
            ),
            vec!["apv_7"]
        );
        // a request without an id (an older service): the open ones
        assert_eq!(
            w.a.on_event("agent.approval_requested", r#"{"request":null}"#),
            vec!["apv_1", "apv_2"]
        );
        assert_eq!(
            w.a.on_event("lock.state", r#"{"locked":false}"#),
            vec!["apv_1", "apv_2"]
        );
        assert!(w.a.on_event("lock.state", r#"{"locked":true}"#).is_empty());
        assert!(w.a.on_event("recall.done", "{}").is_empty());
    }

    #[test]
    fn the_event_stream_is_read_chunked_with_keep_alives() {
        let sse = "id: 4\nevent: recall.done\ndata: {}\n\n:keep-alive\n\nid: 5\nevent: agent.approval_requested\ndata: {\"request\":\"apv_3\"}\n\n";
        // split into chunks at awkward places
        let mut body = String::new();
        let bytes = sse.as_bytes();
        let mut i = 0;
        for n in [7usize, 30, 1, 200] {
            let end = (i + n).min(bytes.len());
            if i >= end {
                break;
            }
            body.push_str(&format!("{:x}\r\n", end - i));
            body.push_str(std::str::from_utf8(&bytes[i..end]).unwrap());
            body.push_str("\r\n");
            i = end;
        }
        body.push_str("0\r\n\r\n");
        let mut got = Vec::new();
        read_events(
            std::io::BufReader::new(Dechunk::new(std::io::Cursor::new(body.into_bytes()))),
            |k, d| got.push(format!("{k} {d}")),
        );
        assert_eq!(
            got,
            vec![
                "recall.done {}",
                r#"agent.approval_requested {"request":"apv_3"}"#
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_listener_follows_a_real_socket_and_shows_open_and_new_requests() {
        use std::io::{Read as _, Write as _};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/apv")
            .join(std::process::id().to_string());
        let _ = std::fs::create_dir_all(&dir);
        let sock = dir.join("s.sock");
        let _ = std::fs::remove_file(&sock);
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        // a stand-in service: one event stream with one request, then the end
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 512];
            let n = c.read(&mut buf).unwrap();
            assert!(std::str::from_utf8(&buf[..n])
                .unwrap()
                .starts_with("GET /api/events "));
            let ev = "event: agent.approval_requested\ndata: {\"request\":\"apv_9\"}\n\n";
            write!(c, "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{ev}\r\n0\r\n\r\n", ev.len()).unwrap();
        });
        let w = world(true, vec![], vec![]);
        let shown = Mutex::new(Vec::new());
        follow(&sock, &w.a, &|id| shown.lock().unwrap().push(id)).unwrap();
        t.join().unwrap();
        assert_eq!(*shown.lock().unwrap(), vec!["apv_1", "apv_2", "apv_9"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_terminal_request_is_answered_with_a_proof_for_that_terminal() {
        assert!(valid("trm_0a1b2c") && valid("apv_1"));
        assert!(!valid("trm_../x") && !valid("xyz_1"));
        assert_eq!(purpose_of("trm_0a1b2c"), "terminal:trm_0a1b2c");
        assert_eq!(purpose_of("apv_1"), "approval:apv_1");
    }
}
