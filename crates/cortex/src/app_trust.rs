//! The app proves itself per request (D-109, docs/SECURITY.md open item 10).
//!
//! The audit token of a socket peer names the image running **when the service asks**, not the one
//! that connected: a process can connect, hand the connection to a helper and `exec` the genuine
//! CORTEX.app (test `sec23_r27`). So an image that meets the app's code requirement is only an
//! [`AppImage`](crate::caller::AppImage). A request is the app's only when it also carries
//! `x-cortex-app-proof: <nonce>.<signature>`: a one-time value the service handed out
//! (`POST /api/app/nonce`, 30 s, at most 16 open) signed with the app's own key (ECDSA P-256,
//! SHA-256, X9.62 DER) **together with the request it is for and the service it was sent to**
//! ([`cortex_sys::app_proof::message`], D-113): the method, the request target, the body's
//! SHA-256, and this service's process id and start time as the app saw them at its end of the
//! socket. A program that sits on the socket's path and relays a real nonce to the real app gets a
//! signature that names *its own* process — this service refuses it — and that is good for no other
//! request. The service keeps only the public half of the key.
//!
//! * **Signed build (team id):** the key lives in the app's own keychain access group
//!   (`<TEAMID>.app.cortex.desktop`), usable only by code the team signed with that group.
//! * **Unsigned (ad-hoc) build:** the key lives in the login keychain as an item whose access list
//!   trusts only the app's code (macOS asks for the Mac's password when anything else reads it),
//!   and the service also pins the app's code hash.
//!
//! **Pinning** (`POST /api/app/trust`, [`crate::lock`]): the key (and, unsigned, the code hash and
//! the built-in AI's helper file) is pinned only together with the record's password — the person
//! types it into the app's own window at the first sign-in, and again after an update or a new key.
//! A record without a password yet gets it in the same step ("Create your cortex"). Nothing else
//! pins: not the window, not a terminal, not an agent, and not the image alone.
//!
//! **Sealed** (D-117, [`cortex_sys::seal`]): the app checks who answers on the socket, but the kernel
//! names the last process that used a listening socket as the server of a new connection, so a
//! program can pass that check by timing. So the nonce answer carries this service's proof of its
//! own key ([`service_key`]), the app checks it against the key it pinned at the first trust, and
//! request and answer are sealed to the keys of that one exchange. A proof counts only on the sealed
//! request of its own exchange; the trust step (the password) is taken only sealed.

use crate::caller::{AppImage, AppKind, Caller};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

/// The request header that carries the proof (the guard removes it after reading it).
pub const HEADER: &str = cortex_sys::app_proof::HEADER;
/// The pinned public key of the app (uncompressed P-256 point, hex).
pub const KEY_SETTING: &str = "security.app_key";
/// The pinned code hash of an unsigned app (hex).
pub const CODE_SETTING: &str = "security.app_code";
/// The SHA-256 of the built-in AI's helper file pinned with an unsigned app.
pub const HELPER_SETTING: &str = "security.helper_file";
/// Life of a nonce.
const LIFE_MS: i64 = 30_000;
/// Open nonces, at most (spec 20: bounded).
const OPEN: usize = 16;

/// The largest body the guard reads to check a proof (bigger requests with a proof are refused).
pub const BODY_LIMIT: usize = 32 * 1024 * 1024;

/// The request a proof must name, as this service received it.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// `GET`, `POST`, …
    pub method: &'a str,
    /// Path and query, exactly as sent.
    pub target: &'a str,
    /// The body's bytes.
    pub body: &'a [u8],
}

/// This service's identity as the app sees it at its end of the socket: process id and start time
/// (`None` when the system does not say: then no proof holds — fail closed).
#[must_use]
pub fn service_id() -> Option<String> {
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let pid = std::process::id();
        let b = crate::caller::sys::bsd(i32::try_from(pid).ok()?)?;
        Some(cortex_sys::app_proof::service_id(pid, b.start))
    })
    .clone()
}

/// The identity of the process at the other end of a socket connection, read from what the kernel
/// said at the accept (the audit token's pid, else the peer pid) and its start time.
#[must_use]
pub fn peer_id(token: Option<[u32; 8]>, pid: Option<i32>) -> Option<String> {
    let pid = token.and_then(|t| i32::try_from(t[5]).ok()).or(pid)?;
    let b = crate::caller::sys::bsd(pid)?;
    Some(cortex_sys::app_proof::service_id(
        u32::try_from(pid).ok()?,
        b.start,
    ))
}

/// The message the app signs for `req` with `nonce`: `service` is the service it saw, `app` itself.
#[must_use]
pub fn message(nonce: &str, service: &str, app: &str, req: &Request<'_>) -> String {
    cortex_sys::app_proof::message(
        nonce,
        cortex_sys::app_proof::Ends { service, app },
        req.method,
        req.target,
        req.body,
    )
}

/// What is pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The app's public key (65 bytes).
    pub key: Vec<u8>,
    /// The code hash of the unsigned app the person trusted (`None` in a team build).
    pub code: Option<String>,
}

impl Pin {
    /// Read from the record's settings.
    pub fn read(c: &rusqlite::Connection) -> Option<Self> {
        let get = |k: &str| {
            cortex_core::db::get_setting(c, k)
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(str::to_string))
        };
        let key = get(KEY_SETTING).and_then(|h| hex::decode(h).ok())?;
        Some(Self {
            key,
            code: get(CODE_SETTING),
        })
    }

    /// Does `img` stand where the person trusted the app? A team build trusts its team (the key is
    /// the team's keychain group's); an unsigned build only the very code the person trusted.
    #[must_use]
    pub fn admits(&self, img: &AppImage) -> bool {
        match img.kind {
            AppKind::Team => true,
            AppKind::AdHoc => self.code.as_deref() == Some(img.cdhash.as_str()),
        }
    }
}

/// One open nonce: when it expires and the keys of its exchange (when the app sent a fresh key).
#[derive(Debug)]
struct Open {
    nonce: String,
    exp: i64,
    keys: Option<cortex_sys::seal::Keys>,
}

/// A nonce that was open, taken: the keys of its exchange when the app sent a fresh key.
#[derive(Debug)]
pub struct Taken {
    /// The keys of the exchange (D-117).
    pub keys: Option<cortex_sys::seal::Keys>,
}

/// The open nonces of one service.
#[derive(Debug, Default)]
pub struct Nonces {
    open: Mutex<VecDeque<Open>>,
}

impl Nonces {
    /// A new nonce, valid 30 s.
    pub fn issue(&self, now: i64) -> (String, i64) {
        use rand::RngCore as _;
        let mut b = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut b);
        let nonce = hex::encode(b);
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|o| o.exp > now);
        if open.len() >= OPEN {
            open.pop_front();
        }
        let exp = now + LIFE_MS;
        open.push_back(Open {
            nonce: nonce.clone(),
            exp,
            keys: None,
        });
        (nonce, exp)
    }

    /// Keep the keys of the exchange made with `nonce` until the sealed request comes.
    fn attach(&self, nonce: &str, keys: cortex_sys::seal::Keys) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(o) = open.iter_mut().find(|o| o.nonce == nonce) {
            o.keys = Some(keys);
        }
    }

    /// Take `nonce` (once): `None` when it is not open.
    pub fn take(&self, nonce: &str, now: i64) -> Option<Taken> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|o| o.exp > now);
        let i = open.iter().position(|o| o.nonce == nonce)?;
        open.remove(i).map(|o| Taken { keys: o.keys })
    }
}

/// What a proof is checked against: the pin, this service's identity, the seal of the request.
#[derive(Debug, Clone, Copy)]
pub struct Check<'a> {
    /// What the person pinned.
    pub pin: Option<&'a Pin>,
    /// This service ([`service_id`]).
    pub me: Option<&'a str>,
    /// The process at the other end of this request's connection ([`peer_id`]): the app must
    /// have named itself as that process — a relay's own connection names another one.
    pub peer: Option<&'a str>,
    /// The nonce of the exchange this request was sealed with (already taken from the open
    /// nonces when the request was opened): a proof counts only with the nonce of its own seal
    /// (D-117), so a proof never travels in the clear where a relay could use it.
    pub sealed: Option<&'a str>,
}

/// Is `proof` (the header's value) a valid proof by the pinned key, for an image the pin admits,
/// made for exactly `req` on exactly this service, on the sealed request of its own exchange?
pub fn proven(c: &Check<'_>, img: &AppImage, proof: &str, req: &Request<'_>) -> bool {
    let Some((nonce, sig)) = proof.split_once('.') else {
        return false;
    };
    let Ok(sig) = hex::decode(sig) else {
        return false;
    };
    if nonce.is_empty() || c.sealed != Some(nonce) {
        return false;
    }
    let (Some(pin), Some(me), Some(peer)) = (c.pin, c.me, c.peer) else {
        return false;
    };
    pin.admits(img)
        && ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_ASN1,
            &pin.key,
        )
        .verify(message(nonce, me, peer, req).as_bytes(), &sig)
        .is_ok()
}

/// Make `caller` the app when its image is the app's and `proof` holds for `req` (the socket
/// guard). True when it did.
pub fn upgrade(c: &Check<'_>, caller: &mut Caller, proof: Option<&str>, req: &Request<'_>) -> bool {
    if caller.class != crate::caller::Class::Unknown {
        return false;
    }
    let (Some(img), Some(p)) = (caller.app_image.as_ref(), proof) else {
        return false;
    };
    if proven(c, img, p, req) {
        caller.class = crate::caller::Class::App;
        caller.script = None;
        return true;
    }
    false
}

/// What an image of the app may ask before it has proved itself: a nonce and the trust step.
#[must_use]
pub fn open_to_app_image(method: &axum::http::Method, path: &str) -> bool {
    method == axum::http::Method::POST && matches!(path, "/api/app/nonce" | "/api/app/trust")
}

/// The helper of the built-in AI that sits next to this service's own program (the same bundle).
#[must_use]
pub fn helper_beside_me(helper: &std::path::Path) -> bool {
    let dir = |p: &std::path::Path| {
        std::fs::canonicalize(p)
            .ok()
            .and_then(|c| c.parent().map(std::path::Path::to_path_buf))
    };
    match (
        std::env::current_exe().ok().as_deref().and_then(dir),
        dir(helper),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The full SHA-256 of a file (hex).
#[must_use]
pub fn file_sha256(path: &std::path::Path) -> Option<String> {
    use sha2::{Digest as _, Sha256};
    let mut f = std::fs::File::open(path).ok()?;
    let mut d = Sha256::new();
    std::io::copy(&mut f, &mut d).ok()?;
    Some(hex::encode(d.finalize()))
}

/// The helper file to pin with an unsigned app: the one next to this service.
#[must_use]
pub fn helper_to_pin() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let helper = exe.parent()?.join("cortex-llm");
    helper.is_file().then(|| file_sha256(&helper)).flatten()
}

/// `unsigned` or `team`: what this service was built as (the one rule of [`cortex_sys::team`]).
#[must_use]
pub fn build() -> &'static str {
    if crate::caller::app_requirement().is_some() {
        "team"
    } else {
        "unsigned"
    }
}

/// The process at the other end of a nonce request's connection, as the socket guard read it
/// ([`peer_id`]).
#[derive(Debug, Clone)]
pub struct PeerEnd(pub String);

/// The app's fresh key and the two ends of the nonce request's connection, for this service's
/// proof of its own key (D-117).
#[derive(Debug, Clone, Copy)]
pub struct Hello<'a> {
    /// This service's own key ([`service_key::get`]).
    pub key: &'a cortex_sys::seal::ServiceKey,
    /// This service ([`service_id`]).
    pub me: &'a str,
    /// The process at the other end of the nonce request's connection ([`peer_id`]).
    pub peer: &'a str,
    /// The app's fresh X25519 key (32 bytes).
    pub eph: &'a [u8],
}

/// The answer to `POST /api/app/nonce`: a nonce, whether this image is the one the person trusted
/// (when not, the app asks for the password instead of reading its key), and the record folder
/// this service serves (the app talks only to the service of its own record, D-113). With the app's
/// `hello`: this service's signed offer of its key for a sealed request (D-117); the keys stay with
/// the nonce.
#[must_use]
pub fn nonce_answer(
    caller: &Caller,
    pin: Option<&Pin>,
    nonces: &Nonces,
    sealed: bool,
    now: i64,
    home: &std::path::Path,
    hello: Option<Hello<'_>>,
) -> Option<serde_json::Value> {
    let img = caller.app_image.as_ref()?;
    let (nonce, exp) = nonces.issue(now);
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let home = home.to_string_lossy();
    let mut out = json!({
        "nonce": nonce,
        "expires_at": exp,
        "trusted": pin.is_some_and(|p| p.admits(img)),
        "build": build(),
        "sealed": sealed,
        "home": home,
    });
    if let Some(h) = hello {
        let ends = cortex_sys::app_proof::Ends {
            service: h.me,
            app: h.peer,
        };
        if let Some((offer, keys)) = cortex_sys::seal::offer(h.key, &nonce, ends, &home, h.eph) {
            nonces.attach(&nonce, keys);
            out["offer"] = offer.to_json();
        }
    }
    Some(out)
}

pub mod service_key {
    //! This service's own key (D-117): a P-256 key only the genuine service's code can use. The app
    //! pins its public half at the first trust and sends nothing to a service that cannot sign with
    //! it ([`cortex_sys::seal`]).
    //!
    //! * **Signed build:** a generic password in the data-protection keychain, in the service's own
    //!   access group `<TEAMID>.app.cortex.service` — only code the team signed with that group can
    //!   read it (`scripts/release.sh` adds the entitlement). Not provable without the signature.
    //! * **Unsigned build:** a login-keychain item made by `cortex` with
    //!   `SecKeychainAddGenericPassword`, so its access list trusts only this `cortex` by its code
    //!   hash; read with the keychain's prompts off. An item this build cannot read in silence is
    //!   replaced by a new key — the app then refuses it until the person trusts again.
    //! * **Debug builds and tests:** a file `service-dev.key` (mode 600) in the record folder.
    //! * **Windows:** none in this version (the pipe's server is not checked, docs/SECURITY.md).
    //!
    //! No key that cannot be kept is used (fail closed: no key, no offer, the app sends nothing).
    #![cfg_attr(not(target_os = "macos"), allow(dead_code))]
    use cortex_sys::seal::ServiceKey;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, OnceLock, PoisonError};

    /// The debug builds' stand-in of the keychain item, in the record folder.
    pub const DEV_FILE: &str = "service-dev.key";

    /// Where the key's PKCS#8 bytes are kept.
    pub trait Store {
        /// The stored key, read without any prompt.
        fn read(&self) -> Option<Vec<u8>>;
        /// Remove whatever is stored and keep `pk8` instead; false when it could not be kept.
        fn replace(&self, pk8: &[u8]) -> bool;
    }

    /// The key in `store`, or a new one kept there. `None` when no key can be kept.
    pub fn load(store: &dyn Store) -> Option<ServiceKey> {
        if let Some(k) = store
            .read()
            .map(zeroize::Zeroizing::new)
            .and_then(|b| ServiceKey::from_pkcs8(&b))
        {
            return Some(k);
        }
        let (k, pk8) = ServiceKey::generate()?;
        store.replace(&pk8).then_some(k)
    }

    type Keys = HashMap<PathBuf, Arc<ServiceKey>>;

    fn cache() -> &'static Mutex<Keys> {
        static K: OnceLock<Mutex<Keys>> = OnceLock::new();
        K.get_or_init(|| Mutex::new(HashMap::new()))
    }

    /// The key of the service of the record in `home` (read once per process).
    #[must_use]
    pub fn get(home: &Path) -> Option<Arc<ServiceKey>> {
        let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
        if let Some(k) = cache()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&home)
        {
            return Some(k.clone());
        }
        let k = Arc::new(load(&*store_for(&home)?)?);
        cache()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(home, k.clone());
        Some(k)
    }

    #[cfg_attr(
        target_os = "macos",
        allow(clippy::unnecessary_wraps, reason = "no store on Windows")
    )]
    fn store_for(home: &Path) -> Option<Box<dyn Store>> {
        #[cfg(target_os = "macos")]
        {
            if cfg!(debug_assertions) {
                return Some(Box::new(DevFile(home.join(DEV_FILE))));
            }
            let account = home.to_string_lossy().into_owned();
            Some(match cortex_sys::team::ID {
                Some(team) => Box::new(mac::GroupItem {
                    account,
                    group: format!("{team}.app.cortex.service"),
                }),
                None => Box::new(mac::LoginItem { account }),
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = home;
            None
        }
    }

    /// Debug builds: a private file.
    pub struct DevFile(pub PathBuf);

    impl Store for DevFile {
        fn read(&self) -> Option<Vec<u8>> {
            std::fs::read(&self.0).ok()
        }
        fn replace(&self, pk8: &[u8]) -> bool {
            let tmp = self.0.with_extension("tmp");
            let _ = std::fs::remove_file(&tmp);
            std::fs::write(&tmp, pk8).is_ok()
                && cortex_sys::rights::private_file(&tmp).is_ok()
                && std::fs::rename(&tmp, &self.0).is_ok()
        }
    }

    #[cfg(target_os = "macos")]
    mod mac {
        use super::Store;
        use cortex_sys::seal::KEY_ITEM;

        /// Unsigned build: an item of the login keychain made by this `cortex` (its access list
        /// trusts only this code).
        pub struct LoginItem {
            pub account: String,
        }

        impl Store for LoginItem {
            fn read(&self) -> Option<Vec<u8>> {
                use security_framework::os::macos::keychain::SecKeychain;
                use security_framework::os::macos::passwords::find_generic_password;
                // never a prompt: an item this build cannot read in silence is not ours
                let _quiet = SecKeychain::disable_user_interaction().ok()?;
                let (pw, _) = find_generic_password(None, KEY_ITEM, &self.account).ok()?;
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
                    if delete_generic_password(KEY_ITEM, &self.account).is_err() {
                        break;
                    }
                }
                kc.add_generic_password(KEY_ITEM, &self.account, pk8)
                    .is_ok()
            }
        }

        /// Signed build: an item of the data-protection keychain in the service's own group.
        pub struct GroupItem {
            pub account: String,
            pub group: String,
        }

        impl GroupItem {
            fn options(&self) -> security_framework::passwords::PasswordOptions {
                let mut o = security_framework::passwords::PasswordOptions::new_generic_password(
                    KEY_ITEM,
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
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;
    use crate::caller::Class;
    use ring::signature::KeyPair as _;

    fn key() -> ring::signature::EcdsaKeyPair {
        let rng = ring::rand::SystemRandom::new();
        let pk8 = ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &rng,
        )
        .unwrap();
        ring::signature::EcdsaKeyPair::from_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            pk8.as_ref(),
            &rng,
        )
        .unwrap()
    }

    const ME: &str = "4242.1700000000.5";
    const APP: &str = "777.1700000000.9";
    const REQ: Request<'static> = Request {
        method: "GET",
        target: "/api/app/token",
        body: b"",
    };

    fn sign_for(
        k: &ring::signature::EcdsaKeyPair,
        nonce: &str,
        service: &str,
        req: &Request<'_>,
    ) -> String {
        let sig = k
            .sign(
                &ring::rand::SystemRandom::new(),
                message(nonce, service, APP, req).as_bytes(),
            )
            .unwrap();
        format!("{nonce}.{}", hex::encode(sig.as_ref()))
    }

    fn sign(k: &ring::signature::EcdsaKeyPair, nonce: &str) -> String {
        sign_for(k, nonce, ME, &REQ)
    }

    /// What the socket guard does: the request's seal takes its nonce, then the proof is checked.
    fn take_seal<'a>(n: &Nonces, proof: Option<&'a str>, now: i64) -> Option<&'a str> {
        let nonce = proof?.split_once('.')?.0;
        n.take(nonce, now).map(|_| nonce)
    }

    fn upgrade(caller: &mut Caller, pin: Option<&Pin>, proof: Option<&str>, n: &Nonces, now: i64) {
        let c = Check {
            pin,
            me: Some(ME),
            peer: Some(APP),
            sealed: take_seal(n, proof, now),
        };
        super::upgrade(&c, caller, proof, &REQ);
    }

    fn image(kind: AppKind, cdhash: &str) -> Caller {
        Caller {
            app_image: Some(AppImage {
                kind,
                cdhash: cdhash.into(),
            }),
            ..Caller::of(Class::Unknown)
        }
    }

    #[test]
    fn only_the_pinned_key_on_the_pinned_code_makes_the_app() {
        let n = Nonces::default();
        let k = key();
        let other = key();
        let pin = Pin {
            key: k.public_key().as_ref().to_vec(),
            code: Some("aa".into()),
        };
        // the image alone is not the app
        let mut c = image(AppKind::AdHoc, "aa");
        upgrade(&mut c, Some(&pin), None, &n, 0);
        assert_eq!(c.class, Class::Unknown);
        // a proof by the pinned key on the pinned code: the app
        let (nonce, _) = n.issue(0);
        upgrade(&mut c, Some(&pin), Some(&sign(&k, &nonce)), &n, 1);
        assert_eq!(c.class, Class::App);
        // the nonce is gone: the same proof again is nothing
        let mut c = image(AppKind::AdHoc, "aa");
        upgrade(&mut c, Some(&pin), Some(&sign(&k, &nonce)), &n, 2);
        assert_eq!(c.class, Class::Unknown);
        // another key (an agent's): not the app, and its nonce is used up
        let (nonce, _) = n.issue(3);
        upgrade(&mut c, Some(&pin), Some(&sign(&other, &nonce)), &n, 4);
        assert_eq!(c.class, Class::Unknown);
        assert!(n.take(&nonce, 5).is_none());
        // the right key, but another build of the unsigned app (an update, a changed copy)
        let mut c = image(AppKind::AdHoc, "bb");
        let (nonce, _) = n.issue(6);
        upgrade(&mut c, Some(&pin), Some(&sign(&k, &nonce)), &n, 7);
        assert_eq!(c.class, Class::Unknown);
        // a team build trusts its team's key on any build of the app
        let mut c = image(AppKind::Team, "cc");
        let (nonce, _) = n.issue(8);
        upgrade(&mut c, Some(&pin), Some(&sign(&k, &nonce)), &n, 9);
        assert_eq!(c.class, Class::App);
        // nothing pinned: nothing is the app
        let mut c = image(AppKind::AdHoc, "aa");
        let (nonce, _) = n.issue(10);
        upgrade(&mut c, None, Some(&sign(&k, &nonce)), &n, 11);
        assert_eq!(c.class, Class::Unknown);
        // a process that is not the app's image cannot use a proof at all
        let mut c = Caller::of(Class::Unknown);
        let (nonce, _) = n.issue(12);
        upgrade(&mut c, Some(&pin), Some(&sign(&k, &nonce)), &n, 13);
        assert_eq!(c.class, Class::Unknown);
        // a terminal or an agent stays what it is
        let mut c = Caller {
            app_image: Some(AppImage {
                kind: AppKind::AdHoc,
                cdhash: "aa".into(),
            }),
            ..Caller::of(Class::Agent("codex".into()))
        };
        let (nonce, _) = n.issue(14);
        upgrade(&mut c, Some(&pin), Some(&sign(&k, &nonce)), &n, 15);
        assert_eq!(c.class, Class::Agent("codex".into()));
    }

    /// D-113: a proof names one request on one service. A nonce relayed through a program on the
    /// socket's path comes back signed for that program's process: refused here.
    #[test]
    fn a_proof_holds_only_for_its_request_and_this_service() {
        let n = Nonces::default();
        let k = key();
        let pin = Pin {
            key: k.public_key().as_ref().to_vec(),
            code: Some("aa".into()),
        };
        let img = AppImage {
            kind: AppKind::AdHoc,
            cdhash: "aa".into(),
        };
        let body = br#"{"public_key":"04ab"}"#;
        let la = Request {
            method: "POST",
            target: "/api/la/key",
            body,
        };
        // the guard takes the nonce with the request's seal; the proof must be of that nonce
        fn check<'a>(
            pin: &'a Pin,
            n: &Nonces,
            me: Option<&'a str>,
            nonce: &'a str,
            now: i64,
        ) -> Check<'a> {
            Check {
                pin: Some(pin),
                me,
                peer: Some(APP),
                sealed: n.take(nonce, now).map(|_| nonce),
            }
        }
        // the request it was made for, on this service: holds
        let (nonce, _) = n.issue(0);
        assert!(proven(
            &check(&pin, &n, Some(ME), &nonce, 1),
            &img,
            &sign_for(&k, &nonce, ME, &la),
            &la
        ));
        // D-117: the same proof on a request without a seal, or sealed with another exchange: no
        let (nonce, _) = n.issue(1);
        let (other, _) = n.issue(1);
        let p = sign_for(&k, &nonce, ME, &la);
        let unsealed = Check {
            sealed: None,
            ..check(&pin, &n, Some(ME), "none", 1)
        };
        assert!(!proven(&unsealed, &img, &p, &la), "a proof without a seal");
        assert!(
            !proven(&check(&pin, &n, Some(ME), &other, 1), &img, &p, &la),
            "a proof of another exchange"
        );
        // signed for another service (the relaying program's process): refused
        for other in [
            "4243.1700000000.5",
            "4242.1700000001.5",
            "4242.1700000000.6",
            "",
        ] {
            let (nonce, _) = n.issue(2);
            let p = sign_for(&k, &nonce, other, &la);
            assert!(
                !proven(&check(&pin, &n, Some(ME), &nonce, 3), &img, &p, &la),
                "{other}"
            );
        }
        // signed for another request: refused for this one
        for (m, t, b) in [
            ("GET", "/api/la/key", &body[..]),
            ("POST", "/api/app/token", &body[..]),
            ("POST", "/api/la/key?x=1", &body[..]),
            ("POST", "/api/la/key", br#"{"public_key":"04ac"}"#),
            ("POST", "/api/la/key", b""),
        ] {
            let (nonce, _) = n.issue(4);
            let made_for = Request {
                method: m,
                target: t,
                body: b,
            };
            let p = sign_for(&k, &nonce, ME, &made_for);
            assert!(
                !proven(&check(&pin, &n, Some(ME), &nonce, 5), &img, &p, &la),
                "{m} {t}"
            );
        }
        // the request came on a connection of another process than the app that signed (a relay
        // that holds its own connection to this service): refused; and unknown: refused
        for peer in [Some("778.1700000000.9"), Some("777.1700000000.8"), None] {
            let (nonce, _) = n.issue(6);
            let c = Check {
                peer,
                ..check(&pin, &n, Some(ME), &nonce, 7)
            };
            assert!(
                !proven(&c, &img, &sign_for(&k, &nonce, ME, &la), &la),
                "{peer:?}"
            );
        }
        // this service does not know who it is: nothing holds (fail closed)
        let (nonce, _) = n.issue(6);
        assert!(!proven(
            &check(&pin, &n, None, &nonce, 7),
            &img,
            &sign_for(&k, &nonce, ME, &la),
            &la
        ));
        // the service's own identity is a process id and a start time
        let me = service_id().unwrap();
        assert!(me.starts_with(&format!("{}.", std::process::id())), "{me}");
        assert_eq!(me.split('.').count(), 3);
    }

    /// D-117: with the app's fresh key the nonce answer carries this service's signed offer, and
    /// the keys of that exchange wait with the nonce (taken once, with the sealed request).
    #[test]
    fn the_nonce_answer_offers_this_services_key_for_the_apps_hello() {
        let n = Nonces::default();
        let (key, _) = cortex_sys::seal::ServiceKey::generate().unwrap();
        let hello = cortex_sys::seal::Hello::new().unwrap();
        let home = std::env::temp_dir();
        let eph = hello.public().to_vec();
        let a = nonce_answer(
            &image(AppKind::AdHoc, "aa"),
            None,
            &n,
            false,
            0,
            &home,
            Some(Hello {
                key: &key,
                me: ME,
                peer: APP,
                eph: &eph,
            }),
        )
        .unwrap();
        let offer = cortex_sys::seal::Offer::from_json(&a["offer"]).unwrap();
        assert_eq!(offer.key, key.public());
        let nonce = a["nonce"].as_str().unwrap();
        let ends = cortex_sys::app_proof::Ends {
            service: ME,
            app: APP,
        };
        let app_keys = cortex_sys::seal::accept(
            hello,
            &offer,
            nonce,
            ends,
            a["home"].as_str().unwrap(),
            Some(&key.public()),
        )
        .unwrap();
        let aad = cortex_sys::seal::request_aad(nonce, ends, "GET", "/api/app/token");
        let sealed = app_keys.seal_request(&aad, b"").unwrap();
        let kept = n.take(nonce, 1).unwrap().keys.unwrap();
        assert_eq!(kept.open_request(&aad, &sealed).unwrap(), b"");
        assert!(n.take(nonce, 2).is_none(), "once");
        // a hello that is no X25519 key: the nonce, but no offer
        let b = nonce_answer(
            &image(AppKind::AdHoc, "aa"),
            None,
            &n,
            false,
            0,
            &home,
            Some(Hello {
                key: &key,
                me: ME,
                peer: APP,
                eph: b"short",
            }),
        )
        .unwrap();
        assert!(b.get("offer").is_none());
    }

    /// D-117: the service's key comes from its store; one it cannot read is replaced by a new one,
    /// and a key that cannot be kept is not used at all (no key, no offer: the app sends nothing).
    #[test]
    fn the_service_key_is_kept_or_not_used() {
        use service_key::{load, Store};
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
        let m = Mem(Mutex::new(None), false);
        let first = load(&m).unwrap().public();
        assert_eq!(
            load(&m).unwrap().public(),
            first,
            "the same key every start"
        );
        *m.0.lock().unwrap() = Some(b"someone else's bytes".to_vec());
        assert_ne!(load(&m).unwrap().public(), first, "replaced, never used");
        let full = Mem(Mutex::new(None), true);
        assert!(load(&full).is_none(), "not kept: not used");
        // a debug build keeps it in a private file of the record
        let t = std::env::temp_dir().join(format!("cxsk{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        let f = service_key::DevFile(t.join(service_key::DEV_FILE));
        let k = load(&f).unwrap().public();
        assert_eq!(load(&f).unwrap().public(), k);
        // owner-only: a Unix mode here; Windows guards it with the folder's access list (D-104)
        #[cfg(unix)]
        assert_eq!(
            cortex_sys::rights::mode(&t.join(service_key::DEV_FILE)).unwrap(),
            0o600
        );
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn nonces_expire_and_are_bounded() {
        let n = Nonces::default();
        let (a, exp) = n.issue(0);
        assert_eq!(exp, LIFE_MS);
        assert!(n.take(&a, LIFE_MS + 1).is_none(), "expired");
        let first = n.issue(100).0;
        for i in 0..OPEN {
            n.issue(101 + i64::try_from(i).unwrap());
        }
        assert!(n.take(&first, 200).is_none(), "pushed out");
        assert_eq!(n.open.lock().unwrap().len(), OPEN);
    }

    #[test]
    fn the_nonce_answer_says_whether_this_image_is_trusted() {
        let n = Nonces::default();
        let pin = Pin {
            key: vec![4; 65],
            code: Some("aa".into()),
        };
        let home = std::env::temp_dir();
        let a = nonce_answer(
            &image(AppKind::AdHoc, "aa"),
            Some(&pin),
            &n,
            false,
            0,
            &home,
            None,
        )
        .unwrap();
        assert_eq!(a["trusted"], true);
        assert!(a.get("offer").is_none(), "no hello, no offer");
        assert_eq!(
            a["home"].as_str(),
            std::fs::canonicalize(&home).unwrap().to_str()
        );
        let b = nonce_answer(
            &image(AppKind::AdHoc, "bb"),
            Some(&pin),
            &n,
            false,
            0,
            &home,
            None,
        )
        .unwrap();
        assert_eq!(b["trusted"], false);
        assert!(nonce_answer(
            &Caller::of(Class::Unknown),
            Some(&pin),
            &n,
            false,
            0,
            &home,
            None
        )
        .is_none());
    }
}
