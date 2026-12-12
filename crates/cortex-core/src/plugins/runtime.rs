//! Running plugins (02 §10.3, 07 §8.8; D-079): one sandboxed process per plugin
//! ([`super::host`]), watched from outside. While an operation runs the watcher reads the process's
//! memory footprint and CPU time every few milliseconds; a plugin that goes over 64 MB (above its
//! idle footprint), over 2 s of CPU for one call, over 30 s for one operation, over 100 API calls a
//! second or 1,000 writes an hour is stopped, and the caller switches it off with that reason. A
//! crashed plugin process only ends itself: the service and the window go on.

use super::api::{self, Limits};
use super::Plugin;
use crate::error::{Error, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Memory a plugin may use above its idle footprint (02 §10.3).
pub const MEMORY_BYTES: u64 = 64 * 1024 * 1024;
/// CPU time one call may take (07 §8.8, test 54).
pub const CPU_NS: u64 = 2_000_000_000;
/// Wall time of one operation (waiting for the host included).
pub const WALL: Duration = Duration::from_secs(30);

/// Why a plugin was stopped (goes to `plugins.disabled_reason`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// Over its memory.
    Memory,
    /// Over its CPU time or the wall time.
    Cpu,
    /// Over 100 calls a second.
    Rate,
    /// Over 1,000 writes an hour.
    Writes,
    /// The process ended on its own, or refused to start without its sandbox.
    Crashed(String),
}

impl Stop {
    /// The reason word of `plugins.disabled_reason`.
    #[must_use]
    pub fn reason(&self) -> &'static str {
        match self {
            Stop::Memory => "memory",
            Stop::Cpu => "cpu",
            Stop::Rate => "rate",
            Stop::Writes => "writes",
            Stop::Crashed(_) => "crashed",
        }
    }

    /// The status-line sentence (02 §10.3).
    #[must_use]
    pub fn sentence(&self, name: &str) -> String {
        match self {
            Stop::Memory => format!("Plugin {name} was switched off: it used more than 64 MB."),
            Stop::Cpu => format!("Plugin {name} was switched off: one call ran too long."),
            Stop::Rate => format!("Plugin {name} was switched off: more than 100 calls a second."),
            Stop::Writes => {
                format!("Plugin {name} was switched off: more than 1,000 writes an hour.")
            }
            Stop::Crashed(_) => format!("Plugin {name} stopped working and was switched off."),
        }
    }
}

/// The result of one operation.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// It ran; the value of the plugin's promise.
    Done(Value),
    /// The plugin's code threw (it keeps running): `(code, message)`.
    Failed(Option<String>, String),
    /// It was stopped; the caller switches it off.
    Stopped(Stop),
}

/// What a running plugin registered.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Registrations {
    /// `{id, title}`
    pub commands: Vec<Value>,
    /// `{id, title, html}`
    pub views: Vec<Value>,
    /// `{name, description, inputSchema}`
    pub tools: Vec<Value>,
    /// `{id, title, extensions}`
    pub importers: Vec<Value>,
    /// Minutes of each schedule.
    pub schedules: Vec<u64>,
    /// Status-line messages (`ui.notify`) and log lines, newest last (at most 50).
    pub notices: Vec<Value>,
}

impl Registrations {
    fn note(&mut self, method: &str, args: &Value) {
        let first = args.get(0).cloned().unwrap_or(Value::Null);
        match method {
            "commands.register" => self.commands.push(first),
            "commands.unregister" => self.commands.retain(|c| c.get("id") != Some(&first)),
            "views.register" => self.views.push(first),
            "mcp.register" => self.tools.push(first),
            "importers.register" => self.importers.push(first),
            "schedule.every" => self.schedules.push(first.as_u64().unwrap_or(15)),
            "ui.notify" => self.notices.push(json!({"kind": "notify", "text": first})),
            "log" => self
                .notices
                .push(json!({"kind": first, "text": args.get(1), "fields": args.get(2)})),
            _ => {}
        }
        if self.notices.len() > 50 {
            self.notices.remove(0);
        }
    }
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
    pid: i32,
    base: u64,
    limits: Limits,
    reg: Registrations,
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Executes one API call of a plugin (the service: a write transaction with the ledger and
/// [`api::call`]).
pub type Dispatch<'a> = &'a dyn Fn(&Plugin, &str, &Value) -> Result<Value>;

/// The running plugins of one service.
pub struct Runtime {
    exe: PathBuf,
    args: Vec<String>,
    procs: Mutex<HashMap<String, Proc>>,
}

fn code_of(e: &Error) -> (String, String) {
    let msg = match e {
        Error::Invalid(m) => m.clone(),
        Error::NotFound(m) => format!("CX-PLUGIN-004 not found: {m}"),
        other => format!("CX-PLUGIN-000 {other}"),
    };
    let code = msg
        .split_whitespace()
        .next()
        .filter(|c| c.starts_with("CX-PLUGIN-"))
        .unwrap_or("CX-PLUGIN-000")
        .to_string();
    (code, msg)
}

impl Runtime {
    /// A runtime that starts plugin processes as `exe args…` (the service: `cortex plugin-host`).
    #[must_use]
    pub fn new(exe: PathBuf, args: Vec<String>) -> Self {
        Runtime {
            exe,
            args,
            procs: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Proc>> {
        self.procs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the plugin's process runs.
    #[must_use]
    pub fn running(&self, key: &str) -> bool {
        self.lock().contains_key(key)
    }

    /// What the running plugin registered (`None` when it does not run).
    #[must_use]
    pub fn registrations(&self, key: &str) -> Option<Registrations> {
        self.lock().get(key).map(|p| p.reg.clone())
    }

    /// Every running plugin's registrations.
    #[must_use]
    pub fn all(&self) -> Vec<(String, Registrations)> {
        self.lock()
            .iter()
            .map(|(k, p)| (k.clone(), p.reg.clone()))
            .collect()
    }

    /// End a plugin's process.
    pub fn stop(&self, key: &str) {
        self.lock().remove(key);
    }

    fn spawn(&self) -> Result<Proc> {
        let mut child = Command::new(&self.exe)
            .args(&self.args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Invalid("no stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Invalid("no stdout".into()))?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("plugin-out".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    let Ok(v) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            })?;
        let pid = i32::try_from(child.id()).unwrap_or(0);
        let ready = rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| Error::Invalid("CX-PLUGIN-009 the plugin process did not start".into()))?;
        if ready.get("sandboxed").and_then(Value::as_bool) != Some(true) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Invalid(format!(
                "CX-PLUGIN-009 no sandbox, so no plugin runs: {}",
                ready
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
            )));
        }
        let base = super::jsc_sys::usage(pid).map_or(0, |u| u.1);
        Ok(Proc {
            child,
            stdin,
            rx,
            pid,
            base,
            limits: Limits::default(),
            reg: Registrations::default(),
        })
    }

    /// Run one operation on a process until its `done`, answering the plugin's calls and watching
    /// its limits.
    fn pump(
        proc: &mut Proc,
        plugin: &Plugin,
        op: &Value,
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Outcome {
        if writeln!(proc.stdin, "{op}")
            .and_then(|()| proc.stdin.flush())
            .is_err()
        {
            return Outcome::Stopped(Stop::Crashed("pipe closed".into()));
        }
        let started = Instant::now();
        let cpu0 = super::jsc_sys::usage(proc.pid).map_or(0, |u| u.0);
        let mut cpu_mark = cpu0;
        loop {
            match proc.rx.recv_timeout(Duration::from_millis(5)) {
                Ok(msg) => match msg.get("t").and_then(Value::as_str) {
                    Some("call") => {
                        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                        let args = msg.get("args").cloned().unwrap_or(json!([]));
                        if let Err(which) = proc.limits.hit(now(), api::writes(method)) {
                            return Outcome::Stopped(if which == "writes" {
                                Stop::Writes
                            } else {
                                Stop::Rate
                            });
                        }
                        let reply = match dispatch(plugin, method, &args) {
                            Ok(v) => {
                                proc.reg.note(method, &args);
                                json!({"ok": true, "value": v})
                            }
                            Err(e) => {
                                let (code, message) = code_of(&e);
                                json!({"ok": false, "code": code, "message": message})
                            }
                        };
                        if writeln!(proc.stdin, "{reply}")
                            .and_then(|()| proc.stdin.flush())
                            .is_err()
                        {
                            return Outcome::Stopped(Stop::Crashed("pipe closed".into()));
                        }
                        // time spent in the host is not the plugin's CPU
                        cpu_mark = super::jsc_sys::usage(proc.pid).map_or(cpu_mark, |u| u.0);
                    }
                    Some("done") => {
                        return if msg.get("ok").and_then(Value::as_bool) == Some(true) {
                            Outcome::Done(msg.get("value").cloned().unwrap_or(Value::Null))
                        } else {
                            Outcome::Failed(
                                msg.get("code").and_then(Value::as_str).map(str::to_string),
                                msg.get("error")
                                    .and_then(Value::as_str)
                                    .unwrap_or("failed")
                                    .to_string(),
                            )
                        };
                    }
                    _ => {}
                },
                Err(RecvTimeoutError::Disconnected) => {
                    return Outcome::Stopped(Stop::Crashed("the process ended".into()));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if let Some((cpu, mem)) = super::jsc_sys::usage(proc.pid) {
                if mem > proc.base + MEMORY_BYTES {
                    return Outcome::Stopped(Stop::Memory);
                }
                if cpu.saturating_sub(cpu_mark.max(cpu0)) > CPU_NS {
                    return Outcome::Stopped(Stop::Cpu);
                }
            } else if matches!(proc.child.try_wait(), Ok(Some(_))) {
                return Outcome::Stopped(Stop::Crashed("the process ended".into()));
            }
            if started.elapsed() > WALL {
                return Outcome::Stopped(Stop::Cpu);
            }
        }
    }

    fn run_op(
        &self,
        plugin: &Plugin,
        op: &Value,
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Result<Outcome> {
        let mut procs = self.lock();
        let Some(proc) = procs.get_mut(&plugin.key) else {
            return Err(Error::Invalid(format!(
                "CX-PLUGIN-002 plugin {} is not running",
                plugin.key
            )));
        };
        let out = Self::pump(proc, plugin, op, now, dispatch);
        if matches!(out, Outcome::Stopped(_)) {
            procs.remove(&plugin.key);
        }
        Ok(out)
    }

    /// Start a granted, enabled plugin: a fresh sandboxed process, its code, `activate`.
    pub fn start(
        &self,
        plugin: &Plugin,
        code: &str,
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Result<Outcome> {
        if plugin.state != "enabled" {
            return Err(Error::Invalid(format!(
                "CX-PLUGIN-002 plugin {} is {}, not enabled",
                plugin.key, plugin.state
            )));
        }
        self.stop(&plugin.key);
        let proc = self.spawn()?;
        self.lock().insert(plugin.key.clone(), proc);
        let manifest = serde_json::to_value(&plugin.manifest)?;
        let out = self.run_op(
            plugin,
            &json!({"op": "load", "code": code, "manifest": manifest}),
            now,
            dispatch,
        )?;
        if matches!(out, Outcome::Failed(..)) {
            self.stop(&plugin.key);
        }
        Ok(out)
    }

    /// Run a registered command.
    pub fn command(
        &self,
        plugin: &Plugin,
        id: &str,
        selection: &[String],
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Result<Outcome> {
        self.run_op(
            plugin,
            &json!({"op": "command", "id": id, "selection": selection}),
            now,
            dispatch,
        )
    }

    /// Run a registered MCP tool.
    pub fn tool(
        &self,
        plugin: &Plugin,
        name: &str,
        input: &Value,
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Result<Outcome> {
        self.run_op(
            plugin,
            &json!({"op": "tool", "name": name, "input": input}),
            now,
            dispatch,
        )
    }

    /// Run the plugin's scheduled tasks once.
    pub fn tick(
        &self,
        plugin: &Plugin,
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Result<Outcome> {
        self.run_op(plugin, &json!({"op": "tick"}), now, dispatch)
    }

    /// Ask the plugin's process to reach outside its sandbox (tests of the sandbox only): what it
    /// was allowed.
    pub fn probe(
        &self,
        plugin: &Plugin,
        op: &Value,
        now: &dyn Fn() -> i64,
        dispatch: Dispatch<'_>,
    ) -> Result<Outcome> {
        let mut op = op.clone();
        op["op"] = json!("probe");
        self.run_op(plugin, &op, now, dispatch)
    }
}
