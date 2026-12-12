//! REST routes of the notebooks (spec 15 Part B). Thin: every handler opens a reader or the writer
//! and calls `cortex_core::notebooks`. Behind the lock guard like every record route (deny by
//! default). The chat, the quiz, the mind map, "What is missing?", Compare and the audio script
//! are written by the built-in model when spec 22 lets Ask run on it (same gates as the window's
//! Ask, D-081), else laid out by rules, which the output says. The audio overview is read by the
//! Mac's own voice (`say`); nothing leaves the Mac.
//!
//! * `GET|POST /api/notebooks`, `GET|PATCH|DELETE /api/notebooks/{id}`
//! * `GET /api/notebooks/candidates?q=&limit=` — what can be added as a source
//! * `POST /api/notebooks/{id}/sources` `{id, type?}`, `PATCH|DELETE /api/notebooks/{id}/sources/{sid}`
//!   (`{enabled}`), `POST /api/notebooks/{id}/sources/all` `{enabled}`
//! * `GET /api/notebooks/{id}/guide` — the source guide
//! * `POST /api/notebooks/{id}/chat` `{question, focus?}` — the answer with footnotes
//! * `GET /api/notebooks/{id}/units/{unit}` — the evidence behind a footnote
//! * `POST /api/notebooks/{id}/studio/{kind}` `{options?}` — make and save an output
//! * `GET|DELETE /api/notebooks/{id}/outputs/{oid}`, `POST …/outputs/{oid}/interrupt`
//!   `{line, question}`, `POST …/outputs/{oid}/grade` `{answers}`
//! * `GET /api/notebooks/{id}/outputs/{oid}/audio` — the spoken overview (`audio/mp4`)
//! * `GET /api/notebooks/{id}/cards?max=` — card suggestions for Learn (nothing is stored)
//! * `POST /api/notebooks/{id}/research` `{question, consent}` — web research waits for a yes
//! * `POST /api/notebooks/{id}/export` — the sharing folder in `exports/`
//!
//! The list for the front end is `docs/api/notebooks.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, Query, State as AxState};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::notebooks::{self, chat, export, studio};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/notebooks", get(list).post(create))
        .route("/api/notebooks/candidates", get(candidates))
        .route("/api/notebooks/{id}", get(one).patch(update).delete(remove))
        .route("/api/notebooks/{id}/sources", post(add_source))
        .route("/api/notebooks/{id}/sources/all", post(all_sources))
        .route(
            "/api/notebooks/{id}/sources/{sid}",
            axum::routing::patch(toggle_source).delete(remove_source),
        )
        .route("/api/notebooks/{id}/guide", get(guide))
        .route("/api/notebooks/{id}/chat", post(ask))
        .route("/api/notebooks/{id}/units/{unit}", get(unit))
        .route("/api/notebooks/{id}/studio/{kind}", post(make))
        .route(
            "/api/notebooks/{id}/outputs/{oid}",
            get(output).delete(output_delete),
        )
        .route(
            "/api/notebooks/{id}/outputs/{oid}/interrupt",
            post(interrupt),
        )
        .route("/api/notebooks/{id}/outputs/{oid}/grade", post(grade))
        .route("/api/notebooks/{id}/outputs/{oid}/audio", get(audio_file))
        .route("/api/notebooks/{id}/cards", get(cards))
        .route("/api/notebooks/{id}/research", post(research))
        .route("/api/notebooks/{id}/export", post(export_folder))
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

async fn list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || notebooks::list(&*s.db().reader()?)).await?;
    Ok(Json(json!({"notebooks": to_json(&v)?})))
}

#[derive(Deserialize)]
struct NewNotebook {
    title: String,
    description: Option<String>,
}

async fn create(AxState(s): St, Json(b): Json<NewNotebook>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        notebooks::create(&s.db().writer(), &b.title, b.description.as_deref(), now)
    })
    .await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

async fn one(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || notebooks::get(&*s.db().reader()?, &id)).await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

#[derive(Deserialize)]
#[allow(
    clippy::option_option,
    reason = "a missing field keeps the description, null clears it"
)]
struct Patch {
    title: Option<String>,
    /// Present with `null` clears it.
    #[serde(default, deserialize_with = "serde_with_none::deserialize")]
    description: Option<Option<String>>,
}

/// `Option<Option<T>>` that tells a missing field from `null`.
mod serde_with_none {
    use serde::{Deserialize, Deserializer};
    #[allow(clippy::option_option, reason = "see `Patch`")]
    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Option<String>>, D::Error> {
        Ok(Some(Option::<String>::deserialize(d)?))
    }
}

async fn update(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Patch>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        notebooks::update(
            &s.db().writer(),
            &id,
            b.title.as_deref(),
            b.description.as_ref().map(Option::as_deref),
            now,
        )
    })
    .await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

async fn remove(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    blocking(move || notebooks::delete(&s.db().writer(), &id)).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct CandQ {
    q: Option<String>,
    limit: Option<usize>,
}

async fn candidates(AxState(s): St, Query(q): Query<CandQ>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        notebooks::candidates(
            &*s.db().reader()?,
            q.q.as_deref().unwrap_or(""),
            q.limit.unwrap_or(12),
        )
    })
    .await?;
    Ok(Json(json!({"candidates": to_json(&v)?})))
}

#[derive(Deserialize)]
struct NewSource {
    id: String,
    #[serde(rename = "type")]
    source_type: Option<String>,
}

async fn add_source(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<NewSource>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        notebooks::add_source(&s.db().writer(), &id, b.source_type.as_deref(), &b.id, now)
    })
    .await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Enabled {
    enabled: bool,
}

async fn toggle_source(
    AxState(s): St,
    Path((id, sid)): Path<(String, String)>,
    Json(b): Json<Enabled>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        notebooks::set_enabled(&s.db().writer(), &id, &sid, b.enabled, now)
    })
    .await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

async fn all_sources(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Enabled>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        notebooks::set_all(&s.db().writer(), &id, b.enabled, now)
    })
    .await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

async fn remove_source(
    AxState(s): St,
    Path((id, sid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        notebooks::remove_source(&s.db().writer(), &id, &sid, now)
    })
    .await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

async fn guide(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::source_guides(&*s.db().reader()?, &id)).await?;
    Ok(Json(to_json(&v)?))
}

#[derive(Deserialize)]
struct Question {
    question: String,
    #[serde(default)]
    focus: Vec<String>,
}

async fn ask(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Question>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || chat_with(&s, &id, &b, &crate::builtin_api::load_now)).await?;
    Ok(Json(to_json(&v)?))
}

/// One chat turn: on the built-in model when spec 22 lets Ask run on it (the gates of
/// [`crate::builtin_api::with_ask_model`]; the call has the Ask's built-in shape), else the No-AI
/// answer. A model that waits (memory, battery, load) leaves its sentence in `refused`.
fn chat_with(
    s: &State,
    id: &str,
    b: &Question,
    load: &dyn Fn() -> crate::builtin_api::Load,
) -> cortex_core::Result<chat::ChatAnswer> {
    let (v, waiting) = crate::builtin_api::with_ask_model(s, load, |model| {
        chat::chat(&*s.db().reader()?, id, &b.question, &b.focus, model)
    });
    let mut v = v?;
    if v.refused.is_none() {
        v.refused = waiting;
    }
    Ok(v)
}

async fn unit(AxState(s): St, Path((id, unit)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let v = blocking(move || notebooks::unit(&*s.db().reader()?, &id, &unit)).await?;
    Ok(Json(json!({"unit": to_json(&v)?})))
}

#[derive(Deserialize, Default)]
struct Make {
    #[serde(default)]
    options: Value,
}

async fn make(
    AxState(s): St,
    Path((id, kind)): Path<(String, String)>,
    body: Option<Json<Make>>,
) -> ApiResult<Json<Value>> {
    let options = body.map(|b| b.0.options).unwrap_or_default();
    let v = blocking(move || make_with(&s, &id, &kind, &options, &crate::builtin_api::load_now))
        .await?;
    Ok(Json(json!({"output": to_json(&v)?})))
}

/// Make an output: on the built-in model when it may answer, else by rules (the reason is kept in
/// the output's `made`); an audio overview is then read by the Mac's voice unless
/// `options.voice` is `false`. A voice that fails leaves the script and says why.
pub(crate) fn make_with(
    s: &State,
    id: &str,
    kind: &str,
    options: &Value,
    load: &dyn Fn() -> crate::builtin_api::Load,
) -> cortex_core::Result<notebooks::Output> {
    let (b, waiting) = crate::builtin_api::with_ask_model(s, load, |model| {
        studio::build(&*s.db().reader()?, id, kind, options, model, None)
    });
    let mut b = b?;
    if let (Some(w), None) = (waiting, &b.model) {
        b.body["made"] = serde_json::to_value(notebooks::model::Made::rules(Some(&w)))?;
    }
    let wants_voice = options.get("voice").and_then(Value::as_bool) != Some(false);
    if kind == "audio" && wants_voice {
        let made = b.body["made"].clone();
        let mut script: studio::Script = serde_json::from_value(b.body.clone())?;
        let slug = format!("{id}-{}", s.now());
        let voice = cortex_core::studio::voice::SystemVoice;
        if !cortex_core::studio::voice::SystemVoice::available() {
            script.voice.note =
                "This Mac's voice is not available; this is the script only.".into();
        } else if let Err(e) = studio::voice_over(&mut script, &voice, s.home().root(), &slug) {
            script.voice.note =
                format!("This Mac's voice could not read it ({e}); this is the script only.");
        }
        b.body = serde_json::to_value(script)?;
        b.body["made"] = made;
    }
    studio::save(&s.db().writer(), id, &b, options, s.now())
}

/// The spoken overview of an audio output, from the record's `Notebooks/` folder.
async fn audio_file(
    AxState(s): St,
    Path((id, oid)): Path<(String, String)>,
) -> ApiResult<axum::response::Response> {
    let bytes = blocking(move || {
        let o = notebooks::output(&*s.db().reader()?, &id, &oid)?;
        let file = o
            .body
            .get("file")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let ok = file.starts_with("Notebooks/")
            && std::path::Path::new(&file)
                .extension()
                .is_some_and(|e| e == "m4a")
            && !file.contains("..")
            && !file[10..].contains('/');
        if !ok {
            return Err(cortex_core::Error::NotFound(
                "this output has no spoken file".into(),
            ));
        }
        Ok(std::fs::read(s.home().root().join(&file))?)
    })
    .await?;
    axum::response::Response::builder()
        .header("content-type", "audio/mp4")
        .header("cache-control", "no-store")
        .body(axum::body::Body::from(bytes))
        .map_err(|e| ApiError::new("INTERNAL", e.to_string()))
}

async fn output(AxState(s): St, Path((id, oid)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    let v = blocking(move || notebooks::output(&*s.db().reader()?, &id, &oid)).await?;
    Ok(Json(json!({"output": to_json(&v)?})))
}

async fn output_delete(
    AxState(s): St,
    Path((id, oid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    blocking(move || notebooks::delete_output(&s.db().writer(), &id, &oid)).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct Interrupt {
    line: usize,
    question: String,
}

async fn interrupt(
    AxState(s): St,
    Path((id, oid)): Path<(String, String)>,
    Json(b): Json<Interrupt>,
) -> ApiResult<Json<Value>> {
    let (a, resume) = blocking(move || {
        let (v, waiting) =
            crate::builtin_api::with_ask_model(&s, &crate::builtin_api::load_now, |model| {
                studio::interrupt(&*s.db().reader()?, &id, &oid, b.line, &b.question, model)
            });
        let (mut a, line) = v?;
        if a.refused.is_none() {
            a.refused = waiting;
        }
        Ok((a, line))
    })
    .await?;
    Ok(Json(json!({"answer": to_json(&a)?, "resume_at": resume})))
}

#[derive(Deserialize)]
struct Answers {
    answers: Vec<String>,
}

async fn grade(
    AxState(s): St,
    Path((id, oid)): Path<(String, String)>,
    Json(b): Json<Answers>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        studio::grade(&s.db().writer(), &id, &oid, &b.answers, now)
    })
    .await?;
    Ok(Json(to_json(&v)?))
}

#[derive(Deserialize)]
struct CardsQ {
    max: Option<usize>,
}

async fn cards(
    AxState(s): St,
    Path(id): Path<String>,
    Query(q): Query<CardsQ>,
) -> ApiResult<Json<Value>> {
    let max = q.max.unwrap_or(20);
    let v = blocking(move || notebooks::card_suggestions(&*s.db().reader()?, &id, max)).await?;
    Ok(Json(json!({"cards": to_json(&v)?})))
}

#[derive(Deserialize)]
struct ResearchBody {
    question: String,
    #[serde(default)]
    consent: bool,
}

async fn research(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<ResearchBody>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        notebooks::get(&*s.db().reader()?, &id)?;
        studio::research(b.consent, &b.question)
    })
    .await?;
    Ok(Json(v))
}

async fn export_folder(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        let exports = s.home().exports();
        export::export(&*s.db().reader()?, &id, &exports, now)
    })
    .await?;
    Ok(Json(json!({"export": to_json(&v)?})))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::needless_pass_by_value,
    reason = "tests"
)]
mod tests {
    //! The routes over a real Unix socket, as the app's proxy uses them, on a record that holds
    //! only what the test writes.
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
        fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
            let r = client::request(
                &self.sock,
                method,
                path,
                body.as_ref(),
                true,
                Duration::from_secs(20),
            )
            .unwrap();
            (r.status, r.json())
        }
        fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
            let (status, v) = self.call(method, path, body);
            assert_eq!(status, 200, "{method} {path}: {v}");
            v
        }
        /// A note written straight into the record (the notes step would write it).
        fn note(&self, title: &str, body: &str) -> String {
            let id = cortex_core::ids::new_id("note");
            let w = self.state.db().writer();
            w.execute(
                "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by) \
                 VALUES (?1, ?2, ?3, ?4, 'human', 1796115600000, 1796115600000, 'test')",
                rusqlite::params![id, title, cortex_core::tables::slug(title), body],
            )
            .unwrap();
            id
        }
    }

    #[test]
    fn a_notebook_from_start_to_export() {
        let s = service();
        assert_eq!(s.ok("GET", "/api/notebooks", None)["notebooks"], json!([]));
        let a = s.note("Garden plan", "Tomatoes need full sun.\nBasil grows well next to tomatoes.\nWhat about the slugs this year?");
        let b = s.note(
            "Garden costs",
            "The seeds cost 40 francs.\nTomatoes do not need full sun in July.",
        );
        let nb = s.ok(
            "POST",
            "/api/notebooks",
            Some(json!({"title": "Garden", "description": "Plans"})),
        )["notebook"]
            .clone();
        let id = nb["id"].as_str().unwrap().to_string();
        assert!(id.starts_with("nbk_"));
        // candidates find the notes by title
        let c = s.ok("GET", "/api/notebooks/candidates?q=garden", None);
        assert_eq!(c["candidates"].as_array().unwrap().len(), 2);
        for n in [&a, &b] {
            s.ok(
                "POST",
                &format!("/api/notebooks/{id}/sources"),
                Some(json!({"id": n})),
            );
        }
        let got = s.ok("GET", &format!("/api/notebooks/{id}"), None)["notebook"].clone();
        assert_eq!(got["sources"].as_array().unwrap().len(), 2);
        assert_eq!(got["sources"][0]["label"], "Garden plan");
        // chat with footnotes; the evidence behind a footnote opens
        let ans = s.ok(
            "POST",
            &format!("/api/notebooks/{id}/chat"),
            Some(json!({"question": "Do tomatoes need sun?"})),
        );
        assert_eq!(ans["found"], true, "{ans}");
        let f = &ans["footnotes"][0];
        let u = s.ok(
            "GET",
            &format!(
                "/api/notebooks/{id}/units/{}",
                f["unit_id"].as_str().unwrap()
            ),
            None,
        );
        assert!(u["unit"]["text"]
            .as_str()
            .unwrap()
            .contains(f["quote"].as_str().unwrap()));
        // switch one off: it is no longer cited, its unit no longer opens
        s.ok(
            "PATCH",
            &format!("/api/notebooks/{id}/sources/{b}"),
            Some(json!({"enabled": false})),
        );
        let ans = s.ok(
            "POST",
            &format!("/api/notebooks/{id}/chat"),
            Some(json!({"question": "seeds cost francs"})),
        );
        assert_eq!(ans["found"], false);
        assert_eq!(
            s.call("GET", &format!("/api/notebooks/{id}/units/{b}"), None)
                .0,
            404
        );
        s.ok(
            "POST",
            &format!("/api/notebooks/{id}/sources/all"),
            Some(json!({"enabled": true})),
        );
        // studio
        let g = s.ok("GET", &format!("/api/notebooks/{id}/guide"), None);
        assert_eq!(g["guides"].as_array().unwrap().len(), 2);
        let o = s.ok(
            "POST",
            &format!("/api/notebooks/{id}/studio/compare"),
            Some(json!({"options": {"a": a, "b": b}})),
        )["output"]
            .clone();
        assert_eq!(o["kind"], "compare");
        assert!(
            o["body"]["sections"].to_string().contains("Contradictions"),
            "{}",
            o["body"]
        );
        let m =
            s.ok("POST", &format!("/api/notebooks/{id}/studio/mindmap"), None)["output"].clone();
        let oid = m["id"].as_str().unwrap();
        assert_eq!(
            s.ok("GET", &format!("/api/notebooks/{id}/outputs/{oid}"), None)["output"]["kind"],
            "mindmap"
        );
        let au = s.ok(
            "POST",
            &format!("/api/notebooks/{id}/studio/audio"),
            Some(json!({"options": {"minutes": 3, "voice": false}})),
        )["output"]
            .clone();
        let aid = au["id"].as_str().unwrap();
        // without a voice there is no spoken file to fetch
        assert_eq!(
            s.call(
                "GET",
                &format!("/api/notebooks/{id}/outputs/{aid}/audio"),
                None
            )
            .0,
            404
        );
        let line = au["body"]["lines"]
            .as_array()
            .unwrap()
            .iter()
            .position(|l| l["statement"] == true)
            .unwrap();
        let i = s.ok(
            "POST",
            &format!("/api/notebooks/{id}/outputs/{aid}/interrupt"),
            Some(json!({"line": line, "question": "Why basil?"})),
        );
        assert_eq!(i["resume_at"], line);
        assert_eq!(
            s.call("POST", &format!("/api/notebooks/{id}/studio/poem"), None)
                .0,
            400
        );
        // cards: suggestions only
        let cards = s.ok("GET", &format!("/api/notebooks/{id}/cards?max=5"), None);
        assert!(cards["cards"].is_array());
        // research waits for a yes
        assert_eq!(
            s.call(
                "POST",
                &format!("/api/notebooks/{id}/research"),
                Some(json!({"question": "slugs?"}))
            )
            .0,
            400
        );
        let r = s.ok(
            "POST",
            &format!("/api/notebooks/{id}/research"),
            Some(json!({"question": "slugs?", "consent": true})),
        );
        assert_eq!(r["started"], false);
        // export into exports/ only
        let e = s.ok("POST", &format!("/api/notebooks/{id}/export"), None)["export"].clone();
        let path = PathBuf::from(e["path"].as_str().unwrap());
        assert_eq!(path.parent().unwrap(), s.state.home().exports());
        assert!(path.join("index.html").exists());
        // rename, clear the description, delete
        let p = s.ok(
            "PATCH",
            &format!("/api/notebooks/{id}"),
            Some(json!({"title": "Garden 2027", "description": null})),
        )["notebook"]
            .clone();
        assert_eq!(p["title"], "Garden 2027");
        assert!(p["description"].is_null());
        assert_eq!(
            s.call("POST", "/api/notebooks", Some(json!({"title": "  "})))
                .0,
            400
        );
        s.ok("DELETE", &format!("/api/notebooks/{id}/sources/{b}"), None);
        s.ok("DELETE", &format!("/api/notebooks/{id}"), None);
        assert_eq!(s.call("GET", &format!("/api/notebooks/{id}"), None).0, 404);
    }

    #[test]
    fn every_route_is_locked_with_the_record() {
        for p in [
            "/api/notebooks",
            "/api/notebooks/candidates",
            "/api/notebooks/nbk_x",
            "/api/notebooks/nbk_x/sources",
            "/api/notebooks/nbk_x/sources/all",
            "/api/notebooks/nbk_x/sources/note_x",
            "/api/notebooks/nbk_x/guide",
            "/api/notebooks/nbk_x/chat",
            "/api/notebooks/nbk_x/units/rec_x",
            "/api/notebooks/nbk_x/studio/faq",
            "/api/notebooks/nbk_x/outputs/nbo_x",
            "/api/notebooks/nbk_x/outputs/nbo_x/interrupt",
            "/api/notebooks/nbk_x/outputs/nbo_x/grade",
            "/api/notebooks/nbk_x/cards",
            "/api/notebooks/nbk_x/research",
            "/api/notebooks/nbk_x/export",
        ] {
            for m in [
                axum::http::Method::GET,
                axum::http::Method::POST,
                axum::http::Method::PATCH,
            ] {
                assert!(!crate::lock::open_while_locked(&m, p), "{m} {p}");
            }
        }
    }
}
