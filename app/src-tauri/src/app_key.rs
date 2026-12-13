//! The app's own key (D-109, docs/SECURITY.md open item 10): what makes a request on the socket
//! the app's, and not just a request from a process that runs the app's image.
//!
//! The service hands out a one-time value (`POST /api/app/nonce`); the shell signs it **together
//! with the request it is for and the service it is talking to** ([`cortex_sys::app_proof::message`],
//! D-113) and sends the request with `x-cortex-app-proof: <nonce>.<signature>` ([`proof_for`], used
//! by every call of [`crate::lock::Socket`]). The service is the one [`crate::peer`] found at the
//! other end of the connection — the bundle's own `cortex`, by its code identity — named by its
//! process id and start time; a nonce relayed by anything else is signed for that other process
//! and is worth nothing to the real service. The service knows only the public half, pinned when
//! the person typed the record's password into this window ([`trust`]). It signs without asking
//! anybody; it never leaves this process except into the keychain item below.
//!
//! Where the key lives:
//! * **Signed build** (`CORTEX_TEAM_ID` at build time, [`cortex_sys::team`]): a generic password in
//!   the data-protection keychain, in the app's own access group `<TEAMID>.app.cortex.desktop` —
//!   only code the team signed with that group can read it. Needs the owner's signature and the
//!   entitlement (`scripts/release.sh`); not provable without them.
//! * **Unsigned build** (ad-hoc `.dmg`): a generic password in the login keychain whose access list
//!   trusts only this app's code; macOS asks for the Mac's password when anything else reads it.
//!   Read with the keychain's own prompts switched off, so this app never shows one either.
//! * **Tests:** [`Store`] stand-ins.
//!
//! Rules: the shell registers only a key it has just made ([`trust`]); a stored item it did not make
//! is replaced, never reused; an item it cannot replace stops the trust step (fails closed). No proof
//! goes to a service that is not the app's own, not of the app's own record, or not the same on the
//! nonce's connection and the request's.

use crate::lock::Service;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// The request header with the proof.
pub const HEADER: &str = cortex_sys::app_proof::HEADER;
/// The keychain item's service name.
#[cfg(target_os = "macos")]
pub const SERVICE: &str = "CORTEX app key";
/// The team id this app was built with (`None`: an unsigned build). The same rule as the service's
/// (D-113): a malformed `CORTEX_TEAM_ID` does not build.
pub const TEAM: Option<&str> = cortex_sys::team::ID;

/// What this build is, for the page and the About part: `signed`, `unsigned` or `development`.
#[must_use]
pub fn build() -> &'static str {
    if cfg!(debug_assertions) {
        "development"
    } else if TEAM.is_some() {
        "signed"
    } else {
        "unsigned"
    }
}

/// Where the key's bytes (PKCS#8) are kept.
pub trait Store: Send + Sync {
    /// The stored key, read without any prompt; `None` when there is none or it cannot be read
    /// silently.
    fn read(&self) -> Option<Vec<u8>>;
    /// Remove whatever is stored under the name and add `pk8` as a new item. False when the new
    /// item could not be added (then nothing of ours is stored).
    fn replace(&self, pk8: &[u8]) -> bool;
}

/// A P-256 key of the app.
pub struct AppKey(ring::signature::EcdsaKeyPair);

impl AppKey {
    fn from_pk8(pk8: &[u8]) -> Option<Self> {
        ring::signature::EcdsaKeyPair::from_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            pk8,
            &ring::rand::SystemRandom::new(),
        )
        .ok()
        .map(Self)
    }
    /// A new key and its PKCS#8 bytes.
    fn generate() -> Option<(Self, zeroize::Zeroizing<Vec<u8>>)> {
        let pk8 = ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &ring::rand::SystemRandom::new(),
        )
        .ok()?;
        let bytes = zeroize::Zeroizing::new(pk8.as_ref().to_vec());
        Some((Self::from_pk8(&bytes)?, bytes))
    }
    /// The public half: an uncompressed P-256 point (65 bytes).
    #[must_use]
    pub fn public_key(&self) -> Vec<u8> {
        use ring::signature::KeyPair as _;
        self.0.public_key().as_ref().to_vec()
    }
    /// ECDSA P-256 with SHA-256 over `msg`, X9.62 DER.
    #[must_use]
    pub fn sign(&self, msg: &[u8]) -> Option<Vec<u8>> {
        self.0
            .sign(&ring::rand::SystemRandom::new(), msg)
            .ok()
            .map(|s| s.as_ref().to_vec())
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

/// The request a proof is made for: exactly what goes on the socket.
#[derive(Debug, Clone, Copy)]
pub struct Req<'a> {
    /// `GET`, `POST`, …
    pub method: &'a str,
    /// Path and query, exactly as sent.
    pub target: &'a str,
    /// The body's bytes, exactly as sent.
    pub body: &'a [u8],
}

/// The header value for the nonce answer `n` of the service `service` (its identity as
/// [`crate::peer`] found it), for `req`, when the service says this app is trusted.
#[must_use]
pub fn header_for(key: &AppKey, n: &Value, service: &str, req: &Req<'_>) -> Option<String> {
    if n["trusted"] != true || service.is_empty() {
        return None;
    }
    let nonce = n["nonce"].as_str().filter(|s| !s.is_empty())?;
    let app = crate::peer::me()?;
    let ends = cortex_sys::app_proof::Ends { service, app: &app };
    let msg = cortex_sys::app_proof::message(nonce, ends, req.method, req.target, req.body);
    let sig = key.sign(msg.as_bytes())?;
    Some(format!("{nonce}.{}", hex(&sig)))
}

/// One request on the socket without a proof (method, path) → status, body and the identity of
/// the service that answered.
pub type RawCall<'a> = &'a dyn Fn(&str, &str) -> Option<(u16, Value, String)>;

/// The record folder named by the service is this app's own.
fn same_home(home: &Path, named: Option<&str>) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    named.is_some_and(|n| canon(Path::new(n)) == canon(home))
}

/// Keys in this process, by record folder (read from the keychain once).
type Keys = HashMap<PathBuf, Arc<AppKey>>;

fn keys() -> &'static Mutex<Keys> {
    static K: OnceLock<Mutex<Keys>> = OnceLock::new();
    K.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The key of the record in `home`: kept in memory, else read from its store.
pub fn key_for(home: &Path, store: &dyn Store) -> Option<Arc<AppKey>> {
    if let Some(k) = keys()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(home)
    {
        return Some(k.clone());
    }
    let pk8 = zeroize::Zeroizing::new(store.read()?);
    let k = Arc::new(AppKey::from_pk8(&pk8)?);
    keys()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(home.to_path_buf(), k.clone());
    Some(k)
}

fn forget(home: &Path) {
    keys()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(home);
}

/// The proof for `req` on the socket of the record in `home`, about to be sent to the service
/// `service` (the identity [`crate::peer`] found on the request's connection): ask a nonce (`raw` is
/// the socket without proofs), sign it with the request and the service. `None` when the service
/// does not take this app as trusted (then the key is not even read, so no keychain prompt can come
/// up), when the nonce came from another service than the request goes to, when that service serves
/// another record, or when there is no key.
pub fn proof_for(
    home: &Path,
    store: &dyn Store,
    service: &str,
    req: &Req<'_>,
    raw: RawCall<'_>,
) -> Option<String> {
    let (200, n, from) = raw("POST", "/api/app/nonce")? else {
        return None;
    };
    if from != service || !same_home(home, n["home"].as_str()) {
        return None;
    }
    if n["trusted"] != true {
        forget(home);
        return None;
    }
    header_for(&*key_for(home, store)?, &n, service, req)
}

/// The trust step (D-109): the person typed the record's password (and, on a new record, a name)
/// into this window. A **new** key is made, the service pins it with the password, and only then
/// is it stored. `{ok, lock, recovery_key?}` or `{ok: false, code}`. In strict mode the first call
/// only unlocks; the service is then asked again once the record is open.
pub fn trust(
    home: &Path,
    store: &dyn Store,
    service: &dyn Service,
    body: &Value,
    wait_open: &dyn Fn() -> bool,
) -> Value {
    let fail = |code: &str| json!({"ok": false, "code": code});
    let Some((key, pk8)) = AppKey::generate() else {
        return fail("NO_KEY");
    };
    let mut sent = body.clone();
    sent["public_key"] = json!(hex(&key.public_key()));
    let mut answer = service.call("POST", "/api/app/trust", &sent);
    if matches!(&answer, Some((200, v)) if v["again"] == true) {
        // strict mode: the password unlocked the record; it opens now, then the pin
        if !wait_open() {
            return fail("NOT_AVAILABLE");
        }
        answer = service.call("POST", "/api/app/trust", &sent);
    }
    match answer {
        Some((200, v)) if v["ok"] == true => {
            // pinned but not kept (store refused): this start works, the next one asks again
            let _kept = store.replace(&pk8);
            keys()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(home.to_path_buf(), Arc::new(key));
            let mut out = json!({"ok": true, "lock": v["lock"]});
            if let Some(w) = v["recovery_key"].as_str() {
                out["recovery_key"] = json!(w);
            }
            out
        }
        Some((_, v)) => {
            let mut out = fail(v["error"]["code"].as_str().unwrap_or("REFUSED"));
            if let Some(u) = v["error"]["until"]
                .as_i64()
                .or_else(|| v["error"]["details"]["until"].as_i64())
            {
                out["until"] = json!(u);
            }
            out
        }
        None => fail("NOT_AVAILABLE"),
    }
}

/// The key as the signer of Touch-ID proofs in an unsigned build (no Secure Enclave without the
/// keychain entitlement): the shell asks for Touch ID first, then signs with this key. Weaker than
/// the Secure-Enclave key of a signed build — the finger is checked by the app's code, not by the
/// Enclave (docs/SECURITY.md, D-109).
pub struct AppKeySigner {
    /// The record folder whose key signs.
    pub home: PathBuf,
}

impl crate::la_key::Signer for AppKeySigner {
    fn public_key(&self) -> Option<Vec<u8>> {
        Some(key_for(&self.home, &*store(&self.home))?.public_key())
    }
    fn sign(&self, msg: &[u8]) -> Option<Vec<u8>> {
        key_for(&self.home, &*store(&self.home))?.sign(msg)
    }
}

/// The store of this build for the record in `home`.
#[must_use]
pub fn store(home: &Path) -> Box<dyn Store> {
    #[cfg(target_os = "macos")]
    {
        let account = std::fs::canonicalize(home)
            .unwrap_or_else(|_| home.to_path_buf())
            .to_string_lossy()
            .into_owned();
        match TEAM {
            Some(team) => Box::new(mac::GroupItem {
                account,
                group: format!("{team}.app.cortex.desktop"),
            }),
            None => Box::new(mac::LoginItem { account }),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = home;
        Box::new(NoStore)
    }
}

/// No keychain on this system.
#[cfg(not(target_os = "macos"))]
struct NoStore;

#[cfg(not(target_os = "macos"))]
impl Store for NoStore {
    fn read(&self) -> Option<Vec<u8>> {
        None
    }
    fn replace(&self, _pk8: &[u8]) -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Store, SERVICE};

    /// Unsigned build: an item of the login keychain. Made with `SecKeychainAddGenericPassword`,
    /// so its access list trusts only the program that made it (this app, by its code hash).
    pub struct LoginItem {
        pub account: String,
    }

    impl Store for LoginItem {
        fn read(&self) -> Option<Vec<u8>> {
            use security_framework::os::macos::keychain::SecKeychain;
            use security_framework::os::macos::passwords::find_generic_password;
            // never a prompt: an item this build did not make is not read (the trust step makes a
            // new one)
            let _quiet = SecKeychain::disable_user_interaction().ok()?;
            let (pw, _) = find_generic_password(None, SERVICE, &self.account).ok()?;
            Some(pw.as_ref().to_vec())
        }
        fn replace(&self, pk8: &[u8]) -> bool {
            use security_framework::os::macos::keychain::SecKeychain;
            use security_framework::passwords::delete_generic_password;
            let Ok(kc) = SecKeychain::default() else {
                return false;
            };
            let Ok(_quiet) = SecKeychain::disable_user_interaction() else {
                return false;
            };
            // never updated in place: an item someone else made keeps its own access list
            for _ in 0..4 {
                if delete_generic_password(SERVICE, &self.account).is_err() {
                    break;
                }
            }
            kc.add_generic_password(SERVICE, &self.account, pk8).is_ok()
        }
    }

    /// Signed build: an item of the data-protection keychain in the app's own access group.
    pub struct GroupItem {
        pub account: String,
        pub group: String,
    }

    impl GroupItem {
        fn options(&self) -> security_framework::passwords::PasswordOptions {
            let mut o = security_framework::passwords::PasswordOptions::new_generic_password(
                SERVICE,
                &self.account,
            );
            o.use_protected_keychain();
            o.set_access_group(&self.group);
            o
        }
    }

    impl Store for GroupItem {
        fn read(&self) -> Option<Vec<u8>> {
            security_framework::passwords::generic_password(self.options()).ok()
        }
        fn replace(&self, pk8: &[u8]) -> bool {
            use security_framework::passwords::{
                delete_generic_password_options, set_generic_password_options,
            };
            let _ = delete_generic_password_options(self.options());
            set_generic_password_options(pk8, self.options()).is_ok()
        }
    }
}

#[cfg(test)]
mod tests {
    // the stand-in service is used only by the Mac proof tests (D-113)
    #![cfg_attr(not(target_os = "macos"), allow(dead_code))]
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    #[derive(Default)]
    struct Mem(Mutex<Option<Vec<u8>>>, bool);
    impl Store for Mem {
        fn read(&self) -> Option<Vec<u8>> {
            self.0.lock().unwrap().clone()
        }
        fn replace(&self, pk8: &[u8]) -> bool {
            if self.1 {
                return false;
            }
            *self.0.lock().unwrap() = Some(pk8.to_vec());
            true
        }
    }

    /// A service stand-in that pins what the trust step sends and checks proofs like the real one.
    #[derive(Default)]
    struct Svc {
        pinned: Mutex<Option<Vec<u8>>>,
        nonces: Mutex<Vec<String>>,
        calls: Mutex<Vec<String>>,
        password: String,
    }
    /// The service of the tests, as `crate::peer` would name it.
    const ME: &str = "4242.1700000000.5";
    const TOKEN: Req<'static> = Req {
        method: "GET",
        target: "/api/app/token",
        body: b"",
    };
    impl Svc {
        fn nonce(&self, home: &Path) -> (u16, Value, String) {
            let n = format!("n{}", self.nonces.lock().unwrap().len());
            self.nonces.lock().unwrap().push(n.clone());
            (
                200,
                json!({"nonce": n, "trusted": self.pinned.lock().unwrap().is_some(),
                       "home": home.to_string_lossy()}),
                ME.to_string(),
            )
        }
        /// Like the real service: the proof must name this service and exactly this request.
        fn verify_for(&self, header: &str, me: &str, req: &Req<'_>) -> bool {
            let (n, sig) = header.split_once('.').unwrap();
            let sig: Vec<u8> = (0..sig.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&sig[i..i + 2], 16).unwrap())
                .collect();
            let key = self.pinned.lock().unwrap().clone().unwrap();
            let app = crate::peer::me().unwrap();
            let ends = cortex_sys::app_proof::Ends {
                service: me,
                app: &app,
            };
            let msg = cortex_sys::app_proof::message(n, ends, req.method, req.target, req.body);
            ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_ASN1, key)
                .verify(msg.as_bytes(), &sig)
                .is_ok()
        }
        fn verify(&self, header: &str) -> bool {
            self.verify_for(header, ME, &TOKEN)
        }
    }
    impl Service for Svc {
        fn call(&self, method: &str, path: &str, body: &Value) -> Option<(u16, Value)> {
            self.calls.lock().unwrap().push(format!("{method} {path}"));
            if path == "/api/app/trust" {
                if body["password"] != self.password.as_str() {
                    return Some((401, json!({"error": {"code": "BAD_CREDENTIALS"}})));
                }
                let k = body["public_key"].as_str().unwrap();
                let bytes: Vec<u8> = (0..k.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&k[i..i + 2], 16).unwrap())
                    .collect();
                *self.pinned.lock().unwrap() = Some(bytes);
                return Some((200, json!({"ok": true, "lock": {"locked": false}})));
            }
            Some((404, json!({})))
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_new_key_is_pinned_only_with_the_password_and_then_proves_each_request() {
        let home = PathBuf::from("/tmp/app-key-test-a");
        forget(&home);
        let store = Mem::default();
        let svc = Svc {
            password: "invented-pass".into(),
            ..Svc::default()
        };
        let raw = |_m: &str, _p: &str| Some(svc.nonce(&home));
        let proof_for = |home: &Path, store: &dyn Store, raw: RawCall<'_>| {
            super::proof_for(home, store, ME, &TOKEN, raw)
        };
        // not trusted: no proof, and the key is not even read
        assert!(proof_for(&home, &store, &raw).is_none());
        // a wrong password pins nothing and stores nothing
        let v = trust(&home, &store, &svc, &json!({"password": "wrong"}), &|| true);
        assert_eq!(v["code"], "BAD_CREDENTIALS");
        assert!(store.read().is_none() && svc.pinned.lock().unwrap().is_none());
        // the right one: the key the service pinned is the key stored
        let v = trust(
            &home,
            &store,
            &svc,
            &json!({"password": "invented-pass"}),
            &|| true,
        );
        assert_eq!(v["ok"], true, "{v}");
        let stored = AppKey::from_pk8(&store.read().unwrap()).unwrap();
        assert_eq!(
            Some(stored.public_key()),
            svc.pinned.lock().unwrap().clone()
        );
        // every request now carries a proof the service verifies
        let h = proof_for(&home, &store, &raw).unwrap();
        assert!(svc.verify(&h), "{h}");
        // a later start reads the stored key
        forget(&home);
        let h = proof_for(&home, &store, &raw).unwrap();
        assert!(svc.verify(&h));
        // another app's key (an agent's planted item) proves nothing
        forget(&home);
        let (_other, pk8) = AppKey::generate().unwrap();
        *store.0.lock().unwrap() = Some(pk8.to_vec());
        let h = proof_for(&home, &store, &raw).unwrap();
        assert!(!svc.verify(&h));
        forget(&home);
    }

    /// D-113: the proof is made only for the app's own service and record, and names the request.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_proof_goes_only_to_the_service_that_gave_the_nonce_and_names_the_request() {
        let home = std::env::temp_dir().join("app-key-test-c");
        std::fs::create_dir_all(&home).unwrap();
        forget(&home);
        let store = Mem::default();
        let svc = Svc {
            password: "invented-pass".into(),
            ..Svc::default()
        };
        let v = trust(
            &home,
            &store,
            &svc,
            &json!({"password": "invented-pass"}),
            &|| true,
        );
        assert_eq!(v["ok"], true, "{v}");
        let honest = |_m: &str, _p: &str| Some(svc.nonce(&home));
        let la = Req {
            method: "POST",
            target: "/api/la/key",
            body: br#"{"public_key":"04ab"}"#,
        };
        let h = proof_for(&home, &store, ME, &la, &honest).unwrap();
        assert!(svc.verify_for(&h, ME, &la));
        // it is good for that request on that service only
        assert!(!svc.verify(&h), "another request");
        assert!(
            !svc.verify_for(&h, "4243.1700000000.5", &la),
            "another service"
        );
        // the nonce came from another process than the one the request goes to: no proof
        let relayed = |_m: &str, _p: &str| {
            let (st, n, _) = svc.nonce(&home);
            Some((st, n, "999.1.1".to_string()))
        };
        assert!(proof_for(&home, &store, ME, &la, &relayed).is_none());
        // a service of another record (the genuine `cortex` run on a folder of someone's choice)
        let elsewhere = |_m: &str, _p: &str| Some(svc.nonce(Path::new("/tmp/another-record")));
        assert!(proof_for(&home, &store, ME, &la, &elsewhere).is_none());
        // an answer without the record folder: no proof (fail closed)
        let silent = |_m: &str, _p: &str| {
            let (st, mut n, me) = svc.nonce(&home);
            n.as_object_mut().unwrap().remove("home");
            Some((st, n, me))
        };
        assert!(proof_for(&home, &store, ME, &la, &silent).is_none());
        // no identity of the service (Windows, where the pipe is not checked): never a proof
        let none = |_m: &str, _p: &str| {
            let (st, n, _) = svc.nonce(&home);
            Some((st, n, String::new()))
        };
        assert!(proof_for(&home, &store, "", &la, &none).is_none());
        forget(&home);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn strict_mode_unlocks_first_then_pins() {
        struct Strict(Mutex<u32>);
        impl Service for Strict {
            fn call(&self, _m: &str, _p: &str, _b: &Value) -> Option<(u16, Value)> {
                let mut n = self.0.lock().unwrap();
                *n += 1;
                Some((
                    200,
                    if *n == 1 {
                        json!({"ok": true, "again": true})
                    } else {
                        json!({"ok": true, "lock": {}})
                    },
                ))
            }
        }
        let home = PathBuf::from("/tmp/app-key-test-b");
        let s = Strict(Mutex::new(0));
        let store = Mem::default();
        let v = trust(&home, &store, &s, &json!({"password": "x"}), &|| true);
        assert_eq!(v["ok"], true);
        assert_eq!(*s.0.lock().unwrap(), 2);
        // the record did not open in time: nothing stored
        let s = Strict(Mutex::new(0));
        let store = Mem::default();
        let v = trust(&home, &store, &s, &json!({"password": "x"}), &|| false);
        assert_eq!(v["code"], "NOT_AVAILABLE");
        assert!(store.read().is_none());
        forget(&home);
    }

    #[test]
    fn the_build_is_named() {
        assert_eq!(build(), "development");
    }
}
