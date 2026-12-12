//! Routes of phase 6 "alive", items 1–11 (spec 10): the morning brief and consolidation (05 §15,
//! 08 §5.2), bridges feedback (05 §14), strength (05 §16), looking back (08 §5.18), quick capture
//! (08 §5.13, 04 §15.31), the write editor (08 §5.14), the energy tiles of Pulse (12 §3), the
//! evaluation runs (05 §20) and the memory proxy's app registry (07 §6).
//!
//! All of them sit behind the lock guard of `api::router` (423 while locked). What changes the
//! person's memory (capture as the person, saving a note, answering a bridge, starting a run) is
//! for the person only: the app's own window or an interactive terminal (409 `NEEDS_CONFIRMATION`
//! for any other client).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::body::Bytes;
use axum::extract::{Path, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::alive::{bridges, brief, capture, energy, eval, lookback, sleep, strength, write};
use cortex_core::ledger::Ledger;
use rusqlite::TransactionBehavior;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes of this file.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/today", get(today))
        .route("/api/today/seen", post(today_seen))
        .route("/api/today/write", post(today_write))
        .route("/api/sleep/run", post(sleep_run))
        .route("/api/sleep/status", get(sleep_status))
        .route("/api/bridges/{id}/feedback", post(bridge_feedback))
        .route("/api/strength/{ty}/{id}", get(strength_get))
        .route("/api/lookback", get(lookback_get))
        .route("/api/capture", post(capture_post))
        .route("/api/capture/voice", post(capture_voice))
        .route("/api/write/notes", post(note_new))
        .route("/api/write/notes/{id}", get(note_open).put(note_save))
        .route("/api/write/notes/{id}/versions", get(note_versions))
        .route("/api/write/notes/{id}/versions/{v}", get(note_version))
        .route("/api/write/suggest", get(suggest))
        .route("/api/energy", get(energy_get))
        .route("/api/eval/runs", get(eval_runs))
        .route("/api/eval/replay", post(eval_replay))
        .route("/api/eval/longmemeval", post(eval_lme))
        .merge(crate::p6a_proxy::routes())
}

async fn run<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// The person: the app's own window or an interactive terminal (07 §4.1).
pub(crate) fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(
            ApiError::new("NEEDS_CONFIRMATION", "only you can change your memory here")
                .hint("Use the app, or run the command in your own terminal."),
        )
    }
}

fn vault_of(s: &State, conn: &rusqlite::Connection) -> cortex_core::Result<std::path::PathBuf> {
    Ok(cortex_core::notes::vault::configured(conn)?
        .unwrap_or_else(|| s.home().root().join("vault")))
}

// ---------------------------------------------------------------- today / sleep

/// Once a minute: run the consolidation when it is due (05 §15.1). The service knows no input
/// idle time of its own, so the evening path waits for the 03:00 window unless the app reports
/// idle time (`sleep.idle_secs`, `sleep.power_ok`, written by the window); the job queue keeps
/// running meanwhile.
pub async fn sleep_timer(state: Arc<State>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        if state.gate().is_locked() {
            continue;
        }
        let s = state.clone();
        let res =
            tokio::task::spawn_blocking(move || -> cortex_core::Result<Option<sleep::Report>> {
                let m = {
                    let r = s.db().reader()?;
                    sleep::Machine {
                        idle_secs: cortex_core::db::get_setting(&r, "sleep.idle_secs")?
                            .and_then(|v| v.as_u64()),
                        power_ok: cortex_core::db::get_setting(&r, "sleep.power_ok")?
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                    }
                };
                sleep::tick(s.db(), s.clock(), m)
            })
            .await;
        if let Ok(Ok(Some(rep))) = res {
            state.emit("brief.written", json!({"day": rep.day}));
            state.wake_worker();
        }
    }
}

#[derive(Deserialize)]
struct DayQ {
    day: Option<String>,
}

/// `GET /api/today[?day=]`: the brief of a day (or the newest), `{"brief": null}` before the first.
async fn today(AxState(s): St, Query(q): Query<DayQ>) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        Ok(json!({"brief": brief::get(&r, q.day.as_deref())?}))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct SeenBody {
    day: String,
}

async fn today_seen(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<SeenBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let w = s.db().writer();
        Ok(json!({"ok": brief::mark_seen(&w, &b.day, s.now())?}))
    })
    .await?;
    Ok(Json(v))
}

/// `POST /api/today/write`: write today's brief now from what is there (no consolidation run).
async fn today_write(AxState(s): St, headers: HeaderMap) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let v = run(move || {
        let s = s2;
        let w = s.db().writer();
        let now = s.now();
        let day = cortex_core::ledger::ledger_day(&cortex_core::alive::tz_of(&w), now);
        let shown = shown_today(&w, &day)?;
        let p = brief::build(&w, &day, now, &shown, &[])?;
        brief::store(&w, &day, &p, now)?;
        Ok(json!({"brief": p}))
    })
    .await?;
    s.emit("brief.written", json!({}));
    Ok(Json(v))
}

/// Bridges shown on a day keep their place in a brief written again.
fn shown_today(c: &rusqlite::Connection, day: &str) -> cortex_core::Result<Vec<bridges::Shown>> {
    let mut st = c.prepare(
        "SELECT id, COALESCE(idea, ''), a_type, a_id, c_type, c_id FROM bridges WHERE shown_on = ?1 \
           AND object_id IS NULL ORDER BY created_at",
    )?;
    let rows = st.query_map([day], |r| {
        Ok(bridges::Shown {
            id: r.get(0)?,
            idea: r.get(1)?,
            a: (r.get(2)?, r.get(3)?),
            c: (r.get(4)?, r.get(5)?),
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// `POST /api/sleep/run`: one consolidation run now (No AI: no model is wired into the service).
async fn sleep_run(AxState(s): St, headers: HeaderMap) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let rep = run(move || sleep::run(s2.db(), s2.clock(), None)).await?;
    s.emit("brief.written", json!({"day": rep.day}));
    Ok(Json(serde_json::to_value(rep).unwrap_or(Value::Null)))
}

async fn sleep_status(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        Ok(json!({
            "last_day": cortex_core::db::get_setting(&r, sleep::LAST_DAY)?,
            "last_at": cortex_core::db::get_setting(&r, sleep::LAST_AT)?,
            "due": sleep::due(&r, s.now(), sleep::Machine::default())?,
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct BridgeBody {
    useful: bool,
    #[serde(default)]
    direction: bool,
}

async fn bridge_feedback(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<BridgeBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let w = s.db().writer();
        bridges::feedback(&w, &id, b.useful, b.direction, s.now())
    })
    .await?;
    Ok(Json(v))
}

async fn strength_get(
    AxState(s): St,
    Path((ty, id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    if strength::table(&ty).is_none() {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            format!("unknown object type {ty}"),
        ));
    }
    let v = run(move || {
        let r = s.db().reader()?;
        let now = s.now();
        let st = strength::load(&r, &ty, &id, now)?
            .ok_or_else(|| cortex_core::Error::NotFound(format!("{ty} {id}")))?;
        Ok(json!({"state": st, "now": strength::current(&st, now), "recall_weight": 0.6 + 0.4 * strength::current(&st, now)}))
    })
    .await?;
    Ok(Json(v))
}

async fn lookback_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        Ok(serde_json::to_value(lookback::read(&r)?)?)
    })
    .await?;
    Ok(Json(v))
}

// ---------------------------------------------------------------- capture

#[derive(Deserialize)]
struct CaptureBody {
    text: String,
}

/// `POST /api/capture {text}`: quick capture as the person (08 §5.13).
async fn capture_post(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<CaptureBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    if b.text.len() > 20_000 {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the text is longer than 20,000 characters",
        ));
    }
    let s2 = s.clone();
    let out = run(move || {
        let mut w = s2.db().writer();
        let vault = vault_of(&s2, &w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s2.clock())?;
        let vault = (vault.is_dir()).then_some(vault);
        let c = capture::capture(&tx, &l, vault.as_deref(), &b.text)?;
        tx.commit()?;
        Ok(c)
    })
    .await?;
    if let Some(id) = &out.record_id {
        s.emit("records.added", json!({"ids": [id]}));
    }
    s.wake_worker();
    Ok(Json(serde_json::to_value(out).unwrap_or(Value::Null)))
}

/// `POST /api/capture/voice` (body: a WAV recording, at most 25 MB): sealed at once, transcribed
/// by the local whisper.cpp when it is set up (`capture.whisper_bin`, `capture.whisper_model`).
async fn capture_voice(AxState(s): St, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    person(&headers)?;
    if body.is_empty() || body.len() > 25 * 1024 * 1024 {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "a recording of 1 byte to 25 MB is expected",
        ));
    }
    let s2 = s.clone();
    let out = run(move || {
        let dir = s2.home().root().join("captures");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.wav", cortex_core::ids::new_id("cap")));
        std::fs::write(&path, &body)?;
        let mut w = s2.db().writer();
        let whisper = capture::WhisperCli::from_settings(&w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s2.clock())?;
        let c = capture::capture_voice(
            &tx,
            &l,
            &path,
            whisper.as_ref().map(|x| x as &dyn capture::Transcriber),
        )?;
        tx.commit()?;
        Ok(json!({"capture": c, "transcribed": whisper.is_some()}))
    })
    .await?;
    s.emit("records.added", json!({}));
    Ok(Json(out))
}

// ---------------------------------------------------------------- write editor

#[derive(Deserialize)]
struct NewNote {
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
}

async fn note_new(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<NewNote>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = run(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let v = write::create(&tx, &l, &b.title, &b.body, s.now())?;
        tx.commit()?;
        Ok(v)
    })
    .await?;
    Ok(Json(v))
}

async fn note_open(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        let mut v = write::open(&r, &id)?;
        let vault = vault_of(&s, &r)?;
        v["changed_outside"] = json!(if vault.is_dir() {
            write::changed_outside(&r, &vault, &id)?
        } else {
            None
        });
        Ok(v)
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct SaveBody {
    title: String,
    body: String,
    base: i64,
    #[serde(default)]
    keep_mine: bool,
}

/// `PUT /api/write/notes/{id}`: save; `409 CONFLICT` with both texts when the note moved on.
async fn note_save(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<SaveBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let saved = run(move || {
        let mut w = s.db().writer();
        let vault = vault_of(&s, &w)?;
        let tx = w.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let vault = vault.is_dir().then_some(vault);
        let out = write::save(
            &tx,
            &l,
            vault.as_deref(),
            &id,
            &b.title,
            &b.body,
            b.base,
            b.keep_mine,
            s.now(),
        )?;
        tx.commit()?;
        Ok(out)
    })
    .await?;
    if let write::Saved::Conflict {
        version,
        theirs,
        from,
    } = &saved
    {
        return Err(
            ApiError::new("CONFLICT", "This note changed outside cortex.").details(json!({
                "version": version, "theirs": theirs, "from": from,
            })),
        );
    }
    Ok(Json(serde_json::to_value(saved).unwrap_or(Value::Null)))
}

async fn note_versions(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = run(move || Ok(json!({"versions": write::versions(&*s.db().reader()?, &id)?}))).await?;
    Ok(Json(v))
}

async fn note_version(
    AxState(s): St,
    Path((id, v)): Path<(String, i64)>,
) -> ApiResult<Json<Value>> {
    let out = run(move || {
        write::version(&*s.db().reader()?, &id, v)?
            .ok_or_else(|| cortex_core::Error::NotFound(format!("version {v} of {id}")))
    })
    .await?;
    Ok(Json(out))
}

#[derive(Deserialize)]
struct SuggestQ {
    #[serde(default)]
    q: String,
    #[serde(default)]
    kind: Option<String>,
}

/// `GET /api/write/suggest?q=&kind=note|tag`: `[[` and `#` suggestions.
async fn suggest(AxState(s): St, Query(q): Query<SuggestQ>) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        Ok(if q.kind.as_deref() == Some("tag") {
            json!({"tags": write::tag_suggestions(&r, &q.q, 8)?})
        } else {
            json!({"notes": write::link_suggestions(&r, &q.q, 8)?})
        })
    })
    .await?;
    Ok(Json(v))
}

// ---------------------------------------------------------------- energy (Pulse)

/// `GET /api/energy`: the tiles `ENERGY_EST`, `WATER_EST`, `CO2_EST` (12 §3).
async fn energy_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        let f = energy::factors(Some(s.home().root()));
        let now = s.now();
        let tz = cortex_core::alive::tz_of(&r);
        let (day, month) = starts(now, &tz);
        energy::tiles(&r, &f, day, month, now)
    })
    .await?;
    Ok(Json(v))
}

/// Local midnight of today and of the first of the month, UTC ms.
fn starts(now: i64, tz: &jiff::tz::TimeZone) -> (i64, i64) {
    let Ok(t) = jiff::Timestamp::from_millisecond(now) else {
        return (now, now);
    };
    let z = t.to_zoned_datetime(tz.clone());
    let day = z
        .start_of_day()
        .map_or(now, |d| d.timestamp().as_millisecond());
    let month = z
        .first_of_month()
        .ok()
        .and_then(|m| m.start_of_day().ok())
        .map_or(day, |d| d.timestamp().as_millisecond());
    (day, month)
}

// ---------------------------------------------------------------- evaluation

async fn eval_runs(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = run(move || {
        let r = s.db().reader()?;
        let mut st = r.prepare(
            "SELECT id, kind, status, metrics, started_at, finished_at FROM eval_runs ORDER BY started_at DESC LIMIT 50",
        )?;
        let rows = st.query_map([], |x| {
            let m: Option<String> = x.get(3)?;
            Ok(json!({"id": x.get::<_, String>(0)?, "kind": x.get::<_, String>(1)?,
                      "status": x.get::<_, Option<String>>(2)?,
                      "metrics": m.and_then(|m| serde_json::from_str::<Value>(&m).ok()),
                      "started_at": x.get::<_, Option<i64>>(4)?, "finished_at": x.get::<_, Option<i64>>(5)?}))
        })?;
        Ok(json!({"runs": rows.collect::<std::result::Result<Vec<_>, _>>()?}))
    })
    .await?;
    Ok(Json(v))
}

/// `POST /api/eval/replay`: the replay needs a model; none is wired into the service yet, so it
/// says what it would cover and what is missing (the cases are counted, nothing is sent).
async fn eval_replay(AxState(s): St, headers: HeaderMap) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let (n, ex) = run(move || {
        let r = s.db().reader()?;
        let (cases, ex) = eval::build_cases(&r, 200)?;
        Ok((cases.len(), ex))
    })
    .await?;
    Err(ApiError::new(
        "FEATURE_DISABLED",
        "The replay benchmark needs an AI. Choose one in Settings → AI providers.",
    )
    .details(json!({"cases": n, "excluded": ex})))
}

#[derive(Deserialize)]
struct LmeBody {
    /// A file name inside `<record>/eval/` (the person downloaded it there).
    file: String,
    #[serde(default = "lme_limit")]
    limit: usize,
}

const fn lme_limit() -> usize {
    50
}

/// `POST /api/eval/longmemeval {file, limit}`: retrieval-only run over a file the person put into
/// `<record>/eval/`; the hypotheses are written next to it as JSONL for the official script.
async fn eval_lme(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<LmeBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    if b.file.contains('/')
        || b.file.contains("..")
        || !std::path::Path::new(&b.file)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        return Err(ApiError::new(
            "PATH_NOT_ALLOWED",
            "a .json file name inside the record's eval folder",
        ));
    }
    let v = run(move || {
        let dir = s.home().root().join("eval");
        let file = dir.join(&b.file);
        let tok = cortex_core::ingest::chunk::Cl100k::new()?;
        let w = s.db().writer();
        let (id, jsonl, metrics) = eval::run_longmemeval(&w, &file, b.limit.clamp(1, 500), &tok, s.now())?;
        let out = dir.join(format!("{id}.hypotheses.jsonl"));
        std::fs::write(&out, jsonl)?;
        Ok(json!({"run_id": id, "metrics": metrics, "hypotheses": out.file_name().map(|n| n.to_string_lossy().into_owned())}))
    })
    .await?;
    Ok(Json(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_and_month_starts_in_the_owner_zone() {
        let tz = jiff::tz::TimeZone::get("Europe/Zurich").unwrap_or(jiff::tz::TimeZone::UTC);
        // 2026-12-03 09:00 UTC = 10:00 CET
        let (d, m) = starts(1_796_288_400_000, &tz);
        assert_eq!(d, 1_796_252_400_000); // 2026-12-03 00:00 CET
        assert_eq!(m, 1_796_079_600_000); // 2026-12-01 00:00 CET
    }

    #[test]
    fn only_the_person_writes() {
        let mut h = HeaderMap::new();
        assert!(person(&h).is_err());
        // a client's own headers say nothing (spec 23 §3 rule 1) …
        h.insert(
            "x-cortex-client",
            axum::http::HeaderValue::from_static("app"),
        );
        h.insert("x-cortex-tty", axum::http::HeaderValue::from_static("1"));
        assert!(person(&h).is_err());
        // … only the door guard's mark of the class does
        h.insert(
            crate::caller::PERSON_HEADER,
            axum::http::HeaderValue::from_static("human-tty"),
        );
        assert!(person(&h).is_ok());
    }
}
