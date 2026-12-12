//! Read routes of the phase-8 views (D-065). Thin: each handler opens a reader and calls
//! `cortex_core::labviews`. They sit inside the lock guard like every record route (423
//! `CORTEX_LOCKED` while locked).
//!
//! | Route | What |
//! |---|---|
//! | `GET /api/lab/run` | one bridge search with every pair it looked at (Candidates, Hypothesis tree) |
//! | `GET /api/lab/scoreboard` | model lines, score cells, cost per task kind, questions closed by space |
//! | `GET /api/spectrum?limit=&min=` | the newest sessions with their event counts |
//! | `GET /api/spectrum/events.bin?ids=` | the events of the named sessions, 12 bytes each |
//! | `GET /api/spectrum/log?id=&limit=` | the event log of one session |
//! | `GET /api/crt/day?from=&to=` | the numbers of the CRT start's letter |
//! | `POST /api/lab/demo-council` | invented, marked council rows on a development record (debug only) |
//! | `POST /api/lab/demo-classify` | queue the No-AI classification on a development record (debug only) |

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Query, State as AxState};
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use cortex_core::labviews::{day, run, scoreboard, spectrum};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, merged into the main router inside the lock guard.
pub fn routes() -> Router<Arc<State>> {
    let r = Router::new()
        .route("/api/lab/run", get(lab_run))
        .route("/api/lab/scoreboard", get(lab_scoreboard))
        .route("/api/spectrum", get(spectrum_sessions))
        .route("/api/spectrum/events.bin", get(spectrum_events))
        .route("/api/spectrum/log", get(spectrum_log))
        .route("/api/crt/day", get(crt_day));
    // invented council rows for the Scoreboard's demo film (no model is wired yet); never in a release
    #[cfg(debug_assertions)]
    let r = r
        .route("/api/lab/demo-council", axum::routing::post(demo_council))
        .route("/api/lab/demo-classify", axum::routing::post(demo_classify));
    r
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

async fn lab_run(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || run::run(&*s.db().reader()?, s.now())).await?;
    Ok(Json(json!(v)))
}

async fn lab_scoreboard(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || scoreboard::read(&*s.db().reader()?)).await?;
    Ok(Json(json!(v)))
}

#[derive(Deserialize)]
struct SessionsQ {
    limit: Option<usize>,
    min: Option<i64>,
}

async fn spectrum_sessions(AxState(s): St, Query(q): Query<SessionsQ>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        spectrum::sessions(
            &*s.db().reader()?,
            q.limit.unwrap_or(12),
            q.min.unwrap_or(3).max(1),
        )
    })
    .await?;
    Ok(Json(json!({ "sessions": v, "types": spectrum::TYPES })))
}

#[derive(Deserialize)]
struct IdsQ {
    ids: Option<String>,
}

async fn spectrum_events(AxState(s): St, Query(q): Query<IdsQ>) -> ApiResult<Response> {
    let ids: Vec<String> = q
        .ids
        .unwrap_or_default()
        .split(',')
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect();
    if ids.is_empty() {
        return Err(ApiError::new(
            "INVALID",
            "name the sessions: ids=conv_…,conv_…",
        ));
    }
    let bytes = blocking(move || {
        let r = s.db().reader()?;
        let sessions = spectrum::named(&r, &ids)?;
        spectrum::events_bin(&r, &sessions)
    })
    .await?;
    let mut resp = bytes.into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[derive(Deserialize)]
struct LogQ {
    id: String,
    limit: Option<usize>,
}

async fn spectrum_log(AxState(s): St, Query(q): Query<LogQ>) -> ApiResult<Json<Value>> {
    let v =
        blocking(move || spectrum::log(&*s.db().reader()?, &q.id, q.limit.unwrap_or(400))).await?;
    Ok(Json(json!({ "log": v })))
}

#[derive(Deserialize)]
struct DayQ {
    from: i64,
    to: i64,
}

async fn crt_day(AxState(s): St, Query(q): Query<DayQ>) -> ApiResult<Json<Value>> {
    if q.to <= q.from || q.to - q.from > 2 * 86_400_000 {
        return Err(ApiError::new("INVALID", "from and to must span one day"));
    }
    let v = blocking(move || day::read(&*s.db().reader()?, q.from, q.to)).await?;
    Ok(Json(json!(v)))
}

#[cfg(debug_assertions)]
#[derive(Deserialize, Default)]
struct DemoB {
    #[serde(default)]
    clear: bool,
}

#[cfg(debug_assertions)]
async fn demo_council(AxState(s): St, body: Option<Json<DemoB>>) -> ApiResult<Json<Value>> {
    if std::env::var_os("CORTEX_DEV").is_none() {
        return Err(ApiError::new("NOT_FOUND", "only on a development record"));
    }
    let clear = body.is_some_and(|b| b.clear);
    let v = blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let v = if clear {
            cortex_core::labviews::demo::clear(&tx)?;
            json!({"cleared": true})
        } else {
            cortex_core::labviews::demo::fill(&tx, s.now())?
        };
        tx.commit()?;
        Ok(v)
    })
    .await?;
    Ok(Json(v))
}

/// A development record from `cortex demo install` has no classification yet (the import path that
/// queues it is not taken), so the Lab's search finds no important thoughts: queue the No-AI
/// classification (rules and keywords, a real computation) for the job runner.
#[cfg(debug_assertions)]
async fn demo_classify(AxState(s): St) -> ApiResult<Json<Value>> {
    if std::env::var_os("CORTEX_DEV").is_none() {
        return Err(ApiError::new("NOT_FOUND", "only on a development record"));
    }
    let id = blocking(move || cortex_core::classify::enqueue(&s.db().writer(), s.now())).await?;
    Ok(Json(json!({ "job": id })))
}

#[cfg(test)]
mod tests {
    use axum::http::Method;

    #[test]
    fn every_phase8_route_is_closed_while_locked() {
        for p in [
            "/api/lab/run",
            "/api/lab/scoreboard",
            "/api/lab/demo-council",
            "/api/lab/demo-classify",
            "/api/spectrum",
            "/api/spectrum/events.bin",
            "/api/spectrum/log",
            "/api/crt/day",
        ] {
            assert!(!crate::lock::open_while_locked(&Method::GET, p), "{p}");
            assert!(!crate::lock::open_while_locked(&Method::POST, p), "{p}");
        }
    }
}
