//! REST routes of Research (02 §7, phase 8). The web part runs only when the person switched the
//! way out on (`research.web`, Touch ID in the app like every way out) and chose a search service
//! (`research.web.provider`); otherwise `Search the web` answers from the record with the line that
//! says why. The person's routes; an agent uses the MCP tool `research`.
//!
//! * `POST /api/research/preview` `{question}` — the queries that would leave and where to
//! * `POST /api/research` `{question, depth?, selection?, web?}` — the run
//! * `GET /api/research`, `GET /api/research/{id}`
//! * `POST /api/research/{id}/note` — save as a note
//! * `POST /api/research/{id}/reader` `{n}` — take web page `n` into the Reader
//!
//! Development builds with `dev-identity` read invented pages from `CORTEX_WEB_FIXTURES` (a folder
//! with `web.json`) instead of a search service, for the demo record; a release build has no such
//! door. The list for the front end is `docs/api/research.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::ledger::Ledger;
use cortex_core::recall::{self, tokens};
use cortex_core::research::web::WebSearch;
use cortex_core::research::{self, Request};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/research", get(list).post(run))
        .route("/api/research/preview", post(preview))
        .route("/api/research/{id}", get(one))
        .route("/api/research/{id}/note", post(note))
        .route("/api/research/{id}/reader", post(to_reader))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn to_json<T: serde::Serialize>(v: &T) -> ApiResult<Value> {
    serde_json::to_value(v).map_err(|e| ApiError::new("INTERNAL", e.to_string()))
}

/// Invented pages for a development service (`CORTEX_WEB_FIXTURES`), never in a release build.
#[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
fn fixtures() -> cortex_core::Result<Option<cortex_core::research::web::FixtureWeb>> {
    match std::env::var_os("CORTEX_WEB_FIXTURES") {
        Some(dir) => Ok(Some(cortex_core::research::web::FixtureWeb::from_dir(
            std::path::Path::new(&dir),
        )?)),
        None => Ok(None),
    }
}

/// The search service the person chose, only while the way out is on.
pub(crate) fn web_provider(
    conn: &rusqlite::Connection,
) -> cortex_core::Result<Option<Box<dyn WebSearch>>> {
    #[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
    if let Some(f) = fixtures()? {
        let on = cortex_core::db::get_setting(conn, research::web::SETTING_ON)?
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        return Ok(on.then(|| Box::new(f) as Box<dyn WebSearch>));
    }
    research::web::from_settings(conn)
}

/// Loads a page for the Reader: the address the person typed (or the invented pages of a
/// development service).
#[allow(
    clippy::unnecessary_wraps,
    reason = "development builds can fail to read the invented pages"
)]
pub(crate) fn fetcher() -> cortex_core::Result<Box<dyn cortex_core::reader::Fetcher + Send>> {
    #[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
    if let Some(f) = fixtures()? {
        return Ok(Box::new(FixtureFetch(f)));
    }
    Ok(Box::new(cortex_core::reader::WebFetcher))
}

#[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
struct FixtureFetch(cortex_core::research::web::FixtureWeb);

#[cfg(any(test, all(debug_assertions, feature = "dev-identity")))]
impl cortex_core::reader::Fetcher for FixtureFetch {
    fn fetch(&self, url: &str) -> cortex_core::Result<(String, String)> {
        self.0.fetch(url, 0).map(|p| (p.html, p.url)).map_err(|e| {
            cortex_core::Error::Invalid(format!("the page could not be loaded: {e:?}"))
        })
    }
}

/// The recall environment of the service.
fn with_env<T>(
    s: &State,
    f: impl FnOnce(&rusqlite::Connection, &recall::Env<'_>) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let counter = tokens::Counter(tokens::shared().get()?);
    let r = s.db().reader()?;
    let env = recall::Env {
        now_ms: s.now(),
        caches: Some(s.caches()),
        embedder: None,
        tokens: &counter,
    };
    f(&r, &env)
}

#[derive(Deserialize)]
struct Q {
    question: String,
}

async fn preview(AxState(s): St, Json(b): Json<Q>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let w = web_provider(&r)?;
        research::preview(&r, &b.question, w.as_deref(), None)
    })
    .await?;
    Ok(Json(json!({"preview": to_json(&v)?})))
}

async fn run(AxState(s): St, Json(mut b): Json<Request>) -> ApiResult<Json<Value>> {
    b.client = None;
    let v = blocking(move || {
        let web = {
            let r = s.db().reader()?;
            web_provider(&r)?
        };
        // the answer is written by the built-in model when spec 22 lets Ask run on it (D-081)
        let (p, _waiting) =
            crate::builtin_api::with_ask_model(&s, &crate::builtin_api::load_now, |model| {
                with_env(&s, |c, env| {
                    research::prepare(c, env, &b, web.as_deref(), model, s.now())
                })
            });
        let p = p?;
        research::keep(&s.db().writer(), p, "human", s.now())
    })
    .await?;
    tracing::info!(
        event = "research.done",
        web = v.answer.web_used,
        sent = v.answer.sent_queries.len()
    );
    Ok(Json(json!({"run": to_json(&v)?})))
}

async fn list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || research::list(&*s.db().reader()?, 100)).await?;
    Ok(Json(json!({"runs": v})))
}

async fn one(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || research::get(&*s.db().reader()?, &id)).await?;
    Ok(Json(json!({"run": to_json(&v)?})))
}

async fn note(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let n = research::save_note(&tx, &l, &id, s.now())?;
        drop(l);
        tx.commit()?;
        Ok(n)
    })
    .await?;
    Ok(Json(json!({"note_id": v})))
}

#[derive(Deserialize)]
struct N {
    n: usize,
}

async fn to_reader(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<N>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let item = research::to_reader(&tx, &l, &id, b.n, s.now())?;
        drop(l);
        tx.commit()?;
        Ok(item)
    })
    .await?;
    Ok(Json(json!({"item_id": v})))
}
