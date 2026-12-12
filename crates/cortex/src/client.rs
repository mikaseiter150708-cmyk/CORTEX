//! Minimal HTTP/1.1 client over the daemon's local link (07 §1.4: the Unix socket; on Windows the
//! named pipe, D-104): one request per connection, `Connection: close`, body read to the end. Used
//! by the CLI.

use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// A response.
#[derive(Debug)]
pub struct Resp {
    /// HTTP status.
    pub status: u16,
    /// Header pairs (lowercase names).
    pub headers: Vec<(String, String)>,
    /// Body bytes.
    pub body: Vec<u8>,
}

impl Resp {
    /// Body as JSON.
    #[must_use]
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    /// A header.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Whether an error of [`request`] came after the service took the connection: it did not answer
/// within the timeout. Anything else (no socket, refused) means nobody listens.
#[must_use]
pub fn connected_but_silent(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

/// The error of a call the running service did not answer within `waited`. The service holds a
/// call of a program the person has not allowed yet for up to `agents.approval_wait_s` (07 §2.3,
/// 45 s), longer than the CLI's 30 s: `GET /api/status` says whether approvals wait, and then the
/// answer says so — never "the service is not running" (phase 7, found in the acceptance run).
#[must_use]
pub fn silent_error(sock: &Path, waited: Duration) -> Value {
    let waiting = request(
        sock,
        "GET",
        "/api/status",
        None,
        false,
        Duration::from_secs(3),
    )
    .ok()
    .filter(|r| r.status == 200)
    .and_then(|r| r.json()["approvals_waiting"].as_u64())
    .unwrap_or(0);
    if waiting > 0 {
        serde_json::json!({"error": {
            "code": "APPROVAL_PENDING",
            "message": "CORTEX is waiting for you to allow this program to use your memory.",
            "retryable": true,
            "hint": "Click Allow in the CORTEX app or its menu bar, then run the command again."
        }})
    } else {
        serde_json::json!({"error": {
            "code": "TIMEOUT",
            "message": format!("CORTEX is running but did not answer within {} s.", waited.as_secs()),
            "retryable": true,
            "hint": "Run the command again, or give it more time with --timeout <ms>."
        }})
    }
}

/// The body of a chunked answer.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn decode_chunked_pub(b: &[u8]) -> Vec<u8> {
    decode_chunked(b)
}

fn decode_chunked(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(nl) = b.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&b[..nl])
                .trim()
                .split(';')
                .next()
                .unwrap_or("0"),
            16,
        )
        .unwrap_or(0);
        b = &b[nl + 2..];
        if size == 0 || b.len() < size {
            break;
        }
        out.extend_from_slice(&b[..size]);
        b = b.get(size + 2..).unwrap_or(&[]);
    }
    out
}

/// Send one request. `tty` marks an interactive human at the terminal (07 §4.1).
pub fn request(
    sock: &Path,
    method: &str,
    path: &str,
    body: Option<&Value>,
    tty: bool,
    timeout: Duration,
) -> std::io::Result<Resp> {
    let mut s = cortex_sys::link::connect(sock)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    let payload = body.map(Value::to_string).unwrap_or_default();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: cortexd\r\nConnection: close\r\nUser-Agent: cortex-cli/{}\r\n", cortex_core::VERSION);
    if tty {
        req.push_str("x-cortex-tty: 1\r\n");
    }
    if body.is_some() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes())?;
    s.write_all(payload.as_bytes())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| std::io::Error::other("bad response"))?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
        .collect();
    let mut body = raw[split + 4..].to_vec();
    if headers
        .iter()
        .any(|(k, v)| k == "transfer-encoding" && v.contains("chunked"))
    {
        body = decode_chunked(&body);
    }
    Ok(Resp {
        status,
        headers,
        body,
    })
}
