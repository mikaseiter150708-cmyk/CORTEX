//! REST routes of the Reader and the Daily Review (02 §8, phase 8). The person's routes: a page is
//! loaded only when the person clicks Save in the app (02 §0.3); an agent can save a page only
//! through the MCP tool `reader_save`, and only when the person allowed it (`reader.agent_fetch`).
//!
//! * `GET /api/reader` — the library
//! * `POST /api/reader/save` `{url}` | `{html, url?}` | `{text, title?}` | `{path}` — save
//! * `GET /api/reader/{id}` — the article with paragraphs and highlights
//! * `POST /api/reader/{id}/progress` `{progress, position}` — reading position (no ledger entry)
//! * `POST /api/reader/{id}/highlights` `{paragraph, start, end}` — a highlight
//! * `POST /api/reader/highlights/{hl}/note` `{text}` — a margin note
//! * `GET /api/reader/highlights?q=&since=` — highlights
//! * `GET /api/reader/connected/{rec}` — CONNECTED for a paragraph
//! * `GET /api/reader/review`, `POST /api/reader/review/{hl}` `{action}` — the Daily Review
//!
//! The list for the front end is `docs/api/reader.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::ledger::Ledger;
use cortex_core::reader::{self, review};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/reader", get(list))
        .route("/api/reader/save", post(save))
        .route("/api/reader/highlights", get(highlights))
        .route("/api/reader/highlights/{hl}/note", post(note))
        .route("/api/reader/connected/{rec}", get(connected))
        .route("/api/reader/review", get(session))
        .route("/api/reader/review/{hl}", post(act))
        .route("/api/reader/{id}", get(article))
        .route("/api/reader/{id}/progress", post(progress))
        .route("/api/reader/{id}/highlights", post(highlight))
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

/// Run `f` in one write transaction with the ledger.
fn write<T>(
    s: &State,
    f: impl FnOnce(&rusqlite::Connection, &Ledger<'_>) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let l = Ledger::load(&tx, s.clock())?;
    let v = f(&tx, &l)?;
    drop(l);
    tx.commit()?;
    Ok(v)
}

async fn list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || reader::list(&*s.db().reader()?, 500)).await?;
    Ok(Json(json!({"items": to_json(&v)?})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Save {
    url: Option<String>,
    html: Option<String>,
    text: Option<String>,
    title: Option<String>,
    path: Option<String>,
}

async fn save(AxState(s): St, Json(b): Json<Save>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        if let Some(html) = b.html {
            return write(&s, |c, l| {
                reader::save_html(c, l, &html, b.url.as_deref(), s.now())
            });
        }
        if let Some(url) = b.url {
            // known address: nothing is loaded again
            let known = {
                let r = s.db().reader()?;
                reader::list(&r, 1_000)?.into_iter().find(|i| {
                    i.url.as_deref() == Some(&cortex_core::ingest::web::normalize_url(&url))
                })
            };
            if let Some(i) = known {
                return Ok(i);
            }
            // load outside the writer: the page may take seconds
            let (html, final_url) = crate::research_api::fetcher()?.fetch(&url)?;
            return write(&s, |c, l| {
                reader::save_html(c, l, &html, Some(&final_url), s.now())
            });
        }
        if let Some(text) = b.text {
            return write(&s, |c, l| {
                reader::save_text(c, l, b.title.as_deref().unwrap_or(""), &text, s.now())
            });
        }
        if let Some(p) = b.path {
            return write(&s, |c, l| {
                reader::save_file(c, l, std::path::Path::new(&p), s.now())
            });
        }
        Err(cortex_core::Error::Invalid(
            "give an address, HTML, text or a file".into(),
        ))
    })
    .await?;
    Ok(Json(json!({"item": to_json(&v)?})))
}

async fn article(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || reader::article(&*s.db().reader()?, &id)).await?;
    Ok(Json(json!({"article": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Progress {
    progress: f64,
    position: i64,
}

async fn progress(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Progress>,
) -> ApiResult<Json<Value>> {
    blocking(move || reader::set_progress(&s.db().writer(), &id, b.progress, b.position, s.now()))
        .await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct Mark {
    paragraph: String,
    start: usize,
    end: usize,
}

async fn highlight(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Mark>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        write(&s, |c, l| {
            reader::add_highlight(c, l, &id, &b.paragraph, b.start, b.end, s.now())
        })
    })
    .await?;
    Ok(Json(json!({"highlight": to_json(&v)?})))
}

#[derive(Deserialize)]
struct NoteBody {
    text: String,
}

async fn note(
    AxState(s): St,
    Path(hl): Path<String>,
    Json(b): Json<NoteBody>,
) -> ApiResult<Json<Value>> {
    let v =
        blocking(move || write(&s, |c, l| reader::add_note(c, l, &hl, &b.text, s.now()))).await?;
    Ok(Json(json!({"highlight": to_json(&v)?})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct HlQuery {
    q: Option<String>,
    since: Option<i64>,
    limit: Option<usize>,
}

async fn highlights(AxState(s): St, Query(q): Query<HlQuery>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        reader::highlights(
            &*s.db().reader()?,
            q.q.as_deref().filter(|x| !x.trim().is_empty()),
            q.since,
            q.limit.unwrap_or(200),
        )
    })
    .await?;
    Ok(Json(json!({"highlights": to_json(&v)?})))
}

async fn connected(AxState(s): St, Path(rec): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || reader::connected_to(&*s.db().reader()?, &rec)).await?;
    Ok(Json(json!({"connected": to_json(&v)?})))
}

async fn session(AxState(s): St) -> ApiResult<Json<Value>> {
    // the first look of a day keeps the day's draw: a write
    let v = blocking(move || {
        let w = s.db().writer();
        let z = cortex_core::recall::owner_tz(&w);
        review::session(&w, s.now(), &z)
    })
    .await?;
    Ok(Json(json!({"review": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Act {
    action: String,
}

async fn act(AxState(s): St, Path(hl): Path<String>, Json(b): Json<Act>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let r = review::act(&tx, &hl, &b.action, s.now())?;
        tx.commit()?;
        Ok(r)
    })
    .await?;
    Ok(Json(v))
}
