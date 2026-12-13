//! Local REST API (07 §7), phase 1 routes. The same router serves the Unix socket (same user only)
//! and TCP 127.0.0.1 (token, Host and Origin checks, 07 §1.4). The routes of the Bring-in hub are in
//! `hub_api`.

use crate::error::{ApiError, ApiResult};
use crate::state::{Event, State};
use axum::body::Body;
use axum::extract::{ConnectInfo, Path, Query, Request, State as AxState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::sse::{KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::ledger::Ledger;
use cortex_core::search::{self, Query as SearchQuery};
use cortex_core::{jobs, ledger_view, live, proof_export, stamp, verify, viz};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use subtle::ConstantTimeEq;

type St = AxState<Arc<State>>;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// Every route of phase 1.
pub fn router(state: Arc<State>) -> Router {
    // MCP (07 §2): its own client tokens, and it answers a locked record itself (CORTEX_LOCKED
    // as a tool error), so it sits outside the lock guard
    let mcp = crate::mcp_host::mcp_routes(&state);
    Router::new()
        .route("/api/health", get(health))
        .route("/api/status", get(status))
        .route("/api/records", get(records))
        .route("/api/records/{id}", get(record))
        .route("/api/search/nums", get(search_nums))
        .route("/api/add", post(add))
        .route("/api/ledger", get(ledger))
        .route("/api/ledger/days", get(ledger_days))
        .route("/api/ledger/days/{day}", get(ledger_day))
        .route("/api/blocks", get(blocks))
        .route("/api/seal", post(seal))
        .route("/api/verify", post(verify_now))
        .route("/api/proof/{seq}", get(proof))
        .route("/api/stamping", get(stamping_get).post(stamping_set))
        .route("/api/blocks/{day}/stamp", post(stamp_now))
        .route("/api/import", post(import))
        .route("/api/import/detect", post(import_detect))
        .route("/api/jobs", get(jobs_list))
        .route("/api/jobs/{id}/{action}", post(job_action))
        .route("/api/live", get(live_get).post(live_set))
        .route("/api/ui/view", get(ui_view_get).put(ui_view_put))
        .route(
            "/api/camera/bookmarks",
            get(bookmarks_get).post(bookmarks_post),
        )
        .route(
            "/api/camera/bookmarks/{id}",
            axum::routing::delete(bookmark_delete),
        )
        .route("/api/anatomy/assignment", get(assign_get).post(assign_post))
        .route("/api/anatomy/assignment/pin", post(assign_pin))
        .route("/api/demo/install", post(demo_install))
        .route("/api/session", post(session))
        .route("/api/app/token", get(app_token::<State>))
        .route("/api/events", get(events))
        .route("/api/memory", get(memory))
        .route("/api/memory/pressure", post(memory_pressure))
        .route("/api/viz/snapshot", get(viz_snapshot))
        .route("/api/viz/text", post(viz_text))
        .merge(crate::hub_api::routes())
        .merge(crate::memory_api::routes())
        .merge(crate::spaces_api::routes())
        .merge(crate::recall_api::routes())
        .merge(crate::carry_api::routes())
        .merge(crate::viz_layout::routes())
        .merge(crate::answers_b_api::routes())
        .merge(crate::lock::routes())
        // spec 23 §3: the app's Touch-ID proofs
        .merge(crate::la_proof::routes())
        .merge(crate::mcp_host::routes())
        .merge(crate::hooks_api::routes())
        .merge(crate::p4ui_api::routes())
        .merge(crate::range_api::routes())
        .merge(crate::p8views_api::routes())
        .merge(crate::answers_api::routes())
        .merge(crate::setup_api::routes())
        // Pulse (12): tiles, hero numbers, ticker, usage_summary
        .merge(crate::pulse_api::routes())
        .merge(crate::tables_api::routes())
        .merge(crate::p6a_api::routes())
        .merge(crate::ship_api::routes())
        // phase 7 (D-100): What can leave this Mac, permissions, budget, the Chrome extension
        .merge(crate::p7_api::routes())
        .merge(crate::builtin_api::routes())
        // Notebooks (15 B)
        .merge(crate::notebooks_api::routes())
        .merge(crate::p6b_api::routes())
        .merge(crate::p6l_api::routes())
        // Learn (15 A): decks, study, proposals, statistics, Anki packages, AnkiConnect
        .merge(crate::learn_api::routes())
        // Canvas board, Collections & types, Outliner (02 §3–§5)
        .merge(crate::superset_api::routes())
        // phase 8 (02 §6–§8): Studio over a selection, Research, Reader and Daily Review
        .merge(crate::studio_api::routes())
        .merge(crate::research_api::routes())
        .merge(crate::reader_api::routes())
        .merge(crate::plugins_api::routes())
        .merge(crate::launcher_api::routes())
        // D-069: the person's routes that need Touch ID in the app (the signed app on the socket
        // with a proof for exactly that purpose; never the window's token, never a terminal)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::confirm::guard,
        ))
        // deny by default while the record is locked (06 §6, 21 §0.2): only the routes named in
        // `lock::open_while_locked` answer, every other one says `423 CORTEX_LOCKED`
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::lock::guard,
        ))
        .with_state(state)
        .merge(mcp)
        // 07 §1.5 version handshake: every answer names the service version and API level
        .layer(axum::middleware::map_response(version_headers))
}

async fn version_headers(mut r: axum::response::Response) -> axum::response::Response {
    let h = r.headers_mut();
    h.insert(
        "x-cortex-version",
        axum::http::HeaderValue::from_static(cortex_core::VERSION),
    );
    h.insert("x-cortex-api", axum::http::HeaderValue::from_static("3"));
    r
}

/// `GET /api/health`: version only, answered before any sign-in.
pub async fn health() -> Json<Value> {
    Json(json!({"ok": true, "version": cortex_core::VERSION, "api": 3}))
}

async fn status(AxState(s): St) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let v = blocking(move || {
        let r = s2.db().reader()?;
        let mut v = live::status(&r, s2.now())?;
        // spec 22 §1: the status line says "Built-in AI · organising …" while its helper works
        v["builtin_running"] = json!(s2.builtin().helper_state().is_some_and(|h| h.pid.is_some()));
        // a client whose call timed out asks here whether the service waits for the person's
        // approval (the CLI's --timeout is shorter than `agents.approval_wait_s`); a count only
        v["approvals_waiting"] =
            json!(cortex_tools::approval::open_requests(&r, s2.now()).map_or(0, |o| o.len()));
        Ok(v)
    })
    .await?;
    Ok(Json(v))
}

/// Memory of the app (20 §3.7, Settings → Advanced and `cortex doctor`): every process of the
/// family with its `phys_footprint`, the budgets of 20 §2 and what is over them, what the service
/// itself holds, and — apart, never counted — model runners of other programs
/// (`ram.show_external_models`, on unless set to `false`).
async fn memory(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let me = i32::try_from(std::process::id()).unwrap_or(0);
        let sys = crate::mem::System;
        let mut family = crate::mem::family(&sys, s.home().root(), me);
        // spec 22 §5: the built-in AI's helper counts while it runs (it has no environment to be
        // found by, it is the service's child)
        if let Some(pid) = s
            .builtin()
            .helper_state()
            .and_then(|h| h.pid)
            .and_then(|p| i32::try_from(p).ok())
        {
            if let Some(bytes) = crate::mem::sys::footprint(pid) {
                family.push(crate::mem::Proc {
                    pid,
                    role: "builtin",
                    name: "cortex-llm".into(),
                    bytes,
                });
            }
        }
        let mut v = crate::mem::assess(&family);
        let show = cortex_core::db::get_setting(&*s.db().reader()?, "ram.show_external_models")?
            .and_then(|x| x.as_bool())
            .unwrap_or(true);
        v["external_models_shown"] = json!(show);
        v["external_models"] = if show {
            json!(crate::mem::external_models(&sys))
        } else {
            json!([])
        };
        v["service"] = s.memory();
        Ok(v)
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct PressureBody {
    level: String,
}

/// Stand-in for the memory-pressure signal of macOS (20 §3.6, test 10): `memory_pressure -S` puts
/// the whole Mac under pressure and needs an administrator, so a development service
/// (`CORTEX_DEV=1`) takes the level here and reacts exactly as to the real signal. A service of
/// a person's record does not have this route.
async fn memory_pressure(AxState(s): St, Json(b): Json<PressureBody>) -> ApiResult<Json<Value>> {
    if !std::env::var("CORTEX_DEV").is_ok_and(|v| v == "1") {
        return Err(ApiError::new("NOT_FOUND", "no such route"));
    }
    let level = crate::mem::sys::Level::parse(&b.level).ok_or_else(|| {
        ApiError::new("INVALID_ARGUMENT", "level must be normal, warn or critical")
    })?;
    Ok(Json(blocking(move || Ok(s.on_pressure(level))).await?))
}

#[derive(Deserialize)]
struct RecordsQ {
    q: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
    author: Option<String>,
    from: Option<i64>,
    to: Option<i64>,
}

async fn records(AxState(s): St, Query(q): Query<RecordsQ>) -> ApiResult<Json<Value>> {
    let t0 = std::time::Instant::now();
    let hits = blocking(move || {
        let r = s.db().reader()?;
        search::search(
            &r,
            &SearchQuery {
                text: q.q.unwrap_or_default(),
                limit: q.limit.unwrap_or(50),
                author: q.author,
                from: q.from,
                to: q.to,
                offset: q.offset.unwrap_or(0),
            },
        )
    })
    .await?;
    Ok(Json(
        json!({"records": hits, "took_ms": t0.elapsed().as_secs_f64() * 1000.0}),
    ))
}

/// Canvas snapshot (09 §1.3): `u32 LE` length of the JSON dictionary, the dictionary, then the CXV1
/// column blocks. Over HTTP instead of a Tauri channel because the window talks to the service (D-022).
async fn viz_snapshot(AxState(s): St) -> ApiResult<Response> {
    let snap = blocking(move || viz::snapshot(&*s.db().reader()?)).await?;
    let meta = serde_json::to_vec(&snap.meta).map_err(|_| ApiError::new("INTERNAL", "meta"))?;
    let len = u32::try_from(meta.len()).map_err(|_| ApiError::new("INTERNAL", "meta too large"))?;
    let mut head = Vec::with_capacity(4 + meta.len());
    head.extend_from_slice(&len.to_le_bytes());
    head.extend_from_slice(&meta);
    // the blocks are sent as they are, not copied behind the dictionary into a second buffer
    let total = head.len() + snap.bytes.len();
    let parts = [
        axum::body::Bytes::from(head),
        axum::body::Bytes::from(snap.bytes),
    ];
    let mut resp = Response::new(Body::from_stream(futures_util::stream::iter(
        parts.into_iter().map(Ok::<_, std::convert::Infallible>),
    )));
    resp.headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(total));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[derive(Deserialize)]
struct NumsQ {
    q: Option<String>,
}

/// All hits of a search as `u32 LE` record nums (09 §9.9): the canvas lights every match, the list
/// pages through them.
async fn search_nums(AxState(s): St, Query(q): Query<NumsQ>) -> ApiResult<Response> {
    let nums = blocking(move || {
        let r = s.db().reader()?;
        search::nums(&r, &q.q.unwrap_or_default(), 200_000)
    })
    .await?;
    let mut body = Vec::with_capacity(nums.len() * 4);
    for n in nums {
        body.extend_from_slice(&n.to_le_bytes());
    }
    let mut resp = Response::new(Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[derive(Deserialize)]
struct VizTextBody {
    /// `[layer, ref]` pairs, at most 200
    refs: Vec<(u8, u64)>,
}

async fn viz_text(AxState(s): St, Json(b): Json<VizTextBody>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || viz::text(&*s.db().reader()?, &b.refs)).await?,
    ))
}

async fn record(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || live::record(&*s.db().reader()?, &id)).await?,
    ))
}

#[derive(Deserialize)]
struct AddBody {
    text: String,
    kind: Option<String>,
    #[serde(default)]
    as_machine: bool,
    client: Option<String>,
}

async fn add(
    AxState(s): St,
    headers: HeaderMap,
    caller: Option<axum::Extension<crate::caller::Caller>>,
    Json(b): Json<AddBody>,
) -> ApiResult<Json<Value>> {
    // Only the person writes as human: the app's window, or a terminal whose stdin and stdout are
    // the terminal (07 §4.1). The service decides that from the caller's class (spec 23 §3 rule 1);
    // a header of the client says nothing.
    let human = !b.as_machine && crate::caller::person(&headers);
    let caller = caller.map(|axum::Extension(c)| c);
    let client = match caller.as_ref().map(|c| &c.class) {
        // an agent or a script writes under its own name, whatever the body says
        Some(crate::caller::Class::Agent(_) | crate::caller::Class::Unknown) => caller
            .as_ref()
            .map(crate::caller::Caller::label)
            .unwrap_or_default(),
        _ => b.client.clone().unwrap_or_else(|| "cli".into()),
    };
    if let Some(c) = caller.filter(|c| !c.is_person()) {
        // an agent or a script writes only with its approval, like `remember` over MCP (06: "write
        // only by the client's right, always machine")
        let s2 = s.clone();
        let profile = blocking(move || {
            crate::mcp_host::profile_of(&s2.db().writer(), &c, s2.now())
                .map_err(|e| cortex_core::Error::Invalid(e.message))
        })
        .await?;
        crate::mcp_host::server(&s)
            .approve_direct(&profile, "remember", cortex_tools::registry::Class::Write)
            .await
            .map_err(|e| {
                let mut a = ApiError::new(e.code, e.message);
                if let Some(h) = e.hint {
                    a = a.hint(*h);
                }
                a
            })?;
    }
    if let Some(k) = &b.kind {
        if !cortex_verify::envelope::KINDS.contains(&k.as_str()) {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                format!("unknown kind {k}"),
            ));
        }
    }
    let s2 = s.clone();
    let out = blocking(move || {
        let mut w = s2.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s2.clock())?;
        let src = cortex_core::record::ensure_source(
            &tx,
            "quick_capture",
            "Quick capture",
            None,
            s2.now(),
        )?;
        let msg = cortex_core::ingest::NormMessage {
            external_id: cortex_core::ids::new_id("cap"),
            speaker: if human {
                "user".into()
            } else {
                "assistant".into()
            },
            author: if human {
                "human".into()
            } else {
                "machine".into()
            },
            display_name: (!human).then(|| client.clone()),
            text: b.text,
            kind_hint: b.kind,
            meta: json!({"client": client}),
            ..Default::default()
        };
        let conv = cortex_core::ingest::NormConversation {
            external_id: "quick-capture".into(),
            title: Some("Quick capture".into()),
            ..Default::default()
        };
        let st = cortex_core::ingest::store_batch(
            &tx,
            &l,
            &src,
            "quick_capture",
            "capture",
            &conv,
            &[msg],
            cortex_core::ingest::Capture::Live,
        )?;
        tx.commit()?;
        drop(w);
        let id = st
            .ids
            .first()
            .cloned()
            .ok_or_else(|| cortex_core::Error::Invalid("empty text".into()))?;
        live::record(&*s2.db().reader()?, &id)
    })
    .await?;
    s.emit(
        "records.added",
        json!({"ids": [out["id"]], "source": "quick_capture", "live": true}),
    );
    Ok(Json(out))
}

#[derive(Deserialize)]
struct LedgerQ {
    limit: Option<i64>,
    before: Option<i64>,
}

async fn ledger(AxState(s): St, Query(q): Query<LedgerQ>) -> ApiResult<Json<Value>> {
    let v =
        blocking(move || live::ledger_list(&*s.db().reader()?, q.limit.unwrap_or(50), q.before))
            .await?;
    Ok(Json(json!({"entries": v})))
}

#[derive(Deserialize)]
struct LedgerViewQ {
    author: Option<String>,
    op: Option<String>,
    offset: Option<i64>,
    limit: Option<i64>,
}

/// Ledger screen (08 §5.12): the day blocks with seal state and the count of entries that pass
/// the `author` / `op` filter. Read only.
async fn ledger_days(AxState(s): St, Query(q): Query<LedgerViewQ>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let f = ledger_view::Filter::new(q.author, q.op)?;
        ledger_view::days(&*s.db().reader()?, &f)
    })
    .await?;
    Ok(Json(v))
}

/// Ledger screen: one page of the entries of a day block, newest first. Read only.
async fn ledger_day(
    AxState(s): St,
    Path(day): Path<String>,
    Query(q): Query<LedgerViewQ>,
) -> ApiResult<Json<Value>> {
    let d = day.clone();
    let v = blocking(move || {
        let f = ledger_view::Filter::new(q.author, q.op)?;
        ledger_view::day_entries(
            &*s.db().reader()?,
            &d,
            &f,
            q.offset.unwrap_or(0),
            q.limit.unwrap_or(200),
        )
    })
    .await?;
    Ok(Json(json!({"day": day, "entries": v})))
}

async fn blocks(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || live::blocks(&*s.db().reader()?)).await?;
    Ok(Json(json!({"blocks": v})))
}

async fn seal(AxState(s): St) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let days = blocking(move || s2.seal_due()).await?;
    Ok(Json(json!({"sealed": days})))
}

async fn verify_now(AxState(s): St) -> ApiResult<Json<Value>> {
    let rep = blocking(move || {
        let w = s.db().writer();
        let l = Ledger::load(&w, s.clock())?;
        verify::verify(&w, &l, true)
    })
    .await?;
    let code = rep.exit_code();
    Ok(Json(
        json!({"result": rep.result(), "exit_code": code, "report": rep}),
    ))
}

#[derive(Deserialize)]
struct ProofQ {
    reveal: Option<String>,
}

async fn proof(
    AxState(s): St,
    Path(seq): Path<String>,
    Query(q): Query<ProofQ>,
) -> ApiResult<Response> {
    let seq: u64 = seq
        .trim_start_matches("seq_")
        .parse()
        .map_err(|_| ApiError::new("INVALID_ARGUMENT", "seq must be a number"))?;
    let variant = if q.reveal.as_deref() == Some("0") {
        proof_export::Variant::Sealed
    } else {
        proof_export::Variant::Reveal
    };
    let s2 = s.clone();
    let p = blocking(move || {
        let r = s2.db().reader()?;
        let p = proof_export::export(&r, seq, variant, s2.now())?;
        let path = s2.home().exports().join(&p.file_name);
        std::fs::write(&path, &p.bytes)?;
        Ok((p, path))
    })
    .await?;
    let (p, path) = p;
    let mut resp = Response::new(Body::from(p.bytes));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", p.file_name)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&path.to_string_lossy()) {
        h.insert("x-cortex-path", v);
    }
    h.insert(
        "x-cortex-stamped",
        HeaderValue::from_static(if p.stamped { "1" } else { "0" }),
    );
    Ok(resp)
}

async fn stamping_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || stamp::settings(&*s.db().reader()?)).await?;
    Ok(Json(
        json!({"enabled": v.enabled, "rfc3161": v.rfc3161, "opentimestamps": v.ots}),
    ))
}

#[derive(Deserialize)]
struct StampingBody {
    enabled: bool,
    services: Option<Vec<String>>,
    /// Touch ID in the app (spec 23 §3 rule 3): needed to turn stamping on.
    la_proof: Option<Value>,
}

async fn stamping_set(
    AxState(s): St,
    caller: Option<axum::Extension<crate::caller::Caller>>,
    Json(b): Json<StampingBody>,
) -> ApiResult<Json<Value>> {
    // Turning a way out of this Mac on is the person's decision with Touch ID in the app (06 §4.1,
    // spec 23 §3 rule 3); a terminal alone is not enough any more. Turning it off needs nothing.
    if b.enabled {
        let caller = caller
            .map(|axum::Extension(c)| c)
            .unwrap_or_else(|| crate::caller::Caller::of(crate::caller::Class::Unknown));
        crate::la_proof::verify(&s, &caller, b.la_proof.as_ref(), "outbound:timestamps").map_err(
            |e| {
                ApiError::new(
                    "NEEDS_CONFIRMATION",
                    "public time stamps can only be turned on by you",
                )
                .hint(if caller.is_app() {
                    e.message.clone()
                } else {
                    "Turn them on in CORTEX → Settings → Ledger; the app asks for Touch ID.".into()
                })
            },
        )?;
    }
    let s2 = s.clone();
    blocking(move || {
        let w = s2.db().writer();
        stamp::set_enabled(&w, b.enabled, b.services.as_deref(), s2.now())
    })
    .await?;
    stamping_get(AxState(s)).await
}

async fn stamp_now(AxState(s): St, Path(day): Path<String>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let d = day.clone();
    let run = blocking(move || {
        let w = s2.db().writer();
        stamp::stamp_block(&w, &stamp::HttpNet, s2.clock(), &d, false)
    })
    .await?;
    if run.block_stamped {
        s.emit(
            "stamp.confirmed",
            json!({"block": day, "services": run.confirmed}),
        );
    }
    Ok(Json(serde_json::to_value(run).unwrap_or(Value::Null)))
}

#[derive(Deserialize)]
struct ImportBody {
    source: String,
    path: Option<String>,
}

#[derive(Deserialize)]
struct DetectBody {
    path: String,
}

/// What a file, ZIP or folder looks like to the importers (04 §1.2): kinds with their confidence,
/// best first. Nothing is imported.
async fn import_detect(Json(b): Json<DetectBody>) -> ApiResult<Json<Value>> {
    let found =
        blocking(move || cortex_core::ingest::registry::detect(std::path::Path::new(&b.path)))
            .await?;
    let auto = cortex_core::ingest::registry::AUTO;
    let list: Vec<Value> = found
        .iter()
        .map(|d| json!({"kind": d.kind, "confidence": d.confidence, "automatic": d.confidence >= auto}))
        .collect();
    Ok(Json(json!({"detections": list})))
}

/// Queue an import of a path through the importer registry: `source` is a kind, or `auto` to take the
/// one kind the path is recognised as (refused when unknown or ambiguous).
async fn import_any(s: Arc<State>, b: ImportBody) -> ApiResult<Json<Value>> {
    let path = b
        .path
        .ok_or_else(|| ApiError::new("INVALID_ARGUMENT", "this source needs a path"))?;
    if !std::path::Path::new(&path).exists() {
        return Err(ApiError::new("NOT_FOUND", format!("{path} does not exist")));
    }
    // the job always carries a decided kind: an unknown or undecided path is answered here, with
    // the candidates, instead of failing later in the queue
    let kind = if b.source == "auto" {
        let p = path.clone();
        let decided = tokio::task::spawn_blocking(move || {
            cortex_core::ingest::registry::sure_kind(std::path::Path::new(&p))
        })
        .await
        .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
        match decided {
            Ok(k) => k.to_string(),
            Err(e) => {
                return Err(ApiError::new("INVALID_ARGUMENT", e.to_string())
                    .hint("See `cortex detect <path>` and pass the kind: `cortex import <kind> --path <path>`."));
            }
        }
    } else {
        if !cortex_core::ingest::registry::importers()
            .iter()
            .any(|i| i.kind == b.source)
        {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                format!("source {} is not available yet", b.source),
            ));
        }
        b.source.clone()
    };
    let s2 = s.clone();
    let key = format!("import:{path}");
    let id = blocking(move || {
        let w = s2.db().writer();
        jobs::enqueue(
            &w,
            "import_path",
            &json!({"path": path, "kind": kind}),
            jobs::prio::USER_IMPORT,
            Some(&key),
            s2.now(),
        )
    })
    .await?;
    s.wake_worker();
    Ok(Json(json!({"job": id})))
}

async fn import(AxState(s): St, Json(b): Json<ImportBody>) -> ApiResult<Json<Value>> {
    if b.source != "claude_code" {
        return import_any(s, b).await;
    }
    let root = b
        .path
        .map(std::path::PathBuf::from)
        .or_else(|| {
            s.roots()
                .agent("claude_code")
                .map(std::path::Path::to_path_buf)
        })
        .ok_or_else(|| ApiError::new("NOT_FOUND", "no Claude Code folder"))?;
    if !root.is_dir() {
        return Err(ApiError::new(
            "NOT_FOUND",
            format!("{} is not a folder", root.display()),
        ));
    }
    let files = cortex_core::ingest::claude_code::list_files(&root).len();
    let s2 = s.clone();
    let id = blocking(move || {
        let w = s2.db().writer();
        jobs::enqueue(
            &w,
            "import_source",
            &json!({"root": root, "source": "claude_code"}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            s2.now(),
        )
    })
    .await?;
    s.wake_worker();
    Ok(Json(json!({"job": id, "files": files})))
}

async fn jobs_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || jobs::list(&*s.db().reader()?, true)).await?;
    Ok(Json(json!({"jobs": v})))
}

async fn job_action(
    AxState(s): St,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    blocking(move || jobs::set_state(&s2.db().writer(), &id, &action)).await?;
    s.wake_worker();
    Ok(Json(json!({"ok": true})))
}

/// View drawer settings (08 §5.16: "settings.ui.view"); an object, at most 16 KB.
/// Group → anatomical region (spec 16, test 13).
async fn assign_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let list = blocking(move || cortex_core::anatomy::list(&*s.db().reader()?)).await?;
    Ok(Json(json!({ "assignments": list })))
}

#[derive(Deserialize)]
struct AssignBody {
    /// `[group_kind, group_id, region name]`
    items: Vec<(String, String, String)>,
}

async fn assign_post(AxState(s): St, Json(b): Json<AssignBody>) -> ApiResult<Json<Value>> {
    if b.items.len() > 2_000 {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "at most 2,000 assignments",
        ));
    }
    let s2 = s.clone();
    let n =
        blocking(move || cortex_core::anatomy::save_auto(&s2.db().writer(), &b.items, s2.now()))
            .await?;
    Ok(Json(json!({ "changed": n })))
}

#[derive(Deserialize)]
struct PinBody {
    group_kind: String,
    group_id: String,
    region: String,
    pinned: bool,
}

async fn assign_pin(AxState(s): St, Json(b): Json<PinBody>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    blocking(move || {
        cortex_core::anatomy::pin(
            &s2.db().writer(),
            &b.group_kind,
            &b.group_id,
            &b.region,
            b.pinned,
            s2.now(),
        )
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct BookmarksQ {
    view: String,
}

/// Camera bookmarks of a view (spec 16, test 22).
async fn bookmarks_get(AxState(s): St, Query(q): Query<BookmarksQ>) -> ApiResult<Json<Value>> {
    let list = blocking(move || cortex_core::camera::list(&*s.db().reader()?, &q.view)).await?;
    Ok(Json(json!({ "bookmarks": list })))
}

#[derive(Deserialize)]
struct BookmarkBody {
    view: String,
    name: String,
    camera: Value,
}

async fn bookmarks_post(AxState(s): St, Json(b): Json<BookmarkBody>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let id = blocking(move || {
        let w = s2.db().writer();
        cortex_core::camera::save(&w, &b.view, &b.name, &b.camera, s2.now())
    })
    .await?;
    Ok(Json(json!({ "id": id })))
}

async fn bookmark_delete(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let gone = blocking(move || cortex_core::camera::delete(&s.db().writer(), &id)).await?;
    Ok(Json(json!({ "deleted": gone })))
}

async fn ui_view_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || cortex_core::db::get_setting(&*s.db().reader()?, "ui.view")).await?;
    Ok(Json(v.unwrap_or_else(|| json!({}))))
}

async fn ui_view_put(AxState(s): St, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    if !b.is_object() || b.to_string().len() > 16_384 {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "view settings must be an object under 16 KB",
        ));
    }
    let s2 = s.clone();
    let v = b.clone();
    blocking(move || {
        let w = s2.db().writer();
        cortex_core::db::set_setting(&w, "ui.view", &v, s2.now())
    })
    .await?;
    Ok(Json(b))
}

/// The switch: `on`, since when, whether it records right now (`paused_by` names what pauses it)
/// and the gap that is open, if any.
async fn live_get(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || live::state(&*s.db().reader()?)).await?,
    ))
}

#[derive(Deserialize)]
struct LiveBody {
    on: bool,
}

async fn live_set(AxState(s): St, Json(b): Json<LiveBody>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let v = blocking(move || {
        let mut w = s2.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s2.clock())?;
        let v = live::set(&tx, &l, b.on, "user")?;
        tx.commit()?;
        Ok(v)
    })
    .await?;
    s.live_changed();
    if v["changed"] == json!(true) {
        s.emit("live.state", json!({"on": v["on"]}));
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct DemoBody {
    limit: Option<usize>,
}

async fn demo_install(AxState(s): St, Json(b): Json<DemoBody>) -> ApiResult<Json<Value>> {
    let path = std::env::var_os("CORTEX_DEMO_CORPUS")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| {
            ApiError::new(
                "NOT_FOUND",
                "set CORTEX_DEMO_CORPUS to demo/out/corpus.ndjson",
            )
        })?;
    let s2 = s.clone();
    let st = blocking(move || {
        let _work = s2.db().work_cache();
        cortex_core::ingest::demo::install(
            s2.db(),
            s2.clock(),
            &path,
            b.limit.unwrap_or(usize::MAX),
        )
    })
    .await?;
    s.emit(
        "records.added",
        json!({"count": st.new, "source": "demo", "live": false}),
    );
    Ok(Json(json!({"new": st.new, "duplicates": st.duplicates})))
}

async fn session(AxState(s): St) -> Json<Value> {
    Json(json!({"ticket": s.new_ticket(), "expires_in_s": 60}))
}

async fn events(AxState(s): St, headers: HeaderMap) -> impl IntoResponse {
    let last: u64 = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let backlog: Vec<Event> = s.events_since(last);
    let rx = s.subscribe();
    let missed = futures_util::stream::iter(backlog);
    let live =
        tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|e| async move { e.ok() });
    // while the record is locked only the events of the lock itself go out (21 §0.2): no ids,
    // no counts, nothing of the record before the sign-in
    let stream = missed.chain(live).filter(move |e: &Event| {
        let pass = !s.gate().is_locked() || crate::lock::event_open(e.kind);
        async move { pass }
    });
    let stream = stream.map(|e: Event| {
        Ok::<_, std::convert::Infallible>(
            axum::response::sse::Event::default()
                .id(e.id.to_string())
                .event(e.kind)
                .data(e.data.to_string()),
        )
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// What the two door guards need to know about the service behind them: the full service
/// ([`State`]) or the sealed one of strict mode that waits for an unlock (`crate::lock::Sealed`).
pub trait Door: Send + Sync + 'static {
    /// A request arrived.
    fn touch(&self);
    /// Bound API port.
    fn api_port(&self) -> u16;
    /// App token.
    fn token(&self) -> &str;
    /// Our uid.
    fn uid(&self) -> u32;
    /// Use a one-time event ticket.
    fn take_ticket(&self, t: &str) -> bool;
    /// Who is calling (spec 23 §2).
    fn callers(&self) -> &crate::caller::Callers;
    /// Show the person the request `id` of a terminal that wants to read (D-069): the app's panel,
    /// the app started in the background when it is closed.
    fn ask_terminal(&self, _id: &str) {}
    /// The nonces of the app's per-request proof (D-109).
    fn app_nonces(&self) -> &crate::app_trust::Nonces;
    /// What the person pinned as the app (`None`: nothing yet, or the record is not open).
    fn app_pin(&self) -> Option<crate::app_trust::Pin> {
        None
    }
}

impl Door for State {
    fn touch(&self) {
        State::touch(self);
    }
    fn api_port(&self) -> u16 {
        State::api_port(self)
    }
    fn token(&self) -> &str {
        State::token(self)
    }
    fn uid(&self) -> u32 {
        State::uid(self)
    }
    fn take_ticket(&self, t: &str) -> bool {
        State::take_ticket(self, t)
    }
    fn callers(&self) -> &crate::caller::Callers {
        State::callers(self)
    }
    fn ask_terminal(&self, id: &str) {
        crate::mcp_host::ask_terminal(self, id);
    }
    fn app_nonces(&self) -> &crate::app_trust::Nonces {
        State::app_nonces(self)
    }
    fn app_pin(&self) -> Option<crate::app_trust::Pin> {
        crate::app_trust::Pin::read(&*self.db().reader().ok()?)
    }
}

/// The door a request came through. The Unix socket marks its requests with `Via::Uds`; some
/// routes of the lock are only for the app shell and the CLI on the socket, never for the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// The Unix socket (same user only).
    Uds,
}

/// TCP guard: Host, Origin, token (07 §1.4). `/api/health` needs no token; `/api/events` takes a
/// one-time ticket.
pub async fn tcp_guard<D: Door>(
    AxState(s): AxState<Arc<D>>,
    mut req: Request,
    next: Next,
) -> Response {
    s.touch();
    strip_service_headers(&mut req);
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let port = s.api_port();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return (
            StatusCode::MISDIRECTED_REQUEST,
            Json(ApiError::new("UNAUTHENTICATED", "wrong Host header").body()),
        )
            .into_response();
    }
    // the Chrome extension's own doors (04 §15.30, D-100): a `chrome-extension://` origin with the
    // extension's token (or, to pair, a code), checked by the route itself; never the app's token
    if req.method() == axum::http::Method::POST
        && crate::p7_api::EXT_DOORS.contains(&req.uri().path())
        && req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|o| o.starts_with("chrome-extension://"))
    {
        return next.run(req).await;
    }
    if let Some(origin) = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
    {
        let dev = std::env::var("CORTEX_DEV").is_ok_and(|v| v == "1");
        let ok = origin == "tauri://localhost"
            || origin == "http://tauri.localhost"
            || (dev && origin == "http://localhost:5178");
        if !ok {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiError::new("UNAUTHENTICATED", "origin not allowed").body()),
            )
                .into_response();
        }
    }
    let path = req.uri().path().to_string();
    if path == "/mcp" && s.callers().is_system() {
        // D-069 (finding 8): a client token over TCP is good only for the agent the service finds
        // behind the connection — the process holding its other end, decided like a socket peer
        let peer = req
            .extensions()
            .get::<ConnectInfo<std::net::SocketAddr>>()
            .map(|ConnectInfo(a)| a.port());
        let (uid, port) = (s.uid(), s.api_port());
        let c = tokio::task::spawn_blocking(move || {
            let pid = peer.and_then(|p| crate::caller::sys::tcp_peer_pid(uid, p, port));
            crate::caller::classify(&crate::caller::SystemProcs, pid, None, uid)
        })
        .await
        .unwrap_or_else(|_| crate::caller::Caller::of(crate::caller::Class::Unknown));
        req.extensions_mut().insert(c);
        return next.run(req).await;
    }
    if path == "/api/health" || path == "/mcp" || path.starts_with("/.well-known/") {
        // `/mcp` checks its own client tokens (07 §2.2.3): the app token is refused there; OAuth
        // discovery finds nothing (404), so MCP clients fall back to the static header (07 §2.1)
        return next.run(req).await;
    }
    if path == "/api/events" {
        let ticket = req
            .uri()
            .query()
            .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("ticket=")))
            .map(str::to_string);
        if ticket.is_some_and(|t| s.take_ticket(&t)) {
            return next.run(req).await;
        }
    }
    let given = req
        .headers()
        .get("x-cortex-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| {
            req.headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .map(str::to_string)
        });
    match given {
        Some(t) if bool::from(t.as_bytes().ct_eq(s.token().as_bytes())) => {
            // The token is the app's window (07 §7): it reads and acts like the person. It lives
            // only in the service's memory and reaches only the app's own web view (spec 23 §3
            // rule 5) — but a script injected into the page holds it too, so it is not the signed
            // app: no Touch-ID key, no proofs, nothing that needs Touch ID (D-069, finding 2).
            let window = crate::caller::Caller::of(crate::caller::Class::Window);
            mark(&mut req, &window);
            req.extensions_mut().insert(window);
            next.run(req).await
        }
        _ => ApiError::new("UNAUTHENTICATED", "token missing or wrong").into_response(),
    }
}

/// CORS for the app's web view only (07 §1.4): the Tauri origins and, with `CORTEX_DEV=1`, the
/// Vite dev server. Preflights are answered before the token check; other origins get no headers.
pub fn cors() -> tower_http::cors::CorsLayer {
    use axum::http::{HeaderName, Method};
    let mut origins = vec![
        HeaderValue::from_static("tauri://localhost"),
        HeaderValue::from_static("http://tauri.localhost"),
    ];
    if std::env::var("CORTEX_DEV").is_ok_and(|v| v == "1") {
        origins.push(HeaderValue::from_static("http://localhost:5178"));
    }
    tower_http::cors::CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-cortex-token"),
            HeaderName::from_static("last-event-id"),
        ])
        .expose_headers([
            HeaderName::from_static("x-cortex-path"),
            HeaderName::from_static("x-cortex-stamped"),
        ])
}

/// Peer credentials of a socket connection, taken when it is accepted: uid, pid
/// (`LOCAL_PEERPID`) and audit token (`LOCAL_PEERTOKEN`). The class is decided from them at the
/// first request, off the accept loop (D-071: the walk over the process tree must not hold up other
/// connections), with the facts of the accept, and kept for the connection, at most
/// [`crate::caller::KEEP`]; after that it is decided again with the audit token of the accept — a
/// process that `exec`ed since is nobody. What the kernel returns as the token is tested in
/// `sec23_r27`.
#[derive(Clone, Debug)]
pub struct Peer {
    /// Peer uid.
    pub uid: Option<u32>,
    /// Peer pid.
    pub pid: Option<i32>,
    /// Peer audit token.
    pub token: Option<[u32; 8]>,
    decided: Arc<std::sync::Mutex<Option<(std::time::Instant, crate::caller::Caller)>>>,
}

#[cfg(unix)]
impl
    axum::extract::connect_info::Connected<
        axum::serve::IncomingStream<'_, tokio::net::UnixListener>,
    > for Peer
{
    fn connect_info(stream: axum::serve::IncomingStream<'_, tokio::net::UnixListener>) -> Self {
        use std::os::fd::AsRawFd as _;
        let fd = stream.io().as_raw_fd();
        let uid = stream.io().peer_cred().ok().map(|c| c.uid());
        let pid = crate::caller::sys::peer_pid(fd);
        let token = crate::caller::sys::peer_token(fd);
        Self {
            uid,
            pid,
            token,
            decided: Arc::default(),
        }
    }
}

/// Windows (D-104): the pipe gives the client's process id and whether it runs as the same user;
/// "the same user" stands where the socket's peer uid stood. A process has no audit token: the pid
/// with its start time takes its place (Windows has no `exec`, so they name one program).
#[cfg(windows)]
impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, crate::local::Listener>>
    for Peer
{
    fn connect_info(stream: axum::serve::IncomingStream<'_, crate::local::Listener>) -> Self {
        let p = *stream.remote_addr();
        let pid = p.pid.and_then(|p| i32::try_from(p).ok());
        Self {
            uid: p.same_user.then(cortex_sys::uid),
            pid,
            token: pid.and_then(crate::caller::sys::peer_token_of),
            decided: Arc::default(),
        }
    }
}

/// Headers only the service sets: a client's copies are removed at both doors (spec 23 §3 rule 1:
/// `x-cortex-tty` is ignored; `x-cortex-client` and `x-cortex-caller` come from the class).
fn strip_service_headers(req: &mut Request) {
    let h = req.headers_mut();
    h.remove("x-cortex-client");
    h.remove("x-cortex-tty");
    h.remove(crate::caller::PERSON_HEADER);
}

/// Mark a request with its caller's class for the handlers.
fn mark(req: &mut Request, c: &crate::caller::Caller) {
    req.headers_mut().insert(
        crate::caller::PERSON_HEADER,
        HeaderValue::from_static(c.header()),
    );
    if matches!(
        c.class,
        crate::caller::Class::App | crate::caller::Class::Window
    ) {
        req.headers_mut()
            .insert("x-cortex-client", HeaderValue::from_static("app"));
    }
}

/// What an unconfirmed terminal may still ask: nothing of the record.
fn harmless(method: &axum::http::Method, path: &str) -> bool {
    method == axum::http::Method::GET
        && matches!(
            path,
            "/api/health" | "/api/status" | "/api/memory" | "/api/lock"
        )
}

/// The answer to a terminal the person has not confirmed yet (D-069). It says what the person
/// does, nothing about the check (spec 23 §3 rule 8).
fn terminal_not_confirmed(c: &crate::caller::Caller, code: Option<&str>) -> Response {
    let tty = c.term.as_ref().map_or("this terminal", |t| t.tty.as_str());
    let e = ApiError::new(
        "TERMINAL_NOT_CONFIRMED",
        format!("CORTEX does not know yet that {tty} is you."),
    );
    match code {
        Some(code) => e
            .hint(format!(
                "Confirm it in the CORTEX app: it shows “Terminal {tty} wants to read CORTEX” with the code {code}. Allow it only if the code is {code}, then run the command again."
            ))
            .details(json!({"terminal_code": code})),
        None => e.hint(
            "Open CORTEX: answer the terminals that wait there, then run the command again.",
        ),
    }
    .into_response()
}

/// Class decisions running at once, at most (D-071: a burst of new connections cannot take every
/// thread of the service).
static DECIDING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);

/// What an agent or a script may reach on the socket (spec 23 §2: the same rights as the agent
/// over MCP). Everything here checks the caller's own approval, space rights and locality; every
/// other route is the person's (the app or a terminal).
fn open_to_agents(method: &axum::http::Method, path: &str) -> bool {
    use axum::http::Method;
    let get = method == Method::GET;
    let post = method == Method::POST;
    (get && matches!(
        path,
        "/api/health" | "/api/status" | "/api/memory" | "/api/lock" | "/api/tools"
    )) || (post
        && (matches!(
            path,
            "/api/recall" | "/api/ask" | "/api/add" | "/mcp/bridge"
        ) || path.starts_with("/api/tools/")
            || (path.starts_with("/api/hooks/")
                && !matches!(
                    path,
                    "/api/hooks/install" | "/api/hooks/uninstall" | "/api/hooks/record"
                ))))
}

/// The answer to an agent or a script that asked for one of the person's routes. It says what the
/// person can do, nothing about the check (spec 23 §3 rule 8).
fn person_only(path: &str) -> Response {
    if path.starts_with("/api/agents/approvals/") || path.starts_with("/api/approvals/") {
        return ApiError::new(
            "UNAUTHENTICATED",
            "allowing an agent needs Touch ID in the app",
        )
        .hint("Allow it in CORTEX → Settings → AI agents.")
        .into_response();
    }
    ApiError::new(
        "AGENT_NOT_APPROVED",
        "This is only for the person in CORTEX, not for an AI agent or a script.",
    )
    .hint("Ask the user to do it in the CORTEX app. Agents read through `recall` or MCP once the user allows them in CORTEX → Settings → AI agents.")
    .into_response()
}

/// UDS guard: only our own user (07 §1.4). The service — never the client — decides who is
/// calling (spec 23 §2): app, a person at a terminal, a known agent or a script. Agents and scripts
/// reach only the routes that check their own approval and rights.
pub async fn uds_guard<D: Door>(
    AxState(s): AxState<Arc<D>>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    mut req: Request,
    next: Next,
) -> Response {
    s.touch();
    if peer.uid != Some(s.uid()) {
        return ApiError::new("UNAUTHENTICATED", "socket peer is another user").into_response();
    }
    // test builds only: the tests of other features still say "terminal" with the old header
    let tty_hint = cfg!(test) && req.headers().get("x-cortex-tty").is_some_and(|v| v == "1");
    strip_service_headers(&mut req);
    let kept = peer
        .decided
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .filter(|(t, _)| t.elapsed() < crate::caller::KEEP)
        .map(|(_, c)| c);
    let facts = if let Some(c) = kept {
        c
    } else if !s.callers().is_system() {
        // a fixed caller (tests of other features, `CORTEX_DEV_CALLER`): no walk at all
        crate::caller::Caller {
            pid: peer.pid,
            ..crate::caller::Caller::of(crate::caller::Class::Unknown)
        }
    } else {
        let (pid, token, uid) = (peer.pid, peer.token, s.uid());
        let permit = DECIDING.acquire().await;
        let c = tokio::task::spawn_blocking(move || {
            crate::caller::decide(&crate::caller::SystemProcs, pid, token, uid)
        })
        .await
        .unwrap_or_else(|_| crate::caller::Caller::of(crate::caller::Class::Unknown));
        drop(permit);
        *peer
            .decided
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((std::time::Instant::now(), c.clone()));
        c
    };
    let now = {
        use cortex_core::clock::Clock as _;
        cortex_core::clock::SystemClock.now_ms()
    };
    let caller = s.callers().resolve(&facts, tty_hint, now);
    // D-117: a sealed request is opened here, with the keys of its exchange (its nonce is taken
    // now, once); its answer is sealed below. One that does not open is refused, unread.
    let seal = match open_sealed(&*s, &peer, &mut req, now).await {
        Ok(seal) => seal,
        Err(refusal) => return refusal,
    };
    if seal.is_none()
        && cfg!(target_os = "macos")
        && caller.app_image.is_some()
        && req.uri().path() == "/api/app/trust"
    {
        // the record's password goes only sealed to this service's own key (D-117)
        tracing::warn!(
            event = "app.seal_refused",
            path = "/api/app/trust",
            "the trust step came without a seal"
        );
        return ApiError::new("UNAUTHENTICATED", "the trust step must be sealed").into_response();
    }
    let answer = uds_after_seal(&*s, &peer, req, next, caller, seal.as_ref()).await;
    match seal {
        Some(seal) => seal_answer(answer, &seal).await,
        None => answer,
    }
}

/// One sealed request (D-117): its nonce, the keys of its exchange, both ends, method and target.
struct Seal {
    nonce: String,
    keys: cortex_sys::seal::Keys,
    me: String,
    app: String,
    method: String,
    target: String,
}

/// Open a request sealed by the app (`x-cortex-seal: <nonce>`): `Ok(None)` when it is not sealed,
/// `Ok(Some)` with its body replaced by the opened one, `Err` (the refusal to send) when it does
/// not open — another nonce, another connection (a relay), another request, or changed bytes.
async fn open_sealed<D: Door>(
    s: &D,
    peer: &Peer,
    req: &mut Request,
    now: i64,
) -> Result<Option<Seal>, Response> {
    let Some(nonce) = req
        .headers()
        .get(cortex_sys::seal::HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
    else {
        return Ok(None);
    };
    req.headers_mut().remove(cortex_sys::seal::HEADER);
    let refuse = |path: &str| {
        tracing::warn!(
            event = "app.seal_refused",
            path,
            "a sealed request on the socket does not open here"
        );
        ApiError::new("UNAUTHENTICATED", "this sealed request does not open here").into_response()
    };
    let keys = s.app_nonces().take(&nonce, now).and_then(|t| t.keys);
    let me = crate::app_trust::service_id();
    let app = crate::app_trust::peer_id(peer.token, peer.pid);
    let taken = std::mem::replace(req, Request::new(Body::empty()));
    let (mut parts, body) = taken.into_parts();
    let path = parts.uri.path().to_string();
    let (Some(keys), Some(me), Some(app)) = (keys, me, app) else {
        return Err(refuse(&path));
    };
    let Ok(bytes) = axum::body::to_bytes(body, crate::app_trust::BODY_LIMIT).await else {
        return Err(refuse(&path));
    };
    let target = parts
        .uri
        .path_and_query()
        .map_or_else(|| parts.uri.path(), axum::http::uri::PathAndQuery::as_str)
        .to_string();
    let method = parts.method.as_str().to_string();
    let ends = cortex_sys::app_proof::Ends {
        service: &me,
        app: &app,
    };
    let aad = cortex_sys::seal::request_aad(&nonce, ends, &method, &target);
    let Some(plain) = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|h| hex::decode(h.trim()).ok())
        .and_then(|b| keys.open_request(&aad, &b))
    else {
        return Err(refuse(&path));
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    *req = Request::from_parts(parts, Body::from(plain));
    Ok(Some(Seal {
        nonce,
        keys,
        me,
        app,
        method,
        target,
    }))
}

/// Seal the answer to a sealed request with the answer key of its exchange (D-117).
async fn seal_answer(answer: Response, seal: &Seal) -> Response {
    let status = answer.status();
    let (mut parts, body) = answer.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, crate::app_trust::BODY_LIMIT).await else {
        return ApiError::new("INTERNAL", "the answer could not be sealed").into_response();
    };
    let ends = cortex_sys::app_proof::Ends {
        service: &seal.me,
        app: &seal.app,
    };
    let aad = cortex_sys::seal::answer_aad(
        &seal.nonce,
        ends,
        &seal.method,
        &seal.target,
        status.as_u16(),
    );
    let Some(sealed) = seal.keys.seal_answer(&aad, &bytes) else {
        return ApiError::new("INTERNAL", "the answer could not be sealed").into_response();
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.remove(header::TRANSFER_ENCODING);
    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    parts
        .headers
        .insert(cortex_sys::seal::SEALED, HeaderValue::from_static("1"));
    Response::from_parts(parts, Body::from(hex::encode(sealed)))
}

/// The rest of the socket guard, after the request was opened: the app's proof, the terminal's
/// confirmation, the routes of each class.
async fn uds_after_seal<D: Door>(
    s: &D,
    peer: &Peer,
    mut req: Request,
    next: Next,
    mut caller: crate::caller::Caller,
    seal: Option<&Seal>,
) -> Response {
    let now = {
        use cortex_core::clock::Clock as _;
        cortex_core::clock::SystemClock.now_ms()
    };
    // D-109: an image of the app is the app only with its key's proof on this very request
    let proof = req
        .headers()
        .get(crate::app_trust::HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    req.headers_mut().remove(crate::app_trust::HEADER);
    if caller.app_image.is_some() && proof.is_some() {
        // D-113: the proof names this very request (method, target, body) and this service
        let (parts, body) = req.into_parts();
        let Ok(bytes) = axum::body::to_bytes(body, crate::app_trust::BODY_LIMIT).await else {
            return ApiError::new(
                "INVALID_ARGUMENT",
                "the request is too large for the app's proof",
            )
            .into_response();
        };
        let pin = s.app_pin();
        let me = crate::app_trust::service_id();
        let app_end = crate::app_trust::peer_id(peer.token, peer.pid);
        let target = parts
            .uri
            .path_and_query()
            .map_or_else(|| parts.uri.path(), axum::http::uri::PathAndQuery::as_str);
        let upgraded = crate::app_trust::upgrade(
            &crate::app_trust::Check {
                pin: pin.as_ref(),
                me: me.as_deref(),
                peer: app_end.as_deref(),
                sealed: seal.map(|x| x.nonce.as_str()),
            },
            &mut caller,
            proof.as_deref(),
            &crate::app_trust::Request {
                method: parts.method.as_str(),
                target,
                body: &bytes,
            },
        );
        if !upgraded {
            tracing::warn!(
                event = "app.proof_refused",
                path = parts.uri.path(),
                "a request on the socket carried an app proof that does not hold for it here"
            );
        }
        req = Request::from_parts(parts, axum::body::Body::from(bytes));
    }
    if caller.class == crate::caller::Class::Terminal && !harmless(req.method(), req.uri().path()) {
        let mut code = None;
        if let Some(t) = &caller.term {
            if let Some((id, c, new)) = s.callers().ask_terminal(t, now) {
                if new {
                    s.ask_terminal(&id);
                }
                code = Some(c);
            }
        }
        return terminal_not_confirmed(&caller, code.as_deref());
    }
    let app_step = caller.app_image.is_some()
        && crate::app_trust::open_to_app_image(req.method(), req.uri().path());
    if !caller.is_person() && !app_step && !open_to_agents(req.method(), req.uri().path()) {
        return person_only(req.uri().path());
    }
    mark(&mut req, &caller);
    req.extensions_mut().insert(Via::Uds);
    req.extensions_mut().insert(caller);
    if req.uri().path() == "/api/app/nonce" {
        // the process at the other end of this connection, named in the service's proof of its
        // key (D-117)
        if let Some(id) = crate::app_trust::peer_id(peer.token, peer.pid) {
            req.extensions_mut().insert(crate::app_trust::PeerEnd(id));
        }
    }
    next.run(req).await
}

/// `GET /api/app/token` (socket only, class `app`): the token of the app's web view. It lives only
/// in the service's memory, is new on every start and is never written to the disk (spec 23 §3
/// rule 5).
pub async fn app_token<D: Door>(
    AxState(s): AxState<Arc<D>>,
    via: Option<axum::Extension<Via>>,
    caller: Option<axum::Extension<crate::caller::Caller>>,
) -> ApiResult<Json<Value>> {
    let app = caller.is_some_and(|axum::Extension(c)| c.is_app());
    if via.map(|axum::Extension(v)| v) != Some(Via::Uds) || !app {
        return Err(ApiError::new(
            "UNAUTHENTICATED",
            "only the CORTEX app gets the token of its window",
        ));
    }
    Ok(Json(json!({
        "token": s.token(),
        "url": format!("http://127.0.0.1:{}", s.api_port()),
    })))
}
