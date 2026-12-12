//! Installing the Claude Code hooks (07 §3.8): the CORTEX block merged into a Claude Code settings
//! file whose path is a parameter, without touching anything else in it.
//!
//! * Own entries are the hook commands that contain [`MARKER`] (`…bin/cortex" hook <event>`);
//!   every other hook, matcher group and key of the file stays as it is.
//! * Before a write the file is copied to `<record>/backups/config/claude-code/<time>.bak`
//!   (kept 30 days); the new text is written to a temporary file and renamed over the old one with
//!   the old file's permissions; it is read back and parsed, and the copy is put back if that fails.
//! * `uninstall` removes only own entries, and the groups, arrays and the `hooks` object that became
//!   empty because of that removal.
//! * `"disableAllHooks": true` is reported as a warning and never changed.

use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Every hook of 07 §3: (name on the command line, Claude Code event, matcher, outer timeout in s).
pub const EVENTS: [(&str, &str, Option<&str>, u64); 5] = [
    (
        "session-start",
        "SessionStart",
        Some("startup|resume|clear|compact"),
        5,
    ),
    ("prompt", "UserPromptSubmit", None, 3),
    (
        "pre-tool",
        "PreToolUse",
        Some("Bash|Write|Edit|MultiEdit|NotebookEdit"),
        2,
    ),
    ("stop", "Stop", None, 2),
    ("session-end", "SessionEnd", None, 5),
];

/// The events installed when none are named: `pre-tool` is optional and off by default (07 §3.5).
pub const DEFAULT_EVENTS: [&str; 4] = ["session-start", "prompt", "stop", "session-end"];

/// What marks a hook command as ours (07 §3.8: `command` contains `/CORTEX/bin/cortex" hook `; the
/// shorter form also finds the entries of a record folder elsewhere, e.g. a test home).
pub const MARKER: &str = "bin/cortex\" hook ";
/// The same on Windows, where the hooks run the installed program itself (D-104):
/// `"…\cortex.exe" hook <event>`.
pub const WIN_MARKER: &str = "cortex.exe\" hook ";

/// Backups older than this are removed when a new one is taken (07 §3.8: kept 30 days).
pub const BACKUP_DAYS: i64 = 30;

/// An installer error: a code of 07 §0.2 and an English message.
#[derive(Debug, Clone)]
pub struct InstallError {
    /// `INVALID_ARGUMENT`, `CONFLICT`, `INTERNAL`.
    pub code: &'static str,
    /// What went wrong (paths, never content).
    pub message: String,
}

impl InstallError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

type Res<T> = Result<T, InstallError>;

/// The CLI name of an event from any spelling (`session-start`, `session_start`, `SessionStart`).
#[must_use]
pub fn normalize(event: &str) -> Option<&'static str> {
    let e = event.trim().to_ascii_lowercase().replace('_', "-");
    EVENTS
        .iter()
        .find(|(cli, claude, _, _)| *cli == e || claude.to_ascii_lowercase() == e.replace('-', ""))
        .map(|(cli, _, _, _)| *cli)
        .or(match e.as_str() {
            "userpromptsubmit" | "user-prompt-submit" => Some("prompt"),
            "pretooluse" | "pre-tool-use" => Some("pre-tool"),
            _ => None,
        })
}

/// Parse `--events a,b,c` (any spelling); unknown names are an error.
pub fn parse_events(list: &str) -> Res<Vec<&'static str>> {
    let mut out = Vec::new();
    for e in list.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let n = normalize(e).ok_or_else(|| {
            InstallError::new(
                "INVALID_ARGUMENT",
                format!(
                    "unknown hook event `{e}` (use session-start, prompt, pre-tool, stop, session-end)"
                ),
            )
        })?;
        if !out.contains(&n) {
            out.push(n);
        }
    }
    if out.is_empty() {
        return Err(InstallError::new("INVALID_ARGUMENT", "no hook event named"));
    }
    Ok(out)
}

/// The command line Claude Code runs: the binary written out in quotes (spaces in "Application
/// Support"), no reliance on shell expansion of `$HOME`.
#[must_use]
pub fn command(bin: &Path, event: &str) -> String {
    format!("\"{}\" hook {event}", bin.display())
}

/// Is this hook command one of ours?
#[must_use]
pub fn is_ours(cmd: &str) -> bool {
    cmd.contains(MARKER) || cmd.contains(WIN_MARKER)
}

/// The matcher group CORTEX adds for one event.
#[must_use]
pub fn group(bin: &Path, event: &str) -> Value {
    let Some((cli, _, matcher, timeout)) = EVENTS.iter().find(|(c, ..)| *c == event) else {
        return Value::Null;
    };
    let hook = json!({"type": "command", "command": command(bin, cli), "timeout": timeout});
    match matcher {
        Some(m) => json!({"matcher": m, "hooks": [hook]}),
        None => json!({"hooks": [hook]}),
    }
}

/// The whole block of 07 §3.8 for the given events (for the app's preview and the docs).
#[must_use]
pub fn block(bin: &Path, events: &[&str]) -> Value {
    let mut hooks = Map::new();
    for (cli, claude, _, _) in EVENTS {
        if events.contains(&cli) {
            hooks.insert(claude.to_string(), json!([group(bin, cli)]));
        }
    }
    json!({ "hooks": hooks })
}

fn own_command(h: &Value) -> Option<&str> {
    h.get("command")
        .and_then(Value::as_str)
        .filter(|c| is_ours(c))
}

fn has_own(g: &Value) -> bool {
    g.get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hs| hs.iter().any(|h| own_command(h).is_some()))
}

/// The settings with CORTEX's hooks set to exactly `events` (others of ours removed), everything
/// else unchanged and in its place. A group that already equals the expected one stays where it is,
/// so a second install changes nothing.
pub fn merge(settings: &Value, bin: &Path, events: &[&str]) -> Res<Value> {
    let mut root = match settings {
        Value::Object(m) => m.clone(),
        Value::Null => Map::new(),
        _ => {
            return Err(InstallError::new(
                "INVALID_ARGUMENT",
                "the settings file is not a JSON object",
            ))
        }
    };
    match root.get("hooks") {
        None | Some(Value::Null) => {
            root.insert("hooks".into(), Value::Object(Map::new()));
        }
        Some(Value::Object(_)) => {}
        Some(_) => {
            return Err(InstallError::new(
                "INVALID_ARGUMENT",
                "`hooks` in the settings file is not an object",
            ))
        }
    }
    let had_hooks = settings.get("hooks").is_some_and(Value::is_object);
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else {
        return Err(InstallError::new("INTERNAL", "hooks object"));
    };
    for (cli, claude, _, _) in EVENTS {
        let want = events.contains(&cli);
        let expected = group(bin, cli);
        let groups = match hooks.get(claude) {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(_) => {
                return Err(InstallError::new(
                    "INVALID_ARGUMENT",
                    format!("`hooks.{claude}` in the settings file is not an array"),
                ))
            }
        };
        let existed = hooks.contains_key(claude);
        let own: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| has_own(g))
            .map(|(i, _)| i)
            .collect();
        if want && own.len() == 1 && groups[own[0]] == expected {
            continue; // already as it should be
        }
        if !want && own.is_empty() {
            continue; // nothing of ours, nothing to do
        }
        let mut next = strip_own(groups);
        if want {
            next.push(expected);
        }
        if next.is_empty() {
            if existed && own.is_empty() {
                continue;
            }
            hooks.shift_remove(claude); // emptied by removing ours
        } else {
            hooks.insert(claude.to_string(), Value::Array(next));
        }
    }
    if hooks.is_empty() && !had_hooks {
        root.shift_remove("hooks");
    }
    Ok(Value::Object(root))
}

/// Remove own hook entries from matcher groups; a group emptied by that goes too.
fn strip_own(groups: Vec<Value>) -> Vec<Value> {
    groups
        .into_iter()
        .filter_map(|mut g| {
            let Some(hs) = g.get_mut("hooks").and_then(Value::as_array_mut) else {
                return Some(g);
            };
            let before = hs.len();
            hs.retain(|h| own_command(h).is_none());
            if hs.is_empty() && before > 0 {
                None
            } else {
                Some(g)
            }
        })
        .collect()
}

/// The settings without any CORTEX hook (every event, also ones CORTEX does not install today).
/// Groups, arrays and the `hooks` object emptied by the removal go; ones that were empty stay.
pub fn unmerge(settings: &Value) -> Res<Value> {
    let mut root = match settings {
        Value::Object(m) => m.clone(),
        Value::Null => return Ok(Value::Null),
        _ => {
            return Err(InstallError::new(
                "INVALID_ARGUMENT",
                "the settings file is not a JSON object",
            ))
        }
    };
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else {
        return Ok(Value::Object(root));
    };
    let events: Vec<String> = hooks
        .iter()
        .filter(|(_, v)| v.as_array().is_some_and(|gs| gs.iter().any(has_own)))
        .map(|(k, _)| k.clone())
        .collect();
    if events.is_empty() {
        return Ok(Value::Object(root));
    }
    for e in events {
        let groups = hooks
            .get(&e)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let kept = strip_own(groups);
        if kept.is_empty() {
            hooks.shift_remove(&e);
        } else {
            hooks.insert(e, Value::Array(kept));
        }
    }
    if hooks.is_empty() {
        root.shift_remove("hooks");
    }
    Ok(Value::Object(root))
}

/// The state of one event in a settings file (07 §3.8 `hooks status`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventState {
    /// Exactly the expected group.
    Installed,
    /// No own entry (for `pre-tool`: off, which is the default).
    Missing,
    /// An own entry that runs another binary path (the app moved, an older install).
    Outdated,
    /// An own entry with the right command whose other fields someone changed.
    Changed,
    /// More than one own entry for the event.
    Duplicate,
}

impl EventState {
    /// Word for text and JSON.
    #[must_use]
    pub fn word(&self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Missing => "missing",
            Self::Outdated => "outdated",
            Self::Changed => "changed",
            Self::Duplicate => "duplicate",
        }
    }
}

/// Compare the installed hooks with the expected ones.
#[must_use]
pub fn status(settings: &Value, bin: &Path) -> Vec<(&'static str, EventState)> {
    EVENTS
        .iter()
        .map(|(cli, claude, _, _)| {
            let groups = settings
                .pointer(&format!("/hooks/{claude}"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let own: Vec<&Value> = groups
                .iter()
                .filter(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|hs| hs.iter().any(|h| own_command(h).is_some()))
                })
                .collect();
            let expected = group(bin, cli);
            let st = match own.as_slice() {
                [] => EventState::Missing,
                [g] if **g == expected => EventState::Installed,
                [g] => {
                    let cmd = g
                        .get("hooks")
                        .and_then(Value::as_array)
                        .and_then(|hs| hs.iter().find_map(own_command))
                        .unwrap_or("");
                    if cmd == command(bin, cli) {
                        EventState::Changed
                    } else {
                        EventState::Outdated
                    }
                }
                _ => EventState::Duplicate,
            };
            (*cli, st)
        })
        .collect()
}

/// The events a repair installs: the default set, plus `pre-tool` when it is there now.
#[must_use]
pub fn events_to_fix(states: &[(&'static str, EventState)]) -> Vec<&'static str> {
    let mut ev: Vec<&'static str> = DEFAULT_EVENTS.to_vec();
    if states
        .iter()
        .any(|(e, s)| *e == "pre-tool" && *s != EventState::Missing)
    {
        ev.insert(2, "pre-tool");
    }
    ev
}

/// The settings file as text (`""` when it does not exist) and as a value (`Null` when missing or
/// empty). A file that is not JSON is an error: it is never overwritten.
pub fn read(path: &Path) -> Res<(String, Value)> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((String::new(), Value::Null))
        }
        Err(e) => {
            return Err(InstallError::new(
                "INTERNAL",
                format!("cannot read {}: {e}", path.display()),
            ))
        }
    };
    if text.trim().is_empty() {
        return Ok((text, Value::Null));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| {
        InstallError::new(
            "INVALID_ARGUMENT",
            format!(
                "{} is not valid JSON (line {}); nothing was changed",
                path.display(),
                e.line()
            ),
        )
    })?;
    Ok((text, v))
}

/// The text CORTEX writes: two-space JSON as Claude Code writes it, with a final newline.
#[must_use]
pub fn render(v: &Value) -> String {
    if v.is_null() {
        return String::new();
    }
    let mut s = serde_json::to_string_pretty(v).unwrap_or_default();
    s.push('\n');
    s
}

/// A unified line diff (`---`/`+++`, hunks with two lines of context). Empty when equal.
#[must_use]
pub fn diff(before: &str, after: &str, label: &str) -> String {
    if before == after {
        return String::new();
    }
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    // longest common subsequence table (settings files are small; a very large one shows whole)
    let ops: Vec<(char, &str)> = if a.len().saturating_mul(b.len()) > 4_000_000 {
        a.iter()
            .map(|l| ('-', *l))
            .chain(b.iter().map(|l| ('+', *l)))
            .collect()
    } else {
        let (n, m) = (a.len(), b.len());
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * (m + 1) + j] = if a[i] == b[j] {
                    t[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        let mut ops = Vec::new();
        while i < n && j < m {
            if a[i] == b[j] {
                ops.push((' ', a[i]));
                i += 1;
                j += 1;
            } else if t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1] {
                ops.push(('-', a[i]));
                i += 1;
            } else {
                ops.push(('+', b[j]));
                j += 1;
            }
        }
        ops.extend(a[i..].iter().map(|l| ('-', *l)));
        ops.extend(b[j..].iter().map(|l| ('+', *l)));
        ops
    };
    let mut out = format!("--- {label}\n+++ {label} (CORTEX)\n");
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, (c, _))| *c != ' ')
        .map(|(i, _)| i)
        .collect();
    let mut shown = vec![false; ops.len()];
    for &k in &changed {
        for s in shown
            .iter_mut()
            .take((k + 3).min(ops.len()))
            .skip(k.saturating_sub(2))
        {
            *s = true;
        }
    }
    let mut last: Option<usize> = None;
    for (k, (c, l)) in ops.iter().enumerate() {
        if !shown[k] {
            continue;
        }
        if last.is_some_and(|p| p + 1 != k) {
            out.push_str("@@\n");
        }
        let _ = writeln!(out, "{c}{l}");
        last = Some(k);
    }
    out
}

/// Where the settings file is (07 §3.8): `--settings` wins, then `--config-dir`, then the scope:
/// `project` = `<git root of cwd>/.claude/settings.json`, `user` = `$CLAUDE_CONFIG_DIR/settings.json`
/// or `~/.claude/settings.json`.
pub fn resolve_settings(
    settings: Option<&Path>,
    config_dir: Option<&Path>,
    scope: &str,
    cwd: &Path,
) -> Res<PathBuf> {
    if let Some(p) = settings {
        return Ok(p.to_path_buf());
    }
    if let Some(d) = config_dir {
        return Ok(d.join("settings.json"));
    }
    match scope {
        "project" => Ok(crate::hooks_api::git_root(cwd)
            .unwrap_or_else(|| cwd.to_path_buf())
            .join(".claude/settings.json")),
        "user" => {
            if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
                return Ok(PathBuf::from(d).join("settings.json"));
            }
            // Windows: %USERPROFILE%\.claude (D-104)
            let home = cortex_sys::user_home()
                .ok_or_else(|| InstallError::new("INTERNAL", "HOME is not set"))?;
            Ok(home.join(".claude").join("settings.json"))
        }
        _ => Err(InstallError::new(
            "INVALID_ARGUMENT",
            "--scope is user or project",
        )),
    }
}

/// The binary the hooks run: the stable path `<record>/bin/cortex` (07 §1.1), written out.
#[must_use]
pub fn default_bin(home: &cortex_core::paths::Home) -> PathBuf {
    #[cfg(windows)]
    {
        // Windows has no stable link (D-104): the installer keeps `cortex.exe` in one place, and
        // the hooks run that program
        let _ = home;
        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cortex.exe"))
    }
    #[cfg(not(windows))]
    {
        home.root().join("bin").join("cortex")
    }
}

/// The backup folder of Claude Code settings under a record (07 §1.2).
#[must_use]
pub fn backup_dir(home: &cortex_core::paths::Home) -> PathBuf {
    home.root().join("backups/config/claude-code")
}

/// What one write did.
#[derive(Debug, Clone, Default)]
pub struct Applied {
    /// The settings file.
    pub path: PathBuf,
    /// The copy of the old file (none when there was no file).
    pub backup: Option<PathBuf>,
    /// Did the file change?
    pub changed: bool,
    /// The diff that was applied.
    pub diff: String,
    /// sha256 of the CORTEX part that is now in the file (`config_installs.block_hash`).
    pub block_hash: [u8; 32],
}

/// The CORTEX part of a settings value, in a stable form (for its hash).
#[must_use]
pub fn own_part(settings: &Value) -> Value {
    let mut out = Map::new();
    if let Some(Value::Object(hooks)) = settings.get("hooks") {
        for (event, groups) in hooks {
            let own: Vec<Value> = groups
                .as_array()
                .into_iter()
                .flatten()
                .filter(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|hs| hs.iter().any(|h| own_command(h).is_some()))
                })
                .cloned()
                .collect();
            if !own.is_empty() {
                out.insert(event.clone(), Value::Array(own));
            }
        }
    }
    Value::Object(out)
}

fn sha256(v: &Value) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(v.to_string().as_bytes()).into()
}

fn stamp(now_ms: i64) -> String {
    jiff::Timestamp::from_millisecond(now_ms).map_or_else(
        |_| now_ms.to_string(),
        |t| {
            format!(
                "{}{:03}Z",
                t.strftime("%Y%m%dT%H%M%S"),
                now_ms.rem_euclid(1000)
            )
        },
    )
}

/// Copy the current file into the backup folder (mode 600) and remove backups older than 30 days.
fn take_backup(path: &Path, dir: &Path, now_ms: i64) -> Res<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).map_err(|e| {
        InstallError::new("INTERNAL", format!("cannot create {}: {e}", dir.display()))
    })?;
    let _ = cortex_sys::rights::private_dir(dir);
    let mut target = dir.join(format!("{}.bak", stamp(now_ms)));
    let mut n = 1;
    while target.exists() {
        target = dir.join(format!("{}-{n}.bak", stamp(now_ms)));
        n += 1;
    }
    std::fs::copy(path, &target)
        .map_err(|e| InstallError::new("INTERNAL", format!("backup failed: {e}")))?;
    let _ = cortex_sys::rights::private_file(&target);
    let limit = std::time::Duration::from_secs(u64::try_from(BACKUP_DAYS).unwrap_or(30) * 86_400);
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|age| age > limit);
            if old && e.path().extension().is_some_and(|x| x == "bak") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(Some(target))
}

/// Write atomically: temporary file next to it, the old file's permissions, rename.
fn write_atomic(path: &Path, text: &str) -> Res<()> {
    use std::io::Write as _;
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| {
        InstallError::new("INTERNAL", format!("cannot create {}: {e}", dir.display()))
    })?;
    let mode = cortex_sys::rights::mode(path).unwrap_or(0o600);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings.json".into());
    let tmp = dir.join(format!(".{name}.cortex-{}.tmp", std::process::id()));
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        cortex_sys::rights::set_mode(&tmp, mode)?;
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(InstallError::new(
            "INTERNAL",
            format!("cannot write {}: {e}", path.display()),
        ));
    }
    Ok(())
}

/// Compute the new settings for an action without writing (`install` with events, `uninstall`).
pub fn plan(path: &Path, bin: &Path, events: Option<&[&str]>) -> Res<(String, Value, Value)> {
    let (text, value) = read(path)?;
    let next = match events {
        Some(ev) => merge(&value, bin, ev)?,
        None => unmerge(&value)?,
    };
    Ok((text, value, next))
}

/// Apply a planned change: backup, atomic write, read back; on a failed read-back the backup is put
/// back (or the new file removed) and the error returned.
pub fn apply(
    path: &Path,
    before_text: &str,
    before: &Value,
    next: &Value,
    backups: &Path,
    now_ms: i64,
) -> Res<Applied> {
    let after_text = render(next);
    let label = path.display().to_string();
    let block_hash = sha256(&own_part(next));
    if next == before {
        return Ok(Applied {
            path: path.to_path_buf(),
            block_hash,
            ..Applied::default()
        });
    }
    let d = diff(before_text, &after_text, &label);
    let backup = take_backup(path, backups, now_ms)?;
    write_atomic(path, &after_text)?;
    let ok = read(path).is_ok_and(|(_, v)| &v == next || (v.is_null() && next.is_null()));
    if !ok {
        match &backup {
            Some(b) => {
                let _ = std::fs::copy(b, path);
            }
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
        return Err(InstallError::new(
            "INTERNAL",
            format!(
                "{} did not read back as written; the old file was put back",
                path.display()
            ),
        ));
    }
    Ok(Applied {
        path: path.to_path_buf(),
        backup,
        changed: true,
        diff: d,
        block_hash,
    })
}

/// Warnings about a settings value (`disableAllHooks`).
#[must_use]
pub fn warnings(settings: &Value) -> Vec<String> {
    let mut w = Vec::new();
    if settings.get("disableAllHooks").and_then(Value::as_bool) == Some(true) {
        w.push(
            "This settings file has \"disableAllHooks\": true, so Claude Code runs no hooks. CORTEX does not change that; turn it off yourself to use the hooks."
                .to_string(),
        );
    }
    w
}

/// The note shown after a change (07 §3.8).
pub const RESTART_NOTE: &str = "Restart Claude Code or review the change in /hooks.";

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
mod tests {
    use super::*;

    fn bin() -> PathBuf {
        PathBuf::from("/Users/x/Library/Application Support/CORTEX/bin/cortex")
    }

    fn foreign() -> Value {
        json!({
            "model": "opus",
            "permissions": {"allow": ["Bash(ls:*)"]},
            "hooks": {
                "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "/usr/local/bin/guard.sh", "timeout": 10}]}],
                "Stop": [{"hooks": [{"type": "command", "command": "say done"}]}],
                "Notification": [{"hooks": [{"type": "command", "command": "notify.sh"}]}]
            },
            "statusLine": {"type": "command", "command": "line.sh"}
        })
    }

    #[test]
    fn the_block_is_the_one_of_the_spec() {
        let b = block(&bin(), &EVENTS.map(|e| e.0));
        assert_eq!(
            b["hooks"]["SessionStart"][0]["matcher"],
            "startup|resume|clear|compact"
        );
        assert_eq!(
            b["hooks"]["SessionStart"][0]["hooks"][0]["command"],
            "\"/Users/x/Library/Application Support/CORTEX/bin/cortex\" hook session-start"
        );
        assert_eq!(b["hooks"]["SessionStart"][0]["hooks"][0]["timeout"], 5);
        assert_eq!(b["hooks"]["UserPromptSubmit"][0]["hooks"][0]["timeout"], 3);
        assert!(b["hooks"]["UserPromptSubmit"][0].get("matcher").is_none());
        assert_eq!(
            b["hooks"]["PreToolUse"][0]["matcher"],
            "Bash|Write|Edit|MultiEdit|NotebookEdit"
        );
        assert_eq!(b["hooks"]["Stop"][0]["hooks"][0]["timeout"], 2);
        assert_eq!(b["hooks"]["SessionEnd"][0]["hooks"][0]["timeout"], 5);
        // the spec's own marker finds every command
        for (cli, claude, ..) in EVENTS {
            let c = b["hooks"][claude][0]["hooks"][0]["command"]
                .as_str()
                .unwrap();
            assert!(c.contains("/CORTEX/bin/cortex\" hook "), "{cli}");
        }
    }

    #[test]
    fn install_keeps_foreign_hooks_and_appends_its_own() {
        let s = foreign();
        let m = merge(&s, &bin(), &DEFAULT_EVENTS).unwrap();
        assert_eq!(m["model"], "opus");
        assert_eq!(m["statusLine"], s["statusLine"]);
        assert_eq!(m["hooks"]["Notification"], s["hooks"]["Notification"]);
        // foreign Stop group first, ours appended
        assert_eq!(m["hooks"]["Stop"][0], s["hooks"]["Stop"][0]);
        assert!(is_ours(
            m["hooks"]["Stop"][1]["hooks"][0]["command"]
                .as_str()
                .unwrap()
        ));
        // Windows writes the installed program itself (D-104): ours too, a stranger's not
        assert!(is_ours(
            r#""C:\Users\a\AppData\Local\CORTEX\cortex.exe" hook stop"#
        ));
        assert!(!is_ours(r#""C:\tools\other.exe" hook stop"#));
        // pre-tool not asked for: the foreign PreToolUse stays alone
        assert_eq!(m["hooks"]["PreToolUse"], s["hooks"]["PreToolUse"]);
        // key order of the file is kept
        let keys: Vec<&String> = m.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["model", "permissions", "hooks", "statusLine"]);
        // a second install changes nothing
        assert_eq!(merge(&m, &bin(), &DEFAULT_EVENTS).unwrap(), m);
        // and uninstall gives back exactly the original
        assert_eq!(unmerge(&m).unwrap(), s);
    }

    #[test]
    fn install_into_an_empty_file_and_uninstall_leaves_an_empty_object() {
        let m = merge(&Value::Null, &bin(), &DEFAULT_EVENTS).unwrap();
        assert_eq!(m["hooks"].as_object().unwrap().len(), 4);
        assert_eq!(unmerge(&m).unwrap(), json!({}));
        // an existing empty hooks object stays when nothing of ours is there
        let e = json!({"hooks": {}});
        assert_eq!(unmerge(&e).unwrap(), e);
        // an empty array somebody keeps stays
        let e = json!({"hooks": {"Stop": []}});
        let m = merge(&e, &bin(), &["stop"]).unwrap();
        assert_eq!(m["hooks"]["Stop"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn own_entries_are_replaced_not_doubled_and_foreign_ones_in_the_same_group_stay() {
        let old = PathBuf::from("/Applications/Old/CORTEX/bin/cortex");
        let mut s = merge(&foreign(), &old, &DEFAULT_EVENTS).unwrap();
        // somebody put one of their hooks into our Stop group
        s["hooks"]["Stop"][1]["hooks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "command", "command": "mine.sh"}));
        let st = status(&s, &bin());
        assert!(st
            .iter()
            .any(|(e, s)| *e == "prompt" && *s == EventState::Outdated));
        let m = merge(&s, &bin(), &DEFAULT_EVENTS).unwrap();
        let stop = m["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 3, "{stop:?}");
        assert_eq!(
            stop[1]["hooks"],
            json!([{"type": "command", "command": "mine.sh"}])
        );
        assert!(status(&m, &bin())
            .iter()
            .all(|(e, s)| *s == EventState::Installed
                || (*e == "pre-tool" && *s == EventState::Missing)));
        // uninstall keeps their hook in its group
        let u = unmerge(&m).unwrap();
        assert_eq!(
            u["hooks"]["Stop"],
            json!([{"hooks": [{"type": "command", "command": "say done"}]}, {"hooks": [{"type": "command", "command": "mine.sh"}]}])
        );
    }

    #[test]
    fn status_sees_changed_duplicate_and_fix_restores() {
        let mut s = merge(&json!({}), &bin(), &["session-start", "prompt", "pre-tool"]).unwrap();
        s["hooks"]["UserPromptSubmit"][0]["hooks"][0]["timeout"] = json!(60);
        let dup = s["hooks"]["SessionStart"][0].clone();
        s["hooks"]["SessionStart"].as_array_mut().unwrap().push(dup);
        let st = status(&s, &bin());
        let get = |n: &str| st.iter().find(|(e, _)| *e == n).unwrap().1.clone();
        assert_eq!(get("prompt"), EventState::Changed);
        assert_eq!(get("session-start"), EventState::Duplicate);
        assert_eq!(get("stop"), EventState::Missing);
        assert_eq!(get("pre-tool"), EventState::Installed);
        let ev = events_to_fix(&st);
        assert_eq!(
            ev,
            ["session-start", "prompt", "pre-tool", "stop", "session-end"]
        );
        let fixed = merge(&s, &bin(), &ev).unwrap();
        assert!(status(&fixed, &bin())
            .iter()
            .all(|(_, s)| *s == EventState::Installed));
    }

    #[test]
    fn wrong_shapes_are_refused_and_disable_all_hooks_is_only_reported() {
        assert!(merge(&json!([]), &bin(), &DEFAULT_EVENTS).is_err());
        assert!(merge(&json!({"hooks": []}), &bin(), &DEFAULT_EVENTS).is_err());
        assert!(merge(&json!({"hooks": {"Stop": {}}}), &bin(), &DEFAULT_EVENTS).is_err());
        let s = json!({"disableAllHooks": true});
        assert_eq!(warnings(&s).len(), 1);
        let m = merge(&s, &bin(), &DEFAULT_EVENTS).unwrap();
        assert_eq!(m["disableAllHooks"], true);
    }

    #[test]
    fn events_are_read_in_any_spelling() {
        assert_eq!(
            parse_events("SessionStart,prompt,pre_tool,UserPromptSubmit,session-end").unwrap(),
            ["session-start", "prompt", "pre-tool", "session-end"]
        );
        assert!(parse_events("boot").is_err());
        assert!(parse_events("").is_err());
    }

    #[test]
    fn the_diff_shows_the_change_with_context() {
        let a = "{\n  \"a\": 1,\n  \"b\": 2\n}\n";
        let b = "{\n  \"a\": 1,\n  \"b\": 3\n}\n";
        let d = diff(a, b, "s.json");
        assert!(d.contains("-  \"b\": 2"), "{d}");
        assert!(d.contains("+  \"b\": 3"), "{d}");
        assert!(d.contains("   \"a\": 1,"), "{d}");
        assert_eq!(diff(a, a, "s"), "");
    }
}
