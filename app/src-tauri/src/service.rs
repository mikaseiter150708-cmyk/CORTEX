//! The service from the bundled app (07 §1.1, §1.5, §8.9 "bei jedem Start läuft still doctor"):
//! at every start the stable path `<record>/bin/cortex` points at the sidecar in this bundle (it
//! is made again when the app was moved), and when no service answers on the socket the app
//! registers it with launchd (`cortex service install`, the plist way of 07 §1.6 until the
//! `SMAppService` bridge exists) and, if that fails, starts `cortex daemon` itself. A development
//! build (`cargo run`, `tauri dev`) has no sidecar next to it and leaves everything as it is.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The `cortex` sidecar next to the app's own binary (`CORTEX.app/Contents/MacOS/cortex`).
#[cfg(not(windows))]
fn sidecar() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?.join("cortex");
    (bin.is_file() && exe.parent()?.ends_with("Contents/MacOS")).then_some(bin)
}

/// Windows (D-104): `cortex.exe` next to the installed app (the NSIS installer puts the sidecars
/// there); a development build under `target\` has none that counts.
#[cfg(windows)]
fn sidecar() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let bin = dir.join("cortex.exe");
    let dev = dir.components().any(|c| c.as_os_str() == "target");
    (bin.is_file() && !dev).then_some(bin)
}

/// Windows has no stable link (D-104): the installed `cortex.exe` stays where the installer put
/// it. Only the record folder is made (this user only).
#[cfg(windows)]
pub fn ensure_link(home: &Path, _bin: &Path) -> std::io::Result<bool> {
    if !home.exists() {
        std::fs::create_dir_all(home)?;
        cortex_sys::rights::private_dir(home)?;
    }
    Ok(false)
}

/// Make `<home>/bin/cortex` a link to `bin` (create the folders with mode 700). Returns whether
/// the link had to be made or changed.
#[cfg(not(windows))]
pub fn ensure_link(home: &Path, bin: &Path) -> std::io::Result<bool> {
    if !home.exists() {
        std::fs::create_dir_all(home)?;
        cortex_sys::rights::private_dir(home)?;
    }
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir)?;
    let link = dir.join("cortex");
    if std::fs::read_link(&link).is_ok_and(|t| t == bin) {
        return Ok(false);
    }
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(bin, &link)?;
    Ok(true)
}

fn answers(home: &Path) -> bool {
    cortex_sys::link::connect(&home.join("run").join("cortexd.sock")).is_ok()
}

fn wait_for(home: &Path, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if answers(home) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Link and start; called once per app start, off the main thread. The result is a word for the
/// measurement marks (`linked`, `running`, `installed`, `started`, `failed`, `development`).
pub fn ensure(home: &Path) -> &'static str {
    let Some(bin) = sidecar() else {
        return "development";
    };
    if ensure_link(home, &bin).is_err() {
        return "failed";
    }
    if answers(home) {
        return "running";
    }
    // the sidecar itself, not the link: it links `bin/cortex` to its own real path
    let installed = std::process::Command::new(&bin)
        .args(["service", "install"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    // a first start under launchd creates and migrates the database: 8 s were measured from a
    // fresh folder (scripts/app_smoke.sh). The page waits for the service meanwhile.
    if installed && wait_for(home, Duration::from_secs(30)) {
        return "installed";
    }
    // launchd said no: the service runs as a child of nobody until the next login
    let mut cmd = std::process::Command::new(&bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: no console window, not ended with the app
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    let spawned = cmd
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok();
    if spawned && wait_for(home, Duration::from_secs(10)) {
        "started"
    } else {
        "failed"
    }
}

/// The log folder in the Finder (the crash notice of 07 §8.10): `<CORTEX_HOME>/logs` for a
/// development or test record, `~/Library/Logs/CORTEX` otherwise; on Windows in Explorer,
/// `%APPDATA%\CORTEX\logs`.
#[tauri::command]
pub fn open_log_folder() {
    #[cfg(not(windows))]
    let dir = std::env::var_os("CORTEX_HOME")
        .map(|h| PathBuf::from(h).join("logs"))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Logs/CORTEX")));
    #[cfg(windows)]
    let dir = std::env::var_os("CORTEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("CORTEX")))
        .map(|h| h.join("logs"));
    if let Some(d) = dir {
        let _ = std::fs::create_dir_all(&d);
        #[cfg(windows)]
        let _ = std::process::Command::new("explorer.exe").arg(&d).status();
        #[cfg(not(windows))]
        let _ = std::process::Command::new("/usr/bin/open").arg(&d).status();
    }
}

/// Runs one `AppleScript` line that asks macOS for the administrator password (tests give a fake).
pub trait Admin {
    /// `Ok` when the script ran; `Err` with macOS's message (cancelled, wrong password, …).
    fn run(&self, script: &str) -> Result<(), String>;
}

/// `osascript -e …`: macOS shows its own password sheet.
pub struct Osascript;

impl Admin for Osascript {
    fn run(&self, script: &str) -> Result<(), String> {
        let out = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", script])
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
}

/// An `AppleScript` string literal.
fn quoted(p: &Path) -> String {
    let s = p.to_string_lossy();
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The script that links `link` to `target` with administrator privileges (07 §1.1).
pub fn admin_script(target: &Path, link: &Path) -> String {
    let dir = link.parent().unwrap_or_else(|| Path::new("/usr/local/bin"));
    format!(
        "do shell script \"/bin/mkdir -p \" & quoted form of {} & \" && /bin/ln -sfn \" & quoted form of {} & \" \" & quoted form of {} with administrator privileges",
        quoted(dir),
        quoted(target),
        quoted(link)
    )
}

/// The Set-Up step "The cortex command" (07 §1.1, §8.9 e): `/usr/local/bin/cortex` → the stable
/// `<record>/bin/cortex`, asking for the administrator password. `{ok, path}`, or `{ok: false,
/// code}`; the page then falls back to `~/.local/bin` through the service. A development or test
/// record (`CORTEX_HOME`) never touches `/usr/local/bin`.
pub fn link_command(admin: &dyn Admin, home: Option<&Path>, link: &Path) -> serde_json::Value {
    use serde_json::json;
    if std::env::var_os("CORTEX_HOME").is_some() {
        return json!({"ok": false, "code": "DEVELOPMENT"});
    }
    let Some(home) = home else {
        return json!({"ok": false, "code": "NO_RECORD"});
    };
    let target = home.join("bin").join("cortex");
    if std::fs::read_link(link).is_ok_and(|t| t == target) {
        return json!({"ok": true, "path": link, "changed": false});
    }
    match admin.run(&admin_script(&target, link)) {
        Ok(()) => json!({"ok": true, "path": link, "changed": true}),
        Err(e) => json!({"ok": false, "code": "CANCELLED", "message": e}),
    }
}

/// Tauri command of the Set-Up screen.
#[tauri::command]
pub fn setup_link_command() -> serde_json::Value {
    link_command(
        &Osascript,
        crate::shell::record_home().as_deref(),
        Path::new("/usr/local/bin/cortex"),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    struct Fake(std::sync::Mutex<Vec<String>>, Result<(), String>);
    impl Admin for Fake {
        fn run(&self, script: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(script.to_string());
            self.1.clone()
        }
    }

    #[test]
    fn the_admin_link_quotes_its_paths_and_falls_back_when_cancelled() {
        let s = admin_script(
            Path::new("/Users/x/Library/Application Support/CORTEX/bin/cortex"),
            Path::new("/usr/local/bin/cortex"),
        );
        assert!(s.starts_with("do shell script "), "{s}");
        assert!(s.ends_with(" with administrator privileges"));
        assert!(
            s.contains("quoted form of \"/Users/x/Library/Application Support/CORTEX/bin/cortex\"")
        );
        let odd = admin_script(
            Path::new("/a\"b/cortex"),
            Path::new("/usr/local/bin/cortex"),
        );
        assert!(odd.contains(r#"quoted form of "/a\"b/cortex""#), "{odd}");
        // a development run (CORTEX_HOME set) never asks; the fake stands for osascript
        let home = Path::new("/nonexistent-home");
        let link = Path::new("/nonexistent-dir/cortex");
        let ok = Fake(std::sync::Mutex::new(Vec::new()), Ok(()));
        let no = Fake(
            std::sync::Mutex::new(Vec::new()),
            Err("User canceled.".into()),
        );
        if std::env::var_os("CORTEX_HOME").is_none() {
            assert_eq!(link_command(&ok, Some(home), link)["ok"], true);
            assert_eq!(ok.0.lock().unwrap().len(), 1);
            let r = link_command(&no, Some(home), link);
            assert_eq!(
                (r["ok"].as_bool(), r["code"].as_str()),
                (Some(false), Some("CANCELLED"))
            );
            assert_eq!(link_command(&ok, None, link)["code"], "NO_RECORD");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_link_follows_the_app() {
        let d = std::env::temp_dir().join(format!("cortex-app-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let home = d.join("home");
        let a = d.join("A.app/Contents/MacOS/cortex");
        let b = d.join("B.app/Contents/MacOS/cortex");
        assert!(ensure_link(&home, &a).unwrap());
        assert!(!ensure_link(&home, &a).unwrap());
        assert_eq!(std::fs::read_link(home.join("bin/cortex")).unwrap(), a);
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&home).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        // the app was moved: the link is made again
        assert!(ensure_link(&home, &b).unwrap());
        assert_eq!(std::fs::read_link(home.join("bin/cortex")).unwrap(), b);
        let _ = std::fs::remove_dir_all(&d);
    }
}
