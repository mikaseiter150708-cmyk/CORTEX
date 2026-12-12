//! Read routes the phase-4 pages need (08 §5.8 Recall Log, §5.10 Memory Inspector; 05 §18.12):
//!
//! * `GET /api/recall-log?since=&client=&q=&limit=&before=` — what the AIs were given, newest first,
//!   with a summary over the same filter (reads, reads per client, mean latency, marked helpful).
//! * `GET /api/recall-log/{id}` — one read: the exact `<cortex_memory>` text that went to the AI and
//!   the delivered objects.
//! * `GET /api/memory/entities?q=&limit=` — people, projects, tools and concepts to inspect.
//! * `GET /api/memory/inspect?entity=` — what the AIs can know about one of them: facts with their
//!   validity, notes, lessons, preferences, decisions and dead ends of its project, and how often any
//!   of it was handed to an AI in the last 30 days.
//!
//! * `POST /api/viz/show` `{topic, range?}` — the sentence and sources beside "show me everything
//!   about …": count, span, first and last, in date order inside the period.
//! * `POST /api/viz/nums` `{ids: [rec_…]}` — the record numbers of record ids (≤ 200), so the canvas can
//!   find the points an answer cites (09 §9.8: a line from the citation to its point).
//!
//! * `POST /api/memory/facts/{id}/edit` `{object}` (person only) — Edit inline (08 §5.10): a new fact
//!   with the person's words, the old one `superseded` by it; nobody's later run undoes it.
//! * `POST /api/memory/facts/{id}/forget` `{confirm}` (person only) — Forget (08 §5.10): without
//!   `confirm` it only says what happens; with it the fact is retracted and stays retracted.
//!
//! Reads on a reader; the two fact routes write. Behind the lock guard like every record route
//! (merged before the guard).
//! Writing feedback is the recall engine's (`POST /api/recall-log/{id}/feedback`).

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// Longest page of the log.
const MAX_ROWS: u32 = 500;
/// Days the "given to AIs" count looks back (08 §5.10).
const GIVEN_DAYS: i64 = 30;

/// The routes, merged into the main router before the lock guard.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/recall-log", get(log_list))
        .route("/api/recall-log/{id}", get(log_one))
        .route("/api/memory/entities", get(entities))
        .route("/api/memory/inspect", get(inspect))
        .route(
            "/api/memory/facts/{id}/edit",
            axum::routing::post(fact_edit),
        )
        .route(
            "/api/memory/facts/{id}/forget",
            axum::routing::post(fact_forget),
        )
        .route("/api/viz/nums", axum::routing::post(nums))
        .route("/api/viz/show", axum::routing::post(show))
}

#[derive(Deserialize)]
struct ShowBody {
    topic: String,
    /// `[from, to]` in ms, both included; absent: the whole record
    range: Option<(i64, i64)>,
}

/// `POST /api/viz/show` `{topic, range?}`: the answer beside "show me everything about …" (08 §5.17
/// step 1) — how many of the topic's entries the window lit in the period, the first and the last,
/// five sources in date order inside it (`cortex_core::recall::show`). Nothing goes to an AI.
async fn show(AxState(s): St, Json(b): Json<ShowBody>) -> ApiResult<Json<Value>> {
    if b.topic.trim().is_empty() {
        return Err(ApiError::new("INVALID_ARGUMENT", "the topic is empty"));
    }
    let a =
        blocking(move || cortex_core::recall::show::show(&*s.db().reader()?, &b.topic, b.range))
            .await?;
    Ok(Json(serde_json::to_value(a).unwrap_or(Value::Null)))
}

/// Most ids per call of `/api/viz/nums`.
const MAX_IDS: usize = 200;

#[derive(Deserialize)]
struct NumsBody {
    ids: Vec<String>,
}

fn record_nums(c: &Connection, ids: &[String]) -> cortex_core::Result<Value> {
    let list = serde_json::to_string(&ids.iter().take(MAX_IDS).collect::<Vec<_>>())
        .unwrap_or_else(|_| "[]".into());
    let mut st =
        c.prepare("SELECT id, num FROM records WHERE id IN (SELECT value FROM json_each(?1))")?;
    let mut out = serde_json::Map::new();
    for row in st.query_map([list], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (id, num) = row?;
        out.insert(id, json!(num));
    }
    Ok(json!({"nums": out}))
}

async fn nums(AxState(s): St, Json(b): Json<NumsBody>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || record_nums(&*s.db().reader()?, &b.ids)).await?,
    ))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

#[derive(Deserialize, Default)]
struct LogQuery {
    /// Only reads at or after this time (ms); the page sends local midnight, 7 or 30 days back.
    since: Option<i64>,
    /// Only reads older than this time (ms): the next page.
    before: Option<i64>,
    client: Option<String>,
    q: Option<String>,
    limit: Option<u32>,
}

/// How many objects of each kind one read gave (`returned` of 03: `[{"t","id","sec",…}]`): lessons,
/// notes (note statements anywhere), dead ends, decisions, preferences and the context passages
/// (records, facts and every other unit of CONTEXT and the carry sections) — together everything the
/// block holds, so a full block never reads "0 L · 0 N" (08 §5.8).
fn gave(returned: &str) -> Value {
    let items: Vec<Value> = serde_json::from_str(returned).unwrap_or_default();
    let (mut l, mut n, mut d, mut dec, mut p, mut passages) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    for i in &items {
        let sec = i.get("sec").and_then(Value::as_str).unwrap_or("");
        let t = i.get("t").and_then(Value::as_str).unwrap_or("");
        match sec {
            "LESSONS" => l += 1,
            "DEAD_ENDS" => d += 1,
            "DECISIONS" => dec += 1,
            "PREFERENCES" => p += 1,
            _ if t.starts_with("note") => n += 1,
            _ => passages += 1,
        }
    }
    json!({"lessons": l, "notes": n, "dead_ends": d, "decisions": dec, "preferences": p, "passages": passages})
}

/// The WHERE clause shared by the page and its summary, with its parameters.
fn log_filter(q: &LogQuery) -> (String, Vec<rusqlite::types::Value>) {
    use rusqlite::types::Value as V;
    let mut w = vec!["1 = 1".to_string()];
    let mut p: Vec<V> = Vec::new();
    if let Some(s) = q.since {
        p.push(V::Integer(s));
        w.push(format!("created_at >= ?{}", p.len()));
    }
    if let Some(c) = q.client.as_deref().filter(|c| !c.is_empty() && *c != "all") {
        p.push(V::Text(c.to_string()));
        w.push(format!("client = ?{}", p.len()));
    }
    if let Some(t) = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let esc = t
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        p.push(V::Text(format!("%{esc}%")));
        w.push(format!(
            "(query LIKE ?{n} ESCAPE '\\' OR task LIKE ?{n} ESCAPE '\\')",
            n = p.len()
        ));
    }
    (w.join(" AND "), p)
}

fn log_page(c: &Connection, q: &LogQuery) -> cortex_core::Result<Value> {
    use rusqlite::types::Value as V;
    let (filter, base) = log_filter(q);
    // summary over the whole filter, not the page
    let (reads, avg, helpful): (i64, Option<i64>, i64) = c.query_row(
        &format!(
            "SELECT count(*), CAST(round(avg(latency_ms)) AS INTEGER), coalesce(sum(helpful = 1), 0) FROM recall_log WHERE {filter}"
        ),
        rusqlite::params_from_iter(base.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut st = c.prepare(&format!(
        "SELECT client, count(*) AS n FROM recall_log WHERE {filter} GROUP BY client ORDER BY n DESC, client"
    ))?;
    let by_client: Vec<Value> = st
        .query_map(rusqlite::params_from_iter(base.iter()), |r| {
            Ok(json!({"client": r.get::<_, String>(0)?, "reads": r.get::<_, i64>(1)?}))
        })?
        .collect::<Result<_, _>>()?;
    // every client that ever read, for the client menu (independent of the filter)
    let mut st = c.prepare("SELECT DISTINCT client FROM recall_log ORDER BY client")?;
    let clients: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;

    let mut p = base;
    let mut w = filter;
    if let Some(b) = q.before {
        p.push(V::Integer(b));
        w.push_str(&format!(" AND created_at < ?{}", p.len()));
    }
    let limit = q.limit.unwrap_or(100).clamp(1, MAX_ROWS);
    p.push(V::Integer(i64::from(limit)));
    let sql = format!(
        "SELECT id, created_at, client, channel, tool, query, task, returned, tokens, latency_ms, helpful, \
           withheld_count, coalesce(mode, '') FROM recall_log WHERE {w} ORDER BY created_at DESC, id DESC LIMIT ?{}",
        p.len()
    );
    let mut st = c.prepare(&sql)?;
    let rows: Vec<Value> = st
        .query_map(rusqlite::params_from_iter(p.iter()), |r| {
            let returned: String = r.get(7)?;
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "at": r.get::<_, i64>(1)?,
                "client": r.get::<_, String>(2)?,
                "channel": r.get::<_, String>(3)?,
                "tool": r.get::<_, String>(4)?,
                "query": r.get::<_, Option<String>>(5)?,
                "task": r.get::<_, Option<String>>(6)?,
                "gave": gave(&returned),
                "tokens": r.get::<_, i64>(8)?,
                "latency_ms": r.get::<_, i64>(9)?,
                "helpful": r.get::<_, Option<i64>>(10)?.map(|h| h == 1),
                "withheld": r.get::<_, i64>(11)?,
                "mode": r.get::<_, String>(12)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let more = rows.len() == limit as usize;
    Ok(json!({
        "summary": {"reads": reads, "avg_ms": avg, "helpful": helpful, "by_client": by_client},
        "clients": clients,
        "rows": rows,
        "more": more,
    }))
}

async fn log_list(AxState(s): St, Query(q): Query<LogQuery>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || log_page(&*s.db().reader()?, &q)).await?,
    ))
}

fn log_detail(c: &Connection, id: &str) -> cortex_core::Result<Option<Value>> {
    let head = c
        .query_row(
            "SELECT id, created_at, client, tool, query, packed_text, tokens, latency_ms, helpful \
             FROM recall_log WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "at": r.get::<_, i64>(1)?,
                    "client": r.get::<_, String>(2)?,
                    "tool": r.get::<_, String>(3)?,
                    "query": r.get::<_, Option<String>>(4)?,
                    "text": r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    "tokens": r.get::<_, i64>(6)?,
                    "latency_ms": r.get::<_, i64>(7)?,
                    "helpful": r.get::<_, Option<i64>>(8)?.map(|h| h == 1),
                }))
            },
        )
        .optional()?;
    let Some(mut head) = head else {
        return Ok(None);
    };
    let mut st = c.prepare(
        "SELECT rank, object_type, object_id, section, score, tokens FROM recall_items \
         WHERE recall_id = ?1 ORDER BY rank",
    )?;
    let items: Vec<Value> = st
        .query_map([id], |r| {
            Ok(json!({
                "rank": r.get::<_, i64>(0)?,
                "type": r.get::<_, String>(1)?,
                "id": r.get::<_, String>(2)?,
                "section": r.get::<_, String>(3)?,
                "score": r.get::<_, f64>(4)?,
                "tokens": r.get::<_, i64>(5)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    head["items"] = Value::Array(items);
    Ok(Some(head))
}

async fn log_one(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id2 = id.clone();
    match blocking(move || log_detail(&*s.db().reader()?, &id2)).await? {
        Some(v) => Ok(Json(v)),
        None => Err(ApiError::new("NOT_FOUND", format!("{id} does not exist"))),
    }
}

#[derive(Deserialize, Default)]
struct EntityQuery {
    q: Option<String>,
    limit: Option<u32>,
}

fn entity_list(c: &Connection, q: &EntityQuery) -> cortex_core::Result<Value> {
    let limit = i64::from(q.limit.unwrap_or(50).clamp(1, 200));
    let text = q.q.as_deref().map(str::trim).unwrap_or("");
    let pat = format!(
        "%{}%",
        text.to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let mut st = c.prepare(
        "SELECT id, name, type, mention_count FROM entities \
         WHERE status = 'active' AND is_self = 0 AND (?1 = '' OR lower(name) LIKE ?2 ESCAPE '\\' \
           OR id IN (SELECT entity_id FROM entity_aliases WHERE alias_norm LIKE ?2 ESCAPE '\\')) \
         ORDER BY mention_count DESC, name LIMIT ?3",
    )?;
    let list: Vec<Value> = st
        .query_map(params![text, pat, limit], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "type": r.get::<_, String>(2)?,
                "mentions": r.get::<_, i64>(3)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(json!({"entities": list}))
}

async fn entities(AxState(s): St, Query(q): Query<EntityQuery>) -> ApiResult<Json<Value>> {
    Ok(Json(
        blocking(move || entity_list(&*s.db().reader()?, &q)).await?,
    ))
}

#[derive(Deserialize, Default)]
struct InspectQuery {
    entity: String,
}

fn rows(
    c: &Connection,
    sql: &str,
    p: &[&dyn rusqlite::ToSql],
    f: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Value>,
) -> cortex_core::Result<Vec<Value>> {
    let mut st = c.prepare(sql)?;
    let out = st.query_map(p, f)?.collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

fn ids_of(list: &[Value]) -> impl Iterator<Item = String> + '_ {
    list.iter()
        .filter_map(|v| v.get("id").and_then(Value::as_str).map(str::to_string))
}

fn inspect_entity(c: &Connection, id: &str, now: i64) -> cortex_core::Result<Option<Value>> {
    let ent = c
        .query_row(
            "SELECT id, name, type, mention_count, summary, first_seen, last_seen FROM entities WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "type": r.get::<_, String>(2)?,
                    "mentions": r.get::<_, i64>(3)?,
                    "summary": r.get::<_, Option<String>>(4)?,
                    "first_seen": r.get::<_, Option<i64>>(5)?,
                    "last_seen": r.get::<_, Option<i64>>(6)?,
                }))
            },
        )
        .optional()?;
    let Some(ent) = ent else { return Ok(None) };
    let facts = rows(
        c,
        "SELECT f.id, s.name, f.predicate, f.object_text, f.negated, f.valid_from, f.valid_to, f.status, \
           f.confidence, f.recorded_at, f.asserted_by \
         FROM facts f JOIN entities s ON s.id = f.subject_entity_id \
         WHERE f.subject_entity_id = ?1 OR f.object_entity_id = ?1 \
         ORDER BY (f.status = 'active') DESC, coalesce(f.valid_from, f.recorded_at) DESC LIMIT 200",
        &[&id],
        |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "subject": r.get::<_, String>(1)?,
                "predicate": r.get::<_, String>(2)?,
                "object": r.get::<_, String>(3)?,
                "negated": r.get::<_, i64>(4)? == 1,
                "valid_from": r.get::<_, Option<i64>>(5)?,
                "valid_to": r.get::<_, Option<i64>>(6)?,
                "status": r.get::<_, String>(7)?,
                "confidence": r.get::<_, f64>(8)?,
                "recorded_at": r.get::<_, i64>(9)?,
                "asserted_by": r.get::<_, String>(10)?,
            }))
        },
    )?;
    let notes = rows(
        c,
        "SELECT n.id, n.title, n.updated_at FROM notes n \
         WHERE n.entity_id = ?1 OR n.project_id IN (SELECT id FROM projects WHERE entity_id = ?1) \
         ORDER BY n.updated_at DESC LIMIT 50",
        &[&id],
        |r| {
            Ok(
                json!({"id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "at": r.get::<_, i64>(2)?}),
            )
        },
    )?;
    let lessons = rows(
        c,
        "SELECT id, rule, severity, updated_at FROM lessons \
         WHERE status = 'active' AND project_id IN (SELECT id FROM projects WHERE entity_id = ?1) \
         ORDER BY updated_at DESC LIMIT 50",
        &[&id],
        |r| {
            Ok(
                json!({"id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "severity": r.get::<_, String>(2)?, "at": r.get::<_, i64>(3)?}),
            )
        },
    )?;
    let preferences = rows(
        c,
        "SELECT id, statement, updated_at FROM preferences \
         WHERE status = 'active' AND scope = 'project' AND scope_id IN (SELECT id FROM projects WHERE entity_id = ?1) \
         ORDER BY updated_at DESC LIMIT 50",
        &[&id],
        |r| Ok(json!({"id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "at": r.get::<_, i64>(2)?})),
    )?;
    let decisions = rows(
        c,
        "SELECT id, title, decision, decided_at FROM decisions \
         WHERE status = 'active' AND scope = 'project' AND scope_id IN (SELECT id FROM projects WHERE entity_id = ?1) \
         ORDER BY decided_at DESC LIMIT 50",
        &[&id],
        |r| {
            Ok(json!({"id": r.get::<_, String>(0)?, "title": format!("{}: {}", r.get::<_, String>(1)?, r.get::<_, String>(2)?), "at": r.get::<_, i64>(3)?}))
        },
    )?;
    let dead_ends = rows(
        c,
        "SELECT id, statement, reason, updated_at FROM dead_ends \
         WHERE project_id IN (SELECT id FROM projects WHERE entity_id = ?1) ORDER BY updated_at DESC LIMIT 50",
        &[&id],
        |r| {
            Ok(json!({"id": r.get::<_, String>(0)?, "title": format!("{} → {}", r.get::<_, String>(1)?, r.get::<_, String>(2)?), "at": r.get::<_, i64>(3)?}))
        },
    )?;
    let mut all: Vec<String> = vec![id.to_string()];
    for l in [
        &facts,
        &notes,
        &lessons,
        &preferences,
        &decisions,
        &dead_ends,
    ] {
        all.extend(ids_of(l));
    }
    let since = now - GIVEN_DAYS * 86_400_000;
    let given: i64 = c.query_row(
        "SELECT count(DISTINCT ri.recall_id) FROM recall_items ri JOIN recall_log rl ON rl.id = ri.recall_id \
         WHERE rl.created_at >= ?1 AND ri.object_id IN (SELECT value FROM json_each(?2))",
        params![since, serde_json::to_string(&all).unwrap_or_else(|_| "[]".into())],
        |r| r.get(0),
    )?;
    Ok(Some(json!({
        "entity": ent,
        "facts": facts,
        "notes": notes,
        "lessons": lessons,
        "preferences": preferences,
        "decisions": decisions,
        "dead_ends": dead_ends,
        "given": {"count": given, "days": GIVEN_DAYS},
    })))
}

async fn inspect(AxState(s): St, Query(q): Query<InspectQuery>) -> ApiResult<Json<Value>> {
    let id = q.entity.clone();
    if id.is_empty() {
        return Err(ApiError::new("INVALID_ARGUMENT", "entity is missing"));
    }
    let now = s.now();
    match blocking(move || inspect_entity(&*s.db().reader()?, &id, now)).await? {
        Some(v) => Ok(Json(v)),
        None => Err(ApiError::new(
            "NOT_FOUND",
            format!("{} does not exist", q.entity),
        )),
    }
}

#[derive(Deserialize)]
struct FactEditBody {
    object: String,
}

#[derive(Deserialize)]
struct FactForgetBody {
    #[serde(default)]
    confirm: bool,
}

fn only_person(headers: &axum::http::HeaderMap) -> ApiResult<()> {
    if crate::caller::person(headers) {
        Ok(())
    } else {
        Err(ApiError::new(
            "NEEDS_CONFIRMATION",
            "only you can change what your AIs know",
        )
        .hint("Use You → Memory in the app."))
    }
}

async fn fact_edit(
    AxState(s): St,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<FactEditBody>,
) -> ApiResult<Json<Value>> {
    only_person(&headers)?;
    let now = s.now();
    Ok(Json(
        blocking(move || edit_fact(&s.db().writer(), &id, &b.object, now)).await?,
    ))
}

async fn fact_forget(
    AxState(s): St,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<FactForgetBody>,
) -> ApiResult<Json<Value>> {
    only_person(&headers)?;
    let now = s.now();
    Ok(Json(
        blocking(move || forget_fact(&s.db().writer(), &id, b.confirm, now)).await?,
    ))
}

/// Edit inline (08 §5.10 "erzeugt neuen Fact, alter wird superseded"): the person's object in a new
/// fact of the same subject and relation, valid from now, with the old one's evidence; the old one is
/// superseded by it, and `human_overrides` keeps a later run from bringing it back (05 rule 6).
pub(crate) fn edit_fact(
    c: &Connection,
    id: &str,
    object: &str,
    now: i64,
) -> cortex_core::Result<Value> {
    let object = object.trim();
    if object.is_empty() {
        return Err(cortex_core::Error::Invalid("the new value is empty".into()));
    }
    let tx = c.unchecked_transaction()?;
    let old: Option<(String, String, String, String)> = tx
        .query_row(
            "SELECT subject_entity_id, predicate, object_text, status FROM facts WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((subject, predicate, before, status)) = old else {
        return Err(cortex_core::Error::NotFound(id.to_string()));
    };
    if status != "active" && status != "disputed" {
        return Err(cortex_core::Error::Invalid(
            "only a fact that holds can be edited".into(),
        ));
    }
    if before == object {
        return Ok(json!({"id": id, "changed": false}));
    }
    let new = cortex_core::ids::new_id("fact");
    tx.execute(
        "INSERT INTO facts(id, subject_entity_id, predicate, object_text, valid_from, valid_from_precision, recorded_at, \
           confidence, status, asserted_by, strength, created_by, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'day', ?5, 1.0, 'active', 'user', \
           (SELECT strength FROM facts WHERE id = ?6), 'user', ?5, ?5)",
        params![new, subject, predicate, object, now, id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, created_at) \
         SELECT 'fact', ?1, record_id, ?2 FROM provenance WHERE object_type = 'fact' AND object_id = ?3",
        params![new, now, id],
    )?;
    tx.execute(
        "UPDATE facts SET status = 'superseded', superseded_by = ?2, \
           valid_to = CASE WHEN valid_to IS NULL AND (valid_from IS NULL OR valid_from <= ?3) THEN ?3 ELSE valid_to END, \
           updated_at = ?3 WHERE id = ?1",
        params![id, new, now],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) VALUES ('fact', ?1, 'status', 'superseded', ?2)",
        params![id, now],
    )?;
    tx.commit()?;
    Ok(json!({"id": new, "replaces": id, "changed": true, "before": before, "after": object}))
}

/// Forget (08 §5.10, a modal): without `confirm`, what happens; with it, the fact is retracted — no
/// AI is given it again, the inspector shows it struck through under All, and `human_overrides`
/// keeps a later run from finding it again. The entries it came from stay in the record (forgetting
/// an entry is the inspector's Forget, 06 §6.14).
pub(crate) fn forget_fact(
    c: &Connection,
    id: &str,
    confirm: bool,
    now: i64,
) -> cortex_core::Result<Value> {
    let row: Option<(String, String, String, String)> = c
        .query_row(
            "SELECT e.name, f.predicate, f.object_text, f.status FROM facts f JOIN entities e ON e.id = f.subject_entity_id WHERE f.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((subject, predicate, object, status)) = row else {
        return Err(cortex_core::Error::NotFound(id.to_string()));
    };
    let sources: i64 = c.query_row(
        "SELECT count(*) FROM provenance WHERE object_type = 'fact' AND object_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let given: i64 = c.query_row(
        "SELECT count(DISTINCT recall_id) FROM recall_items WHERE object_type = 'fact' AND object_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let fact = format!("{subject} – {} – {object}", predicate.replace('_', " "));
    if !confirm {
        return Ok(
            json!({"forgotten": false, "fact": fact, "status": status, "sources": sources, "given": given}),
        );
    }
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "UPDATE facts SET status = 'retracted', invalidated_at = ?2, superseded_by = NULL, updated_at = ?2 WHERE id = ?1 AND status <> 'retracted'",
        params![id, now],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO human_overrides(object_type, object_id, field, value, created_at) VALUES ('fact', ?1, 'status', 'retracted', ?2)",
        params![id, now],
    )?;
    tx.commit()?;
    Ok(
        json!({"forgotten": true, "fact": fact, "status": "retracted", "sources": sources, "given": given}),
    )
}

/// Invented memory for development and tests: a project "Unifolio" with facts, notes, lessons,
/// preferences, decisions and dead ends, and the reads of five AI clients over the last 30 days with
/// the `<cortex_memory>` text each was given — built from the same items the read lists, so the
/// Recall Log's GAVE column and the block agree, and the lessons' "used" counters count the reads that
/// gave them. Marks the record as a fixture (`demo.fixture`): the status line shows DEMO CORPUS.
/// Only for records under `target/` and test homes.
/// One invented fact: number, predicate, object, valid from, valid to, status.
#[cfg(test)]
type FactSeed<'a> = (u32, &'a str, &'a str, Option<i64>, Option<i64>, &'a str);

/// One invented item a read can give: type, number, section, tokens.
#[cfg(test)]
type ItemSeed = (&'static str, u32, &'static str, i64);

#[cfg(test)]
#[allow(
    clippy::too_many_lines,
    reason = "one invented record, written in the order of its tables"
)]
pub(crate) fn seed(c: &Connection, now: i64) -> cortex_core::Result<()> {
    const DAY: i64 = 86_400_000;
    let id = |p: &str, n: u32| format!("{p}{n:026}");
    let ent = |n: u32| id("ent_", n);
    let ymd = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .map(|t| {
                t.to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .date()
                    .to_string()
            })
            .unwrap_or_default()
    };
    let tx = c.unchecked_transaction()?;
    cortex_core::db::set_setting(&tx, "demo.fixture", &json!(true), now)?;
    // Mara Lind is the demo corpus's own colleague: a person the record knows, so a block for a cloud
    // model shows her under a pseudonym (05 §18.8; critic round 3 asked to see it in a shot)
    let ents: [(u32, &str, &str, i64); 6] = [
        (1, "project", "Unifolio", 4012),
        (2, "concept", "Render queue", 1210),
        (3, "person", "Maya Okafor", 388),
        (4, "tool", "Tauri", 902),
        (5, "concept", "Panel data", 214),
        (6, "person", "Mara Lind", 640),
    ];
    for (n, t, name, m) in ents {
        tx.execute(
            "INSERT INTO entities(id, type, name, name_norm, mention_count, first_seen, last_seen, created_by, created_at, updated_at) \
             VALUES (?1, ?2, ?3, lower(?3), ?4, ?5, ?6, 'ai', ?5, ?6)",
            params![ent(n), t, name, m, now - 600 * DAY, now - 2 * DAY],
        )?;
    }
    let prj = id("prj_", 1);
    tx.execute(
        "INSERT INTO projects(id, name, slug, entity_id, created_by, created_at) VALUES (?1, 'Unifolio', 'unifolio', ?2, 'ai', ?3)",
        params![prj, ent(1), now - 600 * DAY],
    )?;
    let facts: [FactSeed<'_>; 5] = [
        (
            1,
            "charges",
            "per seat",
            Some(now - 60 * DAY),
            None,
            "active",
        ),
        (
            2,
            "charges",
            "per project",
            Some(now - 640 * DAY),
            Some(now - 60 * DAY),
            "superseded",
        ),
        (
            3,
            "is_built_with",
            "Tauri 2",
            Some(now - 300 * DAY),
            None,
            "active",
        ),
        (4, "launches_in", "spring 2027", None, None, "disputed"),
        (
            5,
            "has_office_in",
            "Basel",
            Some(now - 500 * DAY),
            None,
            "retracted",
        ),
    ];
    for (n, pred, obj, from, to, status) in facts {
        tx.execute(
            "INSERT INTO facts(id, subject_entity_id, predicate, object_text, valid_from, valid_to, recorded_at, invalidated_at, \
               confidence, status, superseded_by, created_by, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0.8, ?9, ?10, 'ai', ?7, ?7)",
            params![
                id("fact_", n),
                ent(1),
                pred,
                obj,
                from,
                to,
                from.unwrap_or(now - 20 * DAY),
                (status == "retracted").then_some(now - 10 * DAY),
                status,
                (status == "superseded").then(|| id("fact_", 1)),
            ],
        )?;
    }
    for (n, title) in [(1, "Unifolio pricing"), (2, "Unifolio desktop app")] {
        tx.execute(
            "INSERT INTO notes(id, title, slug, body_md, entity_id, project_id, origin, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?3, '…', ?4, ?5, 'generated', ?6, ?6, 'ai')",
            params![id("note_", n), title, format!("p4-{n}"), ent(1), prj, now - i64::from(n) * 5 * DAY],
        )?;
    }
    // the lessons, corrected 3× and 2× (the block says so too)
    let lessons: [(u32, &str, &str, i64, i64); 2] = [
        (
            1,
            "Ask before starting a render that runs longer than a few minutes.",
            "critical",
            3,
            now - 8 * DAY,
        ),
        (
            2,
            "Write commit messages in the imperative mood: Add, Fix, not Added, Fixed.",
            "high",
            2,
            now - 6 * DAY,
        ),
    ];
    for (n, rule, sev, corrected, last) in lessons {
        tx.execute(
            "INSERT INTO lessons(id, title, rule, severity, confidence, project_id, times_corrected, last_corrected_at, \
               created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?2, ?3, 0.9, ?4, ?5, ?6, ?7, ?7, 'ai')",
            params![id("les_", n), rule, sev, prj, corrected, last, now - i64::from(n) * 9 * DAY],
        )?;
    }
    // their evidence: the person's own words in the record, when it has some about them
    // (critic round 3: a lesson with "0 sources"; the demo corpus has the person's words on both)
    for (n, words) in [(1, "render"), (2, "commit message")] {
        tx.execute(
            "INSERT OR IGNORE INTO provenance(object_type, object_id, record_id, created_at) \
             SELECT 'lesson', ?1, r.id, ?2 FROM records r \
              WHERE r.author = 'human' AND r.text LIKE ?3 ORDER BY r.num LIMIT 3",
            params![id("les_", n), now, format!("%{words}%")],
        )?;
    }
    tx.execute(
        "INSERT INTO preferences(id, statement, scope, scope_id, confidence, created_at, updated_at, created_by) \
         VALUES (?1, 'Answers about Unifolio in German, code comments in English.', 'project', ?2, 0.8, ?3, ?3, 'ai')",
        params![id("pref_", 1), prj, now - 30 * DAY],
    )?;
    for (n, title, decision) in [
        (1, "Pricing", "Charge per seat, not per project."),
        (2, "Desktop framework", "Use Tauri 2, not Electron."),
    ] {
        tx.execute(
            "INSERT INTO decisions(id, title, decision, decided_at, scope, scope_id, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?3, ?4, 'project', ?5, ?4, ?4, 'ai')",
            params![id("dec_", n), title, decision, now - i64::from(n) * 40 * DAY, prj],
        )?;
    }
    for (n, st, why) in [
        (
            1,
            "Electron for the desktop app",
            "bundle 180 MB, 600 MB idle",
        ),
        (2, "A free tier with project limits", "nobody upgraded"),
    ] {
        tx.execute(
            "INSERT INTO dead_ends(id, statement, reason, project_id, first_seq, created_at, updated_at, created_by) \
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5, 'ai')",
            params![id("dead_", n), st, why, prj, now - i64::from(n) * 50 * DAY],
        )?;
    }
    // the line each item adds to a block
    let line = |(t, n, _, _): ItemSeed| -> String {
        match (t, n) {
            ("lesson", 1) => format!(
                "- [critical] Ask before starting a render that runs longer than a few minutes. (corrected 3×, last {}) [L:000001]",
                ymd(now - 8 * DAY)
            ),
            ("lesson", _) => format!(
                "- [high] Write commit messages in the imperative mood: Add, Fix, not Added, Fixed. (corrected 2×, last {}) [L:000002]",
                ymd(now - 6 * DAY)
            ),
            ("decision", 1) => format!(
                "- {} Pricing: Charge per seat, not per project. (why: teams grow inside a project; rejected: per project) [D:000001]",
                ymd(now - 40 * DAY)
            ),
            ("decision", _) => format!(
                "- {} Desktop framework: Use Tauri 2, not Electron. (why: 12 MB bundle) [D:000002]",
                ymd(now - 80 * DAY)
            ),
            ("dead_end", 1) => format!(
                "- Electron for the desktop app → bundle 180 MB, 600 MB idle ({}) [X:000001]",
                ymd(now - 50 * DAY)
            ),
            ("dead_end", _) => format!(
                "- A free tier with project limits → nobody upgraded ({}) [X:000002]",
                ymd(now - 100 * DAY)
            ),
            ("preference", _) => {
                "- Answers about Unifolio in German, code comments in English. [P:000001]".into()
            }
            ("note_statement", _) => {
                "- Unifolio charges per seat since October 2026.  [src: rec_9001A1, rec_8812ZK]".into()
            }
            ("fact", _) => "- Unifolio is built with Tauri 2 (since February 2026).  [src: rec_7710QW]".into(),
            (_, k) => [
                "- The render queue times out after 30 s when the export worker restarts mid-job.  [src: rec_4410RQ]",
                "- I moved the queue timeout into the worker config, default 120 s.  [src: rec_4411RQ]",
                "- Per seat it is: teams grow inside one project, so per project undercharges them.  [src: rec_5120PS]",
                "- First thought about per-seat pricing during the Basel call, nothing decided yet.  [src: rec_5004PS]",
                "- Maya asked whether seats are counted per month or per active day.  [src: rec_5131PS]",
                "- The upload retries three times with backoff and logs the HTTP status each time.  [src: rec_6020UP]",
                "- The panel survey has 1,240 answers; wave 2 lost 18 % of the panel.  [src: rec_7301PD]",
                "- Switched the survey analysis to panel data after the first survey failed.  [src: rec_7302PD]",
                "- Weights for the panel data come from the 2025 census table.  [src: rec_7303PD]",
            ][(k as usize - 1) % 9]
                .into(),
        }
    };
    let lesson = |n| ("lesson", n, "LESSONS", 31 - i64::from(n) * 6);
    let rec = |n| ("record", n, "CONTEXT", 44 + i64::from(n % 3) * 9);
    // thirteen different reads of five clients, so a day of the log looks like real use (critic
    // round 3: "the same question eight times")
    let reads: [(&str, &str, &str, i64, Vec<ItemSeed>); 13] = [
        (
            "claude-code",
            "hook:UserPromptSubmit",
            "fix the render queue timeout in the export worker",
            171,
            vec![lesson(1), rec(1), rec(2)],
        ),
        (
            "claude-code",
            "hook:SessionStart",
            "unifolio — session start",
            96,
            vec![
                lesson(1),
                lesson(2),
                ("preference", 1, "PREFERENCES", 19),
                ("decision", 1, "DECISIONS", 28),
                ("decision", 2, "DECISIONS", 24),
                ("dead_end", 1, "DEAD_ENDS", 24),
            ],
        ),
        (
            "cursor",
            "recall",
            "how do we charge customers in Unifolio",
            143,
            vec![
                ("decision", 1, "DECISIONS", 28),
                ("dead_end", 2, "DEAD_ENDS", 20),
                ("note_statement", 1, "CONTEXT", 40),
                rec(3),
            ],
        ),
        (
            "claude-code",
            "lessons_for",
            "Bash: git commit -m \"Added the upload retry\"",
            38,
            vec![lesson(2)],
        ),
        (
            "codex",
            "recall",
            "what did we decide about the desktop framework",
            212,
            vec![
                ("decision", 2, "DECISIONS", 24),
                ("dead_end", 1, "DEAD_ENDS", 24),
                ("fact", 3, "CONTEXT", 18),
            ],
        ),
        (
            "app",
            "ask",
            "When did I first raise the per-seat idea?",
            // invented: the reads of a warm service (critic round 3: a seeded row over 300 ms)
            128,
            vec![("note_statement", 1, "CONTEXT", 40), rec(4), rec(3), rec(5)],
        ),
        (
            "claude-code",
            "hook:UserPromptSubmit",
            "add a retry around the upload and log the status",
            129,
            vec![lesson(1), rec(6)],
        ),
        (
            "cursor",
            "search",
            "panel data survey",
            88,
            vec![rec(7), rec(8), rec(9)],
        ),
        (
            "gemini-cli",
            "recall",
            "why does the render queue time out after 30 s",
            154,
            vec![lesson(1), rec(1), rec(2)],
        ),
        (
            "codex",
            "recall",
            "are seats counted per month or per active day",
            131,
            vec![("decision", 1, "DECISIONS", 28), rec(5), rec(3)],
        ),
        (
            "cursor",
            "lessons_for",
            "Bash: git commit -m \"Fixed seat counting\"",
            41,
            vec![lesson(2)],
        ),
        (
            "claude-code",
            "hook:UserPromptSubmit",
            "which census table do the panel weights come from",
            117,
            vec![rec(9), rec(7)],
        ),
        (
            "gemini-cli",
            "search",
            "upload retry backoff",
            76,
            vec![rec(6)],
        ),
    ];
    let mut given = [0i64; 3];
    let mut last_given = [0i64; 3];
    for k in 0..36u32 {
        let (client, tool, q, ms, items) = &reads[(k as usize * 5) % reads.len()];
        let at = now - i64::from(k) * (if k < 12 { 40 * 60_000 } else { DAY * 3 / 4 });
        // the same query takes a little more or less time on each read
        let latency = ms + i64::from((k * 37) % 41) - 20;
        let rid = id("rcl_", 1000 + k);
        let returned: Vec<Value> = items
            .iter()
            .map(|&(t, n, sec, tok)| {
                json!({"t": t, "id": id(match t { "lesson" => "les_", "decision" => "dec_", "dead_end" => "dead_",
                    "preference" => "pref_", "note_statement" => "note_", "fact" => "fact_", _ => "rec_" }, n),
                    "sec": sec, "score": 0.9 - f64::from(n) * 0.03, "tok": tok})
            })
            .collect();
        for &(t, n, _, _) in items {
            if t == "lesson" {
                given[n as usize] += 1;
                last_given[n as usize] = last_given[n as usize].max(at);
            }
        }
        let mut text = format!(
            "<cortex_memory project=\"unifolio\" generated=\"{}\" recall_id=\"{rid}\" as_of=\"{}\">",
            ymd(at),
            ymd(at)
        );
        for (sec, head) in [
            ("LESSONS", "LESSONS (must follow):"),
            ("PREFERENCES", "PREFERENCES:"),
            ("DECISIONS", "DECISIONS (do not reopen unless asked):"),
            (
                "DEAD_ENDS",
                "DEAD ENDS (already tried, do not suggest again):",
            ),
            ("CONTEXT", "CONTEXT:"),
        ] {
            let lines: Vec<String> = items
                .iter()
                .filter(|i| i.2 == sec)
                .map(|&i| line(i))
                .collect();
            if !lines.is_empty() {
                text.push('\n');
                text.push_str(head);
                for l in lines {
                    text.push('\n');
                    text.push_str(&l);
                }
            }
        }
        text.push_str("\n</cortex_memory>");
        let tokens = 60 + items.iter().map(|i| i.3).sum::<i64>();
        tx.execute(
            "INSERT INTO recall_log(id, client, channel, tool, query, returned, packed_text, tokens, latency_ms, created_at, helpful, mode) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'full')",
            params![
                rid,
                client,
                if tool.starts_with("hook") { "hook" } else if *client == "app" { "ui" } else { "mcp" },
                tool,
                q,
                Value::Array(returned.clone()).to_string(),
                text,
                tokens,
                latency,
                at,
                match k % 7 { 0 => Some(1), 3 => Some(0), _ => None },
            ],
        )?;
        for (rank, it) in returned.iter().enumerate() {
            tx.execute(
                "INSERT INTO recall_items(recall_id, rank, object_type, object_id, section, score, tokens) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![rid, i64::try_from(rank).unwrap_or(i64::MAX), it["t"].as_str(), it["id"].as_str(), it["sec"].as_str(), it["score"].as_f64(), it["tok"].as_i64()],
            )?;
        }
    }
    // "used N×" on the Lessons page counts the reads that gave the lesson (as `mark_triggered` does)
    for n in 1..=2u32 {
        tx.execute(
            "UPDATE lessons SET times_triggered = ?2, last_triggered_at = ?3 WHERE id = ?1",
            params![
                id("les_", n),
                given[n as usize],
                (last_given[n as usize] > 0).then_some(last_given[n as usize])
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gave_counts_by_section() {
        let g = gave(
            r#"[{"t":"lesson","id":"les_1","sec":"LESSONS"},{"t":"lesson","id":"les_2","sec":"LESSONS"},
                {"t":"note_statement","id":"st_1","sec":"CONTEXT"},{"t":"dead_end","id":"dead_1","sec":"DEAD_ENDS"},
                {"t":"record","id":"rec_1","sec":"CONTEXT"},{"t":"decision","id":"dec_1","sec":"DECISIONS"}]"#,
        );
        assert_eq!(g["lessons"], 2);
        assert_eq!(g["notes"], 1);
        assert_eq!(g["dead_ends"], 1);
        assert_eq!(g["decisions"], 1);
        assert_eq!(g["passages"], 1);
        assert_eq!(gave("not json")["lessons"], 0);
    }

    /// A read of Your AI that handed over only context passages (phase-4 critic: "0 L · 0 N" above a
    /// full block): GAVE counts every passage of the block, and the counts add up to its items.
    #[test]
    fn gave_counts_the_passages_of_a_full_block() {
        let items: Vec<Value> = (0..11)
            .map(|i| json!({"t": "record", "id": format!("rec_{i}"), "sec": "CONTEXT"}))
            .chain([json!({"t": "fact", "id": "fact_1", "sec": "CONTEXT"})])
            .collect();
        let g = gave(&Value::Array(items).to_string());
        assert_eq!(g["passages"], 12);
        assert_eq!(g["lessons"], 0);
        assert_eq!(g["notes"], 0);
    }

    #[test]
    fn filter_escapes_like_and_numbers_parameters() {
        let (w, p) = log_filter(&LogQuery {
            since: Some(5),
            client: Some("cursor".into()),
            q: Some("50%_off".into()),
            ..LogQuery::default()
        });
        assert!(w.contains("created_at >= ?1"));
        assert!(w.contains("client = ?2"));
        assert!(w.contains("LIKE ?3"));
        assert_eq!(p.len(), 3);
        assert_eq!(p[2], rusqlite::types::Value::Text("%50\\%\\_off%".into()));
        let (w, p) = log_filter(&LogQuery {
            client: Some("all".into()),
            ..LogQuery::default()
        });
        assert_eq!(w, "1 = 1");
        assert_eq!(p, Vec::<rusqlite::types::Value>::new());
    }

    fn record() -> (tempfile::TempDir, cortex_core::Record) {
        let dir = tempfile::tempdir().unwrap();
        let rec = cortex_core::Record::open(
            Some(&dir.path().join("rec")),
            &cortex_core::keys::KeySource::File,
            &cortex_core::clock::SystemClock,
        )
        .unwrap();
        (dir, rec)
    }

    const NOW: i64 = 1_796_400_000_000;

    /// Imported entries at the given days of 2026 (ms), each saying `text`.
    fn imported(rec: &cortex_core::Record, items: &[(i64, &str)]) {
        use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
        let mut w = rec.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = cortex_core::ledger::Ledger::load(&tx, &cortex_core::clock::SystemClock).unwrap();
        let src =
            cortex_core::record::ensure_source(&tx, "quick_capture", "Quick capture", None, NOW)
                .unwrap();
        let msgs: Vec<NormMessage> = items
            .iter()
            .enumerate()
            .map(|(i, (at, text))| NormMessage {
                external_id: format!("m{i}"),
                speaker: "user".into(),
                author: "human".into(),
                claimed_at_ms: Some(*at),
                text: (*text).into(),
                ..NormMessage::default()
            })
            .collect();
        store_batch(
            &tx,
            &l,
            &src,
            "quick_capture",
            "capture",
            &NormConversation {
                external_id: "c1".into(),
                title: Some("Merge queue".into()),
                ..NormConversation::default()
            },
            &msgs,
            Capture::Import,
        )
        .unwrap();
        tx.commit().unwrap();
    }

    /// Tutorial step 5 in the Folders form (critic round 2: the canvas was the same before and after
    /// the merge): the canvas snapshot carries each record's folder and the folders' names; a merged
    /// folder is gone and its entries are in the folder it went into.
    #[test]
    fn the_canvas_snapshot_carries_folders_and_a_merge() {
        let (_d, rec) = record();
        let day = 1_772_000_000_000;
        imported(
            &rec,
            &[
                (day, "one"),
                (day + 1, "two"),
                (day + 2, "three"),
                (day + 3, "four"),
            ],
        );
        let w = rec.db.writer();
        let ids: Vec<String> = {
            let mut st = w.prepare("SELECT id FROM records ORDER BY num").unwrap();
            let v = st
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            v
        };
        for (f, name) in [
            ("fld_0000000000000000000000000A", "Thesis"),
            ("fld_0000000000000000000000000B", "Memory and Machines"),
        ] {
            w.execute(
                "INSERT INTO folders(id, name, origin, entry_count, created_by, created_at, updated_at) VALUES (?1, ?2, 'ai', 2, 'test', 1, 1)",
                params![f, name],
            )
            .unwrap();
        }
        for (i, id) in ids.iter().take(3).enumerate() {
            let f = if i == 0 {
                "fld_0000000000000000000000000A"
            } else {
                "fld_0000000000000000000000000B"
            };
            w.execute(
                "INSERT INTO folder_membership(folder_id, object_type, object_id, is_primary, created_by, created_at) VALUES (?1, 'record', ?2, 1, 'test', 1)",
                params![f, id],
            )
            .unwrap();
        }
        drop(w);
        let folders_of = |rec: &cortex_core::Record| -> (Vec<String>, Vec<u16>) {
            let snap = cortex_core::viz::snapshot(&rec.db.reader().unwrap()).unwrap();
            let names = snap.meta["folders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["name"].as_str().unwrap().to_string())
                .collect();
            // the blocks: header 32 bytes, then each column padded to 8 bytes
            let cols: Vec<(String, usize)> = snap.meta["columns"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    (
                        c["name"].as_str().unwrap().to_string(),
                        usize::try_from(c["bytes"].as_u64().unwrap()).unwrap(),
                    )
                })
                .collect();
            let b = &snap.bytes;
            let rows = usize::try_from(u32::from_le_bytes([b[8], b[9], b[10], b[11]])).unwrap();
            let mut p = 32;
            let mut out = Vec::new();
            for (name, w) in cols {
                if name == "folder" {
                    out = (0..rows)
                        .map(|i| u16::from_le_bytes([b[p + 2 * i], b[p + 2 * i + 1]]))
                        .collect();
                }
                p += (w * rows).div_ceil(8) * 8;
            }
            (names, out)
        };
        let (names, col) = folders_of(&rec);
        assert_eq!(
            names,
            vec!["Thesis".to_string(), "Memory and Machines".to_string()]
        );
        assert_eq!(&col[..4], &[0, 1, 1, cortex_core::viz::NONE16]);
        // the merge of 07 §2.8.5 as the tool writes it: the members move, the folder is merged away
        let w = rec.db.writer();
        w.execute("UPDATE folder_membership SET folder_id = 'fld_0000000000000000000000000A' WHERE folder_id = 'fld_0000000000000000000000000B'", []).unwrap();
        w.execute("UPDATE folders SET merged_into = 'fld_0000000000000000000000000A' WHERE id = 'fld_0000000000000000000000000B'", []).unwrap();
        drop(w);
        let (names, col) = folders_of(&rec);
        assert_eq!(names, vec!["Thesis".to_string()]);
        assert_eq!(&col[..4], &[0, 0, 0, cortex_core::viz::NONE16]);
    }

    /// "Show me everything about the merge queue from last spring" (critic round 2): one sentence
    /// with the count, the span, the first and the last date; five sources in date order, every one
    /// inside the period; nothing in the period said truthfully, with where the topic is instead.
    #[test]
    fn show_says_count_span_first_and_last_with_sources_in_date_order_inside_the_period() {
        let (_d, rec) = record();
        let day = |m: i8, d: i8| {
            jiff::civil::date(2026, m, d)
                .at(12, 0, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp()
                .as_millisecond()
        };
        let mut items: Vec<(i64, String)> = Vec::new();
        for (i, (m, d)) in [
            (3, 2),
            (3, 9),
            (5, 30),
            (3, 20),
            (4, 4),
            (4, 18),
            (5, 2),
            (6, 10),
            (11, 25),
        ]
        .iter()
        .enumerate()
        {
            items.push((
                day(*m, *d),
                format!("Note {i}: the merge queue needs a retry rule."),
            ));
        }
        items.push((
            day(4, 1),
            "Lunch with Ines about the bakery invoice.".into(),
        ));
        let refs: Vec<(i64, &str)> = items.iter().map(|(a, t)| (*a, t.as_str())).collect();
        imported(&rec, &refs);
        let r = rec.db.reader().unwrap();
        let spring = (day(3, 1), day(5, 31));
        let a = cortex_core::recall::show::show(&r, "merge queue", Some(spring)).unwrap();
        assert!(a.found);
        assert!(
            a.answer
                .starts_with("7 entries about “merge queue” between 1 March 2026 and "),
            "{}",
            a.answer
        );
        assert!(a.answer.contains("The first is from 2 March 2026, in your words [1], the last from 30 May 2026, in your words [5]."), "{}", a.answer);
        assert!(
            a.answer.contains("Between them: [2] [3] [4]."),
            "{}",
            a.answer
        );
        assert_eq!(a.citations.len(), 5);
        let dates: Vec<String> = a
            .citations
            .iter()
            .map(|c| c.date.clone().unwrap_or_default())
            .collect();
        let mut sorted = dates.clone();
        sorted.sort();
        assert_eq!(dates, sorted, "sources in date order");
        assert!(
            dates
                .iter()
                .all(|d| d.as_str() >= "2026-03-01" && d.as_str() <= "2026-05-31"),
            "{dates:?}"
        );
        assert!(a
            .citations
            .iter()
            .all(|c| c.quote.contains("merge queue") && c.claimed));
        assert_eq!(
            a.citations.iter().map(|c| c.n).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        // the same question, the same answer
        let b = cortex_core::recall::show::show(&r, "merge queue", Some(spring)).unwrap();
        assert_eq!(a.answer, b.answer);
        // nothing in the period: said, with where it is instead (that source is named as outside)
        let summer = (day(7, 1), day(8, 31));
        let n = cortex_core::recall::show::show(&r, "merge queue", Some(summer)).unwrap();
        assert!(!n.found);
        assert!(
            n.answer
                .starts_with("Nothing about “merge queue” between 1 July 2026 and"),
            "{}",
            n.answer
        );
        assert!(
            n.answer.contains(
                "Outside that period it comes up in 9 entries, the first on 2 March 2026 [1]."
            ),
            "{}",
            n.answer
        );
        let none = cortex_core::recall::show::show(&r, "render farm", None).unwrap();
        assert_eq!(
            none.answer,
            "Nothing in your record is about “render farm”."
        );
        assert_eq!(none.citations.len(), 0);
    }

    #[test]
    fn a_fact_is_edited_into_a_new_one_and_forgotten_by_retraction() {
        let (_d, rec) = record();
        seed(&rec.db.writer(), NOW).unwrap();
        let w = rec.db.writer();
        let old = format!("fact_{:026}", 1);
        let e = edit_fact(&w, &old, "per seat, billed yearly", NOW + 1).unwrap();
        let new = e["id"].as_str().unwrap().to_string();
        assert_ne!(new, old);
        let (st, by): (String, Option<String>) = w
            .query_row(
                "SELECT status, superseded_by FROM facts WHERE id = ?1",
                [&old],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (st.as_str(), by.as_deref()),
            ("superseded", Some(new.as_str()))
        );
        let (obj, who): (String, String) = w
            .query_row(
                "SELECT object_text, created_by FROM facts WHERE id = ?1",
                [&new],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (obj.as_str(), who.as_str()),
            ("per seat, billed yearly", "user")
        );
        // a superseded fact is not edited again
        assert!(edit_fact(&w, &old, "x", NOW + 2).is_err());
        // forget: first what happens, nothing changes; then retracted, and it stays so
        let dry = forget_fact(&w, &new, false, NOW + 3).unwrap();
        assert_eq!(dry["forgotten"], false);
        assert!(dry["fact"]
            .as_str()
            .unwrap()
            .starts_with("Unifolio – charges – per seat, billed yearly"));
        let st: String = w
            .query_row("SELECT status FROM facts WHERE id = ?1", [&new], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(st, "active");
        assert_eq!(
            forget_fact(&w, &new, true, NOW + 4).unwrap()["forgotten"],
            true
        );
        let (st, inv): (String, Option<i64>) = w
            .query_row(
                "SELECT status, invalidated_at FROM facts WHERE id = ?1",
                [&new],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((st.as_str(), inv), ("retracted", Some(NOW + 4)));
        let kept: i64 = w
            .query_row("SELECT count(*) FROM human_overrides WHERE object_type = 'fact' AND object_id = ?1", [&new], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 1);
    }

    #[test]
    fn recall_log_pages_filters_and_details() {
        let (_d, rec) = record();
        seed(&rec.db.writer(), NOW).unwrap();
        let r = rec.db.reader().unwrap();
        let all = log_page(&r, &LogQuery::default()).unwrap();
        assert_eq!(all["summary"]["reads"], 36);
        assert_eq!(all["rows"].as_array().unwrap().len(), 36);
        assert_eq!(all["clients"].as_array().unwrap().len(), 5);
        // newest first, with the counts of what was given — and for every read the counts add up
        // to the lines of its block (GAVE agrees with what the AI was given)
        assert_eq!(all["rows"][0]["at"], NOW);
        assert_eq!(all["rows"][0]["gave"]["lessons"], 1);
        assert_eq!(all["rows"][0]["gave"]["passages"], 2);
        for row in all["rows"].as_array().unwrap() {
            let g = &row["gave"];
            let total: i64 = [
                "lessons",
                "notes",
                "dead_ends",
                "decisions",
                "preferences",
                "passages",
            ]
            .iter()
            .map(|k| g[*k].as_i64().unwrap())
            .sum();
            let d = log_detail(&r, row["id"].as_str().unwrap())
                .unwrap()
                .unwrap();
            let lines = d["text"]
                .as_str()
                .unwrap()
                .lines()
                .filter(|l| l.starts_with("- "))
                .count();
            assert_eq!(total, i64::try_from(lines).unwrap(), "{row}");
            assert!(total > 0);
        }
        // the reads differ: not every row the same query and the same time
        let ms: std::collections::BTreeSet<i64> = all["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["latency_ms"].as_i64().unwrap())
            .collect();
        assert!(ms.len() > 12, "{ms:?}");
        // the lessons' "used" counter counts the reads that gave them
        for n in 1..=2u32 {
            let lid = format!("les_{n:026}");
            let given: i64 = r
                .query_row(
                    "SELECT count(*) FROM recall_items WHERE object_id = ?1",
                    [&lid],
                    |x| x.get(0),
                )
                .unwrap();
            let used: i64 = r
                .query_row(
                    "SELECT times_triggered FROM lessons WHERE id = ?1",
                    [&lid],
                    |x| x.get(0),
                )
                .unwrap();
            assert_eq!(used, given, "{lid}");
            assert!(used > 0);
        }
        // a fixture record says so in the status line (01 §4.10)
        assert!(cortex_core::live::is_demo(&r).unwrap());
        // a range, a client and a search narrow the page and its summary together
        let today = log_page(
            &r,
            &LogQuery {
                since: Some(NOW - 8 * 3_600_000),
                ..LogQuery::default()
            },
        )
        .unwrap();
        assert_eq!(today["summary"]["reads"], 12);
        let cursor = log_page(
            &r,
            &LogQuery {
                client: Some("cursor".into()),
                ..LogQuery::default()
            },
        )
        .unwrap();
        assert!(cursor["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["client"] == "cursor"));
        assert_eq!(cursor["summary"]["by_client"].as_array().unwrap().len(), 1);
        let q = log_page(
            &r,
            &LogQuery {
                q: Some("render queue".into()),
                ..LogQuery::default()
            },
        )
        .unwrap();
        assert!(q["summary"]["reads"].as_i64().unwrap() >= 4);
        // paging: `before` continues where a page ended
        let first = log_page(
            &r,
            &LogQuery {
                limit: Some(10),
                ..LogQuery::default()
            },
        )
        .unwrap();
        assert_eq!(first["more"], true);
        let last_at = first["rows"][9]["at"].as_i64().unwrap();
        let next = log_page(
            &r,
            &LogQuery {
                limit: Some(10),
                before: Some(last_at),
                ..LogQuery::default()
            },
        )
        .unwrap();
        assert!(next["rows"][0]["at"].as_i64().unwrap() < last_at);
        // the detail is the exact text the AI was given, with the delivered objects
        let id = all["rows"][0]["id"].as_str().unwrap().to_string();
        let d = log_detail(&r, &id).unwrap().unwrap();
        assert!(d["text"].as_str().unwrap().starts_with("<cortex_memory"));
        assert!(d["text"].as_str().unwrap().ends_with("</cortex_memory>"));
        assert_eq!(d["items"].as_array().unwrap().len(), 3);
        assert!(log_detail(&r, "rcl_missing").unwrap().is_none());
    }

    #[test]
    fn memory_inspector_gathers_what_the_ais_know() {
        let (_d, rec) = record();
        seed(&rec.db.writer(), NOW).unwrap();
        let r = rec.db.reader().unwrap();
        let list = entity_list(&r, &EntityQuery::default()).unwrap();
        assert_eq!(list["entities"][0]["name"], "Unifolio");
        let found = entity_list(
            &r,
            &EntityQuery {
                q: Some("tau".into()),
                limit: None,
            },
        )
        .unwrap();
        assert_eq!(found["entities"].as_array().unwrap().len(), 1);
        let id = list["entities"][0]["id"].as_str().unwrap().to_string();
        let v = inspect_entity(&r, &id, NOW).unwrap().unwrap();
        assert_eq!(v["facts"].as_array().unwrap().len(), 5);
        assert_eq!(v["facts"][0]["status"], "active");
        assert_eq!(v["notes"].as_array().unwrap().len(), 2);
        assert_eq!(v["lessons"].as_array().unwrap().len(), 2);
        assert_eq!(v["preferences"].as_array().unwrap().len(), 1);
        assert_eq!(v["decisions"].as_array().unwrap().len(), 2);
        assert_eq!(v["dead_ends"].as_array().unwrap().len(), 2);
        // every read in the last 30 days handed over something of Unifolio
        let given = v["given"]["count"].as_i64().unwrap();
        assert!(given > 0 && given <= 36, "{given}");
        let other = inspect_entity(&r, &format!("ent_{:026}", 3), NOW)
            .unwrap()
            .unwrap();
        assert_eq!(other["facts"], json!([]));
        assert_eq!(other["given"]["count"], 0);
        assert!(inspect_entity(&r, "ent_missing", NOW).unwrap().is_none());
    }

    #[test]
    fn record_numbers_of_ids() {
        let (_d, rec) = record();
        let r = rec.db.reader().unwrap();
        // a fresh record holds no demo material
        assert!(!cortex_core::live::is_demo(&r).unwrap());
        let v = record_nums(&r, &["rec_nothing".to_string()]).unwrap();
        assert_eq!(v["nums"], json!({}));
    }

    /// Fills a development record with the invented memory of `seed` (screenshots of the phase-4 pages):
    /// `CORTEX_P4_SEED_HOME=<record folder under target/> cargo test -p cortex seed_dev_record -- --ignored`.
    #[test]
    #[ignore = "writes into the record named by CORTEX_P4_SEED_HOME"]
    fn seed_dev_record() {
        let Ok(home) = std::env::var("CORTEX_P4_SEED_HOME") else {
            return;
        };
        assert!(home.contains("/target/"), "only records under target/");
        let rec = cortex_core::Record::open(
            Some(std::path::Path::new(&home)),
            &cortex_core::keys::KeySource::File,
            &cortex_core::clock::SystemClock,
        )
        .unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let now = i64::try_from(now).unwrap_or(i64::MAX);
        seed(&rec.db.writer(), now).unwrap();
    }
}
