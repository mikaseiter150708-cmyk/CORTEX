//! REST routes of Learn (spec/15 Part A): decks and their options, note types, notes, the study
//! queue (next card, answer, undo, bury/suspend/flag/comment), filtered decks, search, proposals
//! made from the record (accept `A`, reject `X`, edit `E`), statistics and the forgetting map,
//! `.apkg`/`.colpkg`/CSV import, `.apkg` export, the settings, and the AnkiConnect-compatible API
//! (`POST /api/learn/ankiconnect` here, and on its own `127.0.0.1` port when switched on). Every
//! route is a record route behind the lock guard (`423 CORTEX_LOCKED` while locked). Thin: each
//! handler runs `cortex_core::learn` in one reader or one write transaction. The list for the
//! front end is `docs/api/learn.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State as AxState};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use cortex_core::learn::{
    self, ankiconnect, apkg, csv, optimize, search, stats, store, suggest, Env, Rating,
};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// Largest package accepted (an Anki collection with media).
const MAX_PACKAGE: usize = 512 * 1024 * 1024;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/learn/decks", get(decks).post(deck_create))
        .route("/api/learn/decks/{id}", axum::routing::delete(deck_delete))
        .route("/api/learn/decks/{id}/rename", post(deck_rename))
        .route(
            "/api/learn/decks/{id}/options",
            get(options_get).put(options_put),
        )
        .route("/api/learn/decks/{id}/optimize", post(deck_optimize))
        .route("/api/learn/decks/{id}/export", get(deck_export))
        .route("/api/learn/filtered", post(filtered_create))
        .route(
            "/api/learn/note-types",
            get(note_types).post(note_type_create),
        )
        .route("/api/learn/notes", post(note_add))
        .route(
            "/api/learn/notes/{id}",
            put(note_update).delete(note_delete),
        )
        .route("/api/learn/study/{deck}", get(study))
        .route("/api/learn/answer", post(answer))
        .route("/api/learn/undo", post(undo))
        .route("/api/learn/cards/{id}", get(card_get))
        .route("/api/learn/cards/{id}/{action}", post(card_action))
        .route("/api/learn/search", get(search_cards))
        .route("/api/learn/proposals", get(proposals))
        .route("/api/learn/proposals/{id}", put(proposal_edit))
        .route("/api/learn/proposals/{id}/{action}", post(proposal_action))
        .route("/api/learn/make-cards", post(make_cards))
        .route("/api/learn/stats", get(stats_get))
        .route("/api/learn/stability", get(stability))
        .route(
            "/api/learn/import",
            post(import).layer(DefaultBodyLimit::max(MAX_PACKAGE)),
        )
        .route("/api/learn/import/csv", post(import_csv))
        .route("/api/learn/settings", get(settings_get).put(settings_put))
        .route("/api/learn/ankiconnect", post(anki_connect))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn env_of(s: &State, conn: &Connection) -> cortex_core::Result<Env> {
    Env::load(conn, s.now(), &jiff::tz::TimeZone::system())
}

/// Read with a reader.
async fn read<T: Send + 'static>(
    s: Arc<State>,
    f: impl FnOnce(&Connection, &Env) -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    blocking(move || {
        let r = s.db().reader()?;
        let e = env_of(&s, &r)?;
        f(&r, &e)
    })
    .await
}

/// Write in one immediate transaction; emits `learn.changed`.
async fn write<T: Send + 'static>(
    s: Arc<State>,
    f: impl FnOnce(&Connection, &Env) -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    let s2 = s.clone();
    let v = blocking(move || {
        let mut w = s2.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let e = env_of(&s2, &tx)?;
        let v = f(&tx, &e)?;
        tx.commit()?;
        Ok(v)
    })
    .await?;
    s.emit("learn.changed", json!({}));
    Ok(v)
}

fn val<T: serde::Serialize>(v: &T) -> cortex_core::Result<Value> {
    Ok(serde_json::to_value(v)?)
}

// ---------------------------------------------------------------- decks

async fn decks(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = read(s, |c, e| {
        let decks = store::list_decks(c, e)?;
        let proposals: i64 = c.query_row(
            "SELECT count(*) FROM card_notes WHERE accepted_at IS NULL AND rejected_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let due: i64 = decks
            .iter()
            .filter(|d| d.parent_id.is_none() && !d.filtered)
            .map(|d| d.new_count + d.learn_count + d.review_count)
            .sum();
        Ok(json!({"decks": decks, "proposals": proposals, "due": due}))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn deck_create(AxState(s): St, Json(b): Json<Name>) -> ApiResult<Json<Value>> {
    let id = write(s, move |c, e| store::create_deck(c, &b.name, e.now)).await?;
    Ok(Json(json!({"id": id})))
}

async fn deck_rename(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Name>,
) -> ApiResult<Json<Value>> {
    write(s, move |c, _| store::rename_deck(c, &id, &b.name)).await?;
    Ok(Json(json!({"ok": true})))
}

async fn deck_delete(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let n = write(s, move |c, _| store::delete_deck(c, &id)).await?;
    Ok(Json(json!({"notes_deleted": n})))
}

/// `fsrs_params`: optimised at, review count, log loss before and after.
type FitRow = (Option<i64>, i64, Option<f64>, Option<f64>);

async fn options_get(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = read(s, move |c, e| {
        let sch = store::scheduler_for(c, &id)?;
        let row: Option<FitRow> = c
            .query_row(
                "SELECT optimized_at, review_count, metric_before, metric_after FROM fsrs_params WHERE deck_id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .ok();
        let reviews: usize = optimize::histories(c, e, &id)?.iter().map(Vec::len).sum();
        Ok(json!({
            "options": sch.config,
            "algo": sch.algo,
            "retention": sch.retention,
            "params": sch.params.w,
            "filtered": store::filtered_spec(c, &id)?,
            "optimize": {
                "reviews": reviews, "needed": optimize::MIN_REVIEWS,
                "optimized_at": row.as_ref().and_then(|r| r.0),
                "log_loss_before": row.as_ref().and_then(|r| r.2),
                "log_loss_after": row.as_ref().and_then(|r| r.3),
            }
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct OptionsBody {
    options: Option<learn::Config>,
    algo: Option<learn::Algo>,
    retention: Option<f64>,
    params: Option<Vec<f64>>,
}

async fn options_put(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<OptionsBody>,
) -> ApiResult<Json<Value>> {
    write(s, move |c, _| {
        if let Some(o) = &b.options {
            store::set_deck_config(c, &id, o)?;
        }
        if b.algo.is_some() || b.retention.is_some() || b.params.is_some() {
            let cur = store::scheduler_for(c, &id)?;
            store::set_scheduler(
                c,
                &id,
                b.algo.unwrap_or(cur.algo),
                b.retention.unwrap_or(cur.retention),
                b.params.as_deref(),
            )?;
        }
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

async fn deck_optimize(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = write(s, move |c, e| val(&optimize::optimize(c, e, &id)?)).await?;
    Ok(Json(v))
}

async fn deck_export(AxState(s): St, Path(id): Path<String>) -> ApiResult<Response> {
    let tmp = s.home().run_dir();
    let (bytes, name) = read(s, move |c, e| {
        let name: String =
            c.query_row("SELECT name FROM decks WHERE id = ?1", [&id], |r| r.get(0))?;
        let (b, _) = apkg::export(c, e, &id, &tmp)?;
        Ok((b, name))
    })
    .await?;
    let file: String = name
        .replace("::", " - ")
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .collect();
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}.apkg\"", file.trim()),
            ),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
struct FilteredBody {
    name: String,
    search: String,
    #[serde(default = "hundred")]
    limit: usize,
    #[serde(default = "yes")]
    reschedule: bool,
}
fn hundred() -> usize {
    100
}
fn yes() -> bool {
    true
}

async fn filtered_create(AxState(s): St, Json(b): Json<FilteredBody>) -> ApiResult<Json<Value>> {
    let id = write(s, move |c, e| {
        store::create_filtered(
            c,
            &b.name,
            &store::Filtered {
                search: b.search,
                limit: b.limit.clamp(1, 9999),
                reschedule: b.reschedule,
            },
            e.now,
        )
    })
    .await?;
    Ok(Json(json!({"id": id})))
}

// ---------------------------------------------------------------- note types and notes

async fn note_types(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = read(s, |c, _| val(&store::list_note_types(c)?)).await?;
    Ok(Json(json!({"note_types": v})))
}

#[derive(Deserialize)]
struct NoteTypeBody {
    name: String,
    fields: Vec<String>,
    templates: Vec<store::Tpl>,
    #[serde(default)]
    css: String,
    #[serde(default = "standard")]
    kind: String,
}
fn standard() -> String {
    "standard".into()
}

async fn note_type_create(AxState(s): St, Json(b): Json<NoteTypeBody>) -> ApiResult<Json<Value>> {
    let id = write(s, move |c, e| {
        store::create_note_type(c, &b.name, &b.fields, &b.templates, &b.css, &b.kind, e.now)
    })
    .await?;
    Ok(Json(json!({"id": id})))
}

async fn note_add(AxState(s): St, Json(mut b): Json<store::NewNote>) -> ApiResult<Json<Value>> {
    // the window adds the person's own notes; proposals come through make-cards only
    b.created_by = "user".into();
    let (id, cards) = write(s, move |c, e| store::add_note(c, &b, e.now)).await?;
    Ok(Json(json!({"id": id, "cards": cards})))
}

#[derive(Deserialize)]
struct NotePatch {
    fields: Vec<String>,
    tags: Option<String>,
}

async fn note_update(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<NotePatch>,
) -> ApiResult<Json<Value>> {
    let cards = write(s, move |c, e| {
        store::update_note(c, &id, &b.fields, b.tags.as_deref(), e.now)
    })
    .await?;
    Ok(Json(json!({"new_cards": cards})))
}

async fn note_delete(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let ok = write(s, move |c, _| store::delete_note(c, &id)).await?;
    Ok(Json(json!({"deleted": ok})))
}

// ---------------------------------------------------------------- study

#[derive(Deserialize)]
struct StudyQ {
    #[serde(default)]
    cram: bool,
}

async fn study(
    AxState(s): St,
    Path(deck): Path<String>,
    Query(q): Query<StudyQ>,
) -> ApiResult<Json<Value>> {
    let v = read(s, move |c, e| {
        let counts = store::counts(c, e, &deck)?;
        let next = if q.cram {
            // cram: every card of the deck tree, the ones seen least recently first
            let ids = store::deck_tree(c, &deck)?;
            let list = ids.iter().map(|i| format!("'{i}'")).collect::<Vec<_>>().join(",");
            c.query_row(
                &format!(
                    "SELECT c.id FROM cards c JOIN card_notes n ON n.id = c.card_note_id
                     WHERE n.deck_id IN ({list}) AND n.accepted_at IS NOT NULL AND c.suspended = 0
                     ORDER BY coalesce((SELECT max(reviewed_at) FROM reviews v WHERE v.card_id = c.id), 0), c.id LIMIT 1"
                ),
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
        } else {
            store::next_card(c, e, &deck)?
        };
        let card = match next {
            Some(id) => Some(val(&store::render(c, e, &id)?)?),
            None => None,
        };
        Ok(json!({"card": card, "counts": counts, "cram": q.cram}))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct AnswerBody {
    card: String,
    rating: i64,
    duration_ms: Option<i64>,
    #[serde(default)]
    cram: bool,
}

async fn answer(AxState(s): St, Json(b): Json<AnswerBody>) -> ApiResult<Json<Value>> {
    let g = Rating::from_i64(b.rating)
        .ok_or_else(|| ApiError::new("INVALID_ARGUMENT", "rating is 1 (Again) to 4 (Easy)"))?;
    let v = write(s.clone(), move |c, e| {
        val(&store::answer(
            c,
            e,
            &b.card,
            g,
            b.duration_ms.map(|d| d.clamp(0, 3_600_000)),
            b.cram,
        )?)
    })
    .await?;
    s.emit(
        "learn.answered",
        json!({"card": v["card"], "rating": g as i64}),
    );
    Ok(Json(v))
}

async fn undo(AxState(s): St) -> ApiResult<Json<Value>> {
    let id = write(s, |c, _| store::undo_last(c)).await?;
    Ok(Json(json!({"card": id})))
}

async fn card_get(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = read(s, move |c, e| val(&store::render(c, e, &id)?)).await?;
    Ok(Json(v))
}

#[derive(Deserialize, Default)]
struct CardBody {
    flag: Option<i64>,
    comment: Option<String>,
}

async fn card_action(
    AxState(s): St,
    Path((id, action)): Path<(String, String)>,
    body: Option<Json<CardBody>>,
) -> ApiResult<Json<Value>> {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    if !matches!(
        action.as_str(),
        "bury" | "suspend" | "unsuspend" | "flag" | "comment" | "reset"
    ) {
        return Err(ApiError::new(
            "NOT_FOUND",
            format!("no card action {action}"),
        ));
    }
    write(s, move |c, e| match action.as_str() {
        "bury" => store::bury(c, e, &id),
        "suspend" => store::suspend(c, &id, true),
        "unsuspend" => store::suspend(c, &id, false),
        "flag" => store::flag(c, &id, b.flag.unwrap_or(1)),
        "comment" => store::set_comment(c, &id, b.comment.as_deref()),
        _ => store::reset(c, &id),
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct SearchQ {
    #[serde(default)]
    q: String,
    limit: Option<usize>,
}

async fn search_cards(AxState(s): St, Query(q): Query<SearchQ>) -> ApiResult<Json<Value>> {
    let v = read(s, move |c, e| {
        let ids = search::find_cards(c, e, &q.q)?;
        let total = ids.len();
        // every accepted card, so Browse says "8 of 74 cards" and agrees with the statistics (G10)
        let all: i64 = c.query_row(
            "SELECT count(*) FROM cards c JOIN card_notes n ON n.id = c.card_note_id WHERE n.accepted_at IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let mut rows = Vec::new();
        for id in ids.into_iter().take(q.limit.unwrap_or(200).min(1000)) {
            let card = store::card(c, &id)?;
            let (deck, front): (String, String) = c.query_row(
                "SELECT d.name, json_extract(n.fields_json, '$[0]') FROM card_notes n JOIN decks d ON d.id = n.deck_id WHERE n.id = ?1",
                [&card.note_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            rows.push(json!({
                "id": id, "note_id": card.note_id, "deck": deck,
                "front": learn::template::strip_html(&front).chars().take(120).collect::<String>(),
                "state": card.sched.state, "due_at": card.sched.due_at, "interval_days": card.sched.interval_days,
                "stability": card.sched.stability, "lapses": card.sched.lapses, "reps": card.sched.reps,
                "suspended": card.suspended, "flag": card.flag, "leech": card.sched.leech,
            }));
        }
        Ok(json!({"cards": rows, "total": total, "all": all}))
    })
    .await?;
    Ok(Json(v))
}

// ---------------------------------------------------------------- proposals

async fn proposals(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = read(s, |c, _| suggest::proposals(c, 200)).await?;
    Ok(Json(json!({"proposals": v})))
}

async fn proposal_edit(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<NotePatch>,
) -> ApiResult<Json<Value>> {
    write(s, move |c, e| {
        store::update_note(c, &id, &b.fields, b.tags.as_deref(), e.now)
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

async fn proposal_action(
    AxState(s): St,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let v = write(s, move |c, e| match action.as_str() {
        "accept" => Ok(json!({"cards": store::accept(c, &id, e.now)?})),
        "reject" => store::reject(c, &id, e.now).map(|()| json!({"ok": true})),
        "merge" => Ok(json!({"into": store::merge_into(c, &id, e.now)?})),
        other => Err(cortex_core::Error::NotFound(format!(
            "proposal action {other}"
        ))),
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct MakeBody {
    source: String,
    deck: String,
    count: Option<usize>,
}

async fn make_cards(AxState(s): St, Json(b): Json<MakeBody>) -> ApiResult<Json<Value>> {
    let v = write(s, move |c, e| {
        // asked in the window for this very source: a lesson needs no switch
        val(&suggest::make_cards(
            c,
            e,
            &b.source,
            &b.deck,
            b.count.unwrap_or(5),
            true,
            None,
        )?)
    })
    .await?;
    Ok(Json(v))
}

// ---------------------------------------------------------------- statistics

#[derive(Deserialize)]
struct StatsQ {
    period: Option<i64>,
}

async fn stats_get(AxState(s): St, Query(q): Query<StatsQ>) -> ApiResult<Json<Value>> {
    let v = read(s, move |c, e| {
        val(&stats::stats(c, e, q.period.unwrap_or(30))?)
    })
    .await?;
    Ok(Json(v))
}

/// The forgetting map as three parallel arrays (`num`, `stability`, `retrievability`): small, and
/// the canvas indexes points by `num`.
async fn stability(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = read(s, |c, e| {
        let pts = stats::point_stability(c, e)?;
        Ok(json!({
            "num": pts.iter().map(|p| p.num).collect::<Vec<_>>(),
            "stability": pts.iter().map(|p| (p.stability * 100.0).round() / 100.0).collect::<Vec<_>>(),
            "retrievability": pts.iter().map(|p| (p.retrievability * 1000.0).round() / 1000.0).collect::<Vec<_>>(),
        }))
    })
    .await?;
    Ok(Json(v))
}

// ---------------------------------------------------------------- import / export

#[derive(Deserialize)]
struct ImportQ {
    name: Option<String>,
}

/// `POST /api/learn/import?name=deck.apkg` with the package as the body.
async fn import(AxState(s): St, Query(q): Query<ImportQ>, body: Bytes) -> ApiResult<Json<Value>> {
    let tmp = s.home().run_dir();
    let name = q.name.unwrap_or_else(|| "package.apkg".into());
    let v = write(s, move |c, e| val(&apkg::import(c, e, &body, &name, &tmp)?)).await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct CsvBody {
    text: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    options: Option<CsvOpts>,
}

#[derive(Deserialize, Default)]
struct CsvOpts {
    note_type: Option<String>,
    deck: Option<String>,
    fields: Option<Vec<Option<usize>>>,
    tags_column: Option<usize>,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    header: bool,
    html: Option<bool>,
}

async fn import_csv(AxState(s): St, Json(b): Json<CsvBody>) -> ApiResult<Json<Value>> {
    let v = write(s, move |c, e| {
        let o = b.options.unwrap_or_default();
        let opts = csv::Options {
            note_type: o.note_type,
            deck: o.deck,
            fields: o.fields,
            tags_column: o.tags_column,
            tags: o.tags,
            header: o.header,
            html: o.html,
        };
        val(&csv::import(
            c,
            e,
            &b.text,
            b.name.as_deref().unwrap_or("cards.csv"),
            &opts,
        )?)
    })
    .await?;
    Ok(Json(v))
}

// ---------------------------------------------------------------- settings and AnkiConnect

/// Setting: the AnkiConnect listener (`{"enabled": bool, "port": 8765}`).
pub const ANKICONNECT_SETTING: &str = "learn.ankiconnect";

async fn settings_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = read(s, |c, _| {
        let g = |k: &str| cortex_core::db::get_setting(c, k);
        Ok(json!({
            "rollover_hour": g(learn::ROLLOVER_SETTING)?.and_then(|v| v.as_i64()).unwrap_or(4),
            "lessons_to_cards": g(learn::LESSONS_SETTING)?.and_then(|v| v.as_bool()).unwrap_or(false),
            "ankiconnect": g(ANKICONNECT_SETTING)?.unwrap_or_else(|| json!({"enabled": false, "port": 8765})),
            "ankiconnect_key": g(ankiconnect::KEY_SETTING)?,
            "ankiconnect_actions": ankiconnect::ACTIONS,
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct SettingsBody {
    rollover_hour: Option<i64>,
    lessons_to_cards: Option<bool>,
    ankiconnect: Option<Value>,
}

async fn settings_put(AxState(s): St, Json(b): Json<SettingsBody>) -> ApiResult<Json<Value>> {
    if b.rollover_hour.is_some_and(|h| !(0..=23).contains(&h)) {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the day change is an hour 0 to 23",
        ));
    }
    write(s, move |c, e| {
        let set = |k: &str, v: Value| cortex_core::db::set_setting(c, k, &v, e.now);
        if let Some(h) = b.rollover_hour {
            set(learn::ROLLOVER_SETTING, json!(h))?;
        }
        if let Some(on) = b.lessons_to_cards {
            set(learn::LESSONS_SETTING, json!(on))?;
        }
        if let Some(a) = b.ankiconnect {
            let on = a["enabled"].as_bool().unwrap_or(false);
            let port = a["port"]
                .as_u64()
                .filter(|p| (1024..=65535).contains(p))
                .unwrap_or(8765);
            set(ANKICONNECT_SETTING, json!({"enabled": on, "port": port}))?;
            // a key is made once, when the API is first switched on (15 A7: "mit Token")
            if on && cortex_core::db::get_setting(c, ankiconnect::KEY_SETTING)?.is_none() {
                let key = hex::encode(rand::random::<[u8; 16]>());
                set(ankiconnect::KEY_SETTING, json!(key))?;
            }
        }
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

/// Run one AnkiConnect request against the record; window side effects become events.
pub fn anki_connect_call(s: &State, req: &Value) -> cortex_core::Result<Value> {
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let e = env_of(s, &tx)?;
    let mut gui = Vec::new();
    let v = ankiconnect::handle(&tx, &e, req, &mut gui);
    tx.commit()?;
    for g in gui {
        match g {
            ankiconnect::Gui::Browse(q) => s.emit("learn.browse", json!({"query": q})),
            ankiconnect::Gui::Review(d) => s.emit("learn.review", json!({"deck": d})),
        }
    }
    Ok(v)
}

async fn anki_connect(AxState(s): St, Json(req): Json<Value>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let v = blocking(move || anki_connect_call(&s2, &req)).await?;
    s.emit("learn.changed", json!({}));
    Ok(Json(v))
}

/// The AnkiConnect listener on `127.0.0.1:<port>` (default 8765, AnkiConnect's port), started and
/// stopped as the setting changes. It needs the key in every request; while the record is
/// locked it answers with an error and touches nothing.
pub async fn ankiconnect_task(state: Arc<State>) {
    let mut running: Option<(u16, tokio::task::JoinHandle<()>)> = None;
    loop {
        let want = if state.gate().is_locked() {
            None
        } else {
            state
                .db()
                .reader()
                .ok()
                .and_then(|r| {
                    cortex_core::db::get_setting(&r, ANKICONNECT_SETTING)
                        .ok()
                        .flatten()
                })
                .filter(|v| v["enabled"].as_bool() == Some(true))
                .and_then(|v| v["port"].as_u64().and_then(|p| u16::try_from(p).ok()))
        };
        match (&running, want) {
            (Some((p, _)), Some(w)) if *p == w => {}
            (_, want) => {
                if let Some((_, h)) = running.take() {
                    h.abort();
                }
                if let Some(port) = want {
                    if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                        let st = state.clone();
                        let app = Router::new()
                            .route(
                                "/",
                                post(anki_listener).get(|| async { "AnkiConnect v.6 (CORTEX)" }),
                            )
                            .with_state(st);
                        let h = tokio::spawn(async move {
                            let _ = axum::serve(l, app).await;
                        });
                        tracing::info!(event = "learn.ankiconnect.listening", port);
                        running = Some((port, h));
                    } else {
                        tracing::warn!(event = "learn.ankiconnect.port_taken", port);
                    }
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

async fn anki_listener(AxState(s): St, body: Bytes) -> Response {
    let cors = [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")];
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return (cors, Json(json!({"result": null, "error": "invalid JSON"}))).into_response();
    };
    if s.gate().is_locked() {
        return (
            cors,
            Json(json!({"result": null, "error": "CORTEX is locked"})),
        )
            .into_response();
    }
    // the key is required here even when none was set: the listener is only on after one was made
    let key = s.db().reader().ok().and_then(|r| {
        cortex_core::db::get_setting(&r, ankiconnect::KEY_SETTING)
            .ok()
            .flatten()
    });
    if key
        .as_ref()
        .and_then(Value::as_str)
        .is_none_or(|k| req["key"].as_str() != Some(k))
        && req["action"].as_str() != Some("requestPermission")
    {
        return (
            cors,
            Json(json!({"result": null, "error": "valid api key must be provided"})),
        )
            .into_response();
    }
    let s2 = s.clone();
    let v = tokio::task::spawn_blocking(move || anki_connect_call(&s2, &req))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| json!({"result": null, "error": "internal error"}));
    s.emit("learn.changed", json!({}));
    (cors, Json(v)).into_response()
}
