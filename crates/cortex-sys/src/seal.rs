//! The service's own key and the sealed requests of the app (D-117, docs/SECURITY.md item 10).
//!
//! The kernel names the last process that used a listening socket as the server of a new
//! connection, so a program of the same user can pass the app's check of who answers by timing
//! (D-113). Proofs stay safe — they name both ends — but everything the app sends without one
//! would reach such a program: the record's password above all. So no request of the app goes out
//! in the clear any more:
//!
//! 1. The app asks a nonce and sends a fresh X25519 key of its own ([`Hello`]).
//! 2. The service answers with a fresh X25519 key and **signs the exchange with its own P-256
//!    key** ([`offer`]): the nonce, both ends of the connection as it sees them, the record folder,
//!    both fresh keys and its own public key. Only the genuine service can make that signature: its
//!    key lives where only its code reaches it (a keychain item of the service, `cortex`).
//! 3. The app checks the signature against the key it pinned at the first trust, and the ends
//!    against what its own end of the socket says ([`accept`]). Only then does it send anything.
//! 4. Request and answer are sealed with ChaCha20-Poly1305 under keys made from the two fresh keys
//!    ([`Keys`]), bound to the nonce, both ends, the method and the target. A relay learns nothing
//!    from them and cannot reuse them on a connection of its own.
//!
//! Each [`Keys`] seals exactly one request and one answer, so the AEAD nonce can be fixed.

use crate::app_proof::Ends;
use ring::{aead, agreement, hkdf, rand, signature};
use sha2::{Digest as _, Sha256};

/// The first line of every signed or sealed message (the version of this protocol).
pub const DOMAIN: &str = "cortex-service-seal-v1";
/// The request header of a sealed request: the nonce of its exchange.
pub const HEADER: &str = "x-cortex-seal";
/// The answer header that says the body is sealed.
pub const SEALED: &str = "x-cortex-sealed";
/// The keychain item's service name of the service's key (account: the record folder).
pub const KEY_ITEM: &str = "CORTEX service key";

/// Why an offer of the service was not taken. Nothing is sent after any of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The answer has no offer, or a malformed one.
    NoOffer,
    /// The service's key is not the one this app pinned.
    OtherKey,
    /// The signature does not hold for this exchange (another process signed it, another nonce,
    /// another record, or not the key's owner at all).
    BadSignature,
    /// The key agreement failed.
    Agreement,
}

impl Refusal {
    /// One line for the app's log.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NoOffer => "the service did not prove its key",
            Self::OtherKey => "the service's key is not the one this app trusted",
            Self::BadSignature => {
                "the service's proof of its key does not hold for this connection"
            }
            Self::Agreement => "the key agreement with the service failed",
        }
    }
}

/// The app's half of one exchange: a fresh X25519 key, used once.
pub struct Hello {
    private: agreement::EphemeralPrivateKey,
    public: Vec<u8>,
}

impl Hello {
    /// A fresh key (`None` only when the system's random source fails).
    #[must_use]
    pub fn new() -> Option<Self> {
        let private = agreement::EphemeralPrivateKey::generate(
            &agreement::X25519,
            &rand::SystemRandom::new(),
        )
        .ok()?;
        let public = private.compute_public_key().ok()?.as_ref().to_vec();
        Some(Self { private, public })
    }
    /// The public half (32 bytes), sent with the nonce request.
    #[must_use]
    pub fn public(&self) -> &[u8] {
        &self.public
    }
}

/// What the service hands out with a nonce: its public key, its fresh key and its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The service's own public key (uncompressed P-256 point, 65 bytes).
    pub key: Vec<u8>,
    /// The service's fresh X25519 key (32 bytes).
    pub eph: Vec<u8>,
    /// ECDSA P-256 / SHA-256 (X9.62 DER) over [`transcript`].
    pub sig: Vec<u8>,
}

impl Offer {
    /// As JSON (hex), for the nonce answer.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "key": hex::encode(&self.key),
            "eph": hex::encode(&self.eph),
            "sig": hex::encode(&self.sig),
        })
    }
    /// From the nonce answer's `offer`.
    #[must_use]
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let get = |k: &str| v[k].as_str().and_then(|s| hex::decode(s).ok());
        let o = Self {
            key: get("key")?,
            eph: get("eph")?,
            sig: get("sig")?,
        };
        (o.key.len() == 65 && o.key[0] == 4 && o.eph.len() == 32 && !o.sig.is_empty()).then_some(o)
    }
}

/// What the service signs for one exchange.
#[must_use]
pub fn transcript(
    nonce: &str,
    ends: Ends<'_>,
    home: &str,
    app_eph: &[u8],
    service_eph: &[u8],
    service_key: &[u8],
) -> Vec<u8> {
    format!(
        "{DOMAIN}\nexchange\n{nonce}\n{}\n{}\n{home}\n{}\n{}\n{}",
        ends.service,
        ends.app,
        hex::encode(app_eph),
        hex::encode(service_eph),
        hex::encode(service_key)
    )
    .into_bytes()
}

/// The additional data of a sealed request: it is good only for this request on this connection.
#[must_use]
pub fn request_aad(nonce: &str, ends: Ends<'_>, method: &str, target: &str) -> Vec<u8> {
    format!(
        "{DOMAIN}\nrequest\n{nonce}\n{}\n{}\n{method}\n{target}",
        ends.service, ends.app
    )
    .into_bytes()
}

/// The additional data of a sealed answer (the status is bound too).
#[must_use]
pub fn answer_aad(nonce: &str, ends: Ends<'_>, method: &str, target: &str, status: u16) -> Vec<u8> {
    format!(
        "{DOMAIN}\nanswer\n{nonce}\n{}\n{}\n{method}\n{target}\n{status}",
        ends.service, ends.app
    )
    .into_bytes()
}

/// The two one-time keys of one exchange: one for the request, one for the answer.
pub struct Keys {
    request: zeroize::Zeroizing<[u8; 32]>,
    answer: zeroize::Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(..)")
    }
}

fn derive(shared: &[u8], transcript: &[u8]) -> Option<Keys> {
    let salt = Sha256::digest(transcript);
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(shared);
    let mut request = zeroize::Zeroizing::new([0u8; 32]);
    let mut answer = zeroize::Zeroizing::new([0u8; 32]);
    prk.expand(&[b"cortex-seal request"], hkdf::HKDF_SHA256)
        .ok()?
        .fill(&mut *request)
        .ok()?;
    prk.expand(&[b"cortex-seal answer"], hkdf::HKDF_SHA256)
        .ok()?
        .fill(&mut *answer)
        .ok()?;
    Some(Keys { request, answer })
}

fn aead_key(k: &[u8; 32]) -> Option<aead::LessSafeKey> {
    aead::UnboundKey::new(&aead::CHACHA20_POLY1305, k)
        .ok()
        .map(aead::LessSafeKey::new)
}

fn seal_with(k: &[u8; 32], aad: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    let mut out = plain.to_vec();
    // one message per key: a fixed nonce is safe
    aead_key(k)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key([0u8; 12]),
            aead::Aad::from(aad),
            &mut out,
        )
        .ok()?;
    Some(out)
}

fn open_with(k: &[u8; 32], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let mut buf = sealed.to_vec();
    let n = aead_key(k)?
        .open_in_place(
            aead::Nonce::assume_unique_for_key([0u8; 12]),
            aead::Aad::from(aad),
            &mut buf,
        )
        .ok()?
        .len();
    buf.truncate(n);
    Some(buf)
}

impl Keys {
    /// The app seals its request.
    #[must_use]
    pub fn seal_request(&self, aad: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
        seal_with(&self.request, aad, plain)
    }
    /// The service opens the request (`None`: not sealed by the other end of this exchange, or for
    /// another request or connection).
    #[must_use]
    pub fn open_request(&self, aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        open_with(&self.request, aad, sealed)
    }
    /// The service seals its answer.
    #[must_use]
    pub fn seal_answer(&self, aad: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
        seal_with(&self.answer, aad, plain)
    }
    /// The app opens the answer.
    #[must_use]
    pub fn open_answer(&self, aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        open_with(&self.answer, aad, sealed)
    }
}

/// The service's own key: a P-256 key whose PKCS#8 lives where only the service's code reaches it.
pub struct ServiceKey(signature::EcdsaKeyPair);

impl std::fmt::Debug for ServiceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ServiceKey({})", hex::encode(self.public()))
    }
}

impl ServiceKey {
    /// From its PKCS#8 bytes.
    #[must_use]
    pub fn from_pkcs8(pk8: &[u8]) -> Option<Self> {
        signature::EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            pk8,
            &rand::SystemRandom::new(),
        )
        .ok()
        .map(Self)
    }
    /// A new key and its PKCS#8 bytes.
    #[must_use]
    pub fn generate() -> Option<(Self, zeroize::Zeroizing<Vec<u8>>)> {
        let pk8 = signature::EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &rand::SystemRandom::new(),
        )
        .ok()?;
        let bytes = zeroize::Zeroizing::new(pk8.as_ref().to_vec());
        Some((Self::from_pkcs8(&bytes)?, bytes))
    }
    /// The public half (uncompressed P-256 point, 65 bytes).
    #[must_use]
    pub fn public(&self) -> Vec<u8> {
        use signature::KeyPair as _;
        self.0.public_key().as_ref().to_vec()
    }
}

/// The service's answer to `app_eph` for `nonce`: the offer to put in the nonce answer and the keys
/// to keep with the nonce. `ends` are as the service sees them (itself, the process at its end of
/// the nonce request's connection); `home` is the record folder it serves.
#[must_use]
pub fn offer(
    key: &ServiceKey,
    nonce: &str,
    ends: Ends<'_>,
    home: &str,
    app_eph: &[u8],
) -> Option<(Offer, Keys)> {
    if app_eph.len() != 32 {
        return None;
    }
    let rng = rand::SystemRandom::new();
    let mine = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &rng).ok()?;
    let eph = mine.compute_public_key().ok()?.as_ref().to_vec();
    let public = key.public();
    let t = transcript(nonce, ends, home, app_eph, &eph, &public);
    let keys = agreement::agree_ephemeral(
        mine,
        &agreement::UnparsedPublicKey::new(&agreement::X25519, app_eph),
        |shared| derive(shared, &t),
    )
    .ok()??;
    let sig = key.0.sign(&rng, &t).ok()?.as_ref().to_vec();
    Some((
        Offer {
            key: public,
            eph,
            sig,
        },
        keys,
    ))
}

/// The app checks the service's offer for its `hello`: the key must be `pinned` (when the app has
/// pinned one) and the signature must hold for this nonce, these ends — as the app's own end of the
/// socket sees them — and this record. The keys of the exchange, or why not.
pub fn accept(
    hello: Hello,
    offer: &Offer,
    nonce: &str,
    ends: Ends<'_>,
    home: &str,
    pinned: Option<&[u8]>,
) -> Result<Keys, Refusal> {
    if pinned.is_some_and(|p| p != offer.key.as_slice()) {
        return Err(Refusal::OtherKey);
    }
    let t = transcript(nonce, ends, home, &hello.public, &offer.eph, &offer.key);
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, &offer.key)
        .verify(&t, &offer.sig)
        .map_err(|_| Refusal::BadSignature)?;
    agreement::agree_ephemeral(
        hello.private,
        &agreement::UnparsedPublicKey::new(&agreement::X25519, &offer.eph),
        |shared| derive(shared, &t),
    )
    .ok()
    .flatten()
    .ok_or(Refusal::Agreement)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    const S: &str = "4242.1700000000.5";
    const A: &str = "777.1700000000.9";
    const HOME: &str = "/tmp/invented-record";

    fn ends<'a>(service: &'a str, app: &'a str) -> Ends<'a> {
        Ends { service, app }
    }

    /// One honest exchange: both sides get the same keys; the request and the answer go through.
    #[test]
    fn an_exchange_seals_one_request_and_its_answer() {
        let (key, _) = ServiceKey::generate().unwrap();
        let hello = Hello::new().unwrap();
        let (offer, service_keys) = offer(&key, "n1", ends(S, A), HOME, hello.public()).unwrap();
        // the offer survives the nonce answer's JSON
        assert_eq!(Offer::from_json(&offer.to_json()), Some(offer.clone()));
        let app_keys = accept(hello, &offer, "n1", ends(S, A), HOME, Some(&key.public())).unwrap();
        let aad = request_aad("n1", ends(S, A), "POST", "/api/app/trust");
        let body = br#"{"password":"invented-pass-1"}"#;
        let sealed = app_keys.seal_request(&aad, body).unwrap();
        assert!(
            !sealed.windows(14).any(|w| w == b"invented-pass-"),
            "nothing of the password in the sealed bytes"
        );
        assert_eq!(service_keys.open_request(&aad, &sealed).unwrap(), body);
        let aad2 = answer_aad("n1", ends(S, A), "POST", "/api/app/trust", 200);
        let ans = service_keys
            .seal_answer(&aad2, br#"{"recovery_key":"x"}"#)
            .unwrap();
        assert_eq!(
            app_keys.open_answer(&aad2, &ans).unwrap(),
            br#"{"recovery_key":"x"}"#
        );
        // the answer key is not the request key: a request cannot be replayed as an answer
        assert!(app_keys.open_answer(&aad, &sealed).is_none());
        // another status, another request, another connection: the answer does not open
        for other in [
            answer_aad("n1", ends(S, A), "POST", "/api/app/trust", 401),
            answer_aad("n1", ends(S, A), "POST", "/api/lock", 200),
            answer_aad(
                "n1",
                ends(S, "778.1700000000.9"),
                "POST",
                "/api/app/trust",
                200,
            ),
        ] {
            assert!(app_keys.open_answer(&other, &ans).is_none());
        }
        // the sealed request, sent by a relay on a connection of its own (other app end), on
        // another route, or changed by one bit: refused
        for other in [
            request_aad("n1", ends(S, "778.1700000000.9"), "POST", "/api/app/trust"),
            request_aad("n1", ends("4243.1700000000.5", A), "POST", "/api/app/trust"),
            request_aad("n2", ends(S, A), "POST", "/api/app/trust"),
            request_aad("n1", ends(S, A), "POST", "/api/la/key"),
            request_aad("n1", ends(S, A), "GET", "/api/app/trust"),
        ] {
            assert!(service_keys.open_request(&other, &sealed).is_none());
        }
        let mut flipped = sealed.clone();
        flipped[0] ^= 1;
        assert!(service_keys.open_request(&aad, &flipped).is_none());
    }

    /// The app sends nothing unless the service proves the key the app pinned, for this exchange.
    #[test]
    fn only_the_pinned_key_signing_this_exchange_is_taken() {
        let (key, _) = ServiceKey::generate().unwrap();
        let (other, _) = ServiceKey::generate().unwrap();
        let pinned = key.public();
        // a changed service key (another program's own key, or a new one): refused at once
        let hello = Hello::new().unwrap();
        let (o, _) = offer(&other, "n1", ends(S, A), HOME, hello.public()).unwrap();
        assert_eq!(
            accept(hello, &o, "n1", ends(S, A), HOME, Some(&pinned)).unwrap_err(),
            Refusal::OtherKey
        );
        // the pinned key's bytes with another key's signature: refused
        let hello = Hello::new().unwrap();
        let (mut o, _) = offer(&other, "n1", ends(S, A), HOME, hello.public()).unwrap();
        o.key.clone_from(&pinned);
        assert_eq!(
            accept(hello, &o, "n1", ends(S, A), HOME, Some(&pinned)).unwrap_err(),
            Refusal::BadSignature
        );
        // the genuine service's signature relayed: it names the service's own process and the
        // relay's connection, not what the app's end of the socket saw
        for (n, e, h) in [
            ("n1", ends("4243.1700000000.5", A), HOME),
            ("n1", ends(S, "778.1700000000.9"), HOME),
            ("n2", ends(S, A), HOME),
            ("n1", ends(S, A), "/tmp/another-record"),
        ] {
            let hello = Hello::new().unwrap();
            let (o, _) = offer(&key, n, e, h, hello.public()).unwrap();
            assert_eq!(
                accept(hello, &o, "n1", ends(S, A), HOME, Some(&pinned)).unwrap_err(),
                Refusal::BadSignature,
                "{n} {h}"
            );
        }
        // an offer made for another hello (replayed from an earlier exchange): the signature names
        // that hello
        let old = Hello::new().unwrap();
        let (o, _) = offer(&key, "n1", ends(S, A), HOME, old.public()).unwrap();
        let hello = Hello::new().unwrap();
        assert_eq!(
            accept(hello, &o, "n1", ends(S, A), HOME, Some(&pinned)).unwrap_err(),
            Refusal::BadSignature
        );
        // no pin yet (the first trust): the key is taken on first use, the signature still counts
        let hello = Hello::new().unwrap();
        let (o, _) = offer(&key, "n1", ends(S, A), HOME, hello.public()).unwrap();
        assert!(accept(hello, &o, "n1", ends(S, A), HOME, None).is_ok());
        // malformed offers are no offers
        assert_eq!(Offer::from_json(&serde_json::json!({})), None);
        let mut short = o.to_json();
        short["eph"] = serde_json::json!("abcd");
        assert_eq!(Offer::from_json(&short), None);
        assert!(offer(&key, "n1", ends(S, A), HOME, &[0u8; 31]).is_none());
    }

    /// The service's key survives as PKCS#8 (its keychain item) and keeps its public half.
    #[test]
    fn the_service_key_comes_back_from_its_bytes() {
        let (k, pk8) = ServiceKey::generate().unwrap();
        let again = ServiceKey::from_pkcs8(&pk8).unwrap();
        assert_eq!(k.public(), again.public());
        assert_eq!(k.public().len(), 65);
        assert!(ServiceKey::from_pkcs8(b"not a key").is_none());
    }
}
