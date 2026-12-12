//! Agent Ops (14 §2): a coding session as a role dashboard. Every tool call gets a role from the
//! enabled `tool_role_rules` (highest priority first; a rule matches when its tool name and its
//! pattern on the call's argument line both match, a missing part matches anything). Built-in rules
//! have priority 100 (deploy 90); the person's own rules above 100 win (14 test 9).
//!
//! The metric row: LATENCY (mean time from a person's message to the agent's first reply), TOKENS,
//! TOOL CALLS, CONTEXT (estimate: tokens since the session began, capped at 200,000), MEMORY
//! (lessons and notes CORTEX gave this session), STATUS (from the last event). The verification
//! matrix reads the result of every test, lint, typecheck and build command: an error result is a
//! failed run, anything else passed.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::if_not_else,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::map_unwrap_or,
    reason = "SQL rows read into tuples, answers built up from parts, paths compared as the transcript writes them"
)]

use super::{load, swarm, Call, Session};
use crate::error::Result;
use regex::Regex;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The six roles, in tile order.
pub const ROLES: [(&str, &str); 6] = [
    ("architect", "ARCHITECT · plan & split"),
    ("test_runner", "TEST RUNNER · checks"),
    ("version_control", "VERSION CONTROL · commits"),
    ("code_review", "CODE REVIEW · reading"),
    ("dependencies", "DEPENDENCIES · installs"),
    ("deploy", "DEPLOY · ship"),
];
/// Context window used for the estimate.
pub const CONTEXT_CAP: i64 = 200_000;
/// After this long without an event the status is IDLE.
pub const IDLE_AFTER: i64 = 120_000;

/// A role rule.
#[derive(Debug, Clone)]
pub struct RoleRule {
    /// `trr_…`
    pub id: String,
    /// Role.
    pub role: String,
    /// Tool name, if any.
    pub tool: Option<String>,
    /// Pattern on the argument line, if any.
    pub pattern: Option<Regex>,
    /// Priority.
    pub priority: i64,
}

/// The enabled rules, highest priority first (ties: own rules before built-in ones, then id).
pub fn rules(conn: &Connection) -> Result<Vec<RoleRule>> {
    let mut st = conn.prepare(
        "SELECT id, role, match_tool, match_pattern, priority FROM tool_role_rules WHERE enabled = 1
          ORDER BY priority DESC, builtin, id",
    )?;
    let rows: Vec<(String, String, Option<String>, Option<String>, i64)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, role, tool, pat, priority)| {
            let pattern = match pat {
                Some(p) => Some(Regex::new(&p).ok()?),
                None => None,
            };
            Some(RoleRule {
                id,
                role,
                tool,
                pattern,
                priority,
            })
        })
        .collect())
}

/// The role of a call, by the first rule that matches.
#[must_use]
pub fn role_of<'r>(rules: &'r [RoleRule], call: &Call) -> Option<&'r RoleRule> {
    rules.iter().find(|r| {
        r.tool.as_deref().is_none_or(|t| t == call.tool)
            && r.pattern.as_ref().is_none_or(|p| p.is_match(&call.arg))
    })
}

fn check_kind(cmd: &str) -> Option<&'static str> {
    let c = cmd.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| c.contains(x));
    if has(&[
        "cargo test",
        "cargo nextest",
        "pytest",
        "vitest",
        "jest",
        "go test",
        "swift test",
        "npm test",
        "npm run test",
        "pnpm test",
        "pnpm run test",
        "yarn test",
    ]) {
        Some("tests")
    } else if has(&[
        "clippy",
        "eslint",
        "ruff",
        "flake8",
        "prettier --check",
        "cargo fmt",
        "golangci-lint",
        "swiftlint",
        "npm run lint",
        "pnpm lint",
    ]) {
        Some("lint")
    } else if has(&["tsc", "mypy", "pyright", "cargo check", "go vet"]) {
        Some("typecheck")
    } else if has(&[
        "cargo build",
        "npm run build",
        "pnpm build",
        "pnpm run build",
        "go build",
        "swift build",
        "xcodebuild",
        "vite build",
        "make",
    ]) {
        Some("build")
    } else {
        None
    }
}

fn status_of(s: &Session, now: i64) -> &'static str {
    let Some(last) = s.recs.last() else {
        return "IDLE";
    };
    if now - last.at > IDLE_AFTER {
        return "IDLE";
    }
    if let Some(c) = s.calls.last().filter(|c| c.idx + 2 >= s.recs.len()) {
        if ["Edit", "MultiEdit", "Write", "NotebookEdit"].contains(&c.tool.as_str()) {
            return "EDITING";
        }
        if c.tool == "Bash" && check_kind(&c.arg).is_some() {
            return "TESTING";
        }
    }
    "THINKING"
}

/// The dashboard of one session at `now`.
#[allow(clippy::too_many_lines, reason = "one tile after the other")]
pub fn view(conn: &Connection, session: &str, now: i64) -> Result<Value> {
    let mut s = load(conn, session)?;
    // a file under an exclusion rule is not named (14 §1 Datenschutz)
    let ex = crate::exclude::RuleSet::load(conn)?;
    for i in 0..s.calls.len() {
        let t = s.calls[i].tool.as_str();
        let file_tool = swarm::READ_TOOLS.contains(&t)
            || swarm::EDIT_TOOLS.contains(&t)
            || swarm::WRITE_TOOLS.contains(&t);
        if file_tool && swarm::excluded(&ex, &s, &swarm::abs_of(&s, s.calls[i].arg.trim())) {
            s.calls[i].arg = "(excluded file)".into();
            s.calls[i].body.clear();
            s.calls[i].result = None;
        }
    }
    let rules = rules(conn)?;
    // metric row
    let mut waits = Vec::new();
    let mut asked: Option<i64> = None;
    for r in &s.recs {
        if r.speaker == "user" {
            asked = Some(r.at);
        } else if let Some(a) = asked.take() {
            // a reply stamped in the same instant as the question was written in one go (an
            // import, a replayed file): no wait was measured, so it is not a wait of 0 s (D-089)
            if r.at > a {
                waits.push(r.at - a);
            }
        }
    }
    let latency = if waits.is_empty() {
        None
    } else {
        Some(waits.iter().sum::<i64>() / i64::try_from(waits.len()).unwrap_or(1))
    };
    let tokens: i64 = s.recs.iter().map(|r| r.tokens).sum();
    let memory: i64 = conn.query_row(
        "SELECT count(*) FROM recall_items i JOIN recall_log l ON l.id = i.recall_id WHERE l.conv_key = ?1",
        [&s.conv_key],
        |r| r.get(0),
    )?;
    // roles
    let mut by_role: BTreeMap<&str, Vec<(&Call, &RoleRule)>> = BTreeMap::new();
    let mut roles_of_calls = Vec::new();
    for c in &s.calls {
        let r = role_of(&rules, c);
        roles_of_calls.push(json!({"at": c.at, "tool": c.tool, "arg": c.arg, "role": r.map(|r| r.role.clone()), "rule": r.map(|r| r.id.clone())}));
        if let Some(r) = r {
            by_role.entry(r.role.as_str()).or_default().push((c, r));
        }
    }
    let calls_of = |role: &str| by_role.get(role).cloned().unwrap_or_default();
    let mut tiles = Vec::new();
    for (i, (role, title)) in ROLES.iter().enumerate() {
        let calls = calls_of(role);
        let detail = match *role {
            "architect" => {
                let last = calls.iter().rev().find(|(c, _)| c.tool == "TodoWrite");
                let (total, done) = last.map_or((0, 0), |(c, _)| {
                    let t = c.arg.matches("\"content\"").count();
                    let d = c.arg.matches("\"completed\"").count();
                    (t, d)
                });
                json!({"subtasks": total, "done": done, "plans": calls.len()})
            }
            "test_runner" => {
                let runs: Vec<bool> = calls.iter().map(|(c, _)| !c.failed).collect();
                json!({"passed": runs.iter().filter(|x| **x).count(), "failed": runs.iter().filter(|x| !**x).count(), "sparkline": runs})
            }
            "version_control" => {
                let n = |w: &str| calls.iter().filter(|(c, _)| c.arg.contains(w)).count();
                json!({"commits": n("git commit"), "branches": n("checkout -b") + n("switch -c") + n("git branch "), "diffs": n("git diff")})
            }
            "code_review" => {
                let files: std::collections::BTreeSet<&str> =
                    calls.iter().map(|(c, _)| c.arg.as_str()).collect();
                let lines: usize = calls
                    .iter()
                    .filter_map(|(c, _)| c.result.as_ref())
                    .map(|r| r.lines().count())
                    .sum();
                json!({"files": files.len(), "lines": lines, "calls": calls.len()})
            }
            "dependencies" => {
                let pkgs: Vec<String> = calls
                    .iter()
                    .flat_map(|(c, _)| {
                        c.arg
                            .split_whitespace()
                            .skip_while(|w| !["install", "add", "i", "get"].contains(w))
                            .skip(1)
                            .filter(|w| !w.starts_with('-'))
                            .map(str::to_string)
                            .collect::<Vec<_>>()
                    })
                    .collect();
                json!({"installs": calls.len(), "packages": pkgs})
            }
            _ => {
                let ok = calls.iter().filter(|(c, _)| !c.failed).count();
                json!({"builds": calls.len(), "ok": ok, "failed": calls.len() - ok,
                       "last": calls.last().map(|(c, _)| if c.failed { "failed" } else { "ok" })})
            }
        };
        tiles.push(json!({"n": format!("{:02}", i + 1), "role": role, "title": title, "calls": calls.len(), "detail": detail}));
    }
    // terminal: the last shell command
    let terminal = s
        .calls
        .iter()
        .rev()
        .find(|c| c.tool == "Bash" || c.tool == "shell")
        .map(|c| json!({"command": c.arg, "at": c.at, "failed": c.failed}));
    // verification matrix: rows = check kinds, cells in time order
    let mut matrix: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for k in ["tests", "lint", "typecheck", "build"] {
        matrix.insert(k, Vec::new());
    }
    for c in s
        .calls
        .iter()
        .filter(|c| c.tool == "Bash" || c.tool == "shell")
    {
        if let Some(k) = check_kind(&c.arg) {
            if let Some(v) = matrix.get_mut(k) {
                v.push(json!({"at": c.at, "passed": !c.failed, "command": c.arg}));
            }
        }
    }
    // build pipeline: ten equal parts of the session, the role most used in each
    let span = (s.ended_at - s.started_at).max(1);
    let mut phases = vec![BTreeMap::<String, i64>::new(); 10];
    for (c, call) in s.calls.iter().zip(&roles_of_calls) {
        let i = usize::try_from(((c.at - s.started_at) * 10 / span).clamp(0, 9)).unwrap_or(0);
        if let Some(r) = call["role"].as_str() {
            *phases[i].entry(r.to_string()).or_default() += 1;
        }
    }
    let pipeline: Vec<Value> = phases
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let top = m.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)));
            json!({"part": i, "role": top.map(|t| t.0.clone()), "calls": m.values().sum::<i64>()})
        })
        .collect();
    let status = status_of(&s, now);
    Ok(json!({
        "session": s.id, "agent": s.agent, "headline": "BUILD AT THE SPEED OF THOUGHT.",
        "metrics": {
            "latency_ms": latency, "tokens": tokens, "tool_calls": s.calls.len(),
            "context": tokens.min(CONTEXT_CAP), "context_estimate": true, "memory": memory, "status": status,
        },
        "roles": tiles, "terminal": terminal, "verification": matrix, "pipeline": pipeline,
        "calls": roles_of_calls,
    }))
}

/// Add an own role rule (priority above 100 overrides the built-in ones).
pub fn add_rule(
    conn: &Connection,
    role: &str,
    tool: Option<&str>,
    pattern: Option<&str>,
    priority: i64,
    now: i64,
) -> Result<String> {
    if let Some(p) = pattern {
        Regex::new(p).map_err(|e| crate::Error::Invalid(format!("pattern: {e}")))?;
    }
    let id = crate::ids::new_id("trr");
    conn.execute(
        "INSERT INTO tool_role_rules(id, role, match_tool, match_pattern, priority, builtin, enabled, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, 1, ?6)",
        params![id, role, tool, pattern, priority, now],
    )?;
    Ok(id)
}
