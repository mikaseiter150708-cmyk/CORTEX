//! The routes of the Set-Up screen and of Settings → AI agents (07 §2.12, §8.9; 08 §5.32):
//!
//! * `GET /api/agents/detect` — which AI agents are on this Mac, where their config lies, whether
//!   CORTEX is in it, whether the Claude Code hooks are installed, and the finished Set-Up version.
//!   Reads only.
//! * `POST /api/agents/{slug}/config/preview|apply|remove` `{transport}` — the MCP config writers of
//!   `cortex_tools::clients::config`: the diff, then the write with backup, read-back and a
//!   `config_installs` row. Apply and remove only for the person (app token or a terminal).
//! * `GET /api/agents/{slug}/snippet?transport=stdio|http` — Copy Config (HTTP makes a new client
//!   token, shown once).
//! * `POST /api/agents/{slug}/revoke` — Settings → Revoke: the next read asks again with Touch ID.
//! * `POST /api/setup/command` — the `cortex` command in `~/.local/bin` (the admin link in
//!   `/usr/local/bin` needs the shell's `osascript`, 07 §1.1).
//! * `PUT /api/settings/{key}` `{value}` — the few settings the pages write directly (now only
//!   `setup.completed_version`, 07 §8.9 point 5).
//! * `POST /api/tutorial` `{on}` — the tutorial's demo record (08 §5.17): not built yet, says so.
//!
//! **Which home.** Everything is looked up under the service's discovery roots
//! (`cortex_core::discover::Roots`): the person's home for the real service, the invented
//! `CORTEX_DISCOVERY_HOME` for a development or test service, and **nothing** for a development
//! service without one (`CORTEX_DEV=1`) — then no agent is found and apply refuses. So a development
//! or test service never reads or writes the person's real configuration.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path as AxPath, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_tools::clients::{self, config};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes (behind the lock guard: they read and write the record's settings).
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/agents/detect", get(detect))
        .route("/api/agents/{slug}/config/{action}", post(config_route))
        .route("/api/agents/{slug}/snippet", get(snippet))
        .route("/api/agents/{slug}/revoke", post(revoke))
        .route("/api/setup/command", post(command))
        .route("/api/tutorial", post(tutorial))
        .merge(crate::forget_api::routes())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
}

fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(ApiError::new(
            "NEEDS_CONFIRMATION",
            "only you can change an agent's configuration",
        )
        .hint("Use the Set-Up screen or run the command in your own terminal."))
    }
}

fn config_err(e: &config::ConfigError) -> ApiError {
    use config::ConfigError as E;
    let code = match e {
        E::UnknownClient(_) => "NOT_FOUND",
        E::NoHttp(_) | E::Unreadable(_) => "INVALID_ARGUMENT",
        E::Changed | E::Absent => "CONFLICT",
        E::Io(_) | E::Restored(_) => "INTERNAL",
    };
    ApiError::new(code, e.to_string())
}

/// The home the service may look in, and whether it is an invented one.
fn base(s: &State) -> (Option<PathBuf>, bool) {
    let r = s.roots();
    (r.base.clone(), r.invented)
}

fn no_home() -> ApiError {
    ApiError::new(
        "FEATURE_DISABLED",
        "this service has no home folder to set agents up in",
    )
    .hint("A development service looks only at CORTEX_DISCOVERY_HOME; set it to an invented home.")
}

/// The folder whose presence says the agent is installed (07 §2.12 "erkannt an"), relative to the
/// home; apps are looked for under `<home>/Applications` only, never in the system's folders for a
/// development or test service.
fn markers(slug: &str) -> &'static [&'static str] {
    match slug {
        "claude-code" => &[".claude"],
        "claude-desktop" => &[
            "Library/Application Support/Claude",
            "Applications/Claude.app",
        ],
        "codex" => &[".codex"],
        "gemini-cli" => &[".gemini/settings.json"],
        "antigravity" => &[".gemini/antigravity", "Applications/Antigravity.app"],
        "cursor" => &[".cursor", "Applications/Cursor.app"],
        "windsurf" => &[".codeium/windsurf", "Applications/Windsurf.app"],
        "vscode" => &[
            "Library/Application Support/Code",
            "Applications/Visual Studio Code.app",
        ],
        _ => &[],
    }
}

/// System app folders, looked at only for the person's own service.
fn app_marker(slug: &str) -> Option<&'static str> {
    match slug {
        "claude-desktop" => Some("/Applications/Claude.app"),
        "antigravity" => Some("/Applications/Antigravity.app"),
        "cursor" => Some("/Applications/Cursor.app"),
        "windsurf" => Some("/Applications/Windsurf.app"),
        "vscode" => Some("/Applications/Visual Studio Code.app"),
        _ => None,
    }
}

/// Program names running now (`ps`), only for the person's own service.
fn running_programs() -> Vec<String> {
    // Windows: the process list, program names without `.exe` (D-104)
    #[cfg(windows)]
    {
        cortex_sys::win::processes()
            .into_iter()
            .map(|(_, _, name)| {
                name.strip_suffix(".exe")
                    .map_or_else(|| name.clone(), str::to_string)
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("/bin/ps")
            .args(["-Axo", "comm="])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter_map(|l| l.trim().rsplit('/').next().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn display_name(slug: &str) -> String {
    clients::known_by_slug(slug).map_or_else(|| slug.to_string(), |k| k.display_name)
}

/// The Claude Code settings file the hooks go into, under the home looked at (07 §3.8).
fn hooks_settings(s: &State, home: &Path) -> PathBuf {
    s.roots()
        .agents
        .iter()
        .find(|a| a.kind == "claude_code")
        .and_then(|a| a.path.parent().map(|p| p.join("settings.json")))
        .unwrap_or_else(|| home.join(".claude/settings.json"))
}

/// `GET /api/agents/detect`.
async fn detect(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || {
            let (home, invented) = base(&s);
            let completed =
                cortex_core::db::get_setting(&*s.db().reader()?, "setup.completed_version")?
                    .and_then(|v| v.as_str().map(str::to_string));
            let Some(home) = home else {
                return Ok(json!({"home": "", "invented": false, "agents": [],
                    "hooks": {"available": false, "installed": false, "settings": ""},
                    "setup": {"completed_version": completed}}));
            };
            let programs = if invented {
                Vec::new()
            } else {
                running_programs()
            };
            let mut agents = Vec::new();
            for t in config::targets() {
                let path = home.join(t.rel_path);
                let mut found_by = markers(t.slug)
                    .iter()
                    .find(|m| home.join(m).exists())
                    .map(|m| format!("~/{m} exists"));
                if found_by.is_none() && !invented {
                    found_by = app_marker(t.slug)
                        .filter(|a| Path::new(a).exists())
                        .map(str::to_string);
                }
                if found_by.is_none() && path.exists() {
                    found_by = Some(format!("~/{} exists", t.rel_path));
                }
                let connected = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| config::current_block(&t, &text).ok().flatten())
                    .is_some();
                let running = clients::known_by_slug(t.slug)
                    .is_some_and(|k| k.exe.iter().any(|e| programs.iter().any(|p| p == e)));
                agents.push(json!({
                    "slug": t.slug, "name": display_name(t.slug), "found": found_by.is_some(),
                    "found_by": found_by.unwrap_or_default(), "config_path": path,
                    "connected": connected, "running": running,
                }));
            }
            let settings = hooks_settings(&s, &home);
            let bin = crate::hooks_install::default_bin(s.home());
            let installed = crate::hooks_install::read(&settings).is_ok_and(|(_, v)| {
                crate::hooks_install::status(&v, &bin)
                    .iter()
                    .all(|(e, st)| {
                        *st == crate::hooks_install::EventState::Installed || *e == "pre-tool"
                    })
            });
            let claude = agents
                .iter()
                .any(|a| a["slug"] == "claude-code" && a["found"] == true);
            Ok(json!({
                "home": home, "invented": invented, "agents": agents,
                "hooks": {"available": claude, "installed": installed, "settings": settings},
                "setup": {"completed_version": completed},
            }))
        })
        .await?,
    ))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ConfigBody {
    transport: Option<String>,
    /// remove: take the block out even when the person changed it
    force: bool,
}

/// The stable binary every config points to (07 §1.1): `<record>/bin/cortex`, written out.
fn bin(s: &State) -> String {
    crate::hooks_install::default_bin(s.home())
        .to_string_lossy()
        .into_owned()
}

/// The transport of a request; HTTP gets a new client token when `issue` (apply, Copy Config) and a
/// placeholder for a preview.
fn transport(
    s: &State,
    slug: &str,
    name: Option<&str>,
    issue: bool,
) -> ApiResult<config::Transport> {
    match name.unwrap_or("stdio") {
        "stdio" => Ok(config::Transport::Stdio),
        "http" => {
            let token = if issue {
                let w = s.db().writer();
                let c = match clients::by_slug(&w, slug).map_err(tool_err)? {
                    Some(c) => c,
                    None => {
                        let k = clients::known_by_slug(slug).ok_or_else(|| {
                            ApiError::new("NOT_FOUND", format!("unknown agent {slug}"))
                        })?;
                        let id = clients::Identity {
                            slug: k.slug.clone(),
                            display_name: k.display_name.clone(),
                            vendor: Some(k.vendor.clone()),
                            locality: k.locality.clone(),
                            fingerprint: format!("token:{}", k.slug),
                            ui_control: k.ui_control,
                        };
                        clients::upsert(&w, &id, "mcp", s.now()).map_err(tool_err)?
                    }
                };
                clients::issue_token(&w, &c.id, "Copy Config", s.now()).map_err(tool_err)?
            } else {
                "ctx_…".into()
            };
            Ok(config::Transport::Http {
                port: s.api_port(),
                token,
            })
        }
        _ => Err(ApiError::new(
            "INVALID_ARGUMENT",
            "transport is stdio or http",
        )),
    }
}

fn tool_err(e: cortex_tools::ToolError) -> ApiError {
    let code = match e.code {
        "NOT_FOUND" => "NOT_FOUND",
        "INVALID_ARGUMENT" => "INVALID_ARGUMENT",
        _ => "INTERNAL",
    };
    ApiError::new(code, e.message)
}

/// `POST /api/agents/{slug}/config/{preview|apply|remove}`.
async fn config_route(
    AxState(s): St,
    AxPath((slug, action)): AxPath<(String, String)>,
    headers: HeaderMap,
    body: Option<Json<ConfigBody>>,
) -> ApiResult<Json<Value>> {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    if !matches!(action.as_str(), "preview" | "apply" | "remove") {
        return Err(ApiError::new(
            "NOT_FOUND",
            format!("unknown action {action}"),
        ));
    }
    if action != "preview" {
        person(&headers)?;
    }
    Ok(Json(
        blocking(move || {
            let (home, invented) = base(&s);
            let home = home.ok_or_else(no_home)?;
            let t = config::target(&slug).map_err(|e| config_err(&e))?;
            let path = home.join(t.rel_path);
            let backups = s.home().root().join("backups/config");
            let now = s.now();
            if action == "remove" {
                let expected = config::installed_hash(&*s.db().reader()?, &slug, &path)
                    .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
                let plan = config::plan_remove(&slug, &path, expected.as_deref(), b.force)
                    .map_err(|e| config_err(&e))?;
                let applied = config::apply(&plan, &backups, now).map_err(|e| config_err(&e))?;
                config::record_removal(&s.db().writer(), &slug, &path, now)
                    .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
                return Ok(json!({"path": path, "removed": true, "backup": applied.backup, "diff": plan.diff}));
            }
            let tr = transport(&s, &slug, b.transport.as_deref(), action == "apply")?;
            let plan = config::plan_add(&slug, &path, &bin(&s), &tr).map_err(|e| config_err(&e))?;
            let changed = plan.before != plan.after;
            if action == "preview" {
                return Ok(json!({"path": path, "diff": plan.diff, "changed": changed, "existed": plan.existed}));
            }
            let backup = if changed {
                let applied = config::apply(&plan, &backups, now).map_err(|e| config_err(&e))?;
                config::record_install(&s.db().writer(), &plan, &applied, now)
                    .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
                applied.backup
            } else {
                None
            };
            let running = !invented
                && clients::known_by_slug(&slug).is_some_and(|k| {
                    let p = running_programs();
                    k.exe.iter().any(|e| p.iter().any(|x| x == e))
                });
            let restart = running.then(|| format!("Restart {} to connect.", display_name(&slug)));
            Ok(json!({"path": path, "applied": true, "changed": changed, "backup": backup, "restart": restart}))
        })
        .await?,
    ))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SnippetQuery {
    transport: Option<String>,
}

/// `GET /api/agents/{slug}/snippet?transport=`.
async fn snippet(
    AxState(s): St,
    AxPath(slug): AxPath<String>,
    Query(q): Query<SnippetQuery>,
) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || {
            let tr = transport(&s, &slug, q.transport.as_deref(), true)?;
            let text = config::snippet(&slug, &bin(&s), &tr).map_err(|e| config_err(&e))?;
            let (format, target) = if slug == "claude-code" {
                ("shell".to_string(), "terminal".to_string())
            } else {
                let t = config::target(&slug).map_err(|e| config_err(&e))?;
                let f = match t.format {
                    config::Format::Toml => "toml",
                    config::Format::Jsonc => "jsonc",
                    config::Format::Json => "json",
                };
                (f.to_string(), format!("~/{}", t.rel_path))
            };
            Ok(json!({"snippet": text, "format": format, "target": target}))
        })
        .await?,
    ))
}

/// `POST /api/agents/{slug}/revoke`.
async fn revoke(
    AxState(s): St,
    AxPath(slug): AxPath<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || {
            let w = s.db().writer();
            let c = clients::by_slug(&w, &slug)
                .map_err(tool_err)?
                .ok_or_else(|| ApiError::new("NOT_FOUND", format!("no agent {slug}")))?;
            cortex_tools::approval::revoke(&w, &c.id).map_err(tool_err)?;
            let tokens = clients::revoke_tokens(&w, &c.id, s.now()).map_err(tool_err)?;
            Ok(json!({"client": slug, "approval": "revoked", "tokens_revoked": tokens}))
        })
        .await?,
    ))
}

/// `POST /api/setup/command`: `<home>/.local/bin/cortex` → the stable `<record>/bin/cortex`.
async fn command(AxState(s): St, headers: HeaderMap) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || {
            let (home, _) = base(&s);
            let home = home.ok_or_else(no_home)?;
            let stable = crate::hooks_install::default_bin(s.home());
            command_link(&home, &stable)
        })
        .await?,
    ))
}

/// Windows (D-104): no links; the installer's folder holds `cortex.exe`, and the answer says
/// whether that folder is on the PATH.
#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "the same answer shape as the Mac's, which can fail"
)]
fn command_link(_home: &Path, stable: &Path) -> Result<Value, ApiError> {
    let dir = stable.parent().unwrap_or(stable);
    let on_path = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|p| p.as_path() == dir));
    Ok(json!({"path": stable, "target": stable,
              "hint": (!on_path).then_some("Add the CORTEX program folder to your PATH to type `cortex` anywhere.")}))
}

#[cfg(unix)]
fn command_link(home: &Path, stable: &Path) -> Result<Value, ApiError> {
    let stable = stable.to_path_buf();
    {
        {
            let io = |e: std::io::Error| ApiError::new("INTERNAL", e.to_string());
            if std::fs::symlink_metadata(&stable).is_err() {
                // the app keeps this link (07 §1.1); a service started without the app makes it
                if let Some(p) = stable.parent() {
                    std::fs::create_dir_all(p).map_err(io)?;
                }
                let exe = std::env::current_exe().map_err(io)?;
                std::os::unix::fs::symlink(exe, &stable).map_err(io)?;
            }
            let dir = home.join(".local/bin");
            std::fs::create_dir_all(&dir).map_err(io)?;
            let link = dir.join("cortex");
            match std::fs::read_link(&link) {
                Ok(t) if t == stable => {}
                Ok(_) => {
                    std::fs::remove_file(&link).map_err(io)?;
                    std::os::unix::fs::symlink(&stable, &link).map_err(io)?;
                }
                Err(_) if link.exists() => {
                    return Err(ApiError::new(
                        "CONFLICT",
                        format!("{} is a file that is not CORTEX's", link.display()),
                    ))
                }
                Err(_) => std::os::unix::fs::symlink(&stable, &link).map_err(io)?,
            }
            let on_path = std::env::var("PATH")
                .unwrap_or_default()
                .split(':')
                .any(|p| Path::new(p) == dir);
            Ok(json!({"path": link, "target": stable,
                      "hint": (!on_path).then_some("Add ~/.local/bin to your PATH to type `cortex` anywhere.")}))
        }
    }
}

#[derive(Deserialize)]
struct TutorialBody {
    on: bool,
}

/// `POST /api/tutorial` `{on}` (person only): the tutorial's demo record (08 §5.17,
/// `crate::tutorial`). On: every door sees the demo record until off; the person's record is not
/// touched meanwhile.
async fn tutorial(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<TutorialBody>,
) -> ApiResult<Json<Value>> {
    if !crate::caller::person(&headers) {
        return Err(ApiError::new(
            "NEEDS_CONFIRMATION",
            "only you can start or leave the tutorial",
        )
        .hint("Use Learn → Tutorial in the app."));
    }
    let s2 = s.clone();
    let on = b.on;
    blocking(move || {
        if on {
            s2.start_tutorial()?;
        } else {
            s2.stop_tutorial();
        }
        Ok(())
    })
    .await?;
    s.emit("tutorial.state", json!({"on": on}));
    // the first read of the record now shown should not pay for its index
    let s3 = s.clone();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = crate::recall_api::warm(&s3) {
            tracing::warn!(event = "recall.warm_failed", error = %e);
        }
    });
    let (entries, entry): (i64, Value) = if on {
        let s2 = s.clone();
        blocking(move || {
            let r = s2.db().reader()?;
            let n = r
                .query_row("SELECT count(*) FROM records", [], |x| x.get(0))
                .map_err(cortex_core::Error::from)?;
            let e =
                cortex_core::db::get_setting(&r, "tutorial.correct_entry")?.unwrap_or(Value::Null);
            // the entry as it stands now: a tutorial done before left newer versions of it (step 4
            // and its Undo are amends), and only the current version can be corrected again
            let e = match e.as_str() {
                Some(id) => r
                    .query_row(
                        "WITH RECURSIVE v(id) AS (SELECT ?1 UNION SELECT x.id FROM records x JOIN v ON x.version_of = v.id)
                         SELECT r.id FROM records r JOIN v ON v.id = r.id WHERE r.is_current = 1 LIMIT 1",
                        [id],
                        |x| x.get::<_, String>(0),
                    )
                    .map_or(e.clone(), Value::from),
                None => e,
            };
            Ok((n, e))
        })
        .await?
    } else {
        (0, Value::Null)
    };
    Ok(Json(if on {
        json!({"on": true, "record": crate::tutorial::LABEL, "entries": entries, "correct_entry": entry})
    } else {
        json!({"on": false})
    }))
}

#[cfg(test)]
mod tests {
    //! The routes over a real Unix socket against an invented home under `target/su-tests/`.
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test code"
    )]
    use super::*;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use cortex_core::keys::KeySource;
    use std::time::Duration;

    struct Svc {
        dir: tempfile::TempDir,
        _rt: tokio::runtime::Runtime,
        sock: PathBuf,
        state: Arc<State>,
    }

    fn start(roots: impl FnOnce(&Path) -> Roots) -> Svc {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/su-tests");
        std::fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("s")
            .tempdir_in(std::fs::canonicalize(base).unwrap())
            .unwrap();
        let folder = dir.path().join("rec");
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let uid = cortex_sys::uid();
        let state = Arc::new(State::new(record, "t".repeat(64), uid, roots(dir.path())));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let sock = dir.path().join("s.sock");
        let app = api::router(state.clone()).layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::uds_guard::<State>,
        ));
        {
            let _g = rt.enter();
            let l = crate::local::bind(&sock).unwrap();
            rt.spawn(async move {
                let _ =
                    axum::serve(l, app.into_make_service_with_connect_info::<api::Peer>()).await;
            });
        }
        Svc {
            dir,
            _rt: rt,
            sock,
            state,
        }
    }

    impl Svc {
        #[allow(clippy::needless_pass_by_value, reason = "test calls pass literals")]
        fn call(&self, m: &str, p: &str, b: Option<Value>, tty: bool) -> (u16, Value) {
            let r = client::request(&self.sock, m, p, b.as_ref(), tty, Duration::from_secs(20))
                .unwrap();
            (r.status, r.json())
        }
    }

    fn invented(d: &Path) -> Roots {
        let mut r = Roots::under(&d.join("home"));
        r.invented = true;
        r
    }

    #[test]
    fn detect_preview_apply_and_remove_stay_in_the_invented_home() {
        let s = start(invented);
        let home = s.dir.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        std::fs::write(
            home.join(".cursor/mcp.json"),
            "{\"mcpServers\": {\"other\": {\"command\": \"x\"}}}\n",
        )
        .unwrap();
        let (st, d) = s.call("GET", "/api/agents/detect", None, false);
        assert_eq!(st, 200, "{d}");
        assert_eq!(d["invented"], true);
        assert_eq!(d["home"], home.to_string_lossy().as_ref());
        let agent = |v: &Value, slug: &str| {
            v["agents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["slug"] == slug)
                .cloned()
                .unwrap()
        };
        let cc = agent(&d, "claude-code");
        assert_eq!(
            (cc["found"].as_bool(), cc["found_by"].as_str()),
            (Some(true), Some("~/.claude exists"))
        );
        assert_eq!(cc["name"], "Claude Code");
        assert_eq!(agent(&d, "cursor")["found"], true);
        assert_eq!(agent(&d, "codex")["found"], false);
        for a in d["agents"].as_array().unwrap() {
            assert!(
                a["config_path"]
                    .as_str()
                    .unwrap()
                    .starts_with(home.to_str().unwrap()),
                "{a}"
            );
            assert_eq!(a["running"], false, "no process check for an invented home");
        }
        assert_eq!(d["hooks"]["available"], true);
        assert_eq!(d["hooks"]["installed"], false);
        assert!(d["hooks"]["settings"]
            .as_str()
            .unwrap()
            .starts_with(home.to_str().unwrap()));
        assert_eq!(d["setup"]["completed_version"], Value::Null);
        // preview changes nothing on disk
        let before = std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap();
        let (st, p) = s.call(
            "POST",
            "/api/agents/cursor/config/preview",
            Some(json!({"transport": "stdio"})),
            false,
        );
        assert_eq!(st, 200, "{p}");
        assert_eq!(
            (p["changed"].as_bool(), p["existed"].as_bool()),
            (Some(true), Some(true))
        );
        assert!(p["diff"].as_str().unwrap().contains('+'), "{p}");
        assert_eq!(
            std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap(),
            before
        );
        // apply only for the person
        let (st, e) = s.call(
            "POST",
            "/api/agents/cursor/config/apply",
            Some(json!({"transport": "stdio"})),
            false,
        );
        assert_eq!(
            (st, e["error"]["code"].as_str()),
            (409, Some("NEEDS_CONFIRMATION"))
        );
        let (st, a) = s.call(
            "POST",
            "/api/agents/cursor/config/apply",
            Some(json!({"transport": "stdio"})),
            true,
        );
        assert_eq!(st, 200, "{a}");
        assert_eq!(a["applied"], true);
        assert!(a["backup"]
            .as_str()
            .unwrap()
            .replace('\\', "/")
            .contains("backups/config/cursor"));
        assert_eq!(a["restart"], Value::Null);
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap())
                .unwrap();
        assert!(
            after["mcpServers"]["other"].is_object(),
            "the other server stays"
        );
        assert!(after["mcpServers"]["cortex"]["command"]
            .as_str()
            .unwrap()
            .ends_with(if cfg!(windows) { ".exe" } else { "/bin/cortex" }));
        let (_, d) = s.call("GET", "/api/agents/detect", None, false);
        assert_eq!(agent(&d, "cursor")["connected"], true);
        // a second apply changes nothing
        let (_, a) = s.call(
            "POST",
            "/api/agents/cursor/config/apply",
            Some(json!({})),
            true,
        );
        assert_eq!(a["changed"], false);
        // remove takes out exactly the block CORTEX wrote
        let (st, r) = s.call(
            "POST",
            "/api/agents/cursor/config/remove",
            Some(json!({})),
            true,
        );
        assert_eq!(st, 200, "{r}");
        let left: Value =
            serde_json::from_str(&std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap())
                .unwrap();
        assert!(left["mcpServers"]["cortex"].is_null() && left["mcpServers"]["other"].is_object());
        // snippets
        let (_, sn) = s.call(
            "GET",
            "/api/agents/claude-code/snippet?transport=stdio",
            None,
            false,
        );
        assert!(sn["snippet"]
            .as_str()
            .unwrap()
            .starts_with("claude mcp add --scope user --transport stdio cortex"));
        assert_eq!(sn["format"], "shell");
        let (_, sn) = s.call(
            "GET",
            "/api/agents/cursor/snippet?transport=http",
            None,
            false,
        );
        assert!(sn["snippet"].as_str().unwrap().contains("ctx_"), "{sn}");
        assert_eq!(sn["target"], "~/.cursor/mcp.json");
        let (st, _) = s.call("GET", "/api/agents/nope/snippet", None, false);
        assert_eq!(st, 404);
        // the command, the setting, the tutorial
        let (st, c) = s.call("POST", "/api/setup/command", Some(json!({})), true);
        assert_eq!(st, 200, "{c}");
        // the Mac links ~/.local/bin/cortex; Windows names the installed program (D-104)
        #[cfg(unix)]
        assert_eq!(
            std::fs::read_link(home.join(".local/bin/cortex")).unwrap(),
            s.dir.path().join("rec/bin/cortex")
        );
        #[cfg(windows)]
        assert!(
            std::path::Path::new(c["path"].as_str().unwrap())
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
            "{c}"
        );
        let (st, _) = s.call(
            "PUT",
            "/api/settings/setup.completed_version",
            Some(json!({"value": "0.4.0"})),
            true,
        );
        assert_eq!(st, 200);
        let (_, d) = s.call("GET", "/api/agents/detect", None, false);
        assert_eq!(d["setup"]["completed_version"], "0.4.0");
        let (st, _) = s.call(
            "PUT",
            "/api/settings/security.strict",
            Some(json!({"value": "x"})),
            true,
        );
        // security settings are not in the settings registry (ship_api::KEYS): never written here
        assert_eq!(st, 404);
        // the tutorial: only the person; on = the demo record, off = the person's record again
        let (st, _) = s.call("POST", "/api/tutorial", Some(json!({"on": true})), false);
        assert_eq!(st, 409, "not for a script");
        let (_, before) = s.call("GET", "/api/status", None, false);
        let (st, t) = s.call("POST", "/api/tutorial", Some(json!({"on": true})), true);
        assert_eq!(st, 200, "{t}");
        assert_eq!(t["record"], crate::tutorial::LABEL);
        assert!(t["entries"].as_i64().unwrap() > 1_000, "{t}");
        assert!(
            t["correct_entry"].as_str().unwrap().starts_with("rec_"),
            "{t}"
        );
        assert!(s.dir.path().join("rec/tutorial").is_dir());
        let (_, during) = s.call("GET", "/api/status", None, false);
        assert_ne!(during["counts"]["records"], before["counts"]["records"]);
        assert_eq!(
            s.call("POST", "/api/tutorial", Some(json!({"on": false})), true)
                .1["on"],
            false
        );
        let (_, after) = s.call("GET", "/api/status", None, false);
        assert_eq!(
            after["counts"], before["counts"],
            "the person's record is back, untouched"
        );
    }

    /// Spec 08 test 46: the tutorial's steps 1–6 run on the demo record and the person's record stays
    /// as it was (the length of its ledger). The steps that write go through the tool door the
    /// window's own AI uses (step 2 the table builder, 4 the correction, 5 the folder merge, 6 the
    /// notes) and are undone the way the banner's Undo does it; steps 1 and 3 only read (the window's
    /// period and highlight, an Ask). The demo record's ledger grows, the person's does not.
    #[test]
    fn t08_46_tutorial_steps_change_only_the_demo_record() {
        let s = start(invented);
        let ledger = |s: &Svc| -> i64 {
            s.state
                .db()
                .reader()
                .unwrap()
                .query_row("SELECT count(*) FROM ledger_entries", [], |r| r.get(0))
                .unwrap()
        };
        let mine = ledger(&s);
        let (st, t) = s.call("POST", "/api/tutorial", Some(json!({"on": true})), true);
        assert_eq!(st, 200, "{t}");
        let demo_before = ledger(&s);
        let tool = |name: &str, args: Value| -> Value {
            let (st, v) = s.call(
                "POST",
                &format!("/api/tools/{name}?client=app"),
                Some(args),
                true,
            );
            assert_eq!(st, 200, "{name}: {v}");
            v
        };
        let undo = |v: &Value| {
            if let Some(a) = v["undo"].as_str() {
                tool("undo", json!({"action": a}));
            }
        };
        // 1 "Show me everything about my thesis from last spring": a search of the record (the
        //   window lights the hits and sets the period itself)
        let (st, hits) = s.call("GET", "/api/search/nums?q=thesis", None, false);
        assert_eq!(st, 200, "{hits}");
        // 2 "Make a table of projects by month": the table builder, both axes set
        let table = tool(
            "build_table",
            json!({"across": "time:month", "down": "project", "form": "table"}),
        );
        assert!(table.is_object(), "{table}");
        undo(&table);
        // 3 "When did I first raise this idea?": an Ask, read only
        let (st, a) = s.call(
            "POST",
            "/api/ask",
            Some(json!({"question": "When did I first raise the chapbook?", "client": "app"})),
            true,
        );
        assert_eq!(st, 200, "{a}");
        // 4 "This is wrong, it should say 400, not 4,000": the entry open in the inspector
        let entry = t["correct_entry"].as_str().unwrap().to_string();
        let fix = tool(
            "edit_entry",
            json!({"id": entry, "text": "The first print run of the chapbook is 400 copies.", "reason": "4,000 → 400"}),
        );
        assert!(fix["undo"].is_string(), "{fix}");
        // 5 "These two folders are the same project": the two the window points at
        let merged = tool(
            "merge_folders",
            json!({"a": "window:first", "b": "window:second"}),
        );
        assert!(merged["undo"].is_string(), "{merged}");
        // 6 "Bring my notes up to date": an estimate without tokens or cost, the yes the window
        //   gives for the person's own sentence, then the note writer (No AI) refreshes the thesis
        //   project's note, naming the entries its new version came from
        let ask = tool("refresh_stale_notes", json!({"limit": 25}));
        assert_eq!(ask["status"], "needs_confirmation", "{ask}");
        assert_eq!(ask["estimate"]["tokens_in"], 0, "{ask}");
        let cfm = ask["confirm"].as_str().unwrap().to_string();
        let (st, y) = s.call(
            "POST",
            &format!("/api/agents/confirmations/{cfm}"),
            Some(json!({"run": true})),
            true,
        );
        assert_eq!(st, 200, "{y}");
        let notes = tool(
            "refresh_stale_notes",
            json!({"limit": 25, "confirm_token": cfm}),
        );
        let up = notes["updated"].as_array().unwrap();
        assert_eq!(up.len(), 1, "{notes}");
        assert!(up[0]["new_sources"].as_u64().unwrap() > 0, "{notes}");
        assert!(
            up[0]["sources"].as_array().is_some_and(|a| !a.is_empty()),
            "{notes}"
        );
        assert!(
            notes["banner"].as_str().unwrap().contains("up to date"),
            "{notes}"
        );
        let version = up[0]["version"].as_i64().unwrap();
        let note = up[0]["ref"].as_str().unwrap().to_string();
        let body = |s: &Svc| -> (i64, String, i64) {
            s.state
                .db()
                .reader()
                .unwrap()
                .query_row(
                    "SELECT current_version, body_md, stale FROM notes WHERE id = ?1",
                    [&note],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
        };
        let (v, refreshed, stale) = body(&s);
        assert_eq!((v, stale), (version, 0));
        assert!(refreshed.contains("thesis"), "{refreshed}");
        // Undo works on all of it (the closing line of the tutorial)
        undo(&notes);
        let (v, back, stale) = body(&s);
        assert_eq!(
            v,
            version + 1,
            "the version before comes back as a new version"
        );
        assert_eq!(stale, 1, "behind its material again");
        assert_ne!(back, refreshed);
        undo(&merged);
        undo(&fix);
        let demo_after = ledger(&s);
        assert!(
            demo_after > demo_before,
            "the steps wrote to the demo record: {demo_before} → {demo_after}"
        );
        let (st, _) = s.call("POST", "/api/tutorial", Some(json!({"on": false})), true);
        assert_eq!(st, 200);
        assert_eq!(ledger(&s), mine, "the person's ledger has the same length");
        // the tutorial a second time starts from a fresh demo record: step 4's entry has no versions
        // of an earlier run, the note is stale again, nothing of the first run is left
        let (_, t2) = s.call("POST", "/api/tutorial", Some(json!({"on": true})), true);
        let again = t2["correct_entry"].as_str().unwrap().to_string();
        let r = s.state.db().reader().unwrap();
        let versions: i64 = r
            .query_row(
                "SELECT count(*) FROM records WHERE version_of = ?1 OR id = ?1",
                [&again],
                |x| x.get(0),
            )
            .unwrap();
        assert_eq!(versions, 1, "no versions left by the first run");
        let left: i64 = r
            .query_row("SELECT count(*) FROM action_log", [], |x| x.get(0))
            .unwrap();
        assert_eq!(left, 0, "no actions of the first run");
        let stale: i64 = r
            .query_row(
                "SELECT count(*) FROM notes WHERE stale = 1 AND target_id IS NOT NULL",
                [],
                |x| x.get(0),
            )
            .unwrap();
        assert_eq!(stale, 1);
        drop(r);
        let fix2 = tool(
            "edit_entry",
            json!({"id": again, "text": "The first print run of the chapbook is 400 copies.", "reason": "4,000 → 400"}),
        );
        assert_eq!(fix2["status"], "amended", "{fix2}");
        let (st, _) = s.call("POST", "/api/tutorial", Some(json!({"on": false})), true);
        assert_eq!(st, 200);
        assert_eq!(ledger(&s), mine, "still the same length");
    }

    #[test]
    fn a_development_service_without_an_invented_home_finds_and_writes_nothing() {
        let s = start(|_| Roots::none());
        let (st, d) = s.call("GET", "/api/agents/detect", None, false);
        assert_eq!(st, 200);
        assert_eq!(d["agents"], json!([]));
        assert_eq!(d["home"], "");
        assert_eq!(d["hooks"]["available"], false);
        let (st, e) = s.call(
            "POST",
            "/api/agents/cursor/config/apply",
            Some(json!({})),
            true,
        );
        assert_eq!(
            (st, e["error"]["code"].as_str()),
            (409, Some("FEATURE_DISABLED"))
        );
        let (st, _) = s.call("POST", "/api/setup/command", Some(json!({})), true);
        assert_eq!(st, 409);
    }
}
