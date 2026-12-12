//! REST routes of the phase-8 superset items Canvas board (02 §3), Collections & types (02 §4) and
//! the Outliner (02 §5). Thin: every handler opens a reader or the writer and calls
//! `cortex_core::{canvas, collections, outline}`. Behind the lock guard like every record route.
//! What writes the person's record (a text card, a value, a block) is for the person only: the app's
//! own window or an interactive terminal (409 `NEEDS_CONFIRMATION` for any other client). Agents use
//! the MCP tools (`canvas_*`, `collection_query`, `set_field`, `get_block`, `append_block`), where
//! their writes are `author = machine` and their values only suggestions.
//!
//! The list for the front end is `docs/api/superset.md`.

use crate::error::{ApiError, ApiResult};
use crate::p6a_api::person;
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use cortex_core::canvas::{self, fill as cfill, format, By, NewCard};
use cortex_core::collections::{fill, query, types, values, vault as cvault};
use cortex_core::ledger::Ledger;
use cortex_core::outline;
use cortex_core::superset::{ObjectRef, Selection};
use rusqlite::TransactionBehavior;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, merged into the main router inside the lock guard.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        // canvas board
        .route("/api/canvas", get(canvas_list).post(canvas_new))
        .route("/api/canvas/{id}", get(canvas_open).patch(canvas_rename))
        .route("/api/canvas/{id}/hash", get(canvas_hash))
        .route("/api/canvas/{id}/layout", put(canvas_layout))
        .route(
            "/api/canvas/{id}/cards",
            post(canvas_add).delete(canvas_remove),
        )
        .route("/api/canvas/{id}/cards/{key}", put(canvas_edit))
        .route("/api/canvas/{id}/groups", post(canvas_group))
        .route("/api/canvas/{id}/arrows", post(arrow_add))
        .route(
            "/api/canvas/{id}/arrows/{edge}",
            axum::routing::patch(arrow_rel).delete(arrow_remove),
        )
        .route("/api/canvas/{id}/arrange", post(canvas_arrange))
        .route("/api/canvas/{id}/fill", post(fill_preview))
        .route("/api/canvas/{id}/fill/{fid}/keep", post(fill_keep))
        .route("/api/canvas/{id}/fill/{fid}/discard", post(fill_discard))
        .route("/api/canvas/{id}/fill/{fid}/undo", post(fill_undo))
        .route("/api/canvas/{id}/export", get(canvas_export))
        // types, values, collections
        .route("/api/types", get(types_list).post(type_new))
        .route(
            "/api/types/{key}",
            get(type_one).patch(type_patch).delete(type_delete),
        )
        .route("/api/types/{key}/fields", post(field_new))
        .route(
            "/api/types/{key}/fields/{field}",
            axum::routing::patch(field_patch).delete(field_delete),
        )
        .route("/api/entities", post(entity_new))
        .route(
            "/api/entities/{id}/fields/{field}",
            put(value_set).get(value_history),
        )
        .route("/api/values/{vid}/accept", post(value_accept))
        .route("/api/values/{vid}/reject", post(value_reject))
        .route("/api/collections", get(saved_list).post(saved_new))
        .route("/api/collections/query", post(collection_query))
        .route("/api/collections/export", post(collection_export))
        .route("/api/collections/fill", post(collection_fill))
        .route("/api/collections/vault", post(collection_vault))
        .route(
            "/api/collections/{cid}",
            get(saved_one).patch(saved_patch).delete(saved_delete),
        )
        // outliner
        .route("/api/outline/{note}", get(outline_get))
        .route("/api/outline/{note}/mode", post(outline_mode))
        .route("/api/outline/{note}/blocks", post(block_new))
        .route("/api/blocks/search", get(block_search))
        .route(
            "/api/blocks/{bid}",
            get(block_get).put(block_commit).delete(block_delete),
        )
        .route("/api/blocks/{bid}/move", post(block_move))
        .route("/api/blocks/{bid}/collapse", post(block_collapse))
}

async fn run<T: Send + 'static>(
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

/// The vault: the chosen one, else `<home>/vault` (created for boards, which are files).
fn vault(s: &State, conn: &rusqlite::Connection) -> cortex_core::Result<std::path::PathBuf> {
    Ok(cortex_core::notes::vault::configured(conn)?
        .unwrap_or_else(|| s.home().root().join("vault")))
}

fn today(s: &State) -> jiff::civil::Date {
    jiff::Timestamp::from_millisecond(s.now())
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
        .unwrap_or_else(|_| jiff::civil::Date::constant(2026, 1, 1))
}

// ---------------------------------------------------------------- canvas board

async fn canvas_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || canvas::list(&*s.db().reader()?)).await?;
    Ok(Json(json!({"boards": to_json(&v)?})))
}

#[derive(Deserialize)]
struct NewBoard {
    name: String,
}

async fn canvas_new(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<NewBoard>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::create(&w, &v, &b.name, "user", s.now())
    })
    .await?;
    Ok(Json(json!({"board": to_json(&v)?})))
}

async fn canvas_open(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::open(&w, &v, &id, s.now())
    })
    .await?;
    Ok(Json(json!({"board": to_json(&v)?})))
}

async fn canvas_hash(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        let v = vault(&s, &r)?;
        canvas::file_hash(&r, &v, &id)
    })
    .await?;
    Ok(Json(json!({"hash": v})))
}

async fn canvas_rename(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<NewBoard>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || canvas::rename(&s.db().writer(), &id, &b.name, s.now())).await?;
    Ok(Json(json!({"board": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Layout {
    doc: Value,
    base: String,
}

/// `PUT /api/canvas/{id}/layout {doc, base}`: the board after a move (layout only, no ledger).
async fn canvas_layout(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Layout>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let doc: format::Doc = serde_json::from_value(b.doc)
        .map_err(|e| ApiError::new("INVALID_ARGUMENT", format!("not a board: {e}")))?;
    let v = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::save_layout(&w, &v, &id, &doc, &b.base, s.now())
    })
    .await?;
    Ok(Json(to_json(&v)?))
}

#[derive(Deserialize)]
struct AddCards {
    #[serde(default)]
    refs: Vec<ObjectRef>,
    text: Option<String>,
    url: Option<String>,
    file: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    group: Option<String>,
}

async fn canvas_add(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<AddCards>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let mut cards: Vec<NewCard> = b.refs.into_iter().map(NewCard::Object).collect();
    if let Some(t) = b.text {
        cards.push(NewCard::Text(t));
    }
    if let Some(u) = b.url {
        cards.push(NewCard::Link(u));
    }
    if let Some(f) = b.file {
        cards.push(NewCard::File(f));
    }
    if cards.is_empty() || cards.len() > 500 {
        return Err(ApiError::new("INVALID_ARGUMENT", "add 1 to 500 cards"));
    }
    let at = b.x.zip(b.y);
    let keys = run(move || {
        let mut w = s.db().writer();
        let v = vault(&s, &w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let k = canvas::add_cards(&tx, &l, &v, &id, &cards, at, b.group.as_deref(), By::Person)?;
        tx.commit()?;
        Ok(k)
    })
    .await?;
    Ok(Json(json!({"cards": keys})))
}

#[derive(Deserialize)]
struct Keys {
    keys: Vec<String>,
    #[serde(default)]
    label: String,
}

async fn canvas_remove(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Keys>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let n = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::remove_cards(&w, &v, &id, &b.keys, s.now())
    })
    .await?;
    Ok(Json(json!({"removed": n})))
}

async fn canvas_group(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Keys>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let g = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::group(&w, &v, &id, &b.keys, &b.label, s.now())
    })
    .await?;
    Ok(Json(json!({"group": g})))
}

#[derive(Deserialize)]
struct EditCard {
    text: String,
}

async fn canvas_edit(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, key)): Path<(String, String)>,
    Json(b): Json<EditCard>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let out = run(move || {
        let mut w = s.db().writer();
        let v = vault(&s, &w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let out = canvas::edit_card(&tx, &l, &v, &id, &key, &b.text)?;
        tx.commit()?;
        Ok(out)
    })
    .await?;
    if out["result"] == "conflict" {
        return Err(ApiError::new("CONFLICT", "This note changed outside cortex.").details(out));
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
struct NewArrow {
    from: String,
    to: String,
    from_side: Option<String>,
    to_side: Option<String>,
}

async fn arrow_add(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<NewArrow>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let a = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::add_arrow(
            &w,
            &v,
            &id,
            &b.from,
            &b.to,
            b.from_side.as_deref(),
            b.to_side.as_deref(),
            By::Person,
            s.now(),
        )
    })
    .await?;
    Ok(Json(
        json!({"arrow": to_json(&a)?, "toast": if a.link_id.is_some() { "Linked" } else { "" }}),
    ))
}

#[derive(Deserialize)]
struct Rel {
    rel: String,
}

async fn arrow_rel(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, edge)): Path<(String, String)>,
    Json(b): Json<Rel>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let a = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::set_rel(&w, &v, &id, &edge, &b.rel, s.now())
    })
    .await?;
    Ok(Json(json!({"arrow": to_json(&a)?})))
}

#[derive(Deserialize)]
struct Everywhere {
    #[serde(default)]
    everywhere: bool,
}

/// `DELETE /api/canvas/{id}/arrows/{edge}?everywhere=true`: `Remove link everywhere`; without it
/// `Remove arrow only`.
async fn arrow_remove(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, edge)): Path<(String, String)>,
    Query(q): Query<Everywhere>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let n = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::remove_arrow(&w, &v, &id, &edge, q.everywhere, s.now())
    })
    .await?;
    Ok(Json(json!({"removed": n})))
}

#[derive(Deserialize)]
struct Arrange {
    by: String,
}

async fn canvas_arrange(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Arrange>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let d = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        canvas::arrange(&w, &v, &id, &b.by, s.now())
    })
    .await?;
    Ok(Json(json!({"doc": d})))
}

#[derive(Deserialize)]
struct FillAsk {
    question: String,
    selection: Option<Selection>,
}

/// `POST /api/canvas/{id}/fill {question, selection?}`: the preview (ghost cards), nothing drawn.
async fn fill_preview(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<FillAsk>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let p = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        // the person's model names the phases when it may answer (D-081: the gates of Ask)
        let (p, waiting) =
            crate::builtin_api::with_ask_model_on(&s, &w, &crate::builtin_api::load_now, |model| {
                cfill::preview_with(
                    &w,
                    &v,
                    &id,
                    &b.question,
                    b.selection,
                    "user",
                    s.now(),
                    model,
                    None,
                )
            });
        let mut p = p?;
        if let Some(why) = waiting {
            cfill::waited(&w, &mut p, &why)?;
        }
        Ok(p)
    })
    .await?;
    Ok(Json(json!({"proposal": to_json(&p)?})))
}

#[derive(Deserialize)]
struct KeepBody {
    keys: Option<Vec<String>>,
}

async fn fill_keep(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, fid)): Path<(String, String)>,
    Json(b): Json<KeepBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        cfill::keep(&w, &v, &id, &fid, b.keys.as_deref(), s.now())
    })
    .await?;
    Ok(Json(v))
}

async fn fill_discard(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, fid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    run(move || cfill::discard(&s.db().writer(), &id, &fid, s.now())).await?;
    Ok(Json(json!({"discarded": true})))
}

async fn fill_undo(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, fid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let n = run(move || {
        let w = s.db().writer();
        let v = vault(&s, &w)?;
        cfill::undo(&w, &v, &id, &fid, s.now())
    })
    .await?;
    Ok(Json(json!({"removed": n})))
}

async fn canvas_export(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let (file, text) = run(move || {
        let r = s.db().reader()?;
        let v = vault(&s, &r)?;
        canvas::export(&r, &v, &id)
    })
    .await?;
    Ok(Json(json!({"file": file, "text": text})))
}

// ---------------------------------------------------------------- types

async fn types_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || types::list(&*s.db().reader()?)).await?;
    Ok(Json(json!({"types": to_json(&v)?})))
}

async fn type_one(AxState(s): St, Path(key): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || types::get(&*s.db().reader()?, &key)).await?;
    Ok(Json(json!({"type": to_json(&v)?})))
}

async fn type_new(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<types::NewType>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || types::create(&s.db().writer(), &b, s.now())).await?;
    Ok(Json(json!({"type": to_json(&v)?})))
}

async fn type_patch(
    AxState(s): St,
    headers: HeaderMap,
    Path(key): Path<String>,
    Json(b): Json<types::TypePatch>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || types::update(&s.db().writer(), &key, &b)).await?;
    Ok(Json(json!({"type": to_json(&v)?})))
}

async fn type_delete(
    AxState(s): St,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    run(move || types::remove(&s.db().writer(), &key)).await?;
    Ok(Json(json!({"removed": true})))
}

async fn field_new(
    AxState(s): St,
    headers: HeaderMap,
    Path(key): Path<String>,
    Json(b): Json<types::NewField>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || types::add_field(&s.db().writer(), &key, &b)).await?;
    Ok(Json(json!({"field": to_json(&v)?})))
}

async fn field_patch(
    AxState(s): St,
    headers: HeaderMap,
    Path((key, field)): Path<(String, String)>,
    Json(b): Json<types::FieldPatch>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || types::update_field(&s.db().writer(), &key, &field, &b)).await?;
    Ok(Json(json!({"field": to_json(&v)?})))
}

async fn field_delete(
    AxState(s): St,
    headers: HeaderMap,
    Path((key, field)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    run(move || types::remove_field(&s.db().writer(), &key, &field)).await?;
    Ok(Json(json!({"removed": true})))
}

// ---------------------------------------------------------------- values

#[derive(Deserialize)]
struct NewEntity {
    #[serde(rename = "type")]
    kind: String,
    name: String,
}

async fn entity_new(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<NewEntity>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let v = values::create_entity(&tx, &l, &b.kind, &b.name, values::Who::Person)?;
        tx.commit()?;
        Ok(v)
    })
    .await?;
    Ok(Json(json!({"entity": v})))
}

#[derive(Deserialize)]
struct SetValue {
    value: Value,
    /// World time the value holds from (`YYYY-MM-DD` or RFC 3339).
    valid_from: Option<String>,
}

fn ms_of(t: &str) -> ApiResult<i64> {
    if let Ok(ts) = t.parse::<jiff::Timestamp>() {
        return Ok(ts.as_millisecond());
    }
    t.parse::<jiff::civil::Date>()
        .ok()
        .and_then(|d| d.to_zoned_datetime(jiff::tz::TimeZone::system()).ok())
        .map(|z| z.timestamp().as_millisecond())
        .ok_or_else(|| ApiError::new("INVALID_ARGUMENT", format!("not a date: {t}")))
}

/// `PUT /api/entities/{id}/fields/{field} {value, valid_from?}`: the person's value (sealed); a
/// Board card moved to another column comes here. `null` clears it.
async fn value_set(
    AxState(s): St,
    headers: HeaderMap,
    Path((id, field)): Path<(String, String)>,
    Json(b): Json<SetValue>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let from = b.valid_from.as_deref().map(ms_of).transpose()?;
    let v = run(move || {
        let mut w = s.db().writer();
        let dir = vault(&s, &w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let r = values::set(&tx, &l, &id, &field, &b.value, from, values::Who::Person)?;
        tx.commit()?;
        if r.changed && cortex_core::notes::vault::configured(&w)?.is_some() && dir.is_dir() {
            cvault::write(&w, &dir, &id)?;
        }
        Ok(r)
    })
    .await?;
    Ok(Json(to_json(&v)?))
}

async fn value_history(
    AxState(s): St,
    Path((id, field)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let v = run(move || values::history(&*s.db().reader()?, &id, &field)).await?;
    Ok(Json(json!({"history": to_json(&v)?})))
}

async fn value_accept(
    AxState(s): St,
    headers: HeaderMap,
    Path(vid): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let r = values::accept(&tx, &l, &vid)?;
        tx.commit()?;
        Ok(r)
    })
    .await?;
    Ok(Json(to_json(&v)?))
}

async fn value_reject(
    AxState(s): St,
    headers: HeaderMap,
    Path(vid): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    run(move || values::reject(&s.db().writer(), &vid, s.now())).await?;
    Ok(Json(json!({"rejected": true})))
}

// ---------------------------------------------------------------- collections

async fn collection_query(AxState(s): St, Json(q): Json<query::Query>) -> ApiResult<Json<Value>> {
    let day = today(&s);
    let v = run(move || query::run(&*s.db().reader()?, &q, day)).await?;
    Ok(Json(to_json(&v)?))
}

#[derive(Deserialize)]
struct ExportBody {
    #[serde(flatten)]
    query: query::Query,
    format: String,
}

async fn collection_export(AxState(s): St, Json(b): Json<ExportBody>) -> ApiResult<Json<Value>> {
    let day = today(&s);
    let text = run(move || {
        let mut q = b.query;
        q.limit = Some(100_000);
        let a = query::run(&*s.db().reader()?, &q, day)?;
        query::export(&a, &b.format)
    })
    .await?;
    Ok(Json(json!({"text": text})))
}

#[derive(Deserialize)]
struct FillBody {
    #[serde(rename = "type")]
    kind: String,
    scope: Option<Vec<String>>,
}

/// `POST /api/collections/fill {type, scope?}`: the job `fill_fields` (rules, no model).
async fn collection_fill(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<FillBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let r = run(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let r = fill::fill_fields(&tx, &b.kind, b.scope.as_deref(), s.now())?;
        tx.commit()?;
        Ok(r)
    })
    .await?;
    Ok(Json(to_json(&r)?))
}

#[derive(Deserialize)]
struct VaultBody {
    #[serde(rename = "type")]
    kind: Option<String>,
}

/// `POST /api/collections/vault {type?}`: write the typed entities as notes with frontmatter
/// (02 §4.6), then read back what was changed outside.
async fn collection_vault(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<VaultBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let (dir, ids) = {
            let w = s.db().writer();
            let dir = vault(&s, &w)?;
            let mut st = w.prepare(
                "SELECT e.id FROM entities e JOIN entity_types t ON t.key = e.type \
                  WHERE e.status = 'active' AND (?1 IS NULL OR e.type = ?1) \
                    AND EXISTS (SELECT 1 FROM entity_field_values v WHERE v.entity_id = e.id)",
            )?;
            let key = match &b.kind {
                Some(k) => Some(types::get(&w, k)?.key),
                None => None,
            };
            let ids: Vec<String> = st
                .query_map([key], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            (dir, ids)
        };
        let back = cvault::sync_back(s.db(), s.clock(), &dir)?;
        let w = s.db().writer();
        std::fs::create_dir_all(&dir)?;
        let mut written = 0;
        for id in &ids {
            cvault::write(&w, &dir, id)?;
            written += 1;
        }
        Ok(json!({"written": written, "read_back": back}))
    })
    .await?;
    Ok(Json(v))
}

async fn saved_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || query::list_saved(&*s.db().reader()?)).await?;
    Ok(Json(json!({"collections": to_json(&v)?})))
}

async fn saved_one(AxState(s): St, Path(cid): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || query::get_saved(&*s.db().reader()?, &cid)).await?;
    Ok(Json(json!({"collection": to_json(&v)?})))
}

#[derive(Deserialize)]
struct SavedBody {
    name: Option<String>,
    query: Option<query::Query>,
    view: Option<String>,
    view_config: Option<Value>,
}

async fn saved_new(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<SavedBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        query::save(
            &s.db().writer(),
            b.name.as_deref().unwrap_or(""),
            &b.query.unwrap_or_default(),
            b.view.as_deref().unwrap_or("table"),
            &b.view_config.unwrap_or_else(|| json!({})),
            s.now(),
        )
    })
    .await?;
    Ok(Json(json!({"collection": to_json(&v)?})))
}

async fn saved_patch(
    AxState(s): St,
    headers: HeaderMap,
    Path(cid): Path<String>,
    Json(b): Json<SavedBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        query::update_saved(
            &s.db().writer(),
            &cid,
            b.name.as_deref(),
            b.query.as_ref(),
            b.view.as_deref(),
            b.view_config.as_ref(),
            s.now(),
        )
    })
    .await?;
    Ok(Json(json!({"collection": to_json(&v)?})))
}

async fn saved_delete(
    AxState(s): St,
    headers: HeaderMap,
    Path(cid): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    run(move || query::delete_saved(&s.db().writer(), &cid)).await?;
    Ok(Json(json!({"removed": true})))
}

// ---------------------------------------------------------------- outliner

async fn outline_get(AxState(s): St, Path(note): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || outline::load(&*s.db().reader()?, &note)).await?;
    Ok(Json(json!({"outline": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Mode {
    mode: String,
}

/// `POST /api/outline/{note}/mode {mode}`: `⌘⇧O`, document ↔ outline.
async fn outline_mode(
    AxState(s): St,
    headers: HeaderMap,
    Path(note): Path<String>,
    Json(b): Json<Mode>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let dir = vault(&s, &w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let o = outline::set_mode(
            &tx,
            dir.is_dir().then_some(dir.as_path()),
            &note,
            &b.mode,
            s.now(),
        )?;
        tx.commit()?;
        Ok(o)
    })
    .await?;
    Ok(Json(json!({"outline": to_json(&v)?})))
}

#[derive(Deserialize)]
struct NewBlock {
    parent_id: Option<String>,
    after: Option<String>,
    text: Option<String>,
}

/// `POST /api/outline/{note}/blocks {parent_id?, after?, text?}`: `Enter`, a new block (sealed at
/// once when it comes with words).
async fn block_new(
    AxState(s): St,
    headers: HeaderMap,
    Path(note): Path<String>,
    Json(b): Json<NewBlock>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let dir = vault(&s, &w)?;
        let dir = dir.is_dir().then_some(dir);
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let text = b.text.filter(|t| !t.trim().is_empty());
        let (blk, committed) = match (text, &b.after) {
            // `cortex block append`: at the end (the note turns into an outline if it is not one)
            (Some(t), None) => {
                let c = outline::append(
                    &tx,
                    &l,
                    dir.as_deref(),
                    &note,
                    &t,
                    b.parent_id.as_deref(),
                    outline::Who::Person,
                )?;
                (json!({"id": c.block_id}), Some(c))
            }
            (t, _) => {
                let blk = outline::insert(
                    &tx,
                    &note,
                    b.parent_id.as_deref(),
                    b.after.as_deref(),
                    s.now(),
                )?;
                let c = match t {
                    Some(t) => Some(outline::commit(
                        &tx,
                        &l,
                        dir.as_deref(),
                        &blk.id,
                        &t,
                        outline::Who::Person,
                    )?),
                    None => None,
                };
                (serde_json::to_value(&blk)?, c)
            }
        };
        tx.commit()?;
        Ok(json!({"block": blk, "committed": committed}))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Commit {
    text: String,
}

/// `PUT /api/blocks/{id} {text}`: write a block (after 2 s idle, on blur, on close): one sealed
/// entry, or none when the words did not change.
async fn block_commit(
    AxState(s): St,
    headers: HeaderMap,
    Path(bid): Path<String>,
    Json(b): Json<Commit>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let dir = vault(&s, &w)?;
        let dir = dir.is_dir().then_some(dir);
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let c = outline::commit(&tx, &l, dir.as_deref(), &bid, &b.text, outline::Who::Person)?;
        tx.commit()?;
        Ok(c)
    })
    .await?;
    Ok(Json(to_json(&v)?))
}

#[derive(Deserialize)]
struct Version {
    version: Option<i64>,
}

async fn block_get(
    AxState(s): St,
    Path(bid): Path<String>,
    Query(q): Query<Version>,
) -> ApiResult<Json<Value>> {
    let v = run(move || outline::get_block(&*s.db().reader()?, &bid, q.version)).await?;
    Ok(Json(json!({"block": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}

async fn block_search(AxState(s): St, Query(q): Query<Search>) -> ApiResult<Json<Value>> {
    let v = run(move || outline::search(&*s.db().reader()?, &q.q, q.limit.unwrap_or(10))).await?;
    Ok(Json(json!({"blocks": v})))
}

#[derive(Deserialize)]
struct Move {
    /// `indent`, `outdent`, `up`, `down` or `to` (with `parent_id` and `index`).
    op: String,
    parent_id: Option<String>,
    index: Option<usize>,
}

async fn block_move(
    AxState(s): St,
    headers: HeaderMap,
    Path(bid): Path<String>,
    Json(b): Json<Move>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let dir = vault(&s, &w)?;
        let dir = dir.is_dir().then_some(dir);
        let d = dir.as_deref();
        let now = s.now();
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let o = match b.op.as_str() {
            "indent" => outline::indent(&tx, d, &bid, now)?,
            "outdent" => outline::outdent(&tx, d, &bid, now)?,
            "up" => outline::shift(&tx, d, &bid, true, now)?,
            "down" => outline::shift(&tx, d, &bid, false, now)?,
            "to" => outline::move_to(
                &tx,
                d,
                &bid,
                b.parent_id.as_deref(),
                b.index.unwrap_or(0),
                now,
            )?,
            other => {
                return Err(cortex_core::Error::Invalid(format!(
                    "move is indent, outdent, up, down or to, not {other}"
                )))
            }
        };
        tx.commit()?;
        Ok(o)
    })
    .await?;
    Ok(Json(json!({"outline": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Collapse {
    collapsed: bool,
}

async fn block_collapse(
    AxState(s): St,
    headers: HeaderMap,
    Path(bid): Path<String>,
    Json(b): Json<Collapse>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    run(move || outline::collapse(&s.db().writer(), &bid, b.collapsed)).await?;
    Ok(Json(json!({"collapsed": b.collapsed})))
}

async fn block_delete(
    AxState(s): St,
    headers: HeaderMap,
    Path(bid): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let dir = vault(&s, &w)?;
        let dir = dir.is_dir().then_some(dir);
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let o = outline::remove(&tx, dir.as_deref(), &bid, s.now())?;
        tx.commit()?;
        Ok(o)
    })
    .await?;
    Ok(Json(json!({"outline": to_json(&v)?})))
}
