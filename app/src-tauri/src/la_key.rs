//! The app's Touch-ID proofs (spec 23 §3 rules 2 and 3): what turns "the person confirmed in the
//! app" into something the service can check.
//!
//! The service hands out a one-time value for a purpose (`POST /api/la/challenge`); after
//! `LAContext.evaluatePolicy` succeeded, the shell signs `cortex-la-proof-v1\n<nonce>\n<purpose>`
//! with its own key and sends `la_proof: {nonce, signature}` with the decision. The service knows
//! only the public half (`POST /api/la/key` at the start, accepted from the signed app only).
//!
//! * **Signed build:** a P-256 key in the Secure Enclave, in the data-protection keychain of the app
//!   (access group = the app's own; `kSecAccessControlPrivateKeyUsage | kSecAccessControlUserPresence`,
//!   D-069). It cannot be read out, no other program can use it, and **signing itself needs the
//!   person** (Touch ID or the Mac's password): code running inside the app cannot sign without a
//!   finger. The shell hands the `LAContext` its owner check just accepted to the key, so the person
//!   is asked once. That part needs the owner's Developer ID and the keychain entitlement (see
//!   docs/SECURITY.md).
//! * **The person's routes** (D-069, `crates/cortex/src/confirm.rs`): the page asks the shell
//!   (`invoke('confirmed_call', {method, path, body})`); the shell asks the service what the request
//!   needs (`POST /api/la/challenge {"request": …}` → purpose and sentence), runs Touch ID with that
//!   sentence, signs and sends the request on the socket. The shell sends nothing the service does
//!   not name as such a route.
//! * **Debug build with `dev-identity`:** the test key of
//!   `crates/cortex/tests/fixtures/la/dev_key.pk8.hex`. A release build has no such key.

use crate::lock::Service;
use serde_json::{json, Value};

/// What is signed before the nonce and the purpose (same as the service's `la_proof::DOMAIN`).
pub const DOMAIN: &str = "cortex-la-proof-v1";

/// A key that signs proofs.
pub trait Signer: Send + Sync {
    /// The public half: an uncompressed P-256 point (65 bytes).
    fn public_key(&self) -> Option<Vec<u8>>;
    /// ECDSA P-256 with SHA-256 over `msg`, X9.62 DER.
    fn sign(&self, msg: &[u8]) -> Option<Vec<u8>>;
    /// Signs without asking the person (the development key). The Secure-Enclave key asks for
    /// Touch ID itself unless an owner check just ran.
    fn silent(&self) -> bool {
        true
    }
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
}

/// Tell the service the public key (at the start; the service takes it from the signed app only).
/// The service pins the first key (D-069): another one is refused (409) until the person confirms
/// it with the record's password ([`rekey_with_password`]).
pub fn register(signer: &dyn Signer, service: &dyn Service) -> bool {
    let Some(k) = signer.public_key() else {
        return false;
    };
    matches!(
        service.call("POST", "/api/la/key", &json!({"public_key": hex(&k)})),
        Some((200, _))
    )
}

/// A new key (reinstall, another Mac) confirmed by the person with the record's password.
pub fn rekey_with_password(signer: &dyn Signer, service: &dyn Service, password: &str) -> Value {
    let Some(k) = signer.public_key() else {
        return json!({"ok": false, "code": "NO_KEY"});
    };
    match service.call(
        "POST",
        "/api/la/key",
        &json!({"public_key": hex(&k), "password": password}),
    ) {
        Some((200, _)) => json!({"ok": true}),
        Some((_, v)) => json!({"ok": false, "code": v["error"]["code"]}),
        None => json!({"ok": false, "code": "NOT_AVAILABLE"}),
    }
}

/// `invoke('la_key_rekey', {password})` → `{ok}` (with `code` when not).
#[tauri::command]
pub async fn la_key_rekey(password: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = crate::shell::record_home().unwrap_or_default();
        rekey_with_password(&*signer(), &crate::lock::Socket::new(&home), &password)
    })
    .await
    .map_err(|e| e.to_string())
}

/// One of the person's routes that need Touch ID in the app (D-069): the service names the purpose
/// and the sentence, the person confirms, the shell signs and sends the request on the socket.
/// `{status, body}` of the service's answer, or `{status: 0, body: {error: {code}}}`.
pub fn confirmed_call(
    bio: &dyn crate::lock::Biometrics,
    signer: &dyn Signer,
    service: &dyn Service,
    method: &str,
    path: &str,
    body: &Value,
) -> Value {
    let fail = |code: &str| json!({"status": 0, "body": {"error": {"code": code}}});
    if !matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE") || !path.starts_with("/api/")
    {
        return fail("INVALID_ARGUMENT");
    }
    let ask = json!({"request": {"method": method, "path": path, "body": body}});
    // the service says whether this is such a route at all; the shell sends nothing else
    let Some((200, c)) = service.call("POST", "/api/la/challenge", &ask) else {
        return fail("INVALID_ARGUMENT");
    };
    let (Some(nonce), Some(purpose)) = (c["nonce"].as_str(), c["purpose"].as_str()) else {
        return fail("INVALID_ARGUMENT");
    };
    let reason = c["reason"].as_str().unwrap_or("confirm this in CORTEX");
    match bio.evaluate(true, reason) {
        crate::lock::Verdict::Ok => {}
        crate::lock::Verdict::Cancelled | crate::lock::Verdict::NoMatch => {
            return fail("CANCELLED")
        }
        _ => return fail("NOT_AVAILABLE"),
    }
    let Some(sig) = signer.sign(format!("{DOMAIN}\n{nonce}\n{purpose}").as_bytes()) else {
        return fail("NO_KEY");
    };
    let mut sent = if body.is_object() {
        body.clone()
    } else {
        json!({})
    };
    sent["la_proof"] = json!({"nonce": nonce, "signature": hex(&sig)});
    match service.call(method, path, &sent) {
        Some((st, v)) => json!({"status": st, "body": v}),
        None => fail("NOT_AVAILABLE"),
    }
}

/// `invoke('confirmed_call', {method, path, body})` → `{status, body}`.
#[tauri::command]
pub async fn confirmed_call_command(
    method: String,
    path: String,
    body: Value,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = crate::shell::record_home().unwrap_or_default();
        let auth = crate::lock::LocalAuth::default();
        confirmed_call(
            &auth,
            &*signer_for(&auth),
            &crate::lock::Socket::new(&home),
            &method,
            &path,
            &body,
        )
    })
    .await
    .map_err(|e| e.to_string())
}

/// A proof for `purpose`. Call only after the person confirmed with Touch ID.
pub fn proof(signer: &dyn Signer, service: &dyn Service, purpose: &str) -> Option<Value> {
    let (200, c) = service.call("POST", "/api/la/challenge", &json!({"purpose": purpose}))? else {
        return None;
    };
    let nonce = c["nonce"].as_str()?;
    let sig = signer.sign(format!("{DOMAIN}\n{nonce}\n{purpose}").as_bytes())?;
    Some(json!({"nonce": nonce, "signature": hex(&sig)}))
}

/// Turn a way out of this Mac on (spec 23 §3 rule 3): Touch ID (or the Mac's password), then the
/// decision with a proof for `outbound:<way>`. Only `timestamps` has a switch of its own so far.
pub fn outbound_on(
    bio: &dyn crate::lock::Biometrics,
    signer: &dyn Signer,
    service: &dyn Service,
    way: &str,
) -> Value {
    let path = match way {
        "timestamps" => "/api/stamping",
        _ => return json!({"ok": false, "code": "INVALID_ARGUMENT"}),
    };
    if bio.evaluate(true, &format!("turn on public {way} for CORTEX")) != crate::lock::Verdict::Ok {
        return json!({"ok": false, "code": "CANCELLED"});
    }
    let Some(proof) = proof(signer, service, &format!("outbound:{way}")) else {
        return json!({"ok": false, "code": "NO_KEY"});
    };
    match service.call("POST", path, &json!({"enabled": true, "la_proof": proof})) {
        Some((200, v)) => json!({"ok": true, "state": v}),
        Some((_, v)) => json!({"ok": false, "code": v["error"]["code"]}),
        None => json!({"ok": false, "code": "NOT_AVAILABLE"}),
    }
}

/// `invoke('outbound_on', {way})` → `{ok}` (with `code` when not).
#[tauri::command]
pub async fn outbound_on_command(way: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = crate::shell::record_home().unwrap_or_default();
        let auth = crate::lock::LocalAuth::default();
        outbound_on(
            &auth,
            &*signer_for(&auth),
            &crate::lock::Socket::new(&home),
            &way,
        )
    })
    .await
    .map_err(|e| e.to_string())
}

/// The development key (debug builds with `dev-identity`).
#[cfg(all(debug_assertions, feature = "dev-identity"))]
pub struct DevKey(ring::signature::EcdsaKeyPair);

#[cfg(all(debug_assertions, feature = "dev-identity"))]
impl DevKey {
    /// The test key of the repository.
    pub fn load() -> Option<Self> {
        const HEX: &str = include_str!("../../../crates/cortex/tests/fixtures/la/dev_key.pk8.hex");
        let der: Vec<u8> = (0..HEX.trim().len())
            .step_by(2)
            .map(|i| u8::from_str_radix(HEX.trim().get(i..i + 2)?, 16).ok())
            .collect::<Option<_>>()?;
        ring::signature::EcdsaKeyPair::from_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &der,
            &ring::rand::SystemRandom::new(),
        )
        .ok()
        .map(Self)
    }
}

#[cfg(all(debug_assertions, feature = "dev-identity"))]
impl Signer for DevKey {
    fn public_key(&self) -> Option<Vec<u8>> {
        use ring::signature::KeyPair as _;
        Some(self.0.public_key().as_ref().to_vec())
    }
    fn sign(&self, msg: &[u8]) -> Option<Vec<u8>> {
        self.0
            .sign(&ring::rand::SystemRandom::new(), msg)
            .ok()
            .map(|s| s.as_ref().to_vec())
    }
}

#[cfg(all(feature = "dev-identity", not(debug_assertions)))]
compile_error!("the dev-identity feature exists only in debug builds (spec 23 §2)");

/// The Secure-Enclave key of a signed build (its keychain calls live in `ffi/lock_mac.rs`).
#[cfg(target_os = "macos")]
pub use crate::lock::EnclaveKey;

/// An unsigned release (D-109): no Secure Enclave key without the keychain entitlement, so the
/// app's own key signs the Touch-ID proofs, after the shell's Touch ID.
fn unsigned_signer() -> Option<Box<dyn Signer>> {
    if cfg!(debug_assertions) || crate::app_key::TEAM.is_some() {
        return None;
    }
    let home = crate::shell::record_home()?;
    Some(Box::new(crate::app_key::AppKeySigner { home }))
}

/// The key of this build: the development key with `dev-identity`, the app key in an unsigned
/// release, else the Secure Enclave's.
#[must_use]
pub fn signer() -> Box<dyn Signer> {
    #[cfg(all(debug_assertions, feature = "dev-identity"))]
    if let Some(k) = DevKey::load() {
        return Box::new(k);
    }
    if let Some(k) = unsigned_signer() {
        return k;
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(EnclaveKey::default())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Box::new(NoKey)
    }
}

/// The key of this build, signing with the context of `auth`'s last accepted owner check (one
/// prompt for the person, not two).
#[cfg(target_os = "macos")]
#[must_use]
pub fn signer_for(auth: &crate::lock::LocalAuth) -> Box<dyn Signer> {
    #[cfg(all(debug_assertions, feature = "dev-identity"))]
    if let Some(k) = DevKey::load() {
        return Box::new(k);
    }
    if let Some(k) = unsigned_signer() {
        return k;
    }
    Box::new(auth.enclave_key())
}

/// Windows: no Secure Enclave and no owner check to share (D-104); the key of this build.
#[cfg(windows)]
#[must_use]
pub fn signer_for(_auth: &crate::lock::LocalAuth) -> Box<dyn Signer> {
    signer()
}

/// No key on this system.
#[cfg(not(target_os = "macos"))]
struct NoKey;

#[cfg(not(target_os = "macos"))]
impl Signer for NoKey {
    fn public_key(&self) -> Option<Vec<u8>> {
        None
    }
    fn sign(&self, _msg: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;
    use crate::lock::{Biometrics, Verdict};
    use std::sync::Mutex;

    struct Bio(Verdict);
    impl Biometrics for Bio {
        fn available(&self) -> bool {
            true
        }
        fn domain(&self) -> Option<Vec<u8>> {
            None
        }
        fn evaluate(&self, _owner: bool, _reason: &str) -> Verdict {
            self.0
        }
    }
    struct Key;
    impl Signer for Key {
        fn public_key(&self) -> Option<Vec<u8>> {
            Some(vec![4; 65])
        }
        fn sign(&self, msg: &[u8]) -> Option<Vec<u8>> {
            Some(msg.to_vec())
        }
    }
    #[derive(Default)]
    struct Svc(Mutex<Vec<String>>);
    impl Service for Svc {
        fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
            self.0
                .lock()
                .unwrap()
                .push(format!("{method} {path} {body}"));
            match path {
                "/api/la/challenge" => Some((200, json!({"nonce": "ab"}))),
                _ => Some((200, json!({"enabled": true}))),
            }
        }
    }

    #[test]
    fn a_way_out_is_turned_on_only_after_the_owner_and_with_a_proof() {
        let svc = Svc::default();
        assert_eq!(
            outbound_on(&Bio(Verdict::Cancelled), &Key, &svc, "timestamps")["code"],
            "CANCELLED"
        );
        assert!(
            svc.0.lock().unwrap().is_empty(),
            "nothing asked without the owner"
        );
        assert_eq!(
            outbound_on(&Bio(Verdict::Ok), &Key, &svc, "timestamps")["ok"],
            true
        );
        let log = svc.0.lock().unwrap().clone();
        assert!(log[0].starts_with("POST /api/la/challenge"));
        let signed = hex(b"cortex-la-proof-v1\nab\noutbound:timestamps");
        assert!(log[1].contains(&signed), "{log:?}");
        assert!(register(&Key, &svc));
    }

    #[test]
    fn a_persons_route_is_sent_only_after_the_owner_and_only_as_the_service_named_it() {
        struct Named(Mutex<Vec<String>>);
        impl Service for Named {
            fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("{method} {path} {body}"));
                match (path, body["request"]["path"].as_str()) {
                    ("/api/la/challenge", Some("/api/settings/updates.check")) => Some((
                        200,
                        json!({"nonce": "n1", "purpose": "settings:updates.check", "reason": "turn on updates"}),
                    )),
                    ("/api/la/challenge", _) => {
                        Some((400, json!({"error": {"code": "INVALID_ARGUMENT"}})))
                    }
                    _ => Some((200, json!({"key": "updates.check", "value": true}))),
                }
            }
        }
        let svc = Named(Mutex::new(Vec::new()));
        let body = json!({"value": true});
        // cancelled: only the question, nothing sent
        let v = confirmed_call(
            &Bio(Verdict::Cancelled),
            &Key,
            &svc,
            "PUT",
            "/api/settings/updates.check",
            &body,
        );
        assert_eq!(v["body"]["error"]["code"], "CANCELLED");
        assert_eq!(svc.0.lock().unwrap().len(), 1);
        // confirmed: the request with the proof for the purpose the service named
        let v = confirmed_call(
            &Bio(Verdict::Ok),
            &Key,
            &svc,
            "PUT",
            "/api/settings/updates.check",
            &body,
        );
        assert_eq!(v["status"], 200);
        let log = svc.0.lock().unwrap().clone();
        let signed = hex(b"cortex-la-proof-v1\nn1\nsettings:updates.check");
        assert!(
            log[2].starts_with("PUT /api/settings/updates.check"),
            "{log:?}"
        );
        assert!(
            log[2].contains(&signed) && log[2].contains("\"value\":true"),
            "{log:?}"
        );
        // a route the service does not name: nothing is sent, no prompt either
        svc.0.lock().unwrap().clear();
        let v = confirmed_call(
            &Bio(Verdict::Ok),
            &Key,
            &svc,
            "POST",
            "/api/la/key",
            &json!({}),
        );
        assert_eq!(v["body"]["error"]["code"], "INVALID_ARGUMENT");
        assert_eq!(svc.0.lock().unwrap().len(), 1, "only the question");
    }

    #[cfg(all(debug_assertions, feature = "dev-identity"))]
    #[test]
    fn the_development_key_loads() {
        let k = DevKey::load().unwrap();
        assert_eq!(k.public_key().unwrap().len(), 65);
    }
}
