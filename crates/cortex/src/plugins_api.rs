//! REST routes of the plugin API (02 §10, 07 §8.8; D-079). The person's routes; agents have none
//! (an agent cannot install, grant or switch a plugin).
//!
//! * `GET /api/plugins` — every plugin with its state, rights in plain words, and what the running
//!   ones registered (commands, views, tools, schedules, status-line notices)
//! * `POST /api/plugins/install` `{path}` — install or update from a folder (waits for the yes)
//! * `POST /api/plugins/{id}/grant` `{files_hash, la_proof}` — the person's yes (Touch ID in the
//!   app, D-069): the rights are granted and the plugin starts
//! * `POST /api/plugins/{id}/enable`, `POST /api/plugins/{id}/disable`
//! * `DELETE /api/plugins/{id}` — remove (its storage goes, what it wrote stays)
//! * `GET /api/plugins/commands` — commands of running plugins (command palette, launcher)
//! * `POST /api/plugins/{id}/commands/{cmd}` `{selection}` — run one
//! * `GET /api/plugins/{id}/views/{view}` — a view's HTML for the sandboxed frame
//!
//! Plugins start when they are first needed (a list, a command), never while the record is locked.
//! Each runs in its own sandboxed process (`cortex plugin-host`); a stop (memory, CPU, rate,
//! crash) switches it off and says so on the status line (event `plugin.stopped`).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use cortex_core::plugins::api::{self, Net, NetRequest, NetResponse};
use cortex_core::plugins::runtime::{Outcome, Runtime};
use cortex_core::plugins::{self, Plugin};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/plugins", get(list))
        .route("/api/plugins/install", post(install))
        .route("/api/plugins/commands", get(commands))
        .route("/api/plugins/{id}", delete(remove))
        .route("/api/plugins/{id}/grant", post(grant))
        .route("/api/plugins/{id}/enable", post(enable))
        .route("/api/plugins/{id}/disable", post(disable))
        .route("/api/plugins/{id}/commands/{cmd}", post(run_command))
        .route("/api/plugins/{id}/views/{view}", get(view))
}

/// The plugin processes of this service: `cortex plugin-host` of the same program.
fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        let exe = std::env::current_exe().unwrap_or_else(|_| "cortex".into());
        Runtime::new(exe, vec!["plugin-host".into()])
    })
}

/// `net.fetch`'s way out: one request, no redirects (a redirect could lead off the declared
/// domain), 10 s, at most 1 MB back.
struct Web;

impl Net for Web {
    fn fetch(&self, req: &NetRequest) -> cortex_core::Result<NetResponse> {
        use std::io::Read as _;
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(std::time::Duration::from_secs(10))
            .build();
        let mut r = agent.request(&req.method, &req.url);
        for (k, v) in &req.headers {
            r = r.set(k, v);
        }
        let resp = match req.body.as_deref() {
            Some(b) => r.send_string(b),
            None => r.call(),
        };
        let resp = match resp {
            Ok(x) | Err(ureq::Error::Status(_, x)) => x,
            Err(e) => {
                return Err(cortex_core::Error::Invalid(format!(
                    "CX-PLUGIN-005 network: {e}"
                )))
            }
        };
        let status = resp.status();
        let headers = resp
            .headers_names()
            .into_iter()
            .filter_map(|n| resp.header(&n).map(|v| (n.clone(), v.to_string())))
            .collect();
        let mut body = String::new();
        resp.into_reader()
            .take(1024 * 1024)
            .read_to_string(&mut body)?;
        Ok((status, headers, body))
    }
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

/// Settle an outcome: a stop switches the plugin off and tells the status line.
fn settle(s: &State, p: &Plugin, out: Outcome) -> cortex_core::Result<Value> {
    match out {
        Outcome::Done(v) => Ok(json!({"ok": true, "value": v})),
        Outcome::Failed(code, message) => {
            Ok(json!({"ok": false, "code": code, "message": message}))
        }
        Outcome::Stopped(stop) => {
            plugins::set_enabled(&s.db().writer(), &p.key, false, Some(stop.reason()))?;
            let sentence = stop.sentence(&p.manifest.name);
            s.emit(
                "plugin.stopped",
                json!({"plugin": p.key, "reason": stop.reason(), "message": sentence}),
            );
            Ok(json!({"ok": false, "stopped": stop.reason(), "message": sentence}))
        }
    }
}

fn dispatch(s: &State) -> impl Fn(&Plugin, &str, &Value) -> cortex_core::Result<Value> + '_ {
    move |p, m, a| api::dispatch(s.db(), s.clock(), &Web, p, m, a)
}

/// Start the plugin when it is enabled and not running.
fn ensure(s: &State, p: &Plugin) -> cortex_core::Result<Option<Value>> {
    if p.state != "enabled" || runtime().running(&p.key) {
        return Ok(None);
    }
    let code = plugins::script(p)?;
    let now = || s.now();
    let out = runtime().start(p, &code, &now, &dispatch(s))?;
    settle(s, p, out).map(Some)
}

/// Every enabled plugin runs (errors of one do not stop the others).
fn ensure_all(s: &State) -> cortex_core::Result<()> {
    let all = plugins::list(&*s.db().reader()?)?;
    for p in all {
        if let Err(e) = ensure(s, &p) {
            tracing::warn!(event = "plugin.start_failed", plugin = %p.key, error = %e);
        }
    }
    Ok(())
}

fn listed(s: &State) -> cortex_core::Result<Value> {
    ensure_all(s)?;
    let all = plugins::list(&*s.db().reader()?)?;
    Ok(Value::Array(
        all.into_iter()
            .map(|p| {
                let reg = runtime().registrations(&p.key);
                let mut v = serde_json::to_value(&p).unwrap_or(Value::Null);
                v["running"] = json!(reg.is_some());
                v["registered"] = serde_json::to_value(reg).unwrap_or(Value::Null);
                v
            })
            .collect(),
    ))
}

async fn list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || listed(&s)).await?;
    Ok(Json(json!({"plugins": v, "folder": "plugins"})))
}

#[derive(Deserialize)]
struct Install {
    path: String,
}

async fn install(AxState(s): St, Json(b): Json<Install>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let dir = plugins::dir_of(s.home().root());
        std::fs::create_dir_all(&dir)?;
        let w = s.db().writer();
        let out = plugins::install(&w, &dir, std::path::Path::new(&b.path), s.now())?;
        drop(w);
        // a changed plugin is off until the person says yes again
        if out.plugin.state != "enabled" {
            runtime().stop(&out.plugin.key);
        }
        Ok(out)
    })
    .await?;
    Ok(Json(json!({"installed": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Grant {
    files_hash: String,
}

async fn grant(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Grant>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let p = plugins::grant(&s.db().writer(), &id, &b.files_hash, s.now())?;
        let started = ensure(&s, &p)?;
        Ok(json!({"plugin": p, "started": started}))
    })
    .await?;
    Ok(Json(v))
}

async fn enable(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let p = plugins::set_enabled(&s.db().writer(), &id, true, None)?;
        let started = ensure(&s, &p)?;
        Ok(json!({"plugin": p, "started": started}))
    })
    .await?;
    Ok(Json(v))
}

async fn disable(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let p = plugins::set_enabled(&s.db().writer(), &id, false, Some("by_you"))?;
        runtime().stop(&p.key);
        Ok(json!({"plugin": p}))
    })
    .await?;
    Ok(Json(v))
}

async fn remove(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    blocking(move || {
        let p = plugins::get(&*s.db().reader()?, &id)?;
        runtime().stop(&p.key);
        plugins::remove(&s.db().writer(), &p.key)
    })
    .await?;
    Ok(Json(json!({"removed": true})))
}

/// The commands of running plugins, for the command palette and the launcher.
pub fn all_commands(s: &State) -> cortex_core::Result<Vec<Value>> {
    ensure_all(s)?;
    let names: std::collections::HashMap<String, String> = plugins::list(&*s.db().reader()?)?
        .into_iter()
        .map(|p| (p.key, p.manifest.name))
        .collect();
    let mut out = Vec::new();
    for (key, reg) in runtime().all() {
        for c in reg.commands {
            out.push(json!({"plugin": key, "plugin_name": names.get(&key), "id": c["id"], "title": c["title"]}));
        }
    }
    out.sort_by_key(|c| c["title"].as_str().unwrap_or("").to_lowercase());
    Ok(out)
}

/// The commands of plugins that already run (the launcher's key presses never start a process);
/// when none runs, the enabled ones are started in the background for the next key press.
pub fn running_commands(s: &Arc<State>) -> Vec<Value> {
    let all = runtime().all();
    if all.is_empty() {
        let s2 = s.clone();
        std::thread::spawn(move || {
            let _ = ensure_all(&s2);
        });
    }
    all.into_iter()
        .flat_map(|(key, reg)| {
            reg.commands.into_iter().map(move |c| {
                json!({"plugin": key, "plugin_name": key, "id": c["id"], "title": c["title"]})
            })
        })
        .collect()
}

async fn commands(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || all_commands(&s)).await?;
    Ok(Json(json!({"commands": v})))
}

/// Run a plugin's command (also the launcher's `> …`).
pub fn run(s: &State, id: &str, cmd: &str, selection: &[String]) -> cortex_core::Result<Value> {
    let p = plugins::get(&*s.db().reader()?, id)?;
    ensure(s, &p)?;
    let p = plugins::get(&*s.db().reader()?, id)?;
    if p.state != "enabled" {
        return Err(cortex_core::Error::Invalid(format!(
            "CX-PLUGIN-002 {} is switched off ({})",
            p.manifest.name,
            p.disabled_reason.as_deref().unwrap_or("waits for your yes")
        )));
    }
    let now = || s.now();
    let out = runtime().command(&p, cmd, selection, &now, &dispatch(s))?;
    settle(s, &p, out)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RunBody {
    selection: Vec<String>,
}

async fn run_command(
    AxState(s): St,
    Path((id, cmd)): Path<(String, String)>,
    body: Option<Json<RunBody>>,
) -> ApiResult<Json<Value>> {
    let selection = body.map(|b| b.0.selection).unwrap_or_default();
    let v = blocking(move || run(&s, &id, &cmd, &selection)).await?;
    Ok(Json(json!({"result": v})))
}

async fn view(AxState(s): St, Path((id, view)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let p = plugins::get(&*s.db().reader()?, &id)?;
        p.require("views")?;
        ensure(&s, &p)?;
        runtime()
            .registrations(&p.key)
            .and_then(|r| r.views.into_iter().find(|v| v["id"] == json!(view)))
            .ok_or_else(|| cortex_core::Error::NotFound(format!("view {view}")))
    })
    .await?;
    Ok(Json(json!({"view": v})))
}
