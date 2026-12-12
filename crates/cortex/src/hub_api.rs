//! REST routes of the Bring-in hub (04 §10–§14, 07 §7 "Jobs & Import"): sources and their actions,
//! discovery, Record Live gaps, export requests, the Downloads watcher, exclusion rules and
//! "Not mine". Thin: every handler opens a transaction and calls `cortex_core`. The list for the
//! front end is `docs/api/hub.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::ledger::Ledger;
use cortex_core::not_mine::{self, Scope};
use cortex_core::{discover, downloads, exclude, hub, jobs, live};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The hub's routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/sources", get(sources).post(source_add))
        .route("/api/sources/scan", post(scan))
        .route("/api/sources/{id}", get(source_get).patch(source_patch))
        .route("/api/sources/{id}/{action}", post(source_action))
        .route("/api/live/gaps", get(live_gaps))
        .route("/api/exports/services", get(export_services))
        .route("/api/exports", get(exports).post(export_request))
        .route("/api/exports/{id}/{action}", post(export_action))
        .route("/api/downloads", get(downloads_get).put(downloads_put))
        .route("/api/downloads/scan", post(downloads_scan))
        .route("/api/exclusions", get(rules).post(rule_add))
        .route("/api/exclusions/preview", post(rule_preview))
        .route(
            "/api/exclusions/{id}",
            axum::routing::patch(rule_patch).delete(rule_delete),
        )
        .route("/api/exclusions/{id}/bring-back", post(rule_bring_back))
        .route("/api/not-mine", get(marks).post(mark))
        .route("/api/not-mine/{id}", axum::routing::delete(unmark))
}

/// Core errors as door errors: an action the state does not allow is a conflict, a push while
/// Record Live is off is `FEATURE_DISABLED` (both 409), the rest as everywhere.
fn door(e: cortex_core::Error) -> ApiError {
    match &e {
        cortex_core::Error::Invalid(m) if m.starts_with(hub::NOT_ALLOWED) => {
            ApiError::new("CONFLICT", m.clone())
        }
        cortex_core::Error::Invalid(m) if m == "record_live_off" => {
            ApiError::new("FEATURE_DISABLED", "record_live_off")
        }
        _ => ApiError::from(e),
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(door)
}

/// Run `f` in one write transaction with the ledger.
fn write<T>(
    s: &State,
    f: impl FnOnce(&Connection, &Ledger<'_>) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let l = Ledger::load(&tx, s.clock())?;
    let out = f(&tx, &l)?;
    tx.commit()?;
    Ok(out)
}

/// The person: the app's own window or an interactive terminal (07 §4.1). Rules that keep things
/// out of the record and "Not mine" are theirs to decide; another caller is told so.
fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(ApiError::new(
            "NEEDS_CONFIRMATION",
            "what stays out of your record can only be decided by you",
        )
        .hint("Run the command in your own terminal, or use the app."))
    }
}

fn to_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn queue_chunks(conn: &Connection, now: i64) -> cortex_core::Result<()> {
    jobs::enqueue(
        conn,
        "chunk",
        &json!({}),
        jobs::prio::CHUNK,
        Some("chunk"),
        now,
    )?;
    Ok(())
}

// ------------------------------------------------------------------------------------------------
// sources
// ------------------------------------------------------------------------------------------------

fn hub_view(s: &State, conn: &Connection) -> cortex_core::Result<Value> {
    Ok(json!({
        "sources": hub::list(conn)?,
        "record_live": live::state(conn)?,
        "downloads": {"watch": downloads::watch_setting(conn)?, "armed": downloads::armed(conn)?},
        "places": {"known": !s.roots().paths().is_empty(), "invented": s.roots().invented},
    }))
}

async fn sources(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || hub_view(&s, &*s.db().reader()?)).await?,
    ))
}

/// S0 (04 §2): look at the known places, write what is found as `discovered`. Reads no content
/// and imports nothing.
async fn scan(AxState(s): St) -> ApiResult<Json<Value>> {
    if s.roots().paths().is_empty() {
        return Err(ApiError::new(
            "FEATURE_DISABLED",
            "this service has no places to look at",
        )
        .hint(format!(
            "A development service never looks at your real home folder. Set {} to an invented home.",
            discover::HOME_ENV
        )));
    }
    let s2 = s.clone();
    let (report, view) = blocking(move || {
        let report = write(&s2, |c, _| discover::scan(c, s2.roots(), s2.now()))?;
        let view = hub_view(&s2, &*s2.db().reader()?)?;
        Ok((report, view))
    })
    .await?;
    for id in report.found.iter().chain(&report.back) {
        s.emit(
            "source.state",
            json!({"source_id": id, "status": "discovered"}),
        );
    }
    for id in &report.missing {
        s.emit(
            "source.state",
            json!({"source_id": id, "status": "missing"}),
        );
    }
    let mut v = view;
    v["scan"] = to_json(&report);
    Ok(Json(v))
}

#[derive(Deserialize)]
struct AddBody {
    path: String,
    kind: Option<String>,
}

/// "Add anything" (04 §13.1): a file or folder the person chose becomes a source in state
/// `discovered`. Nothing is imported before "Bring it in".
async fn source_add(AxState(s): St, Json(b): Json<AddBody>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let src = blocking(move || {
        write(&s2, |c, _| {
            hub::add_path(
                c,
                std::path::Path::new(&b.path),
                b.kind.as_deref(),
                s2.now(),
            )
        })
    })
    .await
    .map_err(|e| {
        if e.message.starts_with("E_FORMAT_") {
            e.hint("See POST /api/import/detect and pass the kind.")
        } else {
            e
        }
    })?;
    s.emit(
        "source.state",
        json!({"source_id": src.id, "status": src.status}),
    );
    Ok(Json(to_json(&src)))
}

async fn source_get(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let src = blocking(move || hub::get(&*s.db().reader()?, &id)).await?;
    Ok(Json(to_json(&src)))
}

#[derive(Deserialize)]
struct PatchBody {
    watch: Option<bool>,
    whose_words: Option<String>,
}

async fn source_patch(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<PatchBody>,
) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let src = blocking(move || {
        write(&s2, |c, l| {
            hub::patch(c, l, &id, b.watch, b.whose_words.as_deref())
        })
    })
    .await?;
    s.live_changed();
    s.emit(
        "source.state",
        json!({"source_id": src.id, "status": src.status}),
    );
    Ok(Json(to_json(&src)))
}

/// One of the actions of 04 §13.2 (`bring-in`, `keep-out`, `later`, `whose`, `pause`, `resume`,
/// `cancel`, `stop-watching`, `watch`, `import-again`, `locate`, `remove`). The body is optional.
async fn source_action(
    AxState(s): St,
    Path((id, action)): Path<(String, String)>,
    body: Option<Json<hub::Params>>,
) -> ApiResult<Json<Value>> {
    let action = hub::Action::from_name(&action)
        .ok_or_else(|| ApiError::new("INVALID_ARGUMENT", format!("unknown action {action}")))?;
    let p = body.map(|b| b.0).unwrap_or_default();
    let s2 = s.clone();
    let out = blocking(move || write(&s2, |c, l| hub::act(c, l, &id, action, &p))).await?;
    s.wake_worker();
    s.live_changed();
    s.emit(
        "source.state",
        json!({"source_id": out.source.id, "status": out.source.status}),
    );
    Ok(Json(to_json(&out)))
}

// ------------------------------------------------------------------------------------------------
// Record Live
// ------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<i64>,
}

async fn live_gaps(AxState(s): St, Query(q): Query<LimitQ>) -> ApiResult<Json<Value>> {
    let v = blocking(move || live::gaps(&*s.db().reader()?, q.limit.unwrap_or(100))).await?;
    Ok(Json(json!({"gaps": v})))
}

// ------------------------------------------------------------------------------------------------
// export requests and Downloads
// ------------------------------------------------------------------------------------------------

async fn export_services() -> Json<Value> {
    Json(json!({"services": downloads::SERVICES}))
}

async fn exports(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        Ok(json!({
            "requests": downloads::requests(&r)?,
            "watch_downloads": downloads::watch_setting(&r)?,
            "armed": downloads::armed(&r)?,
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct RequestBody {
    service: String,
}

/// "Request an export" (04 §14.1): the request waits, the source is `export_requested`, the
/// Downloads watcher is armed. The answer carries the page to open and the steps; the service
/// itself opens nothing.
async fn export_request(AxState(s): St, Json(b): Json<RequestBody>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let out =
        blocking(move || write(&s2, |c, _| downloads::request(c, &b.service, s2.now()))).await?;
    s.hub_changed();
    s.emit(
        "source.state",
        json!({"source_id": out.source_id, "status": "export_requested"}),
    );
    Ok(Json(to_json(&out)))
}

#[derive(Deserialize, Default)]
struct FileBody {
    path: Option<String>,
}

/// `cancel` ("Cancel request"), `again` ("Request again") or `file` ("I have the file", body
/// `{"path"}`).
async fn export_action(
    AxState(s): St,
    Path((id, action)): Path<(i64, String)>,
    body: Option<Json<FileBody>>,
) -> ApiResult<Json<Value>> {
    let path = body.and_then(|b| b.0.path);
    let s2 = s.clone();
    let v = blocking(move || {
        write(&s2, |c, _| match action.as_str() {
            "cancel" => Ok(json!({"request": downloads::cancel(c, id)?})),
            "again" => Ok(to_json(&downloads::again(c, id, s2.now())?)),
            "file" => {
                let p = path.ok_or_else(|| cortex_core::Error::Invalid("path is needed".into()))?;
                let (source_id, job) =
                    downloads::have_file(c, id, std::path::Path::new(&p), s2.now())?;
                Ok(json!({"request": downloads::get_request(c, id)?, "source_id": source_id, "job": job}))
            }
            other => Err(cortex_core::Error::Invalid(format!(
                "unknown action {other}"
            ))),
        })
    })
    .await?;
    s.hub_changed();
    s.wake_worker();
    if let Some(src) = v.get("source_id").and_then(Value::as_str) {
        let status = if v.get("job").is_some() {
            "queued"
        } else {
            "export_requested"
        };
        s.emit("source.state", json!({"source_id": src, "status": status}));
    }
    Ok(Json(v))
}

async fn downloads_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        Ok(json!({
            "watch": downloads::watch_setting(&r)?,
            "armed": downloads::armed(&r)?,
            "folder_known": s.roots().downloads.is_some(),
            "seen": downloads::seen(&r, 50)?,
        }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct WatchBody {
    watch: bool,
}

/// The setting `watch_downloads` (04 §14.3, default off).
async fn downloads_put(AxState(s): St, Json(b): Json<WatchBody>) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    blocking(move || {
        let w = s2.db().writer();
        downloads::set_watch(&w, b.watch, s2.now())
    })
    .await?;
    s.hub_changed();
    downloads_get(AxState(s)).await
}

/// Tell the window what arrived in Downloads.
pub fn emit_arrivals(s: &State, arrivals: &[downloads::Arrival]) {
    for a in arrivals {
        let kind = match a {
            downloads::Arrival::Imported { .. } => "export.arrived",
            downloads::Arrival::Offered { .. } => "export.found",
            downloads::Arrival::NeedsUser { .. } => "export.needs_user",
        };
        s.emit(kind, to_json(a));
    }
    if !arrivals.is_empty() {
        s.wake_worker();
    }
}

/// One look at the Downloads folder now (the watcher does the same every few seconds while it is
/// armed). A file is taken on the first look after its size stood still for three seconds.
async fn downloads_scan(AxState(s): St) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let got = blocking(move || s2.poll_downloads()).await?;
    emit_arrivals(&s, &got);
    Ok(Json(json!({"arrivals": got})))
}

// ------------------------------------------------------------------------------------------------
// exclusion rules (04 §10)
// ------------------------------------------------------------------------------------------------

async fn rules(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || exclude::list_rules(&*s.db().reader()?)).await?;
    Ok(Json(json!({"rules": v})))
}

#[derive(Deserialize)]
struct RuleBody {
    /// The rule line, or `type` + `value` (+ `action`) for the menus without syntax.
    rule: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    value: Option<String>,
    action: Option<String>,
    /// What happens to entries that are already there: `hide` (default) or `leave`.
    existing: Option<String>,
}

fn rule_line(b: &RuleBody) -> cortex_core::Result<String> {
    if let Some(r) = b.rule.as_deref().filter(|r| !r.trim().is_empty()) {
        return Ok(r.to_string());
    }
    let (Some(kind), Some(value)) = (b.kind.as_deref(), b.value.as_deref()) else {
        return Err(cortex_core::Error::Invalid(
            "rule is needed (or type and value)".into(),
        ));
    };
    let action = match b.action.as_deref() {
        None => exclude::Action::KeepOut,
        Some(a) => exclude::Action::from_name(a)
            .ok_or_else(|| cortex_core::Error::Invalid(format!("unknown action {a}")))?,
    };
    exclude::line_for(action, kind, value).map_err(|e| cortex_core::Error::Invalid(e.to_string()))
}

fn preview_of(conn: &Connection, line: &str) -> cortex_core::Result<Value> {
    let rule =
        exclude::parse(line.trim()).map_err(|e| cortex_core::Error::Invalid(e.to_string()))?;
    let p = exclude::preview(conn, &rule)?;
    Ok(json!({
        "rule": line.trim(), "action": rule.action.as_str(), "kind": rule.kind(), "parsed": rule.ast(),
        "records": p.records, "conversations": p.conversations, "approximate": p.approximate,
        "sentence": p.sentence(),
    }))
}

/// "This rule matches 1,204 existing entries in 37 conversations and will apply to everything
/// new." Nothing is stored. A syntax error is answered with its column in the message.
async fn rule_preview(AxState(s): St, Json(b): Json<RuleBody>) -> ApiResult<Json<Value>> {
    let v = blocking(move || preview_of(&*s.db().reader()?, &rule_line(&b)?)).await?;
    Ok(Json(v))
}

/// Save a rule. `existing = "hide"` (the default of 04 §10.3) queues the job that applies it to
/// the entries already there; `"leave"` only counts for what arrives.
async fn rule_add(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<RuleBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let hide = match b.existing.as_deref() {
        None | Some("hide") => true,
        Some("leave") => false,
        Some(o) => {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                format!("existing must be hide or leave, not {o}"),
            ))
        }
    };
    let s2 = s.clone();
    let v = blocking(move || {
        let line = rule_line(&b)?;
        write(&s2, |c, l| {
            let preview = preview_of(c, &line)?;
            let rule = exclude::add_rule(c, l, &line, "user", hide)?;
            let job = if hide && preview["records"].as_u64().unwrap_or(0) > 0 {
                Some(exclude::enqueue_apply(c, &rule.id, s2.now())?)
            } else {
                None
            };
            Ok(json!({"rule": rule, "preview": preview, "job": job}))
        })
    })
    .await?;
    s.wake_worker();
    s.emit("exclusion.changed", json!({"rule": v["rule"]["id"]}));
    Ok(Json(v))
}

#[derive(Deserialize)]
struct RulePatch {
    rule: Option<String>,
    enabled: Option<bool>,
}

/// Change the text of a rule and / or switch it on or off. What it hid stays hidden until
/// `bring-back`.
async fn rule_patch(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<RulePatch>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let rule = blocking(move || {
        write(&s2, |c, l| {
            if let Some(text) = b.rule.as_deref() {
                exclude::update_rule(c, l, &id, text)?;
            }
            if let Some(on) = b.enabled {
                exclude::set_enabled(c, l, &id, on)?;
            }
            exclude::get_rule(c, &id)
        })
    })
    .await?;
    s.emit("exclusion.changed", json!({"rule": rule.id}));
    Ok(Json(json!({"rule": rule})))
}

#[derive(Deserialize)]
struct DeleteQ {
    restore: Option<String>,
}

/// Remove a rule. `?restore=0` leaves what it hid hidden; by default those entries come back.
async fn rule_delete(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<DeleteQ>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let restore = !matches!(q.restore.as_deref(), Some("0" | "false"));
    let s2 = s.clone();
    let rid = id.clone();
    let back = blocking(move || {
        write(&s2, |c, l| {
            let b = exclude::delete_rule(c, l, &rid, restore)?;
            if b.restored + b.ai_restored > 0 {
                queue_chunks(c, s2.now())?;
            }
            Ok(b)
        })
    })
    .await?;
    s.wake_worker();
    s.emit("exclusion.changed", json!({"rule": id}));
    Ok(Json(json!({"deleted": true, "brought_back": back})))
}

/// "Bring these N entries back" for a rule that is switched off: up to 5,000 per call;
/// `remaining > 0` means call again.
async fn rule_bring_back(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let back = blocking(move || {
        write(&s2, |c, _| {
            let b = exclude::bring_back(c, &id, 5_000)?;
            if b.restored + b.ai_restored > 0 {
                queue_chunks(c, s2.now())?;
            }
            Ok(b)
        })
    })
    .await
    .map_err(|e| {
        if e.message.starts_with("Switch the rule off") {
            ApiError::new("CONFLICT", e.message)
        } else {
            e
        }
    })?;
    s.wake_worker();
    Ok(Json(to_json(&back)))
}

// ------------------------------------------------------------------------------------------------
// "Not mine" (04 §11)
// ------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct MarksQ {
    all: Option<String>,
}

async fn marks(AxState(s): St, Query(q): Query<MarksQ>) -> ApiResult<Json<Value>> {
    let all = matches!(q.all.as_deref(), Some("1" | "true"));
    let v = blocking(move || not_mine::list(&*s.db().reader()?, all)).await?;
    Ok(Json(json!({"marks": v})))
}

#[derive(Deserialize)]
struct MarkBody {
    /// `conv_…`, `rec_…`, `src_…` or `prj_…`.
    id: String,
}

/// "This isn't mine": the conversation (message, source, project) is hidden with everything
/// derived only from it; the text stays in the record and the mark can be undone.
async fn mark(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<MarkBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let out = blocking(move || {
        let scope = Scope::parse(&b.id)?;
        write(&s2, |c, l| not_mine::mark(c, l, &scope, "user"))
    })
    .await?;
    s.emit(
        "not_mine.changed",
        json!({"id": out.mark.scope_id, "marked": true}),
    );
    Ok(Json(to_json(&out)))
}

/// "Undo": `id` is the mark (`nmm_…`) or what was marked (`conv_…`, `rec_…`, `src_…`, `prj_…`).
async fn unmark(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let out = blocking(move || {
        write(&s2, |c, l| {
            let target = if id.starts_with("nmm_") {
                not_mine::list(c, false)?
                    .into_iter()
                    .find(|m| m.id == id)
                    .map(|m| m.scope_id)
                    .ok_or_else(|| cortex_core::Error::NotFound(id.clone()))?
            } else {
                id.clone()
            };
            let undone = not_mine::undo(c, l, &Scope::parse(&target)?)?;
            queue_chunks(c, s2.now())?;
            Ok(undone)
        })
    })
    .await?;
    s.wake_worker();
    s.emit(
        "not_mine.changed",
        json!({"id": out.mark.scope_id, "marked": false}),
    );
    Ok(Json(to_json(&out)))
}

#[cfg(test)]
#[allow(
    clippy::needless_pass_by_value,
    reason = "test helpers take ready-made bodies"
)]
mod tests {
    //! The hub's routes over a real Unix socket, as the CLI and the app's proxy use them. The record
    //! and the invented home live in a temporary folder; no worker runs, so queued jobs stay queued
    //! (what the jobs do is tested in `cortex-core/tests/hub.rs`).
    use crate::state::State;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use cortex_core::keys::KeySource;
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    struct Service {
        _dir: tempfile::TempDir,
        _rt: tokio::runtime::Runtime,
        sock: PathBuf,
        home: PathBuf,
        #[cfg_attr(
            not(target_os = "macos"),
            allow(dead_code, reason = "read by the macOS memory test")
        )]
        record: PathBuf,
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let t = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &t);
            } else {
                std::fs::copy(e.path(), t).unwrap();
            }
        }
    }

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../cortex-core/tests/fixtures/ingest")
    }

    /// A service with an invented home (two agent folders from the fixtures), or with no places.
    fn service(with_places: bool) -> Service {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        copy_dir(&fixtures().join("codex_cli"), &home.join(".codex"));
        copy_dir(
            &fixtures().join("gemini_cli/tmp"),
            &home.join(".gemini/tmp"),
        );
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        let folder = dir.path().join("rec");
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let uid = cortex_sys::uid();
        let roots = if with_places {
            Roots::under(&home)
        } else {
            Roots::none()
        };
        let state = Arc::new(State::new(record, "t".repeat(64), uid, roots));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let sock = dir.path().join("s.sock");
        assert!(sock.as_os_str().len() < 100, "socket path too long");
        let app = api::router(state.clone())
            .layer(axum::middleware::from_fn_with_state(state, api::uds_guard));
        {
            let _g = rt.enter();
            let uds = crate::local::bind(&sock).unwrap();
            rt.spawn(async move {
                let _ =
                    axum::serve(uds, app.into_make_service_with_connect_info::<api::Peer>()).await;
            });
        }
        Service {
            _dir: dir,
            _rt: rt,
            sock,
            home,
            record: folder,
        }
    }

    impl Service {
        fn call_as(
            &self,
            person: bool,
            method: &str,
            path: &str,
            body: Option<Value>,
        ) -> (u16, Value) {
            let r = client::request(
                &self.sock,
                method,
                path,
                body.as_ref(),
                person,
                Duration::from_secs(20),
            )
            .unwrap();
            (r.status, r.json())
        }
        fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
            self.call_as(true, method, path, body)
        }
        fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
            let (status, v) = self.call(method, path, body);
            assert_eq!(status, 200, "{method} {path}: {v}");
            v
        }
        fn source(&self, kind: &str) -> Value {
            self.ok("GET", "/api/sources", None)["sources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["kind"] == kind)
                .cloned()
                .unwrap()
        }
    }

    #[test]
    fn sources_scan_and_actions() {
        let s = service(true);
        let v = s.ok("GET", "/api/sources", None);
        assert_eq!(v["sources"], json!([]));
        assert_eq!(v["record_live"]["on"], false);
        assert_eq!(v["places"], json!({"known": true, "invented": false}));
        let v = s.ok("POST", "/api/sources/scan", Some(json!({})));
        assert_eq!(v["scan"]["found"].as_array().unwrap().len(), 2);
        for src in v["sources"].as_array().unwrap() {
            assert_eq!(src["status"], "discovered");
            assert_eq!(src["actions"], json!(["bring-in", "keep-out", "later"]));
            assert!(Path::new(src["path"].as_str().unwrap()).starts_with(&s.home));
            assert!(src["estimate"]["label"]
                .as_str()
                .unwrap()
                .contains("sessions"));
        }
        let codex = s.source("codex_cli")["id"].as_str().unwrap().to_string();
        let gemini = s.source("gemini_cli")["id"].as_str().unwrap().to_string();
        // an action the state does not allow: 409, nothing changes
        let (status, v) = s.call("POST", &format!("/api/sources/{codex}/pause"), None);
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("CONFLICT"))
        );
        let (status, v) = s.call("POST", &format!("/api/sources/{codex}/explode"), None);
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (400, Some("INVALID_ARGUMENT"))
        );
        let (status, _) = s.call("POST", "/api/sources/src_nope/bring-in", None);
        assert_eq!(status, 404);
        assert_eq!(s.call("GET", "/api/sources/src_nope", None).0, 404);
        // bring it in: queued with a job
        let v = s.ok("POST", &format!("/api/sources/{codex}/bring-in"), None);
        assert_eq!(v["source"]["status"], "queued");
        assert_eq!(v["source"]["actions"], json!(["pause", "cancel"]));
        let job = v["job"].as_str().unwrap().to_string();
        let jobs = s.ok("GET", "/api/jobs", None);
        assert!(jobs["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["id"] == job.as_str()
                && j["type"] == "import_path"
                && j["payload"]["source_id"] == codex.as_str()));
        let v = s.ok("POST", &format!("/api/sources/{codex}/pause"), None);
        assert_eq!(v["source"]["status"], "paused");
        let v = s.ok(
            "POST",
            &format!("/api/sources/{codex}/cancel"),
            Some(json!({"hide": false})),
        );
        assert_eq!(v["source"]["status"], "discovered");
        // later with a date, keep out with its rule
        let v = s.ok(
            "POST",
            &format!("/api/sources/{gemini}/later"),
            Some(json!({"later_until": 4_102_444_800_000_i64})),
        );
        assert_eq!(v["source"]["later_until"], 4_102_444_800_000_i64);
        let v = s.ok("POST", &format!("/api/sources/{gemini}/keep-out"), None);
        assert_eq!(v["source"]["status"], "kept_out");
        let rules = s.ok("GET", "/api/exclusions", None);
        assert_eq!(rules["rules"][0]["id"], v["rule"]);
        assert_eq!(rules["rules"][0]["rule"], "source:gemini_cli");
        // PATCH (07 §7): whose_words; a bad value is refused
        let v = s.ok(
            "PATCH",
            &format!("/api/sources/{codex}"),
            Some(json!({"whose_words": "mixed"})),
        );
        assert_eq!(v["whose_words"], "mixed");
        let (status, _) = s.call(
            "PATCH",
            &format!("/api/sources/{codex}"),
            Some(json!({"whose_words": "ours"})),
        );
        assert_eq!(status, 400);
        // "Add anything": a chosen folder becomes a source; notes are asked whose words they are
        let notes = fixtures().join("markdown/notes");
        let v = s.ok(
            "POST",
            "/api/sources",
            Some(json!({"path": notes, "kind": "markdown"})),
        );
        assert_eq!(
            (v["status"].as_str(), v["asks_whose"].as_bool()),
            (Some("discovered"), Some(true))
        );
        let id = v["id"].as_str().unwrap();
        let v = s.ok("POST", &format!("/api/sources/{id}/bring-in"), None);
        assert_eq!(v["source"]["status"], "awaiting_authorship");
        let (status, _) = s.call("POST", &format!("/api/sources/{id}/whose"), Some(json!({})));
        assert_eq!(status, 400);
        let v = s.ok(
            "POST",
            &format!("/api/sources/{id}/whose"),
            Some(json!({"whose": "others"})),
        );
        assert_eq!(
            (
                v["source"]["status"].as_str(),
                v["source"]["whose_words"].as_str()
            ),
            (Some("queued"), Some("others"))
        );
        assert_eq!(
            s.call(
                "POST",
                "/api/sources",
                Some(json!({"path": "/nowhere/at/all"}))
            )
            .0,
            404
        );
        assert_eq!(
            s.ok("GET", &format!("/api/sources/{id}"), None)["kind"],
            "markdown"
        );
    }

    #[test]
    fn a_service_without_places_scans_nothing() {
        let s = service(false);
        let (status, v) = s.call("POST", "/api/sources/scan", Some(json!({})));
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("FEATURE_DISABLED"))
        );
        assert!(v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("CORTEX_DISCOVERY_HOME"));
        let v = s.ok("GET", "/api/sources", None);
        assert_eq!(v["places"], json!({"known": false, "invented": false}));
        assert_eq!(s.ok("GET", "/api/downloads", None)["folder_known"], false);
        assert_eq!(
            s.ok("POST", "/api/downloads/scan", Some(json!({})))["arrivals"],
            json!([])
        );
    }

    #[test]
    fn exclusions_and_not_mine() {
        let s = service(true);
        let v = s.ok(
            "POST",
            "/api/exclusions/preview",
            Some(json!({"rule": "hide: source:telegram chat:\"Familie\""})),
        );
        assert_eq!(
            (v["action"].as_str(), v["records"].as_u64()),
            (Some("hide"), Some(0))
        );
        assert!(v["sentence"]
            .as_str()
            .unwrap()
            .starts_with("This rule matches no existing entries"));
        let (status, v) = s.call(
            "POST",
            "/api/exclusions/preview",
            Some(json!({"rule": "foldr:x"})),
        );
        assert_eq!(status, 400);
        assert!(v["error"]["message"].as_str().unwrap().contains("column 1"));
        assert_eq!(s.ok("GET", "/api/exclusions", None)["rules"], json!([]));
        // only the person decides what stays out
        let (status, v) = s.call_as(
            false,
            "POST",
            "/api/exclusions",
            Some(json!({"rule": "source:whatsapp"})),
        );
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("NEEDS_CONFIRMATION"))
        );
        let (status, _) = s.call_as(
            false,
            "POST",
            "/api/not-mine",
            Some(json!({"id": "conv_x"})),
        );
        assert_eq!(status, 409);
        assert_eq!(s.ok("GET", "/api/exclusions", None)["rules"], json!([]));
        // add, by line and by type + value
        let v = s.ok(
            "POST",
            "/api/exclusions",
            Some(json!({"rule": "source:whatsapp"})),
        );
        let id = v["rule"]["id"].as_str().unwrap().to_string();
        assert_eq!(
            (v["rule"]["action"].as_str(), v["job"].is_null()),
            (Some("keep-out"), true)
        );
        let v = s.ok(
            "POST",
            "/api/exclusions",
            Some(json!({"type": "folder", "value": "Journal/**", "action": "seal-only", "existing": "leave"})),
        );
        assert_eq!(v["rule"]["rule"], "seal-only: folder:Journal/**");
        assert_eq!(
            s.call(
                "POST",
                "/api/exclusions",
                Some(json!({"rule": "source:whatsapp"}))
            )
            .0,
            400
        );
        assert_eq!(
            s.call(
                "POST",
                "/api/exclusions",
                Some(json!({"rule": "x", "existing": "burn"}))
            )
            .0,
            400
        );
        assert_eq!(s.call("POST", "/api/exclusions", Some(json!({}))).0, 400);
        // bring back only once the rule is off
        let (status, _) = s.call("POST", &format!("/api/exclusions/{id}/bring-back"), None);
        assert_eq!(status, 409);
        let v = s.ok(
            "PATCH",
            &format!("/api/exclusions/{id}"),
            Some(json!({"enabled": false})),
        );
        assert_eq!(v["rule"]["enabled"], false);
        let v = s.ok("POST", &format!("/api/exclusions/{id}/bring-back"), None);
        assert_eq!(
            v,
            json!({"restored": 0, "ai_restored": 0, "still_hidden": 0, "remaining": 0})
        );
        let v = s.ok(
            "PATCH",
            &format!("/api/exclusions/{id}"),
            Some(json!({"rule": "hide: source:whatsapp", "enabled": true})),
        );
        assert_eq!(
            (v["rule"]["action"].as_str(), v["rule"]["enabled"].as_bool()),
            (Some("hide"), Some(true))
        );
        assert_eq!(
            s.ok("DELETE", &format!("/api/exclusions/{id}"), None)["deleted"],
            true
        );
        assert_eq!(
            s.call("DELETE", &format!("/api/exclusions/{id}"), None).0,
            404
        );
        assert_eq!(
            s.ok("GET", "/api/exclusions", None)["rules"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        // not mine
        assert_eq!(s.ok("GET", "/api/not-mine", None)["marks"], json!([]));
        assert_eq!(
            s.call("POST", "/api/not-mine", Some(json!({"id": "note_1"})))
                .0,
            400
        );
        assert_eq!(
            s.call(
                "DELETE",
                "/api/not-mine/conv_01JABCDEFGHJKMNPQRSTVWXYZ0",
                None
            )
            .0,
            404
        );
        assert_eq!(s.call("DELETE", "/api/not-mine/nmm_nope", None).0, 404);
        // a whole source can be marked and taken back
        s.ok("POST", "/api/sources/scan", Some(json!({})));
        let src = s.source("codex_cli")["id"].as_str().unwrap().to_string();
        let v = s.ok("POST", "/api/not-mine", Some(json!({"id": src})));
        assert_eq!(
            (v["already"].as_bool(), v["mark"]["scope"].as_str()),
            (Some(false), Some("source"))
        );
        let mark = v["mark"]["id"].as_str().unwrap().to_string();
        assert_eq!(
            s.ok("GET", "/api/not-mine", None)["marks"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let v = s.ok("DELETE", &format!("/api/not-mine/{mark}"), None);
        assert!(v["mark"]["undone_at"].is_i64());
        assert_eq!(s.ok("GET", "/api/not-mine", None)["marks"], json!([]));
        assert_eq!(
            s.ok("GET", "/api/not-mine?all=1", None)["marks"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn record_live_exports_and_downloads() {
        let s = service(true);
        // Record Live is off until switched on; off and on again is one gap
        assert_eq!(s.ok("GET", "/api/live", None)["on"], false);
        assert_eq!(
            s.ok("POST", "/api/live", Some(json!({"on": true})))["changed"],
            true
        );
        let v = s.ok("GET", "/api/live", None);
        assert_eq!(
            (v["on"].as_bool(), v["recording"].as_bool()),
            (Some(true), Some(true))
        );
        s.ok("POST", "/api/live", Some(json!({"on": false})));
        assert_eq!(s.ok("GET", "/api/live", None)["open_gap"]["reason"], "user");
        assert!(s.ok("POST", "/api/live", Some(json!({"on": true})))["gap_seconds"].is_i64());
        let gaps = s.ok("GET", "/api/live/gaps", None);
        assert_eq!(gaps["gaps"].as_array().unwrap().len(), 1);
        assert_eq!(gaps["gaps"][0]["reason"], "user");
        // export requests
        let v = s.ok("GET", "/api/exports/services", None);
        let names: Vec<&str> = v["services"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["service"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["chatgpt", "claude", "gemini"]);
        assert_eq!(
            s.ok("GET", "/api/exports", None),
            json!({"requests": [], "watch_downloads": false, "armed": false})
        );
        let v = s.ok("POST", "/api/exports", Some(json!({"service": "claude"})));
        assert_eq!(
            (v["already"].as_bool(), v["request"]["status"].as_str()),
            (Some(false), Some("waiting"))
        );
        assert!(v["service"]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://claude.ai/"));
        let id = v["request"]["id"].as_i64().unwrap();
        assert_eq!(
            s.ok("POST", "/api/exports", Some(json!({"service": "claude"})))["already"],
            true
        );
        assert_eq!(
            s.call("POST", "/api/exports", Some(json!({"service": "notion"})))
                .0,
            400
        );
        assert_eq!(s.ok("GET", "/api/exports", None)["armed"], true);
        assert_eq!(s.source("claude_export")["status"], "export_requested");
        // "I have the file": a wrong file is refused, the right one queues the import
        let wrong = fixtures().join("chatgpt_export/v2.zip");
        assert_eq!(
            s.call(
                "POST",
                &format!("/api/exports/{id}/file"),
                Some(json!({"path": wrong}))
            )
            .0,
            400
        );
        assert_eq!(
            s.call("POST", &format!("/api/exports/{id}/file"), Some(json!({})))
                .0,
            400
        );
        let v = s.ok("POST", &format!("/api/exports/{id}/cancel"), None);
        assert_eq!(v["request"]["status"], "cancelled");
        assert_eq!(
            s.call("POST", &format!("/api/exports/{id}/cancel"), None).0,
            409
        );
        assert_eq!(s.call("POST", "/api/exports/999/cancel", None).0, 404);
        let v = s.ok("POST", &format!("/api/exports/{id}/again"), None);
        let again = v["request"]["id"].as_i64().unwrap();
        assert_ne!(again, id);
        let right = fixtures().join("claude_export/data.zip");
        let v = s.ok(
            "POST",
            &format!("/api/exports/{again}/file"),
            Some(json!({"path": right})),
        );
        assert_eq!(v["request"]["status"], "matched");
        assert_eq!(s.source("claude_export")["status"], "queued");
        // the Downloads setting; a look at the (empty) invented Downloads folder finds nothing
        assert_eq!(s.ok("GET", "/api/downloads", None)["watch"], false);
        let v = s.ok("PUT", "/api/downloads", Some(json!({"watch": true})));
        assert_eq!(
            (
                v["watch"].as_bool(),
                v["armed"].as_bool(),
                v["folder_known"].as_bool()
            ),
            (Some(true), Some(true), Some(true))
        );
        assert_eq!(
            s.ok("POST", "/api/downloads/scan", Some(json!({})))["arrivals"],
            json!([])
        );
    }

    // the family's memory as macOS measures it (`phys_footprint`)
    #[cfg(target_os = "macos")]
    #[test]
    fn memory_lists_the_family_the_budgets_and_what_the_service_holds() {
        let s = service(false);
        let v = s.ok("GET", "/api/memory", None);
        assert_eq!(v["measured"], "phys_footprint");
        // no app runs on this record: the family is the service alone, in the background
        assert_eq!(v["state"], "background");
        let procs = v["processes"].as_array().unwrap();
        assert_eq!(procs.len(), 1, "{v}");
        assert_eq!(procs[0]["role"], "service");
        assert_eq!(procs[0]["pid"], std::process::id());
        let bytes = procs[0]["bytes"].as_u64().unwrap();
        assert!(bytes > 0);
        assert_eq!(v["total_bytes"], bytes);
        assert_eq!(v["limit_bytes"], 45 * 1024 * 1024);
        let budgets = v["budgets"].as_array().unwrap();
        assert_eq!(budgets[0]["id"], "background");
        assert!(budgets
            .iter()
            .any(|b| b["id"] == "load" && b["limit_bytes"] == 300 * 1024 * 1024));
        assert_eq!(v["external_models_shown"], true);
        assert!(v["external_models"].is_array());
        assert_eq!(v["service"]["pressure"], "normal");
        assert_eq!(v["service"]["caches"].as_array().unwrap().len(), 4);
        // the doctor's text is made from this answer
        let text = crate::mem::doctor_text(&v);
        assert!(text.starts_with("Memory (phys_footprint"), "{text}");
        assert!(text.contains("service"), "{text}");

        // the person can hide other programs' models (20 "Schema-Ergänzungen")
        {
            let home = cortex_core::paths::Home::resolve(Some(&s.record)).unwrap();
            let mk = cortex_core::keys::master_key(&home, &KeySource::File).unwrap();
            let key = cortex_core::keys::db_key(&mk, cortex_core::keys::DB_EPOCH);
            let db = cortex_core::db::Db::open(&home.db(), &key).unwrap();
            cortex_core::db::set_setting(
                &db.writer(),
                "ram.show_external_models",
                &json!(false),
                1,
            )
            .unwrap();
        }
        let v = s.ok("GET", "/api/memory", None);
        assert_eq!(v["external_models_shown"], false);
        assert_eq!(v["external_models"], json!([]));
    }

    #[test]
    fn the_pressure_stand_in_exists_only_for_a_development_service() {
        let s = service(false);
        // this test process is not a development service unless the variable says so
        let dev = std::env::var("CORTEX_DEV").is_ok_and(|v| v == "1");
        let (status, v) = s.call(
            "POST",
            "/api/memory/pressure",
            Some(json!({"level": "warn"})),
        );
        if dev {
            assert_eq!(status, 200, "{v}");
            assert_eq!(v["level"], "warn");
            let (status, _) = s.call("POST", "/api/memory/pressure", Some(json!({"level": "x"})));
            assert_eq!(status, 400);
        } else {
            assert_eq!(status, 404, "{v}");
            assert_eq!(
                s.ok("GET", "/api/memory", None)["service"]["pressure"],
                "normal"
            );
        }
    }
}
