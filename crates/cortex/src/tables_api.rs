//! REST routes of the table builder (08 §5.15), Saved Tables and the exports of §5.1 items 9–10.
//! Thin: every handler opens a reader (or the writer for a saved table) and calls
//! `cortex_core::tables`. Behind the lock guard like every record route (deny by default).
//!
//! * `GET  /api/tables/dimensions` — the properties that can go across, down or into the filter
//! * `GET  /api/tables/values?dim=space&limit=200` — the values of one property with counts
//! * `POST /api/tables/count` — body `tables::Config`, answer `tables::Table`
//! * `GET|POST /api/tables/saved`, `GET|PATCH|DELETE /api/tables/saved/{id}`,
//!   `POST /api/tables/saved/{id}/duplicate` — Saved Tables (`saved_tables`)
//! * `POST /api/tables/export` — CSV: `{"name", "table": Config}` (counted here) or
//!   `{"name", "rows": [[…]]}` (the counts a view shows)
//! * `POST /api/tables/export/picture?format=png|svg&name=…` — the picture the page drew, as the body
//! * `GET  /api/tables/exports/{file}` — a file this module wrote, to offer it in the page
//!
//! Files go only into the record's `exports/` folder under names the service makes
//! (`cortex-<name>-<YYYYMMDD-HHMMSS>.<ext>`); no route takes a path. The list for the front end is
//! `docs/api/tables.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Query, State as AxState};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::tables::{self, Config, Dim, Format};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/tables/dimensions", get(dimensions))
        .route("/api/tables/values", get(values))
        .route("/api/tables/count", post(count))
        .route("/api/tables/saved", get(saved_list).post(saved_create))
        .route(
            "/api/tables/saved/{id}",
            get(saved_get).patch(saved_patch).delete(saved_delete),
        )
        .route("/api/tables/saved/{id}/duplicate", post(saved_duplicate))
        .route("/api/tables/export", post(export_csv))
        .route(
            "/api/tables/export/picture",
            post(export_picture).layer(DefaultBodyLimit::max(tables::MAX_PICTURE_BYTES + 1024)),
        )
        .route("/api/tables/exports/{file}", get(export_file))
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

async fn dimensions() -> Json<Value> {
    Json(json!({"dimensions": tables::dimensions()}))
}

#[derive(Deserialize)]
struct ValuesQ {
    dim: String,
    limit: Option<usize>,
}

async fn values(AxState(s): St, Query(q): Query<ValuesQ>) -> ApiResult<Json<Value>> {
    let dim: Dim = q.dim.parse().map_err(ApiError::from)?;
    let limit = q.limit.unwrap_or(200);
    let v = blocking(move || tables::values(&*s.db().reader()?, dim, limit)).await?;
    Ok(Json(json!({"dim": dim, "values": to_json(&v)?})))
}

async fn count(AxState(s): St, Json(c): Json<Config>) -> ApiResult<Json<Value>> {
    let t = blocking(move || tables::compute(&*s.db().reader()?, &c)).await?;
    Ok(Json(to_json(&t)?))
}

// ------------------------------------------------------------------------------------------------
// saved tables
// ------------------------------------------------------------------------------------------------

async fn saved_list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || tables::list(&*s.db().reader()?)).await?;
    Ok(Json(json!({"tables": to_json(&v)?})))
}

#[derive(Deserialize)]
struct NewSaved {
    name: String,
    view_config: Value,
}

async fn saved_create(AxState(s): St, Json(b): Json<NewSaved>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        tables::create(&s.db().writer(), &b.name, &b.view_config, now)
    })
    .await?;
    Ok(Json(json!({"table": to_json(&v)?})))
}

async fn saved_get(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || tables::get(&*s.db().reader()?, &id)).await?;
    Ok(Json(json!({"table": to_json(&v)?})))
}

#[derive(Deserialize)]
struct PatchSaved {
    name: Option<String>,
    view_config: Option<Value>,
}

async fn saved_patch(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<PatchSaved>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        tables::update(
            &s.db().writer(),
            &id,
            b.name.as_deref(),
            b.view_config.as_ref(),
            now,
        )
    })
    .await?;
    Ok(Json(json!({"table": to_json(&v)?})))
}

async fn saved_duplicate(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let now = s.now();
        tables::duplicate(&s.db().writer(), &id, now)
    })
    .await?;
    Ok(Json(json!({"table": to_json(&v)?})))
}

async fn saved_delete(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let id2 = id.clone();
    let gone = blocking(move || tables::delete(&s.db().writer(), &id2)).await?;
    if gone {
        Ok(Json(json!({"deleted": id})))
    } else {
        Err(ApiError::new(
            "NOT_FOUND",
            format!("saved table {id} does not exist"),
        ))
    }
}

// ------------------------------------------------------------------------------------------------
// exports
// ------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct CsvBody {
    name: Option<String>,
    table: Option<Config>,
    rows: Option<Vec<Vec<String>>>,
}

/// `POST /api/tables/export`: a CSV of a table (counted here, so the file holds the service's
/// numbers) or of the rows a view shows.
async fn export_csv(AxState(s): St, Json(b): Json<CsvBody>) -> ApiResult<Json<Value>> {
    let name = b.name.unwrap_or_else(|| "table".into());
    let w = blocking(move || {
        let rows = match (b.table, b.rows) {
            (Some(c), None) => tables::table_rows(&tables::compute(&*s.db().reader()?, &c)?),
            (None, Some(r)) => {
                tables::check_rows(&r)?;
                r
            }
            _ => {
                return Err(cortex_core::Error::Invalid(
                    "send either `table` or `rows`".into(),
                ))
            }
        };
        let text = tables::csv(&rows);
        tables::write_export(
            &s.home().exports(),
            &name,
            Format::Csv,
            text.as_bytes(),
            s.now(),
        )
    })
    .await?;
    Ok(Json(to_json(&w)?))
}

#[derive(Deserialize)]
struct PictureQ {
    format: String,
    name: Option<String>,
}

/// `POST /api/tables/export/picture?format=png|svg&name=…`: the picture the page drew.
async fn export_picture(
    AxState(s): St,
    Query(q): Query<PictureQ>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let format = match q.format.as_str() {
        "png" => Format::Png,
        "svg" => Format::Svg,
        _ => {
            return Err(ApiError::new(
                "INVALID_ARGUMENT",
                "format must be png or svg",
            ))
        }
    };
    let name = q.name.unwrap_or_else(|| "picture".into());
    let w = blocking(move || {
        tables::check_picture(format, &body)?;
        tables::write_export(&s.home().exports(), &name, format, &body, s.now())
    })
    .await?;
    Ok(Json(to_json(&w)?))
}

/// `GET /api/tables/exports/{file}`: a file this module wrote, as an attachment.
async fn export_file(AxState(s): St, Path(file): Path<String>) -> ApiResult<Response> {
    if !tables::is_export_name(&file) {
        return Err(ApiError::new("NOT_FOUND", "no such export"));
    }
    let format =
        Format::of_file(&file).ok_or_else(|| ApiError::new("NOT_FOUND", "no such export"))?;
    let f2 = file.clone();
    let bytes = blocking(move || {
        let path = s.home().exports().join(&f2);
        match std::fs::read(&path) {
            Ok(b) => Ok(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(cortex_core::Error::NotFound(format!("export {f2}")))
            }
            Err(e) => Err(e.into()),
        }
    })
    .await?;
    let mut resp = Response::new(Body::from(bytes));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(format.mime()),
    );
    // the name passed `is_export_name`: ASCII letters, digits, `-` and one dot
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{file}\"")) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    // an SVG opened from here may never run anything
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    Ok(resp)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::needless_pass_by_value,
    clippy::case_sensitive_file_extension_comparisons,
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
    use std::io::{Read, Write};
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
        /// A raw request with a binary body; returns status, headers (lower-case) and body.
        fn raw(&self, method: &str, path: &str, body: &[u8]) -> (u16, String, Vec<u8>) {
            let mut s = std::os::unix::net::UnixStream::connect(&self.sock).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let head = format!(
                "{method} {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\n\
                 Content-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            s.write_all(head.as_bytes()).unwrap();
            s.write_all(body).unwrap();
            let mut raw = Vec::new();
            s.read_to_end(&mut raw).unwrap();
            let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
            let status = head
                .split_whitespace()
                .nth(1)
                .and_then(|c| c.parse().ok())
                .unwrap();
            (status, head, raw[split + 4..].to_vec())
        }
        fn exports(&self) -> PathBuf {
            self.state.home().exports()
        }
    }

    #[test]
    fn saved_tables_save_rename_duplicate_reopen_delete() {
        let s = service();
        assert_eq!(s.ok("GET", "/api/tables/saved", None)["tables"], json!([]));
        let cfg = json!({"kind": "table", "form": "heatmap",
            "table": {"across": {"dim": "month"}, "down": {"dim": "project"}}});
        let t = s.ok(
            "POST",
            "/api/tables/saved",
            Some(json!({"name": "  Projects by month ", "view_config": cfg})),
        )["table"]
            .clone();
        let id = t["id"].as_str().unwrap().to_string();
        assert!(id.starts_with("tbl_") && id.len() == 30);
        assert_eq!(t["name"], "Projects by month");
        assert_eq!(t["view_config"], cfg);
        // rename
        let r = s.ok(
            "PATCH",
            &format!("/api/tables/saved/{id}"),
            Some(json!({"name": "Work by month"})),
        );
        assert_eq!(r["table"]["name"], "Work by month");
        assert_eq!(r["table"]["view_config"], cfg);
        // duplicate
        let d = s.ok("POST", &format!("/api/tables/saved/{id}/duplicate"), None);
        assert_eq!(d["table"]["name"], "Work by month copy");
        assert_eq!(
            s.ok("GET", "/api/tables/saved", None)["tables"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        // reopen
        let o = s.ok("GET", &format!("/api/tables/saved/{id}"), None);
        assert_eq!(o["table"]["view_config"]["table"]["down"]["dim"], "project");
        // wrong input is refused, nothing written
        for bad in [
            json!({"name": "", "view_config": cfg}),
            json!({"name": "x".repeat(81), "view_config": cfg}),
            json!({"name": "x", "view_config": {"kind": "chart"}}),
            json!({"name": "x", "view_config": {"kind": "table",
                "table": {"across": {"dim": "month"}, "down": {"dim": "month"}}}}),
            json!({"name": "x", "view_config": {"kind": "table",
                "table": {"across": {"dim": "planet"}}}}),
        ] {
            let (st, v) = s.call("POST", "/api/tables/saved", Some(bad));
            assert_eq!(st, 400, "{v}");
        }
        // delete
        s.ok("DELETE", &format!("/api/tables/saved/{id}"), None);
        assert_eq!(
            s.call("DELETE", &format!("/api/tables/saved/{id}"), None).0,
            404
        );
        assert_eq!(
            s.call("GET", &format!("/api/tables/saved/{id}"), None).0,
            404
        );
        let left = s.ok("GET", "/api/tables/saved", None);
        assert_eq!(left["tables"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn exports_go_into_the_exports_folder_only() {
        let s = service();
        // counts of a view: rows as the page shows them
        let w = s.ok(
            "POST",
            "/api/tables/export",
            Some(json!({"name": "../../Desktop/anatomy counts",
                "rows": [["group", "entries"], ["Writing, notes", "12"]]})),
        );
        let file = w["file"].as_str().unwrap();
        assert!(file.starts_with("cortex-desktop-anatomy-counts-") && file.ends_with(".csv"));
        let path = PathBuf::from(w["path"].as_str().unwrap());
        assert_eq!(path.parent().unwrap(), s.exports());
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "\u{feff}group,entries\r\n\"Writing, notes\",12\r\n");
        // a table, counted by the service (the record is empty: a head and a total row)
        let w = s.ok(
            "POST",
            "/api/tables/export",
            Some(json!({"name": "months", "table": {"across": {"dim": "month"}}})),
        );
        let text = std::fs::read_to_string(w["path"].as_str().unwrap()).unwrap();
        assert!(
            text.starts_with("\u{feff}All entries \\ Month,Total\r\n"),
            "{text}"
        );
        // neither or both is refused
        assert_eq!(
            s.call("POST", "/api/tables/export", Some(json!({"name": "x"})))
                .0,
            400
        );
        // pictures
        let png = b"\x89PNG\r\n\x1a\n0000";
        let (st, _, body) = s.raw(
            "POST",
            "/api/tables/export/picture?format=png&name=heat",
            png,
        );
        assert_eq!(st, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let png_file = v["file"].as_str().unwrap().to_string();
        assert!(png_file.ends_with(".png"));
        assert_eq!(std::fs::read(s.exports().join(&png_file)).unwrap(), png);
        let svg =
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\" height=\"1\"/></svg>";
        let (st, _, _) = s.raw(
            "POST",
            "/api/tables/export/picture?format=svg&name=heat",
            svg,
        );
        assert_eq!(st, 200);
        for (q, b) in [
            ("format=png", &b"GIF89a"[..]),
            ("format=svg", &b"<svg><script>x</script></svg>"[..]),
            ("format=exe", &b"MZ"[..]),
        ] {
            let (st, _, _) = s.raw("POST", &format!("/api/tables/export/picture?{q}&name=x"), b);
            assert_eq!(st, 400, "{q}");
        }
        // the page is offered the file it saved, and nothing else
        let (st, head, body) = s.raw("GET", &format!("/api/tables/exports/{png_file}"), b"");
        assert_eq!(st, 200);
        assert!(head.contains("content-type: image/png"), "{head}");
        assert!(head.contains("attachment"), "{head}");
        assert_eq!(body, png);
        std::fs::write(s.exports().join("proof-1.zip"), b"x").unwrap();
        for bad in ["proof-1.zip", "..%2Fcortex.db", "cortex-nothing-here.csv"] {
            let (st, _, _) = s.raw("GET", &format!("/api/tables/exports/{bad}"), b"");
            assert_eq!(st, 404, "{bad}");
        }
        // the folder holds the four files written and the one the test put there
        let n = std::fs::read_dir(s.exports()).unwrap().count();
        assert_eq!(n, 5);
    }

    #[test]
    fn counting_answers_with_the_question() {
        let s = service();
        let d = s.ok("GET", "/api/tables/dimensions", None);
        assert_eq!(d["dimensions"].as_array().unwrap().len(), 14);
        let t = s.ok(
            "POST",
            "/api/tables/count",
            Some(json!({"across": {"dim": "month"}, "down": {"dim": "project"}})),
        );
        assert_eq!(t["question"], "How many entries by project and month?");
        assert_eq!(t["answer"], "Not enough entries to answer yet.");
        assert_eq!(t["total"], 0);
        let (st, _) = s.call(
            "POST",
            "/api/tables/count",
            Some(json!({"across": {"dim": "month"}, "down": {"dim": "month"}})),
        );
        assert_eq!(st, 400);
        let v = s.ok("GET", "/api/tables/values?dim=space", None);
        assert_eq!(v["values"], json!([]));
        assert_eq!(s.call("GET", "/api/tables/values?dim=planet", None).0, 400);
    }

    #[test]
    fn every_route_is_locked_with_the_record() {
        // the guard denies by default: none of these routes is in `lock::open_while_locked`
        for p in [
            "/api/tables/dimensions",
            "/api/tables/values",
            "/api/tables/count",
            "/api/tables/saved",
            "/api/tables/saved/tbl_x",
            "/api/tables/saved/tbl_x/duplicate",
            "/api/tables/export",
            "/api/tables/export/picture",
            "/api/tables/exports/cortex-a-1.csv",
        ] {
            for m in [axum::http::Method::GET, axum::http::Method::POST] {
                assert!(!crate::lock::open_while_locked(&m, p), "{m} {p}");
            }
        }
    }
}
