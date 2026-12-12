//! Phase 7 "the app a buyer meets" (D-100):
//! - `GET /api/outbound`: "What can leave this Mac" (06 §6, 07 §8.11) as one list the service
//!   computes from the switches themselves — every way out the build has, its state, what it sends,
//!   to whom, when it was last used and where it is switched. The page only shows this list, so it
//!   can never disagree with the switches (critic 6A: "AI agents · off" beside "23 read by your AIs").
//! - `GET /api/permissions`, `PUT /api/permissions`: the matrix agent × space (08 §5.31).
//! - `GET /api/budget`: what AI accounts cost this month against their caps (08 §5.31).
//! - The Chrome extension (04 §15.30, 07 §7): the app asks for a pairing code
//!   (`POST /api/extension/code`, 6 digits, 2 minutes), the extension trades it for its own token
//!   (`POST /api/ext/pair`), then saves pages (`POST /api/ext/save`) and chat turns
//!   (`POST /api/ext/ingest`). It talks to this Mac's service only.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::State as AxState;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::sync::Arc;

type St = AxState<Arc<State>>;

const DAY_MS: i64 = 86_400_000;
/// A pairing code lives this long (07 §8.11: 2 min).
pub const CODE_MS: i64 = 120_000;
/// Wrong codes before a code is used up.
const CODE_TRIES: i64 = 5;
/// Internal setting that keeps the open pairing code (hash, end, tries left).
const CODE_KEY: &str = "extension.pairing_code";
/// The largest page the extension may hand in.
const MAX_PAGE: usize = 10 * 1024 * 1024;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// When the Chrome extension last handed something to this Mac (ms): its row's "last used".
const EXT_LAST_USED: &str = "extension.last_used";

/// The routes.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/outbound", get(outbound))
        .route("/api/permissions", get(permissions).put(permission_set))
        .route("/api/budget", get(budget))
        .route("/api/extension", get(extension_status))
        .route("/api/extension/code", post(extension_code))
        .route("/api/extension/revoke", post(extension_revoke))
        .route("/api/ext/pair", post(ext_pair))
        .route("/api/ext/save", post(ext_save))
        .route("/api/ext/ingest", post(ext_ingest))
}

/// The extension's own doors: they carry the extension's token (or, to pair, a code), never the
/// app's, and come from a `chrome-extension://` origin. The TCP guard lets exactly these through.
pub const EXT_DOORS: [&str; 3] = ["/api/ext/pair", "/api/ext/save", "/api/ext/ingest"];

// ------------------------------------------------------------------------------------------------
// What can leave this Mac
// ------------------------------------------------------------------------------------------------

/// One way out.
#[derive(Debug, Clone, Serialize)]
pub struct Way {
    /// Stable id (tests, the page's keys).
    pub id: String,
    /// Name on the page.
    pub name: String,
    /// `on`, `off`, `click` (runs only when the person clicks, each time) or `later` (not built).
    pub state: &'static str,
    /// What exactly is sent.
    pub sends: String,
    /// To whom.
    pub target: String,
    /// Last use (ms), from `egress_log` where the way writes there.
    pub last_used: Option<i64>,
    /// Where it is switched.
    #[serde(rename = "where")]
    pub place: String,
    /// The settings of `/api/settings` that switch it (the registry's `outbound` keys).
    pub keys: Vec<&'static str>,
}

fn setting(conn: &Connection, key: &str) -> cortex_core::Result<Option<Value>> {
    db::get_setting(conn, key)
}

fn flag(conn: &Connection, key: &str) -> cortex_core::Result<bool> {
    Ok(setting(conn, key)?
        .and_then(|v| v.as_bool())
        .unwrap_or(false))
}

fn last(conn: &Connection, route: &str) -> cortex_core::Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT max(created_at) FROM egress_log WHERE (route = ?1 OR route GLOB ?1 || ':*') AND outcome = 'sent'",
            [route],
            |r| r.get::<_, Option<i64>>(0),
        )
        .optional()?
        .flatten())
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Every way out of this build, in the order of 06 §6.
#[allow(clippy::too_many_lines, reason = "one list, one place")]
pub fn ways(conn: &Connection, now: i64) -> cortex_core::Result<Vec<Way>> {
    let mut out = Vec::new();
    let mode = setting(conn, "memory.mode")?
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "no_ai".into());
    let engine = setting(conn, "memory.local_engine")?
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "builtin".into());
    out.push(Way {
        id: "ai_provider".into(),
        name: "AI provider (sorting, chat, embeddings)".into(),
        state: on_off(mode == "api"),
        sends: "the text of entries to sort and the questions you ask, never sealed categories"
            .into(),
        target: match mode.as_str() {
            "api" => "your AI account".into(),
            "local" if engine == "ollama" => {
                "nobody: Ollama on 127.0.0.1 (it counts as local only there)".into()
            }
            "local" => "nobody: the built-in AI runs on this Mac".into(),
            _ => "nobody: No AI".into(),
        },
        last_used: last(conn, "ai")?,
        place: "Settings → Models".into(),
        keys: vec!["memory.mode"],
    });
    // the agents: allowed ones and what they read are the same numbers Today shows
    let allowed: Vec<(String, String)> = {
        let mut st = conn.prepare(
            "SELECT display_name, locality FROM agent_clients WHERE approval = 'approved' \
               AND kind NOT IN ('app', 'cli') ORDER BY display_name",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let reads = cortex_core::alive::brief::agent_reads(conn, now - DAY_MS, now)?;
    let last_read: Option<i64> = conn.query_row(
        "SELECT max(created_at) FROM recall_log WHERE channel <> 'ui'",
        [],
        |r| r.get(0),
    )?;
    out.push(Way {
        id: "agents".into(),
        name: "AI agents (MCP and hooks)".into(),
        state: on_off(!allowed.is_empty() || reads > 0),
        sends: "what an agent reads from your record goes on to that agent's provider".into(),
        target: if allowed.is_empty() && reads == 0 {
            "no agent allowed, nothing read".into()
        } else {
            let names: Vec<&str> = allowed.iter().map(|a| a.0.as_str()).collect();
            format!(
                "{} · {} by your AIs in the last 24 hours",
                if names.is_empty() {
                    "no agent allowed now".to_string()
                } else {
                    format!("{} allowed: {}", names.len(), names.join(", "))
                },
                plural(reads, "entry read", "entries read")
            )
        },
        last_used: last_read,
        place: "Settings → AI agents".into(),
        keys: vec![],
    });
    let proxy_on = flag(conn, "proxy.enabled")?;
    let ups: Vec<String> = {
        let mut st = conn.prepare(
            "SELECT DISTINCT upstream_base FROM proxy_apps WHERE enabled = 1 ORDER BY upstream_base",
        )?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    out.push(Way {
        id: "proxy".into(),
        name: "Memory proxy".into(),
        state: on_off(proxy_on),
        sends: "the requests your tools already make, with recalled memory added".into(),
        target: if ups.is_empty() {
            "the AI provider your tools call (no app added)".into()
        } else {
            ups.join(", ")
        },
        last_used: last(conn, "proxy")?,
        place: "Settings → Memory proxy".into(),
        keys: vec![],
    });
    let web = flag(conn, "research.web")?;
    let url = setting(conn, "research.web.provider")?
        .and_then(|p| p.get("url").and_then(Value::as_str).map(str::to_string));
    out.push(Way {
        id: "research_web".into(),
        name: "Research web search".into(),
        state: on_off(web),
        sends: "only the words of your question, never your record".into(),
        target: url.unwrap_or_else(|| "no search service chosen yet".into()),
        last_used: last(conn, "web_search")?,
        place: "Settings → What can leave this Mac".into(),
        keys: vec!["research.web", "research.web.provider"],
    });
    let stamps = cortex_core::stamp::settings(conn)?;
    let mut services: Vec<String> = Vec::new();
    if stamps.ots {
        services.push("OpenTimestamps calendars".into());
    }
    services.extend(stamps.rfc3161.iter().map(|s| format!("{s} (RFC 3161)")));
    out.push(Way {
        id: "timestamps".into(),
        name: "Public time stamps".into(),
        state: on_off(stamps.enabled),
        sends: "one fingerprint of each sealed day (32 bytes), never a word of the record".into(),
        target: if services.is_empty() {
            "no service chosen".into()
        } else {
            services.join(", ")
        },
        last_used: last(conn, "timestamp")?,
        place: "Settings → Ledger & Timestamps".into(),
        keys: vec![],
    });
    let imap = cortex_core::activity::imap::account(conn)?;
    let mail_on: bool = conn
        .query_row(
            "SELECT enabled FROM activity_sources_policy WHERE source_kind = 'email'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0)
        == 1;
    out.push(Way {
        id: "imap".into(),
        name: "Mail over IMAP (read only)".into(),
        state: on_off(mail_on && imap.is_some()),
        sends: "your login and the request for new mail; nothing of the record".into(),
        target: imap.map_or_else(
            || "no mail account set up".into(),
            |a| format!("{}:{}", a.host, a.port),
        ),
        last_used: last(conn, "imap")?,
        place: "Files → Sources → Activity".into(),
        keys: vec![],
    });
    out.push(Way {
        id: "page_fetch".into(),
        name: "Fetching pages you save".into(),
        state: "click",
        sends: "the address you save (one plain request, no cookies)".into(),
        target: "the site of that address".into(),
        last_used: None,
        place: "Reader → Save by address, each time".into(),
        keys: vec![],
    });
    out.push(Way {
        id: "agent_fetch".into(),
        name: "AI agents saving a page by address".into(),
        state: on_off(flag(conn, "reader.agent_fetch")?),
        sends: "the address an agent asks to save (one plain request)".into(),
        target: "the site of that address".into(),
        last_used: None,
        place: "Settings → What can leave this Mac".into(),
        keys: vec!["reader.agent_fetch"],
    });
    out.push(Way {
        id: "studio_voice".into(),
        name: "Studio voice (external)".into(),
        state: on_off(flag(conn, "studio.voice.external")?),
        sends: "the script of an audio briefing; Medical content never".into(),
        target: "the voice service of your own key".into(),
        last_used: last(conn, "tts")?,
        place: "Settings → What can leave this Mac".into(),
        keys: vec!["studio.voice.external"],
    });
    out.push(Way {
        id: "carry_copy".into(),
        name: "Carry over: copy".into(),
        state: on_off(flag(conn, "carry.allow_copy")?),
        sends: "a conversation's block, only when you click Copy (as a hidden type)".into(),
        target: "the app you paste it into".into(),
        last_used: None,
        place: "Settings → What can leave this Mac".into(),
        keys: vec!["carry.allow_copy"],
    });
    out.push(Way {
        id: "updates".into(),
        name: "Check for updates".into(),
        state: on_off(flag(conn, "updates.check")?),
        sends: "the version number of this app".into(),
        target: "the update server".into(),
        last_used: last(conn, "update")?,
        place: "Settings → About".into(),
        keys: vec!["updates.check"],
    });
    let downloading = cortex_core::jobs::list(conn, false)?
        .iter()
        .any(|j| j.kind == "model_download" && matches!(j.status.as_str(), "queued" | "running"));
    out.push(Way {
        id: "model_download".into(),
        name: "Model download".into(),
        state: if downloading { "on" } else { "click" },
        sends: "a request for the built-in AI's model file, only when you click Download".into(),
        target: cortex_core::models::catalog()
            .models
            .first()
            .map_or_else(|| "huggingface.co".into(), cortex_core::models::Entry::host),
        last_used: last(conn, "model_download")?,
        place: "Settings → Models".into(),
        keys: vec![],
    });
    let paired: i64 = conn.query_row(
        "SELECT count(*) FROM ext_pairings WHERE revoked_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    out.push(Way {
        id: "extension".into(),
        name: "Chrome extension".into(),
        state: on_off(paired > 0),
        sends: "nothing leaves: the extension hands the pages and chats you save to this Mac"
            .into(),
        target: "this Mac only (the service on 127.0.0.1)".into(),
        // a page or chat turns the extension handed over (agent S: "on · never used" beside a
        // saved page)
        last_used: setting(conn, EXT_LAST_USED)?.and_then(|v| v.as_i64()),
        place: "Settings → Sources".into(),
        keys: vec![],
    });
    for p in cortex_core::plugins::list(conn)? {
        let domains: Vec<String> = p
            .granted
            .as_ref()
            .and_then(|g| g.get("network"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|d| d.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if domains.is_empty() {
            continue;
        }
        out.push(Way {
            id: format!("plugin:{}", p.key),
            name: format!("Plugin: {}", p.manifest.name),
            state: on_off(p.state == "enabled"),
            sends: "what the plugin sends, only to the domains you allowed".into(),
            target: domains.join(", "),
            last_used: last(conn, &format!("plugin:{}", p.key))?,
            place: "Settings → Plugins".into(),
            keys: vec![],
        });
    }
    out.push(Way {
        id: "backup".into(),
        name: "Backup target".into(),
        state: "click",
        sends: "your whole record, encrypted with your passphrase".into(),
        target: "only the folder you choose".into(),
        last_used: None,
        place: "Settings → Backup & export, each time".into(),
        keys: vec![],
    });
    out.push(Way {
        id: "explorer".into(),
        name: "Bitcoin explorer (proof checker)".into(),
        state: "click",
        sends: "the block number of a time stamp, only when you run cortex-verify --online".into(),
        target: "blockstream.info, mempool.space".into(),
        last_used: None,
        place: "cortex-verify --online, each time".into(),
        keys: vec![],
    });
    out.push(Way {
        id: "sync".into(),
        name: "Sync folder".into(),
        state: "later",
        sends: "—".into(),
        target: "—".into(),
        last_used: None,
        place: "not in this version".into(),
        keys: vec![],
    });
    Ok(out)
}

async fn outbound(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let w = ways(&r, s.now())?;
        let on = w.iter().filter(|x| x.state == "on").count();
        Ok(json!({"ways": w, "on": on}))
    })
    .await?;
    Ok(Json(v))
}

// ------------------------------------------------------------------------------------------------
// Permissions: agent × space
// ------------------------------------------------------------------------------------------------

async fn permissions(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let mut st = r.prepare(
            "SELECT id, display_name, approval, last_seen, last_read_at FROM agent_clients \
              WHERE kind NOT IN ('app', 'cli') ORDER BY display_name",
        )?;
        #[allow(clippy::type_complexity, reason = "one row of a query")]
        let clients: Vec<(String, String, String, Option<i64>, Option<i64>)> = st
            .query_map([], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        let mut st = r.prepare("SELECT id, name, ai_access FROM spaces ORDER BY name")?;
        let mut spaces: Vec<Value> =
            vec![json!({"key": "", "name": "Unsorted", "ai_access": "all"})];
        for x in st.query_map([], |x| {
            Ok(
                json!({"key": x.get::<_, String>(0)?, "name": x.get::<_, String>(1)?,
                       "ai_access": x.get::<_, String>(2)?}),
            )
        })? {
            spaces.push(x?);
        }
        let mut rows = Vec::new();
        for (id, name, approval, seen, read) in clients {
            // a read through a hook or the REST door is in the recall log, not in the client's own
            // column (written by the MCP tools only): the later of both, so this list and "What can
            // leave this Mac" never disagree (agent S: "Last read never" beside "24 entries read")
            // a row without the client's id names it by its slug (hooks write the agent's name)
            let logged: Option<i64> = r.query_row(
                "SELECT max(l.created_at) FROM recall_log l, agent_clients c WHERE c.id = ?1 \
                   AND (l.client_id = c.id OR (l.client_id IS NULL AND l.client = c.slug)) AND l.channel <> 'ui'",
                [&id],
                |x| x.get(0),
            )?;
            let read = read.max(logged);
            let mut st = r.prepare_cached(
                "SELECT space_key, access FROM agent_space_permissions WHERE client_id = ?1",
            )?;
            let grants: serde_json::Map<String, Value> = st
                .query_map([&id], |x| {
                    Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?
                .into_iter()
                .map(|(k, a)| (k, Value::from(a)))
                .collect();
            rows.push(
                json!({"client": id, "name": name, "approval": approval, "last_seen": seen,
                             "last_read_at": read, "access": grants}),
            );
        }
        Ok(json!({"spaces": spaces, "clients": rows,
                  "default": "read where the space lets AIs read, nothing in a sealed space"}))
    })
    .await?;
    Ok(Json(v))
}

/// `PUT /api/permissions {client, space, access}`: `read | write | none` (08 §5.31). Widening an
/// agent's rights is the person's decision with Touch ID in the app (the confirm guard asks).
async fn permission_set(AxState(s): St, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let client = b["client"].as_str().unwrap_or("").to_string();
    let space = b["space"].as_str().unwrap_or("").to_string();
    let access = b["access"].as_str().unwrap_or("").to_string();
    if !matches!(access.as_str(), "read" | "write" | "none") {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "access is read, write or none",
        ));
    }
    let s2 = s.clone();
    let v = blocking(move || {
        let w = s2.db().writer();
        let known: bool = w
            .query_row(
                "SELECT 1 FROM agent_clients WHERE id = ?1",
                [&client],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !known {
            return Err(cortex_core::Error::NotFound(format!("agent {client}")));
        }
        if !space.is_empty() {
            let sealed: Option<String> = w
                .query_row(
                    "SELECT ai_access FROM spaces WHERE id = ?1",
                    [&space],
                    |r| r.get(0),
                )
                .optional()?;
            match sealed.as_deref() {
                None => return Err(cortex_core::Error::NotFound(format!("space {space}"))),
                Some("none") if access != "none" => {
                    return Err(cortex_core::Error::Invalid(
                        "this space is sealed: no AI may read it".into(),
                    ))
                }
                _ => {}
            }
        }
        w.execute(
            "INSERT INTO agent_space_permissions(client_id, space_key, access) VALUES (?1, ?2, ?3)
             ON CONFLICT(client_id, space_key) DO UPDATE SET access = excluded.access",
            params![client, space, access],
        )?;
        Ok(json!({"client": client, "space": space, "access": access}))
    })
    .await?;
    s.emit("permissions.changed", v.clone());
    Ok(Json(v))
}

// ------------------------------------------------------------------------------------------------
// Budgets & costs
// ------------------------------------------------------------------------------------------------

async fn budget(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let now = s.now();
        let month = jiff::Timestamp::from_millisecond(now)
            .map(|t| t.strftime("%Y-%m").to_string())
            .unwrap_or_default();
        let mut st = r.prepare(
            "SELECT a.id, a.provider, a.billing, a.monthly_cap, a.currency, \
                    COALESCE((SELECT sum(u.cost_usd) FROM ai_usage u WHERE u.account_id = a.id \
                       AND strftime('%Y-%m', u.at / 1000, 'unixepoch') = ?1), 0) \
               FROM ai_accounts a ORDER BY a.created_at",
        )?;
        let accounts: Vec<Value> = st
            .query_map([&month], |x| {
                Ok(json!({"id": x.get::<_, String>(0)?, "provider": x.get::<_, String>(1)?,
                          "billing": x.get::<_, String>(2)?, "monthly_cap": x.get::<_, Option<f64>>(3)?,
                          "currency": x.get::<_, String>(4)?, "spent": x.get::<_, f64>(5)?}))
            })?
            .collect::<std::result::Result<_, _>>()?;
        let mut st = r.prepare(
            "SELECT strftime('%Y-%m', at / 1000, 'unixepoch') AS m, sum(cost_usd), count(*) \
               FROM ai_usage GROUP BY m ORDER BY m DESC LIMIT 12",
        )?;
        let history: Vec<Value> = st
            .query_map([], |x| {
                Ok(json!({"month": x.get::<_, String>(0)?, "cost_usd": x.get::<_, f64>(1)?,
                          "calls": x.get::<_, i64>(2)?}))
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(json!({"month": month, "accounts": accounts, "history": history,
                  "council_max_cost_usd": db::get_setting(&r, "council.max_cost_usd")?}))
    })
    .await?;
    Ok(Json(v))
}

// ------------------------------------------------------------------------------------------------
// The Chrome extension
// ------------------------------------------------------------------------------------------------

fn sha(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}

fn random_digits() -> String {
    use rand::Rng as _;
    let mut r = rand::rngs::OsRng;
    (0..6)
        .map(|_| char::from(b'0' + r.gen_range(0..10u8)))
        .collect()
}

fn random_token() -> String {
    use rand::RngCore as _;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!("cxe_{}", hex::encode(b))
}

async fn extension_status(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let mut st = r.prepare(
            "SELECT extension_id, paired_at FROM ext_pairings WHERE revoked_at IS NULL ORDER BY paired_at DESC",
        )?;
        let paired: Vec<Value> = st
            .query_map([], |x| {
                Ok(json!({"extension_id": x.get::<_, String>(0)?, "paired_at": x.get::<_, i64>(1)?}))
            })?
            .collect::<std::result::Result<_, _>>()?;
        let code_until = setting(&r, CODE_KEY)?
            .and_then(|c| c["until"].as_i64())
            .filter(|u| *u > s.now());
        Ok(json!({"paired": paired, "code_until": code_until, "port": s.api_port()}))
    })
    .await?;
    Ok(Json(v))
}

/// `POST /api/extension/code`: a new 6-digit code for 2 minutes; the app shows it once.
async fn extension_code(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let code = random_digits();
        let now = s.now();
        let until = now + CODE_MS;
        db::set_setting(
            &s.db().writer(),
            CODE_KEY,
            &json!({"hash": hex::encode(sha(&code)), "until": until, "tries": CODE_TRIES}),
            now,
        )?;
        Ok(json!({"code": code, "until": until, "port": s.api_port()}))
    })
    .await?;
    Ok(Json(v))
}

async fn extension_revoke(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let n = s.db().writer().execute(
            "UPDATE ext_pairings SET revoked_at = ?1 WHERE revoked_at IS NULL",
            [s.now()],
        )?;
        Ok(json!({"revoked": n}))
    })
    .await?;
    Ok(Json(v))
}

fn origin_id(h: &HeaderMap) -> Option<String> {
    h.get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .and_then(|o| o.strip_prefix("chrome-extension://"))
        .map(|id| id.trim_end_matches('/').to_string())
        .filter(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase()))
}

/// `POST /api/ext/pair {code}` from `chrome-extension://<id>`: the extension's own token.
async fn ext_pair(AxState(s): St, h: HeaderMap, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let ext = origin_id(&h)
        .ok_or_else(|| ApiError::new("UNAUTHENTICATED", "only the Chrome extension pairs here"))?;
    let code = b["code"].as_str().unwrap_or("").trim().to_string();
    let v = blocking(move || {
        let w = s.db().writer();
        let now = s.now();
        let open = setting(&w, CODE_KEY)?.filter(|c| c["until"].as_i64().is_some_and(|u| u > now));
        let Some(mut open) = open else {
            return Err(cortex_core::Error::Invalid(
                "no pairing code is open: show a new one in Settings → Sources".into(),
            ));
        };
        let good = hex::encode(sha(&code)).as_bytes()
            == open["hash"].as_str().unwrap_or("").as_bytes()
            && code.len() == 6;
        if !good {
            let tries = open["tries"].as_i64().unwrap_or(0) - 1;
            if tries <= 0 {
                db::set_setting(&w, CODE_KEY, &Value::Null, now)?;
            } else {
                open["tries"] = json!(tries);
                db::set_setting(&w, CODE_KEY, &open, now)?;
            }
            return Err(cortex_core::Error::Invalid(
                "the pairing code is wrong".into(),
            ));
        }
        db::set_setting(&w, CODE_KEY, &Value::Null, now)?;
        let token = random_token();
        w.execute(
            "INSERT INTO ext_pairings(extension_id, token_hash, paired_at) VALUES (?1, ?2, ?3)",
            params![ext, sha(&token), now],
        )?;
        tracing::info!(event = "extension.paired", extension = %ext);
        Ok(json!({"token": token}))
    })
    .await?;
    Ok(Json(v))
}

/// The extension behind a request: its origin and its token must match one pairing.
fn paired(conn: &Connection, h: &HeaderMap) -> ApiResult<String> {
    let ext = origin_id(h)
        .ok_or_else(|| ApiError::new("UNAUTHENTICATED", "only the paired Chrome extension"))?;
    let token = h
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| ApiError::new("UNAUTHENTICATED", "pair again"))?;
    let hit: Option<String> = conn
        .query_row(
            "SELECT extension_id FROM ext_pairings WHERE token_hash = ?1 AND revoked_at IS NULL",
            [sha(token)],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
    match hit {
        Some(id) if id == ext => Ok(id),
        _ => Err(ApiError::new("UNAUTHENTICATED", "pair again")),
    }
}

/// `POST /api/ext/save {url, html}`: the page as the person sees it, into the Reader (04 §15.29
/// "Save it with the browser extension to keep what you see"). A single act, like Quick Capture:
/// it works while Record Live is off.
async fn ext_save(AxState(s): St, h: HeaderMap, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let html = b["html"].as_str().unwrap_or("").to_string();
    let url = b["url"].as_str().map(str::to_string);
    if html.is_empty() || html.len() > MAX_PAGE {
        return Err(ApiError::new("INVALID_ARGUMENT", "a page of up to 10 MB"));
    }
    if !url
        .as_deref()
        .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
    {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "the page's http(s) address",
        ));
    }
    let s2 = s.clone();
    let item = tokio::task::spawn_blocking(move || -> ApiResult<Value> {
        paired(&*s2.db().reader().map_err(ApiError::from)?, &h)?;
        let mut w = s2.db().writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
        let l = cortex_core::ledger::Ledger::load(&tx, s2.clock())
            .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
        let it = cortex_core::reader::save_html(&tx, &l, &html, url.as_deref(), s2.now())
            .map_err(ApiError::from)?;
        cortex_core::db::set_setting(&tx, EXT_LAST_USED, &json!(s2.now()), s2.now())
            .map_err(ApiError::from)?;
        drop(l);
        tx.commit()
            .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
        Ok(json!({"id": it.id, "title": it.title}))
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    s.emit("reader.saved", item.clone());
    Ok(Json(json!({"item": item})))
}

/// `POST /api/ext/ingest {site, conversation_id, url, title, messages}` (04 §15.30): chat turns
/// seen on the page, `live`; `409 record_live_off` while Record Live is off (pause is pause).
async fn ext_ingest(AxState(s): St, h: HeaderMap, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let site = b["site"].as_str().unwrap_or("").to_string();
    // the family of 04 §6.3: a later export of the same chats adds nothing twice
    let (kind, family) = match site.as_str() {
        "claude.ai" => ("browser_ext_claude", "anthropic"),
        "chatgpt.com" => ("browser_ext_chatgpt", "openai"),
        "gemini.google.com" => ("browser_ext_gemini", "google"),
        _ => {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                "site is claude.ai, chatgpt.com or gemini.google.com",
            ))
        }
    };
    let conv_id = b["conversation_id"].as_str().unwrap_or("").to_string();
    if conv_id.is_empty() || conv_id.len() > 200 {
        return Err(ApiError::new("INVALID_ARGUMENT", "conversation_id"));
    }
    let msgs = b["messages"].as_array().cloned().unwrap_or_default();
    if msgs.is_empty() || msgs.len() > 500 {
        return Err(ApiError::new("INVALID_ARGUMENT", "1 to 500 messages"));
    }
    let title = b["title"].as_str().map(str::to_string);
    let s2 = s.clone();
    let v = tokio::task::spawn_blocking(move || -> ApiResult<Value> {
        paired(&*s2.db().reader().map_err(ApiError::from)?, &h)?;
        let messages: Vec<cortex_core::ingest::NormMessage> = msgs
            .iter()
            .filter_map(|m| {
                let text = m["text"].as_str()?.to_string();
                let user = m["role"].as_str() == Some("user");
                let at = m["observed_at"]
                    .as_str()
                    .and_then(|t| t.parse::<jiff::Timestamp>().ok())
                    .map(jiff::Timestamp::as_millisecond);
                Some(cortex_core::ingest::NormMessage {
                    external_id: format!("{}", m["index"].as_i64().unwrap_or(0)),
                    speaker: if user { "user" } else { "assistant" }.into(),
                    author: if user { "human" } else { "machine" }.into(),
                    claimed_at_ms: at,
                    text,
                    ..cortex_core::ingest::NormMessage::default()
                })
            })
            .collect();
        let mut w = s2.db().writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
        cortex_core::live::accepts_push(&tx).map_err(|_| {
            ApiError::new("FEATURE_DISABLED", "record_live_off")
                .hint("Record Live is off: nothing is kept")
        })?;
        let l = cortex_core::ledger::Ledger::load(&tx, s2.clock())
            .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
        let src = cortex_core::record::ensure_source(
            &tx,
            kind,
            &format!("Browser: {site}"),
            Some(&site),
            s2.now(),
        )
        .map_err(ApiError::from)?;
        let conv = cortex_core::ingest::NormConversation {
            external_id: format!("{site}#{conv_id}"),
            title,
            ..cortex_core::ingest::NormConversation::default()
        };
        let st = cortex_core::ingest::store_batch(
            &tx,
            &l,
            &src,
            kind,
            family,
            &conv,
            &messages,
            cortex_core::ingest::Capture::Live,
        )
        .map_err(ApiError::from)?;
        cortex_core::db::set_setting(&tx, EXT_LAST_USED, &json!(s2.now()), s2.now())
            .map_err(ApiError::from)?;
        drop(l);
        tx.commit()
            .map_err(|e| ApiError::from(cortex_core::Error::from(e)))?;
        Ok(json!({"accepted": st.new + st.versions, "duplicates": st.duplicates + st.aliases}))
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    Ok(Json(v))
}
