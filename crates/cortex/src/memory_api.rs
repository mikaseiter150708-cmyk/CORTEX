//! REST routes of the Lessons view and the Inbox (08 §5.4, §5.5; 05 §8–§9): the lessons list, one
//! lesson with its evidence and history, what a person does with a lesson (confirm, edit, archive,
//! restore), the Inbox cards and their answers. Thin: every handler opens a connection or one
//! write transaction and calls `cortex_core::memory_view`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::directions::predict;
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::memory_view::{self as view, LessonEdit, LessonQuery};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

type St = AxState<Arc<State>>;

/// The routes of the two views, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/inbox/counts", get(counts))
        .route("/api/lessons", get(lessons))
        .route("/api/lessons/{id}", get(lesson).patch(lesson_edit))
        .route("/api/lessons/{id}/{action}", post(lesson_action))
        .route("/api/inbox", get(inbox))
        .route("/api/inbox/{id}/{action}", post(inbox_action))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

/// Run `f` in one write transaction.
fn write<T>(
    s: &State,
    f: impl FnOnce(&Connection) -> cortex_core::Result<T>,
) -> cortex_core::Result<T> {
    let mut w = s.db().writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let out = f(&tx)?;
    tx.commit()?;
    Ok(out)
}

/// The tokenizer for the one chunk of an edited rule; loaded once.
fn tokens() -> cortex_core::Result<&'static Cl100k> {
    static TOK: OnceLock<Cl100k> = OnceLock::new();
    if let Some(t) = TOK.get() {
        return Ok(t);
    }
    let t = Cl100k::new()?;
    Ok(TOK.get_or_init(|| t))
}

/// The person: the app's own window or an interactive terminal (07 §4.1). What a person confirms,
/// edits, archives or answers is the one thing no run overwrites, so nobody else may write it.
fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(ApiError::new(
            "NEEDS_CONFIRMATION",
            "a decision about your memory can only be made by you",
        )
        .hint("Run the command in your own terminal, or use the app."))
    }
}

fn to_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The numbers next to "You" and "Review" in the sidebar (08 §4.3).
async fn counts(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || {
            let conn = s.db().reader()?;
            let now = s.now();
            let lessons: i64 = conn.query_row(
                "SELECT count(*) FROM lessons WHERE status = 'active' AND reviewed = 0",
                [],
                |r| r.get(0),
            )?;
            let inbox: i64 = conn.query_row(
                "SELECT count(*) FROM inbox_items WHERE status = 'open' \
                    OR (status = 'snoozed' AND coalesce(snoozed_until, 0) <= ?1)",
                [now],
                |r| r.get(0),
            )?;
            Ok(json!({"lessons_new": lessons, "inbox_open": inbox}))
        })
        .await?,
    ))
}

async fn lessons(AxState(s): St, Query(q): Query<LessonQuery>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || {
            let conn = s.db().reader()?;
            Ok(to_json(&view::list_lessons(&conn, &q, s.now())?))
        })
        .await?,
    ))
}

async fn lesson(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || {
            let conn = s.db().reader()?;
            Ok(json!({"lesson": view::lesson_detail(&conn, &id)?}))
        })
        .await?,
    ))
}

async fn lesson_edit(
    AxState(s): St,
    Path(id): Path<String>,
    headers: HeaderMap,
    confirmed: Option<axum::Extension<crate::confirm::Confirmed>>,
    Json(body): Json<LessonEdit>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let opening = crate::confirm::opening(confirmed);
    Ok(Json(
        blocking(move || {
            let now = s.now();
            let tok = tokens()?;
            write(&s, |c| {
                let changed = view::edit(c, &id, &body, tok, now, opening)?;
                Ok(json!({"changed": changed, "lesson": view::lesson_detail(c, &id)?}))
            })
        })
        .await?,
    ))
}

async fn lesson_action(
    AxState(s): St,
    Path((id, action)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    if !matches!(action.as_str(), "confirm" | "archive" | "restore") {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            format!("unknown action: {action}"),
        ));
    }
    Ok(Json(
        blocking(move || {
            let now = s.now();
            let tok = tokens()?;
            write(&s, |c| {
                match action.as_str() {
                    "confirm" => view::confirm(c, &id, now)?,
                    "archive" => {
                        view::archive(c, &id, tok, now)?;
                    }
                    _ => {
                        view::restore(c, &id, tok, now)?;
                    }
                }
                Ok(json!({"lesson": view::lesson_detail(c, &id)?}))
            })
        })
        .await?,
    ))
}

#[derive(Deserialize)]
struct InboxQuery {
    status: Option<String>,
}

async fn inbox(AxState(s): St, Query(q): Query<InboxQuery>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || {
            let conn = s.db().reader()?;
            Ok(to_json(&view::list_inbox(
                &conn,
                q.status.as_deref(),
                s.now(),
            )?))
        })
        .await?,
    ))
}

#[derive(Deserialize, Default)]
struct Answer {
    action: Option<String>,
    value: Option<String>,
}

async fn inbox_action(
    AxState(s): St,
    Path((id, action)): Path<(String, String)>,
    headers: HeaderMap,
    confirmed: Option<axum::Extension<crate::confirm::Confirmed>>,
    body: Option<Json<Answer>>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    // a move to a more open place needs the person's Touch ID (D-072): the core decides
    let opening = crate::confirm::opening(confirmed);
    let answer = body.map(|Json(a)| a).unwrap_or_default();
    if !matches!(action.as_str(), "resolve" | "dismiss" | "undo") {
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            format!("unknown action: {action}"),
        ));
    }
    Ok(Json(
        blocking(move || {
            let now = s.now();
            let tok = tokens()?;
            write(&s, |c| {
                // a card about a prediction (spec 24) is answered with a sealed entry
                let kind: Option<String> = rusqlite::OptionalExtension::optional(c.query_row(
                    "SELECT kind FROM inbox_items WHERE id = ?1",
                    [&id],
                    |r| r.get(0),
                ))?;
                if kind.as_deref().is_some_and(predict::answers_card) && action != "dismiss" {
                    if action == "resolve" {
                        let Some(a) = answer.action.as_deref() else {
                            return Err(cortex_core::Error::Invalid(
                                "resolve needs the action of the answer".into(),
                            ));
                        };
                        let ledger = cortex_core::ledger::Ledger::load(c, s.clock())?;
                        predict::answer(c, &ledger, &id, a, answer.value.as_deref())?;
                    } else {
                        predict::undo(c, &id, now)?;
                    }
                    return Ok(json!({"item": view::inbox_item(c, &id)?}));
                }
                let item = match action.as_str() {
                    "resolve" => {
                        let Some(a) = answer.action.as_deref() else {
                            return Err(cortex_core::Error::Invalid(
                                "resolve needs the action of the answer".into(),
                            ));
                        };
                        view::resolve(c, &id, a, answer.value.as_deref(), tok, now, opening)?
                    }
                    "dismiss" => view::dismiss(c, &id, now)?,
                    _ => view::undo(c, &id, tok, now, opening)?,
                };
                Ok(json!({"item": item}))
            })
        })
        .await?,
    ))
}

#[cfg(test)]
#[allow(
    clippy::needless_pass_by_value,
    reason = "test helpers take ready-made bodies"
)]
mod tests {
    //! The routes over a real Unix socket, as the CLI and the app's proxy use them. The record is
    //! temporary and its conversation invented; the two lessons jobs run in No-AI mode through the
    //! core functions (what they do is tested in `cortex-core/tests/lessons.rs`).
    use crate::state::State;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use cortex_core::ingest::chunk::Cl100k;
    use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
    use cortex_core::keys::KeySource;
    use cortex_core::ledger::Ledger;
    use cortex_core::lessons::{self, store, Deps};
    use cortex_core::record::ensure_source;
    use cortex_core::{jobs, memory_view};
    use rusqlite::params;
    use serde_json::{json, Value};
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    struct Service {
        _dir: tempfile::TempDir,
        _rt: tokio::runtime::Runtime,
        sock: PathBuf,
        state: Arc<State>,
    }

    fn service() -> Service {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("rec");
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let uid = std::fs::metadata(&folder).unwrap().uid();
        let state = Arc::new(State::new(record, "t".repeat(64), uid, Roots::none()));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let sock = dir.path().join("s.sock");
        assert!(sock.as_os_str().len() < 100, "socket path too long");
        let app = api::router(state.clone()).layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::uds_guard,
        ));
        {
            let _g = rt.enter();
            let uds = tokio::net::UnixListener::bind(&sock).unwrap();
            rt.spawn(async move {
                let _ =
                    axum::serve(uds, app.into_make_service_with_connect_info::<api::Peer>()).await;
            });
        }
        Service {
            _dir: dir,
            _rt: rt,
            sock,
            state,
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
                Duration::from_secs(30),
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

        /// An invented conversation that ended an hour ago, stored through the import pipeline.
        fn talk(&self, name: &str, rows: &[(&str, &str)]) {
            let now = self.state.now();
            let start = now - 3_600_000;
            let messages: Vec<NormMessage> = rows
                .iter()
                .enumerate()
                .map(|(i, (who, text))| NormMessage {
                    external_id: format!("{name}-{i:03}"),
                    speaker: (*who).to_string(),
                    author: if *who == "user" { "human" } else { "machine" }.to_string(),
                    claimed_at_ms: Some(start + i64::try_from(i).unwrap() * 60_000),
                    text: (*text).to_string(),
                    meta: json!({}),
                    ..NormMessage::default()
                })
                .collect();
            let conv = NormConversation {
                external_id: name.to_string(),
                title: Some(name.to_string()),
                meta: json!({}),
                ..NormConversation::default()
            };
            let mut w = self.state.db().writer();
            let source = ensure_source(&w, "claude_code", "Claude Code", None, now).unwrap();
            let tx = w
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            let l = Ledger::load(&tx, self.state.clock()).unwrap();
            let stats = store_batch(
                &tx,
                &l,
                &source,
                "claude_code",
                "claude_code",
                &conv,
                &messages,
                Capture::Import,
            )
            .unwrap();
            assert_eq!(usize::try_from(stats.new).unwrap(), rows.len());
            tx.commit().unwrap();
        }

        /// `detect_lessons` and `merge_lessons` in No-AI mode.
        fn learn(&self) {
            let tok = Cl100k::new().unwrap();
            let deps = Deps::no_ai(&tok);
            for kind in ["detect_lessons", "merge_lessons"] {
                let job = {
                    let w = self.state.db().writer();
                    let now = self.state.now();
                    jobs::enqueue(&w, kind, &json!({}), 50, None, now).unwrap();
                    jobs::claim(&w, "test", now).unwrap().unwrap().id
                };
                if kind == "detect_lessons" {
                    lessons::run_detect_job(self.state.db(), self.state.clock(), &job, &deps)
                        .unwrap();
                } else {
                    lessons::run_merge_job(self.state.db(), self.state.clock(), &job, &deps)
                        .unwrap();
                }
            }
        }
    }

    const RENDER: &[(&str, &str)] = &[
        ("user", "render the scene in 4k"),
        ("assistant", "Starting now: blender -b drift.blend -a (4096 samples, about 3 h 40 min)."),
        ("user", "STOP. always ask before you start a long render, it blocks my mac. i told you that before"),
        ("assistant", "Understood, cancelled. From now on I ask before every long render."),
    ];

    #[test]
    fn lessons_list_detail_and_the_person_s_actions() {
        let s = service();
        let v = s.ok("GET", "/api/lessons", None);
        assert_eq!(
            (v["total"].as_i64(), v["lessons"].as_array().map(Vec::len)),
            (Some(0), Some(0))
        );
        s.talk("render", RENDER);
        s.learn();
        let v = s.ok("GET", "/api/lessons?status=active&sort=severity", None);
        assert_eq!(v["total"], 1, "{v}");
        assert_eq!(v["counts"]["new"], 1);
        let l = &v["lessons"][0];
        let id = l["id"].as_str().unwrap().to_string();
        assert_eq!(l["clients"], json!(["Claude Code"]));
        assert_eq!(l["marks"]["confirmed"], false);
        assert_eq!(s.ok("GET", "/api/inbox/counts", None)["lessons_new"], 1);

        // the detail quotes the person's words exactly as they stand in the record
        let d = s.ok("GET", &format!("/api/lessons/{id}"), None)["lesson"].clone();
        let mine: Vec<&Value> = d["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["mine"] == true)
            .collect();
        assert_eq!(mine.len(), 1);
        let quote = mine[0]["quote"].as_str().unwrap();
        assert!(
            RENDER[2].1.contains(quote) && quote.contains("ask before you start a long render"),
            "{quote}"
        );
        assert!(mine[0]["record_id"].as_str().unwrap().starts_with("rec_"));
        assert_eq!(d["history"][0]["event"], "created");

        // only the person decides
        let (status, v) = s.call_as(false, "POST", &format!("/api/lessons/{id}/confirm"), None);
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("NEEDS_CONFIRMATION"))
        );

        let d = s.ok("POST", &format!("/api/lessons/{id}/confirm"), None)["lesson"].clone();
        assert_eq!(d["confidence"], 1.0);
        assert_eq!(d["marks"]["confirmed"], true);
        assert_eq!(d["history"][0]["event"], "confirmed");
        assert_eq!(s.ok("GET", "/api/inbox/counts", None)["lessons_new"], 0);

        let v = s.ok(
            "PATCH",
            &format!("/api/lessons/{id}"),
            Some(json!({"rule": "Ask before any render longer than five minutes.", "severity": "critical"})),
        );
        assert_eq!(v["changed"], json!(["rule", "severity"]));
        assert_eq!(
            v["lesson"]["rule"],
            "Ask before any render longer than five minutes."
        );
        assert_eq!(v["lesson"]["history"][0]["event"], "edited");
        let (status, v) = s.call(
            "PATCH",
            &format!("/api/lessons/{id}"),
            Some(json!({"rule": "  "})),
        );
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (400, Some("INVALID_ARGUMENT"))
        );
        let (status, _) = s.call("PATCH", "/api/lessons/les_nope", Some(json!({"rule": "x"})));
        assert_eq!(status, 404);

        // the marks the lessons step looks for
        {
            let w = s.state.db().writer();
            let h = store::human(&w, &id).unwrap();
            assert!(
                h.confirmed && h.edited && h.locked("rule") && h.locked("severity") && !h.archived
            );
        }
        let d = s.ok("POST", &format!("/api/lessons/{id}/archive"), None)["lesson"].clone();
        assert_eq!(
            (d["status"].as_str(), d["marks"]["archived"].as_bool()),
            (Some("archived"), Some(true))
        );
        assert_eq!(s.ok("GET", "/api/lessons?status=active", None)["total"], 0);
        assert_eq!(
            s.ok("GET", "/api/lessons?q=five%20minutes", None)["total"],
            1
        );
        let d = s.ok("POST", &format!("/api/lessons/{id}/restore"), None)["lesson"].clone();
        assert_eq!(
            (d["status"].as_str(), d["marks"]["archived"].as_bool()),
            (Some("active"), Some(false))
        );
        let (status, _) = s.call("POST", &format!("/api/lessons/{id}/explode"), None);
        assert_eq!(status, 400);
        let (status, _) = s.call("GET", "/api/lessons?sort=colour", None);
        assert_eq!(status, 400);
    }

    #[test]
    fn inbox_answer_dismiss_and_undo() {
        let s = service();
        assert_eq!(s.ok("GET", "/api/inbox", None)["items"], json!([]));
        s.talk("render", RENDER);
        s.learn();
        let id = s.ok("GET", "/api/lessons", None)["lessons"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        // the person archives the rule; a later correction asks whether to bring it back
        s.ok("POST", &format!("/api/lessons/{id}/archive"), None);
        let card = {
            let w = s.state.db().writer();
            let record: String = w
                .query_row(
                    "SELECT id FROM records WHERE speaker = 'user' ORDER BY num DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let rule: String = w
                .query_row("SELECT rule FROM lessons WHERE id = ?1", params![id], |r| {
                    r.get(0)
                })
                .unwrap();
            store::inbox(
                &w,
                store::INBOX_ARCHIVED,
                &id,
                &json!({"title": "A rule you archived was corrected again", "rule": rule, "record": record}),
                s.state.now(),
            )
            .unwrap()
        };
        let v = s.ok("GET", "/api/inbox", None);
        assert_eq!(
            (
                v["counts"]["open"].as_i64(),
                v["counts"]["lessons"].as_i64()
            ),
            (Some(1), Some(1))
        );
        let item = &v["items"][0];
        assert_eq!(item["head"], "ARCHIVED RULE CORRECTED AGAIN");
        assert_eq!(item["actions"][0]["id"], "restore");
        assert!(item["body"]["record"]["excerpt"]
            .as_str()
            .unwrap()
            .starts_with("STOP."));
        assert_eq!(s.ok("GET", "/api/inbox/counts", None)["inbox_open"], 1);

        let (status, v) = s.call(
            "POST",
            &format!("/api/inbox/{card}/resolve"),
            Some(json!({"action": "nope"})),
        );
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (400, Some("INVALID_ARGUMENT"))
        );
        let (status, _) = s.call_as(false, "POST", &format!("/api/inbox/{card}/dismiss"), None);
        assert_eq!(status, 409);

        let v = s.ok(
            "POST",
            &format!("/api/inbox/{card}/resolve"),
            Some(json!({"action": "restore"})),
        );
        assert_eq!(v["item"]["status"], "resolved");
        assert_eq!(v["item"]["resolution"]["label"], "Restore rule");
        assert!(v["item"]["resolution"].get("undo").is_none());
        assert_eq!(
            s.ok("GET", &format!("/api/lessons/{id}"), None)["lesson"]["status"],
            "active"
        );
        assert_eq!(s.ok("GET", "/api/inbox", None)["items"], json!([]));
        assert_eq!(
            s.ok("GET", "/api/inbox?status=done", None)["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        // answered: a second answer is refused until it is undone
        let (status, _) = s.call("POST", &format!("/api/inbox/{card}/dismiss"), None);
        assert_eq!(status, 400);

        let v = s.ok("POST", &format!("/api/inbox/{card}/undo"), None);
        assert_eq!(v["item"]["status"], "open");
        assert_eq!(
            s.ok("GET", &format!("/api/lessons/{id}"), None)["lesson"]["status"],
            "archived"
        );
        let v = s.ok("POST", &format!("/api/inbox/{card}/dismiss"), None);
        assert_eq!(v["item"]["status"], "dismissed");
        let (status, _) = s.call("POST", "/api/inbox/inb_nope/undo", None);
        assert_eq!(status, 404);
        // the views read through the same functions the tests of the core check
        let w = s.state.db().writer();
        assert_eq!(
            memory_view::list_inbox(&w, Some("done"), s.state.now())
                .unwrap()
                .items
                .len(),
            1
        );
    }
}
