//! The picture the window closed with (spec 20 §3.1): `viz_snapshot.bin` in the record folder.
//!
//! The page computes where every particle of a form stands; when its window closes it hands that
//! result over (`PUT /api/viz/layout`), and a window opened again asks for it first
//! (`GET /api/viz/layout`), so the brain stands at once in its last form without the record being
//! read and laid out again. The file holds positions, sizes and colour indices of the particles and
//! the labels of the groups on screen — what the window showed, nothing more. The service never looks
//! inside beyond the magic: it streams the upload to disk and answers from a memory map, so the
//! picture is in nobody's heap while the window is closed.

// the one unsafe call of this file (mapping the saved picture) lives under `src/ffi/` (01 §4.3)
#[cfg(unix)]
#[path = "ffi/mmap.rs"]
mod mmap;
use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State as AxState};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt as _;

/// Magic of the file (the page's `layoutSnapshot.ts` writes and reads the rest).
const MAGIC: &[u8; 4] = b"CXL1";
/// Largest picture taken: a record of a million entries needs about 35 MB.
const MAX_BYTES: usize = 96 * 1024 * 1024;
/// Name of the file in the record folder.
const FILE: &str = "viz_snapshot.bin";

/// The two routes of the saved picture.
pub fn routes() -> Router<Arc<State>> {
    Router::new().route(
        "/api/viz/layout",
        get(read).put(write).layer(DefaultBodyLimit::max(MAX_BYTES)),
    )
}

fn file(s: &State) -> PathBuf {
    s.home().root().join(FILE)
}

fn internal(what: &'static str) -> ApiError {
    ApiError::new("INTERNAL", what)
}

/// Streams the upload into a private temporary file and moves it into place when it is whole, so
/// a reader (and a memory map of the old file) never sees half a picture.
async fn store(path: &Path, body: Body) -> ApiResult<usize> {
    let tmp = path.with_extension("bin.tmp");
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut out = opts
        .open(&tmp)
        .await
        .map_err(|_| internal("the picture could not be written"))?;
    // Windows: this user only through the access list (D-104)
    #[cfg(windows)]
    cortex_sys::rights::private_file(&tmp)
        .map_err(|_| internal("the picture could not be written"))?;
    let mut total = 0_usize;
    let mut head = Vec::with_capacity(MAGIC.len());
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ApiError::new("INVALID_ARGUMENT", "upload interrupted"))?;
        if head.len() < MAGIC.len() {
            let need = MAGIC.len() - head.len();
            head.extend_from_slice(&chunk[..need.min(chunk.len())]);
        }
        total += chunk.len();
        if total > MAX_BYTES || (head.len() == MAGIC.len() && head != MAGIC) {
            break;
        }
        out.write_all(&chunk)
            .await
            .map_err(|_| internal("the picture could not be written"))?;
    }
    if head != MAGIC || total > MAX_BYTES {
        drop(out);
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(ApiError::new(
            "INVALID_ARGUMENT",
            "not a layout snapshot (CXL1, at most 96 MB)",
        ));
    }
    out.flush()
        .await
        .map_err(|_| internal("the picture could not be written"))?;
    drop(out);
    tokio::fs::rename(&tmp, path)
        .await
        .map_err(|_| internal("the picture could not be put in place"))?;
    Ok(total)
}

async fn write(AxState(s): AxState<Arc<State>>, body: Body) -> ApiResult<Json<Value>> {
    let bytes = store(&file(&s), body).await?;
    Ok(Json(json!({"saved": true, "bytes": bytes})))
}

/// Maps the file read-only. Windows (D-104): read into memory instead — a mapped file there cannot
/// be replaced by the next picture while the map lives.
fn map(path: &Path) -> std::io::Result<Option<Bytes>> {
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if f.metadata()?.len() < MAGIC.len() as u64 {
        return Ok(None);
    }
    #[cfg(unix)]
    let map = Bytes::from_owner(mmap::map_file(&f)?);
    #[cfg(windows)]
    let map = {
        use std::io::Read as _;
        let mut v = Vec::new();
        let mut f = f;
        f.read_to_end(&mut v)?;
        Bytes::from(v)
    };
    Ok((map.len() >= MAGIC.len() && map[..MAGIC.len()] == MAGIC[..]).then_some(map))
}

/// The saved picture straight from the page cache, or 204 when there is none.
async fn read(AxState(s): AxState<Arc<State>>) -> ApiResult<Response> {
    let path = file(&s);
    let map = tokio::task::spawn_blocking(move || map(&path))
        .await
        .map_err(|_| internal("worker stopped"))?
        .map_err(|_| internal("the picture could not be read"))?;
    let Some(map) = map else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let mut resp = Response::new(Body::from(map));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(len: usize) -> Vec<u8> {
        let mut v = MAGIC.to_vec();
        v.extend((0..len).map(|i| u8::try_from(i % 251).unwrap_or(0)));
        v
    }

    #[tokio::test]
    async fn a_picture_is_stored_whole_and_read_back_from_the_map() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        assert!(map(&path).unwrap().is_none(), "nothing saved yet");
        let data = picture(300_000);
        let n = store(&path, Body::from(data.clone())).await.unwrap();
        assert_eq!(n, data.len());
        assert!(!path.with_extension("bin.tmp").exists());
        assert_eq!(cortex_sys::rights::is_private(&path).ok(), Some(true));
        let m = map(&path).unwrap().unwrap();
        assert_eq!(&m[..], &data[..]);
    }

    #[tokio::test]
    async fn a_new_picture_replaces_the_old_one_under_a_live_map() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let first = picture(50_000);
        store(&path, Body::from(first.clone())).await.unwrap();
        let old = map(&path).unwrap().unwrap();
        let second = picture(10);
        store(&path, Body::from(second.clone())).await.unwrap();
        // the map of the replaced file still reads the old picture, the path the new one
        assert_eq!(&old[..], &first[..]);
        assert_eq!(&map(&path).unwrap().unwrap()[..], &second[..]);
    }

    #[tokio::test]
    async fn anything_else_is_refused_and_leaves_the_saved_picture_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let good = picture(100);
        store(&path, Body::from(good.clone())).await.unwrap();
        for bad in [Vec::new(), b"CX".to_vec(), b"<html>not a picture".to_vec()] {
            let e = store(&path, Body::from(bad)).await.unwrap_err();
            assert_eq!(e.code, "INVALID_ARGUMENT");
            assert!(!path.with_extension("bin.tmp").exists());
        }
        assert_eq!(&map(&path).unwrap().unwrap()[..], &good[..]);
    }

    #[tokio::test]
    async fn a_file_that_is_not_a_picture_reads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"no").unwrap();
        assert!(map(&path).unwrap().is_none());
        std::fs::write(&path, b"JUNKJUNK").unwrap();
        assert!(map(&path).unwrap().is_none());
    }
}
