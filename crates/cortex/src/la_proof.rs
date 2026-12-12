//! `la_proof` (spec 23 §3 rules 2 and 3, 07 §7): proof that the person confirmed with Touch ID in
//! the app.
//!
//! 1. The app (class `app`: its signature checked on the socket — never the window's token, D-069)
//!    asks for a one-time value: `POST /api/la/challenge {"purpose": "approval:<request>" |
//!    "terminal:<request>" | "outbound:<way>" | …}`, or `{"request": {method, path, body}}` for a
//!    person's route of [`crate::confirm`] (the service names the purpose and the sentence Touch ID
//!    shows) → `{nonce, purpose, reason?, expires_at}` (valid 120 s, at most 16 open).
//! 2. The app runs `LAContext.evaluatePolicy`; only after success it signs
//!    `cortex-la-proof-v1\n<nonce>\n<purpose>` with its own key (ECDSA P-256, SHA-256, X9.62 DER).
//!    In a signed build that key lives in the Secure Enclave, in the keychain group of the app only;
//!    a debug build with `dev-identity` signs with the test key of
//!    `crates/cortex/tests/fixtures/la/dev_key.pk8.hex`.
//! 3. The decision carries `la_proof: {nonce, signature}`; the service takes the nonce once, checks
//!    the purpose and verifies the signature against the public key the app registered
//!    (`POST /api/la/key {public_key}`: class `app` only, X9.63 uncompressed point, hex). The
//!    service keeps only the public key, so a copy of the database proves nothing.
//! 4. The key is **pinned** (D-069): the first registration holds. Another key replaces it only with a
//!    proof by the old key (`la_proof` for `la:rekey`) or with the record's password (`password`,
//!    when the record has a sign-in); either way, and when a new key is refused, the person finds a
//!    card in the Inbox.

use crate::caller::Caller;
use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::State as AxState;
use axum::routing::post;
use axum::{Extension, Json, Router};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// Open challenges, at most.
const OPEN: usize = 16;
/// Life of a challenge.
const LIFE_MS: i64 = 120_000;
/// Setting that holds the app's public key.
pub const KEY_SETTING: &str = "security.la_public_key";
/// What is signed before the nonce and the purpose.
pub const DOMAIN: &str = "cortex-la-proof-v1";

/// The open challenges of one service (bounded, spec 20).
#[derive(Debug, Default)]
pub struct Proofs {
    open: Mutex<VecDeque<(String, String, i64)>>,
}

/// The message the app signs.
#[must_use]
pub fn message(nonce: &str, purpose: &str) -> String {
    format!("{DOMAIN}\n{nonce}\n{purpose}")
}

/// The kinds of purpose a proof can be for.
const PURPOSES: [&str; 12] = [
    "approval:",
    "space-delete:",
    "open:",
    "terminal:",
    "outbound:",
    "settings:",
    "space:",
    "agent-token:",
    "export:",
    "lock:",
    "la:",
    // 02 §10.1: the yes that lets a plugin run with its rights
    "plugin:",
];

fn valid_purpose(p: &str) -> bool {
    let ok_chars = p
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-' | '.'));
    ok_chars && p.len() <= 96 && PURPOSES.iter().any(|k| p.starts_with(k))
}

impl Proofs {
    /// A new challenge for `purpose`.
    pub fn challenge(&self, purpose: &str, now: i64) -> ApiResult<(String, i64)> {
        if !valid_purpose(purpose) {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                "purpose is approval:<request>, terminal:<request>, outbound:<way> or a person's route",
            ));
        }
        use rand::RngCore;
        let mut b = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut b);
        let nonce = hex::encode(b);
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|(_, _, exp)| *exp > now);
        if open.len() >= OPEN {
            open.pop_front();
        }
        let exp = now + LIFE_MS;
        open.push_back((nonce.clone(), purpose.to_string(), exp));
        Ok((nonce, exp))
    }

    /// Take `nonce` for `purpose` (once).
    fn take(&self, nonce: &str, purpose: &str, now: i64) -> bool {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|(_, _, exp)| *exp > now);
        match open.iter().position(|(n, _, _)| n == nonce) {
            Some(i) => {
                let (_, p, _) = open.remove(i).unwrap_or_default();
                p == purpose
            }
            None => false,
        }
    }
}

fn unauth(msg: &str) -> ApiError {
    ApiError::new("UNAUTHENTICATED", msg.to_string())
        .hint("Confirm it with Touch ID in the CORTEX app.")
}

/// Check the proof of a decision: the caller is the app, the nonce was issued for `purpose` and is
/// used once, the signature is the app key's.
pub fn verify(s: &State, caller: &Caller, proof: Option<&Value>, purpose: &str) -> ApiResult<()> {
    if !caller.is_app() {
        return Err(unauth(
            "only the CORTEX app can confirm this, with Touch ID",
        ));
    }
    let Some(p) = proof else {
        return Err(unauth("Touch ID confirmation missing"));
    };
    let nonce = p.get("nonce").and_then(Value::as_str).unwrap_or("");
    let sig = p
        .get("signature")
        .and_then(Value::as_str)
        .and_then(|h| hex::decode(h).ok())
        .unwrap_or_default();
    if nonce.is_empty() || sig.is_empty() || !s.proofs().take(nonce, purpose, s.now()) {
        return Err(unauth("Touch ID confirmation missing or used"));
    }
    let key = cortex_core::db::get_setting(&*s.db().reader()?, KEY_SETTING)?
        .and_then(|v| v.as_str().and_then(|h| hex::decode(h).ok()))
        .ok_or_else(|| unauth("the app has not set up its Touch ID key yet"))?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_ASN1, key)
        .verify(message(nonce, purpose).as_bytes(), &sig)
        .map_err(|_| unauth("Touch ID confirmation does not verify"))
}

fn app_only(caller: &Caller) -> ApiResult<()> {
    if caller.is_app() {
        Ok(())
    } else {
        Err(
            ApiError::new("UNAUTHENTICATED", "only the CORTEX app can do this")
                .hint("Open CORTEX; it asks you itself."),
        )
    }
}

fn caller_of(c: Option<Extension<Caller>>, via: Option<Extension<crate::api::Via>>) -> Caller {
    // the signed app counts on the socket only
    match (c, via) {
        (Some(Extension(c)), Some(Extension(crate::api::Via::Uds))) => c,
        _ => Caller::of(crate::caller::Class::Unknown),
    }
}

async fn challenge(
    AxState(s): AxState<Arc<State>>,
    caller: Option<Extension<Caller>>,
    via: Option<Extension<crate::api::Via>>,
    Json(b): Json<Value>,
) -> ApiResult<Json<Value>> {
    app_only(&caller_of(caller, via))?;
    let (purpose, reason) = if let Some(r) = b.get("request") {
        // a person's route: the service says what it needs and what Touch ID is to show
        let method = r.get("method").and_then(Value::as_str).unwrap_or("GET");
        let full = r.get("path").and_then(Value::as_str).unwrap_or("");
        let body = r.get("body").cloned().unwrap_or(Value::Null);
        let n = crate::confirm::need_for_raw(&s, method, full, &body)?
            .ok_or_else(|| ApiError::new("INVALID_ARGUMENT", "this request needs no Touch ID"))?;
        (n.purpose, Some(n.reason))
    } else {
        (
            b.get("purpose")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            None,
        )
    };
    let (nonce, exp) = s.proofs().challenge(&purpose, s.now())?;
    Ok(Json(
        json!({"nonce": nonce, "purpose": purpose, "reason": reason, "expires_at": exp}),
    ))
}

/// What the person sees about the app's key in the Inbox.
fn key_card(
    s: &State,
    w: &rusqlite::Connection,
    new: &str,
    accepted: bool,
) -> cortex_core::Result<()> {
    let short = new.get(2..18).unwrap_or(new);
    let payload = if accepted {
        json!({"title": "CORTEX has a new Touch-ID key",
               "message": format!("The app's key for Touch-ID confirmations was replaced (new key {short}…). If you did not reinstall CORTEX or move to another Mac, look at Settings → Security."),
               "accepted": true})
    } else {
        json!({"title": "A new Touch-ID key was refused",
               "message": format!("Something presented itself as CORTEX with another Touch-ID key ({short}…) and was refused. If you reinstalled CORTEX, confirm the new key with your password in Settings → Security."),
               "accepted": false})
    };
    let item = cortex_core::inbox::NewItem {
        kind: "security_la_key",
        object_type: Some("setting"),
        object_id: Some(KEY_SETTING),
        key: Some(short),
        payload: &payload,
        priority: 100,
        dedupe: cortex_core::inbox::Dedupe::Open,
    };
    cortex_core::inbox::add(w, &item, s.now())?;
    Ok(())
}

async fn register(
    AxState(s): AxState<Arc<State>>,
    caller: Option<Extension<Caller>>,
    via: Option<Extension<crate::api::Via>>,
    Json(b): Json<Value>,
) -> ApiResult<Json<Value>> {
    let caller = caller_of(caller, via);
    app_only(&caller)?;
    let hexkey = b
        .get("public_key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let ok = hex::decode(&hexkey).is_ok_and(|k| k.len() == 65 && k[0] == 4);
    if !ok {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "public_key is an uncompressed P-256 point (65 bytes, hex)",
        ));
    }
    let old = cortex_core::db::get_setting(&*s.db().reader()?, KEY_SETTING)?
        .and_then(|v| v.as_str().map(str::to_string));
    let replace = match old.as_deref() {
        None => false,
        Some(o) if o == hexkey => return Ok(Json(json!({"ok": true, "changed": false}))),
        Some(_) => true,
    };
    if replace {
        // pinned: the old key's own proof, or the record's password, replaces it
        let by_old = verify(&s, &caller, b.get("la_proof"), "la:rekey").is_ok();
        let by_password = match b.get("password").and_then(Value::as_str) {
            Some(p) if !p.is_empty() => {
                let p = zeroize::Zeroizing::new(p.to_string());
                let home = s.gate().home().to_path_buf();
                let now = s.now();
                tokio::task::spawn_blocking(move || {
                    cortex_core::lock::check(&home, &p, now).is_ok_and(|r| r.is_ok())
                })
                .await
                .unwrap_or(false)
            }
            _ => false,
        };
        if !(by_old || by_password) {
            let s2 = s.clone();
            let k = hexkey.clone();
            let _ =
                tokio::task::spawn_blocking(move || key_card(&s2, &s2.db().writer(), &k, false))
                    .await;
            tracing::warn!(event = "security.la_key_refused");
            return Err(ApiError::new(
                "CONFLICT",
                "CORTEX already has a Touch-ID key; a new one needs the old key or your password",
            )
            .hint("Confirm the new key with your CORTEX password in Settings → Security."));
        }
    }
    let s2 = s.clone();
    tokio::task::spawn_blocking(move || -> cortex_core::Result<()> {
        let w = s2.db().writer();
        cortex_core::db::set_setting(&w, KEY_SETTING, &json!(hexkey), s2.now())?;
        if replace {
            key_card(&s2, &w, &hexkey, true)?;
        }
        Ok(())
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    tracing::info!(event = "security.la_key_registered", replaced = replace);
    Ok(Json(json!({"ok": true, "changed": true})))
}

/// The routes (socket or token; the class decides).
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/la/challenge", post(challenge))
        .route("/api/la/key", post(register))
}
