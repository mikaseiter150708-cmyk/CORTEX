//! Code Swarm (14 §1): the files of a coding session as cards — reads, edits, creates, deletes,
//! lines read and changed — with sequence edges (touched one after the other) and import edges, a
//! timeline for scrubbing, the conversation passage before each access, and a mark on cards that a
//! lesson or dead end speaks about. The same data feeds the view, `session_swarm` (MCP) and
//! `cortex swarm`; [`refresh`] keeps `session_files` / `session_file_edges` filled.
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

use super::{imports, load, Session};
use crate::error::Result;
use crate::exclude::{Candidate, ConvFacts, RuleSet};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What a call did to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Read.
    Read,
    /// Edited.
    Edit,
    /// Created (first written in this session).
    Create,
    /// Deleted.
    Delete,
}

/// One access, in time order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Access {
    /// Path (relative to the session's folder when inside it).
    pub path: String,
    /// What happened.
    pub op: Op,
    /// ms.
    pub at: i64,
    /// The call's record.
    pub record: String,
    /// Lines read (Read) or changed (Edit, Write).
    pub lines: i64,
    /// The changed text as the transcript holds it (first 400 characters), only for edits.
    pub excerpt: Option<String>,
    /// The last thing the person or the agent said before it ("why was this changed?").
    pub before: Option<Value>,
}

/// Tools that read a file.
pub const READ_TOOLS: &[&str] = &["Read", "read_file", "view", "View", "NotebookRead", "read"];
/// Tools that change a file.
pub const EDIT_TOOLS: &[&str] = &[
    "Edit",
    "MultiEdit",
    "NotebookEdit",
    "edit",
    "replace",
    "str_replace",
    "str_replace_editor",
    "apply_patch",
    "edit_file",
];
/// Tools that write a whole file.
pub const WRITE_TOOLS: &[&str] = &["Write", "write_file", "create_file", "write"];

fn rel(s: &Session, path: &str) -> String {
    let p = imports::normalize(path.trim());
    if let Some(cwd) = &s.cwd {
        if let Some(r) = p.strip_prefix(&format!("{cwd}/")) {
            return r.to_string();
        }
    }
    p
}

fn lines(s: &str) -> i64 {
    i64::try_from(s.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(i64::MAX)
}

/// Is this file under an exclusion rule?
#[must_use]
pub fn excluded(rules: &RuleSet, s: &Session, abs: &str) -> bool {
    if rules.is_empty() {
        return false;
    }
    let facts = ConvFacts {
        source: s.source_kind.clone(),
        paths: vec![abs.to_string()],
        ..ConvFacts::default()
    };
    let c = Candidate {
        conv: &facts,
        speaker: "machine",
        sender: None,
        text: "",
        at_ms: None,
        tags: &[],
        app: None,
        lang: None,
    };
    !rules.judge(&c).is_clear()
}

/// The absolute path of a session path.
#[must_use]
pub fn abs_of(s: &Session, p: &str) -> String {
    if p.starts_with('/') {
        p.to_string()
    } else {
        s.cwd
            .as_ref()
            .map_or_else(|| p.to_string(), |c| format!("{c}/{p}"))
    }
}

/// Every file access of a session, in order; files under an exclusion rule are left out. Also the
/// text the transcript holds per file (for the import analysis).
pub fn accesses(conn: &Connection, s: &Session) -> Result<(Vec<Access>, BTreeMap<String, String>)> {
    let rules = RuleSet::load(conn)?;
    let mut out = Vec::new();
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut last_said: Option<Value> = None;
    let mut ci = 0usize;
    for (i, r) in s.recs.iter().enumerate() {
        if r.speaker == "user" || r.speaker == "assistant" {
            let t: String = r.text.chars().take(300).collect();
            last_said = Some(json!({"record": r.id, "speaker": r.speaker, "text": t, "at": r.at}));
            continue;
        }
        let Some(call) = s.calls.get(ci).filter(|c| c.idx == i) else {
            continue;
        };
        ci += 1;
        let tool = call.tool.as_str();
        let mut push = |path: String, op: Op, lines_n: i64, excerpt: Option<String>| {
            if path.is_empty() || excluded(&rules, s, &abs_of(s, &path)) {
                return;
            }
            out.push(Access {
                path,
                op,
                at: call.at,
                record: r.id.clone(),
                lines: lines_n,
                excerpt,
                before: last_said.clone(),
            });
        };
        if READ_TOOLS.contains(&tool) {
            let p = rel(s, &call.arg);
            let res = call.result.clone().unwrap_or_default();
            if !call.failed && !res.is_empty() {
                texts.insert(p.clone(), res.clone());
            }
            seen.insert(p.clone());
            push(p, Op::Read, if call.failed { 0 } else { lines(&res) }, None);
        } else if EDIT_TOOLS.contains(&tool) || WRITE_TOOLS.contains(&tool) {
            let p = rel(s, &call.arg);
            let op = if WRITE_TOOLS.contains(&tool) && !seen.contains(&p) {
                Op::Create
            } else {
                Op::Edit
            };
            if !call.body.is_empty() {
                let e = texts.entry(p.clone()).or_default();
                if op == Op::Create {
                    e.clone_from(&call.body);
                } else {
                    e.push('\n');
                    e.push_str(&call.body);
                }
            }
            seen.insert(p.clone());
            let ex: String = call.body.chars().take(400).collect();
            push(p, op, lines(&call.body), (!ex.is_empty()).then_some(ex));
        } else if tool == "Bash" || tool == "shell" || tool == "run_shell_command" {
            // `rm a b`: deletes of files the session knows
            let cmd = call.arg.as_str();
            for part in cmd.split(['&', ';', '|']) {
                let w: Vec<&str> = part.split_whitespace().collect();
                if w.first() == Some(&"rm")
                    || (w.first() == Some(&"git") && w.get(1) == Some(&"rm"))
                {
                    for a in w
                        .iter()
                        .skip(1)
                        .filter(|a| !a.starts_with('-') && **a != "rm")
                    {
                        let p = rel(s, a);
                        if seen.contains(&p) {
                            push(p, Op::Delete, 0, None);
                        }
                    }
                }
            }
        }
    }
    Ok((out, texts))
}

/// One card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    /// Path.
    pub path: String,
    /// Reads.
    pub reads: i64,
    /// Edits.
    pub edits: i64,
    /// Creates.
    pub creates: i64,
    /// Deletes.
    pub deletes: i64,
    /// Lines read.
    pub lines_read: i64,
    /// Lines changed.
    pub lines_changed: i64,
    /// First access.
    pub first_at: i64,
    /// Last access.
    pub last_at: i64,
    /// Accesses (the card's size).
    pub accesses: i64,
    /// In the agent's context now (one of the last eight files read or edited).
    pub in_context: bool,
    /// Lessons and dead ends about this file: `{id, rule}`.
    pub marks: Vec<Value>,
}

/// One edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edge {
    /// From.
    pub from: String,
    /// To.
    pub to: String,
    /// `sequence` or `import`.
    pub kind: &'static str,
    /// How often.
    pub weight: i64,
}

/// Files and edges of the accesses up to `until` (all when `None`).
#[must_use]
pub fn aggregate(
    acc: &[Access],
    texts: &BTreeMap<String, String>,
    until: Option<i64>,
) -> (Vec<Card>, Vec<Edge>) {
    let acc: Vec<&Access> = acc
        .iter()
        .filter(|a| until.is_none_or(|u| a.at <= u))
        .collect();
    let mut cards: BTreeMap<String, Card> = BTreeMap::new();
    for a in &acc {
        let c = cards.entry(a.path.clone()).or_insert_with(|| Card {
            path: a.path.clone(),
            reads: 0,
            edits: 0,
            creates: 0,
            deletes: 0,
            lines_read: 0,
            lines_changed: 0,
            first_at: a.at,
            last_at: a.at,
            accesses: 0,
            in_context: false,
            marks: Vec::new(),
        });
        match a.op {
            Op::Read => {
                c.reads += 1;
                c.lines_read += a.lines;
            }
            Op::Edit => {
                c.edits += 1;
                c.lines_changed += a.lines;
            }
            Op::Create => {
                c.creates += 1;
                c.lines_changed += a.lines;
            }
            Op::Delete => c.deletes += 1,
        }
        c.accesses += 1;
        c.first_at = c.first_at.min(a.at);
        c.last_at = c.last_at.max(a.at);
    }
    let mut recent: Vec<&str> = Vec::new();
    for a in acc.iter().rev() {
        if a.op != Op::Delete && !recent.contains(&a.path.as_str()) {
            recent.push(&a.path);
        }
        if recent.len() >= 8 {
            break;
        }
    }
    for p in recent {
        if let Some(c) = cards.get_mut(p) {
            c.in_context = true;
        }
    }
    let mut edges: BTreeMap<(String, String, &'static str), i64> = BTreeMap::new();
    for w in acc.windows(2) {
        if w[0].path != w[1].path {
            *edges
                .entry((w[0].path.clone(), w[1].path.clone(), "sequence"))
                .or_default() += 1;
        }
    }
    let files: BTreeSet<String> = cards.keys().cloned().collect();
    for f in &files {
        if let Some(t) = texts.get(f) {
            for to in imports::resolve(f, t, &files) {
                edges.insert((f.clone(), to, "import"), 1);
            }
        }
    }
    let edges = edges
        .into_iter()
        .map(|((from, to, kind), weight)| Edge {
            from,
            to,
            kind,
            weight,
        })
        .collect();
    (cards.into_values().collect(), edges)
}

/// Lessons and dead ends that name a file (its name with extension in the rule, the situations,
/// the triggers or the tool patterns).
fn marks(conn: &Connection, cards: &mut [Card]) -> Result<()> {
    let mut st = conn.prepare(
        "SELECT id, rule, title || ' ' || rule || ' ' || applies_when || ' ' || never_when || ' ' || triggers || ' ' || tool_patterns
           FROM lessons WHERE status = 'active'",
    )?;
    let mut items: Vec<(String, String, String)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?.to_lowercase()))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut st = conn.prepare("SELECT id, statement, statement || ' ' || reason FROM dead_ends")?;
    items.extend(
        st.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?.to_lowercase()))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?,
    );
    for c in cards {
        let name = c.path.rsplit('/').next().unwrap_or("").to_lowercase();
        if !name.contains('.') || name.len() < 4 {
            continue;
        }
        for (id, rule, hay) in &items {
            if hay.contains(&name) {
                c.marks.push(json!({"id": id, "rule": rule}));
            }
        }
    }
    Ok(())
}

/// The view (and the MCP answer): header, cards, edges, the timeline, the accesses per file.
pub fn view(conn: &Connection, session: &str, until: Option<i64>) -> Result<Value> {
    let s = load(conn, session)?;
    let (acc, texts) = accesses(conn, &s)?;
    let (mut cards, edges) = aggregate(&acc, &texts, until);
    marks(conn, &mut cards)?;
    let read: i64 = cards.iter().map(|c| c.lines_read).sum();
    let changed: i64 = cards.iter().map(|c| c.lines_changed).sum();
    // one token number everywhere: the same sum Agent Ops shows (every message of the session)
    let tokens: i64 = s.recs.iter().map(|r| r.tokens).sum();
    let end = until.unwrap_or(s.ended_at).min(s.ended_at);
    let mins = (end - s.started_at).max(0) / 60_000;
    let project = s
        .project
        .clone()
        .or_else(|| {
            s.cwd
                .as_ref()
                .and_then(|c| c.rsplit('/').next().map(str::to_string))
        })
        .unwrap_or_else(|| "NO PROJECT".into());
    let secs = (end - s.started_at).max(0) / 1000;
    let took = if secs < 60 {
        format!("{secs} S")
    } else if mins < 60 {
        format!("{mins} MIN")
    } else {
        format!("{} H {:02} MIN", mins / 60, mins % 60)
    };
    let header = format!(
        "{} / FILE SWARM · {} · {} FILE{} · {} LINES READ · {} LINES CHANGED · {took} · {} TOKENS",
        s.agent.to_uppercase(),
        project.to_uppercase(),
        cards.len(),
        if cards.len() == 1 { "" } else { "S" },
        thousands(read),
        thousands(changed),
        thousands(tokens)
    );
    let timeline: Vec<Value> = acc
        .iter()
        .map(|a| json!({"at": a.at, "path": a.path, "op": a.op}))
        .collect();
    let mut per_file: BTreeMap<&str, Vec<&Access>> = BTreeMap::new();
    for a in acc.iter().filter(|a| until.is_none_or(|u| a.at <= u)) {
        per_file.entry(a.path.as_str()).or_default().push(a);
    }
    Ok(json!({
        "session": s.id, "agent": s.agent, "project": project, "header": header,
        "started_at": s.started_at, "ended_at": s.ended_at, "until": until,
        "totals": {"files": cards.len(), "lines_read": read, "lines_changed": changed, "tokens": tokens},
        "files": cards, "edges": edges, "timeline": timeline,
        "accesses": per_file,
    }))
}

/// `12,345`: the number as the views write it.
#[must_use]
pub fn thousands(n: i64) -> String {
    let d = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// Write `session_files` / `session_file_edges` for a session (replacing what was there).
pub fn refresh(conn: &Connection, session: &str) -> Result<(usize, usize)> {
    let s = load(conn, session)?;
    let (acc, texts) = accesses(conn, &s)?;
    let (cards, edges) = aggregate(&acc, &texts, None);
    conn.execute("DELETE FROM session_files WHERE session_id = ?1", [session])?;
    for c in &cards {
        conn.execute(
            "INSERT INTO session_files(session_id, path, reads, edits, creates, deletes, lines_read, lines_changed, first_at, last_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![session, c.path, c.reads, c.edits, c.creates, c.deletes, c.lines_read, c.lines_changed, c.first_at, c.last_at],
        )?;
    }
    for e in &edges {
        conn.execute(
            "INSERT INTO session_file_edges(session_id, from_path, to_path, kind, weight) VALUES (?1,?2,?3,?4,?5)",
            params![session, e.from, e.to, e.kind, e.weight],
        )?;
    }
    Ok((cards.len(), edges.len()))
}
