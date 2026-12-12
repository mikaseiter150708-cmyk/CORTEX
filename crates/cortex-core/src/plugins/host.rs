//! The plugin process (02 §10.3, 07 §8.8; D-079): one per running plugin, started by the service as
//! `cortex plugin-host`. It prepares a bare `JavaScriptCore` context, then locks itself into the
//! macOS `pure-computation` sandbox — no network, no files, no new processes — before it reads a
//! single byte of plugin code. Its only door is the pipe to the service: every API call of the plugin
//! is one JSON line out (`{"t":"call",…}`) and one answer in, and the service checks the right.
//! When the sandbox cannot be entered the process refuses to run any plugin.
//!
//! Protocol (JSON lines): the service sends `load`, `command`, `tool`, `probe`, `exit`; the host
//! answers `ready` once, `call`/`log`/`notify` while an operation runs, and `done` at its end.

#[cfg(target_os = "macos")]
use super::jsc_sys as jsc;
use serde_json::{json, Value};
#[cfg(target_os = "macos")]
use std::io::BufRead as _;
use std::io::Write as _;

/// The plugin-side half of `@cortex/plugin-api` v1: every method sends one call to the host and
/// returns its answer (as a Promise where 02 §10.4 has one); errors are `CortexPluginError`.
/// (`JavaScriptCore`: macOS only, D-079.)
#[cfg(target_os = "macos")]
const PRELUDE: &str = r#"(() => {
  class CortexPluginError extends Error {
    constructor(code, message) { super(message); this.code = code; this.name = "CortexPluginError"; }
  }
  const host = globalThis.__host;
  delete globalThis.__host;
  const call = (method, args) => {
    const r = JSON.parse(host(JSON.stringify({ method, args: args === undefined ? [] : args })));
    if (!r.ok) throw new CortexPluginError(r.code || "CX-PLUGIN-000", r.message || "failed");
    return r.value === undefined ? null : r.value;
  };
  const P = (m) => (...a) => new Promise((res, rej) => { try { res(call(m, a)); } catch (e) { rej(e); } });
  const commands = new Map(), tools = new Map(), importers = new Map(), tasks = [], handlers = {};
  const off = (f) => ({ dispose() { try { f(); } catch (e) {} } });
  const api = Object.freeze({
    version: "1",
    records: { get: P("records.get"), search: P("records.search"), list: P("records.list"), add: P("records.add") },
    notes: { get: P("notes.get"), list: P("notes.list"), create: P("notes.create"), update: P("notes.update") },
    memory: { lessons: P("memory.lessons"), decisions: P("memory.decisions"), directions: P("memory.directions"),
              deadEnds: P("memory.deadEnds"), recall: P("memory.recall") },
    graph: { entity: P("graph.entity"), facts: P("graph.facts"), neighbors: P("graph.neighbors") },
    fields: { suggest: P("fields.suggest") },
    commands: { register(c) { call("commands.register", [{ id: String(c.id), title: String(c.title) }]);
                              commands.set(String(c.id), c.run); return off(() => { commands.delete(String(c.id)); call("commands.unregister", [String(c.id)]); }); } },
    views: { register(v) { call("views.register", [{ id: String(v.id), title: String(v.title), html: String(v.html) }]); return off(() => {}); } },
    importers: { register(i) { call("importers.register", [{ id: String(i.id), title: String(i.title), extensions: i.extensions || [] }]);
                               importers.set(String(i.id), i.parse); return off(() => importers.delete(String(i.id))); } },
    mcp: { registerTool(t) { call("mcp.register", [{ name: String(t.name), description: String(t.description || ""), inputSchema: t.inputSchema || {} }]);
                             tools.set(String(t.name), t.handler); return off(() => tools.delete(String(t.name))); } },
    schedule: { every(minutes, task) { call("schedule.every", [minutes]); tasks.push(task); return off(() => {}); } },
    ai: { complete: P("ai.complete") },
    net: { fetch: P("net.fetch") },
    ui: { notify(m) { call("ui.notify", [String(m).slice(0, 120)]); }, confirm: P("ui.confirm") },
    events: { on(ev, h) { call("events.on", [ev]); (handlers[ev] = handlers[ev] || []).push(h); return off(() => {}); } },
  });
  const storage = Object.freeze({ get: P("storage.get"), set: P("storage.set"), delete: P("storage.delete"), keys: P("storage.keys") });
  const log = Object.freeze({ info: (m, f) => call("log", ["info", String(m), f || null]),
                              warn: (m, f) => call("log", ["warn", String(m), f || null]),
                              error: (m, f) => call("log", ["error", String(m), f || null]) });
  const settle = (p) => { globalThis.__result = { pending: true };
    Promise.resolve().then(p).then((v) => { globalThis.__result = { ok: true, value: v === undefined ? null : v }; },
      (e) => { globalThis.__result = { ok: false, code: (e && e.code) || null, error: String((e && e.message) || e) }; }); };
  globalThis.CortexPluginError = CortexPluginError;
  globalThis.__cortex = {
    activate(manifest) { settle(() => { const p = globalThis.__plugin;
      if (!p || typeof p.activate !== "function") throw new Error("the plugin has no activate()");
      return p.activate(Object.freeze({ manifest, api, storage, log })); }); },
    command(id, selection) { settle(() => { const run = commands.get(id);
      if (!run) throw new CortexPluginError("CX-PLUGIN-004", "unknown command " + id); return run({ selection }); }); },
    tool(name, input) { settle(() => { const h = tools.get(name);
      if (!h) throw new CortexPluginError("CX-PLUGIN-004", "unknown tool " + name); return h(input); }); },
    tick() { settle(async () => { for (const t of tasks) await t(); }); },
    result() { return JSON.stringify(globalThis.__result); },
  };
})();"#;

fn send(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

#[cfg(target_os = "macos")]
fn read_line() -> Option<Value> {
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => serde_json::from_str(&line).ok(),
    }
}

#[cfg(target_os = "macos")]
fn finish(ctx: &jsc::Context, started: Result<String, String>) {
    let v = match started {
        Err(e) => json!({"t": "done", "ok": false, "error": e}),
        Ok(_) => match ctx.eval("__cortex.result()") {
            Ok(r) => {
                let r: Value = serde_json::from_str(&r).unwrap_or(Value::Null);
                if r.get("pending").is_some() {
                    json!({"t": "done", "ok": false, "error": "the plugin's promise never settled"})
                } else {
                    let mut out = json!({"t": "done"});
                    if let (Some(o), Some(r)) = (out.as_object_mut(), r.as_object()) {
                        o.extend(r.clone());
                    }
                    out
                }
            }
            Err(e) => json!({"t": "done", "ok": false, "error": e}),
        },
    };
    send(&v);
}

/// What an attempt to reach outside the sandbox gave (`probe`, for the tests of the sandbox).
#[cfg(target_os = "macos")]
fn probe(op: &Value) -> Value {
    let mut out = json!({});
    if let Some(addr) = op.get("tcp").and_then(Value::as_str) {
        out["tcp"] = json!(std::net::TcpStream::connect(addr).map_or("denied", |_| "connected"));
    }
    if let Some(p) = op.get("read").and_then(Value::as_str) {
        out["read"] = json!(std::fs::read(p).map_or("denied", |_| "read"));
    }
    if let Some(p) = op.get("write").and_then(Value::as_str) {
        out["write"] = json!(std::fs::write(p, b"x").map_or("denied", |()| "written"));
    }
    if op.get("spawn").is_some() {
        out["spawn"] = json!(std::process::Command::new("/usr/bin/true")
            .status()
            .map_or("denied", |_| "spawned"));
    }
    out
}

/// The plugin process. Returns its exit code.
#[cfg(target_os = "macos")]
#[must_use]
pub fn run() -> i32 {
    let ctx = jsc::Context::new();
    // warm the engine before the sandbox closes (dates, numbers, JSON, Intl data are loaded now)
    let _ = ctx.eval("JSON.stringify({a:[1]}); new Date(0).toISOString(); (1234.5).toLocaleString(); 'a'.localeCompare('b'); [3,1].sort()");
    ctx.set_host(
        "__host",
        Box::new(|req: String| {
            let mut call: Value = serde_json::from_str(&req).unwrap_or(json!({}));
            call["t"] = json!("call");
            send(&call);
            read_line().map_or_else(
                || {
                    json!({"ok": false, "code": "CX-PLUGIN-000", "message": "host gone"})
                        .to_string()
                },
                |v| v.to_string(),
            )
        }),
    );
    if let Err(e) = ctx.eval(PRELUDE) {
        send(&json!({"t": "ready", "sandboxed": false, "error": e}));
        return 2;
    }
    if let Err(e) = jsc::sandbox_pure_computation() {
        // without the sandbox no plugin code is ever read
        send(&json!({"t": "ready", "sandboxed": false, "error": e}));
        return 3;
    }
    send(&json!({"t": "ready", "sandboxed": true, "pid": std::process::id()}));
    while let Some(op) = read_line() {
        let s = |k: &str| op.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match s("op").as_str() {
            "load" => {
                let started = ctx.eval(&s("code")).and_then(|_| {
                    ctx.eval(&format!(
                        "__cortex.activate({})",
                        op.get("manifest").cloned().unwrap_or(Value::Null)
                    ))
                });
                finish(&ctx, started);
            }
            "command" => {
                let sel = op.get("selection").cloned().unwrap_or(json!([]));
                finish(
                    &ctx,
                    ctx.eval(&format!("__cortex.command({}, {sel})", json!(s("id")))),
                );
            }
            "tool" => {
                let input = op.get("input").cloned().unwrap_or(Value::Null);
                finish(
                    &ctx,
                    ctx.eval(&format!("__cortex.tool({}, {input})", json!(s("name")))),
                );
            }
            "tick" => finish(&ctx, ctx.eval("__cortex.tick()")),
            "probe" => send(&json!({"t": "done", "ok": true, "value": probe(&op)})),
            "exit" => break,
            _ => send(&json!({"t": "done", "ok": false, "error": "unknown op"})),
        }
    }
    0
}

/// Without macOS there is no sandbox, so no plugin runs (D-079).
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn run() -> i32 {
    send(&json!({"t": "ready", "sandboxed": false, "error": "plugins run only on macOS"}));
    3
}
