//! launchd agent for development builds and the CLI without the app (07 §1.6 "Phase-1-Weg"):
//! a plist in `~/Library/LaunchAgents`, `ProgramArguments` = the stable symlink `<home>/bin/cortex`,
//! `KeepAlive = {SuccessfulExit: false}`, `launchctl bootstrap gui/<uid>`.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Label (`CORTEX_SERVICE_LABEL` overrides it for development and tests).
#[must_use]
pub fn label() -> String {
    std::env::var("CORTEX_SERVICE_LABEL").unwrap_or_else(|_| "app.cortex.daemon".into())
}

fn uid() -> u32 {
    std::env::var_os("HOME")
        .and_then(|h| std::fs::metadata(h).ok())
        .map_or(501, |m| m.uid())
}

fn plist_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join("Library/LaunchAgents")
            .join(format!("{}.plist", label()))
    })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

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
#[must_use]
pub fn status() -> serde_json::Value {
    let (ok, out) = launchctl(&["print", &format!("gui/{}/{}", uid(), label())]);
    let pid = out
        .lines()
        .find_map(|l| l.trim().strip_prefix("pid = "))
        .and_then(|p| p.trim().parse::<u32>().ok());
    serde_json::json!({"label": label(), "registered": ok, "pid": pid, "plist": plist_path()})
}
