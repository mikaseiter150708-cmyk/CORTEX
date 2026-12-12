//! Read routes of the five Range views (spec 19 §2) and the person's edit of an entry's fields
//! (19 §1: "human edits win"). Thin: every handler opens a reader (or one write transaction) and
//! calls `cortex_core::range::view` / `fields`. They sit inside the lock guard like every record
//! route (423 `CORTEX_LOCKED` while locked).
//!
//! | Route | What |
//! |---|---|
//! | `GET /api/range?from=&to=` | fields with counts, Range (active fields), entropy, widest month |
//! | `GET /api/range/records.bin` | the canvas's field column, 8 bytes per fielded entry |
//! | `GET /api/range/time?unit=month\|week` | the matrix fields × time and the bridge markers |
//! | `GET /api/range/bridges?limit=` | bridges between fields with their evidence verbatim |
//! | `GET /api/range/bridges/{id}` | one bridge |
//! | `GET /api/range/transfers` | transfers with both ends and the gap in months |
//! | `GET /api/range/lineage?start=` | the tree of an idea's predecessors |
//! | `PUT /api/range/records/{id}/fields` | the person sets an entry's fields |

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use cortex_core::range::{self, view};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, merged into the main router inside the lock guard.
pub fn routes() -> Router<Arc<State>> {
    let r = Router::new()
        .route("/api/range", get(summary))
        .route("/api/range/records.bin", get(records_bin))
        .route("/api/range/time", get(field_time))
        .route("/api/range/bridges", get(bridges))
        .route("/api/range/bridges/{id}", get(bridge))
        .route("/api/range/transfers", get(transfers))
        .route("/api/range/lineage", get(lineage))
        .route("/api/range/records/{id}/fields", put(set_fields));
    // invented bridges and transfers on a development record, for the views' demo films (bridge and
    // transfer detection is phase 6); never in a release build
    #[cfg(debug_assertions)]
    let r = r.route("/api/range/demo-links", axum::routing::post(demo_links));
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

#[derive(Deserialize)]
struct PeriodQ {
    from: Option<i64>,
    to: Option<i64>,
}

async fn summary(AxState(s): St, Query(q): Query<PeriodQ>) -> ApiResult<Json<Value>> {
    let v = blocking(move || view::summary(&*s.db().reader()?, q.from, q.to)).await?;
    Ok(Json(json!(v)))
}

async fn records_bin(AxState(s): St) -> ApiResult<Response> {
    let bytes = blocking(move || view::records_bin(&*s.db().reader()?)).await?;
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
struct TimeQ {
    unit: Option<String>,
}

async fn field_time(AxState(s): St, Query(q): Query<TimeQ>) -> ApiResult<Json<Value>> {
    let unit = match q.unit.as_deref() {
        None | Some("month") => view::Unit::Month,
        Some("week") => view::Unit::Week,
        Some(other) => {
            return Err(ApiError::new(
                "INVALID",
                format!("unit must be month or week, not {other}"),
            ))
        }
    };
    let v = blocking(move || view::field_time(&*s.db().reader()?, unit)).await?;
    Ok(Json(json!(v)))
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<usize>,
}

/// Most bridges one answer carries (each with two texts).
const BRIDGE_LIMIT: usize = 200;

async fn bridges(AxState(s): St, Query(q): Query<LimitQ>) -> ApiResult<Json<Value>> {
    let limit = q.limit.unwrap_or(60).min(BRIDGE_LIMIT);
    let v = blocking(move || view::bridges(&*s.db().reader()?, limit)).await?;
    Ok(Json(json!({ "bridges": v })))
}

async fn bridge(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let key = id.clone();
    let v = blocking(move || view::bridge(&*s.db().reader()?, &key)).await?;
    match v {
        Some(b) => Ok(Json(json!({ "bridge": b }))),
        None => Err(ApiError::new(
            "NOT_FOUND",
            format!("no bridge between fields: {id}"),
        )),
    }
}

async fn transfers(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || view::transfers(&*s.db().reader()?)).await?;
    Ok(Json(json!({ "transfers": v })))
}

#[derive(Deserialize)]
struct LineageQ {
    start: Option<String>,
}

async fn lineage(AxState(s): St, Query(q): Query<LineageQ>) -> ApiResult<Json<Value>> {
    let v = blocking(move || view::lineage(&*s.db().reader()?, q.start.as_deref())).await?;
    Ok(Json(json!({ "lineage": v })))
}

#[derive(Deserialize)]
struct FieldW {
    field: i64,
    weight: f64,
}

#[derive(Deserialize)]
struct FieldsBody {
    fields: Vec<FieldW>,
}

/// The person: the app's own window or an interactive terminal (07 §4.1).
fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(
            ApiError::new("NEEDS_CONFIRMATION", "this can only be decided by you")
                .hint("Run the command in your own terminal, or use the app."),
        )
    }
}

async fn set_fields(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<FieldsBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let fields: Vec<(i64, f64)> = b.fields.iter().map(|f| (f.field, f.weight)).collect();
    let key = id.clone();
    blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        range::set_fields(&tx, &key, &fields, s.now())?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({ "ok": true, "record_id": id })))
}

#[cfg(debug_assertions)]
async fn demo_links(AxState(s): St) -> ApiResult<Json<Value>> {
    if std::env::var_os("CORTEX_DEV").is_none() {
        return Err(ApiError::new("NOT_FOUND", "only on a development record"));
    }
    let v = blocking(move || {
        // the record's fields first (the job `classify_fields`, No AI), then the invented links
        let tok = cortex_core::ingest::chunk::Cl100k::new()?;
        let run = range::FieldsRun {
            deps: range::Deps::no_ai(&tok),
            job_id: None,
            batch: range::fields::BATCH,
        };
        let stats = range::classify_pending(s.db(), s.clock(), &run)?;
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let n = range::demo::fill(&tx, s.now())?;
        tx.commit()?;
        Ok(json!({ "fields": stats, "links": n }))
    })
    .await?;
    Ok(Json(json!(v)))
}

#[cfg(test)]
mod tests {
    use axum::http::Method;

    #[test]
    fn every_range_route_is_closed_while_locked() {
        for p in [
            "/api/range",
            "/api/range/records.bin",
            "/api/range/time",
            "/api/range/bridges",
            "/api/range/bridges/brg_x",
            "/api/range/transfers",
            "/api/range/lineage",
            "/api/range/records/rec_x/fields",
        ] {
            assert!(!crate::lock::open_while_locked(&Method::GET, p), "{p}");
            assert!(!crate::lock::open_while_locked(&Method::PUT, p), "{p}");
        }
    }
}
