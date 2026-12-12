//! The app proves itself per request (D-109, docs/SECURITY.md open item 10).
//!
//! The audit token of a socket peer names the image running **when the service asks**, not the one
//! that connected: a process can connect, hand the connection to a helper and `exec` the genuine
//! CORTEX.app (test `sec23_r27`). So an image that meets the app's code requirement is only an
//! [`AppImage`](crate::caller::AppImage). A request is the app's only when it also carries
//! `x-cortex-app-proof: <nonce>.<signature>`: a one-time value the service handed out
//! (`POST /api/app/nonce`, 30 s, at most 16 open) signed as `cortex-app-proof-v1\n<nonce>` with the
//! app's own key (ECDSA P-256, SHA-256, X9.62 DER). The service keeps only the public half.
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

/// What is signed before the nonce.
pub const DOMAIN: &str = "cortex-app-proof-v1";
/// The request header that carries the proof (the guard removes it after reading it).
pub const HEADER: &str = "x-cortex-app-proof";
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

/// The message the app signs.
#[must_use]
pub fn message(nonce: &str) -> String {
    format!("{DOMAIN}\n{nonce}")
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

/// Is `proof` (the header's value) a valid proof by the pinned key, for an image the pin admits?
/// The nonce is used up whether or not the signature verifies.
pub fn proven(pin: Option<&Pin>, img: &AppImage, proof: &str, nonces: &Nonces, now: i64) -> bool {
    let Some((nonce, sig)) = proof.split_once('.') else {
        return false;
    };
    let Ok(sig) = hex::decode(sig) else {
        return false;
    };
    if nonce.is_empty() || !nonces.take(nonce, now) {
        return false;
    }
    let Some(pin) = pin else {
        return false;
    };
    pin.admits(img)
        && ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_ASN1,
            &pin.key,
        )
        .verify(message(nonce).as_bytes(), &sig)
        .is_ok()
}

/// Make `caller` the app when its image is the app's and `proof` holds (the socket guard).
pub fn upgrade(
    caller: &mut Caller,
    pin: Option<&Pin>,
    proof: Option<&str>,
    nonces: &Nonces,
    now: i64,
) {
    if caller.class != crate::caller::Class::Unknown {
        return;
    }
    let (Some(img), Some(p)) = (caller.app_image.as_ref(), proof) else {
        return;
    };
    if proven(pin, img, p, nonces, now) {
        caller.class = crate::caller::Class::App;
        caller.script = None;
    }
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

/// `unsigned` or `team`: what this service was built as.
#[must_use]
pub fn build() -> &'static str {
    if crate::caller::app_requirement().is_some() {
        "team"
    } else {
        "unsigned"
    }
}

/// The answer to `POST /api/app/nonce`: a nonce, and whether this image is the one the person
/// trusted (when not, the app asks for the password instead of reading its key).
#[must_use]
pub fn nonce_answer(
    caller: &Caller,
    pin: Option<&Pin>,
    nonces: &Nonces,
    sealed: bool,
    now: i64,
) -> Option<serde_json::Value> {
    let img = caller.app_image.as_ref()?;
    let (nonce, exp) = nonces.issue(now);
    Some(json!({
        "nonce": nonce,
        "expires_at": exp,
        "trusted": pin.is_some_and(|p| p.admits(img)),
        "build": build(),
        "sealed": sealed,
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

    fn sign(k: &ring::signature::EcdsaKeyPair, nonce: &str) -> String {
        let sig = k
            .sign(&ring::rand::SystemRandom::new(), message(nonce).as_bytes())
            .unwrap();
        format!("{nonce}.{}", hex::encode(sig.as_ref()))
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
        let a = nonce_answer(&image(AppKind::AdHoc, "aa"), Some(&pin), &n, false, 0).unwrap();
        assert_eq!(a["trusted"], true);
        let b = nonce_answer(&image(AppKind::AdHoc, "bb"), Some(&pin), &n, false, 0).unwrap();
        assert_eq!(b["trusted"], false);
        assert!(nonce_answer(&Caller::of(Class::Unknown), Some(&pin), &n, false, 0).is_none());
    }
}
