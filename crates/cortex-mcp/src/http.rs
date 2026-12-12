//! The two transports inside the service (07 §2.1): Streamable HTTP on `/mcp` (127.0.0.1, client
//! token) and the stdio bridge's upgrade on `/mcp/bridge` (Unix socket only). Both hand every
//! message to the same [`Mcp`].

use crate::server::{response, Mcp, RpcError, VERSIONS};
use crate::Host;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use cortex_tools::clients::{self, Hello};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

/// The routes `/mcp` and `/mcp/bridge`.
pub fn routes<H: Host>(mcp: Arc<Mcp<H>>) -> Router {
    Router::new()
        .route(
            "/mcp",
            post(post_mcp::<H>)
                .get(get_mcp::<H>)
                .delete(delete_mcp::<H>),
        )
        .route("/mcp/bridge", post(bridge::<H>))
        .with_state(mcp)
}

fn status(code: StatusCode, msg: &str) -> Response {
    (
        code,
        axum::Json(
            json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": msg}}),
        ),
    )
        .into_response()
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string())
}

fn unauthorized(msg: &str) -> Response {
    let mut r = (
        StatusCode::UNAUTHORIZED,
        axum::Json(
            json!({"error": {"code": "UNAUTHENTICATED", "message": msg, "retryable": false}}),
        ),
    )
        .into_response();
    r.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"cortex\""),
    );
    r
}

/// The client a request's token belongs to (07 §2.2.3), or the refusal.
async fn authenticate<H: Host>(
    mcp: &Arc<Mcp<H>>,
    h: &HeaderMap,
    ext: &axum::http::Extensions,
) -> Result<clients::Client, Response> {
    let Some(t) = bearer(h) else {
        return Err(unauthorized("token missing"));
    };
    if mcp.host.is_app_token(&t) {
        return Err((StatusCode::FORBIDDEN, axum::Json(json!({"error": {"code": "UNAUTHENTICATED", "message": "use a client token", "retryable": false,
            "hint": "Copy Config in CORTEX → Settings → AI agents makes a token for this client."}}))).into_response());
    }
    let host = mcp.host.clone();
    let c = tokio::task::spawn_blocking(move || {
        let w = host.db().writer();
        clients::check_token(&w, &t, host.now())
    })
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    let c = c.ok_or_else(|| unauthorized("token unknown or revoked"))?;
    if !mcp.host.http_client_ok(&c, ext) {
        // the token belongs to another client than the one the service finds behind this
        // connection (D-069): it says only what the person can do
        return Err((
            StatusCode::FORBIDDEN,
            axum::Json(json!({"error": {"code": "UNAUTHENTICATED",
            "message": "this access token belongs to another app", "retryable": false,
            "hint": "Copy Config in CORTEX → Settings → AI agents makes a token for this app."}})),
        )
            .into_response());
    }
    Ok(c)
}

fn sse_event(
    id: Option<u64>,
    v: &Value,
) -> Result<axum::response::sse::Event, std::convert::Infallible> {
    let e = axum::response::sse::Event::default()
        .event("message")
        .data(v.to_string());
    Ok(match id {
        Some(i) => e.id(i.to_string()),
        None => e,
    })
}

async fn post_mcp<H: Host>(
    State(mcp): State<Arc<Mcp<H>>>,
    parts: axum::http::request::Parts,
    body: axum::body::Bytes,
) -> Response {
    let headers = parts.headers.clone();
    let client = match authenticate(&mcp, &headers, &parts.extensions).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !accept.contains("application/json")
        && !accept.contains("text/event-stream")
        && !accept.contains("*/*")
    {
        return status(
            StatusCode::NOT_ACCEPTABLE,
            "Accept must name application/json and text/event-stream",
        );
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, axum::Json(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}))).into_response();
    };
    if !msg.is_object() {
        return status(
            StatusCode::BAD_REQUEST,
            "send one JSON-RPC message per request",
        );
    }
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    if method == "initialize" {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let hello = Hello {
            token_client: Some(client.slug.clone()),
            transport: "http".into(),
            ..Hello::default()
        };
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        return match mcp.initialize(hello, &params, None).await {
            Ok((sess, result)) => {
                let mut r = axum::Json(response(&id, Ok(result))).into_response();
                if let Ok(v) = HeaderValue::from_str(&sess.id) {
                    r.headers_mut().insert("mcp-session-id", v);
                }
                r
            }
            Err(e) => axum::Json(response(&id, Err(e))).into_response(),
        };
    }
    let Some(sid) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) else {
        return status(StatusCode::BAD_REQUEST, "Mcp-Session-Id missing");
    };
    let Some(sess) = mcp.session(sid) else {
        return status(
            StatusCode::NOT_FOUND,
            "unknown or expired session; initialize again",
        );
    };
    if sess.client().id != client.id {
        return status(StatusCode::NOT_FOUND, "unknown session for this token");
    }
    match headers
        .get("mcp-protocol-version")
        .and_then(|v| v.to_str().ok())
    {
        Some(v) if !VERSIONS.contains(&v) => {
            return status(StatusCode::BAD_REQUEST, "unsupported MCP-Protocol-Version")
        }
        _ => {}
    }
    if msg.get("id").is_none() || msg.get("method").is_none() {
        let _ = mcp.handle(&sess, msg, None).await;
        return StatusCode::ACCEPTED.into_response();
    }
    let streaming = msg.pointer("/params/_meta/progressToken").is_some()
        || (method == "tools/call"
            && msg
                .pointer("/params/name")
                .and_then(Value::as_str)
                .and_then(cortex_tools::registry::get)
                .is_some_and(|s| s.streaming || s.class.needs_approval()));
    if !streaming || !accept.contains("text/event-stream") {
        let r = mcp.handle(&sess, msg, None).await.unwrap_or(Value::Null);
        return axum::Json(r).into_response();
    }
    // event stream: progress first, the response last
    let (tx, rx) = mpsc::unbounded_channel::<Value>();
    let m2 = mcp.clone();
    tokio::spawn(async move {
        let tx2 = tx.clone();
        if let Some(r) = m2.handle(&sess, msg, Some(tx2)).await {
            let _ = tx.send(r);
        }
    });
    let stream =
        tokio_stream::wrappers::UnboundedReceiverStream::new(rx).map(|v| sse_event(None, &v));
    axum::response::sse::Sse::new(stream).into_response()
}

async fn get_mcp<H: Host>(
    State(mcp): State<Arc<Mcp<H>>>,
    parts: axum::http::request::Parts,
) -> Response {
    let headers = parts.headers.clone();
    let client = match authenticate(&mcp, &headers, &parts.extensions).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !accept.contains("text/event-stream") {
        return status(
            StatusCode::METHOD_NOT_ALLOWED,
            "GET needs Accept: text/event-stream",
        );
    }
    let Some(sid) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) else {
        return status(StatusCode::BAD_REQUEST, "Mcp-Session-Id missing");
    };
    let Some(sess) = mcp.session(sid) else {
        return status(
            StatusCode::NOT_FOUND,
            "unknown or expired session; initialize again",
        );
    };
    if sess.client().id != client.id {
        return status(StatusCode::NOT_FOUND, "unknown session for this token");
    }
    if sess.get_open.swap(true, Ordering::SeqCst) {
        return status(
            StatusCode::CONFLICT,
            "a stream is already open for this session",
        );
    }
    // with `Last-Event-ID` the events after it (at most five minutes old) come first
    let last: Option<u64> = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    let rx = sess.subscribe();
    let missed = last.map(|l| sess.replay(l)).unwrap_or_default();
    struct Guard(Arc<crate::server::Session>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.get_open.store(false, Ordering::SeqCst);
        }
    }
    let guard = Guard(sess.clone());
    let live =
        tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|e| async move { e.ok() });
    let stream = futures_util::stream::iter(missed)
        .chain(live)
        .map(move |(id, v)| {
            let _keep = &guard;
            sse_event(Some(id), &v)
        });
    axum::response::sse::Sse::new(stream)
        .keep_alive(axum::response::sse::KeepAlive::default())
        .into_response()
}

async fn delete_mcp<H: Host>(
    State(mcp): State<Arc<Mcp<H>>>,
    parts: axum::http::request::Parts,
) -> Response {
    let headers = parts.headers.clone();
    if let Err(r) = authenticate(&mcp, &headers, &parts.extensions).await {
        return r;
    }
    let Some(sid) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) else {
        return status(StatusCode::BAD_REQUEST, "Mcp-Session-Id missing");
    };
    if mcp.end(sid) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        status(StatusCode::NOT_FOUND, "unknown session")
    }
}

/// `POST /mcp/bridge` with `Upgrade: cortex-mcp` (Unix socket only): the stdio bridge's byte
/// stream, one JSON-RPC message per line in both directions.
async fn bridge<H: Host>(State(mcp): State<Arc<Mcp<H>>>, req: Request) -> Response {
    if !mcp.host.on_socket(&req) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let h = req.headers();
    if h.get(header::UPGRADE).and_then(|v| v.to_str().ok()) != Some("cortex-mcp") {
        return status(StatusCode::BAD_REQUEST, "Upgrade: cortex-mcp expected");
    }
    let hello = Hello {
        hint: h
            .get("x-cortex-client-hint")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .filter(|s| !s.is_empty()),
        peer_pid: h
            .get("x-cortex-peer-pid")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok()),
        transport: "stdio".into(),
        // the service's own finding wins over the hint, the pid and `clientInfo` (spec 23 §3 rule 7)
        detected: mcp.host.detected_client(&req),
        ..Hello::default()
    };
    let upgrade = hyper::upgrade::on(req);
    tokio::spawn(async move {
        let Ok(up) = upgrade.await else { return };
        serve_stream(mcp, hello, hyper_util::rt::TokioIo::new(up)).await;
    });
    let mut r = Response::new(Body::empty());
    *r.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    r.headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    r.headers_mut()
        .insert(header::UPGRADE, HeaderValue::from_static("cortex-mcp"));
    r
}

/// Serve one bridge connection until it closes.
pub async fn serve_stream<H: Host, S>(mcp: Arc<Mcp<H>>, hello: Hello, io: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
{
    let (rd, mut wr) = tokio::io::split(io);
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        while let Some(v) = rx.recv().await {
            let mut line = v.to_string();
            line.push('\n');
            if wr.write_all(line.as_bytes()).await.is_err() || wr.flush().await.is_err() {
                break;
            }
        }
    });
    let mut lines = tokio::io::BufReader::new(rd).lines();
    let mut sess: Option<Arc<crate::server::Session>> = None;
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            let _ = tx.send(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}));
            continue;
        };
        let id = msg.get("id").cloned();
        if msg.get("method").and_then(Value::as_str) == Some("initialize") {
            let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
            let r = mcp
                .initialize(hello.clone(), &params, Some(tx.clone()))
                .await;
            let reply = match r {
                Ok((s, result)) => {
                    sess = Some(s);
                    response(&id.unwrap_or(Value::Null), Ok(result))
                }
                Err(e) => response(&id.unwrap_or(Value::Null), Err(e)),
            };
            let _ = tx.send(reply);
            continue;
        }
        let Some(s) = sess.clone() else {
            if let Some(id) = id {
                let _ = tx.send(response(
                    &id,
                    Err(RpcError::new(-32002, "initialize first")),
                ));
            }
            continue;
        };
        let m2 = mcp.clone();
        let tx2 = tx.clone();
        tokio::spawn(async move {
            if let Some(r) = m2.handle(&s, msg, None).await {
                let _ = tx2.send(r);
            }
        });
    }
    if let Some(s) = sess {
        mcp.end(&s.id);
    }
    drop(tx);
    let _ = writer.await;
}
