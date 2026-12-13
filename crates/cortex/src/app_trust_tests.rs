//! D-109: the app proves itself per request, and the person trusts it with the record's password.
//! A real service on a real socket; the caller's image stands in for CORTEX.app (team-signed or
//! ad-hoc), the app's key is a key made here (the stand-in of the keychain item).
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

use crate::caller::{AppImage, AppKind, Caller, Class};
use crate::sec23_tests::{start, Service};
use ring::signature::KeyPair as _;
use serde_json::{json, Value};
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::time::Duration;

const PASSWORD: &str = "invented-pass-7";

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

fn public(k: &ring::signature::EcdsaKeyPair) -> String {
    hex::encode(k.public_key().as_ref())
}

/// Plain HTTP/1.1 over the socket with any headers: status, head and body text.
fn raw(
    sock: &Path,
    method: &str,
    path: &str,
    payload: &str,
    headers: &[(&str, &str)],
) -> (u16, String, String) {
    let mut s = std::os::unix::net::UnixStream::connect(sock).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        payload.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(payload.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let (h, b) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let body = if h.to_lowercase().contains("transfer-encoding: chunked") {
        String::from_utf8_lossy(&crate::client::decode_chunked_pub(b.as_bytes())).into_owned()
    } else {
        b.to_string()
    };
    (status, h.to_lowercase(), body)
}

/// Plain HTTP/1.1 over the socket with any headers (nothing sealed).
fn req(
    sock: &Path,
    method: &str,
    path: &str,
    body: Option<&Value>,
    headers: &[(&str, &str)],
) -> (u16, Value) {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let (status, _, b) = raw(sock, method, path, &payload, headers);
    (status, serde_json::from_str(&b).unwrap_or(Value::Null))
}

/// Every connection is a process whose image is CORTEX.app (kind, code hash) — not yet the app.
fn image(s: &Service, kind: AppKind, cdhash: &str) {
    s.state.callers().fixed(Caller {
        app_image: Some(AppImage {
            kind,
            cdhash: cdhash.into(),
        }),
        ..Caller::of(Class::Unknown)
    });
}

/// This service, as the app sees it — and the app: the test client is this very process.
fn me() -> String {
    crate::app_trust::service_id().unwrap()
}

/// The app's side of one exchange (D-117): a nonce asked with a fresh key, the service's signed
/// offer of its own key checked for this connection and this record.
struct Ex {
    nonce: String,
    keys: cortex_sys::seal::Keys,
    key: Vec<u8>,
}

fn exchange(s: &Service) -> Ex {
    let hello = cortex_sys::seal::Hello::new().unwrap();
    let ask = json!({"hello": hex::encode(hello.public())});
    let (st, n) = req(&s.sock, "POST", "/api/app/nonce", Some(&ask), &[]);
    assert_eq!(st, 200, "{n}");
    let nonce = n["nonce"].as_str().unwrap().to_string();
    let offer = cortex_sys::seal::Offer::from_json(&n["offer"]).expect("the service's offer");
    let me = me();
    let ends = cortex_sys::app_proof::Ends {
        service: &me,
        app: &me,
    };
    let keys = cortex_sys::seal::accept(
        hello,
        &offer,
        &nonce,
        ends,
        n["home"].as_str().unwrap(),
        None,
    )
    .unwrap();
    Ex {
        nonce,
        keys,
        key: offer.key,
    }
}

/// A request sealed to the exchange `ex` (as the app sends it), with the app proof `proof` when
/// given; the answer opened. `app` is the app end named in the seal (this process, unless a test
/// plays a relay). An answer that is not sealed is returned as it came (a refusal before the seal
/// opened).
fn sealed_as(
    s: &Service,
    ex: &Ex,
    app: &str,
    method: &str,
    target: &str,
    body: Option<&Value>,
    proof: Option<&str>,
) -> (u16, Value) {
    let me = me();
    let ends = cortex_sys::app_proof::Ends { service: &me, app };
    let payload = body.map(Value::to_string).unwrap_or_default();
    let aad = cortex_sys::seal::request_aad(&ex.nonce, ends, method, target);
    let sealed = hex::encode(ex.keys.seal_request(&aad, payload.as_bytes()).unwrap());
    let mut h = vec![(cortex_sys::seal::HEADER, ex.nonce.as_str())];
    if let Some(p) = proof {
        h.push((crate::app_trust::HEADER, p));
    }
    let (st, head, b) = raw(&s.sock, method, target, &sealed, &h);
    if !head.contains(&format!("{}: 1", cortex_sys::seal::SEALED)) {
        return (st, serde_json::from_str(&b).unwrap_or(Value::Null));
    }
    assert!(
        !b.contains("token") && !b.contains("recovery"),
        "nothing readable: {b}"
    );
    let aad = cortex_sys::seal::answer_aad(&ex.nonce, ends, method, target, st);
    let plain = ex
        .keys
        .open_answer(&aad, &hex::decode(b.trim()).unwrap())
        .expect("the sealed answer opens for the app");
    (st, serde_json::from_slice(&plain).unwrap_or(Value::Null))
}

fn sealed(
    s: &Service,
    ex: &Ex,
    method: &str,
    target: &str,
    body: Option<&Value>,
    proof: Option<&str>,
) -> (u16, Value) {
    sealed_as(s, ex, &me(), method, target, body, proof)
}

/// The app's proof by `k` for the nonce `nonce`, made for `method target body` on `service`.
fn sign(
    k: &ring::signature::EcdsaKeyPair,
    nonce: &str,
    service: &str,
    method: &str,
    target: &str,
    body: Option<&Value>,
) -> String {
    sign_as(k, nonce, service, &me(), method, target, body)
}

fn sign_as(
    k: &ring::signature::EcdsaKeyPair,
    nonce: &str,
    service: &str,
    app: &str,
    method: &str,
    target: &str,
    body: Option<&Value>,
) -> String {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let msg = crate::app_trust::message(
        nonce,
        service,
        app,
        &crate::app_trust::Request {
            method,
            target,
            body: payload.as_bytes(),
        },
    );
    let sig = k
        .sign(&ring::rand::SystemRandom::new(), msg.as_bytes())
        .unwrap();
    format!("{nonce}.{}", hex::encode(sig.as_ref()))
}

/// The window's token, asked as the app asks it: sealed, with a proof by `k` (or none).
fn token(s: &Service, k: Option<&ring::signature::EcdsaKeyPair>) -> u16 {
    let ex = exchange(s);
    let p = k.map(|k| sign(k, &ex.nonce, &me(), "GET", "/api/app/token", None));
    sealed(s, &ex, "GET", "/api/app/token", None, p.as_deref()).0
}

/// The window's token with the proof `proof` made by the test (sealed with a fresh exchange whose
/// nonce `make` signs).
fn token_with(s: &Service, make: impl Fn(&str) -> String) -> u16 {
    let ex = exchange(s);
    let p = make(&ex.nonce);
    sealed(s, &ex, "GET", "/api/app/token", None, Some(&p)).0
}

/// The service turned the request away (401 for the image of the app, 403 for anybody else).
fn refused(st: u16) -> bool {
    st == 401 || st == 403
}

/// The trust step, as the app sends it: sealed.
fn trust(s: &Service, k: &ring::signature::EcdsaKeyPair, body: Value) -> (u16, Value) {
    let mut b = body;
    b["public_key"] = json!(public(k));
    let ex = exchange(s);
    sealed(s, &ex, "POST", "/api/app/trust", Some(&b), None)
}

#[test]
fn app_trust_t01_the_image_alone_gets_nothing_the_password_pins_the_key_each_request_proves_it() {
    let s = start();
    let app = key();
    image(&s, AppKind::Team, &"aa".repeat(20));
    // the image of the app, before the person trusted it: no token, no Touch-ID key, no challenge
    assert!(refused(token(&s, None)));
    let (st, n) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
    assert_eq!((st, n["trusted"].clone()), (200, json!(false)), "{n}");
    assert!(
        n.get("offer").is_none(),
        "no fresh key from the app, no offer"
    );
    assert!(refused(token(&s, Some(&app))), "nothing pinned yet");
    for p in ["/api/la/key", "/api/la/challenge"] {
        let ex = exchange(&s);
        let b = json!({"public_key": public(&app), "purpose": "la:x"});
        let (st, _) = sealed(&s, &ex, "POST", p, Some(&b), None);
        assert!(st == 401 || st == 403, "{p}: {st}");
    }
    // the trust step needs the record's password; this record has none yet: "Create your cortex"
    let (st, v) = trust(&s, &app, json!({"password": PASSWORD}));
    assert_eq!(
        (st, v["error"]["code"].as_str()),
        (409, Some("CONFLICT")),
        "{v}"
    );
    let (st, v) = trust(
        &s,
        &app,
        json!({"password": "short", "username": "tester", "create": true}),
    );
    assert_eq!(st, 400, "{v}");
    let (st, v) = trust(
        &s,
        &app,
        json!({"password": PASSWORD, "username": "tester", "create": true}),
    );
    assert_eq!(st, 200, "{v}");
    assert_eq!(
        v["recovery_key"].as_str().map(|w| w.split(' ').count()),
        Some(24)
    );
    assert_eq!(v["lock"]["locked"], false);
    // still no token for the image alone; with the pinned key's proof: the app
    assert!(refused(token(&s, None)));
    assert_eq!(token(&s, Some(&app)), 200);
    // a proof is used once (its nonce went with the seal); another key (an agent's) proves nothing
    let ex = exchange(&s);
    let p = sign(&app, &ex.nonce, &me(), "GET", "/api/app/token", None);
    assert_eq!(
        sealed(&s, &ex, "GET", "/api/app/token", None, Some(&p)).0,
        200
    );
    assert!(
        refused(sealed(&s, &ex, "GET", "/api/app/token", None, Some(&p)).0),
        "a proof used twice"
    );
    let agent = key();
    assert!(refused(token(&s, Some(&agent))));
    assert!(
        refused(token_with(&s, |_| "00.00".into())),
        "a nonce the service never gave"
    );
    // the app's Touch-ID key is registered only with the app's proof
    let ex = exchange(&s);
    let b = json!({"public_key": public(&agent)});
    let (st, _) = sealed(&s, &ex, "POST", "/api/la/key", Some(&b), None);
    assert!(st == 401 || st == 403, "{st}");
    let body = json!({"public_key": public(&app)});
    let ex = exchange(&s);
    let p = sign(&app, &ex.nonce, &me(), "POST", "/api/la/key", Some(&body));
    let (st, v) = sealed(&s, &ex, "POST", "/api/la/key", Some(&body), Some(&p));
    assert_eq!(st, 200, "{v}");
}

#[test]
fn app_trust_t02_a_new_key_needs_the_password_and_the_person_is_told() {
    let s = start();
    let app = key();
    image(&s, AppKind::Team, &"aa".repeat(20));
    let (st, _) = trust(
        &s,
        &app,
        json!({"password": PASSWORD, "username": "tester", "create": true}),
    );
    assert_eq!(st, 200);
    // an agent's key, with a guessed password: refused, the pin stays
    let agent = key();
    let (st, v) = trust(&s, &agent, json!({"password": "guessed-wrong-1"}));
    assert_eq!(
        (st, v["error"]["code"].as_str()),
        (401, Some("BAD_CREDENTIALS")),
        "{v}"
    );
    assert_eq!(token(&s, Some(&app)), 200);
    assert!(refused(token(&s, Some(&agent))));
    // a second "create" cannot take over the record either
    let (st, _) = trust(
        &s,
        &agent,
        json!({"password": "another-pass-9", "username": "other", "create": true}),
    );
    assert_eq!(st, 401);
    // the person's new copy (after an update) with the password: pinned, the old key is out
    let new = key();
    let (st, v) = trust(&s, &new, json!({"password": PASSWORD}));
    assert_eq!(st, 200, "{v}");
    assert_eq!(token(&s, Some(&new)), 200);
    assert!(refused(token(&s, Some(&app))));
    let card: i64 = s
        .state
        .db()
        .reader()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM inbox_items WHERE kind = 'security_app_trust'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(card, 1, "the person finds the new copy in the Inbox");
}

#[test]
fn app_trust_t03_an_unsigned_app_is_pinned_by_its_code_hash() {
    let s = start();
    let app = key();
    image(&s, AppKind::AdHoc, &"aa".repeat(20));
    let (st, _) = trust(
        &s,
        &app,
        json!({"password": PASSWORD, "username": "tester", "create": true}),
    );
    assert_eq!(st, 200);
    assert_eq!(token(&s, Some(&app)), 200);
    // the same key on another build of the unsigned app (a changed copy, or an update): not the app
    image(&s, AppKind::AdHoc, &"bb".repeat(20));
    let (st, n) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
    assert_eq!(
        (st, n["trusted"].clone(), n["build"].clone()),
        (200, json!(false), json!("unsigned"))
    );
    assert!(refused(token(&s, Some(&app))));
    // that copy is trusted only with the password, and then the first one is not any more
    let (st, _) = trust(&s, &app, json!({"password": PASSWORD}));
    assert_eq!(st, 200);
    assert_eq!(token(&s, Some(&app)), 200);
    image(&s, AppKind::AdHoc, &"aa".repeat(20));
    assert!(refused(token(&s, Some(&app))));
}

#[test]
fn app_trust_t04_no_one_else_reaches_the_trust_step() {
    let s = start();
    let k = key();
    let hello = json!({"hello": "ab".repeat(32)});
    // a process that is not the app's image: a terminal the person allowed, an agent, a script
    for c in [
        Caller::of(Class::Human),
        Caller::of(Class::Agent("claude-code".into())),
        Caller::of(Class::Unknown),
    ] {
        s.state.callers().fixed(c.clone());
        let (st, _) = req(&s.sock, "POST", "/api/app/nonce", Some(&hello), &[]);
        assert!(st == 401 || st == 403, "{c:?}: {st}");
        let body = json!({"public_key": public(&k), "password": PASSWORD, "username": "tester", "create": true});
        let (st, _) = req(&s.sock, "POST", "/api/app/trust", Some(&body), &[]);
        assert!(st == 401 || st == 403, "{c:?}: {st}");
        let (st, _) = req(
            &s.sock,
            "GET",
            "/api/app/token",
            None,
            &[(crate::app_trust::HEADER, "00.00")],
        );
        assert!(st == 401 || st == 403, "{c:?}: {st}");
    }
    // the window's token over TCP: the routes are the socket's only
    let tcp = |path: &str| {
        let mut c = std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        let body = json!({"public_key": public(&k), "password": PASSWORD, "username": "x", "create": true}).to_string();
        write!(
            c,
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nx-cortex-token: {}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            s.port, s.token, body.len()
        )
        .unwrap();
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        out.split_whitespace()
            .nth(1)
            .and_then(|x| x.parse::<u16>().ok())
            .unwrap_or(0)
    };
    assert_eq!(tcp("/api/app/trust"), 404);
    assert_eq!(tcp("/api/app/nonce"), 404);
    // and no record was created by any of them
    assert!(cortex_core::lock::profile(s.state.gate().home())
        .unwrap()
        .is_none());
}

/// D-113: the relay of critic 7A round 2, finding 1. A program sits on the socket's path, relays a
/// real nonce of this service to the real app and gets it signed. The app names the process it was
/// talking to — the program's, not this service's — and the request it made. Nothing of that is
/// good for the window's token here.
#[test]
fn app_trust_t05_a_relayed_nonce_signed_for_another_peer_or_request_gets_nothing() {
    let s = start();
    let app = key();
    image(&s, AppKind::AdHoc, &"aa".repeat(20));
    let (st, _) = trust(
        &s,
        &app,
        json!({"password": PASSWORD, "username": "tester", "create": true}),
    );
    assert_eq!(st, 200);
    // the nonce answer names the record folder this service serves (the app checks it)
    let (_, n) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
    assert_eq!(
        n["home"].as_str(),
        std::fs::canonicalize(s.state.gate().home())
            .unwrap()
            .to_str()
    );
    // signed for the relaying program's process (another pid, or this pid with another start)
    let mine = me();
    let mut parts: Vec<String> = mine.split('.').map(str::to_string).collect();
    let pid: u32 = parts[0].parse().unwrap();
    let other_pid = format!("{}.{}.{}", pid + 1, parts[1], parts[2]);
    parts[1] = (parts[1].parse::<u64>().unwrap() + 1).to_string();
    let other_start = parts.join(".");
    for other in [other_pid, other_start] {
        let st = token_with(&s, |n| sign(&app, n, &other, "GET", "/api/app/token", None));
        assert!(refused(st), "signed for {other}");
    }
    // signed for another request the app made (its lock state, its Touch-ID key, a query)
    let body = json!({"public_key": public(&app)});
    for (m, t, b) in [
        ("GET", "/api/lock", None),
        ("POST", "/api/la/key", Some(&body)),
        ("GET", "/api/app/token?again=1", None),
        ("POST", "/api/app/token", None),
    ] {
        let st = token_with(&s, |n| sign(&app, n, &mine, m, t, b));
        assert!(refused(st), "made for {m} {t}");
    }
    // a proof for one body is none for another body on the same route
    let ex = exchange(&s);
    let p = sign(&app, &ex.nonce, &mine, "POST", "/api/la/key", Some(&body));
    let other_body = json!({"public_key": "04ff"});
    let (st, _) = sealed(&s, &ex, "POST", "/api/la/key", Some(&other_body), Some(&p));
    assert!(st == 401 || st == 403, "{st}");
    // signed by the app for itself, but sent on another process's connection (a relay's own
    // connection to this service): the app the signature names is not the peer here
    let other_app = format!("{}.1.1", std::process::id() + 1);
    let st = token_with(&s, |n| {
        sign_as(&app, n, &mine, &other_app, "GET", "/api/app/token", None)
    });
    assert!(refused(st), "names another app process");
    // the request it was made for, on this service, from this process: the app
    assert_eq!(token(&s, Some(&app)), 200);
}

/// D-117: what the app sends goes sealed to this service's own key, and a proof counts only on the
/// sealed request of its own exchange. A relay that got its hands on a sealed request, a proof or
/// a nonce can use none of them.
#[test]
fn app_trust_t06_the_password_and_the_proofs_count_only_sealed_to_this_services_key() {
    let s = start();
    let app = key();
    image(&s, AppKind::AdHoc, &"aa".repeat(20));
    // the trust step in the clear (a relay replaying it, or an old app): refused, nothing created
    let body = json!({"public_key": public(&app), "password": PASSWORD, "username": "tester", "create": true});
    let (st, v) = req(&s.sock, "POST", "/api/app/trust", Some(&body), &[]);
    assert_eq!(st, 401, "{v}");
    assert!(cortex_core::lock::profile(s.state.gate().home())
        .unwrap()
        .is_none());
    // sealed: it works, and the answer (with the recovery key) is sealed too
    let (st, v) = trust(
        &s,
        &app,
        json!({"password": PASSWORD, "username": "tester", "create": true}),
    );
    assert_eq!(st, 200, "{v}");
    assert!(v["recovery_key"].is_string());
    // every exchange offers the same key of this service: the one in its key store
    let a = exchange(&s);
    let b = exchange(&s);
    assert_eq!(a.key, b.key);
    let stored = std::fs::read(
        s.state
            .gate()
            .home()
            .join(crate::app_trust::service_key::DEV_FILE),
    )
    .unwrap();
    assert_eq!(
        cortex_sys::seal::ServiceKey::from_pkcs8(&stored)
            .unwrap()
            .public(),
        a.key
    );
    // a good proof, but in the clear (no seal): not the app — the token never travels unsealed
    let ex = exchange(&s);
    let p = sign(&app, &ex.nonce, &me(), "GET", "/api/app/token", None);
    let (st, _) = req(
        &s.sock,
        "GET",
        "/api/app/token",
        None,
        &[(crate::app_trust::HEADER, &p)],
    );
    assert!(refused(st), "a proof without its seal: {st}");
    // a request sealed by the app but sent on a relay's own connection (the seal names the app's
    // process, the connection is another one): it does not open, and the proof is gone with it
    let ex = exchange(&s);
    let other_app = format!("{}.1.1", std::process::id() + 1);
    let p = sign_as(
        &app,
        &ex.nonce,
        &me(),
        &other_app,
        "GET",
        "/api/app/token",
        None,
    );
    let (st, v) = sealed_as(&s, &ex, &other_app, "GET", "/api/app/token", None, Some(&p));
    assert_eq!(st, 401, "{v}");
    // a sealed request whose bytes were changed, or whose nonce is not open: refused unread
    let ex = exchange(&s);
    let (st, _, _) = raw(
        &s.sock,
        "GET",
        "/api/app/token",
        &"00".repeat(40),
        &[(cortex_sys::seal::HEADER, ex.nonce.as_str())],
    );
    assert_eq!(st, 401);
    let (st, _, _) = raw(
        &s.sock,
        "GET",
        "/api/app/token",
        "",
        &[(cortex_sys::seal::HEADER, "not-a-nonce")],
    );
    assert_eq!(st, 401);
    // the sealed answer of a good request is the window's token, readable only by the app
    let ex = exchange(&s);
    let p = sign(&app, &ex.nonce, &me(), "GET", "/api/app/token", None);
    let (st, v) = sealed(&s, &ex, "GET", "/api/app/token", None, Some(&p));
    assert_eq!((st, v["token"].as_str()), (200, Some(s.token.as_str())));
}
