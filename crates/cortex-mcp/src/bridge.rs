//! `cortex mcp` (07 §2.1 stdio, 20 §3.1): a thin bridge. No database, no index, no model, no async
//! runtime — two threads that copy lines between stdin/stdout and one upgraded connection on the
//! service's Unix socket. stdout carries nothing but JSON-RPC lines.
//!
//! When the service goes away, every open request gets a JSON-RPC error (`-32000`,
//! `data.code = CORTEX_UNAVAILABLE`); the bridge reconnects up to three times, one second apart,
//! repeats the client's `initialize` on the new connection and sends
//! `notifications/tools/list_changed` so the client refreshes.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Options of the bridge.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `--client <slug>`.
    pub client: Option<String>,
    /// Pid of the client (the bridge's parent).
    pub peer_pid: Option<u32>,
    /// Reconnect attempts after the service went away.
    pub retries: u32,
    /// Pause between attempts.
    pub retry_pause: Duration,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Open the upgraded connection; returns the stream positioned after the `101` head.
pub fn connect(sock: &Path, o: &Options) -> std::io::Result<UnixStream> {
    let mut s = UnixStream::connect(sock)?;
    let head = format!(
        "POST /mcp/bridge HTTP/1.1\r\nHost: cortex\r\nConnection: Upgrade\r\nUpgrade: cortex-mcp\r\nx-cortex-bridge: stdio\r\nx-cortex-peer-pid: {}\r\nx-cortex-client-hint: {}\r\nContent-Length: 0\r\n\r\n",
        o.peer_pid.unwrap_or(0),
        o.client.as_deref().unwrap_or("")
    );
    s.write_all(head.as_bytes())?;
    // read the response head byte by byte: nothing after it may be consumed
    let mut buf = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if s.read(&mut b)? == 0 || buf.len() > 8192 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionAborted,
                "no upgrade",
            ));
        }
        buf.push(b[0]);
    }
    let head = String::from_utf8_lossy(&buf);
    if !head.starts_with("HTTP/1.1 101") {
        let code = head.split_whitespace().nth(1).unwrap_or("?").to_string();
        return Err(std::io::Error::other(format!(
            "service refused the bridge ({code})"
        )));
    }
    Ok(s)
}

#[derive(Default)]
struct Shared {
    open: HashSet<String>,
    init: Option<String>,
    initialized: Option<String>,
    done: bool,
}

fn unavailable(id: &str) -> Value {
    let id: Value = serde_json::from_str(id).unwrap_or(Value::Null);
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "CORTEX is not running",
        "data": {"code": "CORTEX_UNAVAILABLE", "retryable": true}}})
}

/// Run the bridge until stdin ends. Returns the exit code (0 on EOF, 3 when the service could not
/// be reached at all).
pub fn run<I: Read + Send + 'static, O: Write + Send + 'static>(
    sock: &Path,
    o: &Options,
    stdin: I,
    stdout: O,
) -> u8 {
    let out = Arc::new(Mutex::new(stdout));
    let shared = Arc::new(Mutex::new(Shared::default()));
    let write_out = |out: &Arc<Mutex<O>>, v: &str| {
        let mut w = lock(out);
        let _ = w.write_all(v.as_bytes());
        let _ = w.write_all(b"\n");
        let _ = w.flush();
    };
    let mut conn = match connect(sock, o) {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!(event = "bridge.connect", error = %e);
            None
        }
    };
    let writer: Arc<Mutex<Option<UnixStream>>> =
        Arc::new(Mutex::new(conn.as_ref().and_then(|c| c.try_clone().ok())));
    // stdin → socket
    let input = {
        let shared = shared.clone();
        let writer = writer.clone();
        let out = out.clone();
        // a small stack: the thread only copies lines (20 §3.1, ≤ 4 MB per bridge)
        std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || {
                let mut lines = BufReader::new(stdin).lines();
                while let Some(Ok(line)) = lines.next() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let v: Option<Value> = serde_json::from_str(&line).ok();
                    let id = v
                        .as_ref()
                        .and_then(|v| v.get("id"))
                        .filter(|_| v.as_ref().is_some_and(|v| v.get("method").is_some()))
                        .map(Value::to_string);
                    {
                        let mut sh = lock(&shared);
                        if let Some(i) = &id {
                            sh.open.insert(i.clone());
                        }
                        match v
                            .as_ref()
                            .and_then(|v| v.get("method"))
                            .and_then(Value::as_str)
                        {
                            Some("initialize") => sh.init = Some(line.clone()),
                            Some("notifications/initialized") => {
                                sh.initialized = Some(line.clone());
                            }
                            _ => {}
                        }
                    }
                    let sent = {
                        let mut w = lock(&writer);
                        match w.as_mut() {
                            Some(s) => s.write_all(format!("{line}\n").as_bytes()).is_ok(),
                            None => false,
                        }
                    };
                    if !sent {
                        if let Some(i) = id {
                            lock(&shared).open.remove(&i);
                            let mut w = lock(&out);
                            let _ = writeln!(w, "{}", unavailable(&i));
                            let _ = w.flush();
                        }
                    }
                }
                lock(&shared).done = true;
                if let Some(s) = lock(&writer).as_ref() {
                    let _ = s.shutdown(std::net::Shutdown::Both);
                }
            })
    };
    let Ok(input) = input else {
        return 3;
    };
    let reached = conn.is_some();
    // socket → stdout, with reconnects
    loop {
        if let Some(c) = conn.take() {
            let mut lines = BufReader::new(c).lines();
            while let Some(Ok(line)) = lines.next() {
                let v: Option<Value> = serde_json::from_str(&line).ok();
                if let Some(id) = v.as_ref().and_then(|v| v.get("id")) {
                    let key = id.to_string();
                    if key.starts_with("\"cortex-bridge-")
                        && v.as_ref().is_some_and(|v| v.get("method").is_none())
                    {
                        continue; // our repeated initialize
                    }
                    lock(&shared).open.remove(&key);
                }
                write_out(&out, &line);
            }
        }
        if lock(&shared).done {
            break;
        }
        // the service went away: answer what is open, then try again
        let open: Vec<String> = lock(&shared).open.drain().collect();
        for i in open {
            write_out(&out, &unavailable(&i).to_string());
        }
        *lock(&writer) = None;
        let mut again = None;
        for _ in 0..o.retries {
            std::thread::sleep(o.retry_pause);
            if lock(&shared).done {
                break;
            }
            if let Ok(c) = connect(sock, o) {
                again = Some(c);
                break;
            }
        }
        let Some(c) = again else {
            if lock(&shared).done {
                break;
            }
            // keep answering with errors until stdin ends
            while !lock(&shared).done {
                std::thread::sleep(Duration::from_millis(200));
                let open: Vec<String> = lock(&shared).open.drain().collect();
                for i in open {
                    write_out(&out, &unavailable(&i).to_string());
                }
            }
            break;
        };
        let (init, inited) = {
            let sh = lock(&shared);
            (sh.init.clone(), sh.initialized.clone())
        };
        if let Ok(mut w) = c.try_clone() {
            if let Some(i) = init.and_then(|l| serde_json::from_str::<Value>(&l).ok()) {
                let mut i = i;
                i["id"] = json!("cortex-bridge-reinit");
                let _ = w.write_all(format!("{i}\n").as_bytes());
            }
            if let Some(l) = inited {
                let _ = w.write_all(format!("{l}\n").as_bytes());
            }
            *lock(&writer) = Some(w);
        }
        write_out(
            &out,
            &json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}).to_string(),
        );
        conn = Some(c);
    }
    let _ = input.join();
    if reached {
        0
    } else {
        3
    }
}
