//! The memory proxy in the service (07 §6): `127.0.0.1:7777`, off by default, one registration per
//! app (`proxy_apps`). The pure parts (app path, injection, headers, stream copy, error bodies) are
//! in the `cortex-proxy` crate; here they meet recall, the record and the upstream connection.
//!
//! * The upstream is the app's registered base, never anything from the request.
//! * Memory is added only for a known app with a valid key, switched on, approved like an MCP agent
//!   (`agent_clients.slug = proxy:<slug>`), and while the record is open; otherwise the request
//!   goes on unchanged with `x-cortex-memory: skipped; reason=…`. Recall has 300 ms; when it is late
//!   the request goes on without memory (fail-open).
//! * Streams are passed on chunk by chunk as they arrive; a bounded copy (1,024 chunks) feeds the
//!   parser. A full copy channel drops the copy, never the client's bytes (the stored answer is then
//!   marked `partial`).
//! * After the answer, off the response path: new user turns and the answer become records
//!   (conversation = `conv_key`, source `proxy_<kind>`), unless the app says `store = false` or
//!   the record is locked. The block itself is never stored, only the recall id.
//! * API keys go to the upstream unchanged and are never stored or logged.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Request, State as AxState};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::recall::{self, RecallRequest};
use cortex_proxy::{self as px, Kind};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The proxy's port (07 §1.3).
pub const PORT: u16 = 7777;
const MAX_BODY: usize = 32 * 1024 * 1024;
const MAX_STREAMS: usize = 64;
const RECALL_TIMEOUT: Duration = Duration::from_millis(300);
const BLOCK_TTL: Duration = Duration::from_secs(30 * 60);

/// One registered app.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the switches of a `proxy_apps` row"
)]
pub struct App {
    id: i64,
    slug: String,
    name: String,
    key_hash: Vec<u8>,
    kind: Kind,
    kind_name: String,
    base: String,
    enabled: bool,
    inject: bool,
    store: bool,
    automated: bool,
    budget: u32,
}

/// The proxy's own state next to the service's.
#[derive(Default)]
pub struct Proxy {
    streams: AtomicUsize,
    /// `conv_key` → (question, block, made at): the same block inside one tool loop (07 §6.4).
    blocks: Mutex<HashMap<String, (String, String, String, Instant)>>,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Proxy").finish_non_exhaustive()
    }
}

type Shared = (Arc<State>, Arc<Proxy>);

// ---------------------------------------------------------------- registry (lock-guarded API)

/// Settings → Memory Proxy: the app registry (behind the lock guard).
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/proxy/apps", get(apps_list).post(apps_add))
        .route("/api/proxy/apps/{slug}", post(apps_set).delete(apps_remove))
        .route("/api/proxy/switch", post(switch))
}

/// The running proxy server, if any: switched on and off without a restart (critic A, finding 12).
static RUNNING: Mutex<Option<tokio::task::AbortHandle>> = Mutex::new(None);

fn running() -> bool {
    RUNNING
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|h| !h.is_finished()))
        .unwrap_or(false)
}

/// Start the server task (when it is not running yet).
pub(crate) fn launch(state: Arc<State>) {
    let Ok(mut g) = RUNNING.lock() else { return };
    if g.as_ref().is_some_and(|h| !h.is_finished()) {
        return;
    }
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], PORT));
    let task = tokio::spawn(async move {
        if let Err(e) = serve(state, addr).await {
            tracing::warn!(event = "proxy.failed", error = %e);
        }
    });
    *g = Some(task.abort_handle());
}

fn halt() {
    if let Ok(mut g) = RUNNING.lock() {
        if let Some(h) = g.take() {
            h.abort();
        }
    }
}

#[derive(Deserialize)]
struct SwitchBody {
    on: bool,
}

/// `POST /api/proxy/switch {on}`: the setting and the server together, at once (07 §6.1). Only the
/// person switches it.
async fn switch(
    AxState(s): AxState<Arc<State>>,
    headers: HeaderMap,
    Json(b): Json<SwitchBody>,
) -> ApiResult<Json<Value>> {
    crate::p6a_api::person(&headers)?;
    let s2 = s.clone();
    tokio::task::spawn_blocking(move || -> cortex_core::Result<()> {
        let w = s2.db().writer();
        cortex_core::db::set_setting(&w, "proxy.enabled", &json!(b.on), s2.now())
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    if b.on {
        launch(s.clone());
        // a port that is taken shows at once, not as a silent "on"
        tokio::time::sleep(Duration::from_millis(150)).await;
    } else {
        halt();
    }
    Ok(Json(
        json!({"enabled": b.on, "listening": running(), "port": PORT}),
    ))
}

fn slug_of(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_string();
    let mut out = String::new();
    for c in s.chars() {
        if !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    out.chars().take(40).collect()
}

fn new_key() -> String {
    use rand::Rng;
    const ALPHA: &[u8] = b"abcdefghijkmnopqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    (0..16)
        .map(|_| char::from(ALPHA[rng.gen_range(0..ALPHA.len())]))
        .collect()
}

/// The Base-URL an app is given (07 §6.2).
#[must_use]
pub fn base_url(kind: Kind, slug: &str, key: &str) -> String {
    match kind {
        Kind::Anthropic => format!("http://127.0.0.1:{PORT}/a/{slug}.{key}/"),
        Kind::OpenAi => format!("http://127.0.0.1:{PORT}/a/{slug}.{key}/v1"),
    }
}

async fn apps_list(AxState(s): AxState<Arc<State>>) -> ApiResult<Json<Value>> {
    let v = tokio::task::spawn_blocking(move || -> cortex_core::Result<Value> {
        let r = s.db().reader()?;
        let mut st = r.prepare(
            "SELECT a.slug, a.name, a.upstream_kind, a.upstream_base, a.enabled, a.inject, a.store, a.budget_tokens, \
                    (SELECT COALESCE(sum(requests), 0) FROM proxy_stats p WHERE p.app_id = a.id AND p.day = date('now')), \
                    (SELECT COALESCE(sum(injected), 0) FROM proxy_stats p WHERE p.app_id = a.id AND p.day = date('now')) \
               FROM proxy_apps a ORDER BY a.name",
        )?;
        let rows = st.query_map([], |x| {
            Ok(json!({"slug": x.get::<_, String>(0)?, "name": x.get::<_, String>(1)?,
                      "upstream_kind": x.get::<_, String>(2)?, "upstream_base": x.get::<_, String>(3)?,
                      "enabled": x.get::<_, bool>(4)?, "inject": x.get::<_, bool>(5)?, "store": x.get::<_, bool>(6)?,
                      "budget_tokens": x.get::<_, i64>(7)?, "requests_today": x.get::<_, i64>(8)?,
                      "injected_today": x.get::<_, i64>(9)?}))
        })?;
        let enabled = cortex_core::db::get_setting(&r, "proxy.enabled")?
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok(json!({"enabled": enabled, "listening": running(), "port": PORT, "apps": rows.collect::<std::result::Result<Vec<_>, _>>()?}))
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct AddBody {
    name: String,
    upstream_kind: String,
    #[serde(default)]
    upstream_base: Option<String>,
}

fn default_base(kind: &str) -> Option<&'static str> {
    match kind {
        "anthropic" => Some("https://api.anthropic.com"),
        "openai" => Some("https://api.openai.com/v1"),
        _ => None,
    }
}

/// `POST /api/proxy/apps {name, upstream_kind, upstream_base?}`: the key is shown once, in the
/// Base-URL; only its hash is kept.
async fn apps_add(
    AxState(s): AxState<Arc<State>>,
    headers: HeaderMap,
    Json(b): Json<AddBody>,
) -> ApiResult<Json<Value>> {
    crate::p6a_api::person(&headers)?;
    let kind = Kind::parse(&b.upstream_kind).ok_or_else(|| {
        ApiError::new(
            "INVALID_ARGUMENT",
            "upstream_kind is anthropic, openai or openai_compatible",
        )
    })?;
    let base = match (b.upstream_kind.as_str(), b.upstream_base.as_deref()) {
        ("openai_compatible" | "anthropic" | "openai", Some(u)) => u.to_string(),
        (k, None) => default_base(k)
            .ok_or_else(|| {
                ApiError::new(
                    "INVALID_ARGUMENT",
                    "an OpenAI-compatible app needs its base URL",
                )
            })?
            .to_string(),
        _ => return Err(ApiError::new("INVALID_ARGUMENT", "bad upstream")),
    };
    if !(base.starts_with("https://")
        || base.starts_with("http://127.0.0.1")
        || base.starts_with("http://localhost")
        || base.starts_with("http://[::1]"))
    {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the upstream must be https, or plain http on this Mac only",
        ));
    }
    let slug = slug_of(&b.name);
    if slug.is_empty() {
        return Err(ApiError::new("INVALID_ARGUMENT", "the app needs a name"));
    }
    let key = new_key();
    let hash = px::key_hash(&key);
    let (name, kind_name, base2, slug2) = (
        b.name.clone(),
        b.upstream_kind.clone(),
        base.clone(),
        slug.clone(),
    );
    tokio::task::spawn_blocking(move || -> cortex_core::Result<()> {
        let w = s.db().writer();
        w.execute(
            "INSERT INTO proxy_apps(slug, name, key_hash, upstream_kind, upstream_base, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![slug2, name, hash.as_slice(), kind_name, base2, s.now()],
        )?;
        Ok(())
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
    .map_err(|e| match e {
        cortex_core::Error::Db(_) => ApiError::new("CONFLICT", "an app with this name exists"),
        other => ApiError::from(other),
    })?;
    Ok(Json(
        json!({"slug": slug, "base_url": base_url(kind, &slug, &key), "upstream_base": base,
                    "note": "Copy this address now; the key in it is not shown again."}),
    ))
}

#[derive(Deserialize)]
struct SetBody {
    enabled: Option<bool>,
    inject: Option<bool>,
    store: Option<bool>,
    budget_tokens: Option<u32>,
}

async fn apps_set(
    AxState(s): AxState<Arc<State>>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(b): Json<SetBody>,
) -> ApiResult<Json<Value>> {
    crate::p6a_api::person(&headers)?;
    let n = tokio::task::spawn_blocking(move || -> cortex_core::Result<usize> {
        let w = s.db().writer();
        let mut n = 0;
        for (col, v) in [
            ("enabled", b.enabled),
            ("inject", b.inject),
            ("store", b.store),
        ] {
            if let Some(v) = v {
                n += w.execute(
                    &format!("UPDATE proxy_apps SET {col} = ?2 WHERE slug = ?1"),
                    params![slug, v],
                )?;
            }
        }
        if let Some(t) = b.budget_tokens {
            n += w.execute(
                "UPDATE proxy_apps SET budget_tokens = ?2 WHERE slug = ?1",
                params![slug, t.clamp(300, 8_000)],
            )?;
        }
        Ok(n)
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    if n == 0 {
        return Err(ApiError::new(
            "NOT_FOUND",
            "no such app, or nothing to change",
        ));
    }
    Ok(Json(json!({"ok": true})))
}

async fn apps_remove(
    AxState(s): AxState<Arc<State>>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> ApiResult<Json<Value>> {
    crate::p6a_api::person(&headers)?;
    let n = tokio::task::spawn_blocking(move || -> cortex_core::Result<usize> {
        Ok(s.db()
            .writer()
            .execute("DELETE FROM proxy_apps WHERE slug = ?1", [slug])?)
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    Ok(Json(json!({"removed": n})))
}

// ---------------------------------------------------------------- the proxy listener

/// The router of the proxy port (not the API: no token, no lock guard — it answers a locked record
/// itself, without memory).
pub fn proxy_router(state: Arc<State>) -> Router {
    let shared: Shared = (state, Arc::new(Proxy::default()));
    Router::new()
        .route("/healthz", get(|| async { Json(json!({"ok": true})) }))
        .fallback(handle)
        .with_state(shared)
}

/// Serve the proxy on `addr` (127.0.0.1:7777) until the task is dropped. The service starts it
/// when `settings.proxy.enabled` is true.
pub async fn serve(state: Arc<State>, addr: std::net::SocketAddr) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, proxy_router(state)).await
}

/// Start the proxy when `settings.proxy.enabled` is true (07 §6.1: off by default). A port that is
/// taken is logged, never fatal for the service.
pub async fn start_if_enabled(state: Arc<State>) {
    let s = state.clone();
    let on = tokio::task::spawn_blocking(move || {
        s.db()
            .reader()
            .ok()
            .and_then(|r| {
                cortex_core::db::get_setting(&r, "proxy.enabled")
                    .ok()
                    .flatten()
            })
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false);
    if on {
        launch(state);
    }
}

fn load_app(s: &State, slug: &str) -> cortex_core::Result<Option<App>> {
    let r = s.db().reader()?;
    Ok(r.query_row(
        "SELECT id, slug, name, key_hash, upstream_kind, upstream_base, enabled, inject, store, automated, budget_tokens \
           FROM proxy_apps WHERE slug = ?1",
        [slug],
        |x| {
            let kind_name: String = x.get(4)?;
            Ok(App {
                id: x.get(0)?,
                slug: x.get(1)?,
                name: x.get(2)?,
                key_hash: x.get(3)?,
                kind: Kind::parse(&kind_name).unwrap_or(Kind::OpenAi),
                kind_name,
                base: x.get(5)?,
                enabled: x.get(6)?,
                inject: x.get(7)?,
                store: x.get(8)?,
                automated: x.get(9)?,
                budget: u32::try_from(x.get::<_, i64>(10)?).unwrap_or(1_500),
            })
        },
    )
    .optional()?)
}

fn stat(
    s: &State,
    app: i64,
    f: impl FnOnce(&rusqlite::Connection, &str) -> rusqlite::Result<usize>,
) {
    let day = cortex_core::ledger::ledger_day(&jiff::tz::TimeZone::UTC, s.now());
    let w = s.db().writer();
    let _ = w.execute(
        "INSERT OR IGNORE INTO proxy_stats(app_id, day) VALUES (?1, ?2)",
        params![app, day],
    );
    let _ = f(&w, &day);
}

fn skipped(s: &State, app: i64, reason: &str) {
    let reason = reason.to_string();
    stat(s, app, |w, day| {
        w.execute(
            "UPDATE proxy_stats SET requests = requests + 1, \
               skipped = json_set(skipped, ?3, COALESCE(json_extract(skipped, ?3), 0) + 1) WHERE app_id = ?1 AND day = ?2",
            params![app, day, format!("$.{reason}")],
        )
    });
}

fn kind_for_path(rest: &str) -> Kind {
    if rest.starts_with("/v1/messages") {
        Kind::Anthropic
    } else {
        Kind::OpenAi
    }
}

fn error(kind: Kind, status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(px::error_body(kind, code, message))).into_response()
}

async fn handle(AxState((s, p)): AxState<Shared>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let headers: Vec<(String, String)> = req
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_string(), v.to_string()))
        })
        .collect();
    let Some((slug, key, rest)) = px::app_path(&path) else {
        return unknown_app(&s, &path, method, &headers, req).await;
    };
    let s2 = s.clone();
    let app = tokio::task::spawn_blocking(move || load_app(&s2, &slug))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
    let valid = app.as_ref().is_some_and(|a| {
        use subtle::ConstantTimeEq;
        bool::from(a.key_hash.as_slice().ct_eq(px::key_hash(&key).as_slice()))
    });
    let Some(app) = app.filter(|_| valid) else {
        return unknown_app(&s, &rest, method, &headers, req).await;
    };
    let Ok(body) = axum::body::to_bytes(req.into_body(), MAX_BODY).await else {
        return error(
            app.kind,
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_too_large",
            "The request is larger than 32 MB.",
        );
    };
    if p.streams.load(Ordering::SeqCst) >= MAX_STREAMS {
        let mut r = error(
            app.kind,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "Too many streams through the CORTEX proxy.",
        );
        r.headers_mut()
            .insert("retry-after", HeaderValue::from_static("1"));
        return r;
    }
    let url = px::upstream_url(&app.base, &rest);
    if !app.enabled || !px::injects(app.kind, &rest) || !app.inject || method != Method::POST {
        let reason = if app.enabled {
            "pass_through"
        } else {
            "app_disabled"
        };
        let s2 = s.clone();
        let id = app.id;
        let r2 = reason.to_string();
        let _ = tokio::task::spawn_blocking(move || skipped(&s2, id, &r2)).await;
        return forward(
            &s,
            &p,
            &app,
            method,
            url,
            &headers,
            body.to_vec(),
            format!("skipped; reason={reason}"),
            None,
        )
        .await;
    }
    let Ok(mut json_body) = serde_json::from_slice::<Value>(&body) else {
        return forward(
            &s,
            &p,
            &app,
            method,
            url,
            &headers,
            body.to_vec(),
            "skipped; reason=invalid_json".into(),
            None,
        )
        .await;
    };
    let locked = s.gate().is_locked();
    let ck = px::conv_key(&app.slug, app.kind, &json_body);
    let (memory, header) = if locked {
        (None, "skipped; reason=locked".to_string())
    } else {
        match memory_for(&s, &p, &app, &json_body, &ck).await {
            Ok((block, rid, tokens)) => (
                Some((block, rid.clone())),
                format!("injected; recall={rid}; tokens={tokens}"),
            ),
            Err(reason) => (None, format!("skipped; reason={reason}")),
        }
    };
    if let Some((block, _)) = &memory {
        px::inject(app.kind, px::Mode::System, &mut json_body, block);
    }
    let after = (!locked && app.store).then(|| Store {
        conv_key: ck,
        request: json_body.clone(),
        recall_id: memory.as_ref().map(|m| m.1.clone()),
    });
    let out = serde_json::to_vec(&json_body).unwrap_or_else(|_| body.to_vec());
    forward(&s, &p, &app, method, url, &headers, out, header, after).await
}

async fn unknown_app(
    s: &Arc<State>,
    rest: &str,
    method: Method,
    headers: &[(String, String)],
    req: Request,
) -> Response {
    let kind = kind_for_path(rest);
    let s2 = s.clone();
    let strict = tokio::task::spawn_blocking(move || {
        s2.db().reader().ok().and_then(|r| {
            cortex_core::db::get_setting(&r, "proxy.strict")
                .ok()
                .flatten()
        })
    })
    .await
    .ok()
    .flatten()
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
    if strict {
        return error(
            kind,
            StatusCode::FORBIDDEN,
            "permission_error",
            "Unknown app. Use the address CORTEX shows for this app.",
        );
    }
    let Ok(body) = axum::body::to_bytes(req.into_body(), MAX_BODY).await else {
        return error(
            kind,
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_too_large",
            "The request is larger than 32 MB.",
        );
    };
    let base = match kind {
        Kind::Anthropic => "https://api.anthropic.com",
        Kind::OpenAi => "https://api.openai.com/v1",
    };
    let app = App {
        id: 0,
        slug: String::new(),
        name: String::new(),
        key_hash: Vec::new(),
        kind,
        kind_name: String::new(),
        base: base.into(),
        enabled: false,
        inject: false,
        store: false,
        automated: false,
        budget: 0,
    };
    let url = px::upstream_url(base, rest.strip_prefix("/a").unwrap_or(rest));
    forward(
        s,
        &Arc::new(Proxy::default()),
        &app,
        method,
        url,
        headers,
        body.to_vec(),
        "skipped; reason=unknown_app".into(),
        None,
    )
    .await
}

/// Recall for the app, within 300 ms; the same block again for the same question of a conversation.
async fn memory_for(
    s: &Arc<State>,
    p: &Arc<Proxy>,
    app: &App,
    body: &Value,
    ck: &str,
) -> Result<(String, String, u32), String> {
    let Some(q) = px::last_user_query(body) else {
        return Err("no_question".into());
    };
    if let Ok(m) = p.blocks.lock() {
        if let Some((question, block, rid, at)) = m.get(ck) {
            if *question == q && at.elapsed() < BLOCK_TTL {
                return Ok((block.clone(), rid.clone(), 0));
            }
        }
    }
    let client = format!("proxy:{}", app.slug);
    let s2 = s.clone();
    let (budget, name, c2, q2, ck2) = (
        app.budget,
        app.slug.clone(),
        client.clone(),
        q.clone(),
        ck.to_string(),
    );
    let task = tokio::task::spawn_blocking(
        move || -> cortex_core::Result<Result<recall::RecallAnswer, String>> {
            // approved like an MCP agent (07 §6.2); a new app asks once
            {
                let w = s2.db().writer();
                let approval: Option<String> = w
                    .query_row(
                        "SELECT approval FROM agent_clients WHERE slug = ?1",
                        [&c2],
                        |r| r.get(0),
                    )
                    .optional()?;
                match approval.as_deref() {
                    Some("approved") => {}
                    Some(_) => return Ok(Err("not_approved".into())),
                    None => {
                        w.execute(
                        "INSERT INTO agent_clients(id, slug, display_name, kind, approval, first_seen) \
                         VALUES (?1, ?2, ?3, 'proxy', 'pending', ?4)",
                        params![cortex_core::ids::new_id("agt"), c2, name, s2.now()],
                    )?;
                        return Ok(Err("not_approved".into()));
                    }
                }
            }
            let counter = recall::tokens::Counter(recall::tokens::shared().get()?);
            let r = s2.db().reader()?;
            let embedder = cortex_core::embed::provider_from_settings(&r)?;
            let env = recall::Env {
                now_ms: s2.now(),
                caches: Some(s2.caches()),
                embedder: embedder.as_deref(),
                tokens: &counter,
            };
            let req = RecallRequest {
                query: q2,
                client: c2,
                budget_tokens: budget.clamp(recall::MIN_BUDGET, 8_000),
                conv_key: Some(ck2),
                channel: "proxy".into(),
                tool: "proxy".into(),
                ..RecallRequest::default()
            };
            let a = recall::recall(&r, &env, &req)?;
            drop(r);
            let w = s2.db().writer();
            recall::log::write(&w, &req, &a, s2.now())?;
            Ok(Ok(a))
        },
    );
    let started = Instant::now();
    let res = match tokio::time::timeout(RECALL_TIMEOUT, task).await {
        Ok(Ok(Ok(Ok(a)))) => a,
        Ok(Ok(Ok(Err(reason)))) => {
            let (s3, id, r3) = (s.clone(), app.id, reason.clone());
            let _ = tokio::task::spawn_blocking(move || skipped(&s3, id, &r3)).await;
            return Err(reason);
        }
        Err(_) => {
            let (s3, id) = (s.clone(), app.id);
            let _ = tokio::task::spawn_blocking(move || skipped(&s3, id, "timeout")).await;
            return Err("timeout".into());
        }
        _ => {
            let (s3, id) = (s.clone(), app.id);
            let _ = tokio::task::spawn_blocking(move || skipped(&s3, id, "recall_error")).await;
            return Err("recall_error".into());
        }
    };
    let block = px::memory_block(&app.slug, &res.text);
    if let Ok(mut m) = p.blocks.lock() {
        m.retain(|_, v| v.3.elapsed() < BLOCK_TTL);
        if m.len() < 1_000 {
            m.insert(
                ck.to_string(),
                (q, block.clone(), res.recall_id.clone(), Instant::now()),
            );
        }
    }
    let (s3, id, tokens, ms) = (s.clone(), app.id, res.tokens, started.elapsed().as_millis());
    let _ = tokio::task::spawn_blocking(move || {
        stat(&s3, id, |w, day| {
            w.execute(
                "UPDATE proxy_stats SET requests = requests + 1, injected = injected + 1, \
                   tokens_injected = tokens_injected + ?3, recall_p95_ms = max(COALESCE(recall_p95_ms, 0), ?4) \
                 WHERE app_id = ?1 AND day = ?2",
                params![id, day, tokens, i64::try_from(ms).unwrap_or(0)],
            )
        });
    })
    .await;
    Ok((block, res.recall_id, res.tokens))
}

/// What to store after the answer.
struct Store {
    conv_key: String,
    request: Value,
    recall_id: Option<String>,
}

enum Up {
    Head(u16, Vec<(String, String)>),
    Chunk(Vec<u8>),
    Failed,
}

/// Send to the upstream (in a blocking thread, `ureq`) and pass the answer on chunk by chunk.
#[allow(
    clippy::too_many_arguments,
    reason = "one request and what to do after it"
)]
async fn forward(
    s: &Arc<State>,
    p: &Arc<Proxy>,
    app: &App,
    method: Method,
    url: String,
    headers: &[(String, String)],
    body: Vec<u8>,
    memory_header: String,
    store: Option<Store>,
) -> Response {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Up>(64);
    let fwd = px::forward_headers(headers);
    let m = method.as_str().to_string();
    let kind = app.kind;
    std::thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(300))
            .redirects(0)
            .build();
        let mut r = agent.request(&m, &url);
        for (k, v) in &fwd {
            r = r.set(k, v);
        }
        let resp = match r.send_bytes(&body) {
            Ok(resp) | Err(ureq::Error::Status(_, resp)) => resp,
            Err(ureq::Error::Transport(_)) => {
                let _ = tx.blocking_send(Up::Failed);
                return;
            }
        };
        let head: Vec<(String, String)> = resp
            .headers_names()
            .into_iter()
            .filter(|n| {
                !matches!(
                    n.to_ascii_lowercase().as_str(),
                    "connection"
                        | "keep-alive"
                        | "transfer-encoding"
                        | "content-length"
                        | "content-encoding"
                )
            })
            .filter_map(|n| resp.header(&n).map(|v| (n.clone(), v.to_string())))
            .collect();
        if tx.blocking_send(Up::Head(resp.status(), head)).is_err() {
            return;
        }
        let mut reader = resp.into_reader();
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match std::io::Read::read(&mut reader, &mut buf) {
                Ok(0) | Err(_) => break,
                // the client went away: the upstream is closed by dropping the reader
                Ok(n) => {
                    if tx.blocking_send(Up::Chunk(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let Some(Up::Head(status, head)) = rx.recv().await else {
        let host = app
            .base
            .split('/')
            .nth(2)
            .unwrap_or("the provider")
            .to_string();
        if app.id != 0 {
            let (s2, id) = (s.clone(), app.id);
            let _ = tokio::task::spawn_blocking(move || {
                stat(&s2, id, |w, day| {
                    w.execute("UPDATE proxy_stats SET upstream_errors = upstream_errors + 1 WHERE app_id = ?1 AND day = ?2", params![id, day])
                });
            })
            .await;
        }
        return error(
            kind,
            StatusCode::BAD_GATEWAY,
            "upstream_unreachable",
            &format!("CORTEX proxy could not reach {host}"),
        );
    };
    let streaming = head
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.contains("text/event-stream"));
    let ok = (200..300).contains(&status);
    // a bounded copy for the parser; the client's bytes never wait for it
    let (ctx, crx) = tokio::sync::mpsc::channel::<Bytes>(1_024);
    let copy_full = Arc::new(std::sync::atomic::AtomicBool::new(false));
    p.streams.fetch_add(1, Ordering::SeqCst);
    let guard = StreamGuard(p.clone());
    let cf = copy_full.clone();
    let stream = async_stream(rx, ctx, cf, guard);
    if let (Some(st), true) = (store, ok) {
        let (s2, app2) = (s.clone(), app.clone());
        tokio::spawn(async move {
            let answer = collect(crx, kind, streaming).await;
            let partial = copy_full.load(Ordering::SeqCst) || !answer.complete;
            let _ =
                tokio::task::spawn_blocking(move || save(&s2, &app2, &st, &answer, partial)).await;
        });
    }
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    for (k, v) in head {
        if let (Ok(k), Ok(v)) = (HeaderName::try_from(k), HeaderValue::from_str(&v)) {
            resp.headers_mut().append(k, v);
        }
    }
    if streaming {
        resp.headers_mut()
            .insert("cache-control", HeaderValue::from_static("no-cache"));
        resp.headers_mut()
            .insert("x-accel-buffering", HeaderValue::from_static("no"));
    }
    if let Ok(v) = HeaderValue::from_str(&memory_header) {
        resp.headers_mut().insert("x-cortex-memory", v);
    }
    resp
}

struct StreamGuard(Arc<Proxy>);
impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.0.streams.fetch_sub(1, Ordering::SeqCst);
    }
}

fn async_stream(
    rx: tokio::sync::mpsc::Receiver<Up>,
    copy: tokio::sync::mpsc::Sender<Bytes>,
    full: Arc<std::sync::atomic::AtomicBool>,
    guard: StreamGuard,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> {
    futures_util::stream::unfold(
        (rx, copy, full, guard),
        |(mut rx, copy, full, guard)| async move {
            match rx.recv().await {
                Some(Up::Chunk(c)) => {
                    let b = Bytes::from(c);
                    if copy.try_send(b.clone()).is_err() {
                        full.store(true, Ordering::SeqCst);
                    }
                    Some((Ok(b), (rx, copy, full, guard)))
                }
                _ => None,
            }
        },
    )
}

async fn collect(
    mut rx: tokio::sync::mpsc::Receiver<Bytes>,
    kind: Kind,
    streaming: bool,
) -> px::Answer {
    if streaming {
        let mut c = px::SseCopy::new(kind);
        while let Some(b) = rx.recv().await {
            c.feed(&b);
        }
        c.answer
    } else {
        let mut all = Vec::new();
        while let Some(b) = rx.recv().await {
            if all.len() + b.len() <= MAX_BODY {
                all.extend_from_slice(&b);
            }
        }
        serde_json::from_slice::<Value>(&all)
            .map_or_else(|_| px::Answer::default(), |v| px::read_answer(kind, &v))
    }
}

/// The new turns and the answer become records (07 §6.6).
fn save(
    s: &State,
    app: &App,
    st: &Store,
    answer: &px::Answer,
    partial: bool,
) -> cortex_core::Result<()> {
    if s.gate().is_locked() {
        return Ok(());
    }
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let ledger = cortex_core::ledger::Ledger::load(&tx, s.clock())?;
    let kind = if app.kind == Kind::Anthropic {
        "proxy_anthropic"
    } else {
        "proxy_openai"
    };
    let family = if app.kind == Kind::Anthropic {
        "anthropic"
    } else {
        "openai"
    };
    let src = cortex_core::record::ensure_source(
        &tx,
        kind,
        &format!("Memory proxy: {}", app.name),
        Some(&format!("proxy:{}", app.slug)),
        s.now(),
    )?;
    let known_users: i64 = tx
        .query_row(
            "SELECT count(*) FROM records r JOIN conversations c ON c.id = r.conversation_id \
              WHERE c.external_id = ?1 AND c.source_id = ?2 AND r.speaker = 'user'",
            params![st.conv_key, src],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let users: Vec<String> = px::new_user_turns(&st.request, 0)
        .into_iter()
        .skip(usize::try_from(known_users).unwrap_or(0))
        .collect();
    let now = s.now();
    let mut msgs: Vec<cortex_core::ingest::NormMessage> = users
        .iter()
        .enumerate()
        .map(|(i, t)| cortex_core::ingest::NormMessage {
            external_id: format!(
                "{}-u{}",
                &st.conv_key[..16],
                known_users + i64::try_from(i).unwrap_or(0)
            ),
            speaker: "user".into(),
            author: if app.automated { "machine" } else { "human" }.into(),
            text: t.clone(),
            meta: json!({"app": app.slug}),
            ..Default::default()
        })
        .collect();
    if !answer.text.trim().is_empty() || !answer.tools.is_empty() {
        let mut text = answer.text.clone();
        for (name, args) in &answer.tools {
            let args: String = args.chars().take(2_000).collect();
            text.push_str(&format!("\n[tool {name}] {args}"));
        }
        msgs.push(cortex_core::ingest::NormMessage {
            external_id: format!("{}-a{}", &st.conv_key[..16], now),
            speaker: "assistant".into(),
            author: "machine".into(),
            display_name: answer.model.clone(),
            text: text.trim().to_string(),
            meta: json!({"model": answer.model, "stop_reason": answer.stop, "partial": partial,
                         "usage": {"input_tokens": answer.tokens_in, "output_tokens": answer.tokens_out},
                         "recall_id": st.recall_id, "app": app.slug}),
            ..Default::default()
        });
    }
    if msgs.is_empty() {
        return Ok(());
    }
    let conv = cortex_core::ingest::NormConversation {
        external_id: st.conv_key.clone(),
        title: Some(format!("{} · proxy", app.name)),
        ..Default::default()
    };
    let stats = cortex_core::ingest::store_batch(
        &tx,
        &ledger,
        &src,
        kind,
        family,
        &conv,
        &msgs,
        cortex_core::ingest::Capture::Live,
    )?;
    tx.commit()?;
    drop(w);
    let n = stats.ids.len();
    stat(s, app.id, |w, day| {
        w.execute(
            "UPDATE proxy_stats SET records_stored = records_stored + ?3 WHERE app_id = ?1 AND day = ?2",
            params![app.id, day, i64::try_from(n).unwrap_or(0)],
        )
    });
    s.emit("records.added", json!({"ids": stats.ids}));
    let _ = &app.kind_name;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_and_base_urls() {
        assert_eq!(slug_of("Cursor"), "cursor");
        assert_eq!(slug_of("  My App!! 2 "), "my-app-2");
        let k = new_key();
        assert_eq!(k.len(), 16);
        assert_eq!(
            base_url(Kind::Anthropic, "cursor", "k7f2q9"),
            "http://127.0.0.1:7777/a/cursor.k7f2q9/"
        );
        assert_eq!(
            base_url(Kind::OpenAi, "cursor", "k7f2q9"),
            "http://127.0.0.1:7777/a/cursor.k7f2q9/v1"
        );
    }
}
