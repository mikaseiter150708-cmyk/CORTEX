//! 20 §3.1 / test 4 of 20 §5: `cortex mcp` stays thin. A real service on an invented record
//! (`target/mc/`, first port 7793) and ten real bridges; the service's memory report
//! (`phys_footprint` of every process of the family, role `mcp`) must show at most 40 MB for all ten
//! together (4 MB each). The bridges also answer `initialize` with JSON-RPC lines only.

// the bridges' memory as macOS measures it (`phys_footprint`, 20 §3.1): a Mac measurement
#![cfg(target_os = "macos")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::cast_precision_loss,
    missing_docs,
    reason = "test code"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        // a graceful stop on Unix; Windows has no SIGTERM for a console-less child
        #[cfg(unix)]
        let _ = Command::new("/bin/kill")
            .arg(self.0.id().to_string())
            .status();
        #[cfg(windows)]
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn uds_get(sock: &Path, path: &str) -> String {
    let mut s = cortex_sys::link::connect(sock).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: cortex\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out.split_once("\r\n\r\n")
        .map(|x| x.1.to_string())
        .unwrap_or_default()
}

fn dechunk(b: &str) -> String {
    if serde_json::from_str::<serde_json::Value>(b).is_ok() {
        return b.to_string();
    }
    let mut out = String::new();
    let mut rest = b;
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || tail.len() < n {
            break;
        }
        out.push_str(&tail[..n]);
        rest = tail[n..].trim_start_matches("\r\n");
    }
    out
}

#[test]
fn ten_bridges_stay_under_forty_megabytes() {
    let bin = env!("CARGO_BIN_EXE_cortex");
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/mc");
    std::fs::create_dir_all(&base).unwrap();
    let base = std::fs::canonicalize(base).unwrap();
    let home = base.join(format!("b{}", std::process::id() % 10_000));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("places")).unwrap();
    let env = |c: &mut Command| {
        c.env("CORTEX_HOME", &home)
            .env("CORTEX_KEY_SOURCE", "file")
            .env("CORTEX_DISCOVERY_HOME", home.join("places"))
            .env("CORTEX_API_PORT", "7793")
            .env_remove("CORTEX_DEV");
    };
    let mut d = Command::new(bin);
    d.arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    env(&mut d);
    let _daemon = Kill(d.spawn().unwrap());
    let sock = home.join("run/cortexd.sock");
    let t0 = Instant::now();
    while !sock.exists() {
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "service did not start"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(500));
    let mut bridges = Vec::new();
    for i in 0..10 {
        let mut c = Command::new(bin);
        c.args(["mcp", "--client", "claude-code"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        env(&mut c);
        let mut child = c.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":{i},"method":"initialize","params":{{"protocolVersion":"2025-11-25","capabilities":{{}},"clientInfo":{{"name":"claude-code","version":"t"}}}}}}"#).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(line.trim()).expect("only JSON-RPC on stdout");
        assert_eq!(v["result"]["serverInfo"]["name"], "cortex", "{line}");
        bridges.push((Kill(child), stdin, out));
    }
    std::thread::sleep(Duration::from_millis(500));
    let mem: serde_json::Value =
        serde_json::from_str(&dechunk(&uds_get(&sock, "/api/memory"))).unwrap();
    let procs = mem["processes"].as_array().cloned().unwrap_or_default();
    let mcp: Vec<&serde_json::Value> = procs.iter().filter(|p| p["role"] == "mcp").collect();
    let total: u64 = mcp.iter().map(|p| p["bytes"].as_u64().unwrap_or(0)).sum();
    let max = mcp
        .iter()
        .map(|p| p["bytes"].as_u64().unwrap_or(0))
        .max()
        .unwrap_or(0);
    eprintln!(
        "ten bridges: {} processes, {:.1} MB together, largest {:.1} MB",
        mcp.len(),
        total as f64 / 1e6,
        max as f64 / 1e6
    );
    assert_eq!(mcp.len(), 10, "{mem}");
    assert!(total <= 40 * 1024 * 1024, "ten bridges hold {total} bytes");
    // EOF on stdin ends a bridge with exit code 0
    let (mut child, stdin, _out) = bridges.pop().unwrap();
    drop(stdin);
    let t0 = Instant::now();
    loop {
        if let Some(st) = child.0.try_wait().unwrap() {
            assert!(st.success());
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(bridges);
    let _ = std::fs::remove_dir_all(&home);
}
