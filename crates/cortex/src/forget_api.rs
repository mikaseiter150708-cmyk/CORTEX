//! `POST /api/forget` (06 §1.10–§1.11, 07 §4.3 `cortex forget`): the person destroys an entry for
//! good; the chain stays verifiable (`cortex_core::forget`). Only the person (the app or an
//! interactive terminal, spec 23 caller classes), never an agent: there is no MCP tool for it.
//!
//! `{id}` answers the list of effects and changes nothing; `{id, confirm: true}` forgets.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::State as AxState;
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// The route (merged with the set-up routes, behind the lock guard).
pub fn routes() -> Router<Arc<State>> {
    Router::new().route("/api/forget", post(forget_route))
}

#[derive(Deserialize)]
struct Body {
    id: String,
    #[serde(default)]
    confirm: bool,
}

async fn forget_route(
    AxState(s): AxState<Arc<State>>,
    headers: HeaderMap,
    Json(b): Json<Body>,
) -> ApiResult<Json<Value>> {
    if !crate::caller::person(&headers) {
        return Err(
            ApiError::new("NEEDS_CONFIRMATION", "only you can forget an entry")
                .hint("Run `cortex forget` in your own terminal, or use the app."),
        );
    }
    if s.tutorial().is_on() {
        return Err(ApiError::new(
            "CONFLICT",
            "the tutorial runs: leave it before forgetting an entry",
        ));
    }
    let s2 = s.clone();
    let out = tokio::task::spawn_blocking(move || -> ApiResult<Value> {
        if !b.confirm {
            let e = cortex_core::forget::preview(&*s2.db().reader()?, &b.id)?;
            return Ok(json!({"forgotten": false, "effects": e}));
        }
        let mut w = s2.db().writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(cortex_core::Error::from)?;
        let ledger = cortex_core::ledger::Ledger::load(&tx, s2.clock())
            .map_err(cortex_core::Error::from)?;
        let f = cortex_core::forget::forget(&tx, &ledger, &b.id, s2.now())?;
        tx.commit().map_err(cortex_core::Error::from)?;
        Ok(json!({"forgotten": true, "forget_id": f.forget_id, "tombstones": f.tombstones, "effects": f.effects}))
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    if out["forgotten"] == true {
        let _ = s.caches().clear();
        s.emit(
            "records.forgotten",
            json!({"record": out["effects"]["record"], "tombstones": out["tombstones"]}),
        );
    }
    Ok(Json(out))
}
