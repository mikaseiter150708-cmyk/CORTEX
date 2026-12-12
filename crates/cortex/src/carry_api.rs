//! Carry over for the person (spec 25 §4, §5): the list of conversations to choose from and
//! "Refresh first". The block itself comes from the existing `POST /api/tools/recall` with
//! `mode: carry_over` (§2), so every caller goes through its own profile and approval there.
//!
//! These two routes are the person's only: the doors of spec 23 let agents and scripts reach just
//! the routes that check their own approval, and these are not among them (titles of
//! conversations are record content; queuing jobs is the person's choice).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::routing::get;
use axum::{Json, Router};
use cortex_core::recall::carry;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// The routes.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/carry/suggestions", get(suggestions))
        .route("/api/carry/{conv}/refresh", get(plan).post(refresh))
}

/// `GET /api/carry/suggestions`: the five conversations with the person's newest message, without
/// sub-agents and "Not mine" (§5). Nothing is chosen.
async fn suggestions(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let list = carry::suggestions(&r, carry::SUGGESTIONS, s.now())?;
        let allow = cortex_core::db::get_setting(&r, crate::carry_cli::ALLOW_COPY)?
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok(json!({"conversations": list, "allow_copy": allow}))
    })
    .await?;
    Ok(Json(v))
}

fn conv_ok(conv: &str) -> ApiResult<()> {
    if conv.starts_with("conv_") && conv.len() <= 64 {
        Ok(())
    } else {
        Err(ApiError::new(
            "INVALID_ARGUMENT",
            "name the conversation by its conv_ id",
        ))
    }
}

/// `GET /api/carry/{conv}/refresh`: what "Refresh first" would run, for the confirmation (02 §2.2).
async fn plan(AxState(s): St, Path(conv): Path<String>) -> ApiResult<Json<Value>> {
    conv_ok(&conv)?;
    let p = blocking(move || carry::refresh_plan(&*s.db().reader()?, &conv, s.now())).await?;
    Ok(Json(json!({"plan": p})))
}

/// `POST /api/carry/{conv}/refresh` `{confirm: true}`: queue J1, J5, J6, J7, J8 for this
/// conversation after the person's yes (§4). Without `confirm` it only answers the plan.
async fn refresh(
    AxState(s): St,
    Path(conv): Path<String>,
    body: Option<Json<Value>>,
) -> ApiResult<Json<Value>> {
    conv_ok(&conv)?;
    let confirm = body
        .as_ref()
        .and_then(|b| b.get("confirm"))
        .and_then(Value::as_bool)
        == Some(true);
    let s2 = s.clone();
    let v = blocking(move || {
        let w = s2.db().writer();
        let p = carry::refresh_plan(&w, &conv, s2.now())?;
        if !confirm {
            return Ok(json!({"plan": p, "queued": false}));
        }
        let jobs = carry::refresh(&w, &conv, s2.now())?;
        Ok(json!({"plan": p, "queued": true, "jobs": jobs}))
    })
    .await?;
    if v["queued"] == true {
        s.wake_worker();
    }
    Ok(Json(v))
}
