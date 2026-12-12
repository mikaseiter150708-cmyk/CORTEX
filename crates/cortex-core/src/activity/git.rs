//! Git as an activity source (17 A): the person's own commits of a chosen repository — message,
//! time, files with diff numbers, signature. Read with the `git` program on this Mac (`git log`,
//! `git cat-file`); nothing is fetched or pushed. A commit counts as the person's when its author
//! e-mail is one of theirs; it is written by a machine when an agent is named as co-author (or the
//! author is a bot). A signed commit (SSH signature) becomes a `git_signature` witness of its
//! record (17 B1); an OpenPGP signature is noted, not checked by this build.
#![allow(
    clippy::format_push_string,
    clippy::type_complexity,
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::doc_markdown,
    reason = "SQL rows read into tuples, texts built up from parts, file names compared as written"
)]

use crate::error::{Error, Result};
use crate::ingest::{store_batch, Capture, NormConversation, NormMessage};
use crate::ledger::Ledger;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;
use std::path::Path;
use std::process::Command;

/// Files listed in a commit's text.
const MAX_FILES: usize = 50;

/// One commit as `git log` gives it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Commit {
    /// Hash.
    pub hash: String,
    /// Author e-mail.
    pub email: String,
    /// Author name.
    pub name: String,
    /// Author time, ms.
    pub at: i64,
    /// Message.
    pub message: String,
    /// `(path, added, deleted)`; binary files count 0.
    pub files: Vec<(String, i64, i64)>,
}

/// What an import did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GitStats {
    /// Commits in the log.
    pub commits: usize,
    /// The person's own.
    pub own: usize,
    /// New records.
    pub new: u64,
    /// Signed commits.
    pub signed: usize,
    /// Witnesses written.
    pub witnesses: usize,
}

fn git(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| Error::Invalid(format!("git: {e}")))?;
    if !out.status.success() {
        return Err(Error::Invalid(format!(
            "git {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(out.stdout)
}

/// The commits of a repository, oldest first.
pub fn log(repo: &Path) -> Result<Vec<Commit>> {
    let raw = git(
        repo,
        &[
            "log",
            "--all",
            "--no-merges",
            "--reverse",
            "--date-order",
            "--format=%x1e%H%x1f%ae%x1f%an%x1f%at%x1f%B%x1f",
            "--numstat",
        ],
    )?;
    let text = String::from_utf8_lossy(&raw);
    let mut out = Vec::new();
    for chunk in text.split('\u{1e}').filter(|c| !c.trim().is_empty()) {
        let parts: Vec<&str> = chunk.splitn(6, '\u{1f}').collect();
        if parts.len() < 6 {
            continue;
        }
        let files = parts[5]
            .lines()
            .filter_map(|l| {
                let mut it = l.split('\t');
                let a = it.next()?;
                let d = it.next()?;
                let p = it.next()?;
                Some((
                    p.to_string(),
                    a.parse().unwrap_or(0),
                    d.parse().unwrap_or(0),
                ))
            })
            .collect();
        out.push(Commit {
            hash: parts[0].trim().to_string(),
            email: parts[1].to_string(),
            name: parts[2].to_string(),
            at: parts[3].trim().parse::<i64>().unwrap_or(0) * 1000,
            message: parts[4].trim().to_string(),
            files,
        });
    }
    Ok(out)
}

/// A commit's signature: the `gpgsig` header and the commit object without it (what was signed).
pub fn signature(repo: &Path, hash: &str) -> Result<Option<(String, Vec<u8>)>> {
    let raw = git(repo, &["cat-file", "commit", hash])?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\n\n").unwrap_or((text.as_str(), ""));
    let mut sig = String::new();
    let mut kept: Vec<&str> = Vec::new();
    let mut in_sig = false;
    for line in head.lines() {
        if let Some(rest) = line.strip_prefix("gpgsig ") {
            in_sig = true;
            sig.push_str(rest);
            sig.push('\n');
        } else if in_sig && line.starts_with(' ') {
            sig.push_str(&line[1..]);
            sig.push('\n');
        } else {
            in_sig = false;
            kept.push(line);
        }
    }
    if sig.is_empty() {
        return Ok(None);
    }
    let payload = format!("{}\n\n{body}", kept.join("\n"));
    Ok(Some((sig, payload.into_bytes())))
}

fn by_agent(c: &Commit) -> bool {
    let lower = c.message.to_lowercase();
    let agent = [
        "claude", "copilot", "codex", "cursor", "gemini", "devin", "aider",
    ];
    c.email.contains("[bot]")
        || lower.lines().any(|l| {
            l.trim_start().starts_with("co-authored-by:") && agent.iter().any(|a| l.contains(a))
        })
}

fn text_of(c: &Commit) -> String {
    let (add, del): (i64, i64) = c.files.iter().fold((0, 0), |(a, d), f| (a + f.1, d + f.2));
    let mut t = format!(
        "{}\n\n{} files changed, +{add} −{del}",
        c.message,
        c.files.len()
    );
    for (p, a, d) in c.files.iter().take(MAX_FILES) {
        t.push_str(&format!("\n{p} (+{a} −{d})"));
    }
    if c.files.len() > MAX_FILES {
        t.push_str(&format!("\n… and {} more", c.files.len() - MAX_FILES));
    }
    t
}

/// Import the person's own commits of `repo`. `own_emails`: the person's author addresses;
/// `own_keys`: their SSH signing keys (`ssh-ed25519 AAAA…`). Must run in a write transaction.
pub fn import(
    conn: &Connection,
    ledger: &Ledger<'_>,
    repo: &Path,
    own_emails: &[String],
    own_keys: &[String],
) -> Result<GitStats> {
    if !super::enabled(conn, "git")? {
        return Err(Error::Invalid("the Git source is off".into()));
    }
    let now = ledger.clock.now_ms();
    let repo_s = repo.to_string_lossy().into_owned();
    let commits = log(repo)?;
    let mut stats = GitStats {
        commits: commits.len(),
        ..GitStats::default()
    };
    let own: Vec<&Commit> = commits
        .iter()
        .filter(|c| own_emails.iter().any(|e| e.eq_ignore_ascii_case(&c.email)))
        .collect();
    stats.own = own.len();
    let source = crate::record::ensure_source(conn, "git", "Git", Some(&repo_s), now)?;
    let name = repo
        .file_name()
        .map_or_else(|| repo_s.clone(), |n| n.to_string_lossy().into_owned());
    let repo_conv = NormConversation {
        external_id: format!("repo:{repo_s}"),
        title: Some(format!("{name} · commits")),
        project_path: Some(repo_s.clone()),
        meta: json!({"repo": repo_s}),
        ..NormConversation::default()
    };
    let messages: Vec<NormMessage> = own
        .iter()
        .map(|c| {
            let machine = by_agent(c);
            NormMessage {
                external_id: c.hash.clone(),
                speaker: if machine { "machine" } else { "user" }.into(),
                author: if machine { "machine" } else { "human" }.into(),
                display_name: Some(c.name.clone()),
                claimed_at_ms: Some(c.at),
                text: text_of(c),
                meta: json!({"git": {"repo": repo_s, "hash": c.hash, "files": c.files.len()}}),
                ..NormMessage::default()
            }
        })
        .collect();
    if !messages.is_empty() {
        let s = store_batch(
            conn,
            ledger,
            &source,
            "git",
            "git",
            &repo_conv,
            &messages,
            Capture::Import,
        )?;
        stats.new = s.new;
    }
    for c in &own {
        let Some((sig, payload)) = signature(repo, &c.hash)? else {
            continue;
        };
        stats.signed += 1;
        let seq: Option<i64> = conn
            .query_row(
                "SELECT ledger_seq FROM records WHERE source_id = ?1 AND external_id = ?2 AND ledger_seq IS NOT NULL",
                params![source, format!("{}#0", c.hash)],
                |r| r.get(0),
            )
            .optional()?;
        let Some(seq) = seq else { continue };
        let (valid, details) = if sig.contains("BEGIN SSH SIGNATURE") {
            match cortex_verify::witness::sshsig::verify(&sig, &payload, "git") {
                Ok(s) => (
                    Some(1),
                    json!({"format": "ssh", "key": s.key, "own_key": own_keys.contains(&s.key), "commit": c.hash}),
                ),
                Err(e) => (
                    Some(0),
                    json!({"format": "ssh", "error": e.to_string(), "commit": c.hash}),
                ),
            }
        } else {
            (
                None,
                json!({"format": "openpgp", "note": "OpenPGP signatures are not checked by this build", "commit": c.hash}),
            )
        };
        if super::super::witness::add(
            conn,
            seq,
            "git_signature",
            &format!("git:{repo_s}#{}", c.hash),
            valid,
            &details,
            now,
        )? {
            stats.witnesses += 1;
        }
    }
    conn.execute(
        "UPDATE sources SET last_import_at = ?2, imported_at = coalesce(imported_at, ?2) WHERE id = ?1",
        params![source, now],
    )?;
    Ok(stats)
}
