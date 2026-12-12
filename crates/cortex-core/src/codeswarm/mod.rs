//! Code Swarm and Agent Ops (spec 14 §1, §2): what a coding agent did in one session, read from the
//! session's own records — the tool calls (`speaker = machine`, `meta.tool`) and their results
//! (`speaker_name = tool_result`, kind `error` when the tool failed). Nothing outside the transcript
//! is read: code appears only where the transcript already holds it, redaction has already run,
//! hidden records and files under an exclusion rule are left out.
//!
//! * [`events`] — the session as a list of calls with their results.
//! * [`swarm`] — files, accesses, sequence and import edges (`session_files`, `session_file_edges`).
//! * [`imports`] — the simple import analysis for TS/JS, Rust, Python, Swift and Go.
//! * [`ops`] — roles from `tool_role_rules`, the metric row, verification matrix, build pipeline.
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

pub mod imports;
pub mod ops;
pub mod swarm;

use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};

/// One record of the session, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Rec {
    /// `rec_…`
    pub id: String,
    /// `user`, `assistant`, `machine`, `other`.
    pub speaker: String,
    /// Tool name for a call, `tool_result` for a result.
    pub name: Option<String>,
    /// `meta.tool` (set on calls only).
    pub tool: Option<String>,
    /// Text.
    pub text: String,
    /// `error` for a failed tool.
    pub kind: Option<String>,
    /// ms.
    pub at: i64,
    /// Tokens.
    pub tokens: i64,
}

/// A tool call and what came back.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// Index of the call in [`Session::recs`].
    pub idx: usize,
    /// Tool name (`Read`, `Bash`, …).
    pub tool: String,
    /// The argument line (`/path/file.ts`, `cargo test`).
    pub arg: String,
    /// Body after the first line (Edit's new text, Write's content).
    pub body: String,
    /// The result text, if one followed.
    pub result: Option<String>,
    /// The result was an error (non-zero exit, tool failure).
    pub failed: bool,
    /// ms.
    pub at: i64,
}

/// A coding session.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// `conv_…`
    pub id: String,
    /// `<family>:<external id>`.
    pub conv_key: String,
    /// Working directory (from the source), for relative paths.
    pub cwd: Option<String>,
    /// Source kind (`claude_code`).
    pub source_kind: String,
    /// Its label (`Claude Code`).
    pub agent: String,
    /// Project name.
    pub project: Option<String>,
    /// First and last message.
    pub started_at: i64,
    /// Last message.
    pub ended_at: i64,
    /// Visible records in order.
    pub recs: Vec<Rec>,
    /// The calls.
    pub calls: Vec<Call>,
}

/// The newest coding session (for `--live`): the conversation with tool calls whose last message is
/// the newest.
pub fn latest(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT c.id FROM conversations c WHERE EXISTS (SELECT 1 FROM records r WHERE r.conversation_id = c.id
               AND r.speaker = 'machine' AND json_extract(r.meta, '$.tool') IS NOT NULL)
              ORDER BY c.ended_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

/// Read a session: visible, current records of the conversation in order, and the calls with their
/// results.
pub fn load(conn: &Connection, id: &str) -> Result<Session> {
    let row: Option<(
        String,
        String,
        String,
        String,
        Option<String>,
        i64,
        i64,
        Option<String>,
    )> = conn
        .query_row(
            "SELECT c.conv_key, c.meta, s.kind, k.label, p.name, c.started_at, c.ended_at, p.path FROM conversations c
               JOIN sources s ON s.id = c.source_id JOIN source_kinds k ON k.kind = s.kind
               LEFT JOIN projects p ON p.id = c.project_id WHERE c.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .optional()?;
    let Some((conv_key, meta, source_kind, agent, project, started_at, ended_at, path)) = row
    else {
        return Err(Error::NotFound(format!("session {id}")));
    };
    let meta: serde_json::Value = serde_json::from_str(&meta).unwrap_or_default();
    let cwd = meta
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or(path)
        .map(|s| s.trim_end_matches('/').to_string());
    let mut st = conn.prepare(
        "SELECT id, speaker, speaker_name, json_extract(meta, '$.tool'), text, kind, created_at, token_count
           FROM records WHERE conversation_id = ?1 AND is_current = 1 AND hidden = 0 AND branch = 'active'
          ORDER BY position, num",
    )?;
    let recs: Vec<Rec> = st
        .query_map(params![id], |r| {
            Ok(Rec {
                id: r.get(0)?,
                speaker: r.get(1)?,
                name: r.get(2)?,
                tool: r.get(3)?,
                text: r.get(4)?,
                kind: r.get(5)?,
                at: r.get(6)?,
                tokens: r.get(7)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut calls = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        let Some(tool) = r.tool.clone().filter(|_| r.speaker == "machine") else {
            continue;
        };
        let first = r.text.lines().next().unwrap_or("");
        let arg = first
            .strip_prefix(&format!("{tool}:"))
            .unwrap_or(first)
            .trim()
            .to_string();
        let body = r.text.split_once('\n').map_or("", |(_, b)| b).to_string();
        // the result: the next tool_result before the next call
        let mut result = None;
        let mut failed = false;
        for n in recs.iter().skip(i + 1) {
            if n.tool.is_some() {
                break;
            }
            if n.name.as_deref() == Some("tool_result") {
                failed = n.kind.as_deref() == Some("error");
                result = Some(n.text.clone());
                break;
            }
        }
        calls.push(Call {
            idx: i,
            tool,
            arg,
            body,
            result,
            failed,
            at: r.at,
        });
    }
    Ok(Session {
        id: id.to_string(),
        conv_key,
        cwd,
        source_kind,
        agent,
        project,
        started_at,
        ended_at,
        recs,
        calls,
    })
}
