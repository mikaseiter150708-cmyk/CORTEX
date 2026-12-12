//! Read routes of the ANSWERS views (09 §6) for what the canvas snapshot does not carry
//! (`cortex_core::answers`): the local day of every entry, and the topics of Returns. Both are
//! record routes: while the record is locked they answer `423 CORTEX_LOCKED` like every other one
//! (the lock guard in `api.rs` sits over them).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::State as AxState;
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use cortex_core::answers;
use serde_json::Value;
use std::sync::Arc;

/// The two routes.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/answers/days", get(days))
        .route("/api/answers/returns", get(returns))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// `GET /api/answers/days`: `"CXD1" | u32 count | count × (u32 num, i32 local day)`.
async fn days(AxState(s): AxState<Arc<State>>) -> ApiResult<Response> {
    let bytes = blocking(move || answers::local_days(&*s.db().reader()?)).await?;
    let mut resp = bytes.into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    Ok(resp)
}

/// `GET /api/answers/returns`: the topics of the Returns view with the entries that mention them.
async fn returns(AxState(s): AxState<Arc<State>>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || answers::returns(&*s.db().reader()?)).await?,
    ))
}
