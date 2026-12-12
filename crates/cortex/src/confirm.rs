//! The person's routes that need Touch ID in the app (D-069, refined by D-071).
//!
//! Some things only the person may decide, and only with a fresh Touch ID in the app: every switch
//! that lets something leave this Mac (spec 06 "What can leave this Mac"), opening a space to more
//! agents (raising its access, unsealing it, deleting it, moving entries out of it), a new access
//! token for an agent, an export or a backup of the record, the shell's owner check and Touch-ID
//! enrolment of the lock. For these the window's token is not enough (a script injected into the
//! page holds it), and neither is a terminal grant: the caller must be the **signed app on the
//! socket** and the body must carry an `la_proof` for exactly that request ([`need`]).
//!
//! The guard decides on **what the handler sees** (D-071, the second critic's finding 1): it runs
//! after routing and keys on the matched route template ([`GUARDED`]), with the path parameters and
//! the query decoded by axum's own extractors — `memory%2Emode` is `memory.mode` here as in the
//! handler, `transport=%68ttp` is `http`, `HEAD` is `GET`. An unknown settings key never reaches its
//! handler from here. A test checks that every guarded template is a route of the router.
//!
//! The proof's purpose names the request: the kind and subject (`settings:memory.mode`,
//! `space:spc_…`) and, where the body carries what is decided, a hash of it (`…:3fa9c0d1e2b4`), so
//! a proof for one value, folder or app is no proof for another (finding 8). The app's shell asks
//! `POST /api/la/challenge {"request": {method, path, body}}`; the service answers the purpose and
//! the sentence Touch ID shows (naming the setting's value, the space, the app, the folder).
//!
//! Not covered (no body to carry a proof): the download routes `GET /api/proof/{seq}`,
//! `GET /api/learn/decks/{id}/export` and `GET /api/tables/exports/{file}` — see docs/SECURITY.md.

use crate::caller::{Caller, Class};
use crate::error::ApiError;
use crate::state::State;
use axum::body::Body;
use axum::extract::{FromRequestParts as _, MatchedPath, Path, Query, Request, State as AxState};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;

/// Every route template that may need a proof: (method, template). `HEAD` counts as `GET`.
pub const GUARDED: [(&str, &str); 22] = [
    ("PUT", "/api/settings/{key}"),
    ("PATCH", "/api/spaces/{id}"),
    ("DELETE", "/api/spaces/{id}"),
    ("POST", "/api/agents/{slug}/token"),
    ("POST", "/api/agents/{slug}/config/{action}"),
    ("GET", "/api/agents/{slug}/snippet"),
    ("POST", "/api/lock/owner-confirmed"),
    ("POST", "/api/lock/touch-id/enroll"),
    ("PUT", "/api/p6b/router/mode"),
    ("POST", "/api/proxy/apps"),
    ("POST", "/api/proxy/apps/{slug}"),
    ("POST", "/api/p6b/council"),
    ("PUT", "/api/learn/settings"),
    ("POST", "/api/learn/ankiconnect"),
    ("POST", "/api/export"),
    ("POST", "/api/tables/export"),
    ("POST", "/api/notebooks/{id}/export"),
    ("POST", "/api/backup"),
    ("POST", "/api/forget"),
    // spec 22 §3: the built-in AI's one way out, a model download the person started
    ("POST", "/api/builtin/download"),
    // 02 §10.1 step 2: a plugin runs with its rights only after the person's Touch ID
    ("POST", "/api/plugins/{id}/grant"),
    // 08 §5.31 Permissions (D-100): giving an agent read or write rights in a space
    ("PUT", "/api/permissions"),
];

/// Routes whose handlers move entries between spaces through the core (D-072): the core refuses a
/// move to a more open place unless the request was confirmed ([`Confirmed`]). The guard checks a
/// proof when one is sent and marks the request; without one the request passes unmarked, and the
/// core answers `NEEDS_CONFIRMATION` only when the move opens something.
pub const CONFIRMABLE: [(&str, &str); 3] = [
    ("POST", "/api/spaces/move"),
    ("POST", "/api/inbox/{id}/{action}"),
    ("PATCH", "/api/lessons/{id}"),
];

/// The mark of a request the person confirmed with Touch ID in the app (a request extension).
#[derive(Debug, Clone, Copy)]
pub struct Confirmed;

/// What the core is told about a request: confirmed or not.
#[must_use]
pub fn opening(c: Option<axum::Extension<Confirmed>>) -> cortex_core::spaces_view::Opening {
    if c.is_some() {
        cortex_core::spaces_view::Opening::Confirmed
    } else {
        cortex_core::spaces_view::Opening::Refused
    }
}

/// What a request needs: the `la_proof` purpose and the sentence Touch ID shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// Bound into the signed message (`la_proof::message`).
    pub purpose: String,
    /// "Turn on …" — what the person confirms.
    pub reason: String,
}

/// What the guard looks up in the record (tests give a fake).
pub trait Lookup {
    /// A space's `ai_access`, whether it is sealed, and its name.
    fn space(&self, id: &str) -> Option<(String, bool, String)>;
}

/// How many agents may read a space: 0 none (or sealed), 1 local only, 2 every approved agent
/// (also Unsorted).
#[must_use]
pub fn rank(access: &str, sealed: bool) -> u8 {
    if sealed {
        return 0;
    }
    match access {
        "none" => 0,
        "local_only" => 1,
        _ => 2,
    }
}

fn on(v: &Value) -> bool {
    !(v.is_null() || *v == Value::Bool(false))
}

/// The body as the hash sees it: keys sorted, never a proof, a passphrase or a password.
fn canon(v: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m
                    .keys()
                    .filter(|k| !matches!(k.as_str(), "la_proof" | "passphrase" | "password"))
                    .collect();
                keys.sort();
                out.push('{');
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String((*k).clone()).to_string());
                    out.push(':');
                    walk(&m[*k], out);
                }
                out.push('}');
            }
            Value::Array(a) => {
                out.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    walk(x, out);
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut s = String::new();
    walk(v, &mut s);
    s
}

/// 12 hex characters naming exactly this request (method, route, parameters, query, body).
fn request_hash(
    method: &str,
    template: &str,
    params: &HashMap<String, String>,
    query: &[(String, String)],
    body: &Value,
) -> String {
    let mut p: Vec<_> = params.iter().collect();
    p.sort();
    let mut q: Vec<_> = query.iter().collect();
    q.sort();
    let text = format!("{method}\n{template}\n{p:?}\n{q:?}\n{}", canon(body));
    hex::encode(&Sha256::digest(text.as_bytes())[..6])
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(60).collect();
    if t.len() < s.len() {
        format!("{t}…")
    } else {
        t
    }
}

/// What `method template` with these (decoded) parameters, query and body needs; `None` when it
/// needs no Touch ID. `Err` when the request must not reach its handler at all (an unknown
/// settings key).
#[allow(
    clippy::too_many_lines,
    reason = "one arm per guarded route, in the order of GUARDED"
)]
pub fn need(
    method: &str,
    template: &str,
    params: &HashMap<String, String>,
    query: &[(String, String)],
    body: &Value,
    look: &dyn Lookup,
) -> Result<Option<Need>, ApiError> {
    let method = if method == "HEAD" { "GET" } else { method };
    if CONFIRMABLE.contains(&(method, template)) {
        let what = match template {
            "/api/spaces/move" => format!(
                "move this {} ({}) where more AI agents may read it",
                body.get("object_type")
                    .and_then(Value::as_str)
                    .unwrap_or("entry"),
                short(body.get("object_id").and_then(Value::as_str).unwrap_or(""))
            ),
            "/api/lessons/{id}" => "let more AI agents read this lesson".to_string(),
            _ => "move entries where more AI agents may read them (Inbox answer)".to_string(),
        };
        return Ok(Some(Need {
            purpose: format!(
                "open:{}",
                request_hash(method, template, params, query, body)
            ),
            reason: what,
        }));
    }
    if !GUARDED.contains(&(method, template)) {
        return Ok(None);
    }
    let p = |k: &str| params.get(k).cloned().unwrap_or_default();
    let hash = || request_hash(method, template, params, query, body);
    let bound = |kind: String, reason: String| {
        Some(Need {
            purpose: format!("{kind}:{}", hash()),
            reason,
        })
    };
    let fixed = |purpose: String, reason: String| Some(Need { purpose, reason });
    let n = match (method, template) {
        ("PUT", "/api/settings/{key}") => {
            let key = p("key");
            let Some(k) = crate::ship_api::KEYS.iter().find(|k| k.key == key) else {
                // fail closed: what the guard does not know never reaches the handler from here
                return Err(ApiError::new("NOT_FOUND", format!("unknown setting {key}"))
                    .hint("`cortex config list` shows the known settings"));
            };
            let value = body.get("value").unwrap_or(&Value::Null);
            let off = !on(value) || (k.key == "memory.mode" && value == "no_ai");
            if (k.outbound || k.key == "log.include_content") && !off {
                bound(
                    format!("settings:{}", k.key),
                    format!(
                        "turn on “{}” for CORTEX (set to {})",
                        k.about,
                        short(&value.to_string())
                    ),
                )
            } else {
                None
            }
        }
        ("PATCH", "/api/spaces/{id}") => {
            let id = p("id");
            let (access, sealed, name) =
                look.space(&id).unwrap_or(("none".into(), true, id.clone()));
            let new_access = body
                .get("ai_access")
                .and_then(Value::as_str)
                .unwrap_or(&access)
                .to_string();
            let new_sealed = body
                .get("sealed")
                .and_then(Value::as_bool)
                .unwrap_or(sealed);
            (rank(&new_access, new_sealed) > rank(&access, sealed)).then(|| Need {
                purpose: format!("space:{id}:{}", hash()),
                reason: format!(
                    "let more AI agents read the space “{}” ({})",
                    short(&name),
                    if sealed && !new_sealed {
                        "unseal it".to_string()
                    } else {
                        format!("access {new_access}")
                    }
                ),
            })
        }
        ("DELETE", "/api/spaces/{id}") => {
            let id = p("id");
            let (access, sealed, name) =
                look.space(&id).unwrap_or(("none".into(), true, id.clone()));
            (rank(&access, sealed) < 2).then(|| Need {
                purpose: format!("space-delete:{id}"),
                reason: format!(
                    "delete the space “{}” (its entries become Unsorted, which approved agents may read)",
                    short(&name)
                ),
            })
        }
        ("POST", "/api/agents/{slug}/token") => {
            let slug = p("slug");
            fixed(
                format!("agent-token:{slug}"),
                format!("make a new access token for {slug}"),
            )
        }
        ("POST", "/api/agents/{slug}/config/{action}") => {
            let slug = p("slug");
            (p("action") == "apply"
                && body.get("transport").and_then(Value::as_str) == Some("http"))
            .then(|| Need {
                purpose: format!("agent-token:{slug}"),
                reason: format!("make a new access token for {slug}"),
            })
        }
        ("GET", "/api/agents/{slug}/snippet") => {
            let slug = p("slug");
            query
                .iter()
                .any(|(k, v)| k == "transport" && v != "stdio")
                .then(|| Need {
                    purpose: format!("agent-token:{slug}"),
                    reason: format!("make a new access token for {slug}"),
                })
        }
        ("POST", "/api/lock/owner-confirmed") => {
            fixed("lock:owner".into(), "confirm that you own this Mac".into())
        }
        ("POST", "/api/lock/touch-id/enroll") => {
            fixed("lock:enroll".into(), "set up Touch ID for CORTEX".into())
        }
        ("PUT", "/api/p6b/router/mode") => {
            let m = body.get("mode").and_then(Value::as_str).unwrap_or("off");
            if m == "off" {
                None
            } else {
                bound(
                    "outbound:router".into(),
                    format!("let CORTEX send questions to AI providers on its own ({m})"),
                )
            }
        }
        ("PUT", "/api/permissions") => {
            let access = body.get("access").and_then(Value::as_str).unwrap_or("none");
            if access == "none" {
                None
            } else {
                bound(
                    "permissions".into(),
                    format!("let an AI agent {access} in a space"),
                )
            }
        }
        ("POST", "/api/proxy/apps") => {
            let name = body.get("name").and_then(Value::as_str).unwrap_or("an app");
            let kind = body
                .get("upstream_kind")
                .and_then(Value::as_str)
                .unwrap_or("?");
            let to = body
                .get("upstream_base")
                .and_then(Value::as_str)
                .map_or_else(|| format!("the {kind} default"), short);
            bound(
                "outbound:proxy".into(),
                format!(
                    "add “{}” to the Memory Proxy: it sends to {to}",
                    short(name)
                ),
            )
        }
        ("POST", "/api/proxy/apps/{slug}") => {
            let any_on = ["enabled", "inject", "store"]
                .iter()
                .any(|k| body.get(*k) == Some(&Value::Bool(true)));
            if any_on {
                bound(
                    "outbound:proxy".into(),
                    format!("turn on the Memory Proxy for “{}”", short(&p("slug"))),
                )
            } else {
                None
            }
        }
        ("POST", "/api/p6b/council") => bound(
            "outbound:council".into(),
            "ask the council of AI providers".into(),
        ),
        ("PUT", "/api/learn/settings") => {
            if on(body.pointer("/ankiconnect/enabled").unwrap_or(&Value::Null)) {
                bound(
                    "outbound:ankiconnect".into(),
                    "open CORTEX's cards to other apps (AnkiConnect)".into(),
                )
            } else {
                None
            }
        }
        ("POST", "/api/learn/ankiconnect") => bound(
            "outbound:ankiconnect".into(),
            "let an AnkiConnect request act on your cards".into(),
        ),
        ("POST", "/api/export") => bound(
            "export:preservation".into(),
            format!(
                "export your CORTEX record to {}",
                body.get("to")
                    .and_then(Value::as_str)
                    .map_or_else(|| "the exports folder".to_string(), short)
            ),
        ),
        ("POST", "/api/tables/export") => {
            bound("export:table".into(), "export a table to a file".into())
        }
        ("POST", "/api/notebooks/{id}/export") => bound(
            format!("export:notebook:{}", p("id")),
            "export a notebook to a folder".into(),
        ),
        ("POST", "/api/backup") => bound(
            "export:backup".into(),
            format!(
                "write a backup of your whole record to {}",
                short(body.get("to").and_then(Value::as_str).unwrap_or("a folder"))
            ),
        ),
        // spec 22 §3: the one way out of the built-in AI; the proof names the model
        ("POST", "/api/builtin/download") => {
            let model = body.get("model").and_then(Value::as_str).unwrap_or("");
            let what = cortex_core::models::entry(model).map_or_else(
                || short(model),
                |e| format!("{} ({}) from {}", e.display, e.size_text(), e.host()),
            );
            bound(
                format!("outbound:model_download:{}", short(model)),
                format!("download the built-in AI model {what}"),
            )
        }
        // 06 §6.14: the dry run is free, destroying an entry needs Touch ID in the app (D-067)
        ("POST", "/api/forget") => on(body.get("confirm").unwrap_or(&Value::Null)).then(|| Need {
            purpose: format!("forget:{}", hash()),
            reason: format!(
                "forget the entry {} for good (it cannot be undone)",
                short(body.get("id").and_then(Value::as_str).unwrap_or(""))
            ),
        }),
        ("POST", "/api/plugins/{id}/grant") => {
            let id = p("id");
            let plain: String = id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                .take(60)
                .collect();
            bound(
                format!("plugin:{plain}"),
                format!(
                    "let the plugin “{}” run with the rights it asks for",
                    short(&id)
                ),
            )
        }
        _ => None,
    };
    Ok(n)
}

/// The record's answers for [`need`].
struct Db<'a>(&'a State);

impl Lookup for Db<'_> {
    fn space(&self, id: &str) -> Option<(String, bool, String)> {
        let r = self.0.db().reader().ok()?;
        r.query_row(
            "SELECT ai_access, sealed, name FROM spaces WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get::<_, i64>(1)? == 1, x.get(2)?)),
        )
        .ok()
    }
}

/// [`need`] for a raw method, path (with its query) and body — what the shell sends to
/// `POST /api/la/challenge {"request": …}`. Matches the path against [`GUARDED`] segment by
/// segment, decoding parameters like axum does; a request it cannot read needs no challenge.
pub fn need_for_raw(
    s: &State,
    method: &str,
    full: &str,
    body: &Value,
) -> Result<Option<Need>, ApiError> {
    let Ok(uri) = full.parse::<axum::http::Uri>() else {
        return Ok(None);
    };
    let query: Vec<(String, String)> = Query::<Vec<(String, String)>>::try_from_uri(&uri)
        .map(|Query(q)| q)
        .unwrap_or_default();
    let m = if method == "HEAD" { "GET" } else { method };
    for (gm, tpl) in GUARDED.iter().chain(CONFIRMABLE.iter()) {
        if *gm != m {
            continue;
        }
        if let Some(params) = match_template(tpl, uri.path()) {
            return need(m, tpl, &params, &query, body, &Db(s));
        }
    }
    Ok(None)
}

/// The decoded parameters when `path` matches `template` (literal segments compared raw, as the
/// router does).
fn match_template(template: &str, path: &str) -> Option<HashMap<String, String>> {
    let t: Vec<&str> = template.trim_start_matches('/').split('/').collect();
    let p: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if t.len() != p.len() {
        return None;
    }
    let mut out = HashMap::new();
    for (a, b) in t.iter().zip(&p) {
        if let Some(name) = a.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
            out.insert(name.to_string(), percent_decode(b)?);
        } else if a != b {
            return None;
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The answer to a caller that may not, or did not, confirm.
fn refused(caller: &Caller, need: &Need, why: &str) -> Response {
    let hint = match caller.class {
        Class::App | Class::Window => "The app asks for Touch ID; confirm it there.",
        _ => "Do it in the CORTEX app; it asks for Touch ID.",
    };
    ApiError::new(
        "NEEDS_CONFIRMATION",
        format!("This needs your Touch ID in the CORTEX app ({why})."),
    )
    .hint(hint)
    .details(serde_json::json!({"touch_id": true, "purpose": need.purpose}))
    .into_response()
}

/// The guard: the routes of [`GUARDED`] take only the signed app on the socket with a valid proof
/// for exactly that request. Runs after routing (it is a layer of the router), on the matched
/// template and the parameters and query as the handler's extractors decode them.
pub async fn guard(AxState(s): AxState<Arc<State>>, req: Request, next: Next) -> Response {
    let Some(template) = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string())
    else {
        return next.run(req).await;
    };
    let method = req.method().as_str().to_string();
    let m = if method == "HEAD" { "GET" } else { &method };
    let confirmable = CONFIRMABLE.contains(&(m, template.as_str()));
    if !confirmable && !GUARDED.contains(&(m, template.as_str())) {
        return next.run(req).await;
    }
    let (mut parts, body) = req.into_parts();
    let Ok(Path(params)) =
        Path::<HashMap<String, String>>::from_request_parts(&mut parts, &()).await
    else {
        return ApiError::new("INVALID_ARGUMENT", "the path cannot be read").into_response();
    };
    let Ok(Query(query)) = Query::<Vec<(String, String)>>::try_from_uri(&parts.uri) else {
        return ApiError::new("INVALID_ARGUMENT", "the query cannot be read").into_response();
    };
    let Ok(bytes) = axum::body::to_bytes(body, 4 * 1024 * 1024).await else {
        return ApiError::new("INVALID_ARGUMENT", "body too large").into_response();
    };
    let mut json: Value = if bytes.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let n = match need(&method, &template, &params, &query, &json, &Db(&s)) {
        Err(e) => return e.into_response(),
        Ok(None) => {
            return next
                .run(Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        Ok(Some(n)) => n,
    };
    let caller = parts
        .extensions
        .get::<Caller>()
        .cloned()
        .unwrap_or_else(|| Caller::of(Class::Unknown));
    let on_socket = parts.extensions.get::<crate::api::Via>() == Some(&crate::api::Via::Uds);
    if confirmable && json.get("la_proof").is_none() {
        // no proof: the core decides whether the move opens anything (and refuses it then);
        // tests of other features count as confirmed
        if s.callers().proofs_waived() {
            parts.extensions.insert(Confirmed);
        }
        return next
            .run(Request::from_parts(parts, Body::from(bytes)))
            .await;
    }
    if !s.callers().proofs_waived() {
        if !caller.is_app() || !on_socket {
            return refused(&caller, &n, "only the signed app can confirm it");
        }
        let proof = json.get("la_proof").cloned();
        if let Err(e) = crate::la_proof::verify(&s, &caller, proof.as_ref(), &n.purpose) {
            return refused(&caller, &n, &e.message);
        }
    }
    let body = match json.as_object_mut() {
        Some(o) if o.contains_key("la_proof") => {
            o.remove("la_proof");
            let b = serde_json::to_vec(&json).unwrap_or_default();
            parts
                .headers
                .insert(axum::http::header::CONTENT_LENGTH, b.len().into());
            Body::from(b)
        }
        _ => Body::from(bytes),
    };
    tracing::info!(event = "security.confirmed", purpose = %n.purpose);
    parts.extensions.insert(Confirmed);
    next.run(Request::from_parts(parts, body)).await
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::needless_pass_by_value,
        reason = "test code"
    )]
    use super::*;
    use serde_json::json;

    struct Fake;
    impl Lookup for Fake {
        fn space(&self, id: &str) -> Option<(String, bool, String)> {
            match id {
                "spc_med" => Some(("local_only".into(), false, "Medical".into())),
                "spc_sealed" => Some(("all".into(), true, "Diary".into())),
                "spc_open" => Some(("all".into(), false, "Work".into())),
                _ => None,
            }
        }
    }

    fn n(
        m: &str,
        tpl: &str,
        params: &[(&str, &str)],
        q: &[(&str, &str)],
        b: &Value,
    ) -> Option<String> {
        let params = params
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let q: Vec<(String, String)> = q
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        need(m, tpl, &params, &q, b, &Fake)
            .unwrap()
            .map(|n| n.purpose)
    }

    #[test]
    fn forgetting_needs_touch_id_the_dry_run_does_not() {
        let f = "/api/forget";
        assert_eq!(n("POST", f, &[], &[], &json!({"id": "rec_1"})), None);
        let a = n(
            "POST",
            f,
            &[],
            &[],
            &json!({"id": "rec_1", "confirm": true}),
        )
        .unwrap();
        let b = n(
            "POST",
            f,
            &[],
            &[],
            &json!({"id": "rec_2", "confirm": true}),
        )
        .unwrap();
        assert!(a.starts_with("forget:"), "{a}");
        assert_ne!(a, b, "a proof for one entry is no proof for another");
    }

    #[test]
    fn what_needs_touch_id_and_what_does_not() {
        let set = "/api/settings/{key}";
        let up = n(
            "PUT",
            set,
            &[("key", "updates.check")],
            &[],
            &json!({"value": true}),
        )
        .unwrap();
        assert!(up.starts_with("settings:updates.check:"), "{up}");
        // bound to the value
        let api = n(
            "PUT",
            set,
            &[("key", "memory.mode")],
            &[],
            &json!({"value": "api"}),
        )
        .unwrap();
        let local = n(
            "PUT",
            set,
            &[("key", "memory.mode")],
            &[],
            &json!({"value": "local"}),
        )
        .unwrap();
        assert_ne!(api, local);
        assert_eq!(
            n(
                "PUT",
                set,
                &[("key", "updates.check")],
                &[],
                &json!({"value": false})
            ),
            None
        );
        assert_eq!(
            n(
                "PUT",
                set,
                &[("key", "memory.mode")],
                &[],
                &json!({"value": "no_ai"})
            ),
            None
        );
        assert_eq!(
            n(
                "PUT",
                set,
                &[("key", "onboarding.completed_at")],
                &[],
                &json!({"value": 5})
            ),
            None
        );
        // an unknown key never reaches the handler from the guard
        let p: HashMap<String, String> = [("key".to_string(), "no.such".to_string())].into();
        assert!(need("PUT", set, &p, &[], &json!({}), &Fake).is_err());
        // spaces: opening needs it, closing does not
        let sp = "/api/spaces/{id}";
        assert!(n(
            "PATCH",
            sp,
            &[("id", "spc_med")],
            &[],
            &json!({"ai_access": "all"})
        )
        .is_some());
        assert_eq!(
            n(
                "PATCH",
                sp,
                &[("id", "spc_med")],
                &[],
                &json!({"ai_access": "none"})
            ),
            None
        );
        assert_eq!(
            n(
                "PATCH",
                sp,
                &[("id", "spc_med")],
                &[],
                &json!({"sealed": true})
            ),
            None
        );
        assert!(n(
            "PATCH",
            sp,
            &[("id", "spc_sealed")],
            &[],
            &json!({"sealed": false})
        )
        .is_some());
        assert_eq!(
            n(
                "PATCH",
                sp,
                &[("id", "spc_med")],
                &[],
                &json!({"name": "x"})
            ),
            None
        );
        assert!(n("DELETE", sp, &[("id", "spc_med")], &[], &Value::Null).is_some());
        assert!(n("DELETE", sp, &[("id", "spc_sealed")], &[], &Value::Null).is_some());
        assert_eq!(
            n("DELETE", sp, &[("id", "spc_open")], &[], &Value::Null),
            None
        );
        // moves: the core decides; the guard names the purpose a proof would carry
        let mv = "/api/spaces/move";
        let body = json!({"object_type": "record", "object_id": "rec_med", "space": null});
        assert!(n("POST", mv, &[], &[], &body).is_some_and(|p| p.starts_with("open:")));
        let inbox = [("id", "inb_1"), ("action", "resolve")];
        assert!(n("POST", "/api/inbox/{id}/{action}", &inbox, &[], &json!({})).is_some());
        let les = json!({"scope": "global"});
        assert!(n("PATCH", "/api/lessons/{id}", &[("id", "les_1")], &[], &les).is_some());
        // tokens, also Copy Config and Set-Up; HEAD is GET
        assert!(n(
            "POST",
            "/api/agents/{slug}/token",
            &[("slug", "cursor")],
            &[],
            &Value::Null
        )
        .is_some());
        let cfg = "/api/agents/{slug}/config/{action}";
        assert!(n(
            "POST",
            cfg,
            &[("slug", "cursor"), ("action", "apply")],
            &[],
            &json!({"transport": "http"})
        )
        .is_some());
        assert_eq!(
            n(
                "POST",
                cfg,
                &[("slug", "cursor"), ("action", "apply")],
                &[],
                &json!({"transport": "stdio"})
            ),
            None
        );
        let sn = "/api/agents/{slug}/snippet";
        assert!(n(
            "GET",
            sn,
            &[("slug", "cursor")],
            &[("transport", "http")],
            &Value::Null
        )
        .is_some());
        assert!(n(
            "HEAD",
            sn,
            &[("slug", "cursor")],
            &[("transport", "http")],
            &Value::Null
        )
        .is_some());
        assert!(n(
            "GET",
            sn,
            &[("slug", "cursor")],
            &[("transport", "stdio"), ("transport", "http")],
            &Value::Null
        )
        .is_some());
        assert_eq!(n("GET", sn, &[("slug", "cursor")], &[], &Value::Null), None);
        // the lock
        assert_eq!(
            n("POST", "/api/lock/owner-confirmed", &[], &[], &json!({})).as_deref(),
            Some("lock:owner")
        );
        assert_eq!(
            n("POST", "/api/lock/touch-id/enroll", &[], &[], &json!({})).as_deref(),
            Some("lock:enroll")
        );
        // ways out: on needs it, off does not
        assert!(n(
            "PUT",
            "/api/p6b/router/mode",
            &[],
            &[],
            &json!({"mode": "auto"})
        )
        .is_some());
        assert_eq!(
            n(
                "PUT",
                "/api/p6b/router/mode",
                &[],
                &[],
                &json!({"mode": "off"})
            ),
            None
        );
        assert!(n("POST", "/api/proxy/apps", &[], &[], &json!({})).is_some());
        assert!(n(
            "POST",
            "/api/proxy/apps/{slug}",
            &[("slug", "x")],
            &[],
            &json!({"enabled": true})
        )
        .is_some());
        assert_eq!(
            n(
                "POST",
                "/api/proxy/apps/{slug}",
                &[("slug", "x")],
                &[],
                &json!({"enabled": false})
            ),
            None
        );
        assert!(n("POST", "/api/p6b/council", &[], &[], &json!({})).is_some());
        assert!(n(
            "PUT",
            "/api/learn/settings",
            &[],
            &[],
            &json!({"ankiconnect": {"enabled": true}})
        )
        .is_some());
        assert_eq!(
            n(
                "PUT",
                "/api/learn/settings",
                &[],
                &[],
                &json!({"rollover_hour": 4})
            ),
            None
        );
        // exports and backups, bound to the folder; a passphrase never enters the hash
        let b1 = n(
            "POST",
            "/api/backup",
            &[],
            &[],
            &json!({"to": "/a", "passphrase": "x"}),
        )
        .unwrap();
        let b2 = n(
            "POST",
            "/api/backup",
            &[],
            &[],
            &json!({"to": "/a", "passphrase": "y"}),
        )
        .unwrap();
        let b3 = n(
            "POST",
            "/api/backup",
            &[],
            &[],
            &json!({"to": "/b", "passphrase": "x"}),
        )
        .unwrap();
        assert_eq!(b1, b2);
        assert_ne!(b1, b3);
        assert!(n("POST", "/api/export", &[], &[], &json!({})).is_some());
        assert!(n("POST", "/api/tables/export", &[], &[], &json!({})).is_some());
        assert!(n(
            "POST",
            "/api/notebooks/{id}/export",
            &[("id", "nb_1")],
            &[],
            &json!({})
        )
        .is_some());
        // the hash does not depend on the order of keys
        let a = n(
            "POST",
            "/api/proxy/apps",
            &[],
            &[],
            &json!({"name": "a", "upstream_kind": "openai"}),
        )
        .unwrap();
        let b = n(
            "POST",
            "/api/proxy/apps",
            &[],
            &[],
            &json!({"upstream_kind": "openai", "name": "a"}),
        )
        .unwrap();
        assert_eq!(a, b);
    }

    /// Every guarded template is a route of the service: a renamed route cannot drop out of the
    /// guard unnoticed.
    #[test]
    fn every_guarded_template_is_a_route() {
        let src = [
            include_str!("api.rs"),
            include_str!("ship_api.rs"),
            include_str!("spaces_api.rs"),
            include_str!("setup_api.rs"),
            include_str!("mcp_host.rs"),
            include_str!("lock.rs"),
            include_str!("p6b_api.rs"),
            include_str!("p6l_api.rs"),
            include_str!("p6a_proxy.rs"),
            include_str!("learn_api.rs"),
            include_str!("tables_api.rs"),
            include_str!("notebooks_api.rs"),
            include_str!("memory_api.rs"),
            include_str!("forget_api.rs"),
            include_str!("builtin_api.rs"),
            include_str!("plugins_api.rs"),
            include_str!("p7_api.rs"),
        ]
        .concat();
        for (_, tpl) in GUARDED.iter().chain(CONFIRMABLE.iter()) {
            assert!(src.contains(&format!("\"{tpl}\"")), "{tpl} is no route");
        }
    }

    #[test]
    fn raw_paths_decode_like_the_router() {
        let m = match_template("/api/settings/{key}", "/api/settings/memory%2Emode").unwrap();
        assert_eq!(m["key"], "memory.mode");
        assert!(match_template("/api/settings/{key}", "/api/%73ettings/memory.mode").is_none());
        assert!(match_template("/api/settings/{key}", "/api/settings/%ZZ").is_none());
    }
}
