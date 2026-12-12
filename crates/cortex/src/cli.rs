//! The commands of 07 §4.3 beyond phase 1: hooks, recall, memory, tools, agents, config, lock, logs.
//!
//! A command whose service route belongs to a package that is not in this service yet answers with
//! `FEATURE_DISABLED` and exit 6 (07 §4.2 "needs confirmation or function off"): a route the service
//! does not know (`404` without an error body) is read as "not offered yet", so the command starts
//! working by itself once the route exists. Commands of later phases say so without asking.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line program prints its result"
)]

use crate::hooks_install as inst;
use crate::Ctx;
use serde_json::{json, Value};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A feature of a later phase (07 §4.2: exit 6).
pub fn later(cx: &Ctx, command: &str, what: &str, phase: &str) -> u8 {
    cx.fail(&json!({"error": {
        "code": "FEATURE_DISABLED",
        "message": format!("`cortex {command}` is not available yet: {what}"),
        "retryable": false,
        "hint": format!("It arrives with {phase}."),
        "details": {"command": command, "phase": phase},
    }}))
}

impl Ctx {
    /// A call to a route that may not exist in this service yet: `404` without an error body (axum's
    /// answer for an unknown route) and `405` become `FEATURE_DISABLED`, exit 6.
    pub(crate) fn feature_call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        command: &str,
    ) -> Result<Value, u8> {
        let r = self.call(method, path, body)?;
        let v = r.json();
        if (200..300).contains(&r.status) {
            return Ok(v);
        }
        if (r.status == 404 && v.get("error").is_none()) || r.status == 405 {
            return Err(self.fail(&json!({"error": {
                "code": "FEATURE_DISABLED",
                "message": format!("`cortex {command}` needs `{method} {}`, which this service does not offer yet", path.split('?').next().unwrap_or(path)),
                "retryable": false,
                "hint": "Update CORTEX; the command works as soon as the service has it.",
            }})));
        }
        Err(self.fail(&v))
    }
}

fn text_of(v: &Value) -> String {
    for k in ["packed", "text", "markdown"] {
        if let Some(t) = v.get(k).and_then(Value::as_str) {
            return t.to_string();
        }
    }
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// `cortex recall <query…>` (07 §4.3 → `recall`).
#[allow(
    clippy::needless_pass_by_value,
    reason = "the parsed arguments are handed over"
)]
pub fn recall(
    cx: &Ctx,
    query: &[String],
    project: Option<String>,
    files: Option<String>,
    budget: u32,
    format: &str,
) -> Result<(), u8> {
    let q = query.join(" ");
    if q.trim().is_empty() {
        return Err(cx.fail(
            &json!({"error": {"code": "INVALID_ARGUMENT", "message": "say what to recall"}}),
        ));
    }
    let files: Vec<String> = files
        .map(|f| f.split(',').map(str::trim).map(String::from).collect())
        .unwrap_or_default();
    let body = json!({"query": q, "project": project, "files": files, "budget_tokens": budget,
        "format": format, "client": crate::detected_agent(), "channel": "cli", "tool": "recall"});
    let v = cx.feature_call("POST", "/api/recall", Some(&body), "recall")?;
    cx.out(&v, text_of);
    Ok(())
}

/// `cortex lessons` (07 §4.3 → `lessons_for` / `GET /api/lessons`).
#[allow(
    clippy::needless_pass_by_value,
    reason = "the parsed arguments are handed over"
)]
pub fn lessons(
    cx: &Ctx,
    task: Option<String>,
    files: Option<String>,
    tool: Option<String>,
    min_severity: Option<String>,
    all: bool,
) -> Result<(), u8> {
    let v = if task.is_some() && !all {
        let files: Vec<String> = files
            .map(|f| f.split(',').map(str::trim).map(String::from).collect())
            .unwrap_or_default();
        let body = without_nulls(
            &json!({"task": task, "files": files, "tool": tool, "min_severity": min_severity.unwrap_or_else(|| "low".into())}),
        );
        cx.feature_call("POST", "/api/tools/lessons_for", Some(&body), "lessons")?
    } else {
        let mut path = "/api/lessons?status=active".to_string();
        if let Some(m) = &min_severity {
            path.push_str(&format!("&min_severity={}", crate::url_encode(m)));
        }
        cx.feature_call("GET", &path, None, "lessons")?
    };
    cx.out(&v, |v| {
        let rows: Vec<String> = v["lessons"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|l| {
                let when = l["applies_when"].as_str().filter(|w| !w.is_empty());
                format!(
                    "[{}] {}{}  {}",
                    l["severity"].as_str().unwrap_or(""),
                    l["rule"].as_str().unwrap_or(""),
                    when.map(|w| format!("  (when {w})")).unwrap_or_default(),
                    l["ref"].as_str().or_else(|| l["id"].as_str()).unwrap_or("")
                )
            })
            .collect();
        if rows.is_empty() {
            "No lessons.".into()
        } else {
            rows.join("\n")
        }
    });
    Ok(())
}

/// A tool of the registry, by name (07 §4.3 `cortex tool`, and the commands that are a tool).
///
/// The service answers what MCP's `tools/call` answers (one dispatcher); `--json` prints its
/// `structuredContent` (07 §4.1), the text form its first text block.
pub fn tool(cx: &Ctx, name: &str, input: &Value, command: &str) -> Result<(), u8> {
    // flags not given are left out: the tools' schemas take no nulls
    let input = without_nulls(input);
    let mut v = cx.feature_call(
        "POST",
        &format!("/api/tools/{}?format=mcp", crate::url_encode(name)),
        Some(&input),
        command,
    )?;
    let text = v
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .map(str::to_string);
    let structured = v["structuredContent"].take();
    cx.out(&structured, |s| text.unwrap_or_else(|| text_of(s)));
    Ok(())
}

/// The object without its `null` fields.
fn without_nulls(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(_, x)| !x.is_null())
                .map(|(k, x)| (k.clone(), x.clone()))
                .collect(),
        ),
        x => x.clone(),
    }
}

/// `cortex tool list` / `cortex tool <name> [json|-]` (07 §4.3: every tool of the registry).
pub fn tool_cmd(cx: &Ctx, name: Option<&str>, input: Option<&str>, schema: bool) -> Result<(), u8> {
    match name {
        None | Some("list") => {
            let v = cx.feature_call("GET", "/api/tools", None, "tool list")?;
            cx.out(&v, |v| {
                v["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| {
                        format!(
                            "{:<18} {}",
                            t["name"].as_str().unwrap_or(""),
                            t["title"]
                                .as_str()
                                .or_else(|| t["description"].as_str())
                                .unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            Ok(())
        }
        Some(n) if schema => {
            let v = cx.feature_call("GET", "/api/tools", None, "tool --schema")?;
            let t = v["tools"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|t| t["name"] == n)
                .cloned();
            match t {
                Some(t) => {
                    let s = t
                        .get("input_schema")
                        .or_else(|| t.get("inputSchema"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    cx.out(&s, |s| serde_json::to_string_pretty(s).unwrap_or_default());
                    Ok(())
                }
                None => Err(cx.fail(
                    &json!({"error": {"code": "NOT_FOUND", "message": format!("no tool `{n}`")}}),
                )),
            }
        }
        Some(n) => {
            let raw = match input {
                Some("-") => {
                    let mut s = String::new();
                    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut s);
                    s
                }
                Some(j) => j.to_string(),
                None => "{}".into(),
            };
            let v: Value = serde_json::from_str(&raw).map_err(|_| {
                cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "the tool input is not JSON"}}))
            })?;
            tool(cx, n, &v, &format!("tool {n}"))
        }
    }
}

/// Options of `cortex hooks`.
pub struct HooksOpts {
    /// install | uninstall | status | test
    pub action: String,
    /// `--events`
    pub events: Option<String>,
    /// `--scope`
    pub scope: String,
    /// `--settings`
    pub settings: Option<PathBuf>,
    /// `--config-dir`
    pub config_dir: Option<PathBuf>,
    /// `--bin`
    pub bin: Option<PathBuf>,
    /// `--yes`
    pub yes: bool,
    /// `--fix`
    pub fix: bool,
    /// `--dry-run`
    pub dry_run: bool,
}

fn ierr(cx: &Ctx, e: &inst::InstallError) -> u8 {
    cx.fail(&json!({"error": {"code": e.code, "message": e.message}}))
}

fn confirm(question: &str) -> bool {
    eprint!("{question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut a = String::new();
    let _ = std::io::stdin().read_line(&mut a);
    matches!(a.trim(), "y" | "Y" | "yes" | "Yes")
}

/// `cortex hooks install|uninstall|status|test` (07 §3.8). The file is changed here, by the CLI,
/// so it works with the service stopped; the service is told afterwards for `config_installs`.
pub fn hooks(cx: &Ctx, o: &HooksOpts) -> Result<(), u8> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let path = inst::resolve_settings(
        o.settings.as_deref(),
        o.config_dir.as_deref(),
        &o.scope,
        &cwd,
    )
    .map_err(|e| ierr(cx, &e))?;
    let bin = o.bin.clone().unwrap_or_else(|| inst::default_bin(&cx.home));
    match o.action.as_str() {
        "status" => {
            let (_, v) = inst::read(&path).map_err(|e| ierr(cx, &e))?;
            let st = inst::status(&v, &bin);
            if o.fix
                && st.iter().any(|(e, s)| {
                    *s != inst::EventState::Installed
                        && !(*e == "pre-tool" && *s == inst::EventState::Missing)
                })
            {
                let ev = inst::events_to_fix(&st);
                return change(cx, o, &path, &bin, Some(&ev));
            }
            let j = crate::hooks_api::status_json(&path, &bin, &v);
            cx.out(&j, |j| {
                let mut s = format!("{}\n", path.display());
                for e in j["events"].as_array().into_iter().flatten() {
                    let state = e["state"].as_str().unwrap_or("");
                    let shown = if e["optional"] == true && state == "missing" {
                        "off (optional)"
                    } else {
                        state
                    };
                    s.push_str(&format!(
                        "{:<14} {shown}\n",
                        e["event"].as_str().unwrap_or("")
                    ));
                }
                for w in j["warnings"].as_array().into_iter().flatten() {
                    s.push_str(&format!("warning: {}\n", w.as_str().unwrap_or("")));
                }
                if j["ok"] != true {
                    s.push_str("Repair with `cortex hooks status --fix`.\n");
                }
                s.trim_end().to_string()
            });
            Ok(())
        }
        "install" => {
            let ev = match &o.events {
                Some(l) => inst::parse_events(l).map_err(|e| ierr(cx, &e))?,
                None => inst::DEFAULT_EVENTS.to_vec(),
            };
            change(cx, o, &path, &bin, Some(&ev))
        }
        "uninstall" => change(cx, o, &path, &bin, None),
        "test" => self_test(cx),
        _ => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "use: cortex hooks install | uninstall | status [--fix] | test"}}))),
    }
}

fn change(
    cx: &Ctx,
    o: &HooksOpts,
    path: &Path,
    bin: &Path,
    events: Option<&[&'static str]>,
) -> Result<(), u8> {
    let (text, before, next) = inst::plan(path, bin, events).map_err(|e| ierr(cx, &e))?;
    let warnings = inst::warnings(&before);
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    let d = inst::diff(&text, &inst::render(&next), &path.display().to_string());
    if before == next {
        cx.out(
            &json!({"settings": path, "changed": false, "applied": false, "warnings": warnings}),
            |_| "Nothing to change.".into(),
        );
        return Ok(());
    }
    if o.dry_run {
        cx.out(
            &json!({"settings": path, "changed": true, "applied": false, "diff": d, "warnings": warnings}),
            |_| d.trim_end().to_string(),
        );
        return Ok(());
    }
    if !o.yes {
        // 07 §3.8 / §2.12: the diff is shown and waits for a yes; without a terminal, exit 6
        if crate::human_tty() {
            eprintln!("{}", d.trim_end());
            if !confirm("Apply this change?") {
                return Err(130);
            }
        } else {
            if cx.json {
                println!(
                    "{}",
                    json!({"error": {"code": "NEEDS_CONFIRMATION", "message": "the change waits for a yes (--yes)", "retryable": false},
                        "settings": path, "diff": d})
                );
            } else {
                println!("{}", d.trim_end());
                eprintln!("Not applied. Run again with --yes to apply.");
            }
            return Err(6);
        }
    }
    let a = inst::apply(
        path,
        &text,
        &before,
        &next,
        &inst::backup_dir(&cx.home),
        jiff::Timestamp::now().as_millisecond(),
    )
    .map_err(|e| ierr(cx, &e))?;
    // best effort: the service writes `config_installs` (it may be stopped; the file is what counts)
    if a.changed {
        let body = json!({"settings": a.path, "block_hash": hex::encode(a.block_hash),
            "backup": a.backup, "removed": events.is_none()});
        let _ = crate::client::request(
            &cx.sock,
            "POST",
            "/api/hooks/record",
            Some(&body),
            false,
            Duration::from_millis(500),
        );
    }
    cx.out(
        &json!({"settings": a.path, "changed": a.changed, "applied": true, "backup": a.backup,
            "diff": a.diff, "warnings": warnings, "note": inst::RESTART_NOTE}),
        |_| {
            format!(
                "{} {}{}\n{}",
                if events.is_some() {
                    "Installed in"
                } else {
                    "Removed from"
                },
                a.path.display(),
                a.backup
                    .as_ref()
                    .map(|b| format!(" (backup: {})", b.display()))
                    .unwrap_or_default(),
                inst::RESTART_NOTE
            )
        },
    );
    Ok(())
}

/// One synthetic input per hook (07 §3.8 `hooks test`). The session id marks it: no transcript, no
/// conversation, nothing is queued.
#[must_use]
pub fn synthetic_input(event: &str, cwd: &Path) -> Value {
    let base = json!({
        "session_id": format!("cortex-selftest-{}", std::process::id()),
        "transcript_path": "",
        "cwd": cwd,
        "permission_mode": "default",
    });
    let mut v = base;
    match event {
        "session-start" => {
            v["hook_event_name"] = json!("SessionStart");
            v["source"] = json!("startup");
        }
        "prompt" => {
            v["hook_event_name"] = json!("UserPromptSubmit");
            v["prompt"] = json!("cortex hooks self-test: which lessons apply to this project?");
        }
        "pre-tool" => {
            v["hook_event_name"] = json!("PreToolUse");
            v["tool_name"] = json!("Bash");
            v["tool_input"] = json!({"command": "echo cortex-selftest"});
            v["tool_use_id"] = json!("toolu_selftest");
        }
        "stop" => {
            v["hook_event_name"] = json!("Stop");
            v["stop_hook_active"] = json!(false);
        }
        _ => {
            v["hook_event_name"] = json!("SessionEnd");
            v["reason"] = json!("other");
        }
    }
    v
}

/// Is a hook's stdout what Claude Code may get: empty, or a JSON object that never blocks?
pub fn valid_hook_output(out: &str) -> Result<usize, String> {
    let t = out.trim();
    if t.is_empty() {
        return Ok(0);
    }
    let v: Value = serde_json::from_str(t).map_err(|_| "not JSON".to_string())?;
    if !v.is_object() {
        return Err("not a JSON object".into());
    }
    if v.get("decision").and_then(Value::as_str) == Some("block")
        || v.get("continue") == Some(&json!(false))
        || v.pointer("/hookSpecificOutput/permissionDecision")
            .and_then(Value::as_str)
            == Some("deny")
    {
        return Err("would block Claude Code".into());
    }
    let ctx = v
        .pointer("/hookSpecificOutput/additionalContext")
        .and_then(Value::as_str)
        .unwrap_or("");
    if ctx.chars().count() > crate::hooks_api::MAX_CONTEXT_CHARS {
        return Err("context longer than 9,000 characters".into());
    }
    Ok(ctx.len().div_ceil(4))
}

fn self_test(cx: &Ctx) -> Result<(), u8> {
    let alive = crate::client::request(
        &cx.sock,
        "GET",
        "/api/health",
        None,
        false,
        Duration::from_millis(500),
    )
    .is_ok_and(|r| r.status == 200);
    let exe = std::env::current_exe().map_err(|_| 1u8)?;
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let mut rows = Vec::new();
    let mut all_ok = true;
    for (ev, ..) in inst::EVENTS {
        let input = synthetic_input(ev, &cwd);
        let start = Instant::now();
        let child = std::process::Command::new(&exe)
            .arg("--home")
            .arg(cx.home.root())
            .args(["hook", ev])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn();
        let (code, out) = match child {
            Ok(mut c) => {
                if let Some(mut i) = c.stdin.take() {
                    let _ = i.write_all(input.to_string().as_bytes());
                }
                match c.wait_with_output() {
                    Ok(o) => (
                        o.status.code(),
                        String::from_utf8_lossy(&o.stdout).into_owned(),
                    ),
                    Err(_) => (None, String::new()),
                }
            }
            Err(_) => (None, String::new()),
        };
        let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let limit = if ev == "stop" { 100 } else { 300 };
        let checked = valid_hook_output(&out);
        let ok = code == Some(0) && checked.is_ok() && ms < limit;
        all_ok &= ok;
        rows.push(json!({"event": ev, "ok": ok, "ms": ms, "exit": code,
            "tokens": checked.as_ref().ok(), "problem": checked.err().or_else(|| (ms >= limit).then(|| format!("slower than {limit} ms")))}));
    }
    let v = json!({"service": alive, "hooks": rows, "ok": all_ok && alive});
    cx.out(&v, |v| {
        let mut s = String::new();
        if !alive {
            s.push_str("The CORTEX service is not reachable: every hook stays silent (Claude Code goes on without memory).\n");
        }
        for r in v["hooks"].as_array().into_iter().flatten() {
            s.push_str(&format!(
                "{:<14} · {} · {:>4} ms · {} tokens{}\n",
                r["event"].as_str().unwrap_or(""),
                if r["ok"] == true { "OK  " } else { "FAIL" },
                r["ms"],
                r["tokens"].as_u64().unwrap_or(0),
                r["problem"]
                    .as_str()
                    .map(|p| format!("  ({p})"))
                    .unwrap_or_default()
            ));
        }
        s.trim_end().to_string()
    });
    if !alive {
        return Err(3);
    }
    if all_ok {
        Ok(())
    } else {
        Err(1)
    }
}

/// `cortex config get|set|list|path|edit` (07 §4.3, §8.11).
pub fn config(cx: &Ctx, action: &str, key: Option<&str>, value: Option<&str>) -> Result<(), u8> {
    match (action, key) {
        ("path", _) => {
            let p = cx.home.root().join("cortex.toml");
            cx.out(&json!({"path": p}), |_| p.display().to_string());
            Ok(())
        }
        ("list", _) => {
            let v = cx.feature_call("GET", "/api/settings", None, "config list")?;
            cx.out(&v, |v| serde_json::to_string_pretty(v).unwrap_or_default());
            Ok(())
        }
        ("get", Some(k)) => {
            let v = cx.feature_call(
                "GET",
                &format!("/api/settings/{}", crate::url_encode(k)),
                None,
                "config get",
            )?;
            cx.out(&v, |v| {
                v.get("value")
                    .map_or_else(|| v.to_string(), ToString::to_string)
            });
            Ok(())
        }
        ("set", Some(k)) => {
            let raw = value.unwrap_or("");
            let val: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!(raw));
            let v = cx.feature_call(
                "PUT",
                &format!("/api/settings/{}", crate::url_encode(k)),
                Some(&json!({"value": val})),
                "config set",
            )?;
            cx.out(&v, |_| format!("{k} = {val}"));
            Ok(())
        }
        ("edit", _) => {
            let p = cx.home.root().join("cortex.toml");
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".into());
            if !crate::human_tty() {
                return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT", "message": "`config edit` needs a terminal"}})));
            }
            let st = std::process::Command::new(editor).arg(&p).status();
            if st.is_ok_and(|s| s.success()) {
                Ok(())
            } else {
                Err(1)
            }
        }
        _ => Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "use: cortex config get <key> | set <key> <value> | list | path | edit"}}))),
    }
}

/// `cortex lock` / `cortex unlock` (06, 21).
pub fn lock(cx: &Ctx, unlock: bool) -> Result<(), u8> {
    if !unlock {
        let v = cx.json_call("POST", "/api/lock/lock", Some(&json!({})))?;
        cx.out(&v, |_| "Locked.".into());
        return Ok(());
    }
    let v = cx.json_call("GET", "/api/lock", None)?;
    if v["locked"] != true {
        cx.out(&v, |_| "Not locked.".into());
        return Ok(());
    }
    // the unlock is the person's: password or Touch ID in the app, never on this command line
    let _ = open_url("cortex://unlock");
    cx.fail(
        &json!({"error": {"code": "CORTEX_LOCKED", "message": "cortex is locked",
        "hint": "Sign in in the CORTEX app (password or Touch ID)."}}),
    );
    Err(9)
}

fn open_url(url: &str) -> std::io::Result<std::process::ExitStatus> {
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
}

/// `cortex open-app [view]` (07 §4.3: deep link `cortex://view/<name>`).
pub fn open_app(cx: &Ctx, view: Option<&str>) -> Result<(), u8> {
    let url = view.map_or_else(
        || "cortex://".to_string(),
        |v| format!("cortex://view/{}", crate::url_encode(v)),
    );
    match open_url(&url) {
        Ok(s) if s.success() => {
            cx.out(&json!({"opened": url}), |_| format!("opened {url}"));
            Ok(())
        }
        _ => Err(cx.fail(&json!({"error": {"code": "APP_NOT_RUNNING", "message": "the CORTEX app could not be opened"}}))),
    }
}

/// `cortex logs` (07 §4.3): log lines of the service and the hooks (they hold no content).
pub fn logs(
    cx: &Ctx,
    component: Option<&str>,
    level: Option<&str>,
    lines: usize,
    follow: bool,
    explicit_home: bool,
) -> Result<(), u8> {
    let dir = crate::hook::log_dir(&cx.home, explicit_home);
    let files: Vec<PathBuf> = match component {
        Some("hooks") => vec![dir.join("hooks.log")],
        Some("mcp" | "proxy" | "jobs") | None => {
            let mut f = vec![dir.join("cortexd.log")];
            if component.is_none() {
                f.push(dir.join("hooks.log"));
            }
            f
        }
        Some(other) => {
            return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
                "message": format!("unknown component `{other}` (mcp, proxy, hooks, jobs)")}})))
        }
    };
    let keep = |l: &str| -> bool {
        let comp_ok = match component {
            Some(c @ ("mcp" | "proxy" | "jobs")) => {
                l.contains(&format!("\"{c}")) || l.contains(&format!("{c}."))
            }
            _ => true,
        };
        let lvl_ok =
            level.is_none_or(|lv| l.to_ascii_uppercase().contains(&lv.to_ascii_uppercase()));
        comp_ok && lvl_ok
    };
    let mut out: Vec<String> = Vec::new();
    for f in &files {
        if let Ok(t) = std::fs::read_to_string(f) {
            out.extend(t.lines().filter(|l| keep(l)).map(String::from));
        }
    }
    let start = out.len().saturating_sub(lines);
    let shown = &out[start..];
    if cx.json {
        println!("{}", json!({"files": files, "lines": shown}));
    } else {
        for l in shown {
            println!("{l}");
        }
    }
    if follow && std::io::stdout().is_terminal() {
        let mut sizes: Vec<u64> = files
            .iter()
            .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
            .collect();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            for (i, f) in files.iter().enumerate() {
                let len = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
                if len > sizes[i] {
                    if let Ok(b) = std::fs::read(f) {
                        let from = usize::try_from(sizes[i]).unwrap_or(0).min(b.len());
                        for l in String::from_utf8_lossy(&b[from..])
                            .lines()
                            .filter(|l| keep(l))
                        {
                            println!("{l}");
                        }
                    }
                }
                sizes[i] = len;
            }
        }
    }
    Ok(())
}

/// `cortex forget <id>` (07 §4.3): the list of what would go. Destroying it needs Touch ID in the
/// app (06 §6.14; spec 23: a terminal cannot give that proof), so the command ends with where to do
/// it (exit 6) and changes nothing; `--yes` does not change that.
pub fn forget(cx: &Ctx, id: &str, _yes: bool, _tty: bool) -> Result<(), u8> {
    let preview = cx.feature_call("POST", "/api/forget", Some(&json!({"id": id})), "forget")?;
    let e = &preview["effects"];
    let n = |k: &str| e[k].as_u64().unwrap_or(0);
    let list = format!(
        "Forgetting {} would remove for good ({} version(s)):\n  {} chunks and {} vectors\n  {} notes are written again without it\n  {} derived objects lose their only evidence and are retracted or archived\n  {} cite it and keep their other evidence\n  {} kept files\nThe ledger keeps a tombstone; the chain stays verifiable. This cannot be undone.",
        e["record"].as_str().unwrap_or(id),
        e["versions"].as_array().map_or(0, Vec::len),
        n("chunks"),
        n("embeddings"),
        n("notes"),
        n("derived_only_evidence"),
        n("derived_citing"),
        n("files"),
    );
    cx.out(&preview, |_| list.clone());
    Err(cx.fail(&json!({"error": {
        "code": "NEEDS_CONFIRMATION",
        "message": "forgetting an entry needs Touch ID in the CORTEX app",
        "hint": "Open the entry in the app and choose Forget… at the end of the inspector.",
        "details": {"touch_id": true},
    }})))
}

/// `cortex completions <bash|zsh|fish>` (07 §4.3): a completion script made from the command tree
/// itself (commands and their long flags), without a completion crate.
#[must_use]
pub fn completions(shell: &str, cmd: &clap::Command) -> Option<String> {
    let flags = |c: &clap::Command| -> Vec<String> {
        c.get_arguments()
            .filter_map(|a| a.get_long().map(|l| format!("--{l}")))
            .collect()
    };
    let global = flags(cmd);
    let subs: Vec<(String, Vec<String>)> = cmd
        .get_subcommands()
        .filter(|c| !c.is_hide_set())
        .map(|c| (c.get_name().to_string(), flags(c)))
        .collect();
    let names = subs
        .iter()
        .map(|s| s.0.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let name = cmd.get_name();
    Some(match shell {
        "bash" => {
            let mut cases = String::new();
            for (sub, f) in &subs {
                cases.push_str(&format!("    {sub}) opts=\"{}\" ;;\n", f.join(" ")));
            }
            format!(
                "# bash completion for {name}\n_{name}() {{\n  local cur=${{COMP_WORDS[COMP_CWORD]}} opts\n  if [ \"$COMP_CWORD\" -eq 1 ]; then\n    COMPREPLY=($(compgen -W \"{names}\" -- \"$cur\")); return\n  fi\n  case \"${{COMP_WORDS[1]}}\" in\n{cases}    *) opts=\"\" ;;\n  esac\n  COMPREPLY=($(compgen -W \"$opts {}\" -- \"$cur\"))\n}}\ncomplete -F _{name} {name}\n",
                global.join(" ")
            )
        }
        "zsh" => {
            let mut cases = String::new();
            for (sub, f) in &subs {
                cases.push_str(&format!("    {sub}) compadd -- {} ;;\n", f.join(" ")));
            }
            format!(
                "#compdef {name}\n_{name}() {{\n  if (( CURRENT == 2 )); then\n    compadd -- {names}\n    return\n  fi\n  case $words[2] in\n{cases}  esac\n  compadd -- {}\n}}\ncompdef _{name} {name}\n",
                global.join(" ")
            )
        }
        "fish" => {
            let mut out = format!("# fish completion for {name}\ncomplete -c {name} -f\n");
            for (sub, f) in &subs {
                out.push_str(&format!(
                    "complete -c {name} -n '__fish_use_subcommand' -a {sub}\n"
                ));
                for flag in f {
                    out.push_str(&format!(
                        "complete -c {name} -n '__fish_seen_subcommand_from {sub}' -l {}\n",
                        flag.trim_start_matches("--")
                    ));
                }
            }
            for flag in &global {
                out.push_str(&format!(
                    "complete -c {name} -l {}\n",
                    flag.trim_start_matches("--")
                ));
            }
            out
        }
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn hook_output_is_checked_for_blocking_and_size() {
        assert_eq!(valid_hook_output(""), Ok(0));
        assert_eq!(valid_hook_output("{}"), Ok(0));
        assert!(valid_hook_output("[1]").is_err());
        assert!(valid_hook_output(r#"{"decision":"block"}"#).is_err());
        assert!(valid_hook_output(r#"{"continue":false}"#).is_err());
        assert!(valid_hook_output(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny"}}"#
        )
        .is_err());
        let ok = json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": "x".repeat(400)}});
        assert_eq!(valid_hook_output(&ok.to_string()), Ok(100));
        let long = json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": "x".repeat(9_001)}});
        assert!(valid_hook_output(&long.to_string()).is_err());
    }

    #[test]
    fn the_synthetic_inputs_carry_the_fields_of_each_event() {
        let cwd = Path::new("/tmp/p");
        for (ev, claude, ..) in inst::EVENTS {
            let v = synthetic_input(ev, cwd);
            assert_eq!(v["hook_event_name"], claude);
            assert!(v["session_id"]
                .as_str()
                .unwrap()
                .starts_with("cortex-selftest-"));
            assert_eq!(v["transcript_path"], "");
        }
        assert_eq!(synthetic_input("pre-tool", cwd)["tool_name"], "Bash");
    }

    #[test]
    fn completion_scripts_name_every_command_and_its_flags() {
        let mut cmd = clap::Command::new("cortex")
            .arg(
                clap::Arg::new("json")
                    .long("json")
                    .action(clap::ArgAction::SetTrue),
            )
            .subcommand(clap::Command::new("forget").arg(clap::Arg::new("yes").long("yes")))
            .subcommand(clap::Command::new("status"));
        cmd.build();
        let z = completions("zsh", &cmd).unwrap();
        assert!(z.starts_with("#compdef cortex"));
        assert!(z.contains("compadd -- forget status"), "{z}");
        assert!(z.contains("forget) compadd -- --yes"), "{z}");
        let b = completions("bash", &cmd).unwrap();
        assert!(
            b.contains("complete -F _cortex cortex") && b.contains("--json"),
            "{b}"
        );
        let f = completions("fish", &cmd).unwrap();
        assert!(
            f.contains("__fish_seen_subcommand_from forget' -l yes"),
            "{f}"
        );
        assert!(completions("tcsh", &cmd).is_none());
    }
}
