//! Memory of the CORTEX process family (20 §1, §3.7), read the way `scripts/ram_family.py` reads
//! it: `phys_footprint` (`proc_pid_rusage`) — the number Activity Monitor shows as "Memory" — of
//!
//! * the service itself,
//! * the app (`cortex-app`) started on the same record folder,
//! * the WebKit helpers that app is responsible for (WebContent, GPU, Networking),
//! * every `cortex mcp` bridge of that folder,
//!
//! compared with the budgets of 20 §2. Model runners of other programs (Ollama, LM Studio,
//! llama.cpp) are listed apart and never counted. Nothing is stored; only names and paths of
//! processes are looked at, and only arguments of our own programs are read.

// every unsafe call of the service lives under `src/ffi/` (spec 01 §4.3)
#[path = "ffi/mem_sys.rs"]
pub mod sys;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MIB: u64 = 1024 * 1024;

/// A budget of 20 §2.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// Short name (the scenario names of `scripts/ramcheck.mjs`).
    pub id: &'static str,
    /// What it is about.
    pub what: &'static str,
    /// The limit in MiB.
    pub limit_mib: u64,
    /// `rest` (value after 10 s of rest), `peak` (highest value), `each` (per process) or
    /// `growth` (on top of the rest value).
    pub kind: &'static str,
    /// Whether the service can compare it by itself (the others are measured by `ramcheck`).
    pub checked_here: bool,
}

/// The budgets of 20 §2, in the order of the spec.
pub const BUDGETS: &[Budget] = &[
    Budget {
        id: "background",
        what: "Background: window closed, service only",
        limit_mib: 45,
        kind: "rest",
        checked_here: true,
    },
    Budget {
        id: "mcp",
        what: "Each `cortex mcp` bridge",
        limit_mib: 4,
        kind: "each",
        checked_here: true,
    },
    Budget {
        id: "idle",
        what: "Window open, brain at rest",
        limit_mib: 220,
        kind: "rest",
        checked_here: true,
    },
    Budget {
        id: "load",
        what: "Window open, full load (morph, shockwave, search, panels)",
        limit_mib: 300,
        kind: "peak",
        checked_here: true,
    },
    Budget {
        id: "hidden",
        what: "Window minimised, covered or screen off (after 5 s)",
        limit_mib: 130,
        kind: "rest",
        checked_here: false,
    },
    Budget {
        id: "million",
        what: "Record with 1,000,000 entries, brain at rest",
        limit_mib: 320,
        kind: "rest",
        checked_here: false,
    },
    Budget {
        id: "import",
        what: "Import of a 1 GB export: service above its rest value",
        limit_mib: 200,
        kind: "growth",
        checked_here: false,
    },
    Budget {
        id: "embed",
        what: "Embedding job: above the rest value, back after 60 s",
        limit_mib: 70,
        kind: "growth",
        checked_here: false,
    },
    // spec 22 §5: "Eingebaute KI arbeitet: + Modelldatei + ≤ 350 MB", 60 s after the job back at
    // rest (the model file is mapped from the disk; macOS may drop its pages, they are not counted)
    Budget {
        id: "builtin_job",
        what: "Built-in AI working: model file + up to this, back after 60 s",
        limit_mib: 350,
        kind: "growth",
        checked_here: false,
    },
];

fn budget(id: &str) -> u64 {
    BUDGETS
        .iter()
        .find(|b| b.id == id)
        .map_or(0, |b| b.limit_mib * MIB)
}

/// One process of the family.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Proc {
    /// Process id.
    pub pid: i32,
    /// `service` | `app` | `web_content` | `web_gpu` | `web_network` | `mcp` | `builtin` (as
    /// `ram_family.py`).
    pub role: &'static str,
    /// Name of the program.
    pub name: String,
    /// `phys_footprint` in bytes.
    pub bytes: u64,
}

/// A process as the system lists it; arguments and environment are read only when asked.
pub trait Listing {
    /// Every process id.
    fn pids(&self) -> Vec<i32>;
    /// Path of the program.
    fn path(&self, pid: i32) -> Option<String>;
    /// Arguments and environment (our own programs only).
    fn command(&self, pid: i32) -> Option<(Vec<String>, Vec<String>)>;
    /// The process responsible for it.
    fn responsible(&self, pid: i32) -> Option<i32>;
    /// `phys_footprint` in bytes.
    fn footprint(&self, pid: i32) -> Option<u64>;
}

/// The running system.
#[derive(Debug, Clone, Copy)]
pub struct System;

impl Listing for System {
    fn pids(&self) -> Vec<i32> {
        sys::pids()
    }
    fn path(&self, pid: i32) -> Option<String> {
        sys::path(pid)
    }
    fn command(&self, pid: i32) -> Option<(Vec<String>, Vec<String>)> {
        sys::command(pid)
    }
    fn responsible(&self, pid: i32) -> Option<i32> {
        sys::responsible(pid)
    }
    fn footprint(&self, pid: i32) -> Option<u64> {
        sys::footprint(pid)
    }
}

/// The switch of the system allocator that makes it hand freed pages back to the system
/// (20 §3.2 "active return of free pages"). It is read once, when a process starts. Measured on the
/// 100,000-entry demo record (docs/RAM.md): after an import the service holds 13 MB with it and
/// 38–47 MB without; after a busy window 6–20 MB against 21–62 MB. It costs speed: the same import
/// takes 34 s instead of 24 s (it took 47 s before statements were kept prepared). Setting the
/// variable to `0` before starting the service keeps the default mode.
pub const ALLOCATOR_SWITCH: &str = "MallocSpaceEfficient";

/// Start this program again in place (same process id, same arguments) with the allocator's
/// space-saving mode on, unless the mode was already chosen by whoever started it. Called first
/// thing by `cortex daemon`; when the restart is not possible the service runs as it is.
pub fn restart_with_space_saving_allocator() {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        if std::env::var_os(ALLOCATOR_SWITCH).is_some() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        // `exec` only comes back when it failed
        let _failed = std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .env(ALLOCATOR_SWITCH, "1")
            .exec();
    }
}

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The record folder a program of ours was started on: `--home`, else `CORTEX_HOME`, else the
/// default folder under that process's `HOME`.
fn home_of(args: &[String], env: &[String]) -> Option<PathBuf> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--home" {
            return it.next().map(PathBuf::from);
        }
        if let Some(v) = a.strip_prefix("--home=") {
            return Some(PathBuf::from(v));
        }
    }
    let var = |k: &str| {
        env.iter()
            .find_map(|e| e.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
    };
    if let Some(h) = var("CORTEX_HOME") {
        return Some(PathBuf::from(h));
    }
    var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/CORTEX"))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Is this program the app? The development binary is `cortex-app`; a bundle starts it from
/// `…/CORTEX.app/Contents/MacOS/`.
fn is_app(path: &str) -> bool {
    let name = file_name(path);
    name == "cortex-app" || (path.contains("/CORTEX.app/Contents/MacOS/") && name == "CORTEX")
}

/// Model runners of other programs, listed apart (20 §2 last paragraph, §3.7).
fn is_external_model(path: &str) -> bool {
    let name = file_name(path).to_lowercase();
    name.starts_with("ollama")
        || name.starts_with("llama-server")
        || name.starts_with("lm studio")
        || name == "lms"
        || path.contains("/LM Studio.app/")
        || path.contains("/Ollama.app/")
}

/// The family of the service `me` on the record folder `home`, largest first.
pub fn family(sys: &impl Listing, home: &Path, me: i32) -> Vec<Proc> {
    let ours = real(home);
    let same_home = |pid: i32| {
        sys.command(pid)
            .and_then(|(args, env)| home_of(&args, &env).map(|h| (args, real(&h))))
            .filter(|(_, h)| *h == ours)
            .map(|(args, _)| args)
    };
    let mut found: Vec<(i32, &'static str, String)> = Vec::new();
    let mut apps: Vec<i32> = Vec::new();
    let mut webkit: Vec<(i32, String)> = Vec::new();
    for pid in sys.pids() {
        let Some(path) = sys.path(pid) else { continue };
        let name = file_name(&path).to_string();
        if pid == me {
            found.push((pid, "service", name));
        } else if name == "cortex" {
            let Some(args) = same_home(pid) else { continue };
            if args.iter().any(|a| a == "mcp") {
                found.push((pid, "mcp", name));
            } else if args.iter().any(|a| a == "daemon") {
                found.push((pid, "service", name));
            }
        } else if is_app(&path) {
            if same_home(pid).is_some() {
                apps.push(pid);
                found.push((pid, "app", name));
            }
        } else if path.contains("com.apple.WebKit.") {
            webkit.push((pid, name));
        }
    }
    if !apps.is_empty() {
        // the helpers are children of launchd, not of the app: the responsible process names it
        for (pid, name) in webkit {
            if sys.responsible(pid).is_some_and(|r| apps.contains(&r)) {
                let role = if name.contains("WebContent") {
                    "web_content"
                } else if name.contains(".GPU") {
                    "web_gpu"
                } else {
                    "web_network"
                };
                found.push((pid, role, name));
            }
        }
    }
    let mut out: Vec<Proc> = found
        .into_iter()
        .filter_map(|(pid, role, name)| {
            sys.footprint(pid).map(|bytes| Proc {
                pid,
                role,
                name,
                bytes,
            })
        })
        .collect();
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.pid.cmp(&b.pid)));
    out
}

/// Model runners of other programs with their footprint, largest first. Never part of the total.
pub fn external_models(sys: &impl Listing) -> Vec<Value> {
    let mut out: Vec<(u64, Value)> = sys
        .pids()
        .into_iter()
        .filter_map(|pid| {
            let path = sys.path(pid)?;
            if !is_external_model(&path) {
                return None;
            }
            let bytes = sys.footprint(pid)?;
            Some((
                bytes,
                json!({"pid": pid, "name": file_name(&path), "bytes": bytes}),
            ))
        })
        .collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.0));
    out.into_iter().map(|(_, v)| v).collect()
}

/// Compare a family with the budgets of 20 §2.
///
/// Without a WebView the family is in the background (45 MiB); with a window the peak budget
/// (300 MiB) is the hard line and the rest budget (220 MiB) is reported as `over_at_rest`, because
/// the service cannot see whether the brain is at rest. Every bridge adds its 4 MiB to the line
/// and is also checked on its own. The cause named for an overrun is the largest process.
#[must_use]
pub fn assess(processes: &[Proc]) -> Value {
    let total: u64 = processes.iter().map(|p| p.bytes).sum();
    let window = processes.iter().any(|p| p.role == "web_content");
    let bridges: Vec<&Proc> = processes.iter().filter(|p| p.role == "mcp").collect();
    // the built-in AI's helper runs only during a job and brings its own budget (spec 22 §5)
    let builtin = processes.iter().any(|p| p.role == "builtin");
    let extra =
        bridges.len() as u64 * budget("mcp") + if builtin { budget("builtin_job") } else { 0 };
    let state = if window { "window" } else { "background" };
    let line = if window {
        budget("load")
    } else {
        budget("background")
    } + extra;
    let largest = processes.iter().max_by_key(|p| p.bytes);
    let mut over: Vec<Value> = Vec::new();
    if total > line {
        over.push(json!({
            "budget": if window { "load" } else { "background" },
            "limit_bytes": line,
            "used_bytes": total,
            "by_bytes": total - line,
            "cause": largest,
        }));
    }
    for b in &bridges {
        if b.bytes > budget("mcp") {
            over.push(json!({
                "budget": "mcp",
                "limit_bytes": budget("mcp"),
                "used_bytes": b.bytes,
                "by_bytes": b.bytes - budget("mcp"),
                "cause": b,
            }));
        }
    }
    let rest_line = budget("idle") + extra;
    json!({
        "measured": "phys_footprint",
        "state": state,
        "total_bytes": total,
        "limit_bytes": line,
        "processes": processes,
        "over": over,
        "over_at_rest": window && total > rest_line,
        "rest_limit_bytes": if window { Value::from(rest_line) } else { Value::Null },
        "budgets": BUDGETS.iter().map(|b| json!({
            "id": b.id, "what": b.what, "limit_bytes": b.limit_mib * MIB, "kind": b.kind,
            "checked_here": b.checked_here,
        })).collect::<Vec<_>>(),
    })
}

fn mib(bytes: u64) -> String {
    #[allow(
        clippy::cast_precision_loss,
        reason = "a footprint shown in MiB with one decimal"
    )]
    let v = bytes as f64 / MIB as f64;
    if v >= 100.0 {
        format!("{v:.0} MB")
    } else {
        format!("{v:.1} MB")
    }
}

fn role_label(role: &str) -> &'static str {
    match role {
        "service" => "service",
        "app" => "app",
        "web_content" => "WebContent",
        "web_gpu" => "WebKit GPU",
        "web_network" => "WebKit Network",
        "mcp" => "MCP bridge",
        _ => "process",
    }
}

/// The memory part of `cortex doctor` as text, from the answer of `GET /api/memory`.
#[must_use]
pub fn doctor_text(v: &Value) -> String {
    let n = |p: &str| v.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    let mut s = String::from("Memory (phys_footprint, as Activity Monitor shows it)\n");
    for p in v["processes"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "  {:<15} pid {:<7} {:>9}\n",
            role_label(p["role"].as_str().unwrap_or("")),
            p["pid"],
            mib(p["bytes"].as_u64().unwrap_or(0)),
        ));
    }
    let state = if v["state"] == "window" {
        "window open, peak"
    } else {
        "background"
    };
    s.push_str(&format!(
        "  total {:>33}   budget {} ({state})\n",
        mib(n("/total_bytes")),
        mib(n("/limit_bytes")),
    ));
    let over = v["over"].as_array().cloned().unwrap_or_default();
    for o in &over {
        let what = BUDGETS
            .iter()
            .find(|b| Some(b.id) == o["budget"].as_str())
            .map_or("budget", |b| b.what);
        s.push_str(&format!(
            "  OVER  {what}: {} used, {} allowed, {} too much — largest: {} (pid {}) with {}\n",
            mib(o["used_bytes"].as_u64().unwrap_or(0)),
            mib(o["limit_bytes"].as_u64().unwrap_or(0)),
            mib(o["by_bytes"].as_u64().unwrap_or(0)),
            role_label(o["cause"]["role"].as_str().unwrap_or("")),
            o["cause"]["pid"],
            mib(o["cause"]["bytes"].as_u64().unwrap_or(0)),
        ));
    }
    if over.is_empty() {
        if v["over_at_rest"] == true {
            s.push_str(&format!(
                "  ok for a window under load; at rest the budget is {} — over if the brain is at rest now\n",
                mib(n("/rest_limit_bytes")),
            ));
        } else {
            s.push_str("  ok  within the budget\n");
        }
    }
    match v["external_models"].as_array() {
        Some(list) if !list.is_empty() => {
            for m in list {
                s.push_str(&format!(
                    "  not counted: {} (pid {}) {}\n",
                    m["name"].as_str().unwrap_or("model"),
                    m["pid"],
                    mib(m["bytes"].as_u64().unwrap_or(0)),
                ));
            }
        }
        _ => {}
    }
    let level = v["service"]["pressure"].as_str().unwrap_or("normal");
    if level != "normal" {
        s.push_str(&format!(
            "  memory pressure: {level}{}\n",
            if v["service"]["jobs_held"] == true {
                " — background jobs wait"
            } else {
                ""
            }
        ));
    }
    s.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// An invented process table.
    struct Fake {
        rows: Vec<Row>,
        responsible: HashMap<i32, i32>,
    }

    /// pid, program path, arguments, environment, footprint
    type Row = (i32, &'static str, Vec<&'static str>, Vec<&'static str>, u64);

    impl Listing for Fake {
        fn pids(&self) -> Vec<i32> {
            self.rows.iter().map(|r| r.0).collect()
        }
        fn path(&self, pid: i32) -> Option<String> {
            self.rows
                .iter()
                .find(|r| r.0 == pid)
                .map(|r| r.1.to_string())
        }
        fn command(&self, pid: i32) -> Option<(Vec<String>, Vec<String>)> {
            let own = |v: &Vec<&str>| v.iter().map(ToString::to_string).collect();
            self.rows
                .iter()
                .find(|r| r.0 == pid)
                .map(|r| (own(&r.2), own(&r.3)))
        }
        fn responsible(&self, pid: i32) -> Option<i32> {
            self.responsible.get(&pid).copied()
        }
        fn footprint(&self, pid: i32) -> Option<u64> {
            self.rows.iter().find(|r| r.0 == pid).map(|r| r.4)
        }
    }

    const WEB: &str = "/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent";
    const GPU: &str = "/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU";
    const NET: &str = "/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.Networking.xpc/Contents/MacOS/com.apple.WebKit.Networking";

    fn table() -> Fake {
        let rows: Vec<Row> = vec![
            (
                10,
                "/b/cortex",
                vec!["cortex", "daemon"],
                vec!["CORTEX_HOME=/r/a"],
                16 * MIB,
            ),
            // another record folder: not ours
            (
                11,
                "/b/cortex",
                vec!["cortex", "daemon"],
                vec!["CORTEX_HOME=/r/b"],
                99 * MIB,
            ),
            (
                12,
                "/b/cortex",
                vec!["cortex", "--home", "/r/a", "mcp"],
                vec![],
                3 * MIB,
            ),
            (
                13,
                "/b/cortex",
                vec!["cortex", "mcp"],
                vec!["CORTEX_HOME=/r/b"],
                3 * MIB,
            ),
            (
                20,
                "/b/cortex-app",
                vec!["cortex-app"],
                vec!["CORTEX_HOME=/r/a"],
                40 * MIB,
            ),
            (
                21,
                "/b/cortex-app",
                vec!["cortex-app"],
                vec!["CORTEX_HOME=/r/b"],
                41 * MIB,
            ),
            (30, WEB, vec![], vec![], 120 * MIB),
            (31, GPU, vec![], vec![], 60 * MIB),
            (32, NET, vec![], vec![], 8 * MIB),
            // the web view of another app (a browser): never ours
            (33, WEB, vec![], vec![], 900 * MIB),
            (34, WEB, vec![], vec![], 300 * MIB),
            (
                40,
                "/Applications/Ollama.app/Contents/Resources/ollama",
                vec![],
                vec![],
                5000 * MIB,
            ),
            (41, "/usr/bin/vim", vec!["vim", "cortex"], vec![], 9 * MIB),
        ];
        Fake {
            rows,
            responsible: HashMap::from([(30, 20), (31, 20), (32, 20), (33, 777), (34, 21)]),
        }
    }

    #[test]
    fn the_family_is_the_service_its_app_the_apps_helpers_and_its_bridges() {
        let fam = family(&table(), Path::new("/r/a"), 10);
        let got: Vec<(i32, &str)> = fam.iter().map(|p| (p.pid, p.role)).collect();
        assert_eq!(
            got,
            vec![
                (30, "web_content"),
                (31, "web_gpu"),
                (20, "app"),
                (10, "service"),
                (32, "web_network"),
                (12, "mcp")
            ]
        );
        assert_eq!(fam.iter().map(|p| p.bytes).sum::<u64>(), 247 * MIB);
    }

    #[test]
    fn without_an_app_no_web_view_belongs_to_the_family() {
        let mut t = table();
        t.rows.retain(|r| r.0 != 20);
        let fam = family(&t, Path::new("/r/a"), 10);
        assert_eq!(
            fam.iter().map(|p| p.role).collect::<Vec<_>>(),
            vec!["service", "mcp"]
        );
    }

    #[test]
    fn the_record_folder_comes_from_the_flag_then_the_variable_then_the_default() {
        let s = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            home_of(
                &s(&["cortex", "--home", "/x y", "daemon"]),
                &s(&["CORTEX_HOME=/z"])
            ),
            Some(PathBuf::from("/x y"))
        );
        assert_eq!(
            home_of(&s(&["cortex", "--home=/q", "daemon"]), &[]),
            Some(PathBuf::from("/q"))
        );
        assert_eq!(
            home_of(&s(&["cortex", "daemon"]), &s(&["A=1", "CORTEX_HOME=/z"])),
            Some(PathBuf::from("/z"))
        );
        assert_eq!(
            home_of(&s(&["cortex", "daemon"]), &s(&["HOME=/Users/u"])),
            Some(PathBuf::from("/Users/u/Library/Application Support/CORTEX"))
        );
        assert_eq!(home_of(&s(&["cortex"]), &s(&["CORTEX_HOME_X=/no"])), None);
    }

    #[test]
    fn external_models_are_listed_apart() {
        let m = external_models(&table());
        assert_eq!(m.len(), 1);
        assert_eq!(m[0]["name"], "ollama");
        assert_eq!(m[0]["bytes"], 5000 * MIB);
        assert!(is_external_model("/usr/local/bin/llama-server"));
        assert!(is_external_model(
            "/Applications/LM Studio.app/Contents/MacOS/LM Studio"
        ));
        assert!(!is_external_model("/usr/bin/vim"));
    }

    fn proc(pid: i32, role: &'static str, mib: u64) -> Proc {
        Proc {
            pid,
            role,
            name: role.to_string(),
            bytes: mib * MIB,
        }
    }

    #[test]
    fn background_is_held_against_45_mb_and_names_the_cause() {
        let ok = assess(&[proc(1, "service", 16)]);
        assert_eq!(ok["state"], "background");
        assert_eq!(ok["limit_bytes"], 45 * MIB);
        assert_eq!(ok["over"].as_array().unwrap().len(), 0);
        assert!(doctor_text(&ok).contains("ok  within the budget"));

        let over = assess(&[proc(1, "service", 168)]);
        let o = &over["over"][0];
        assert_eq!(o["budget"], "background");
        assert_eq!(o["by_bytes"], 123 * MIB);
        assert_eq!(o["cause"]["pid"], 1);
        let text = doctor_text(&over);
        assert!(text.contains("OVER"), "{text}");
        assert!(
            text.contains("largest: service (pid 1) with 168 MB"),
            "{text}"
        );
    }

    #[test]
    fn each_bridge_adds_its_4_mb_and_is_checked_alone() {
        let v = assess(&[proc(1, "service", 40), proc(2, "mcp", 3), proc(3, "mcp", 9)]);
        // 45 + 2 × 4 = 53 allowed, 52 used: the total holds, the fat bridge does not
        assert_eq!(v["limit_bytes"], 53 * MIB);
        let over = v["over"].as_array().unwrap();
        assert_eq!(over.len(), 1);
        assert_eq!(over[0]["budget"], "mcp");
        assert_eq!(over[0]["cause"]["pid"], 3);
        assert!(doctor_text(&v).contains("largest: MCP bridge (pid 3)"));
    }

    #[test]
    fn a_window_is_held_against_the_peak_and_flagged_above_the_rest_budget() {
        let fam = [
            proc(1, "service", 20),
            proc(2, "app", 40),
            proc(3, "web_content", 150),
            proc(4, "web_gpu", 60),
        ];
        let v = assess(&fam);
        assert_eq!(v["state"], "window");
        assert_eq!(v["limit_bytes"], 300 * MIB);
        assert_eq!(v["over"].as_array().unwrap().len(), 0);
        assert_eq!(v["over_at_rest"], true); // 270 > 220
        assert!(doctor_text(&v).contains("at rest the budget is 220 MB"));

        let mut big = fam.to_vec();
        big[2].bytes = 313 * MIB;
        let v = assess(&big);
        assert_eq!(v["over"][0]["budget"], "load");
        assert_eq!(v["over"][0]["cause"]["role"], "web_content");
        assert!(doctor_text(&v).contains("largest: WebContent (pid 3) with 313 MB"));
    }

    #[test]
    fn the_budgets_are_those_of_the_spec() {
        let b: Vec<(&str, u64)> = BUDGETS.iter().map(|b| (b.id, b.limit_mib)).collect();
        assert_eq!(
            b,
            vec![
                ("background", 45),
                ("mcp", 4),
                ("idle", 220),
                ("load", 300),
                ("hidden", 130),
                ("million", 320),
                ("import", 200),
                ("embed", 70),
                ("builtin_job", 350)
            ]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_running_system_can_be_listed() {
        let me = i32::try_from(std::process::id()).unwrap();
        // this test process stands in for the service: it is always part of its own family
        let fam = family(&System, Path::new("/nonexistent/record"), me);
        assert_eq!(fam.len(), 1);
        assert_eq!(fam[0].role, "service");
        assert!(fam[0].bytes > 0);
    }
}
