//! REST routes of the recall engine (05 §18, §19; 07 §7 "Gedächtnis"): `POST /api/recall`,
//! `POST /api/ask` and `POST /api/recall-log/{id}/feedback`. Thin: every handler calls
//! `cortex_core::recall` on a reader, answers, and writes the log afterwards (§18.12: logging is
//! not on the path). Behind the lock guard like every record route.
//!
//! The body of `/api/recall` is `cortex_core::recall::RecallRequest` (07 `recall` input: `query`,
//! `project`, `files`, `budget_tokens`, `include`, `format`; plus `client`, `session_id`, `mode`,
//! `as_of`, `tools`, `spaces`, `channel`, `tool`); the answer is the JSON of 05 §18.9
//! (`RecallAnswer`, `text` = the `<cortex_memory>` block). `/api/ask` takes
//! `cortex_core::recall::ask::AskRequest` and gives `AskAnswer`. No language model is wired in the
//! service, so Ask answers without one (05 §19.5).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::routing::post;
use axum::{Extension, Json, Router};
use cortex_core::recall::{self, ask, log as rlog, tokens, RecallAnswer, RecallRequest};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/recall", post(recall_route))
        .route("/api/ask", post(ask_route))
        .route("/api/recall-log/{id}/feedback", post(feedback_route))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn preview(q: &str) -> String {
    q.chars().take(200).collect()
}

/// Run `f` with the engine's environment: the shared encoder, the service's caches, the embedding
/// provider of the settings (if any).
fn with_env<T>(
    s: &State,
    f: impl FnOnce(&rusqlite::Connection, &recall::Env<'_>) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let counter = tokens::Counter(tokens::shared().get()?);
    let r = s.db().reader()?;
    let embedder = cortex_core::embed::provider_from_settings(&r)?;
    let env = recall::Env {
        now_ms: s.now(),
        caches: Some(s.caches()),
        embedder: embedder.as_deref(),
        tokens: &counter,
    };
    f(&r, &env)
}

/// Build what the first recall of a record needs before anyone asks (05 §18.7: the mandatory share's
/// index is held in memory): the encoder and the index of the record the service now shows. Called
/// when the service is up and when the tutorial switches records — the caches were just emptied, and the first read after the
/// switch took ~0.5 s (critic round 2: reads over 300 ms in the Recall Log).
pub(crate) fn warm(s: &State) -> cortex_core::Result<()> {
    with_env(s, |r, env| recall::index::load(r, env).map(|_| ()))
}

/// The person's Ask (05 §19): on the built-in model when spec 22 lets it answer (the gates of
/// [`crate::builtin_api::with_ask_model`]), else the No-AI answer of §19.5. A model that waits
/// (memory, battery, load) leaves its sentence in `refused`, so the column can say why.
pub(crate) fn ask_with(
    s: &State,
    req: &ask::AskRequest,
    load: &dyn Fn() -> crate::builtin_api::Load,
) -> cortex_core::Result<ask::AskResult> {
    let (res, waiting) = crate::builtin_api::with_ask_model(s, load, |model| {
        with_env(s, |r, env| ask::ask(r, env, req, model))
    });
    let mut res = res?;
    if res.answer.refused.is_none() {
        res.answer.refused = waiting;
    }
    Ok(res)
}

/// Write the log after the answer went out; failures are logged, never shown.
fn log_later(s: Arc<State>, req: RecallRequest, a: RecallAnswer) {
    tokio::task::spawn_blocking(move || {
        let w = s.db().writer();
        if let Err(e) = rlog::write(&w, &req, &a, s.now()) {
            tracing::warn!(event = "recall.log_failed", error = %e);
        }
        drop(w);
        let items: Vec<Value> = a
            .items
            .iter()
            .take(50)
            .map(|i| json!({"type": i.object_type, "id": i.object_id, "section": i.section}))
            .collect();
        s.emit(
            "recall.finished",
            json!({"recall_id": a.recall_id, "items": items, "latency_ms": a.latency_ms}),
        );
    });
}

/// An agent or a script asked through the socket (spec 23 §2): the same door as its MCP `tool`
/// (approval, space rights, the catalog's locality, Recall Log, rate limits), whatever client,
/// destination or spaces the body names.
async fn as_agent(
    s: Arc<State>,
    caller: crate::caller::Caller,
    tool: &'static str,
    args: Value,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    let s2 = s.clone();
    let profile = tokio::task::spawn_blocking(move || {
        crate::mcp_host::profile_of(&s2.db().writer(), &caller, s2.now())
    })
    .await;
    let client = match profile {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return e.into_response(),
        Err(_) => return ApiError::new("INTERNAL", "worker stopped").into_response(),
    };
    match crate::mcp_host::server(&s)
        .call_gated(&client, "cli", tool, &args)
        .await
    {
        Err(e) => ApiError::new("INVALID_ARGUMENT", e.message).into_response(),
        Ok(mut v) => {
            let status = if v["isError"] == true {
                ApiError::status_of(
                    v.pointer("/structuredContent/error/code")
                        .and_then(Value::as_str)
                        .unwrap_or("INTERNAL"),
                )
            } else {
                axum::http::StatusCode::OK
            };
            (status, Json(v["structuredContent"].take())).into_response()
        }
    }
}

fn agent_caller(c: Option<&Extension<crate::caller::Caller>>) -> Option<crate::caller::Caller> {
    c.map(|Extension(c)| c.clone()).filter(|c| !c.is_person())
}

async fn recall_route(
    AxState(s): St,
    caller: Option<Extension<crate::caller::Caller>>,
    Json(req): Json<RecallRequest>,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    if let Some(c) = agent_caller(caller.as_ref()) {
        let format = if req.format == recall::OutputFormat::Json {
            "json"
        } else {
            "text"
        };
        let mut args = json!({"query": req.query, "files": req.files, "budget_tokens": req.budget_tokens.clamp(300, 16_000), "format": format});
        if let Some(p) = &req.project_hint {
            args["project"] = json!(p);
        }
        if let Some(i) = &req.include {
            args["include"] = json!(i);
        }
        return as_agent(s, c, "recall", args).await;
    }
    s.emit(
        "recall.started",
        json!({"query": preview(&req.query), "client": req.client}),
    );
    let s2 = s.clone();
    let r = blocking(move || {
        let a = with_env(&s2, |r, env| recall::recall(r, env, &req))?;
        Ok((a, req))
    })
    .await;
    match r {
        Ok((answer, req)) => {
            let out = recall::to_json(&answer);
            log_later(s, req, answer);
            Json(out).into_response()
        }
        Err(e) => e.into_response(),
    }
}

async fn ask_route(
    AxState(s): St,
    caller: Option<Extension<crate::caller::Caller>>,
    Json(req): Json<ask::AskRequest>,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    if let Some(c) = agent_caller(caller.as_ref()) {
        let args = json!({"question": req.question, "max_sources": req.max_sources, "world_knowledge": req.world_knowledge});
        return as_agent(s, c, "ask", args).await;
    }
    s.emit(
        "recall.started",
        json!({"query": preview(&req.question), "client": req.client}),
    );
    let s2 = s.clone();
    match blocking(move || ask_with(&s2, &req, &crate::builtin_api::load_now)).await {
        Ok(res) => {
            let out = serde_json::to_value(&res.answer).unwrap_or(Value::Null);
            log_later(s, res.request, res.recall);
            Json(out).into_response()
        }
        Err(e) => e.into_response(),
    }
}

#[derive(Deserialize)]
struct FeedbackBody {
    helpful: bool,
    #[serde(default)]
    items: Vec<rlog::ItemFeedback>,
    #[serde(default)]
    violated: Vec<String>,
}

async fn feedback_route(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<FeedbackBody>,
) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let r = tokio::task::spawn_blocking(move || {
        let w = s2.db().writer();
        rlog::feedback(&w, &id, b.helpful, &b.items, &b.violated, None, s2.now())
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
    .map_err(|e| match &e {
        cortex_core::Error::Invalid(m) if m.starts_with("conflict") => {
            ApiError::new("CONFLICT", m.clone())
        }
        _ => ApiError::from(e),
    })?;
    Ok(Json(serde_json::to_value(r).unwrap_or(Value::Null)))
}
