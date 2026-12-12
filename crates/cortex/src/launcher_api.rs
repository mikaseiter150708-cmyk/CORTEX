//! REST routes of the global launcher `⌥Space` (02 §9; D-079). The person's routes; like every
//! route they answer `423 CORTEX_LOCKED` before the sign-in (spec 21), so the launcher shows
//! nothing of the record until then.
//!
//! * `GET /api/launcher?q=` — the mode of the input and, for a search or `>` command, the lines
//!   (notes, entries, people and things, folders, commands; ≤ 150 ms)
//! * `POST /api/launcher/ask` `{question}` — a short answer (≤ 3 sentences) from the record with
//!   its sources; `⌘Enter` opens the full answer in the main window
//!
//! The other actions use the routes that already do them: `+` is `POST /api/add`, `save <url>` is
//! `POST /api/reader/save`, `> seal now` is `POST /api/seal`, a plugin command is
//! `POST /api/plugins/{id}/commands/{cmd}`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Extension, Query, State as AxState};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::recall::ask;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/launcher", get(results))
        .route("/api/launcher/ask", post(ask_short))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Q {
    q: String,
}

/// The launcher is the person's: an agent or a script reads the record through its own doors
/// (MCP `search`/`ask`, with approval and space rights), never through these routes.
fn person_only(c: Option<&Extension<crate::caller::Caller>>) -> ApiResult<()> {
    match c {
        Some(Extension(c)) if !c.is_person() => Err(ApiError::new(
            "AGENT_NOT_APPROVED",
            "the launcher is yours alone; agents use the MCP tools search and ask",
        )),
        _ => Ok(()),
    }
}

async fn results(
    AxState(s): St,
    caller: Option<Extension<crate::caller::Caller>>,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    person_only(caller.as_ref())?;
    let v = blocking(move || {
        // commands of plugins that already run; starting plugins never holds up a key press
        let cmds = crate::plugins_api::running_commands(&s);
        cortex_core::launcher::results(&*s.db().reader()?, &q.q, &cmds)
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct AskBody {
    question: String,
}

/// Ask the corpus for the launcher: the answer cut to three sentences, the sources it cites.
pub(crate) fn short(s: &State, question: &str) -> cortex_core::Result<Value> {
    short_with(s, question, &crate::builtin_api::load_now)
}

/// [`short`] with another view of power and load (tests).
pub(crate) fn short_with(
    s: &State,
    question: &str,
    load: &dyn Fn() -> crate::builtin_api::Load,
) -> cortex_core::Result<Value> {
    let req = ask::AskRequest {
        question: question.to_string(),
        client: "launcher".into(),
        // the window shows the passages to the person: their own words, other people's names
        // included (without it the no-model passages came through as for a cloud model, with
        // `‹person:P3›` in place of a name; agent S, round 3)
        destination: Some(cortex_core::recall::Destination::Ui),
        max_sources: 6,
        channel: "app".into(),
        ..ask::AskRequest::default()
    };
    let res = crate::recall_api::ask_with(s, &req, load)?;
    let a = res.answer;
    let text = cortex_core::launcher::short_answer(&a.answer);
    let cited: Vec<&ask::Citation> = a
        .citations
        .iter()
        .filter(|c| text.contains(&format!("[{}]", c.n)) || a.mode == "extractive")
        .take(3)
        .collect();
    // the answer names only the passages the window shows (critic 8A X4: five named, three shown)
    let shown: Vec<usize> = cited.iter().map(|c| c.n).collect();
    let text = if a.mode == "extractive" && a.found {
        // without a model there is no written answer: say so plainly and why, then the passages
        // (critic 8A G16: "Closest passages" read as if it were an answer)
        no_model_line(a.refused.as_deref())
    } else {
        cortex_core::launcher::cite_only(&text, &shown)
    };
    Ok(json!({
        "answer": text, "found": a.found, "mode": a.mode, "recall_id": a.recall_id,
        "citations": cited.iter().map(|c| json!({"n": c.n, "type": c.kind, "id": c.id, "quote": c.quote,
            "date": c.date, "record_ids": c.record_ids})).collect::<Vec<_>>(),
    }))
}

/// The launcher's line when no model wrote the answer: why not, and that the passages below are the
/// record's own words.
pub(crate) fn no_model_line(waiting: Option<&str>) -> String {
    match waiting.map(str::trim).filter(|w| !w.is_empty()) {
        Some(why) => format!(
            "No written answer this time: {}. These passages from your record come closest:",
            why.trim_end_matches('.')
        ),
        None => "No AI model answers your questions yet, so there is no written answer. These passages from your record come closest:".to_string(),
    }
}

async fn ask_short(
    AxState(s): St,
    caller: Option<Extension<crate::caller::Caller>>,
    Json(b): Json<AskBody>,
) -> ApiResult<Json<Value>> {
    person_only(caller.as_ref())?;
    if b.question.trim().is_empty() {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "ask a question after the ?",
        ));
    }
    let v = blocking(move || short(&s, &b.question)).await?;
    Ok(Json(v))
}
