//! Routes of phase 6, items 12–21 (p6-b): the Pulse hero data (12 §4), Council and the model router
//! (13 §1), Constellation and Pipeline (13 §2), Code Swarm and Agent Ops (14 §1–2), activity sources
//! and the Day view (17 A), the cross-check (17 B) and the Range numbers (19 §3).
//!
//! Every route sits behind the lock guard of `api::router` (423 while locked). Reads use a reader;
//! what changes the record runs in one write transaction with the ledger. Choices only the person
//! makes — switching a source, registering a witness — need the app or a terminal (`person`).
//! No route calls a language model: the service has no provider (05 §2.3), so a Council answers
//! that it has no members, plainly.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use cortex_core::ledger::Ledger;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes of this file.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/p6b/pulse/hero", get(hero))
        .route("/api/p6b/council", post(council))
        .route("/api/p6b/council/runs", get(council_runs))
        .route("/api/p6b/council/runs/{id}", get(council_run))
        .route(
            "/api/p6b/council/runs/{id}/feedback",
            post(council_feedback),
        )
        .route("/api/p6b/router", get(router_cells))
        .route("/api/p6b/router/mode", put(router_mode))
        .route("/api/p6b/constellation", get(constellation))
        .route("/api/p6b/swarm/{session}", get(swarm))
        .route("/api/p6b/swarm/{session}/refresh", post(swarm_refresh))
        .route("/api/p6b/ops/{session}", get(ops))
        .route("/api/p6b/activity", get(activity_list))
        .route("/api/p6b/activity/{kind}", put(activity_set))
        .route("/api/p6b/activity/git/import", post(git_import))
        .route("/api/p6b/activity/mail/import", post(mail_import))
        .route("/api/p6b/day/{day}", get(day))
        .route("/api/p6b/witness/nightly", post(witness_nightly))
        .route("/api/p6b/witness/people", post(witness_person))
        .route("/api/p6b/witness/{seq}", get(witness_of))
        .route("/api/p6b/witness/{seq}/cosign", post(witness_cosign))
        .route("/api/p6b/range", get(range_metrics))
        .route("/api/p6b/range/detect", post(range_detect))
        .route("/api/p6b/demo", post(demo))
}

#[derive(Deserialize, Default)]
#[cfg_attr(
    not(debug_assertions),
    allow(dead_code, reason = "demo data exists only in development builds")
)]
struct DemoB {
    /// `all` (default): the session, the agents, router scores and one Council run; `council`: one
    /// more Council run; `calls`: a burst of real tool calls by the demo agents (light dots);
    /// `live`: the next part of the live coding session.
    part: Option<String>,
    /// For `live`: which part (0, 1, …).
    step: Option<usize>,
    /// For `council` and `all`: pause per scripted answer (ms).
    pause_ms: Option<u64>,
    /// For `calls`: how many.
    count: Option<usize>,
}

/// Invented data for the views of this package (development builds with `CORTEX_DEV=1` only).
async fn demo(AxState(s): St, body: Option<Json<DemoB>>) -> ApiResult<Json<Value>> {
    #[cfg(debug_assertions)]
    {
        if std::env::var_os("CORTEX_DEV").is_none() {
            return Err(ApiError::new(
                "FEATURE_DISABLED",
                "demo data only in development (CORTEX_DEV=1)",
            ));
        }
        let b = body.map(|Json(b)| b).unwrap_or_default();
        let part = b.part.clone().unwrap_or_else(|| "all".into());
        if part == "calls" {
            demo_calls(&s, b.count.unwrap_or(24));
            return Ok(Json(json!({"started": true})));
        }
        let s2 = s.clone();
        // a development route: the reason of a failure is said in full
        let v = tokio::task::spawn_blocking(move || {
            let s = s2;
            let enc = cortex_core::recall::tokens::shared().get()?;
            let counter = cortex_core::recall::tokens::Counter(enc);
            match part.as_str() {
                "live" => write(&s, |c, l| {
                    cortex_core::p6b_demo::live_step(c, l, b.step.unwrap_or(0))
                }),
                "council" => {
                    let w = s.db().writer();
                    let id = cortex_core::p6b_demo::council_run(
                        &w,
                        s.clock(),
                        &counter,
                        b.pause_ms.unwrap_or(350),
                    )?;
                    Ok(json!({"council": id}))
                }
                _ => {
                    let mut v = write(&s, cortex_core::p6b_demo::seed)?;
                    let w = s.db().writer();
                    // one run is enough for the views; a second seed adds none
                    let runs: i64 =
                        w.query_row("SELECT count(*) FROM council_runs", [], |r| r.get(0))?;
                    if runs == 0 {
                        v["council"] = json!(cortex_core::p6b_demo::council_run(
                            &w,
                            s.clock(),
                            &counter,
                            b.pause_ms.unwrap_or(300)
                        )?);
                    }
                    Ok::<_, cortex_core::Error>(v)
                }
            }
        })
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(|e| ApiError::new("DEMO_FAILED", e.to_string()))?;
        if v.get("step").is_some() {
            s.emit(
                "records.added",
                json!({"ids": v["ids"], "count": v["added"], "source": "claude_code", "live": true}),
            );
        }
        Ok(Json(v))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = (s, body);
        Err(ApiError::new(
            "FEATURE_DISABLED",
            "demo data only in development builds",
        ))
    }
}

/// A burst of real tool calls by the demo agents, one after the other on a worker thread, through
/// the same door code every agent's call takes (`tools::invoke`): each opens a `running` row, sends
/// `tool.call`, searches the record and closes its row (13 tests 12, 13).
#[cfg(debug_assertions)]
fn demo_calls(s: &Arc<State>, count: usize) {
    let clients: Vec<cortex_tools::clients::Client> = {
        let Ok(r) = s.db().reader() else { return };
        [
            "agt_DEMO0000000000000000000001",
            "agt_DEMO0000000000000000000004",
            "agt_DEMO0000000000000000000002",
            "agt_DEMO0000000000000000000003",
        ]
        .iter()
        .filter_map(|id| cortex_tools::clients::get(&r, id).ok().flatten())
        .collect()
    };
    let n = clients.len().max(1);
    // one worker per agent, so several calls are on their way at once (as with real agents)
    for (k, c) in clients.into_iter().enumerate() {
        let s = s.clone();
        std::thread::spawn(move || {
            let asks = [
                ("search", json!({"query": "sync log merge", "limit": 5})),
                ("lessons_for", json!({"task": "change the sync log format"})),
                ("search", json!({"query": "offline store", "limit": 5})),
                (
                    "recall",
                    json!({"query": "how do devices merge their changes", "budget_tokens": 600}),
                ),
            ];
            std::thread::sleep(std::time::Duration::from_millis(k as u64 * 130));
            for i in (k..count).step_by(n) {
                let (tool, args) = &asks[(i / n + k) % asks.len()];
                let _ = s.db().writer().execute(
                    "UPDATE agent_clients SET last_seen = ?2 WHERE id = ?1",
                    rusqlite::params![c.id, s.now()],
                );
                let _ = cortex_tools::tools::invoke(&*s, &c, "mcp", None, tool, args);
                std::thread::sleep(std::time::Duration::from_millis(
                    260 + (i as u64 * 97) % 520,
                ));
            }
        });
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn read<T>(
    s: &State,
    f: impl FnOnce(&Connection) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let r = s.db().reader()?;
    f(&r)
}

fn write<T>(
    s: &State,
    f: impl FnOnce(&Connection, &Ledger<'_>) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let l = Ledger::load(&tx, s.clock())?;
    let out = f(&tx, &l)?;
    tx.commit()?;
    Ok(out)
}

fn tz(s: &State) -> jiff::tz::TimeZone {
    s.db()
        .reader()
        .ok()
        .and_then(|r| Ledger::load(&r, s.clock()).ok().map(|l| l.tz))
        .unwrap_or_else(jiff::tz::TimeZone::system)
}

/// The person: the app's window or an interactive terminal (07 §4.1).
fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(
            ApiError::new("NEEDS_CONFIRMATION", "only you can decide this")
                .hint("Run the command in your own terminal, or use the app."),
        )
    }
}

fn to_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

#[derive(Deserialize, Default)]
struct Since {
    since: Option<i64>,
    until: Option<i64>,
}

async fn hero(AxState(s): St, Query(q): Query<Since>) -> ApiResult<Json<Value>> {
    let tz = tz(&s);
    let v = blocking(move || {
        read(&s, |c| {
            Ok(to_json(&cortex_core::pulse_hero::hero(
                c,
                s.now(),
                &tz,
                q.since,
            )?))
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct CouncilReq {
    question: String,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    max_cost_usd: Option<f64>,
    #[serde(default)]
    decompose: Option<bool>,
    #[serde(default)]
    confirmed: bool,
}

async fn council(AxState(s): St, Json(b): Json<CouncilReq>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        // on the writer, not in one transaction: the recall writes its log in its own (05 §18.12),
        // and every stage is kept even when a later one fails
        let tx = s.db().writer();
        let abort = std::sync::atomic::AtomicBool::new(false);
        let tok = cortex_core::recall::tokens::shared().get()?;
        let counter = cortex_core::recall::tokens::Counter(tok);
        let env = cortex_core::council::Env {
            conn: &tx,
            clock: s.clock(),
            tokens: &counter,
            abort: &abort,
        };
        let mut req =
            cortex_core::council::Request::new(&b.question, b.origin.as_deref().unwrap_or("ui"));
        req.max_cost_usd = b.max_cost_usd;
        req.decompose = b.decompose;
        req.confirmed = b.confirmed;
        // no provider is wired into the service (05 §2.3): no members
        let ran = cortex_core::council::run(&env, &req, &[])?;
        let view = cortex_core::council::views::run_view(&tx, &ran.run_id)?;
        Ok(json!({"run": to_json(&ran), "view": view}))
    })
    .await?;
    Ok(Json(v))
}

async fn council_runs(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || read(&s, |c| cortex_core::council::views::runs(c, 50))).await?;
    Ok(Json(json!({"runs": v})))
}

async fn council_run(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || read(&s, |c| cortex_core::council::views::run_view(c, &id))).await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Feedback {
    up: bool,
    #[serde(default)]
    model: Option<String>,
}

async fn council_feedback(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Feedback>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        write(&s, |c, _| {
            cortex_core::council::feedback(c, &id, b.model.as_deref(), b.up, now)
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Kind {
    task_kind: Option<String>,
}

async fn router_cells(AxState(s): St, Query(q): Query<Kind>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        read(&s, |c| {
            use cortex_core::council::{check, router};
            let kinds: Vec<&str> = match q.task_kind.as_deref() {
                Some(k) => vec![check::TASK_KINDS.iter().copied().find(|x| *x == k).unwrap_or("other")],
                None => check::TASK_KINDS.to_vec(),
            };
            let mut out = Vec::new();
            for k in kinds {
                out.push(json!({"task_kind": k, "cells": to_json(&router::cells(c, k)?), "best": to_json(&router::best(c, k)?)}));
            }
            Ok(json!({"mode": router::mode(c)?, "kinds": out, "min_trials": router::MIN_TRIALS}))
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Mode {
    mode: String,
}

async fn router_mode(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<Mode>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    if !["off", "suggest", "auto"].contains(&b.mode.as_str()) {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "mode: off, suggest or auto",
        ));
    }
    let v = blocking(move || {
        let now = s.now();
        write(&s, |c, _| {
            cortex_core::db::set_setting(c, "council.router_mode", &json!(b.mode), now)?;
            Ok(json!({"mode": b.mode}))
        })
    })
    .await?;
    Ok(Json(v))
}

async fn constellation(AxState(s): St, Query(q): Query<Since>) -> ApiResult<Json<Value>> {
    let tz = tz(&s);
    let v = blocking(move || {
        let now = s.now();
        read(&s, |c| {
            cortex_core::council::views::constellation(c, now, q.since.unwrap_or(now - 60_000), &tz)
        })
    })
    .await?;
    Ok(Json(v))
}

fn session_id(c: &Connection, s: &str) -> cortex_core::Result<String> {
    if s == "live" || s == "latest" {
        cortex_core::codeswarm::latest(c)?
            .ok_or_else(|| cortex_core::Error::NotFound("no coding session yet".into()))
    } else {
        Ok(s.to_string())
    }
}

async fn swarm(
    AxState(s): St,
    Path(id): Path<String>,
    Query(q): Query<Since>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        read(&s, |c| {
            let id = session_id(c, &id)?;
            cortex_core::codeswarm::swarm::view(c, &id, q.until)
        })
    })
    .await?;
    Ok(Json(v))
}

async fn swarm_refresh(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        write(&s, |c, _| {
            let id = session_id(c, &id)?;
            let (files, edges) = cortex_core::codeswarm::swarm::refresh(c, &id)?;
            Ok(json!({"session": id, "files": files, "edges": edges}))
        })
    })
    .await?;
    Ok(Json(v))
}

async fn ops(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        read(&s, |c| {
            let id = session_id(c, &id)?;
            cortex_core::codeswarm::ops::view(c, &id, now)
        })
    })
    .await?;
    Ok(Json(v))
}

async fn activity_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || read(&s, cortex_core::activity::list)).await?;
    Ok(Json(json!({"sources": v})))
}

#[derive(Deserialize)]
struct ActivitySet {
    enabled: Option<bool>,
    retention_days: Option<i64>,
    keep_raw: Option<bool>,
}

async fn activity_set(
    AxState(s): St,
    headers: HeaderMap,
    Path(kind): Path<String>,
    Json(b): Json<ActivitySet>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = blocking(move || {
        write(&s, |c, l| {
            let mut out = json!({"source": kind});
            if let Some(on) = b.enabled {
                out = cortex_core::activity::set_enabled(c, l, &kind, on)?;
            }
            if b.retention_days.is_some() || b.keep_raw.is_some() {
                cortex_core::activity::set_retention(
                    c,
                    &kind,
                    b.retention_days,
                    b.keep_raw.unwrap_or(false),
                )?;
            }
            Ok(out)
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct GitReq {
    repo: std::path::PathBuf,
    emails: Vec<String>,
    #[serde(default)]
    signing_keys: Vec<String>,
}

async fn git_import(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<GitReq>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = blocking(move || {
        write(&s, |c, l| {
            Ok(to_json(&cortex_core::activity::git::import(
                c,
                l,
                &b.repo,
                &b.emails,
                &b.signing_keys,
            )?))
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct MailReq {
    mailbox: std::path::PathBuf,
    files: Vec<std::path::PathBuf>,
    own: Vec<String>,
    #[serde(default)]
    received_body: bool,
}

async fn mail_import(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<MailReq>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = blocking(move || {
        let archive = s.home().root().join("witness").join("mail");
        write(&s, |c, l| {
            let opt = cortex_core::activity::mail::MailImport {
                mailbox: &b.mailbox,
                files: &b.files,
                own: &b.own,
                received_body: b.received_body,
                archive: Some(&archive),
            };
            Ok(to_json(&cortex_core::activity::mail::import(c, l, &opt)?))
        })
    })
    .await?;
    Ok(Json(v))
}

async fn day(AxState(s): St, Path(d): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || read(&s, |c| cortex_core::activity::day::day(c, &d))).await?;
    Ok(Json(v))
}

async fn witness_of(AxState(s): St, Path(seq): Path<i64>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        read(&s, |c| {
            let (score, list) = cortex_core::witness::score(c, seq)?;
            Ok(json!({"seq": seq, "score": score, "witnesses": list}))
        })
    })
    .await?;
    Ok(Json(v))
}

async fn witness_nightly(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || write(&s, cortex_core::witness::nightly)).await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Person {
    name: String,
    public_key: String,
    verified_via: String,
}

async fn witness_person(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<Person>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = blocking(move || {
        let now = s.now();
        write(&s, |c, _| {
            Ok(json!({"id": cortex_core::witness::add_person(c, &b.name, &b.public_key, &b.verified_via, now)?}))
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Cosign {
    person: String,
    signature: String,
}

async fn witness_cosign(
    AxState(s): St,
    Path(seq): Path<i64>,
    Json(b): Json<Cosign>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        write(&s, |c, _| {
            let ok = cortex_core::witness::cosign(c, seq, &b.person, &b.signature, now)?;
            let score = cortex_core::witness::compute(c, seq, now)?;
            Ok(json!({"valid": ok, "score": score}))
        })
    })
    .await?;
    Ok(Json(v))
}

async fn range_metrics(AxState(s): St) -> ApiResult<Json<Value>> {
    let tz = tz(&s);
    let v =
        blocking(move || read(&s, |c| cortex_core::range_detect::metrics(c, s.now(), &tz))).await?;
    Ok(Json(v))
}

async fn range_detect(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        write(&s, |c, _| {
            let (objects, bridges) = cortex_core::range_detect::detect_bridges(c, now)?;
            let (records, transfers, method) = cortex_core::range_detect::detect_transfers(c, now)?;
            Ok(json!({"objects": objects, "bridges": bridges, "records": records, "transfers": transfers, "method": method}))
        })
    })
    .await?;
    Ok(Json(v))
}

/// Hours between two nightly runs.
const NIGHTLY_EVERY_MS: i64 = 20 * 3_600_000;

/// The nightly work of this package (17 B2, 19 §3), looked at once an hour: the consistency checks
/// and corroboration scores, then bridge and transfer detection. Skipped while the record is locked or
/// jobs are held (memory pressure). Started from `daemon::async_main` (one marked line).
pub async fn timer(state: Arc<State>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3_600)).await;
        if state.jobs_held() || state.gate().is_locked() {
            continue;
        }
        let s = state.clone();
        let res = tokio::task::spawn_blocking(move || -> cortex_core::Result<Option<Value>> {
            let now = s.now();
            let last = {
                let r = s.db().reader()?;
                cortex_core::db::get_setting(&r, "p6b.nightly_at")?.and_then(|v| v.as_i64())
            };
            if last.is_some_and(|l| now - l < NIGHTLY_EVERY_MS) {
                return Ok(None);
            }
            let report = write(&s, |c, l| {
                let checks = cortex_core::witness::nightly(c, l)?;
                let (objects, bridges) = cortex_core::range_detect::detect_bridges(c, now)?;
                let (records, transfers, method) =
                    cortex_core::range_detect::detect_transfers(c, now)?;
                cortex_core::db::set_setting(c, "p6b.nightly_at", &json!(now), now)?;
                Ok(
                    json!({"checks": checks, "range": {"objects": objects, "bridges": bridges,
                          "records": records, "transfers": transfers, "method": method}}),
                )
            })?;
            Ok(Some(report))
        })
        .await;
        match res {
            Ok(Ok(Some(r))) => {
                tracing::info!(event = "p6b.nightly", witnesses = %r["checks"]["witnesses_written"], bridges = %r["range"]["bridges"]);
                state.emit("crosscheck.done", json!({"clock_warnings": r["checks"]["clock_warnings"], "bridges": r["range"]["bridges"]}));
            }
            Ok(Err(e)) => tracing::warn!(event = "p6b.nightly_failed", error = %e),
            _ => {}
        }
    }
}
