//! The lock in the app shell (spec 06 "Touch-ID-Sperre", spec 21 §5, contract `docs/api/lock.md`).
//!
//! The page cannot call `LocalAuthentication`, and it must never hold a key. So the shell does the
//! three things that need the Mac itself:
//!
//! * **Touch ID** (`lock_touch_id`): `LAContext` with `.deviceOwnerAuthenticationWithBiometrics`,
//!   fallback title "Use password", reason "unlock your cortex". After the finger the shell reads its
//!   Touch-ID key from the keychain and hands it to the service over the Unix socket
//!   (`POST /api/lock/touch-id`, a route the page cannot reach); the service unwraps the master key
//!   with it. The key never travels over HTTP and never through the page. While the record is open
//!   the same command sets Touch ID up: after the finger the service makes a new key
//!   (`POST /api/lock/touch-id/enroll`, socket only) and the shell stores it in the keychain.
//! * **Owner check** (`lock_owner_check`): `.deviceOwnerAuthentication` for "Forgot password?" in
//!   standard mode; the service hears of it over the socket (`POST /api/lock/owner-confirmed`).
//! * **Locking** on screen lock, sleep, a switch of the macOS user and `⌘⇧L`: the service is told
//!   (`POST /api/lock/lock`) and the page gets the event `cortex://locked`.
//!
//! The keychain item (service `app.cortex.touch-id`, account = the record folder) holds the key and
//! a hash of the biometric domain state. A signed build keeps it in the data-protection keychain
//! behind `.biometryCurrentSet` (strict) or `.biometryAny` (standard), so the keychain itself asks
//! for the finger and forgets the item when the enrolled fingers change. An unsigned development
//! build cannot use that keychain (no entitlement); it keeps a plain item, and the domain-state hash
//! gives strict mode the same rule: new fingers, the password once.
//!
//! Everything that touches the Mac is behind the traits [`Biometrics`], [`Secrets`] and
//! [`Service`]; the tests use fakes.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The reason macOS shows in its Touch-ID sheet (21 §4).
pub const REASON: &str = "unlock your cortex";
/// The sentence of the owner check (D-071): the shell's own, never the page's — what the person
/// confirms is the ownership of this Mac, whatever a page would like it to say.
pub const OWNER_REASON: &str = "confirm that you own this Mac, for CORTEX";
/// The fallback button of the sheet: it jumps to our password field, not to the Mac password.
#[cfg(target_os = "macos")]
pub const FALLBACK_TITLE: &str = "Use password";
/// Keychain service of the Touch-ID key.
pub const KEYCHAIN_SERVICE: &str = "app.cortex.touch-id";

/// What an evaluation of `LAContext` ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    windows,
    allow(
        dead_code,
        reason = "Windows has no Touch ID: only `NotAvailable` is made there (D-104)"
    )
)]
pub enum Verdict {
    /// The finger (or the owner) was accepted.
    Ok,
    /// Cancelled by the person or the system, or "Use password" was chosen.
    Cancelled,
    /// The finger did not match.
    NoMatch,
    /// No sensor, no finger enrolled, no Mac password set.
    NotAvailable,
    /// Too many wrong fingers: macOS wants its password first.
    Lockout,
}

/// `LocalAuthentication`.
pub trait Biometrics: Send + Sync {
    /// A Touch-ID sensor that can be used right now (none, or the lid closed → false).
    fn available(&self) -> bool;
    /// The biometric domain state (changes when fingers are added or removed).
    fn domain(&self) -> Option<Vec<u8>>;
    /// Asks for the finger (`owner = false`) or for the Mac's owner (`owner = true`).
    fn evaluate(&self, owner: bool, reason: &str) -> Verdict;
}

/// The keychain item of the Touch-ID key.
pub trait Secrets: Send + Sync {
    /// The stored value, if any.
    fn get(&self, account: &str) -> Option<Vec<u8>>;
    /// Stores a value; `strict` binds it to the fingers enrolled now.
    fn set(&self, account: &str, value: &[u8], strict: bool) -> bool;
    /// Removes the value.
    fn delete(&self, account: &str);
}

/// The service on its Unix socket.
pub trait Service: Send + Sync {
    /// One request; `None` when the service did not answer.
    fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)>;
    /// The service's own key that proved itself on the last call (D-117): pinned by the trust
    /// step. `None` where there is none (Windows, stand-ins).
    fn service_key(&self) -> Option<Vec<u8>> {
        None
    }
}

/// The lock part of the shell.
pub struct LockShell {
    bio: Box<dyn Biometrics>,
    secrets: Box<dyn Secrets>,
    service: Box<dyn Service>,
    account: String,
    /// the key was found stale: set Touch ID up again once the record is open
    reenroll: std::sync::atomic::AtomicBool,
    /// the Touch-ID key: the owner check and the enrolment carry its proof (D-069)
    signer: Option<Box<dyn crate::la_key::Signer>>,
}

fn fail(code: &str) -> Value {
    json!({"ok": false, "code": code})
}

fn domain_hash(d: Option<&[u8]>) -> [u8; 32] {
    d.map_or([0u8; 32], |d| Sha256::digest(d).into())
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

impl LockShell {
    /// A lock shell for the record in `account` (its folder).
    pub fn new(
        bio: Box<dyn Biometrics>,
        secrets: Box<dyn Secrets>,
        service: Box<dyn Service>,
        account: String,
    ) -> Self {
        Self {
            bio,
            secrets,
            service,
            account,
            reenroll: std::sync::atomic::AtomicBool::new(false),
            signer: None,
        }
    }

    /// The Touch-ID key whose proofs the service wants for the owner check and the enrolment.
    #[must_use]
    pub fn with_signer(mut self, signer: Box<dyn crate::la_key::Signer>) -> Self {
        self.signer = Some(signer);
        self
    }

    /// `{"la_proof": …}` for `purpose`, or `{}` without a key (the service then refuses).
    fn proof_body(&self, purpose: &str) -> Value {
        self.signer
            .as_deref()
            .and_then(|k| crate::la_key::proof(k, &*self.service, purpose))
            .map_or_else(|| json!({}), |p| json!({"la_proof": p}))
    }

    fn state(&self) -> Option<Value> {
        match self.service.call("GET", "/api/lock", &Value::Null) {
            Some((200, v)) => Some(v),
            _ => None,
        }
    }

    /// Tells the service whether this Mac has a Touch-ID sensor it can use; the page shows the
    /// button only then.
    pub fn report_device(&self) -> bool {
        let available = self.bio.available();
        let _ = self.service.call(
            "POST",
            "/api/lock/device",
            &json!({"touch_id_available": available}),
        );
        available
    }

    /// `lock_touch_id`: `{ok: true}` once the service is unlocked (or, while it is open, once
    /// Touch ID is set up), else `{ok: false, code}`.
    pub fn touch_id(&self, reason: &str) -> Value {
        if !self.report_device() {
            return fail("NOT_AVAILABLE");
        }
        let Some(state) = self.state() else {
            return fail("NOT_AVAILABLE");
        };
        if state["profile"]["touch_id"] != true {
            return fail("NOT_AVAILABLE");
        }
        let strict = state["strict"] == true;
        let locked = state["locked"] == true;
        // a locked record that was never set up: the password first, a prompt would only disappoint
        if locked && state["touch_id_enrolled"] != true {
            return fail("NEEDS_PASSWORD");
        }
        match self.bio.evaluate(false, reason) {
            Verdict::Ok => {}
            Verdict::Cancelled => return fail("CANCELLED"),
            Verdict::NoMatch => return fail("NO_MATCH"),
            Verdict::NotAvailable => return fail("NOT_AVAILABLE"),
            Verdict::Lockout => return fail("NEEDS_PASSWORD"),
        }
        let domain = domain_hash(self.bio.domain().as_deref());
        if !locked {
            return self.enroll(strict, &domain);
        }
        // read after the finger: a signed build hands the evaluated context to the keychain, so
        // macOS does not ask a second time
        let Some(stored) = self.secrets.get(&self.account).filter(|v| v.len() == 64) else {
            return self.stale();
        };
        let (key, was) = stored.split_at(32);
        if strict && was != domain {
            // other fingers than at the set-up: in strict mode the password is needed once
            return self.stale();
        }
        match self
            .service
            .call("POST", "/api/lock/touch-id", &json!({"key": hex(key)}))
        {
            Some((200, _)) => json!({"ok": true}),
            // the key is stale (Touch ID was set up again or turned off)
            Some((401, _)) => self.stale(),
            Some((429, _)) => fail("NEEDS_PASSWORD"),
            _ => fail("NOT_AVAILABLE"),
        }
    }

    /// The key is missing or no longer fits: it goes, the password is needed once, and the next
    /// time the record is open Touch ID is set up again.
    fn stale(&self) -> Value {
        self.secrets.delete(&self.account);
        self.reenroll
            .store(true, std::sync::atomic::Ordering::SeqCst);
        fail("NEEDS_PASSWORD")
    }

    /// Sets Touch ID up without a prompt when the record is open, Touch ID is wanted and the shell
    /// has no key yet (after "Create your cortex" or after the password was needed once). Writing
    /// the keychain item needs no finger; reading it does. Called when a window is built and before
    /// the shell locks the record.
    pub fn enroll_quietly(&self) -> bool {
        let Some(state) = self.state() else {
            return false;
        };
        let wanted = state["locked"] == false && state["profile"]["touch_id"] == true;
        let missing = state["touch_id_enrolled"] != true
            || self
                .reenroll
                .swap(false, std::sync::atomic::Ordering::SeqCst);
        if !wanted || !missing || !self.bio.available() {
            return false;
        }
        if self.signer.as_ref().is_some_and(|k| !k.silent()) {
            // the enrolment needs a proof, and the Secure-Enclave key asks for the person: not
            // quietly — the next Touch ID while the record is open sets it up (D-069)
            self.reenroll
                .store(true, std::sync::atomic::Ordering::SeqCst);
            return false;
        }
        let domain = domain_hash(self.bio.domain().as_deref());
        self.enroll(state["strict"] == true, &domain)["ok"] == true
    }

    fn enroll(&self, strict: bool, domain: &[u8; 32]) -> Value {
        let body = self.proof_body("lock:enroll");
        let Some((200, v)) = self
            .service
            .call("POST", "/api/lock/touch-id/enroll", &body)
        else {
            return fail("NOT_AVAILABLE");
        };
        let Some(key) = v["key"].as_str().and_then(unhex).filter(|k| k.len() == 32) else {
            return fail("NOT_AVAILABLE");
        };
        let mut item = key;
        item.extend_from_slice(domain);
        if self.secrets.set(&self.account, &item, strict) {
            json!({"ok": true})
        } else {
            fail("NOT_AVAILABLE")
        }
    }

    /// `lock_owner_check`: the Mac's owner (`.deviceOwnerAuthentication`), for "Forgot password?"
    /// in standard mode and for settings that need a fresh confirmation.
    pub fn owner_check(&self, _page_reason: &str) -> Value {
        match self.bio.evaluate(true, OWNER_REASON) {
            Verdict::Ok => match self.service.call(
                "POST",
                "/api/lock/owner-confirmed",
                &self.proof_body("lock:owner"),
            ) {
                Some((200, _)) => json!({"ok": true}),
                _ => fail("NOT_AVAILABLE"),
            },
            Verdict::Cancelled => fail("CANCELLED"),
            Verdict::NoMatch => fail("NO_MATCH"),
            Verdict::NotAvailable | Verdict::Lockout => fail("NOT_AVAILABLE"),
        }
    }

    /// Screen lock, sleep, a user switch, `⌘⇧L`: the service locks the record.
    pub fn lock_now(&self) -> bool {
        self.enroll_quietly();
        matches!(
            self.service.call("POST", "/api/lock/lock", &json!({})),
            Some((200, _))
        )
    }
}

/// The service on `<record>/run/cortexd.sock`: one HTTP/1.1 request per connection. Every
/// connection is checked first: only the app's own service is told anything ([`crate::peer`],
/// D-113).
///
/// On the Mac every request but the health check is **sealed** (D-117): a nonce is asked with a
/// fresh key, the service signs the exchange with its own key, the app takes only the key it pinned
/// ([`crate::app_key::exchange`]) and seals the request and opens the answer with the keys of that
/// exchange. An answer that is not sealed to it is no answer. A program that passed the peer check
/// by timing gets the app's fresh public key and nothing else.
pub struct Socket {
    path: std::path::PathBuf,
    expect: crate::peer::Expect,
    /// The service key of the last exchange that held.
    last_key: std::sync::Mutex<Option<Vec<u8>>>,
    /// The app's keychain item (tests: a stand-in; else the build's own store).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    store: Option<Box<dyn crate::app_key::Store>>,
}

impl Socket {
    /// The socket of the record in `home`.
    pub fn new(home: &std::path::Path) -> Self {
        Self::expecting(home, crate::peer::expected())
    }

    /// The socket of the record in `home`, accepting `expect` at the other end.
    #[must_use]
    pub fn expecting(home: &std::path::Path, expect: crate::peer::Expect) -> Self {
        Self {
            path: home.join("run").join("cortexd.sock"),
            expect,
            last_key: std::sync::Mutex::new(None),
            store: None,
        }
    }

    /// With the app's item in `store` instead of the keychain (tests).
    #[cfg(test)]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    #[must_use]
    pub fn with_store(mut self, store: Box<dyn crate::app_key::Store>) -> Self {
        self.store = Some(store);
        self
    }
}

/// The status and JSON body of a raw HTTP/1.1 answer (`Connection: close`, no chunking needed for
/// the small answers of the lock routes, but chunked bodies are read too).
fn parse_answer(raw: &[u8]) -> Option<(u16, Value)> {
    let (status, _, body) = parse_raw(raw)?;
    Some((
        status,
        serde_json::from_str(body.trim()).unwrap_or(Value::Null),
    ))
}

/// The status, whether the answer says it is sealed (D-117), and the body text of a raw answer.
fn parse_raw(raw: &[u8]) -> Option<(u16, bool, String)> {
    let text = std::str::from_utf8(raw).ok()?;
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    let sealed = head.lines().any(|l| {
        l.to_ascii_lowercase()
            .starts_with(&format!("{}: 1", cortex_sys::seal::SEALED))
    });
    let chunked = head.lines().any(|l| {
        l.to_ascii_lowercase()
            .starts_with("transfer-encoding: chunked")
    });
    let body = if chunked {
        let mut out = String::new();
        let mut rest = body;
        while let Some((size, after)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).ok()?;
            if n == 0 {
                break;
            }
            out.push_str(after.get(..n)?);
            rest = after.get(n + 2..)?;
        }
        out
    } else {
        body.to_string()
    };
    Some((status, sealed, body))
}

impl Socket {
    /// The record folder of this socket (`<home>/run/cortexd.sock`).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn home(&self) -> Option<&std::path::Path> {
        self.path.parent()?.parent()
    }

    /// One request on the checked connection `s`, with the headers `extra` (the app's proof, the
    /// seal): the raw answer.
    fn send(
        s: &mut cortex_sys::link::LocalStream,
        method: &str,
        path: &str,
        payload: &str,
        extra: &[(&str, &str)],
    ) -> Option<Vec<u8>> {
        use std::fmt::Write as _;
        use std::io::{Read as _, Write as _};
        let wait = Some(std::time::Duration::from_secs(10));
        s.set_read_timeout(wait).ok()?;
        s.set_write_timeout(wait).ok()?;
        let headers = extra.iter().fold(String::new(), |mut h, (k, v)| {
            let _ = write!(h, "{k}: {v}\r\n");
            h
        });
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\nUser-Agent: cortex-app\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
            payload.len()
        )
        .ok()?;
        let mut raw = Vec::new();
        s.take(256 * 1024).read_to_end(&mut raw).ok()?;
        Some(raw)
    }

    /// One request without a proof or a seal, on a checked connection: the answer and who gave it
    /// (the nonce, whose body is the app's fresh public key).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn plain(&self, method: &str, path: &str, payload: &str) -> Option<(u16, Value, String)> {
        let (mut s, id) = crate::peer::connect(&self.path, &self.expect)?;
        let (st, v) = parse_answer(&Self::send(&mut s, method, path, payload, &[])?)?;
        Some((st, v, id))
    }

    /// The Mac: the request sealed to an exchange with the service's pinned key (D-117).
    #[cfg(target_os = "macos")]
    fn sealed_call(&self, method: &str, path: &str, payload: &str) -> Option<(u16, Value)> {
        let home = self.home()?;
        // who answers is checked before anything is sent (D-113)
        let (mut s, service) = crate::peer::connect(&self.path, &self.expect)?;
        if path == "/api/health" {
            // the version alone, nothing of the person's: asked in the clear, so a program that
            // does not take this app for CORTEX.app at all can still be told apart
            return parse_answer(&Self::send(&mut s, method, path, payload, &[])?);
        }
        let own;
        let store: &dyn crate::app_key::Store = if let Some(s) = self.store.as_deref() {
            s
        } else {
            own = crate::app_key::store(home);
            &*own
        };
        // the service proves its key before anything else is sent (D-117)
        let ex =
            match crate::app_key::exchange(home, store, &service, &|m, p, b| self.plain(m, p, b)) {
                Ok(ex) => ex,
                Err(reason) => {
                    crate::peer::tell(reason);
                    return None;
                }
            };
        *self
            .last_key
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ex.service_key.clone());
        if path == "/api/app/nonce" {
            return Some((200, ex.answer));
        }
        let req = crate::app_key::Req {
            method,
            target: path,
            body: payload.as_bytes(),
        };
        // the trust step goes without a proof (the password pins the key); every other request
        // carries one, made for exactly this request on exactly this service
        let proof = (path != "/api/app/trust")
            .then(|| crate::app_key::proof_on(home, store, &ex, &service, &req))
            .flatten();
        let app = crate::peer::me()?;
        let ends = cortex_sys::app_proof::Ends {
            service: &service,
            app: &app,
        };
        let aad = cortex_sys::seal::request_aad(&ex.nonce, ends, method, path);
        let sealed = hex(&ex.keys.seal_request(&aad, payload.as_bytes())?);
        let mut extra = vec![(cortex_sys::seal::HEADER, ex.nonce.as_str())];
        if let Some(p) = proof.as_deref() {
            extra.push((crate::app_key::HEADER, p));
        }
        let (st, is_sealed, body) = parse_raw(&Self::send(&mut s, method, path, &sealed, &extra)?)?;
        if !is_sealed {
            // not sealed to this exchange: not the service that proved its key
            crate::peer::tell("an answer on the socket was not sealed to the service's key");
            return None;
        }
        let aad = cortex_sys::seal::answer_aad(&ex.nonce, ends, method, path, st);
        let plain = ex.keys.open_answer(&aad, &unhex(body.trim())?)?;
        Some((st, serde_json::from_slice(&plain).unwrap_or(Value::Null)))
    }
}

impl Service for Socket {
    fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
        let payload = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        #[cfg(target_os = "macos")]
        {
            self.sealed_call(method, path, &payload)
        }
        #[cfg(not(target_os = "macos"))]
        {
            // Windows (D-104): the pipe's server is not checked and the app holds no key there:
            // no proof, no seal (docs/SECURITY.md item 10 (d))
            let (mut s, _) = crate::peer::connect(&self.path, &self.expect)?;
            parse_answer(&Self::send(&mut s, method, path, &payload, &[])?)
        }
    }

    fn service_key(&self) -> Option<Vec<u8>> {
        self.last_key
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

#[cfg(target_os = "macos")]
pub use mac::{watch_system, EnclaveKey, LocalAuth};

#[cfg(target_os = "macos")]
#[path = "ffi/lock_mac.rs"]
mod mac;

#[cfg(windows)]
pub use win::{watch_system, LocalAuth};

/// Windows (D-104): no Touch ID. Windows Hello is not built in this version (its key, like the
/// Secure Enclave's, only means something in a signed app); sign-in is the password. The Touch-ID
/// key's item would live in Credential Manager. Locking when the screen locks is not watched yet.
#[cfg(windows)]
mod win {
    use super::{Biometrics, Secrets, Verdict, KEYCHAIN_SERVICE};

    /// No biometric sensor CORTEX can use on Windows.
    #[derive(Default)]
    pub struct LocalAuth {
        _none: (),
    }

    impl LocalAuth {
        /// Credential Manager.
        #[must_use]
        #[allow(clippy::unused_self, reason = "the same call as on the Mac")]
        pub fn keychain(&self) -> Keychain {
            Keychain
        }
    }

    impl Biometrics for LocalAuth {
        fn available(&self) -> bool {
            false
        }
        fn domain(&self) -> Option<Vec<u8>> {
            None
        }
        fn evaluate(&self, _owner: bool, _reason: &str) -> Verdict {
            Verdict::NotAvailable
        }
    }

    /// Generic credentials of Windows Credential Manager (`app.cortex.touch-id:<account>`).
    pub struct Keychain;

    fn target(account: &str) -> String {
        format!("{KEYCHAIN_SERVICE}:{account}")
    }

    impl Secrets for Keychain {
        fn get(&self, account: &str) -> Option<Vec<u8>> {
            cortex_sys::win::cred_read(&target(account)).ok().flatten()
        }
        fn set(&self, account: &str, value: &[u8], _strict: bool) -> bool {
            cortex_sys::win::cred_write(&target(account), cortex_sys::win::CRED_USER, value).is_ok()
        }
        fn delete(&self, account: &str) {
            let _ = cortex_sys::win::cred_delete(&target(account));
        }
    }

    /// Not watched on Windows yet (the session's lock and sleep notifications need a window
    /// message loop of their own); the record locks after its idle time as everywhere.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the same call as on the Mac, where the observers keep it"
    )]
    pub fn watch_system(_on_lock: impl Fn() + Send + Sync + 'static) {}
}

/// The reason text, never empty.
#[cfg(target_os = "macos")]
#[allow(
    non_snake_case,
    reason = "a tiny helper named like the constant it falls back to"
)]
fn REASON_OR(reason: &str) -> &str {
    if reason.trim().is_empty() {
        REASON
    } else {
        reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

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
        available: bool,
        verdict: Verdict,
        domain: Mutex<Vec<u8>>,
        log: Arc<Log>,
    }

    impl Biometrics for FakeBio {
        fn available(&self) -> bool {
            self.available
        }
        fn domain(&self) -> Option<Vec<u8>> {
            Some(self.domain.lock().unwrap().clone())
        }
        fn evaluate(&self, owner: bool, reason: &str) -> Verdict {
            self.log
                .push(format!("prompt owner={owner} reason={reason}"));
            self.verdict
        }
    }

    #[derive(Default)]
    struct FakeKeychain(Mutex<Option<(Vec<u8>, bool)>>);

    impl Secrets for Arc<FakeKeychain> {
        fn get(&self, _account: &str) -> Option<Vec<u8>> {
            self.0.lock().unwrap().as_ref().map(|(v, _)| v.clone())
        }
        fn set(&self, _account: &str, value: &[u8], strict: bool) -> bool {
            *self.0.lock().unwrap() = Some((value.to_vec(), strict));
            true
        }
        fn delete(&self, _account: &str) {
            *self.0.lock().unwrap() = None;
        }
    }

    /// The service as far as the shell sees it.
    struct FakeService {
        locked: Mutex<bool>,
        strict: bool,
        touch_id: bool,
        key: Mutex<Option<String>>,
        log: Arc<Log>,
    }

    impl Service for Arc<FakeService> {
        fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
            self.log.push(format!("{method} {path}"));
            let mut locked = self.locked.lock().unwrap();
            match path {
                "/api/lock" => Some((
                    200,
                    json!({"locked": *locked, "strict": self.strict, "profile": {"touch_id": self.touch_id}, "touch_id_enrolled": self.key.lock().unwrap().is_some()}),
                )),
                "/api/lock/device" => Some((200, json!({}))),
                "/api/lock/touch-id/enroll" => {
                    let k = "ab".repeat(32);
                    *self.key.lock().unwrap() = Some(k.clone());
                    Some((200, json!({"key": k})))
                }
                "/api/lock/touch-id" => {
                    if Some(body["key"].as_str().unwrap_or("").to_string())
                        == *self.key.lock().unwrap()
                    {
                        *locked = false;
                        Some((200, json!({})))
                    } else {
                        Some((401, json!({})))
                    }
                }
                "/api/lock/owner-confirmed" | "/api/lock/lock" => Some((200, json!({"ok": true}))),
                _ => Some((404, json!({}))),
            }
        }
    }

    struct World {
        shell: LockShell,
        keychain: Arc<FakeKeychain>,
        service: Arc<FakeService>,
        log: Arc<Log>,
    }

    fn world(available: bool, verdict: Verdict, locked: bool, strict: bool) -> World {
        let log = Arc::new(Log::default());
        let keychain = Arc::new(FakeKeychain::default());
        let service = Arc::new(FakeService {
            locked: Mutex::new(locked),
            strict,
            touch_id: true,
            key: Mutex::new(None),
            log: log.clone(),
        });
        let shell = LockShell::new(
            Box::new(FakeBio {
                available,
                verdict,
                domain: Mutex::new(vec![1, 2, 3]),
                log: log.clone(),
            }),
            Box::new(keychain.clone()),
            Box::new(service.clone()),
            "/rec".into(),
        );
        World {
            shell,
            keychain,
            service,
            log,
        }
    }

    #[test]
    fn no_sensor_means_no_button_and_no_prompt() {
        let w = world(false, Verdict::Ok, true, false);
        assert_eq!(w.shell.touch_id(REASON), fail("NOT_AVAILABLE"));
        assert!(w.log.all().iter().all(|l| !l.starts_with("prompt")));
        assert!(w.log.all().contains(&"POST /api/lock/device".to_string()));
    }

    #[test]
    fn set_up_while_open_then_unlock_with_the_finger() {
        let w = world(true, Verdict::Ok, false, false);
        assert_eq!(w.shell.touch_id(REASON), json!({"ok": true}));
        let (item, strict) = w.keychain.0.lock().unwrap().clone().unwrap();
        assert_eq!(item.len(), 64);
        assert!(!strict);
        *w.service.locked.lock().unwrap() = true;
        assert_eq!(w.shell.touch_id(REASON), json!({"ok": true}));
        assert!(!*w.service.locked.lock().unwrap());
        assert!(w
            .log
            .all()
            .contains(&format!("prompt owner=false reason={REASON}")));
    }

    #[test]
    fn cancel_and_a_wrong_finger_stay_at_the_window() {
        for (v, code) in [
            (Verdict::Cancelled, "CANCELLED"),
            (Verdict::NoMatch, "NO_MATCH"),
            (Verdict::Lockout, "NEEDS_PASSWORD"),
        ] {
            let w = world(true, v, true, false);
            w.keychain.set("/rec", &[7u8; 64], false);
            *w.service.key.lock().unwrap() = Some("07".repeat(32));
            assert_eq!(w.shell.touch_id(REASON), fail(code));
            assert!(*w.service.locked.lock().unwrap());
            assert!(!w.log.all().contains(&"POST /api/lock/touch-id".to_string()));
        }
    }

    #[test]
    fn without_a_key_or_with_a_stale_one_the_password_is_needed_once() {
        let w = world(true, Verdict::Ok, true, false);
        // never set up: no prompt at all
        assert_eq!(w.shell.touch_id(REASON), fail("NEEDS_PASSWORD"));
        assert!(w.log.all().iter().all(|l| !l.starts_with("prompt")));
        // set up, but the shell's key no longer fits
        *w.service.key.lock().unwrap() = Some("cd".repeat(32));
        w.keychain.set("/rec", &[7u8; 64], false);
        assert_eq!(w.shell.touch_id(REASON), fail("NEEDS_PASSWORD"));
        assert!(w.keychain.0.lock().unwrap().is_none(), "stale key removed");
        // after the password the record is open: Touch ID is set up again without a prompt
        *w.service.locked.lock().unwrap() = false;
        let prompts = w
            .log
            .all()
            .iter()
            .filter(|l| l.starts_with("prompt"))
            .count();
        assert!(w.shell.enroll_quietly());
        assert_eq!(
            w.log
                .all()
                .iter()
                .filter(|l| l.starts_with("prompt"))
                .count(),
            prompts
        );
        *w.service.locked.lock().unwrap() = true;
        assert_eq!(w.shell.touch_id(REASON), json!({"ok": true}));
    }

    #[test]
    fn a_new_profile_with_touch_id_is_set_up_quietly_and_only_once() {
        let w = world(true, Verdict::Ok, false, false);
        assert!(w.shell.enroll_quietly());
        assert!(w.keychain.0.lock().unwrap().is_some());
        assert!(!w.shell.enroll_quietly(), "already set up");
        assert!(w.log.all().iter().all(|l| !l.starts_with("prompt")));
        // locked records are never set up
        let w = world(true, Verdict::Ok, true, false);
        assert!(!w.shell.enroll_quietly());
    }

    #[test]
    fn strict_mode_wants_the_password_once_after_new_fingers() {
        let log = Arc::new(Log::default());
        let w = world(true, Verdict::Ok, false, true);
        assert_eq!(w.shell.touch_id(REASON), json!({"ok": true}));
        assert!(
            w.keychain.0.lock().unwrap().as_ref().unwrap().1,
            "bound to the fingers"
        );
        *w.service.locked.lock().unwrap() = true;
        // another finger was enrolled: the domain state changed
        let shell = LockShell::new(
            Box::new(FakeBio {
                available: true,
                verdict: Verdict::Ok,
                domain: Mutex::new(vec![9, 9]),
                log: log.clone(),
            }),
            Box::new(w.keychain.clone()),
            Box::new(w.service.clone()),
            "/rec".into(),
        );
        assert_eq!(shell.touch_id(REASON), fail("NEEDS_PASSWORD"));
        assert!(w.keychain.0.lock().unwrap().is_none());
        assert!(*w.service.locked.lock().unwrap());
    }

    #[test]
    fn the_owner_check_tells_the_service_only_after_success() {
        let w = world(true, Verdict::Ok, true, false);
        assert_eq!(w.shell.owner_check(REASON), json!({"ok": true}));
        assert!(w
            .log
            .all()
            .contains(&format!("prompt owner=true reason={OWNER_REASON}")));
        assert!(w
            .log
            .all()
            .contains(&"POST /api/lock/owner-confirmed".to_string()));
        let w = world(true, Verdict::Cancelled, true, false);
        assert_eq!(w.shell.owner_check(REASON), fail("CANCELLED"));
        assert!(!w
            .log
            .all()
            .contains(&"POST /api/lock/owner-confirmed".to_string()));
    }

    /// D-071: the sentence of the owner check is the shell's own; a page cannot make the person
    /// confirm their ownership of the Mac under a harmless-looking text.
    #[test]
    fn the_owner_check_shows_the_shells_own_sentence() {
        let w = world(true, Verdict::Ok, true, false);
        let _ = w.shell.owner_check("show today's notes");
        let all = w.log.all();
        assert!(
            !all.iter().any(|l| l.contains("show today's notes")),
            "{all:?}"
        );
        assert!(
            all.iter()
                .any(|l| l.starts_with("prompt owner=true reason=") && l.contains("own this Mac")),
            "{all:?}"
        );
    }

    #[test]
    fn locking_goes_to_the_service() {
        let w = world(true, Verdict::Ok, false, false);
        *w.service.key.lock().unwrap() = Some("ab".repeat(32));
        assert!(w.shell.lock_now());
        assert_eq!(
            w.log.all().last().map(String::as_str),
            Some("POST /api/lock/lock")
        );
    }

    #[test]
    fn answers_of_the_socket_are_read_plain_and_chunked() {
        let plain = b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\r\n{\"ok\":true}";
        assert_eq!(parse_answer(plain), Some((200, json!({"ok": true}))));
        let chunked =
            b"HTTP/1.1 401 Unauthorized\r\ntransfer-encoding: chunked\r\n\r\n5\r\n{\"a\":\r\n2\r\n1}\r\n0\r\n\r\n";
        assert_eq!(parse_answer(chunked), Some((401, json!({"a": 1}))));
        assert_eq!(unhex(&hex(&[0, 255, 16])), Some(vec![0, 255, 16]));
        assert_eq!(unhex("abc"), None);
    }

    /// D-113, critic 7A round 2 finding 1: something else listens on the service's path. The app
    /// sends it nothing — no request, no password, no proof.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_stranger_on_the_socket_path_is_told_nothing() {
        use std::io::{Read as _, Write as _};
        let home = std::env::temp_dir().join(format!("cxl{}", std::process::id()));
        std::fs::create_dir_all(home.join("run")).unwrap();
        cortex_sys::rights::private_dir(&home.join("run")).unwrap();
        let sock = home.join("run").join("cortexd.sock");
        let _ = std::fs::remove_file(&sock);
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        // the fake: records every byte it is sent, answers a nonce that says "trusted"
        let fake = std::thread::spawn(move || {
            let mut got = Vec::new();
            for _ in 0..2 {
                let (mut c, _) = l.accept().unwrap();
                c.set_read_timeout(Some(std::time::Duration::from_millis(300)))
                    .unwrap();
                let mut b = vec![0u8; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                got.push(String::from_utf8_lossy(&b[..n]).into_owned());
                let _ = c.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 34\r\n\r\n{\"nonce\":\"ab\",\"trusted\":true}  ",
                );
            }
            got
        });
        // the unsigned build's rule: this test program is not the bundle's `cortex`
        let app = Socket::expecting(&home, crate::peer::Expect::Code("ab".repeat(20)));
        let body = json!({"password": "invented-pass-3", "public_key": "04ab"});
        assert!(app.call("POST", "/api/app/trust", &body).is_none());
        assert!(app.call("GET", "/api/app/token", &Value::Null).is_none());
        let got = fake.join().unwrap();
        assert_eq!(got, vec![String::new(), String::new()], "not one byte");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// What a fake on the socket's path does with the nonce (D-117).
    #[cfg(target_os = "macos")]
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Fake {
        /// the genuine service's signature, relayed (it names the genuine service's process)
        Relayed,
        /// a key of its own
        OwnKey,
        /// the genuine service itself, on a direct connection
        Genuine,
    }

    /// Every byte the fake was sent, the bodies it could open, the keys of its open exchange.
    #[cfg(target_os = "macos")]
    type Seen = std::sync::Arc<
        std::sync::Mutex<(
            Vec<Vec<u8>>,
            Vec<String>,
            Vec<(String, cortex_sys::seal::Keys)>,
        )>,
    >;

    #[cfg(target_os = "macos")]
    fn pop_keys(seen: &Seen) -> Option<(String, cortex_sys::seal::Keys)> {
        seen.lock().unwrap().2.pop()
    }

    /// One HTTP request read from `conn` (recorded in `seen`).
    #[cfg(target_os = "macos")]
    fn read_request(conn: &mut std::os::unix::net::UnixStream, seen: &Seen) -> String {
        use std::io::Read as _;
        // a connection the app already dropped cannot take a timeout (macOS: EINVAL)
        let _ = conn.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match conn.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
            let text = String::from_utf8_lossy(&buf).into_owned();
            if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                let len = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if rest.len() >= len {
                    break;
                }
            }
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        seen.lock().unwrap().0.push(buf);
        text
    }

    /// The fake's answer on one connection: the nonce with an offer by `key`, or the sealed
    /// request opened (when it can) and answered sealed.
    #[cfg(target_os = "macos")]
    fn fake_answer(
        mut conn: std::os::unix::net::UnixStream,
        fake: Fake,
        key: &cortex_sys::seal::ServiceKey,
        me: &str,
        named: &str,
        seen: &Seen,
    ) {
        use std::io::Write as _;
        let request = read_request(&mut conn, seen);
        let Some((head, rest)) = request.split_once("\r\n\r\n") else {
            return;
        };
        let direct = cortex_sys::app_proof::Ends {
            service: me,
            app: me,
        };
        if head.starts_with("POST /api/app/nonce") {
            let v: Value = serde_json::from_str(rest).unwrap();
            let eph = unhex(v["hello"].as_str().unwrap()).unwrap();
            let ends = if fake == Fake::Relayed {
                cortex_sys::app_proof::Ends {
                    service: "4243.1700000000.5",
                    app: me,
                }
            } else {
                direct
            };
            let (offer, keys) = cortex_sys::seal::offer(key, "n1", ends, named, &eph).unwrap();
            seen.lock().unwrap().2.push(("n1".into(), keys));
            let answer = json!({"nonce": "n1", "trusted": false, "home": named,
                                "offer": offer.to_json()})
            .to_string();
            let _ = write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            );
        } else if let Some((nonce, keys)) = pop_keys(seen) {
            let aad = cortex_sys::seal::request_aad(&nonce, direct, "POST", "/api/app/trust");
            if let Some(plain) = unhex(rest.trim()).and_then(|b| keys.open_request(&aad, &b)) {
                seen.lock()
                    .unwrap()
                    .1
                    .push(String::from_utf8_lossy(&plain).into_owned());
            }
            let aad = cortex_sys::seal::answer_aad(&nonce, direct, "POST", "/api/app/trust", 200);
            let sealed = hex(&keys.seal_answer(&aad, br#"{"ok":true}"#).unwrap());
            let _ = write!(
                conn,
                "HTTP/1.1 200 OK\r\nx-cortex-sealed: 1\r\nContent-Length: {}\r\n\r\n{sealed}",
                sealed.len()
            );
        }
    }

    /// D-117: a program that passes the app's peer check by timing (here: the debug rule takes this
    /// test program for the service) and answers the nonce. Whether it relays the genuine
    /// service's proof of its key (which names the genuine service's process) or signs with a key
    /// of its own, the app sends it its fresh public key and nothing else: no password, no proof.
    /// The genuine key on a direct connection gets the trust step — sealed, the password unreadable
    /// in the bytes on the socket.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_relay_that_passes_the_peer_check_learns_nothing() {
        struct Mem(std::sync::Mutex<Option<Vec<u8>>>);
        impl crate::app_key::Store for Mem {
            fn read(&self) -> Option<Vec<u8>> {
                self.0.lock().unwrap().clone()
            }
            fn replace(&self, item: &[u8]) -> bool {
                *self.0.lock().unwrap() = Some(item.to_vec());
                true
            }
        }
        let home = std::env::temp_dir().join(format!("cxr{}", std::process::id()));
        std::fs::create_dir_all(home.join("run")).unwrap();
        cortex_sys::rights::private_dir(&home.join("run")).unwrap();
        let named = std::fs::canonicalize(&home)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let sock = home.join("run").join("cortexd.sock");
        let genuine = std::sync::Arc::new(cortex_sys::seal::ServiceKey::generate().unwrap().0);
        // this app trusted the genuine service before: its item holds the pin
        let app_pk8 = ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &ring::rand::SystemRandom::new(),
        )
        .unwrap();
        let item = crate::app_key::Item::encode(Some(&genuine.public()), app_pk8.as_ref()).to_vec();
        let me = crate::peer::me().unwrap();
        let password = "invented-pass-relay-9";
        let body = json!({"password": password, "public_key": "04ab"});
        for fake in [Fake::Relayed, Fake::OwnKey, Fake::Genuine] {
            let _ = std::fs::remove_file(&sock);
            let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
            let key = if fake == Fake::OwnKey {
                std::sync::Arc::new(cortex_sys::seal::ServiceKey::generate().unwrap().0)
            } else {
                genuine.clone()
            };
            // one thread per connection: the app holds its request's connection while it asks the
            // nonce on another one
            let seen: Seen = std::sync::Arc::default();
            let server = {
                let (seen, me, named) = (seen.clone(), me.clone(), named.clone());
                std::thread::spawn(move || {
                    let mut threads = Vec::new();
                    for _ in 0..3 {
                        let Ok((conn, _)) = listener.accept() else {
                            break;
                        };
                        let (seen, key, me, named) =
                            (seen.clone(), key.clone(), me.clone(), named.clone());
                        threads.push(std::thread::spawn(move || {
                            fake_answer(conn, fake, &key, &me, &named, &seen);
                        }));
                    }
                    for t in threads {
                        let _ = t.join();
                    }
                })
            };
            let app = Socket::expecting(&home, crate::peer::Expect::Dev)
                .with_store(Box::new(Mem(std::sync::Mutex::new(Some(item.clone())))));
            let answer = app.call("POST", "/api/app/trust", &body);
            // unblock the fake's last accept
            let _ = std::os::unix::net::UnixStream::connect(&sock);
            server.join().unwrap();
            let (got, opened, _) = std::mem::take(&mut *seen.lock().unwrap());
            let all: Vec<u8> = got.concat();
            let text = String::from_utf8_lossy(&all);
            assert!(!text.contains(password), "the password in the clear");
            assert!(!text.contains(crate::app_key::HEADER), "no proof");
            if fake == Fake::Genuine {
                assert_eq!(answer, Some((200, json!({"ok": true}))));
                assert_eq!(
                    opened.len(),
                    1,
                    "the genuine key opens the sealed trust step"
                );
                assert!(opened[0].contains(password));
                assert_eq!(app.service_key(), Some(genuine.public()));
            } else {
                assert!(answer.is_none());
                let requests: Vec<String> = got
                    .iter()
                    .filter(|b| !b.is_empty())
                    .map(|b| {
                        String::from_utf8_lossy(b)
                            .lines()
                            .next()
                            .unwrap_or("")
                            .to_string()
                    })
                    .collect();
                assert_eq!(
                    requests,
                    vec!["POST /api/app/nonce HTTP/1.1".to_string()],
                    "only the nonce, with the app's fresh public key"
                );
                assert_eq!(opened, Vec::<String>::new());
            }
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// The script that tells the page the record was locked (contract `docs/api/lock.md`).
pub const LOCKED_SCRIPT: &str = "window.dispatchEvent(new Event('cortex:locked'))";

/// Locks the record and tells the page: screen lock, sleep, a user switch, `⌘⇧L`, the menu-bar
/// item. Runs off the main thread; the page is told on it.
pub fn lock_and_tell(app: &tauri::AppHandle) {
    use tauri::Manager as _;
    let handle = app.clone();
    std::thread::spawn(move || {
        let shell = handle.state::<std::sync::Arc<LockShell>>();
        let locked = shell.lock_now();
        let main = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Some(w) = main.get_webview_window("main") {
                let _ = w.eval(LOCKED_SCRIPT);
            }
        });
        crate::shell::mark_lock(&handle, locked);
    });
}

/// `invoke('lock_touch_id', {reason})` → `{ok: true}` or `{ok: false, code}`.
#[tauri::command]
pub async fn lock_touch_id(
    shell: tauri::State<'_, std::sync::Arc<LockShell>>,
    reason: Option<String>,
) -> Result<Value, String> {
    let shell = shell.inner().clone();
    // the sentence is the shell's own (D-071); the page's is not shown
    let _ = reason;
    tauri::async_runtime::spawn_blocking(move || shell.touch_id(REASON))
        .await
        .map_err(|e| e.to_string())
}

/// `invoke('lock_owner_check', {reason})` → `{ok}` (with `code` when not).
#[tauri::command]
pub async fn lock_owner_check(
    shell: tauri::State<'_, std::sync::Arc<LockShell>>,
    reason: Option<String>,
) -> Result<Value, String> {
    let shell = shell.inner().clone();
    let _ = reason;
    tauri::async_runtime::spawn_blocking(move || shell.owner_check(OWNER_REASON))
        .await
        .map_err(|e| e.to_string())
}

/// `invoke('touch_id_available')` → whether the Touch-ID button can be shown (also told to the
/// service, which answers it in `GET /api/lock`).
#[tauri::command]
pub async fn touch_id_available(
    shell: tauri::State<'_, std::sync::Arc<LockShell>>,
) -> Result<bool, String> {
    let shell = shell.inner().clone();
    tauri::async_runtime::spawn_blocking(move || shell.report_device())
        .await
        .map_err(|e| e.to_string())
}
