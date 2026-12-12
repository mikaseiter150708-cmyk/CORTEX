//! Routes of the phase-6 rework L (D-087): IMAP as a read-only way into the e-mail source (17 A,
//! owner item b3) and the living demo state of the "alive" windows (development records only).
//!
//! | Route | What |
//! |---|---|
//! | `GET /api/p6l/activity/imap` | the IMAP account the person set (host, port, user, mailbox; never the password) and its UID mark |
//! | `PUT /api/p6l/activity/imap` | set the account; a given password goes to the keychain, never into the record |
//! | `POST /api/p6l/activity/imap/import` | read new mails (read only), import them like the files |
//! | `GET /api/p6l/idle-quotes` | eight old thoughts of the person for the screensaver (09 §9.22) |
//! | `POST /api/p6l/demo` | development only: the living demo state (`cortex_core::alive_demo`) |
//!
//! Every route sits behind the lock guard of `api::router`. Setting up and importing are the
//! person's choices (`person`).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::State as AxState;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::activity::{imap, mail};
use cortex_core::ledger::Ledger;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes of this file.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/p6l/activity/imap", get(imap_get).put(imap_put))
        .route("/api/p6l/activity/imap/import", post(imap_import))
        .route("/api/p6l/idle-quotes", get(idle_quotes))
        .route("/api/p6l/demo", post(demo))
}

/// Old thoughts for the screensaver (09 §9.22): the person's own words (author human), older than 90
/// days, never from a space with `ai_access = none`, never sealed or redacted or hidden; eight of them,
/// picked by the day (the same eight all day).
async fn idle_quotes(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let now = s.now();
        let day = now / 86_400_000;
        let mut st = r.prepare(
            "SELECT r.text, r.local_day FROM records r LEFT JOIN spaces sp ON sp.id = r.space_id \
               LEFT JOIN conversations c ON c.id = r.conversation_id \
              WHERE r.author = 'human' AND r.is_current = 1 AND r.hidden = 0 AND r.redacted = 0 \
                AND r.sealed_category IS NULL AND COALESCE(sp.ai_access, 'all') <> 'none' \
                AND COALESCE(c.not_mine, 0) = 0 AND r.created_at < ?1 \
                AND length(r.text) BETWEEN 30 AND 220 \
              ORDER BY (r.num * 2654435761 + ?2) % 1000003 LIMIT 8",
        )?;
        let rows: Vec<Value> = st
            .query_map(rusqlite::params![now - 90 * 86_400_000, day], |x| {
                Ok(json!({"text": x.get::<_, String>(0)?, "day": x.get::<_, String>(1)?}))
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(json!({"quotes": rows}))
    })
    .await?;
    Ok(Json(v))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn write<T>(
    s: &State,
    f: impl FnOnce(&rusqlite::Connection, &Ledger<'_>) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let l = Ledger::load(&tx, s.clock())?;
    let out = f(&tx, &l)?;
    tx.commit()?;
    Ok(out)
}

async fn imap_get(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let a = imap::account(&r)?;
        let mark = match &a {
            Some(a) => imap::mark(&r, a)?,
            None => None,
        };
        Ok(json!({"account": a, "last_uid": mark.map(|m| m.1), "read_only": true}))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct ImapPut {
    host: String,
    #[serde(default)]
    port: Option<u16>,
    user: String,
    #[serde(default)]
    mailbox: Option<String>,
    /// Goes to the keychain only.
    #[serde(default)]
    password: Option<String>,
}

async fn imap_put(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<ImapPut>,
) -> ApiResult<Json<Value>> {
    crate::p6a_api::person(&headers)?;
    let a = imap::Account {
        host: b.host.trim().to_string(),
        port: b.port.unwrap_or(993),
        user: b.user.trim().to_string(),
        mailbox: b
            .mailbox
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| "INBOX".into()),
    };
    if !a.loopback() && a.port == 143 {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "CORTEX reads IMAP only over TLS (port 993)",
        ));
    }
    let v = blocking(move || {
        if let Some(p) = b.password.as_deref().filter(|p| !p.is_empty()) {
            imap::set_password(&a, p)?;
        }
        write(&s, |c, _| {
            imap::set_account(c, &a, s.now())?;
            Ok(json!({"account": a, "read_only": true}))
        })
    })
    .await?;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct ImapImport {
    #[serde(default)]
    own: Vec<String>,
    #[serde(default)]
    received_body: bool,
    #[serde(default)]
    max: Option<usize>,
}

async fn imap_import(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<ImapImport>,
) -> ApiResult<Json<Value>> {
    crate::p6a_api::person(&headers)?;
    let s2 = s.clone();
    let v = blocking(move || {
        let s = s2;
        let (a, mark, on) = {
            let r = s.db().reader()?;
            let a = imap::account(&r)?.ok_or_else(|| {
                cortex_core::Error::Invalid("set up the IMAP account first".into())
            })?;
            let mark = imap::mark(&r, &a)?;
            (a, mark, cortex_core::activity::enabled(&r, "email")?)
        };
        if !on {
            return Err(cortex_core::Error::Invalid(
                "the e-mail source is off".into(),
            ));
        }
        // the network part runs outside the write transaction
        let pass = imap::password(&a)?;
        let got = imap::connect_and_fetch(&a, &pass, mark, b.max.unwrap_or(200).min(2_000))?;
        let own = if b.own.is_empty() {
            vec![a.user.clone()]
        } else {
            b.own.clone()
        };
        let archive = s.home().root().join("witness").join("mail");
        write(&s, |c, l| {
            let st = imap::store(
                c,
                l,
                &a,
                &got,
                &mail::MailImport {
                    mailbox: std::path::Path::new(""),
                    files: &[],
                    own: &own,
                    received_body: b.received_body,
                    archive: Some(&archive),
                },
            )?;
            Ok(serde_json::to_value(st).unwrap_or(Value::Null))
        })
    })
    .await?;
    s.emit("records.added", json!({"source": "email", "live": false}));
    Ok(Json(v))
}

/// The living demo state (development builds with `CORTEX_DEV=1` only): the invented rows, then the
/// No-AI consolidation, field classifier and Range detectors over the whole record.
async fn demo(AxState(s): St) -> ApiResult<Json<Value>> {
    #[cfg(debug_assertions)]
    {
        if std::env::var_os("CORTEX_DEV").is_none() {
            return Err(ApiError::new(
                "FEATURE_DISABLED",
                "demo data only in development (CORTEX_DEV=1)",
            ));
        }
        let s2 = s.clone();
        let v = tokio::task::spawn_blocking(move || -> cortex_core::Result<Value> {
            let s = s2;
            let root = s.home().root().to_path_buf();
            let mut v = write(&s, |c, l| cortex_core::alive_demo::seed(c, l, &root))?;
            if v["seeded"] != json!(true) {
                // a second call changes nothing (the night's run is not repeated either)
                return Ok(v);
            }
            // the night's consolidation, No AI: bridges, the archive of weak rules, the brief
            let rep = cortex_core::alive::sleep::run(s.db(), s.clock(), None)?;
            v["sleep"] = json!({"day": rep.day, "tasks": rep.tasks.iter().map(|t| t.id).collect::<Vec<_>>()});
            // the fields of every entry (keywords, No AI), then the Range detectors
            let tok = cortex_core::ingest::chunk::Cl100k::new()?;
            let run = cortex_core::range::FieldsRun {
                deps: cortex_core::range::Deps::no_ai(&tok),
                job_id: None,
                batch: cortex_core::range::fields::BATCH,
            };
            let f = cortex_core::range::classify_pending(s.db(), s.clock(), &run)?;
            v["fields"] = serde_json::to_value(f).unwrap_or(Value::Null);
            let now = s.now();
            v["range"] = write(&s, |c, _| {
                let (objects, bridges) = cortex_core::range_detect::detect_bridges(c, now)?;
                let (records, transfers, method) =
                    cortex_core::range_detect::detect_transfers(c, now)?;
                let scored = cortex_core::witness::compute_all(c, now)?;
                Ok(json!({"objects": objects, "bridges": bridges, "records": records,
                          "transfers": transfers, "method": method, "scored": scored}))
            })?;
            Ok(v)
        })
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(|e| ApiError::new("DEMO_FAILED", e.to_string()))?;
        crate::p6a_proxy::launch(s.clone());
        s.emit("brief.written", json!({}));
        Ok(Json(v))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = s;
        Err(ApiError::new(
            "FEATURE_DISABLED",
            "demo data only in development builds",
        ))
    }
}
