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

/// The open nonces of one service.
#[derive(Debug, Default)]
pub struct Nonces {
    open: Mutex<VecDeque<(String, i64)>>,
}

impl Nonces {
    /// A new nonce, valid 30 s.
    pub fn issue(&self, now: i64) -> (String, i64) {
        use rand::RngCore as _;
        let mut b = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut b);
        let nonce = hex::encode(b);
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|(_, exp)| *exp > now);
        if open.len() >= OPEN {
            open.pop_front();
        }
        let exp = now + LIFE_MS;
        open.push_back((nonce.clone(), exp));
        (nonce, exp)
    }

    /// Take `nonce` (once).
    fn take(&self, nonce: &str, now: i64) -> bool {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|(_, exp)| *exp > now);
        match open.iter().position(|(n, _)| n == nonce) {
            Some(i) => {
                open.remove(i);
                true
            }
            None => false,
        }
    }
}

/// What a proof is checked against: the pin, this service's identity, the open nonces, the time.
#[derive(Debug, Clone, Copy)]
pub struct Check<'a> {
    /// What the person pinned.
    pub pin: Option<&'a Pin>,
    /// This service ([`service_id`]).
    pub me: Option<&'a str>,
    /// The process at the other end of this request's connection ([`peer_id`]): the app must
    /// have named itself as that process — a relay's own connection names another one.
    pub peer: Option<&'a str>,
    /// The open nonces.
    pub nonces: &'a Nonces,
    /// Now (ms).
    pub now: i64,
}

/// Is `proof` (the header's value) a valid proof by the pinned key, for an image the pin admits,
/// made for exactly `req` on exactly this service? The nonce is used up whether or not it holds.
pub fn proven(c: &Check<'_>, img: &AppImage, proof: &str, req: &Request<'_>) -> bool {
    let Some((nonce, sig)) = proof.split_once('.') else {
        return false;
    };
    let Ok(sig) = hex::decode(sig) else {
        return false;
    };
    if nonce.is_empty() || !c.nonces.take(nonce, c.now) {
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

/// The answer to `POST /api/app/nonce`: a nonce, whether this image is the one the person trusted
/// (when not, the app asks for the password instead of reading its key), and the record folder
/// this service serves (the app talks only to the service of its own record, D-113).
#[must_use]
pub fn nonce_answer(
    caller: &Caller,
    pin: Option<&Pin>,
    nonces: &Nonces,
    sealed: bool,
    now: i64,
    home: &std::path::Path,
) -> Option<serde_json::Value> {
    let img = caller.app_image.as_ref()?;
    let (nonce, exp) = nonces.issue(now);
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    Some(json!({
        "nonce": nonce,
        "expires_at": exp,
        "trusted": pin.is_some_and(|p| p.admits(img)),
        "build": build(),
        "sealed": sealed,
        "home": home.to_string_lossy(),
    }))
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

    fn upgrade(caller: &mut Caller, pin: Option<&Pin>, proof: Option<&str>, n: &Nonces, now: i64) {
        let c = Check {
            pin,
            me: Some(ME),
            peer: Some(APP),
            nonces: n,
            now,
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
        assert!(!n.take(&nonce, 5));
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
        let check = |me: Option<&'static str>, now| Check {
            pin: Some(&pin),
            me,
            peer: Some(APP),
            nonces: &n,
            now,
        };
        // the request it was made for, on this service: holds
        let (nonce, _) = n.issue(0);
        assert!(proven(
            &check(Some(ME), 1),
            &img,
            &sign_for(&k, &nonce, ME, &la),
            &la
        ));
        // signed for another service (the relaying program's process): refused
        for other in [
            "4243.1700000000.5",
            "4242.1700000001.5",
            "4242.1700000000.6",
            "",
        ] {
            let (nonce, _) = n.issue(2);
            let p = sign_for(&k, &nonce, other, &la);
            assert!(!proven(&check(Some(ME), 3), &img, &p, &la), "{other}");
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
            assert!(!proven(&check(Some(ME), 5), &img, &p, &la), "{m} {t}");
        }
        // the request came on a connection of another process than the app that signed (a relay
        // that holds its own connection to this service): refused; and unknown: refused
        for peer in [Some("778.1700000000.9"), Some("777.1700000000.8"), None] {
            let (nonce, _) = n.issue(6);
            let c = Check {
                peer,
                ..check(Some(ME), 7)
            };
            assert!(
                !proven(&c, &img, &sign_for(&k, &nonce, ME, &la), &la),
                "{peer:?}"
            );
        }
        // this service does not know who it is: nothing holds (fail closed)
        let (nonce, _) = n.issue(6);
        assert!(!proven(
            &check(None, 7),
            &img,
            &sign_for(&k, &nonce, ME, &la),
            &la
        ));
        // the service's own identity is a process id and a start time
        let me = service_id().unwrap();
        assert!(me.starts_with(&format!("{}.", std::process::id())), "{me}");
        assert_eq!(me.split('.').count(), 3);
    }

    #[test]
    fn nonces_expire_and_are_bounded() {
        let n = Nonces::default();
        let (a, exp) = n.issue(0);
        assert_eq!(exp, LIFE_MS);
        assert!(!n.take(&a, LIFE_MS + 1), "expired");
        let first = n.issue(100).0;
        for i in 0..OPEN {
            n.issue(101 + i64::try_from(i).unwrap());
        }
        assert!(!n.take(&first, 200), "pushed out");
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
        )
        .unwrap();
        assert_eq!(a["trusted"], true);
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
        )
        .unwrap();
        assert_eq!(b["trusted"], false);
        assert!(
            nonce_answer(&Caller::of(Class::Unknown), Some(&pin), &n, false, 0, &home).is_none()
        );
    }
}
