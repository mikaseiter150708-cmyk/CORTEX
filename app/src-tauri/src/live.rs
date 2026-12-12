//! The "Record live" line of the menu-bar item. The app holds no state of the record: it asks the
//! service (`GET /api/live`) when the person points at the item, never on a timer, and shows the
//! answer as text.

use serde_json::Value;
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Longest wait for the service; the menu never hangs on it.
const WAIT: Duration = Duration::from_millis(300);

/// The line the menu shows for an answer of the service (`None`: it did not answer).
pub fn text(state: Option<&Value>) -> &'static str {
    match state {
        None => "Record live: service not running",
        Some(v) if v["recording"] == true => "Record live: on",
        Some(v) if v["on"] == true => "Record live: paused",
        Some(_) => "Record live: off",
    }
}

/// The JSON body of a `200` answer; anything else is no answer.
fn parse(response: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(response).ok()?;
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") {
        return None;
    }
    serde_json::from_str(body.trim()).ok()
}

/// Asks the service on `127.0.0.1:port` for the state of Record Live.
pub fn read(port: u16, token: &str) -> Option<Value> {
    call(port, token, "GET", "/api/live", None)
}

/// One request to the service on `127.0.0.1:port` with the window's token; the JSON of a `200`.
pub fn call(
    port: u16,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Option<Value> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, WAIT).ok()?;
    stream.set_read_timeout(Some(WAIT * 4)).ok()?;
    stream.set_write_timeout(Some(WAIT)).ok()?;
    let body = body.map(Value::to_string).unwrap_or_default();
    let kind = if body.is_empty() {
        String::new()
    } else {
        "content-type: application/json\r\n".to_string()
    };
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nx-cortex-token: {token}\r\n{kind}content-length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut answer = Vec::new();
    stream.take(256 * 1024).read_to_end(&mut answer).ok()?;
    parse(&answer)
}

/// Is Record Live switched on (the check mark of the menu)?
pub fn is_on(state: Option<&Value>) -> bool {
    state.is_some_and(|v| v["on"] == true)
}

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// The status line of the menu (08 §5.35): "No AI running now" or "Running: embedding 1,204 /
/// 9,880" from `GET /api/status`.
pub fn status_text(status: Option<&Value>) -> String {
    let Some(st) = status else {
        return "Service not running".into();
    };
    let Some(job) = st["jobs"].as_array().and_then(|j| j.first()) else {
        return "No AI running now".into();
    };
    let kind = job["type"].as_str().unwrap_or("work").replace('_', " ");
    let d = &job["detail"];
    match (d["done"].as_i64(), d["total"].as_i64()) {
        (Some(done), Some(total)) if total > 0 => {
            format!("Running: {kind} {} / {}", thousands(done), thousands(total))
        }
        _ => {
            let p = job["progress"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
            #[allow(clippy::cast_possible_truncation, reason = "a percent")]
            let pct = (p * 100.0).round() as i64;
            format!("Running: {kind} {pct}%")
        }
    }
}

/// The menu-bar menu of 08 §5.35 in order: id, label, shortcut; `-` is a separator. `build_tray`
/// builds the native menu from it (the status line's label is its text when nothing runs; "export"
/// is the submenu of [`EXPORTS`]), and the menu demo page draws the same rows (agent S: a native menu
/// cannot be photographed without bringing a window to the front).
pub const MENU: [(&str, &str, Option<&str>); 9] = [
    ("live", "Record Live", Some("Alt+Cmd+R")),
    ("status", "No AI running now", None),
    ("-", "", None),
    ("capture", "Quick Capture", Some("Alt+Cmd+K")),
    ("export", "Request an Export", None),
    ("-", "", None),
    ("open", "Open CORTEX", None),
    ("lock", "Lock CORTEX", None),
    ("quit", "Quit CORTEX and Stop Recording", None),
];

/// The label of a row of [`MENU`].
pub fn menu_label(id: &str) -> &'static str {
    MENU.iter().find(|m| m.0 == id).map_or("", |m| m.1)
}

/// The shortcut of a row of [`MENU`].
pub fn menu_key(id: &str) -> &'static str {
    MENU.iter()
        .find(|m| m.0 == id)
        .and_then(|m| m.2)
        .unwrap_or("")
}

/// The services of "Request an Export ▸" (08 §5.35) and their export pages (04 §14.2).
pub const EXPORTS: [(&str, &str, &str); 3] = [
    (
        "chatgpt",
        "ChatGPT",
        "https://chatgpt.com/#settings/DataControls",
    ),
    (
        "claude",
        "Claude",
        "https://claude.ai/settings/data-privacy-controls",
    ),
    ("gemini", "Gemini", "https://takeout.google.com/"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::net::TcpListener;

    #[test]
    fn the_line_says_on_paused_off_or_that_nobody_answered() {
        assert_eq!(
            text(Some(&json!({"on": true, "recording": true}))),
            "Record live: on"
        );
        assert_eq!(
            text(Some(
                &json!({"on": true, "recording": false, "paused_by": "disk"})
            )),
            "Record live: paused"
        );
        assert_eq!(
            text(Some(&json!({"on": false, "recording": false}))),
            "Record live: off"
        );
        assert_eq!(text(Some(&json!({}))), "Record live: off");
        assert_eq!(text(None), "Record live: service not running");
    }

    #[test]
    fn only_a_200_with_json_is_an_answer() {
        let ok = b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\n\r\n{\"on\":true}";
        assert_eq!(parse(ok), Some(json!({"on": true})));
        assert_eq!(
            parse(b"HTTP/1.1 401 Unauthorized\r\n\r\n{\"error\":{}}"),
            None
        );
        assert_eq!(parse(b"HTTP/1.1 200 OK\r\n\r\nnot json"), None);
        assert_eq!(parse(b"garbage"), None);
        assert_eq!(parse(&[0xff, 0xfe]), None);
    }

    #[test]
    fn asks_the_service_with_host_and_token_and_reads_its_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buf = [0_u8; 512];
            while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
            }
            let body = r#"{"on":true,"recording":true,"paused_by":null}"#;
            write!(
                s,
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            String::from_utf8(seen).unwrap()
        });
        let state = read(port, "tok123");
        let request = server.join().unwrap();
        assert!(request.starts_with("GET /api/live HTTP/1.1\r\n"));
        assert!(request.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
        assert!(request.contains("x-cortex-token: tok123\r\n"));
        assert_eq!(text(state.as_ref()), "Record live: on");
    }

    #[test]
    fn the_menu_status_line_names_the_running_work() {
        assert_eq!(status_text(Some(&json!({"jobs": []}))), "No AI running now");
        assert_eq!(
            status_text(Some(
                &json!({"jobs": [{"type": "embedding", "progress": 0.12,
                "detail": {"done": 1204, "total": 9880}}]})
            )),
            "Running: embedding 1,204 / 9,880"
        );
        assert_eq!(
            status_text(Some(
                &json!({"jobs": [{"type": "import_file", "progress": 0.5, "detail": null}]})
            )),
            "Running: import file 50%"
        );
        assert_eq!(status_text(None), "Service not running");
        assert!(is_on(Some(&json!({"on": true, "recording": false}))));
        assert!(!is_on(None));
        assert_eq!(EXPORTS.len(), 3);
    }

    #[test]
    fn a_service_that_is_not_there_is_no_answer() {
        // a port nobody listens on: bind, note it, close
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert_eq!(read(port, "t"), None);
    }

    /// 08 §5.35: the rows, in order, that `build_tray` builds. With `CORTEX_MENU_JSON=<file>` the
    /// rows and the export services are written there for the menu demo page (agent S).
    #[test]
    fn the_menu_has_the_rows_of_08_5_35() {
        let labels: Vec<&str> = MENU.iter().map(|m| m.1).collect();
        assert_eq!(
            labels,
            [
                "Record Live",
                "No AI running now",
                "",
                "Quick Capture",
                "Request an Export",
                "",
                "Open CORTEX",
                "Lock CORTEX",
                "Quit CORTEX and Stop Recording"
            ]
        );
        assert_eq!(menu_key("live"), "Alt+Cmd+R");
        assert_eq!(menu_key("capture"), "Alt+Cmd+K");
        if let Some(path) = std::env::var_os("CORTEX_MENU_JSON") {
            let rows: Vec<Value> = MENU
                .iter()
                .map(|(id, label, key)| json!({"id": id, "label": label, "key": key}))
                .collect();
            let exports: Vec<&str> = EXPORTS.iter().map(|e| e.1).collect();
            let busy = status_text(Some(
                &json!({"jobs": [{"type": "embedding", "detail": {"done": 1204, "total": 9880}}]}),
            ));
            std::fs::write(
                path,
                json!({"rows": rows, "exports": exports, "status_running": busy}).to_string(),
            )
            .unwrap();
        }
    }
}
