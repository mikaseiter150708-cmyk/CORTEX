//! The service at login for development builds and the CLI without the app (07 §1.6
//! "Phase-1-Weg"). Mac: a launchd agent — a plist in `~/Library/LaunchAgents`, `ProgramArguments` =
//! the stable symlink `<home>/bin/cortex`, `KeepAlive = {SuccessfulExit: false}`, `launchctl
//! bootstrap gui/<uid>`. Windows (D-104): a value under the user's Run key
//! (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) that starts `cortex.exe --home <record>
//! daemon` at sign-in, written and removed with `reg.exe`; no restart on a crash (Windows' Run key
//! has no `KeepAlive`), the app and the hooks start the service again when they find it gone.

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::process::Command;

/// Label (`CORTEX_SERVICE_LABEL` overrides it for development and tests).
#[must_use]
pub fn label() -> String {
    std::env::var("CORTEX_SERVICE_LABEL").unwrap_or_else(|_| "app.cortex.daemon".into())
}

#[cfg(unix)]
fn uid() -> u32 {
    std::env::var_os("HOME")
        .and_then(|h| std::fs::metadata(h).ok())
        .map_or(501, |m| m.uid())
}

#[cfg(unix)]
fn plist_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join("Library/LaunchAgents")
            .join(format!("{}.plist", label()))
    })
}

#[cfg(unix)]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(unix)]
/// The plist text.
#[must_use]
pub fn plist(program: &Path, env: &[(String, String)]) -> String {
    let mut vars = String::from("    <key>CORTEX_LAUNCHED_BY</key><string>launchd</string>\n");
    for (k, v) in env {
        vars.push_str(&format!(
            "    <key>{}</key><string>{}</string>\n",
            xml_escape(k),
            xml_escape(v)
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>ProgramArguments</key><array><string>{prog}</string><string>daemon</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key><integer>10</integer>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityBackgroundIO</key><true/>
  <key>Nice</key><integer>5</integer>
  <key>EnvironmentVariables</key>
  <dict>
{vars}  </dict>
</dict>
</plist>
"#,
        label = xml_escape(&label()),
        prog = xml_escape(&program.to_string_lossy())
    )
}

#[cfg(unix)]
fn launchctl(args: &[&str]) -> (bool, String) {
    match Command::new("/bin/launchctl").args(args).output() {
        Ok(o) => (
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
        ),
        Err(e) => (false, e.to_string()),
    }
}

/// Install and start. The stable symlink `<home>/bin/cortex` points at this executable.
#[cfg(unix)]
pub fn install(home: &cortex_core::paths::Home) -> Result<String, String> {
    // the real file: run through `<record>/bin/cortex` itself, `current_exe` is that link, and a
    // link to itself would be the result
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| e.to_string())?;
    let bin = home.root().join("bin");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let link = bin.join("cortex");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&exe, &link).map_err(|e| e.to_string())?;
    let mut env = vec![(
        "CORTEX_HOME".to_string(),
        home.root().to_string_lossy().into_owned(),
    )];
    // the allocator's space-saving mode from the first start on (20 §3.2), without the restart
    // in place that `cortex daemon` does when the switch is missing
    env.push((crate::mem::ALLOCATOR_SWITCH.to_string(), "1".to_string()));
    for k in [
        "CORTEX_KEY_SOURCE",
        "CORTEX_CLAUDE_ROOT",
        "CORTEX_DISCOVERY_HOME",
        "CORTEX_API_PORT",
        "CORTEX_DEMO_CORPUS",
        "CORTEX_DEV",
    ] {
        if let Ok(v) = std::env::var(k) {
            env.push((k.to_string(), v));
        }
    }
    let p = plist_path().ok_or("HOME is not set")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, plist(&link, &env)).map_err(|e| e.to_string())?;
    let domain = format!("gui/{}", uid());
    let _ = launchctl(&["bootout", &format!("{domain}/{}", label())]);
    let (ok, out) = launchctl(&["bootstrap", &domain, &p.to_string_lossy()]);
    if !ok {
        return Err(format!("launchctl bootstrap failed: {}", out.trim()));
    }
    Ok(format!("installed {} ({})", label(), p.display()))
}

/// Stop and remove; the record stays.
#[cfg(unix)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same shape as the other service actions"
)]
pub fn uninstall() -> Result<String, String> {
    let _ = launchctl(&["bootout", &format!("gui/{}/{}", uid(), label())]);
    if let Some(p) = plist_path() {
        let _ = std::fs::remove_file(p);
    }
    Ok(format!(
        "removed {}; your record stays where it is",
        label()
    ))
}

/// `start` (kickstart), `restart` (kickstart -k), `stop` (SIGTERM).
#[cfg(unix)]
pub fn control(action: &str) -> Result<String, String> {
    let target = format!("gui/{}/{}", uid(), label());
    let (ok, out) = match action {
        "start" => launchctl(&["kickstart", &target]),
        "restart" => launchctl(&["kickstart", "-k", &target]),
        "stop" => launchctl(&["kill", "SIGTERM", &target]),
        _ => return Err(format!("unknown action {action}")),
    };
    if ok {
        Ok(format!("{action}: {}", label()))
    } else {
        Err(out.trim().to_string())
    }
}

/// `launchctl print` summary: registered?, pid.
#[cfg(unix)]
#[must_use]
pub fn status() -> serde_json::Value {
    let (ok, out) = launchctl(&["print", &format!("gui/{}/{}", uid(), label())]);
    let pid = out
        .lines()
        .find_map(|l| l.trim().strip_prefix("pid = "))
        .and_then(|p| p.trim().parse::<u32>().ok());
    serde_json::json!({"label": label(), "registered": ok, "pid": pid, "plist": plist_path()})
}

/// Start the login service in the background (the hooks and the CLI, when they find it gone).
#[cfg(unix)]
pub fn kickstart() {
    let target = format!("gui/{}/{}", uid(), label());
    let _ = Command::new("/bin/launchctl")
        .args(["kickstart", &target])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// The Run key of the signed-in user.
#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// The command line the Run key holds: this program, the record, `daemon`.
#[cfg(windows)]
#[must_use]
pub fn run_command(program: &Path, home: &Path) -> String {
    format!(
        "\"{}\" --home \"{}\" daemon",
        program.display(),
        home.display()
    )
}

#[cfg(windows)]
fn reg(args: &[&str]) -> (bool, String) {
    match Command::new("reg.exe").args(args).output() {
        Ok(o) => (
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
        ),
        Err(e) => (false, e.to_string()),
    }
}

/// Start `cortex.exe --home <record> daemon` detached from this console.
#[cfg(windows)]
fn spawn_detached(program: &Path, home: Option<&Path>) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt as _;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: no console, not ended with ours
    const FLAGS: u32 = 0x0000_0008 | 0x0000_0200;
    let mut c = Command::new(program);
    if let Some(h) = home {
        c.arg("--home").arg(h);
    }
    c.arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(FLAGS)
        .spawn()
        .map(|_| ())
}

/// The record the Run key names, if any.
#[cfg(windows)]
fn registered() -> Option<String> {
    let (ok, out) = reg(&["query", RUN_KEY, "/v", &label()]);
    if !ok {
        return None;
    }
    out.lines()
        .find(|l| l.trim_start().starts_with(&label()))
        .and_then(|l| l.split("REG_SZ").nth(1))
        .map(|v| v.trim().to_string())
}

/// Install and start: the Run key value, then the service now.
#[cfg(windows)]
pub fn install(home: &cortex_core::paths::Home) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cmd = run_command(&exe, home.root());
    let (ok, out) = reg(&[
        "add",
        RUN_KEY,
        "/v",
        &label(),
        "/t",
        "REG_SZ",
        "/d",
        &cmd,
        "/f",
    ]);
    if !ok {
        return Err(format!("reg add failed: {}", out.trim()));
    }
    spawn_detached(&exe, Some(home.root())).map_err(|e| e.to_string())?;
    Ok(format!("installed {} ({RUN_KEY})", label()))
}

/// Remove the Run key value; the record stays (a running service keeps running until sign-out).
#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same shape as the other service actions"
)]
pub fn uninstall() -> Result<String, String> {
    let _ = reg(&["delete", RUN_KEY, "/v", &label(), "/f"]);
    Ok(format!(
        "removed {}; your record stays where it is",
        label()
    ))
}

/// `start` (the command of the Run key, now), `stop` / `restart` (through the CLI: `cortex quit`
/// asks the service itself).
#[cfg(windows)]
pub fn control(action: &str) -> Result<String, String> {
    match action {
        "start" => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let home = std::env::var_os("CORTEX_HOME").map(std::path::PathBuf::from);
            spawn_detached(&exe, home.as_deref()).map_err(|e| e.to_string())?;
            Ok(format!("start: {}", label()))
        }
        "stop" | "restart" => Err(format!(
            "{action} is done through the app on Windows (Quit CORTEX in the tray menu)"
        )),
        _ => Err(format!("unknown action {action}")),
    }
}

/// Whether the Run key holds the service, and its command.
#[cfg(windows)]
#[must_use]
pub fn status() -> serde_json::Value {
    let cmd = registered();
    serde_json::json!({"label": label(), "registered": cmd.is_some(), "pid": null, "command": cmd, "run_key": RUN_KEY})
}

/// Start the service in the background (the hooks and the CLI, when they find it gone).
#[cfg(windows)]
pub fn kickstart() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = spawn_detached(&exe, None);
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_run_key_command_quotes_program_and_record() {
        let c = super::run_command(
            std::path::Path::new(r"C:\Program Files\CORTEX\cortex.exe"),
            std::path::Path::new(r"C:\Users\A B\AppData\Roaming\CORTEX"),
        );
        assert_eq!(
            c,
            r#""C:\Program Files\CORTEX\cortex.exe" --home "C:\Users\A B\AppData\Roaming\CORTEX" daemon"#
        );
    }
}
