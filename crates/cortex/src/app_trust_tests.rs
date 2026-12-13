//! D-109: the app proves itself per request, and the person trusts it with the record's password.
//! A real service on a real socket; the caller's image stands in for CORTEX.app (team-signed or
//! ad-hoc), the app's key is a key made here (the stand-in of the keychain item).
#![allow(clippy::unwrap_used, reason = "test code")]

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

/// Plain HTTP/1.1 over the socket with any headers.
fn req(
    sock: &Path,
    method: &str,
    path: &str,
    body: Option<&Value>,
    headers: &[(&str, &str)],
) -> (u16, Value) {
    let mut s = std::os::unix::net::UnixStream::connect(sock).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let payload = body.map(Value::to_string).unwrap_or_default();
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
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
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

/// A proof by `k` for a fresh nonce, made for `method target body` on the service `service`.
fn proof_on(
    s: &Service,
    k: &ring::signature::EcdsaKeyPair,
    service: &str,
    method: &str,
    target: &str,
    body: Option<&Value>,
) -> String {
    let (st, n) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
    assert_eq!(st, 200, "{n}");
    let nonce = n["nonce"].as_str().unwrap().to_string();
    let payload = body.map(Value::to_string).unwrap_or_default();
    // the test client is this process: the app end of the connection is this process
    let msg = crate::app_trust::message(
        &nonce,
        service,
        &me(),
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

/// This service, as the app sees it.
fn me() -> String {
    crate::app_trust::service_id().unwrap()
}

/// A proof by `k` for `GET /api/app/token` on this service.
fn proof(s: &Service, k: &ring::signature::EcdsaKeyPair) -> String {
    proof_on(s, k, &me(), "GET", "/api/app/token", None)
}

fn token(s: &Service, proof: Option<&str>) -> u16 {
    let h: Vec<(&str, &str)> = proof
        .map(|p| vec![(crate::app_trust::HEADER, p)])
        .unwrap_or_default();
    req(&s.sock, "GET", "/api/app/token", None, &h).0
}

/// The service turned the request away (401 for the image of the app, 403 for anybody else).
fn refused(st: u16) -> bool {
    st == 401 || st == 403
}

fn trust(s: &Service, k: &ring::signature::EcdsaKeyPair, body: Value) -> (u16, Value) {
    let mut b = body;
    b["public_key"] = json!(public(k));
    req(&s.sock, "POST", "/api/app/trust", Some(&b), &[])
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
        refused(token(&s, Some(&proof(&s, &app)))),
        "nothing pinned yet"
    );
    for p in ["/api/la/key", "/api/la/challenge"] {
        let (st, _) = req(
            &s.sock,
            "POST",
            p,
            Some(&json!({"public_key": public(&app), "purpose": "la:x"})),
            &[],
        );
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
    assert_eq!(token(&s, Some(&proof(&s, &app))), 200);
    // a proof is used once; another key (an agent's) proves nothing
    let p = proof(&s, &app);
    assert_eq!(token(&s, Some(&p)), 200);
    assert!(refused(token(&s, Some(&p))), "a proof used twice");
    let agent = key();
    assert!(refused(token(&s, Some(&proof(&s, &agent)))));
    assert!(
        refused(token(&s, Some("00.00"))),
        "a nonce the service never gave"
    );
    // the app's Touch-ID key is registered only with the app's proof
    let (st, _) = req(
        &s.sock,
        "POST",
        "/api/la/key",
        Some(&json!({"public_key": public(&agent)})),
        &[],
    );
    assert!(st == 401 || st == 403, "{st}");
    let body = json!({"public_key": public(&app)});
    let p = proof_on(&s, &app, &me(), "POST", "/api/la/key", Some(&body));
    let (st, v) = req(
        &s.sock,
        "POST",
        "/api/la/key",
        Some(&body),
        &[(crate::app_trust::HEADER, &p)],
    );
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
    assert_eq!(token(&s, Some(&proof(&s, &app))), 200);
    assert!(refused(token(&s, Some(&proof(&s, &agent)))));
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
    assert_eq!(token(&s, Some(&proof(&s, &new))), 200);
    assert!(refused(token(&s, Some(&proof(&s, &app)))));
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
    assert_eq!(token(&s, Some(&proof(&s, &app))), 200);
    // the same key on another build of the unsigned app (a changed copy, or an update): not the app
    image(&s, AppKind::AdHoc, &"bb".repeat(20));
    let (st, n) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
    assert_eq!(
        (st, n["trusted"].clone(), n["build"].clone()),
        (200, json!(false), json!("unsigned"))
    );
    assert!(refused(token(&s, Some(&proof(&s, &app)))));
    // that copy is trusted only with the password, and then the first one is not any more
    let (st, _) = trust(&s, &app, json!({"password": PASSWORD}));
    assert_eq!(st, 200);
    assert_eq!(token(&s, Some(&proof(&s, &app))), 200);
    image(&s, AppKind::AdHoc, &"aa".repeat(20));
    assert!(refused(token(&s, Some(&proof(&s, &app)))));
}

#[test]
fn app_trust_t04_no_one_else_reaches_the_trust_step() {
    let s = start();
    let k = key();
    // a process that is not the app's image: a terminal the person allowed, an agent, a script
    for c in [
        Caller::of(Class::Human),
        Caller::of(Class::Agent("claude-code".into())),
        Caller::of(Class::Unknown),
    ] {
        s.state.callers().fixed(c.clone());
        let (st, _) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
        assert!(st == 401 || st == 403, "{c:?}: {st}");
        let (st, _) = trust(
            &s,
            &k,
            json!({"password": PASSWORD, "username": "tester", "create": true}),
        );
        assert!(st == 401 || st == 403, "{c:?}: {st}");
        let st = token(&s, Some("00.00"));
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
        let p = proof_on(&s, &app, &other, "GET", "/api/app/token", None);
        assert!(refused(token(&s, Some(&p))), "signed for {other}");
    }
    // signed for another request the app made (its lock state, its Touch-ID key, a query)
    let body = json!({"public_key": public(&app)});
    for (m, t, b) in [
        ("GET", "/api/lock", None),
        ("POST", "/api/la/key", Some(&body)),
        ("GET", "/api/app/token?again=1", None),
        ("POST", "/api/app/token", None),
    ] {
        let p = proof_on(&s, &app, &mine, m, t, b);
        assert!(refused(token(&s, Some(&p))), "made for {m} {t}");
    }
    // a proof for one body is none for another body on the same route
    let p = proof_on(&s, &app, &mine, "POST", "/api/la/key", Some(&body));
    let (st, _) = req(
        &s.sock,
        "POST",
        "/api/la/key",
        Some(&json!({"public_key": "04ff"})),
        &[(crate::app_trust::HEADER, &p)],
    );
    assert!(st == 401 || st == 403, "{st}");
    // signed by the app for itself, but sent on another process's connection (a relay's own
    // connection to this service): the app the signature names is not the peer here
    let (_, n) = req(&s.sock, "POST", "/api/app/nonce", None, &[]);
    let nonce = n["nonce"].as_str().unwrap().to_string();
    let other_app = format!("{}.1.1", std::process::id() + 1);
    let msg = crate::app_trust::message(
        &nonce,
        &mine,
        &other_app,
        &crate::app_trust::Request {
            method: "GET",
            target: "/api/app/token",
            body: b"",
        },
    );
    let sig = app
        .sign(&ring::rand::SystemRandom::new(), msg.as_bytes())
        .unwrap();
    let p = format!("{nonce}.{}", hex::encode(sig.as_ref()));
    assert!(refused(token(&s, Some(&p))), "names another app process");
    // the request it was made for, on this service, from this process: the app
    assert_eq!(token(&s, Some(&proof(&s, &app))), 200);
}
