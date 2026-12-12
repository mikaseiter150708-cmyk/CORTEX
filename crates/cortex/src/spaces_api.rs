//! REST routes of two pages: Navigator → Spaces (08 §5.6) and Lab → Directions (08 §5.11; 07 §7
//! "Gedächtnis": `GET /api/directions`, `GET /api/dead-ends`). Thin: every handler opens a reader
//! or one write transaction and calls `cortex_core::spaces_view` / `directions_view`. Every write
//! here is a decision of the person (the app's window or an interactive terminal); it is marked in
//! `human_overrides`, so no later run takes it back. The list for the front end is
//! `docs/api/spaces_directions.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::directions_view::{self, DirectionPatch, Filter, NewDirection, NewOutcome};
use cortex_core::ledger::Ledger;
use cortex_core::spaces_view::{self, NewSpace, SpacePatch};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes of the Spaces and the Directions page, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/spaces", get(spaces).post(space_create))
        .route("/api/spaces/order", post(spaces_order))
        .route("/api/spaces/move", post(space_move))
        .route(
            "/api/spaces/{id}",
            axum::routing::patch(space_patch).delete(space_delete),
        )
        .route("/api/directions", get(directions).post(direction_add))
        .route(
            "/api/directions/{id}",
            get(direction_get)
                .patch(direction_patch)
                .delete(direction_remove),
        )
        .route("/api/directions/{id}/outcome", post(direction_outcome))
        .route("/api/dead-ends", get(dead_ends))
        .route(
            "/api/dead-ends/{id}",
            get(direction_get)
                .patch(direction_patch)
                .delete(direction_remove),
        )
}

/// Core errors as door errors: a name that is taken is a conflict, opening a sensitive space
/// without the person's yes is `NEEDS_CONFIRMATION` (both 409), the rest as everywhere.
fn door(e: cortex_core::Error) -> ApiError {
    match &e {
        cortex_core::Error::Invalid(m) if m.starts_with(spaces_view::NAME_TAKEN) => {
            ApiError::new("CONFLICT", m.clone())
        }
        cortex_core::Error::Invalid(m) if m.starts_with(spaces_view::NEEDS_YES) => {
            ApiError::new("NEEDS_CONFIRMATION", m.clone())
                .hint("Send the same change again with \"confirm\": true.")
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

/// The person: the app's own window or an interactive terminal (07 §4.1). Where things belong,
/// what an AI may read and what became of an idea are theirs to decide; another caller is told so.
fn person(headers: &HeaderMap) -> ApiResult<()> {
    // the service's own mark of the caller's class (spec 23 §2), never a header of the client
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(
            ApiError::new("NEEDS_CONFIRMATION", "this can only be decided by you")
                .hint("Run the command in your own terminal, or use the app."),
        )
    }
}

// ------------------------------------------------------------------------------------------------
// spaces
// ------------------------------------------------------------------------------------------------

/// `GET /api/spaces`: every space in the person's order with its counts, and `unsorted`.
async fn spaces(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || spaces_view::list(&*s.db().reader()?)).await?,
    ))
}

#[derive(Deserialize)]
struct SpaceBody {
    name: String,
    description: Option<String>,
    color: Option<String>,
    ai_access: Option<String>,
}

/// `POST /api/spaces`: make a space.
async fn space_create(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<SpaceBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = blocking(move || {
        write(&s, |c, l| {
            spaces_view::create(
                c,
                l.clock.now_ms(),
                &NewSpace {
                    name: b.name,
                    description: b.description,
                    color: b.color,
                    ai_access: b.ai_access,
                },
            )
        })
    })
    .await?;
    Ok(Json(json!({ "space": v })))
}

#[derive(Deserialize)]
struct SpacePatchBody {
    name: Option<String>,
    description: Option<String>,
    color: Option<String>,
    ai_access: Option<String>,
    sealed: Option<bool>,
    #[serde(default)]
    confirm: bool,
}

/// `PATCH /api/spaces/{id}`: rename, describe, colour, set `ai_access`, seal or unseal.
async fn space_patch(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<SpacePatchBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let v = blocking(move || {
        write(&s, |c, l| {
            spaces_view::update(
                c,
                l.clock.now_ms(),
                &id,
                &SpacePatch {
                    name: b.name,
                    description: b.description,
                    color: b.color,
                    ai_access: b.ai_access,
                    sealed: b.sealed,
                    confirmed: b.confirm,
                },
            )
        })
    })
    .await?;
    Ok(Json(json!({ "space": v })))
}

/// `DELETE /api/spaces/{id}`: its entries become unsorted, nothing is forgotten.
async fn space_delete(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || write(&s, |c, _| spaces_view::delete(c, &id))).await?,
    ))
}

#[derive(Deserialize)]
struct OrderBody {
    ids: Vec<String>,
}

/// `POST /api/spaces/order`: the person's order; answers like `GET /api/spaces`.
async fn spaces_order(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<OrderBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || write(&s, |c, _| spaces_view::reorder(c, &b.ids))).await?,
    ))
}

#[derive(Deserialize)]
struct MoveBody {
    object_type: String,
    object_id: String,
    /// `spc_…`, or `null` for "Leave unsorted".
    space: Option<String>,
}

/// `POST /api/spaces/move`: put a conversation, a project or a record into a space.
async fn space_move(
    AxState(s): St,
    headers: HeaderMap,
    confirmed: Option<axum::Extension<crate::confirm::Confirmed>>,
    Json(b): Json<MoveBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    // a move to a more open place needs the person's Touch ID (D-072): the core decides
    let opening = crate::confirm::opening(confirmed);
    Ok(Json(
        blocking(move || {
            write(&s, |c, l| {
                spaces_view::move_to(
                    c,
                    l.clock.now_ms(),
                    &b.object_type,
                    &b.object_id,
                    b.space.as_deref(),
                    opening,
                )
            })
        })
        .await?,
    ))
}

// ------------------------------------------------------------------------------------------------
// directions and dead ends
// ------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct DirectionsQ {
    status: Option<String>,
    kind: Option<String>,
    project: Option<String>,
    space: Option<String>,
    q: Option<String>,
    limit: Option<i64>,
}

impl DirectionsQ {
    fn filter(self) -> cortex_core::Result<Filter> {
        Filter::new(
            self.status,
            self.kind,
            self.project,
            self.space,
            self.q,
            self.limit,
        )
    }
}

/// Today in the ledger time zone (the filter `Due` of spec 24).
fn today(s: &State, c: &Connection) -> cortex_core::Result<String> {
    let l = Ledger::load(c, s.clock())?;
    Ok(l.day(s.now()))
}

/// `GET /api/directions`: both columns of the page with the counts of the status segment. The
/// count of the predictions (spec 24 §6) is the person's: it never goes to an AI, so a caller that
/// is not the person gets the page without it.
async fn directions(
    AxState(s): St,
    headers: HeaderMap,
    Query(q): Query<DirectionsQ>,
) -> ApiResult<Json<Value>> {
    let mine = crate::caller::person(&headers);
    let mut v = blocking(move || {
        let c = s.db().reader()?;
        let f = q.filter()?.on(today(&s, &c)?);
        directions_view::list(&c, &f)
    })
    .await?;
    if !mine {
        if let Some(o) = v.as_object_mut() {
            o.remove("predictions");
        }
    }
    Ok(Json(v))
}

/// `GET /api/dead-ends` (07 §7): the dead ends alone, same filters (`project`, `space`, `q`).
async fn dead_ends(AxState(s): St, Query(q): Query<DirectionsQ>) -> ApiResult<Json<Value>> {
    let mut v = blocking(move || {
        let c = s.db().reader()?;
        let f = q.filter()?.on(today(&s, &c)?);
        directions_view::list(&c, &f)
    })
    .await?;
    Ok(Json(
        json!({"dead_ends": v["dead_ends"].take(), "count": v["counts"]["dead_ends"]}),
    ))
}

/// `GET /api/directions/{id}` and `GET /api/dead-ends/{id}`: one with its evidence.
async fn direction_get(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || directions_view::get(&*s.db().reader()?, &id)).await?,
    ))
}

#[derive(Deserialize)]
struct DirectionBody {
    statement: String,
    kind: Option<String>,
    space: Option<String>,
    project: Option<String>,
    /// Spec 24 §4.1: with `check_by` the sentence is sealed as a prediction.
    holds_if: Option<String>,
    check_by: Option<String>,
    /// Whole percent 1–99.
    probability: Option<u8>,
}

/// `POST /api/directions`: the person adds a direction; their sentence is sealed as a record.
async fn direction_add(
    AxState(s): St,
    headers: HeaderMap,
    Json(b): Json<DirectionBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    let s2 = s.clone();
    let source = if b.check_by.as_deref().is_some_and(|d| !d.trim().is_empty()) {
        cortex_core::directions::predict::SOURCE_KIND
    } else {
        "quick_capture"
    };
    let v = blocking(move || {
        write(&s2, |c, l| {
            directions_view::add(
                c,
                l,
                &NewDirection {
                    statement: b.statement,
                    kind: b.kind,
                    space: b.space,
                    project: b.project,
                    holds_if: b.holds_if,
                    check_by: b.check_by,
                    probability: b.probability,
                },
            )
        })
    })
    .await?;
    s.emit(
        "records.added",
        json!({"ids": [v["direction"]["first_record_id"]], "source": source, "live": true}),
    );
    s.wake_worker();
    Ok(Json(v))
}

#[derive(Deserialize)]
struct OutcomeBody {
    /// `held` | `failed` | `tested` | `dropped`.
    result: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    evidence: Vec<String>,
}

/// `POST /api/directions/{id}/outcome`: a new sealed entry; the idea itself stays unchanged.
async fn direction_outcome(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<OutcomeBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || {
            write(&s, |c, l| {
                directions_view::record_outcome(
                    c,
                    l,
                    &id,
                    &NewOutcome {
                        status: b.result,
                        text: b.text,
                        evidence: b.evidence,
                    },
                )
            })
        })
        .await?,
    ))
}

#[derive(Deserialize)]
struct DirectionPatchBody {
    statement: Option<String>,
    /// `open` reopens.
    status: Option<String>,
}

/// `PATCH /api/directions/{id}` and `PATCH /api/dead-ends/{id}`: edit the statement, reopen.
async fn direction_patch(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<DirectionPatchBody>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || {
            write(&s, |c, l| {
                directions_view::update(
                    c,
                    l.clock.now_ms(),
                    &id,
                    &DirectionPatch {
                        statement: b.statement,
                        status: b.status,
                    },
                )
            })
        })
        .await?,
    ))
}

/// `DELETE /api/directions/{id}` and `DELETE /api/dead-ends/{id}`: remove what is no idea of the
/// person's. The records and the ledger stay as they are.
async fn direction_remove(
    AxState(s): St,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    person(&headers)?;
    Ok(Json(
        blocking(move || write(&s, |c, l| directions_view::remove(c, l.clock.now_ms(), &id)))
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
    //! in a temporary folder and holds only what the test writes; no worker runs.
    use crate::state::State;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use cortex_core::keys::KeySource;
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
        /// The person's own words, sealed live; returns the record id and its ledger seq.
        fn say(&self, text: &str) -> (String, i64) {
            let v = self.ok("POST", "/api/add", Some(json!({"text": text})));
            (
                v["id"].as_str().unwrap().to_string(),
                v["seq"].as_i64().unwrap(),
            )
        }
        fn one<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
            self.state
                .db()
                .reader()
                .unwrap()
                .query_row(sql, [], |r| r.get(0))
                .unwrap()
        }
    }

    #[test]
    fn the_new_routes_are_closed_while_the_record_is_locked() {
        use axum::http::Method;
        for (m, p) in [
            (Method::GET, "/api/spaces"),
            (Method::POST, "/api/spaces/move"),
            (Method::GET, "/api/directions"),
            (Method::GET, "/api/dead-ends"),
            (Method::POST, "/api/directions/dir_x/outcome"),
        ] {
            assert!(!crate::lock::open_while_locked(&m, p), "{p}");
        }
    }

    #[test]
    fn spaces_are_made_changed_ordered_and_deleted() {
        let s = service();
        let v = s.ok("GET", "/api/spaces", None);
        assert_eq!(v["spaces"], json!([]));
        let (rec, _) = s.say("Where does the schema live?");
        assert_eq!(s.ok("GET", "/api/spaces", None)["unsorted"]["records"], 1);

        let a = s.ok("POST", "/api/spaces", Some(json!({"name": "Building"})));
        let a = a["space"].clone();
        assert_eq!(a["ai_access"], "all");
        assert_eq!(a["sort"], 1);
        let aid = a["id"].as_str().unwrap().to_string();
        let b = s.ok(
            "POST",
            "/api/spaces",
            Some(json!({"name": "Medical", "description": "Knee rehab"})),
        );
        assert_eq!(b["space"]["ai_access"], "local_only");
        let bid = b["space"]["id"].as_str().unwrap().to_string();

        // a taken name is a conflict; an agent on the socket cannot decide
        let (status, v) = s.call("POST", "/api/spaces", Some(json!({"name": "building"})));
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("CONFLICT"))
        );
        let (status, v) = s.call_as(false, "POST", "/api/spaces", Some(json!({"name": "Other"})));
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("NEEDS_CONFIRMATION"))
        );
        let (status, _) = s.call("POST", "/api/spaces", Some(json!({"name": " "})));
        assert_eq!(status, 400);

        // opening Medical to every AI asks first (08 §5.6)
        let path = format!("/api/spaces/{bid}");
        let (status, v) = s.call("PATCH", &path, Some(json!({"ai_access": "all"})));
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("NEEDS_CONFIRMATION"))
        );
        let v = s.ok(
            "PATCH",
            &path,
            Some(json!({"ai_access": "all", "confirm": true})),
        );
        assert_eq!(v["space"]["ai_access"], "all");
        let v = s.ok(
            "PATCH",
            &path,
            Some(json!({"name": "Health", "sealed": true, "ai_access": "none"})),
        );
        assert_eq!(v["space"]["name"], "Health");
        assert_eq!(v["space"]["sealed"], true);
        assert_eq!(v["space"]["ai_access"], "none");
        let (status, _) = s.call(
            "PATCH",
            "/api/spaces/spc_00000000000000000000000000",
            Some(json!({"name": "X"})),
        );
        assert_eq!(status, 404);

        let v = s.ok(
            "POST",
            "/api/spaces/order",
            Some(json!({"ids": [bid.clone(), aid.clone()]})),
        );
        assert_eq!(v["spaces"][0]["id"], bid.as_str());
        assert_eq!(v["spaces"][1]["id"], aid.as_str());

        // move a record in: the count follows, the mark is written
        let v = s.ok(
            "POST",
            "/api/spaces/move",
            Some(json!({"object_type": "record", "object_id": rec, "space": aid})),
        );
        assert_eq!(v["records"], 1);
        let v = s.ok("GET", "/api/spaces", None);
        assert_eq!(v["spaces"][1]["records"], 1);
        assert_eq!(v["unsorted"]["records"], 0);
        let mark: String = s.one(
            "SELECT value FROM human_overrides WHERE object_type = 'record' AND field = 'space'",
        );
        assert_eq!(mark, aid);
        let conv: String = s.one("SELECT id FROM conversations LIMIT 1");
        let v = s.ok(
            "POST",
            "/api/spaces/move",
            Some(json!({"object_type": "conversation", "object_id": conv, "space": null})),
        );
        assert_eq!(v["records"], 0, "the record placed by hand stays");
        let (status, _) = s.call(
            "POST",
            "/api/spaces/move",
            Some(json!({"object_type": "note", "object_id": "x", "space": null})),
        );
        assert_eq!(status, 400);

        let v = s.ok("DELETE", &format!("/api/spaces/{aid}"), None);
        assert_eq!(v, json!({"deleted": true, "records": 1, "notes": 0}));
        let v = s.ok("GET", "/api/spaces", None);
        assert_eq!(v["spaces"].as_array().unwrap().len(), 1);
        assert_eq!(v["unsorted"]["records"], 1);
        let (status, _) = s.call("DELETE", &format!("/api/spaces/{aid}"), None);
        assert_eq!(status, 404);
    }

    #[test]
    fn directions_are_listed_added_given_an_outcome_and_removed() {
        let s = service();
        let v = s.ok("GET", "/api/directions", None);
        assert_eq!(v["directions"], json!([]));
        assert_eq!(v["counts"]["all"], 0);

        let v = s.ok(
            "POST",
            "/api/directions",
            Some(json!({"statement": "What if pricing were per seat?", "kind": "hypothesis"})),
        );
        let id = v["direction"]["id"].as_str().unwrap().to_string();
        assert_eq!(v["direction"]["status"], "open");
        assert_eq!(v["direction"]["by_person"], true);
        assert_eq!(v["evidence"][0]["quote"], "What if pricing were per seat?");
        let first_seq = v["direction"]["first_seq"].as_i64().unwrap();
        let (status, _) = s.call("POST", "/api/directions", Some(json!({"statement": ""})));
        assert_eq!(status, 400);
        let (status, v) = s.call_as(
            false,
            "POST",
            "/api/directions",
            Some(json!({"statement": "An agent's idea"})),
        );
        assert_eq!(
            (status, v["error"]["code"].as_str()),
            (409, Some("NEEDS_CONFIRMATION"))
        );

        // a dead end as the detection step stores it
        let (rec, seq) = s.say("I tried the survey, it won't get enough answers");
        let dead = cortex_core::ids::new_id("dead");
        {
            let w = s.state.db().writer();
            w.execute(
                "INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by, kind, confidence) \
                 VALUES (?1, 'Survey for the thesis', 'It will not get enough answers.', ?2, 1, 1, 'ai', 'failed_attempt', 0.35)",
                rusqlite::params![dead, seq],
            )
            .unwrap();
            w.execute(
                "INSERT INTO provenance(object_type, object_id, record_id, quote_start, quote_end, created_at) \
                 VALUES ('dead_end', ?1, ?2, 2, 22, 1)",
                rusqlite::params![dead, rec],
            )
            .unwrap();
        }
        let v = s.ok("GET", "/api/directions?status=open&q=seat", None);
        assert_eq!(v["directions"].as_array().unwrap().len(), 1);
        assert_eq!(v["dead_ends"], json!([]));
        let v = s.ok("GET", "/api/dead-ends?q=survey", None);
        assert_eq!(v["count"], 1);
        assert_eq!(v["dead_ends"][0]["unconfirmed"], true);
        let v = s.ok("GET", &format!("/api/dead-ends/{dead}"), None);
        assert_eq!(v["evidence"][0]["quote"], "tried the survey, it");
        let (status, _) = s.call("GET", "/api/directions?status=done", None);
        assert_eq!(status, 400);
        let (status, _) = s.call(
            "GET",
            "/api/directions/dir_00000000000000000000000000",
            None,
        );
        assert_eq!(status, 404);

        // record an outcome: a new sealed entry that refers to the first one
        let path = format!("/api/directions/{id}/outcome");
        let (status, _) = s.call("POST", &path, Some(json!({"result": "done"})));
        assert_eq!(status, 400);
        let (status, _) = s.call_as(false, "POST", &path, Some(json!({"result": "held"})));
        assert_eq!(status, 409);
        let v = s.ok(
            "POST",
            &path,
            Some(json!({"result": "held", "text": "Three clients took it.", "evidence": [rec]})),
        );
        assert_eq!(v["direction"]["status"], "held");
        assert_eq!(
            v["direction"]["statement"],
            "What if pricing were per seat?"
        );
        assert_eq!(v["outcomes"][0]["note"], "Three clients took it.");
        let out_seq = v["outcome_seq"].as_i64().unwrap();
        let refers: i64 = s.one(&format!(
            "SELECT refers_to_seq FROM ledger_entries WHERE seq = {out_seq} AND op = 'outcome'"
        ));
        assert_eq!(refers, first_seq);
        let v = s.ok("GET", "/api/directions?status=held", None);
        assert_eq!(v["counts"]["held"], 1);
        assert_eq!(v["directions"][0]["lifeline"][1]["what"], "held");

        // edit the words and reopen, both the person's
        let path = format!("/api/directions/{id}");
        let v = s.ok(
            "PATCH",
            &path,
            Some(json!({"statement": "What if pricing were per seat, yearly?"})),
        );
        assert_eq!(
            v["direction"]["statement"],
            "What if pricing were per seat, yearly?"
        );
        let v = s.ok("PATCH", &path, Some(json!({"status": "open"})));
        assert_eq!(v["direction"]["status"], "open");
        assert_eq!(v["outcomes"].as_array().unwrap().len(), 1);
        let (status, _) = s.call("PATCH", &path, Some(json!({"status": "held"})));
        assert_eq!(status, 400);
        let (status, _) = s.call_as(false, "PATCH", &path, Some(json!({"status": "open"})));
        assert_eq!(status, 409);

        // remove the dead end: gone from the page, the record stays
        let v = s.ok("DELETE", &format!("/api/dead-ends/{dead}"), None);
        assert_eq!(v["removed"], dead.as_str());
        assert_eq!(s.ok("GET", "/api/dead-ends", None)["count"], 0);
        let (status, _) = s.call("GET", &format!("/api/records/{rec}"), None);
        assert_eq!(status, 200);
        let v = s.ok("POST", "/api/verify", Some(json!({})));
        assert_ne!(
            v["result"], "broken",
            "the chain holds with the outcome entry"
        );
    }

    #[test]
    fn a_hypothesis_with_a_check_date_is_sealed_counted_for_the_person_only_and_answered_in_the_inbox(
    ) {
        // spec 24 §4.1, §5, §6 over the routes the app uses
        let s = service();
        let today = {
            let r = s.state.db().reader().unwrap();
            cortex_core::ledger::Ledger::load(&r, s.state.clock())
                .unwrap()
                .day(s.state.now())
        };
        let by = cortex_core::directions::predict::due_until(&today);
        let v = s.ok(
            "POST",
            "/api/directions",
            Some(json!({"statement": "The beta ships to ten outside users", "kind": "hypothesis",
                        "holds_if": "Ten people outside the team run it", "check_by": by, "probability": 70})),
        );
        let id = v["direction"]["id"].as_str().unwrap().to_string();
        assert_eq!(v["direction"]["kind"], "hypothesis");
        assert_eq!(v["direction"]["prediction"]["check_by"], by);
        assert_eq!(
            v["direction"]["prediction"]["criterion"],
            "Ten people outside the team run it"
        );
        assert_eq!(v["direction"]["prediction"]["probability"], 0.7);
        let seq = v["direction"]["prediction"]["commit_seq"].as_i64().unwrap();
        let text: String = s.one(&format!(
            "SELECT text FROM records WHERE ledger_seq = {seq}"
        ));
        assert!(text.starts_with("Prediction: The beta ships to ten outside users\nHolds if: "));
        // a check date without Holds if, or not after today, is refused
        let (status, _) = s.call(
            "POST",
            "/api/directions",
            Some(json!({"statement": "x", "kind": "hypothesis", "check_by": by})),
        );
        assert_eq!(status, 400);
        let (status, _) = s.call(
            "POST",
            "/api/directions",
            Some(
                json!({"statement": "x", "kind": "hypothesis", "holds_if": "y", "check_by": today}),
            ),
        );
        assert_eq!(status, 400);

        // the filter Due (the date is 14 days away) with the count and its base — for the person only
        let v = s.ok("GET", "/api/directions?status=due", None);
        assert_eq!(v["counts"]["due"], 1);
        assert_eq!(v["directions"][0]["id"], id.as_str());
        assert_eq!(
            v["predictions"],
            json!({"checked": 0, "held": 0, "failed": 0, "void": 0, "open": 1, "total": 1})
        );
        let (status, v) = s.call_as(false, "GET", "/api/directions?status=due", None);
        assert_eq!(status, 200);
        assert_eq!(v["counts"]["due"], 1);
        assert!(
            v.get("predictions").is_none(),
            "the count never goes to an AI: {v}"
        );

        // an early "Did it hold?" (as J9 asks it); the answer goes through the Inbox route
        let card = {
            let (rec, _) = s.say("The beta runs at ten outside places now");
            let w = s.state.db().writer();
            cortex_core::directions::predict::ask_early(
                &w,
                &id,
                &cortex_core::prefs::Evidence {
                    record_id: rec,
                    quote_start: 0,
                    quote_end: 10,
                },
                Some("confirmed"),
                Some(0.95),
                s.state.now(),
            )
            .unwrap()
            .unwrap()
        };
        let v = s.ok("GET", "/api/inbox", None);
        let item = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == card.as_str())
            .unwrap()
            .clone();
        assert_eq!(item["title"], "Did it hold?");
        assert_eq!(
            item["body"]["direction"]["criterion"],
            "Ten people outside the team run it"
        );
        let path = format!("/api/inbox/{card}/resolve");
        let (status, _) = s.call_as(false, "POST", &path, Some(json!({"action": "held"})));
        assert_eq!(status, 409, "only the person answers");
        let v = s.ok(
            "POST",
            &path,
            Some(json!({"action": "failed", "value": "Only four outside users so far."})),
        );
        assert_eq!(v["item"]["status"], "resolved");
        let reason: String = s.one(&format!(
            "SELECT reason FROM dead_ends WHERE direction_id = '{id}'"
        ));
        assert_eq!(reason, "Only four outside users so far.");
        let by_whom: String = s.one(&format!(
            "SELECT detected_by FROM outcomes WHERE direction_id = '{id}'"
        ));
        assert_eq!(by_whom, "user");
        let v = s.ok("GET", "/api/directions?status=all", None);
        assert_eq!(
            v["predictions"],
            json!({"checked": 1, "held": 0, "failed": 1, "void": 0, "open": 0, "total": 1})
        );
        // taken back: open again, the dead end gone
        s.ok("POST", &format!("/api/inbox/{card}/undo"), None);
        let n: i64 = s.one(&format!(
            "SELECT count(*) FROM dead_ends WHERE direction_id = '{id}'"
        ));
        assert_eq!(n, 0);
        let v = s.ok("GET", "/api/directions?status=due", None);
        assert_eq!(v["predictions"]["open"], 1);
        let v = s.ok("POST", "/api/verify", Some(json!({})));
        assert_ne!(v["result"], "broken");
    }
}
