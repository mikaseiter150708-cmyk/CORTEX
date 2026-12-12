//! Phase 7 routes: settings of 07 §8.11 that the app and `cortex config` change, export and the
//! Preservation Package (07 §4.3 `export`, 17 C1), encrypted backup (06 §6, 07 §4.3 `backup`), and
//! the crash reports the app shows once (07 §8.10). All are record routes: the lock guard answers
//! `423 CORTEX_LOCKED` for them while the record is locked.
//!
//! Settings: only registered keys are accepted (07 §8.11 "Unbekannte Schlüssel werden abgelehnt"),
//! each with its type, default and whether it lets something leave this Mac (`outbound`, listed in
//! "What can leave this Mac").

#![allow(
    clippy::struct_field_names,
    clippy::ref_option,
    reason = "a registry table of settings"
)]
use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::{backup, db, preserve};
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// The routes.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/settings", get(settings_list))
        .route("/api/settings/{key}", get(setting_get).put(setting_put))
        .route("/api/export", post(export))
        .route("/api/backup", post(backup_now))
        .route("/api/crashes", get(crashes))
        .route("/api/crashes/seen", post(crashes_seen))
        .route("/api/service/restart", post(service_restart))
}

/// Copies of the database kept before updates (07 §8.7: "3 werden behalten").
pub const PRE_UPDATE_KEEP: usize = 3;

/// `<record>/backups/pre-update-<version>.db`: a copy of the database as this version leaves it,
/// made before an update is installed (07 §8.7). `VACUUM INTO` writes a consistent copy under the
/// same key while the service runs. The oldest copies beyond [`PRE_UPDATE_KEEP`] are deleted.
pub fn pre_update_copy(
    db: &cortex_core::db::Db,
    root: &std::path::Path,
) -> cortex_core::Result<std::path::PathBuf> {
    let dir = root.join("backups");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("pre-update-{}.db", cortex_core::VERSION));
    // a second update of the same version replaces its copy (VACUUM INTO needs a new file)
    let _ = std::fs::remove_file(&path);
    db.writer()
        .execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
    let mut copies: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(&dir)?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("pre-update-")
                && std::path::Path::new(&n)
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("db"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    copies.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, old) in copies.into_iter().skip(PRE_UPDATE_KEEP) {
        if old != path {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(path)
}

/// `POST /api/service/restart[?after_update=1]` (07 §1.5, §8.7; socket only): the service ends
/// cleanly (jobs paused, WAL checkpoint) with exit code 75 so that launchd starts it again — the
/// new binary after an update. With `after_update=1` it first copies the database to
/// `backups/pre-update-<version>.db`; when that copy fails, the service keeps running and says so.
async fn service_restart(
    AxState(s): St,
    via: Option<axum::Extension<crate::api::Via>>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if via.map(|axum::Extension(v)| v) != Some(crate::api::Via::Uds) {
        return Err(ApiError::new(
            "UNAUTHENTICATED",
            "the service is restarted only through its socket",
        ));
    }
    let after_update = q
        .get("after_update")
        .is_some_and(|v| v == "1" || v == "true");
    let copy = if after_update {
        let s2 = s.clone();
        let p = blocking(move || pre_update_copy(s2.db(), s2.home().root())).await?;
        Some(p.to_string_lossy().into_owned())
    } else {
        None
    };
    tracing::info!(event = "service.restart", after_update);
    // the answer goes out first; then the run ends like on SIGTERM
    let s3 = s.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        s3.gate().restart.notify_one();
    });
    Ok(Json(json!({
        "restarting": true,
        "after_update": after_update,
        "pre_update_copy": copy,
    })))
}

/// A registered setting.
pub struct Key {
    /// Name.
    pub key: &'static str,
    /// Default.
    pub default: fn() -> Value,
    /// Lets something leave this Mac.
    pub outbound: bool,
    /// Valid value?
    pub valid: fn(&Value) -> bool,
    /// One line for Settings and `cortex config list`.
    pub about: &'static str,
}

fn is_bool(v: &Value) -> bool {
    v.is_boolean()
}
fn ms_or_null(v: &Value) -> bool {
    v.is_null() || v.as_i64().is_some_and(|n| n > 0)
}
fn str_or_null(v: &Value) -> bool {
    v.is_null() || v.as_str().is_some_and(|s| !s.is_empty() && s.len() < 64)
}

/// 07 §8.11 keys this service knows (the rest of that table belongs to routes of their own).
pub const KEYS: &[Key] = &[
    Key {
        key: "memory.mode",
        default: || json!("no_ai"),
        outbound: true,
        valid: |v| matches!(v.as_str(), Some("api" | "local" | "no_ai")),
        about: "How entries are sorted: api (your AI account), local (a model on this Mac), no_ai",
    },
    // spec 22 §8: the engine of the local mode, and the built-in AI's model (nothing leaves the Mac
    // through these; the model download is a route of its own with Touch ID)
    Key {
        key: "memory.local_engine",
        default: || json!("builtin"),
        outbound: false,
        valid: |v| matches!(v.as_str(), Some("builtin" | "ollama")),
        about: "The engine of the local mode: builtin (the AI that comes with CORTEX) or ollama",
    },
    Key {
        key: "memory.builtin.model",
        default: || Value::Null,
        outbound: false,
        valid: |v| v.is_null() || v.as_str().is_some_and(|n| cortex_core::models::entry(n).is_some()),
        about: "The built-in AI's model (a name of the catalogue)",
    },
    Key {
        key: "memory.builtin.tier",
        default: || Value::Null,
        outbound: false,
        valid: |v| v.is_null() || v.as_str().and_then(cortex_core::models::Tier::parse).is_some(),
        about: "The built-in AI's size: small, medium or large (never above what this Mac's memory carries)",
    },
    Key {
        key: "onboarding.completed_at",
        default: || Value::Null,
        outbound: false,
        valid: ms_or_null,
        about: "When the onboarding after the first start was finished (ms)",
    },
    Key {
        key: "setup.completed_version",
        default: || Value::Null,
        outbound: false,
        valid: str_or_null,
        about: "The version whose Set-Up was finished; later starts ask nothing",
    },
    Key {
        key: "updates.check",
        default: || json!(false),
        outbound: true,
        valid: is_bool,
        about: "Ask the update server for a newer version at start and every 6 hours",
    },
    Key {
        key: "carry.allow_copy",
        default: || json!(false),
        outbound: true,
        valid: is_bool,
        about: "Carry over: allow copying a conversation's block to paste into another AI (copied as a concealed type)",
    },
    // phase 8 (02 §0.3): the ways out of Research, the Reader and Studio, all off until switched on
    Key {
        key: "research.web",
        default: || json!(false),
        outbound: true,
        valid: is_bool,
        about: "Research web search: send searches (only words of your question, never the record) to the search service you chose",
    },
    Key {
        key: "research.web.provider",
        default: || Value::Null,
        outbound: true,
        valid: |v| {
            v.is_null()
                || (v.get("kind").and_then(Value::as_str) == Some("searxng")
                    && v.get("url").and_then(Value::as_str).is_some_and(|u| {
                        u.starts_with("https://") || u.starts_with("http://")
                    }))
        },
        about: "The search service of Research: {\"kind\": \"searxng\", \"url\": \"https://…\"} (a SearXNG you run or trust)",
    },
    Key {
        key: "reader.agent_fetch",
        default: || json!(false),
        outbound: true,
        valid: is_bool,
        about: "Let AI agents save a page to the Reader by its address (MCP reader_save loads the page once)",
    },
    Key {
        key: "studio.voice.external",
        default: || json!(false),
        outbound: true,
        valid: is_bool,
        about: "Let an audio briefing be read by an external voice with your own key; Medical content never goes",
    },
    Key {
        key: "reader.review.count",
        default: || json!(5),
        outbound: false,
        valid: |v| v.as_u64().is_some_and(|n| (3..=15).contains(&n)),
        about: "Highlights in the Daily Review each day (3 to 15)",
    },
    // phase 7 (D-100): the switches of Settings → General, Sources, Vault folder, Budgets, Memory
    Key {
        key: "app.menubar_icon",
        default: || json!(true),
        outbound: false,
        valid: is_bool,
        about: "Show the CORTEX item in the menu bar (Record Live, Quick Capture, Open, Quit)",
    },
    Key {
        key: "app.start_at_login",
        default: || json!(false),
        outbound: false,
        valid: is_bool,
        about: "Start the CORTEX app (its menu-bar item) when you log in to this Mac",
    },
    Key {
        key: "watch_downloads",
        default: || json!(false),
        outbound: false,
        valid: is_bool,
        about: "Watch the Downloads folder for the exports you requested and bring them in",
    },
    Key {
        key: "vault.path",
        default: || Value::Null,
        outbound: false,
        valid: |v| {
            v.is_null()
                || v.as_str().is_some_and(|p| {
                    std::path::Path::new(p).is_absolute() && p.len() < 1024 && !p.contains('\0')
                })
        },
        about: "The folder of your Markdown notes (an absolute path; empty: vault/ in the record)",
    },
    Key {
        key: "ram.show_external_models",
        default: || json!(true),
        outbound: false,
        valid: is_bool,
        about: "Show the models of other programs (Ollama, LM Studio) under Settings → Memory",
    },
    Key {
        key: "council.max_cost_usd",
        default: || json!(cortex_core::council::DEFAULT_MAX_COST_USD),
        outbound: false,
        valid: |v| v.as_f64().is_some_and(|n| n > 0.0 && n <= 100.0),
        about: "The most one Council run may cost, in US dollars",
    },
    Key {
        key: "log.include_content",
        default: || json!(false),
        outbound: false,
        valid: is_bool,
        about: "Write content into the logs for one hour (bug hunting only), then off by itself",
    },
];

fn find(key: &str) -> ApiResult<&'static Key> {
    KEYS.iter().find(|k| k.key == key).ok_or_else(|| {
        ApiError::new("NOT_FOUND", format!("unknown setting {key}"))
            .hint("`cortex config list` shows the known settings")
    })
}

fn current(conn: &rusqlite::Connection, k: &Key, now: i64) -> cortex_core::Result<Value> {
    if k.key == "log.include_content" {
        return Ok(json!(crate::logs::include_content_until() > now));
    }
    Ok(db::get_setting(conn, k.key)?.unwrap_or_else(k.default))
}

async fn settings_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let now = s.now();
        let mut out = Vec::new();
        for k in KEYS {
            out.push(
                json!({"key": k.key, "value": current(&r, k, now)?, "default": (k.default)(),
                "outbound": k.outbound, "about": k.about}),
            );
        }
        Ok(json!({"settings": out}))
    })
    .await?;
    Ok(Json(v))
}

async fn setting_get(AxState(s): St, Path(key): Path<String>) -> ApiResult<Json<Value>> {
    let k = find(&key)?;
    let v = blocking(move || current(&*s.db().reader()?, k, s.now())).await?;
    Ok(Json(
        json!({"key": k.key, "value": v, "outbound": k.outbound}),
    ))
}

async fn setting_put(
    AxState(s): St,
    Path(key): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let k = find(&key)?;
    let value = body.get("value").cloned().unwrap_or(Value::Null);
    if !(k.valid)(&value) {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            format!("{} does not take {value}", k.key),
        ));
    }
    let s2 = s.clone();
    let stored = blocking(move || {
        let now = s2.now();
        if k.key == "log.include_content" {
            let until = if value == json!(true) {
                now + crate::logs::INCLUDE_CONTENT_MS
            } else {
                0
            };
            let until = crate::logs::set_include_content_until(until, now);
            tracing::warn!(event = "log.include_content", until);
            return Ok(json!(until > now));
        }
        let w = s2.db().writer();
        db::set_setting(&w, k.key, &value, now)?;
        // never in tests: they must not write into the real ~/Library/LaunchAgents
        #[cfg(not(test))]
        if k.key == "app.start_at_login" {
            // the login item of the app (D-100): only when the app is installed; else stored
            let on = value == json!(true);
            if let (Some(dir), Some(app)) = (login_items_dir(), installed_app()) {
                if let Err(e) = apply_login_item(on, &dir, &app) {
                    tracing::warn!(event = "settings.login_item_failed", error = %e);
                }
            }
        }
        Ok(value)
    })
    .await?;
    s.emit("settings.changed", json!({"keys": [k.key]}));
    Ok(Json(json!({"key": k.key, "value": stored})))
}

/// The login item's file name (a user launch agent that opens the app without a window).
pub const LOGIN_ITEM: &str = "app.cortex.app.login.plist";

#[cfg(not(test))]
fn login_items_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/LaunchAgents"))
}

/// The app bundle in Applications, if CORTEX is installed there.
#[cfg(not(test))]
fn installed_app() -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from("/Applications/CORTEX.app");
    p.is_dir().then_some(p)
}

/// "Start at login" (08 §5.31 General): a launch agent that opens the app with its menu-bar item
/// only (`nowindow`), or none. Until the signed bundle can use `SMAppService` (D-070) this is the
/// plist way the service itself uses.
pub fn apply_login_item(
    on: bool,
    dir: &std::path::Path,
    app: &std::path::Path,
) -> std::io::Result<()> {
    let file = dir.join(LOGIN_ITEM);
    if !on {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(dir)?;
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>app.cortex.app.login</string>\n\
  <key>ProgramArguments</key>\n  <array>\n    <string>/usr/bin/open</string>\n    <string>-g</string>\n\
    <string>{}</string>\n    <string>--args</string>\n    <string>--background</string>\n  </array>\n\
  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n",
        esc(&app.to_string_lossy())
    );
    std::fs::write(&file, plist)
}

fn opt_str(b: &Value, k: &str) -> Option<String> {
    b.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn day_ok(d: &Option<String>) -> bool {
    d.as_deref().is_none_or(|d| {
        d.len() == 10
            && d.bytes().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            })
    })
}

/// `POST /api/export` `{format, to?, from?, to_day?, space?, include_sqlite?}` (07 §4.3).
async fn export(AxState(s): St, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let format =
        preserve::Format::parse(b["format"].as_str().unwrap_or("zip")).map_err(ApiError::from)?;
    let from_day = opt_str(&b, "from");
    let to_day = opt_str(&b, "to_day");
    if !day_ok(&from_day) || !day_ok(&to_day) {
        return Err(ApiError::new("INVALID_ARGUMENT", "days are YYYY-MM-DD"));
    }
    let to = opt_str(&b, "to").map(std::path::PathBuf::from);
    if to.as_ref().is_some_and(|p| !p.is_absolute()) {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "`to` must be an absolute folder",
        ));
    }
    let include_sqlite = b["include_sqlite"].as_bool().unwrap_or(false);
    let space = opt_str(&b, "space");
    let s2 = s.clone();
    let summary = blocking(move || {
        let o = preserve::Options {
            format,
            to: to.unwrap_or_else(|| s2.home().exports()),
            from_day,
            to_day,
            space,
            include_sqlite,
            now_ms: s2.now(),
        };
        let r = s2.db().reader()?;
        let db = s2.db();
        let copy = |p: &std::path::Path| db.export_plain(p);
        preserve::export(&r, &o, Some(&copy))
    })
    .await?;
    tracing::info!(
        event = "export.done",
        format = summary.format,
        records = summary.records,
        bytes = summary.bytes
    );
    Ok(Json(serde_json::to_value(&summary).unwrap_or(Value::Null)))
}

/// `POST /api/backup` `{to, passphrase}` (06 §6, 07 §4.3). The passphrase never reaches a log.
async fn backup_now(AxState(s): St, Json(mut b): Json<Value>) -> ApiResult<Json<Value>> {
    let to = opt_str(&b, "to")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| ApiError::new("INVALID_ARGUMENT", "`to` must be an absolute folder"))?;
    let pass = zeroize::Zeroizing::new(
        b.get_mut("passphrase")
            .map(Value::take)
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default(),
    );
    if pass.chars().count() < 8 {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the passphrase needs at least 8 characters",
        ));
    }
    let s2 = s.clone();
    let w = blocking(move || {
        backup::write(
            s2.db(),
            s2.home(),
            &to,
            pass.as_bytes(),
            backup::Kdf::default(),
            s2.now(),
        )
    })
    .await?;
    tracing::info!(
        event = "backup.done",
        bytes = w.bytes,
        files = w.files,
        head_seq = w.head_seq
    );
    Ok(Json(serde_json::to_value(&w).unwrap_or(Value::Null)))
}

fn log_dir(s: &State) -> std::path::PathBuf {
    crate::logs::dir_for(s.home())
}

/// `GET /api/crashes`: crash reports the app has not shown yet, and the log folder.
async fn crashes(AxState(s): St) -> Json<Value> {
    let dir = log_dir(&s);
    Json(json!({"crashes": crate::logs::unseen_crashes(&dir), "log_dir": dir}))
}

/// `POST /api/crashes/seen`.
async fn crashes_seen(AxState(s): St) -> ApiResult<Json<Value>> {
    crate::logs::mark_crashes_seen(&log_dir(&s))
        .map_err(|e| ApiError::new("INTERNAL", e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}
