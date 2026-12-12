//! The updater (07 §8.7, D-102): `tauri-plugin-updater`, asked only while the owner's switch
//! `updates.check` is on (default off; a row of "What can leave this Mac").
//!
//! - **Configured or not.** A build carries the updater only when its configuration names a
//!   public key and an update address (`tauri.release.conf.json`, filled in by the owner). The
//!   ad-hoc build of `scripts/bundle.sh` has neither, so the plugin is not even registered there:
//!   07 §8.7 "Solange nicht notarisiert … ist der Updater aus".
//! - **When.** At the start and every 6 hours, and only if the switch is on at that moment (read
//!   from the service each time). Nothing else is ever sent: the request is the version question.
//! - **What.** Ask → download in the background → check the signature against the public key of
//!   this build. Only a download whose signature matches is kept; a mismatch is refused and nothing
//!   is installed. A kept update is announced to the window (`cortex:update-ready`), installed by
//!   `update_restart` (which checks the signature once more) and the app starts again.
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager as _};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt as _};

/// Time between two checks (07 §8.7).
pub const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// The settings key of the switch (`crates/cortex/src/ship_api.rs`).
pub const SWITCH: &str = "updates.check";

/// What one check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The server knows no newer version.
    UpToDate,
    /// A newer version was downloaded and its signature matches this build's key.
    Ready { version: String },
    /// A newer version was announced, but its download does not carry a valid signature of this
    /// build's key: thrown away, nothing installed.
    Refused { version: String, why: String },
    /// No answer, or an unreadable one.
    Failed(String),
}

/// Whether this build's configuration carries a usable updater: a public key and at least one
/// address, none of them the owner placeholders of `tauri.release.conf.json`.
pub fn configured(updater: Option<&serde_json::Value>) -> bool {
    let Some(u) = updater else {
        return false;
    };
    let key = u
        .get("pubkey")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let ends: Vec<&str> = u
        .get("endpoints")
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    !key.trim().is_empty()
        && !key.contains("OWNER")
        && !ends.is_empty()
        && ends.iter().all(|e| !e.contains("OWNER"))
}

/// A signature problem (as opposed to the network or the server's answer).
const fn is_signature(e: &Error) -> bool {
    matches!(
        e,
        Error::Minisign(_)
            | Error::Base64(_)
            | Error::SignatureUtf8(_)
            | Error::SignedVersionMismatch { .. }
            | Error::MissingSignedVersion
    )
}

/// One check: ask the server, download a newer version, check its signature. Only a download that
/// passed the check reaches `keep`; nothing here installs anything.
pub async fn check_once(updater: &Updater, keep: impl FnOnce(Update, Vec<u8>)) -> Outcome {
    let update = match updater.check().await {
        Ok(None) => return Outcome::UpToDate,
        Ok(Some(u)) => u,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    let version = update.version.clone();
    // `download` checks the signature against the configured public key before it returns
    match update.download(|_, _| {}, || {}).await {
        Ok(bytes) => {
            keep(update, bytes);
            Outcome::Ready { version }
        }
        Err(e) if is_signature(&e) => Outcome::Refused {
            version,
            why: e.to_string(),
        },
        Err(e) => Outcome::Failed(e.to_string()),
    }
}

/// The update that waits for "Restart".
#[derive(Default)]
pub struct Pending(Mutex<Option<(Update, Vec<u8>)>>);

/// Whether the owner's switch is on, asked from the service now. No answer counts as off.
fn switch_on() -> bool {
    use crate::lock::Service as _;
    let Some(home) = crate::shell::record_home() else {
        return false;
    };
    crate::lock::Socket::new(&home)
        .call(
            "GET",
            &format!("/api/settings/{SWITCH}"),
            &serde_json::Value::Null,
        )
        .is_some_and(|(code, v)| code == 200 && v["value"] == serde_json::Value::Bool(true))
}

/// The script that tells the page an update is ready (the page shows "Update x.y.z ready ·
/// Restart"). The version comes from the server: only digits, letters, dots and dashes pass.
fn ready_script(version: &str) -> String {
    let clean: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .take(32)
        .collect();
    format!("window.dispatchEvent(new CustomEvent('cortex:update-ready',{{detail:{{version:'{clean}'}}}}))")
}

/// The builder with the updater plugin, when this build's configuration carries one.
pub fn with_plugin(
    builder: tauri::Builder<tauri::Wry>,
    context: &tauri::Context<tauri::Wry>,
) -> tauri::Builder<tauri::Wry> {
    if configured(context.config().plugins.0.get("updater")) {
        builder.plugin(tauri_plugin_updater::Builder::new().build())
    } else {
        builder
    }
}

/// At the start and every 6 hours: check, if the switch is on. Runs on its own thread for the
/// life of the app; does nothing in a build without updater configuration.
pub fn watch(app: &AppHandle) {
    if !configured(app.config().plugins.0.get("updater")) {
        return;
    }
    app.manage(Pending::default());
    let app = app.clone();
    std::thread::spawn(move || loop {
        if switch_on() {
            run_one(&app);
        }
        std::thread::sleep(EVERY);
    });
}

fn run_one(app: &AppHandle) {
    let Ok(updater) = app.updater() else {
        return;
    };
    let keep_app = app.clone();
    let outcome = tauri::async_runtime::block_on(check_once(&updater, move |u, bytes| {
        if let Some(p) = keep_app.try_state::<Pending>() {
            if let Ok(mut slot) = p.0.lock() {
                *slot = Some((u, bytes));
            }
        }
    }));
    let word = match &outcome {
        Outcome::UpToDate => "up_to_date",
        Outcome::Ready { .. } => "ready",
        Outcome::Refused { .. } => "refused",
        Outcome::Failed(_) => "failed",
    };
    app.state::<crate::shell::Shell>()
        .mark("update", Some(&serde_json::json!({ "outcome": word })));
    if let Outcome::Ready { version } = outcome {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.eval(ready_script(&version));
        }
    }
}

/// Before an update is installed (07 §8.7): the service copies its database to
/// `backups/pre-update-<version>.db`, ends its jobs cleanly and stops, so that nothing is written
/// to the ledger while the files are replaced; launchd starts the new service. `Err` when the
/// service did not confirm the copy: then nothing is installed.
pub fn stop_service_for_update(service: &dyn crate::lock::Service) -> Result<String, String> {
    match service.call(
        "POST",
        "/api/service/restart?after_update=1",
        &serde_json::Value::Null,
    ) {
        Some((200, v)) => v["pre_update_copy"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "the service made no copy of the database".to_string()),
        Some((code, v)) => Err(format!(
            "the service did not stop for the update ({code}): {}",
            v["error"]["message"].as_str().unwrap_or("no reason")
        )),
        None => Err("the service did not answer".to_string()),
    }
}

/// "Restart" of the update line: the service copies the database and stops, then the kept update
/// is installed (its signature is checked once more) and the app starts again. Without a kept
/// update, or when the service did not make its copy, nothing is installed.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // the shape Tauri hands arguments to a command
pub fn update_restart(app: AppHandle) -> Result<(), String> {
    let pending = app.try_state::<Pending>().ok_or("no update")?;
    let taken = pending.0.lock().map_err(|_| "busy")?.take();
    let (update, bytes) = taken.ok_or("no update")?;
    let home = crate::shell::record_home().ok_or("no record")?;
    if let Err(e) = stop_service_for_update(&crate::lock::Socket::new(&home)) {
        // keep the update for the next try
        if let Ok(mut slot) = pending.0.lock() {
            *slot = Some((update, bytes));
        }
        return Err(e);
    }
    update.install(&bytes).map_err(|e| e.to_string())?;
    app.restart();
}

#[cfg(test)]
mod tests {
    //! 07 §8.7 with a local fake update server (127.0.0.1, port chosen by the system) and the test
    //! material in `tests/fixtures/updater/`: 64 random bytes as the "archive", its signature by a
    //! throw-away test key, the public half of that key (`right.pub`) and of another one
    //! (`wrong.pub`). The private halves were deleted after signing.
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn fixture(name: &str) -> Vec<u8> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/updater")
            .join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// Serves `/latest.json` (version 9.9.9 for both Mac architectures and Windows x64) and
    /// `/CORTEX.app.tar.gz`;
    /// returns the base address and the log of requested paths.
    fn fake_server() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let archive = fixture("CORTEX.app.tar.gz");
        let sig = String::from_utf8(fixture("CORTEX.app.tar.gz.sig")).unwrap();
        let manifest = serde_json::json!({
            "version": "9.9.9",
            "notes": "test",
            "pub_date": "2026-12-12T00:00:00Z",
            "platforms": {
                "darwin-aarch64": {"signature": sig.trim(), "url": format!("{base}/CORTEX.app.tar.gz")},
                "darwin-x86_64": {"signature": sig.trim(), "url": format!("{base}/CORTEX.app.tar.gz")},
                // the same signed test archive under the Windows key: the updater's check, download
                // and signature test are what is tested here, not the installer format
                "windows-x86_64": {"signature": sig.trim(), "url": format!("{base}/CORTEX.app.tar.gz")},
            }
        })
        .to_string()
        .into_bytes();
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut first = String::new();
                let mut r = BufReader::new(s.try_clone().unwrap());
                r.read_line(&mut first).unwrap_or(0);
                loop {
                    let mut l = String::new();
                    if r.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                seen.lock().unwrap().push(path.clone());
                let (ctype, body): (&str, &[u8]) = match path.as_str() {
                    "/latest.json" => ("application/json", &manifest),
                    "/CORTEX.app.tar.gz" => ("application/octet-stream", &archive),
                    _ => ("text/plain", b"not found"),
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(body);
            }
        });
        (base, log)
    }

    /// A mock app with the updater plugin configured like a release (key + address), plus a fake
    /// installed app folder the updater would replace.
    fn updater_with(
        pubkey_file: &str,
        base: &str,
    ) -> (Updater, PathBuf, tauri::App<tauri::test::MockRuntime>) {
        let key = String::from_utf8(fixture(pubkey_file)).unwrap();
        let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
        ctx.config_mut().plugins.0.insert(
            "updater".into(),
            serde_json::json!({
                "pubkey": key.trim(),
                "endpoints": [format!("{base}/latest.json")],
                // the release configuration uses https; the local fake server cannot
                "dangerousInsecureTransportProtocol": true
            }),
        );
        assert!(configured(ctx.config().plugins.0.get("updater")));
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(ctx)
            .unwrap();
        let dir = std::env::temp_dir().join(format!("cx-upd-{}-{pubkey_file}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let exe = dir.join("CORTEX.app/Contents/MacOS/cortex-app");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"the installed version 0.1.0").unwrap();
        let updater = app
            .handle()
            .updater_builder()
            .executable_path(&exe)
            .build()
            .unwrap();
        (updater, dir, app)
    }

    fn tree(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    /// Update found → downloaded → signature check fails with a wrong key → nothing installed.
    #[test]
    fn wrong_key_update_is_found_downloaded_refused_and_not_installed() {
        let (base, log) = fake_server();
        let (updater, dir, _app) = updater_with("wrong.pub", &base);
        let before = tree(&dir);
        let mut kept = false;
        let outcome = tauri::async_runtime::block_on(check_once(&updater, |_, _| kept = true));
        println!("server saw: {:?}", log.lock().unwrap());
        println!("outcome: {outcome:?}");
        let asked = log.lock().unwrap().clone();
        assert_eq!(
            asked,
            vec!["/latest.json".to_string(), "/CORTEX.app.tar.gz".to_string()],
            "update found, then downloaded"
        );
        match &outcome {
            Outcome::Refused { version, why } => {
                assert_eq!(version, "9.9.9");
                assert!(why.contains("key"), "{why}");
            }
            other => panic!("expected a refused signature, got {other:?}"),
        }
        assert!(!kept, "a refused download is never kept for installing");
        assert_eq!(
            tree(&dir),
            before,
            "nothing installed: the app folder is unchanged"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same archive with the key that signed it passes the check (the control: the refusal
    /// above is the key, not the server). Still nothing is installed by a check.
    #[test]
    fn right_key_update_is_kept_but_not_installed_by_the_check() {
        let (base, _log) = fake_server();
        let (updater, dir, _app) = updater_with("right.pub", &base);
        let before = tree(&dir);
        let mut kept = None;
        let outcome = tauri::async_runtime::block_on(check_once(&updater, |u, bytes| {
            kept = Some((u.version, bytes.len()));
        }));
        println!("outcome: {outcome:?}");
        assert_eq!(
            outcome,
            Outcome::Ready {
                version: "9.9.9".into()
            }
        );
        assert_eq!(kept, Some(("9.9.9".to_string(), 64)));
        assert_eq!(tree(&dir), before, "a check alone installs nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn placeholders_and_missing_parts_mean_no_updater() {
        let m = |v: serde_json::Value| v.get("updater").cloned();
        assert!(!configured(m(serde_json::json!({})).as_ref()));
        let release = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tauri.release.conf.json"),
        )
        .unwrap();
        let release: serde_json::Value = serde_json::from_str(&release).unwrap();
        assert!(
            !configured(release["plugins"].get("updater")),
            "the shipped release configuration still has the owner's placeholders"
        );
        assert!(!configured(
            m(serde_json::json!({"updater": {"pubkey": "abc", "endpoints": []}})).as_ref()
        ));
        assert!(!configured(
            m(serde_json::json!({"updater": {"pubkey": "", "endpoints": ["https://x/latest.json"]}}))
                .as_ref()
        ));
        assert!(configured(
            m(serde_json::json!({"updater": {"pubkey": "abc", "endpoints": ["https://x/latest.json"]}}))
                .as_ref()
        ));
    }

    #[test]
    fn ready_line_script_keeps_only_a_version() {
        assert_eq!(
            ready_script("1.2.0"),
            "window.dispatchEvent(new CustomEvent('cortex:update-ready',{detail:{version:'1.2.0'}}))"
        );
        assert!(ready_script("1.0');alert(1);('").contains("version:'1.0alert1'"));
    }

    /// 07 §8.7: the app asks the service to copy its database and stop before an update is
    /// installed; without a confirmed copy it installs nothing.
    #[test]
    fn the_service_copies_its_database_before_an_install() {
        struct Fake(Mutex<Vec<String>>, Option<(u16, serde_json::Value)>);
        impl crate::lock::Service for Fake {
            fn call(
                &self,
                method: &str,
                path: &str,
                _body: &serde_json::Value,
            ) -> Option<(u16, serde_json::Value)> {
                self.0.lock().unwrap().push(format!("{method} {path}"));
                self.1.clone()
            }
        }
        let ok = Fake(
            Mutex::new(Vec::new()),
            Some((
                200,
                serde_json::json!({"restarting": true, "pre_update_copy": "/r/backups/pre-update-0.1.0.db"}),
            )),
        );
        assert_eq!(
            stop_service_for_update(&ok).as_deref(),
            Ok("/r/backups/pre-update-0.1.0.db")
        );
        assert_eq!(
            *ok.0.lock().unwrap(),
            vec!["POST /api/service/restart?after_update=1".to_string()]
        );
        let refused = Fake(
            Mutex::new(Vec::new()),
            Some((
                423,
                serde_json::json!({"error": {"message": "cortex is locked"}}),
            )),
        );
        assert!(stop_service_for_update(&refused)
            .unwrap_err()
            .contains("cortex is locked"));
        let silent = Fake(Mutex::new(Vec::new()), None);
        assert!(stop_service_for_update(&silent).is_err());
        let no_copy = Fake(
            Mutex::new(Vec::new()),
            Some((
                200,
                serde_json::json!({"restarting": true, "pre_update_copy": null}),
            )),
        );
        assert!(stop_service_for_update(&no_copy).is_err());
    }
}
