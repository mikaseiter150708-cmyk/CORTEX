//! Phase 7 commands (07 §4.3): `cortex export`, `cortex backup`, `cortex restore`, `cortex doctor`.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line program prints its result"
)]
#![allow(
    clippy::verbose_bit_mask,
    reason = "file modes are read as masks, as in chmod"
)]
use crate::Ctx;
use serde_json::{json, Value};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn mb(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "a size for people")]
    let m = bytes as f64 / 1_048_576.0;
    if m < 0.1 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{m:.1} MB")
    }
}

/// `cortex export` → `POST /api/export`.
#[allow(
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    reason = "the parsed arguments are handed over"
)]
pub fn export(
    cx: &Ctx,
    format: &str,
    out: Option<&Path>,
    space: Option<String>,
    from: Option<String>,
    to_day: Option<String>,
    include_sqlite: bool,
) -> Result<(), u8> {
    let to = match out {
        Some(p) => Some(absolute(p).map_err(|m| cx.fail(&invalid(&m)))?),
        None => None,
    };
    let body = json!({"format": format, "to": to, "space": space, "from": from, "to_day": to_day,
        "include_sqlite": include_sqlite});
    let v = cx.json_call("POST", "/api/export", Some(&body))?;
    cx.out(&v, |v| {
        format!(
            "{}  ({}, {} records, {} notes, {} ledger entries)",
            v["path"].as_str().unwrap_or(""),
            mb(v["bytes"].as_u64().unwrap_or(0)),
            v["records"],
            v["notes"],
            v["entries"]
        )
    });
    Ok(())
}

fn invalid(m: &str) -> Value {
    json!({"error": {"code": "INVALID_ARGUMENT", "message": m}})
}

fn absolute(p: &Path) -> Result<PathBuf, String> {
    if p.is_absolute() {
        return Ok(p.to_path_buf());
    }
    std::env::current_dir()
        .map(|d| d.join(p))
        .map_err(|e| e.to_string())
}

/// A passphrase from the first line of stdin, or asked in the terminal without echo.
fn passphrase(from_stdin: bool, twice: bool) -> Result<zeroize::Zeroizing<String>, String> {
    if from_stdin {
        let mut s = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut s)
            .map_err(|e| e.to_string())?;
        let s = zeroize::Zeroizing::new(s.trim_end_matches(['\r', '\n']).to_string());
        return Ok(s);
    }
    if !std::io::stdin().is_terminal() {
        return Err("no terminal to ask the passphrase in; use --passphrase-stdin".into());
    }
    let ask = |prompt: &str| -> Result<zeroize::Zeroizing<String>, String> {
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        let tty = || std::fs::File::open("/dev/tty").map(std::process::Stdio::from);
        let _ = std::process::Command::new("/bin/stty")
            .arg("-echo")
            .stdin(tty().map_err(|e| e.to_string())?)
            .status();
        let mut s = String::new();
        let r = std::io::stdin().lock().read_line(&mut s);
        let _ = std::process::Command::new("/bin/stty")
            .arg("echo")
            .stdin(tty().map_err(|e| e.to_string())?)
            .status();
        eprintln!();
        r.map_err(|e| e.to_string())?;
        Ok(zeroize::Zeroizing::new(
            s.trim_end_matches(['\r', '\n']).to_string(),
        ))
    };
    let p = ask("Passphrase for the backup: ")?;
    if twice {
        let q = ask("Same passphrase again: ")?;
        if *p != *q {
            return Err("the two passphrases differ".into());
        }
    }
    Ok(p)
}

/// `cortex backup --to <folder>` → `POST /api/backup`.
pub fn backup(cx: &Ctx, to: &Path, from_stdin: bool) -> Result<(), u8> {
    let to = absolute(to).map_err(|m| cx.fail(&invalid(&m)))?;
    let pass = passphrase(from_stdin, true).map_err(|m| cx.fail(&invalid(&m)))?;
    if !from_stdin && !cx.json {
        eprintln!("Encrypting (this takes a moment for a large record)…");
    }
    let body = json!({"to": to, "passphrase": pass.as_str()});
    let v = cx.json_call("POST", "/api/backup", Some(&body))?;
    cx.out(&v, |v| {
        format!(
            "{}  ({}, {} files, ledger head #{})\nKeep the passphrase safe: without it the backup cannot be opened.",
            v["path"].as_str().unwrap_or(""),
            mb(v["bytes"].as_u64().unwrap_or(0)),
            v["files"],
            v["head_seq"]
        )
    });
    Ok(())
}

/// `cortex restore <file>`: runs here, not in the service (the target folder has no record yet).
pub fn restore(cx: &Ctx, file: &Path, from_stdin: bool, check: bool) -> Result<(), u8> {
    let pass = passphrase(from_stdin, false).map_err(|m| cx.fail(&invalid(&m)))?;
    if check {
        return match cortex_core::backup::inspect(file, pass.as_bytes()) {
            Ok(m) => {
                cx.out(&m, |m| {
                    format!(
                        "The backup opens. Written {} by CORTEX {}, ledger head #{}, {} files.",
                        jiff::Timestamp::from_millisecond(m["created_at"].as_i64().unwrap_or(0))
                            .map(|t| t.to_string())
                            .unwrap_or_default(),
                        m["app_version"].as_str().unwrap_or("?"),
                        m["ledger_head"]["seq"],
                        m["files"].as_array().map_or(0, Vec::len)
                    )
                });
                Ok(())
            }
            Err(e) => Err(cx.fail(&invalid(&e.to_string()))),
        };
    }
    if crate::client::request(
        &cx.home.socket(),
        "GET",
        "/api/health",
        None,
        false,
        Duration::from_millis(500),
    )
    .is_ok()
    {
        return Err(cx.fail(&json!({"error": {"code": "CONFLICT",
            "message": "a CORTEX service is running on this record folder",
            "hint": "Restore into an empty folder: cortex restore <file> --home <new folder>"}})));
    }
    let source = cortex_core::keys::KeySource::from_env();
    match cortex_core::backup::restore(
        file,
        pass.as_bytes(),
        cx.home.root(),
        &source,
        &cortex_core::clock::SystemClock,
    ) {
        Ok(r) => {
            let v = serde_json::to_value(&r).unwrap_or(Value::Null);
            cx.out(&v, |v| {
                format!(
                    "Restored into {}: {} files, verify {}, sealed as #{} (restored_from_backup of head #{}).",
                    v["home"].as_str().unwrap_or(""),
                    v["files"],
                    v["verify"].as_str().unwrap_or(""),
                    v["restored_seq"],
                    v["backup_head_seq"]
                )
            });
            Ok(())
        }
        Err(e) => {
            let code = if e.to_string().contains("already holds a record") {
                "CONFLICT"
            } else {
                "INVALID_ARGUMENT"
            };
            Err(cx.fail(&json!({"error": {"code": code, "message": e.to_string()}})))
        }
    }
}

/// One line of the doctor's checklist.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Check {
    /// Short id.
    pub id: &'static str,
    /// `ok` | `warn` | `fail` | `skip`.
    pub state: &'static str,
    /// What was found, in plain words.
    pub text: String,
    /// What `--fix` did, if anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<String>,
}

fn c(id: &'static str, state: &'static str, text: impl Into<String>) -> Check {
    Check {
        id,
        state,
        text: text.into(),
        fixed: None,
    }
}

fn free_bytes(p: &Path) -> Option<u64> {
    // Windows has no `df` (D-104)
    #[cfg(windows)]
    {
        cortex_sys::win::disk_free(p)
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("/bin/df")
            .arg("-k")
            .arg(p)
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout);
        let line = s.lines().nth(1)?;
        line.split_whitespace()
            .nth(3)?
            .parse::<u64>()
            .ok()
            .map(|k| k * 1024)
    }
}

#[cfg(target_os = "macos")]
fn keychain_has(account: &str) -> Option<bool> {
    security_framework_get(account).ok()
}

#[cfg(target_os = "macos")]
fn security_framework_get(account: &str) -> Result<bool, ()> {
    // `security find-generic-password` answers 0 when the item exists, 44 when not; it never
    // prints the secret without -w, and it never creates one
    let st = std::process::Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            cortex_core::keys::KEYCHAIN_SERVICE,
            "-a",
            account,
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| ())?;
    match st.code() {
        Some(0) => Ok(true),
        Some(44) => Ok(false),
        _ => Err(()),
    }
}

/// Windows (D-104): the master key's generic credential in Credential Manager.
#[cfg(windows)]
fn keychain_has(account: &str) -> Option<bool> {
    cortex_sys::win::cred_read(&format!(
        "{}:{account}",
        cortex_core::keys::KEYCHAIN_SERVICE
    ))
    .ok()
    .map(|v| v.is_some())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn keychain_has(_account: &str) -> Option<bool> {
    None
}

/// What the doctor calls this computer, the login service and the key store (D-104).
const HERE: &str = if cfg!(windows) { "this PC" } else { "this Mac" };
const LOGIN: &str = if cfg!(windows) { "login" } else { "launchd" };
const KEYSTORE: &str = if cfg!(windows) {
    "Credential Manager"
} else {
    "keychain"
};

/// All checks (07 §4.3 `cortex doctor`, §8.9 "bei jedem Start läuft still doctor").
#[allow(
    clippy::too_many_lines,
    reason = "one block per check, in the order of 07 §4.3"
)]
pub fn checks(cx: &Ctx, fix: bool) -> Vec<Check> {
    let home = &cx.home;
    let root = home.root();
    let mut out = Vec::new();
    // the record folder
    if root.is_dir() {
        let mode = cortex_sys::rights::mode(root).unwrap_or(0);
        let mut k = c(
            "folder",
            if mode & 0o077 == 0 { "ok" } else { "fail" },
            format!("record folder {} (mode {mode:o})", root.display()),
        );
        if mode & 0o077 != 0 && fix && cortex_sys::rights::private_dir(root).is_ok() {
            k.state = "ok";
            k.text = format!("record folder {} (mode 700)", root.display());
            k.fixed = Some("set to 700".into());
        }
        out.push(k);
    } else {
        out.push(c(
            "folder",
            "fail",
            format!("no record folder at {}", root.display()),
        ));
    }
    // the service
    let health = crate::client::request(
        &home.socket(),
        "GET",
        "/api/status",
        None,
        false,
        Duration::from_secs(3),
    );
    let running = match &health {
        Ok(r) if r.status == 200 || r.status == 423 => {
            let v = r.json();
            let ver = r.header("x-cortex-version").unwrap_or("?").to_string();
            let same = ver == cortex_core::VERSION;
            out.push(c(
                "service",
                if same { "ok" } else { "warn" },
                if r.status == 423 {
                    format!("service runs (version {ver}), the record is locked")
                } else {
                    format!(
                        "service runs (version {ver}){}",
                        v.get("state")
                            .and_then(Value::as_str)
                            .map(|s| format!(", {s}"))
                            .unwrap_or_default()
                    )
                },
            ));
            if !same {
                out.push(c(
                    "version",
                    "warn",
                    format!(
                        "this command is {}, the service {ver}: run `cortex service restart`",
                        cortex_core::VERSION
                    ),
                ));
            }
            true
        }
        Ok(r) => {
            out.push(c(
                "service",
                "fail",
                format!("service answers {}", r.status),
            ));
            false
        }
        Err(_) => {
            out.push(c(
                "service",
                "fail",
                "the service is not running (start it: cortex service start)",
            ));
            false
        }
    };
    // the socket's rights (Windows: the pipe's access list is set when it is made, D-104)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let sock = home.socket();
        if let Ok(m) = std::fs::metadata(&sock) {
            let mode = m.permissions().mode() & 0o777;
            out.push(c(
                "socket",
                if mode & 0o077 == 0 { "ok" } else { "fail" },
                format!("socket mode {mode:o}"),
            ));
        }
    }
    // the port and the token
    let port = std::fs::read_to_string(home.api_port())
        .ok()
        .and_then(|p| p.trim().parse::<u16>().ok());
    match port {
        Some(p) => {
            let listening = std::net::TcpStream::connect_timeout(
                &std::net::SocketAddr::from(([127, 0, 0, 1], p)),
                Duration::from_millis(500),
            )
            .is_ok();
            let fallback = p != 7788;
            out.push(c(
                "port",
                if !listening && running {
                    "fail"
                } else if !listening || fallback {
                    "warn"
                } else {
                    "ok"
                },
                format!(
                    "API on 127.0.0.1:{p}{}{}",
                    if listening { "" } else { " (not listening)" },
                    if fallback && listening {
                        " — not the standard port 7788: agent configs point at this one"
                    } else {
                        ""
                    }
                ),
            ));
        }
        None => out.push(c(
            "port",
            if running { "warn" } else { "skip" },
            "no api.port file yet",
        )),
    }
    {
        let t = home.api_token();
        // spec 23 §3 rule 5: no token on the disk; the service deletes an old file at start
        match std::fs::metadata(&t) {
            Ok(_) => {
                let mode = cortex_sys::rights::mode(&t).unwrap_or(0);
                out.push(c(
                    "token",
                    if running { "fail" } else { "warn" },
                    format!(
                        "api.token lies on the disk (mode {mode:o}); a running service deletes it"
                    ),
                ));
            }
            Err(_) => out.push(c("token", "ok", "app token only in memory")),
        }
    }
    // the stable path of the command (07 §1.1); Windows has none: the installed program is it
    #[cfg(windows)]
    out.push(match std::env::current_exe() {
        Ok(e) => c("program", "ok", format!("cortex.exe at {}", e.display())),
        Err(e) => c(
            "program",
            "fail",
            format!("the program's own path is not known: {e}"),
        ),
    });
    #[cfg(unix)]
    {
        let link = root.join("bin/cortex");
        let exe = std::env::current_exe().and_then(std::fs::canonicalize).ok();
        match std::fs::read_link(&link) {
            Ok(target) if target.exists() => out.push(c(
                "symlink",
                "ok",
                format!("bin/cortex → {}", target.display()),
            )),
            other => {
                let mut k = c(
                    "symlink",
                    "fail",
                    match other {
                        Ok(t) => format!(
                            "bin/cortex points to {}, which is gone (the app was moved?)",
                            t.display()
                        ),
                        Err(_) => {
                            "bin/cortex is missing: hooks and agent configs cannot start cortex"
                                .into()
                        }
                    },
                );
                if fix {
                    if let Some(e) = &exe {
                        let _ = std::fs::create_dir_all(root.join("bin"));
                        let _ = std::fs::remove_file(&link);
                        if std::os::unix::fs::symlink(e, &link).is_ok() {
                            k.state = "ok";
                            k.text = format!("bin/cortex → {}", e.display());
                            k.fixed = Some("link made again".into());
                        }
                    }
                }
                out.push(k);
            }
        }
    }
    // launchd
    let st = crate::service::status();
    let own_record = std::env::var_os("CORTEX_HOME").is_none()
        && cortex_core::paths::Home::resolve(None).is_ok_and(|d| d.root() == root);
    if own_record || std::env::var_os("CORTEX_SERVICE_LABEL").is_some() {
        out.push(c(
            LOGIN,
            if st["registered"] == true { "ok" } else { "warn" },
            if st["registered"] == true {
                format!("{} registered (pid {})", st["label"].as_str().unwrap_or(""), st["pid"])
            } else {
                format!("{} not registered: the service does not start at login (cortex service install)", st["label"].as_str().unwrap_or(""))
            },
        ));
    } else {
        out.push(c(
            LOGIN,
            "skip",
            format!("a record other than your own: {LOGIN} serves only your own record"),
        ));
    }
    // Claude Code hooks (only read)
    let bin = crate::hooks_install::default_bin(home);
    match crate::hooks_install::resolve_settings(None, None, "user", Path::new("/")) {
        Ok(p) if p.exists() => match crate::hooks_install::read(&p) {
            Ok((_, v)) => {
                let states = crate::hooks_install::status(&v, &bin);
                let bad: Vec<String> = states
                    .iter()
                    .filter(|(_, s)| {
                        !matches!(
                            s,
                            crate::hooks_install::EventState::Installed
                                | crate::hooks_install::EventState::Missing
                        )
                    })
                    .map(|(e, s)| format!("{e} {}", s.word()))
                    .collect();
                let installed = states
                    .iter()
                    .filter(|(_, s)| matches!(s, crate::hooks_install::EventState::Installed))
                    .count();
                out.push(c(
                    "hooks",
                    if bad.is_empty() { "ok" } else { "warn" },
                    if bad.is_empty() {
                        format!("Claude Code hooks: {installed} installed")
                    } else {
                        format!(
                            "Claude Code hooks need care: {} (cortex hooks install --fix)",
                            bad.join(", ")
                        )
                    },
                ));
            }
            Err(_) => out.push(c(
                "hooks",
                "warn",
                format!("{} could not be read", p.display()),
            )),
        },
        Ok(_) => out.push(c(
            "hooks",
            "skip",
            format!("Claude Code not set up on {HERE} (no settings.json)"),
        )),
        Err(_) => out.push(c("hooks", "skip", "no home folder")),
    }
    // agents (from the service, when it runs)
    if running {
        if let Ok(r) = crate::client::request(
            &home.socket(),
            "GET",
            "/api/agents",
            None,
            false,
            Duration::from_secs(3),
        ) {
            if r.status == 200 {
                let v = r.json();
                let n = v["agents"]
                    .as_array()
                    .or_else(|| v["clients"].as_array())
                    .map_or(0, Vec::len);
                out.push(c(
                    "agents",
                    "ok",
                    format!("{n} AI agents known to the service"),
                ));
            }
        }
    }
    // the Mac
    out.push(match cortex_core::paths::filevault_on() {
        // Windows: BitLocker is not asked (D-104)
        None if cfg!(windows) => c("disk-encryption", "skip", "BitLocker is not asked on Windows"),
        Some(true) => c("filevault", "ok", "FileVault is on"),
        Some(false) => c("filevault", "warn", "FileVault is off: a stolen Mac's disk can be read (System Settings → Privacy & Security → FileVault)"),
        None => c("filevault", "skip", "FileVault state unknown"),
    });
    // a record in a folder macOS guards per app (TCC) makes the background service wait for a
    // permission nobody sees: found by the app smoke test
    let guarded = std::env::var_os("HOME").is_some_and(|h| {
        let h = PathBuf::from(h);
        ["Documents", "Desktop", "Downloads"]
            .iter()
            .any(|d| root.starts_with(h.join(d)))
    });
    if guarded {
        out.push(c(
            "privacy",
            "fail",
            "the record lies in Documents, Desktop or Downloads: macOS asks each program before it may read there, and the background service cannot answer that question",
        ));
    }
    out.push(if cortex_core::paths::in_cloud_folder(root) {
        c("cloud", "fail", "the record lies in a synced cloud folder: two Macs writing it would break the database")
    } else {
        c("cloud", "ok", "not in a cloud folder")
    });
    let marker = root.join(".metadata_never_index");
    if cfg!(windows) {
        out.push(c(
            "index",
            "skip",
            "Windows Search leaves AppData out unless it is added by hand",
        ));
    } else if marker.exists() {
        out.push(c("spotlight", "ok", "Spotlight does not index the record"));
    } else {
        let mut k = c(
            "spotlight",
            "warn",
            "Spotlight marker .metadata_never_index is missing",
        );
        if fix && root.is_dir() && std::fs::write(&marker, b"").is_ok() {
            k.state = "ok";
            k.text = "Spotlight does not index the record".into();
            k.fixed = Some("marker written".into());
        }
        out.push(k);
    }
    match cortex_core::keys::KeySource::from_env() {
        cortex_core::keys::KeySource::File => out.push(c(
            "keychain",
            if root.join("dev.key").exists() {
                "warn"
            } else {
                "fail"
            },
            format!("development key file in use (CORTEX_KEY_SOURCE=file), not the {KEYSTORE}"),
        )),
        cortex_core::keys::KeySource::Keychain => {
            let strict = cortex_core::lock::is_strict(root);
            out.push(match keychain_has(&root.to_string_lossy()) {
                Some(true) => c("keychain", "ok", format!("master key is in the {KEYSTORE}")),
                Some(false) if strict => c(
                    "keychain",
                    "ok",
                    "strict mode: the master key is only unwrapped by an unlock",
                ),
                Some(false) if home.db().exists() => c(
                    "keychain",
                    "fail",
                    format!("the record exists but its master key is not in the {KEYSTORE}"),
                ),
                Some(false) => c("keychain", "skip", "no record yet"),
                None => c(
                    "keychain",
                    "skip",
                    format!("the {KEYSTORE} could not be asked"),
                ),
            });
        }
    }
    match free_bytes(root) {
        Some(b) if b < 1024 * 1024 * 1024 => out.push(c(
            "disk",
            "fail",
            format!("only {} free on the record's disk", mb(b)),
        )),
        Some(b) if b < 5 * 1024 * 1024 * 1024 => out.push(c(
            "disk",
            "warn",
            format!("{} free on the record's disk", mb(b)),
        )),
        Some(b) => out.push(c("disk", "ok", format!("{} free", mb(b)))),
        None => out.push(c("disk", "skip", "free space unknown")),
    }
    out.push(c(
        "clock",
        "skip",
        format!("clock drift is not checked: that needs a time server on the internet, and doctor asks nothing outside {HERE}"),
    ));
    // logs and crash reports
    let logs = crate::logs::dir_for(home);
    let crashes = crate::logs::unseen_crashes(&logs);
    out.push(if crashes.is_empty() {
        c(
            "crashes",
            "ok",
            format!("no new crash reports in {}", logs.display()),
        )
    } else {
        c(
            "crashes",
            "warn",
            format!(
                "{} crash report(s) in {}: newest {}",
                crashes.len(),
                logs.display(),
                crashes[0]["file"].as_str().unwrap_or("")
            ),
        )
    });
    if fix {
        crate::logs::prune(
            &logs,
            jiff::Timestamp::now().as_millisecond(),
            crate::logs::RETENTION_DAYS,
            crate::logs::MAX_BYTES,
        );
    }
    out
}

/// `cortex doctor [--fix]`. Exit 0 without a failed check, 7 with one (07 §4.2 "Prüfung rot").
pub fn doctor(cx: &Ctx, fix: bool) -> Result<(), u8> {
    let list = checks(cx, fix);
    // the memory part of 20 §3.7, when the service runs
    let memory = crate::client::request(
        &cx.home.socket(),
        "GET",
        "/api/memory",
        None,
        false,
        Duration::from_secs(3),
    )
    .ok()
    .filter(|r| r.status == 200)
    .map(|r| r.json());
    let failed = list.iter().filter(|k| k.state == "fail").count();
    let warned = list.iter().filter(|k| k.state == "warn").count();
    let v = json!({"checks": list, "failed": failed, "warnings": warned, "memory": memory});
    cx.out(&v, |v| {
        let mut s = String::new();
        for k in v["checks"].as_array().into_iter().flatten() {
            let mark = match k["state"].as_str() {
                Some("ok") => "OK  ",
                Some("warn") => "WARN",
                Some("fail") => "FAIL",
                _ => "SKIP",
            };
            s.push_str(&format!(
                "{mark}  {:<10} {}",
                k["id"].as_str().unwrap_or(""),
                k["text"].as_str().unwrap_or("")
            ));
            if let Some(f) = k["fixed"].as_str() {
                s.push_str(&format!("  [fixed: {f}]"));
            }
            s.push('\n');
        }
        if let Some(m) = v.get("memory").filter(|m| !m.is_null()) {
            s.push('\n');
            s.push_str(&crate::mem::doctor_text(m));
            s.push('\n');
        }
        s.push_str(&format!("\n{failed} failed · {warned} warnings"));
        s
    });
    if failed > 0 {
        Err(7)
    } else {
        Ok(())
    }
}
