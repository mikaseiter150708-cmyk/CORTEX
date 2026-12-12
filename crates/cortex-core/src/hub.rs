//! The Bring-in hub (04 §13): the sources with their state, the actions a person can take in each
//! state as a checked table, the question "Whose words are these?", and the import jobs behind
//! "Bring it in".
//!
//! Names: the database (03, D-005) calls a source that was found and not decided yet `found`; the
//! hub of 04 calls it `discovered`. [`Status`] speaks the hub's names and maps them at this one
//! place. A row with the older status `active` (written by imports that did not go through the hub)
//! reads as `up_to_date`.
//!
//! Nothing here reads a source by itself: an action only changes the row and queues one of the
//! existing jobs (`import_source` for Claude Code, `import_path` for everything else,
//! `apply_exclusion`, `not_mine`).

use crate::clock::Clock;
use crate::db::Db;
use crate::discover::Factors;
use crate::error::{Error, Result};
use crate::exclude;
use crate::ingest::text::{FileOptions, Whose};
use crate::ingest::{registry, Parsed};
use crate::jobs::{self, Job};
use crate::ledger::Ledger;
use crate::not_mine;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// "Later" without a date means seven days (04 §13.2).
pub const LATER_MS: i64 = 7 * 86_400_000;
/// A source put off comes back as a question at most this often (04 §13.2).
pub const LATER_REMINDERS: i64 = 2;
/// Prefix of the error for an action the state does not allow (answered as a conflict).
pub const NOT_ALLOWED: &str = "action_not_allowed";

/// State of a source in the hub (04 §13.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Found, nothing read, no decision.
    Discovered,
    /// "Whose words are these?" is open.
    AwaitingAuthorship,
    /// Messenger: "Which of these is you?" is open.
    NeedsIdentity,
    /// A permission is missing.
    NeedsPermission,
    /// Recognised, but not readable.
    NotReadable,
    /// Put off until `later_until`.
    Later,
    /// Kept out on purpose.
    KeptOut,
    /// The import job waits.
    Queued,
    /// The import job runs.
    Importing,
    /// Import or watching paused.
    Paused,
    /// Backlog done, watched live.
    Watching,
    /// Imported once, not watched.
    UpToDate,
    /// Done, parts were skipped.
    Partial,
    /// Final error.
    Error,
    /// An export was asked for; waiting for the file.
    ExportRequested,
    /// No fitting file for 14 days.
    RequestExpired,
    /// The path is gone.
    Missing,
    /// Taken off the list (records stay).
    Removed,
}

impl Status {
    /// All states.
    pub const ALL: [Status; 18] = [
        Status::Discovered,
        Status::AwaitingAuthorship,
        Status::NeedsIdentity,
        Status::NeedsPermission,
        Status::NotReadable,
        Status::Later,
        Status::KeptOut,
        Status::Queued,
        Status::Importing,
        Status::Paused,
        Status::Watching,
        Status::UpToDate,
        Status::Partial,
        Status::Error,
        Status::ExportRequested,
        Status::RequestExpired,
        Status::Missing,
        Status::Removed,
    ];

    /// The hub's name (04 §13.2), as the API speaks it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Discovered => "discovered",
            Status::AwaitingAuthorship => "awaiting_authorship",
            Status::NeedsIdentity => "needs_identity",
            Status::NeedsPermission => "needs_permission",
            Status::NotReadable => "not_readable",
            Status::Later => "later",
            Status::KeptOut => "kept_out",
            Status::Queued => "queued",
            Status::Importing => "importing",
            Status::Paused => "paused",
            Status::Watching => "watching",
            Status::UpToDate => "up_to_date",
            Status::Partial => "partial",
            Status::Error => "error",
            Status::ExportRequested => "export_requested",
            Status::RequestExpired => "request_expired",
            Status::Missing => "missing",
            Status::Removed => "removed",
        }
    }

    /// The value of `sources.status`.
    #[must_use]
    pub fn db(self) -> &'static str {
        match self {
            Status::Discovered => "found",
            other => other.as_str(),
        }
    }

    /// From `sources.status`.
    #[must_use]
    pub fn from_db(s: &str) -> Status {
        match s {
            "found" => Status::Discovered,
            "active" => Status::UpToDate,
            other => Status::ALL
                .into_iter()
                .find(|x| x.as_str() == other)
                .unwrap_or(Status::Error),
        }
    }
}

/// What a person can do with a source (04 §13.2 "Sichtbare Aktionen").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// "Bring it in" / "Bring it in after all".
    BringIn,
    /// "Keep it out".
    KeepOut,
    /// "Later".
    Later,
    /// Answer "Whose words are these?": Mine · Mixed · Someone else's.
    Whose,
    /// "Pause".
    Pause,
    /// "Resume".
    Resume,
    /// "Cancel".
    Cancel,
    /// "Stop watching".
    StopWatching,
    /// "Watch for changes".
    Watch,
    /// "Import again" / "Try again".
    ImportAgain,
    /// "Locate…".
    Locate,
    /// "Remove from list" / "Dismiss".
    Remove,
}

impl Action {
    /// All actions.
    pub const ALL: [Action; 12] = [
        Action::BringIn,
        Action::KeepOut,
        Action::Later,
        Action::Whose,
        Action::Pause,
        Action::Resume,
        Action::Cancel,
        Action::StopWatching,
        Action::Watch,
        Action::ImportAgain,
        Action::Locate,
        Action::Remove,
    ];

    /// The name in URLs and answers.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Action::BringIn => "bring-in",
            Action::KeepOut => "keep-out",
            Action::Later => "later",
            Action::Whose => "whose",
            Action::Pause => "pause",
            Action::Resume => "resume",
            Action::Cancel => "cancel",
            Action::StopWatching => "stop-watching",
            Action::Watch => "watch",
            Action::ImportAgain => "import-again",
            Action::Locate => "locate",
            Action::Remove => "remove",
        }
    }

    /// From its name.
    #[must_use]
    pub fn from_name(s: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == s)
    }
}

/// Kinds that are asked "Whose words are these?" before their first import (04 §13.3, the kinds
/// phase 3 has importers for).
#[must_use]
pub fn asks_whose(kind: &str) -> bool {
    matches!(kind, "obsidian" | "markdown" | "docx" | "pdf" | "csv")
}

/// Kinds that can be watched live today: only Claude Code has an incremental reader.
#[must_use]
pub fn can_watch(kind: &str) -> bool {
    kind == "claude_code"
}

/// The hub group of a kind (04 §13.1 "Found on this Mac").
#[must_use]
pub fn group_of(kind: &str) -> &'static str {
    match kind {
        "claude_code" | "codex_cli" | "gemini_cli" | "antigravity" | "cursor" | "windsurf" => {
            "ai_agents"
        }
        // the other note apps' exports stand with the notes, not under "Voice & files" (critic 8A X2)
        "obsidian" | "markdown" | "notion" | "tana" | "capacities" | "logseq" | "roam"
        | "heptabase" | "mem" | "reflect" | "mymind" | "day_one" => "notes",
        "kindle" | "readwise" | "pocket" => "reading",
        "todoist" | "things" => "tasks",
        "claude_export" | "chatgpt_export" | "gemini_takeout" => "exports",
        _ => "files",
    }
}

/// The transition table of 04 §13.2: the actions a state allows. `kind` decides "Watch for
/// changes" (where possible); `has_path` is false for a row that only stands for an export request.
#[must_use]
pub fn allowed(status: Status, kind: &str, has_path: bool) -> Vec<Action> {
    use Action as A;
    let mut out: Vec<Action> = match status {
        Status::Discovered => vec![A::BringIn, A::KeepOut, A::Later],
        Status::AwaitingAuthorship => vec![A::Whose],
        Status::Later => vec![A::BringIn, A::KeepOut],
        Status::KeptOut => vec![A::BringIn],
        Status::Queued | Status::Importing => vec![A::Pause, A::Cancel],
        Status::Paused => vec![A::Resume, A::Cancel],
        Status::Watching => vec![A::StopWatching, A::ImportAgain, A::Pause],
        Status::UpToDate => vec![A::ImportAgain, A::Watch],
        Status::Partial | Status::Error => vec![A::ImportAgain],
        Status::Missing => vec![A::Locate, A::Remove],
        Status::NotReadable | Status::RequestExpired => vec![A::Remove],
        // answered through their own doors: identity and permission (phase 7), export requests (§14)
        Status::NeedsIdentity
        | Status::NeedsPermission
        | Status::ExportRequested
        | Status::Removed => vec![],
    };
    if !can_watch(kind) {
        out.retain(|a| *a != A::Watch);
    }
    if !has_path {
        out.retain(|a| matches!(a, A::Remove));
    }
    out
}

/// A source as the hub shows it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Source {
    /// `src_…`
    pub id: String,
    /// `sources.kind`.
    pub kind: String,
    /// "Claude Code".
    pub label: String,
    /// `ai_agents`, `notes`, `exports` or `files`.
    pub group: &'static str,
    /// Where it lives; `None` for a row that stands for an export request.
    pub path: Option<String>,
    /// The state.
    pub status: Status,
    /// The actions the state allows.
    pub actions: Vec<&'static str>,
    /// Can this kind be watched live?
    pub live_capable: bool,
    /// Is it watched?
    pub watch: bool,
    /// `mine`, `mixed` or `others`.
    pub whose_words: String,
    /// Does this kind ask "Whose words are these?" before the first import?
    pub asks_whose: bool,
    /// The estimate of S0, if it was scanned.
    pub estimate: Option<Value>,
    /// Counters of the imports (`records`, `duplicates`, `excluded`, `skipped`, …).
    pub stats: Value,
    /// Records of this source in the record.
    pub records: u64,
    /// "Later" until, ms.
    pub later_until: Option<i64>,
    /// Error code of 04 §18, if the last import ended with one.
    pub error_code: Option<String>,
    /// Its text.
    pub error: Option<String>,
    /// The newest job of the source.
    pub job: Option<Value>,
    /// First found, ms.
    pub discovered_at: Option<i64>,
    /// Last scan, ms.
    pub last_scan_at: Option<i64>,
    /// Last finished import, ms.
    pub last_import_at: Option<i64>,
}

fn source_row(conn: &Connection, r: &rusqlite::Row<'_>) -> Result<Source> {
    let id: String = r.get(0)?;
    let kind: String = r.get(1)?;
    let path: Option<String> = r.get(3)?;
    let status = Status::from_db(&r.get::<_, String>(4)?);
    let counters: Value =
        serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_else(|_| json!({}));
    let estimate = serde_json::from_str::<Value>(&r.get::<_, String>(14)?)
        .ok()
        .and_then(|v| v.get("estimate").cloned())
        .filter(|e| !e.is_null());
    let job: Option<Value> = conn
        .query_row(
            "SELECT id, type, status, progress, progress_detail FROM jobs WHERE source_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            [&id],
            |j| {
                Ok(json!({
                    "id": j.get::<_, String>(0)?, "type": j.get::<_, String>(1)?, "status": j.get::<_, String>(2)?,
                    "progress": j.get::<_, f64>(3)?,
                    "detail": serde_json::from_str::<Value>(&j.get::<_, String>(4)?).unwrap_or(Value::Null),
                }))
            },
        )
        .optional()?;
    let records: i64 = conn.query_row(
        "SELECT count(*) FROM records WHERE source_id = ?1",
        [&id],
        |x| x.get(0),
    )?;
    Ok(Source {
        actions: allowed(status, &kind, path.is_some())
            .into_iter()
            .map(Action::name)
            .collect(),
        group: group_of(&kind),
        live_capable: can_watch(&kind),
        asks_whose: asks_whose(&kind),
        id,
        kind,
        label: r.get(2)?,
        path,
        status,
        watch: r.get::<_, i64>(5)? == 1 || status == Status::Watching,
        whose_words: r.get(6)?,
        estimate,
        stats: counters,
        records: u64::try_from(records).unwrap_or(0),
        later_until: r.get(8)?,
        error_code: r.get(9)?,
        error: r.get(10)?,
        job,
        discovered_at: r.get(11)?,
        last_scan_at: r.get(12)?,
        last_import_at: r.get(13)?,
    })
}

const SOURCE_COLS: &str = "id, kind, label, path_or_url, status, watch, whose_words, stats, later_until, last_error_code, error, \
    discovered_at, last_scan_at, last_import_at, settings";

/// Every source of the hub, in the order they were found. Rows taken off the list are left out.
pub fn list(conn: &Connection) -> Result<Vec<Source>> {
    let mut st = conn.prepare(&format!(
        "SELECT {SOURCE_COLS} FROM sources WHERE status <> 'removed' ORDER BY created_at, id"
    ))?;
    let mut rows = st.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(source_row(conn, r)?);
    }
    Ok(out)
}

/// One source.
pub fn get(conn: &Connection, id: &str) -> Result<Source> {
    let mut st = conn.prepare(&format!("SELECT {SOURCE_COLS} FROM sources WHERE id = ?1"))?;
    let mut rows = st.query([id])?;
    match rows.next()? {
        Some(r) => source_row(conn, r),
        None => Err(Error::NotFound(id.into())),
    }
}

fn set_status(conn: &Connection, id: &str, status: Status) -> Result<()> {
    conn.execute(
        "UPDATE sources SET status = ?2 WHERE id = ?1",
        params![id, status.db()],
    )?;
    Ok(())
}

fn setting(conn: &Connection, id: &str, key: &str) -> Result<Option<Value>> {
    let s: String = conn.query_row("SELECT settings FROM sources WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    Ok(serde_json::from_str::<Value>(&s)
        .ok()
        .and_then(|v| v.get(key).cloned())
        .filter(|v| !v.is_null()))
}

fn set_setting(conn: &Connection, id: &str, key: &str, value: &Value) -> Result<()> {
    conn.execute(
        "UPDATE sources SET settings = json_set(settings, '$.' || ?2, json(?3)) WHERE id = ?1",
        params![id, key, value.to_string()],
    )?;
    Ok(())
}

/// Parse an answer to "Whose words are these?" (`mine`, `mixed`, `others`; 04's `someone_else` is
/// accepted too).
pub fn parse_whose(s: &str) -> Result<Whose> {
    match s {
        "mine" => Ok(Whose::Mine),
        "mixed" => Ok(Whose::Mixed),
        "others" | "someone_else" => Ok(Whose::Others),
        other => Err(Error::Invalid(format!(
            "whose must be mine, mixed or others, not {other}"
        ))),
    }
}

/// What an action needs besides its name.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Params {
    /// `whose` and `bring-in`: the answer to "Whose words are these?".
    pub whose: Option<String>,
    /// `later`: until when, ms (default: seven days from now).
    pub later_until: Option<i64>,
    /// `cancel`: hide the entries already brought in ("Hide them").
    #[serde(default)]
    pub hide: bool,
    /// `locate`: the new path.
    pub path: Option<String>,
}

/// What an action did.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Outcome {
    /// The source afterwards.
    pub source: Source,
    /// A job that was queued (import, applying the keep-out rule, hiding).
    pub job: Option<String>,
    /// The exclusion rule written for "Keep it out".
    pub rule: Option<String>,
}

/// The rule line behind "Keep it out" (04 §13.2: `keep-out: source:<kind> path:<path>`). The agent
/// kinds have one place per kind and the rules see a session's working directory, not the folder its
/// files live in, so for them the rule names the kind alone.
#[must_use]
pub fn keep_out_line(kind: &str, path: Option<&str>) -> String {
    match path {
        Some(p) if group_of(kind) != "ai_agents" => {
            let p = p.trim_end_matches('/');
            let glob = if Path::new(p).is_dir() {
                format!("{p}/**")
            } else {
                p.to_string()
            };
            format!(
                "source:{kind} path:\"{}\"",
                glob.replace('\\', "\\\\").replace('"', "\\\"")
            )
        }
        _ => format!("source:{kind}"),
    }
}

fn active_jobs(conn: &Connection, source: &str) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare(
        "SELECT id, status FROM jobs WHERE source_id = ?1 AND type IN ('import_source','import_path')
            AND status IN ('queued','running','retry_wait','paused','blocked') ORDER BY created_at",
    )?;
    let rows = st.query_map([source], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Queue the import of a source with the existing jobs: the Claude Code backlog job for Claude
/// Code, `import_path` for everything else. One job per source at a time.
pub fn queue_import(conn: &Connection, src: &Source, priority: i64, now: i64) -> Result<String> {
    let path = src
        .path
        .as_deref()
        .ok_or_else(|| Error::Invalid("this source has no path to import from".into()))?;
    let job = if src.kind == "claude_code" {
        jobs::enqueue(
            conn,
            "import_source",
            &json!({"root": path, "source": "claude_code", "source_id": src.id}),
            priority,
            Some("import:claude_code"),
            now,
        )?
    } else {
        jobs::enqueue(
            conn,
            "import_path",
            &json!({"path": path, "kind": src.kind, "source_id": src.id, "whose": src.whose_words}),
            priority,
            Some(&format!("import:{path}")),
            now,
        )?
    };
    // a job that was queued before the hub knew the source (same dedupe key) belongs to it now
    conn.execute(
        "UPDATE jobs SET source_id = ?2 WHERE id = ?1 AND source_id IS NULL",
        params![job, src.id],
    )?;
    conn.execute(
        "UPDATE sources SET status = 'queued', error = NULL, last_error_code = NULL WHERE id = ?1",
        [&src.id],
    )?;
    Ok(job)
}

fn remove_keep_out_rule(conn: &Connection, ledger: &Ledger<'_>, id: &str) -> Result<()> {
    if let Some(rule) = setting(conn, id, "keep_out_rule")?
        .as_ref()
        .and_then(Value::as_str)
    {
        match exclude::delete_rule(conn, ledger, rule, true) {
            Ok(_) | Err(Error::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
        set_setting(conn, id, "keep_out_rule", &Value::Null)?;
    }
    Ok(())
}

/// Do `action` on a source. An action the state does not allow is refused with
/// `action_not_allowed` and changes nothing. Must run inside `BEGIN IMMEDIATE`.
#[allow(clippy::too_many_lines, reason = "one arm per action of the table")]
pub fn act(
    conn: &Connection,
    ledger: &Ledger<'_>,
    id: &str,
    action: Action,
    p: &Params,
) -> Result<Outcome> {
    let now = ledger.clock.now_ms();
    let src = get(conn, id)?;
    if !allowed(src.status, &src.kind, src.path.is_some()).contains(&action) {
        return Err(Error::Invalid(format!(
            "{NOT_ALLOWED}: {} is not possible while the source is {}",
            action.name(),
            src.status.as_str()
        )));
    }
    if src.status == Status::Watching {
        // a source that was watched before the hub existed has the state but not the flag
        conn.execute("UPDATE sources SET watch = 1 WHERE id = ?1", [id])?;
    }
    let mut job = None;
    let mut rule = None;
    match action {
        Action::BringIn | Action::Whose => {
            let answer = p.whose.as_deref().map(parse_whose).transpose()?;
            if action == Action::Whose && answer.is_none() {
                return Err(Error::Invalid(
                    "whose is needed: mine, mixed or others".into(),
                ));
            }
            if src.status == Status::KeptOut {
                remove_keep_out_rule(conn, ledger, id)?;
            }
            if let Some(w) = answer {
                conn.execute(
                    "UPDATE sources SET whose_words = ?2 WHERE id = ?1",
                    params![id, w.as_str()],
                )?;
                set_setting(conn, id, "whose_answered", &json!(true))?;
            }
            let answered = answer.is_some()
                || setting(conn, id, "whose_answered")?.and_then(|v| v.as_bool()) == Some(true);
            if asks_whose(&src.kind) && !answered {
                set_status(conn, id, Status::AwaitingAuthorship)?;
            } else {
                if can_watch(&src.kind) {
                    conn.execute("UPDATE sources SET watch = 1 WHERE id = ?1", [id])?;
                }
                job = Some(queue_import(
                    conn,
                    &get(conn, id)?,
                    jobs::prio::USER_IMPORT,
                    now,
                )?);
            }
        }
        Action::KeepOut => {
            let line = keep_out_line(&src.kind, src.path.as_deref());
            let stored = match exclude::add_rule(conn, ledger, &line, "user", src.records > 0) {
                Ok(r) => r.id,
                // the same rule exists already (written by hand): it keeps this source out too
                Err(Error::Invalid(m)) if m.contains("already exists") => {
                    exclude::list_rules(conn)?
                        .into_iter()
                        .find(|r| r.rule == line)
                        .map(|r| r.id)
                        .ok_or(Error::Invalid(m))?
                }
                Err(e) => return Err(e),
            };
            set_setting(conn, id, "keep_out_rule", &json!(stored))?;
            if src.records > 0 {
                job = Some(exclude::enqueue_apply(conn, &stored, now)?);
            }
            conn.execute(
                "UPDATE sources SET status = 'kept_out', watch = 0, later_until = NULL WHERE id = ?1",
                [id],
            )?;
            rule = Some(stored);
        }
        Action::Later => {
            let until = p.later_until.unwrap_or(now + LATER_MS);
            if until <= now {
                return Err(Error::Invalid("later_until must lie in the future".into()));
            }
            conn.execute(
                "UPDATE sources SET status = 'later', later_until = ?2 WHERE id = ?1",
                params![id, until],
            )?;
        }
        Action::Pause => {
            for (j, status) in active_jobs(conn, id)? {
                if status != "paused" && status != "blocked" {
                    jobs::set_state(conn, &j, "pause")?;
                }
            }
            set_setting(conn, id, "paused_from", &json!(src.status.as_str()))?;
            set_status(conn, id, Status::Paused)?;
        }
        Action::Resume => {
            let waiting = active_jobs(conn, id)?;
            if waiting.is_empty() {
                // watching was paused: catch up from the file cursors, then watch again
                job = Some(queue_import(conn, &src, jobs::prio::BACKLOG, now)?);
            } else {
                for (j, _) in &waiting {
                    jobs::set_state(conn, j, "resume")?;
                }
                job = waiting.first().map(|(j, _)| j.clone());
                set_status(conn, id, Status::Queued)?;
            }
        }
        Action::Cancel => {
            for (j, _) in active_jobs(conn, id)? {
                jobs::set_state(conn, &j, "cancel")?;
            }
            let was_watching = setting(conn, id, "paused_from")?
                .as_ref()
                .and_then(Value::as_str)
                == Some("watching");
            // what is sealed stays (04 §3.4); the row says how far it got
            let next = if src.status == Status::Paused && was_watching {
                Status::UpToDate
            } else if src.records > 0 {
                Status::Partial
            } else {
                Status::Discovered
            };
            conn.execute(
                "UPDATE sources SET status = ?2, watch = 0, stats = json_set(stats, '$.cancelled', json('true')) WHERE id = ?1",
                params![id, next.db()],
            )?;
            if p.hide && src.records > 0 {
                job = Some(not_mine::enqueue(
                    conn,
                    &not_mine::Scope::Source(id.to_string()),
                    false,
                    now,
                )?);
            }
        }
        Action::StopWatching => {
            conn.execute(
                "UPDATE sources SET status = 'up_to_date', watch = 0 WHERE id = ?1",
                [id],
            )?;
        }
        Action::Watch => {
            conn.execute(
                "UPDATE sources SET status = 'watching', watch = 1 WHERE id = ?1",
                [id],
            )?;
        }
        Action::ImportAgain => {
            job = Some(queue_import(conn, &src, jobs::prio::USER_IMPORT, now)?);
        }
        Action::Locate => {
            let path = p
                .path
                .as_deref()
                .filter(|x| !x.is_empty())
                .ok_or_else(|| Error::Invalid("path is needed".into()))?;
            if !Path::new(path).exists() {
                return Err(Error::NotFound(path.to_string()));
            }
            let taken: Option<String> = conn
                .query_row(
                    "SELECT id FROM sources WHERE kind = ?1 AND path_or_url = ?2 AND id <> ?3",
                    params![src.kind, path, id],
                    |r| r.get(0),
                )
                .optional()?;
            if taken.is_some() {
                return Err(Error::Invalid(
                    "another source of this kind already lives at that path".into(),
                ));
            }
            conn.execute(
                "UPDATE sources SET path_or_url = ?2 WHERE id = ?1",
                params![id, path],
            )?;
            path_is_back(conn, id)?;
        }
        Action::Remove => {
            conn.execute(
                "UPDATE sources SET status = 'removed', watch = 0 WHERE id = ?1",
                [id],
            )?;
        }
    }
    Ok(Outcome {
        source: get(conn, id)?,
        job,
        rule,
    })
}

/// A source whose path was gone has a path again (04 §13.2 `missing` →): watched as before, up to
/// date when it had been imported, otherwise the question is open again.
pub fn path_is_back(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE sources SET status = CASE WHEN imported_at IS NULL AND last_import_at IS NULL THEN 'found'
                                          WHEN watch = 1 THEN 'watching' ELSE 'up_to_date' END
          WHERE id = ?1 AND status = 'missing'",
        [id],
    )?;
    Ok(())
}

/// Register a file or folder the person chose ("Add anything", 04 §13.1) as a source of the hub:
/// status `discovered`, nothing imported. `kind = None` takes the one kind the path is recognised
/// as; the path is sniffed, not read. Must run in a write transaction.
pub fn add_path(conn: &Connection, path: &Path, kind: Option<&str>, now: i64) -> Result<Source> {
    if !path.exists() {
        return Err(Error::NotFound(path.to_string_lossy().into_owned()));
    }
    let kind: &str = match kind {
        Some(k) => registry::importers()
            .iter()
            .map(|i| i.kind)
            .chain(["claude_code"])
            .find(|x| *x == k)
            .ok_or_else(|| Error::Invalid(format!("E_FORMAT_UNKNOWN: no importer for {k}")))?,
        None => registry::sure_kind(path)?,
    };
    let place = path.to_string_lossy();
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM sources WHERE kind = ?1 AND path_or_url = ?2",
            params![kind, place],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        conn.execute(
            "UPDATE sources SET status = 'found' WHERE id = ?1 AND status = 'removed'",
            [&id],
        )?;
        return get(conn, &id);
    }
    let label: String = conn
        .query_row(
            "SELECT label FROM source_kinds WHERE kind = ?1",
            [kind],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::Invalid(format!("unknown source kind {kind}")))?;
    let id = crate::ids::new_id("src");
    conn.execute(
        "INSERT INTO sources(id, kind, label, path_or_url, status, discovered_at, created_at) VALUES (?1, ?2, ?3, ?4, 'found', ?5, ?5)",
        params![id, kind, label, place, now],
    )?;
    get(conn, &id)
}

/// Change what can be changed on a source outside the actions (07 §7 `PATCH /api/sources/{id}`):
/// `watch` and `whose_words`. A new answer to "Whose words are these?" counts for what is imported
/// from now on; the entries already sealed keep their author.
pub fn patch(
    conn: &Connection,
    ledger: &Ledger<'_>,
    id: &str,
    watch: Option<bool>,
    whose: Option<&str>,
) -> Result<Source> {
    let src = get(conn, id)?;
    if let Some(w) = whose {
        let w = parse_whose(w)?;
        conn.execute(
            "UPDATE sources SET whose_words = ?2 WHERE id = ?1",
            params![id, w.as_str()],
        )?;
        set_setting(conn, id, "whose_answered", &json!(true))?;
    }
    match watch {
        Some(true) if src.status != Status::Watching => {
            act(conn, ledger, id, Action::Watch, &Params::default())?;
        }
        Some(false) if src.status == Status::Watching => {
            act(conn, ledger, id, Action::StopWatching, &Params::default())?;
        }
        _ => {}
    }
    get(conn, id)
}

/// May the live watcher read this place (04 §12.1)? A place the hub does not know is read as in
/// phase 1 (switching Record Live on was the yes). A place the hub knows is read only while its
/// source is brought in and watched: not while the question is open, not while its backlog job is
/// queued or running (the backlog comes first and the cursors let the watcher catch up), not when
/// it is kept out, paused, put off, missing or taken off the list.
pub fn may_watch(conn: &Connection, kind: &str, path: &Path) -> Result<bool> {
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM sources WHERE kind = ?1 AND path_or_url = ?2",
            params![kind, path.to_string_lossy()],
            |r| r.get(0),
        )
        .optional()?;
    // `watching` and the older `active` are the states in which a source is read live; a row an
    // import wrote without the hub carries the state but no `watch` flag, so the state decides
    Ok(status.is_none_or(|s| s == "active" || s == "watching"))
}

/// Housekeeping, run once a minute: sources put off whose time is up become a question again (at
/// most [`LATER_REMINDERS`] times; after that they stay quietly in the list). Returns the ids that
/// changed. Must run in a write transaction.
pub fn tick(conn: &Connection, now: i64) -> Result<Vec<String>> {
    let due: Vec<String> = {
        let mut st = conn.prepare(
            "SELECT id FROM sources WHERE status = 'later' AND later_until IS NOT NULL AND later_until <= ?1",
        )?;
        let rows = st.query_map([now], |r| r.get(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    let mut changed = Vec::new();
    for id in due {
        let asked = setting(conn, &id, "later_reminders")?
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if asked < LATER_REMINDERS {
            set_setting(conn, &id, "later_reminders", &json!(asked + 1))?;
            conn.execute(
                "UPDATE sources SET status = 'found', later_until = NULL WHERE id = ?1",
                [&id],
            )?;
            changed.push(id);
        } else {
            conn.execute("UPDATE sources SET later_until = NULL WHERE id = ?1", [&id])?;
        }
    }
    Ok(changed)
}

// ------------------------------------------------------------------------------------------------
// the import jobs of the hub
// ------------------------------------------------------------------------------------------------

/// What a parser reported besides the conversations (04 §0 rule 4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Outline {
    /// `ok`, `partial` or `error`.
    status: &'static str,
    /// `E_NOT_READABLE` / `E_FORMAT_EMPTY`.
    code: Option<&'static str>,
    warnings: BTreeMap<String, u64>,
    unknown_types: u64,
}

fn outline_of(parsed: &[Parsed]) -> Outline {
    let messages: usize = parsed.iter().map(|p| p.messages.len()).sum();
    let partial = parsed.iter().any(|p| {
        p.conv
            .meta
            .pointer("/source/status")
            .and_then(Value::as_str)
            == Some("partial")
    });
    Outline {
        status: match (messages > 0, partial) {
            (false, _) => "error",
            (true, true) => "partial",
            (true, false) => "ok",
        },
        code: (messages == 0).then_some("E_FORMAT_EMPTY"),
        ..Outline::default()
    }
}

/// Parse a source for the hub: the agent kinds through their `scan` (which also says what could
/// not be read), note kinds with the answer to "Whose words are these?", everything else through
/// the registry.
fn parse_for_hub(kind: &str, path: &Path, whose: Option<Whose>) -> Result<(Vec<Parsed>, Outline)> {
    use crate::ingest::{
        antigravity, codex_cli, csv, cursor, docx, gemini_cli, markdown, obsidian, pdf, windsurf,
    };
    let scan = match kind {
        "codex_cli" => Some(codex_cli::scan(path)?),
        "gemini_cli" => Some(gemini_cli::scan(path)?),
        "antigravity" => Some(antigravity::scan(path)?),
        "cursor" => Some(cursor::scan(path)?),
        "windsurf" => Some(windsurf::scan(path)?),
        _ => None,
    };
    if let Some(scan) = scan {
        let outline = Outline {
            status: scan.status(),
            code: scan.error_code(),
            warnings: scan.warnings.clone(),
            unknown_types: scan.unknown_types,
        };
        // `parse` of these kinds is `scan(..).parsed`; the sub-source states travel in the outline
        return Ok((scan.parsed, outline));
    }
    let opts = FileOptions {
        whose,
        ..FileOptions::default()
    };
    let tool = whose.and_then(|_| crate::ingest::tools_common::parse_with_kind(kind, path, &opts));
    let parsed = if let Some(t) = tool {
        t?
    } else {
        match (kind, whose) {
            ("obsidian", Some(_)) => obsidian::parse_with(path, &opts)?,
            ("markdown", Some(_)) => markdown::parse_with(path, &opts)?,
            ("docx", Some(_)) => docx::parse_with(path, &opts)?,
            ("pdf", Some(_)) => pdf::parse_with(path, &opts)?,
            ("csv", Some(_)) => csv::parse_with(path, &opts)?,
            _ => {
                let imp = registry::importers()
                    .iter()
                    .find(|i| i.kind == kind)
                    .ok_or_else(|| {
                        Error::Invalid(format!("E_FORMAT_UNKNOWN: no importer for {kind}"))
                    })?;
                (imp.parse)(path)?
            }
        }
    };
    let outline = outline_of(&parsed);
    Ok((parsed, outline))
}

/// Parse a source and bring it into the record. A kind with a streaming parser (an export that
/// can be larger than memory) goes there one conversation at a time; every other kind is parsed
/// whole first. The outer error is one of the record (it ends the job as before); the inner one
/// is what the parser said about the input.
fn read_and_store(
    db: &Db,
    clock: &dyn Clock,
    path: &Path,
    source_id: &str,
    kind: &str,
    whose: Option<Whose>,
    job_id: &str,
) -> Result<std::result::Result<(registry::ImportReport, Outline), Error>> {
    let each = registry::importers()
        .iter()
        .find(|i| i.kind == kind)
        .and_then(|i| i.parse_each);
    let Some(each) = each else {
        let (parsed, outline) = match parse_for_hub(kind, path, whose) {
            Ok(x) => x,
            Err(e) => return Ok(Err(e)),
        };
        let report = registry::store_parsed(db, clock, source_id, kind, parsed, Some(job_id))?;
        return Ok(Ok((report, outline)));
    };
    let mut storing = registry::Storing::new(db, clock, source_id, kind, Some(job_id))?;
    let (mut messages, mut partial) = (0_usize, false);
    let mut store_failed: Option<Error> = None;
    let read = each(path, &mut |p| {
        messages += p.messages.len();
        partial |= p
            .conv
            .meta
            .pointer("/source/status")
            .and_then(Value::as_str)
            == Some("partial");
        storing.push(p).map_err(|e| {
            store_failed = Some(e);
            Error::Invalid("the record refused a conversation".into())
        })
    });
    if let Some(e) = store_failed {
        return Err(e);
    }
    if let Err(e) = read {
        return Ok(Err(e));
    }
    let outline = Outline {
        status: match (messages > 0, partial) {
            (false, _) => "error",
            (true, true) => "partial",
            (true, false) => "ok",
        },
        code: (messages == 0).then_some("E_FORMAT_EMPTY"),
        ..Outline::default()
    };
    Ok(Ok((storing.finish()?, outline)))
}

/// A format the importer refuses, or a path that is gone: final, never retried (04 §3.6). The
/// code and the text for the hub; any other error comes back as it is.
fn refusal(e: Error) -> Result<(String, &'static str)> {
    match e {
        Error::Invalid(m) => {
            let code = m
                .split(':')
                .next()
                .filter(|c| c.starts_with("E_"))
                .unwrap_or("E_FORMAT_UNKNOWN")
                .to_string();
            Ok((code, "CORTEX could not read this source."))
        }
        Error::NotFound(_) => Ok(("E_NOT_FOUND".into(), "The path does not exist any more.")),
        Error::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(("E_NOT_FOUND".into(), "The path does not exist any more."))
        }
        e => Err(e),
    }
}

/// The end of an import, as the daemon tells it to the window.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ImportEnd {
    /// The source, if the job belonged to one.
    pub source_id: Option<String>,
    /// Its state now.
    pub status: Option<Status>,
    /// What the job answers.
    pub result: Value,
    /// New records or versions were stored (chunks are due).
    pub stored: bool,
}

fn finish_source(
    conn: &Connection,
    src: &Source,
    job: &Job,
    report: &registry::ImportReport,
    outline: &Outline,
    now: i64,
) -> Result<Status> {
    let status = match (outline.status, outline.code) {
        ("error", Some("E_NOT_READABLE")) => Status::NotReadable,
        ("error", _) => Status::Error,
        ("partial", _) => Status::Partial,
        _ if src.watch && can_watch(&src.kind) => Status::Watching,
        _ => Status::UpToDate,
    };
    let text = match (status, outline.code) {
        (Status::NotReadable, _) => Some(format!(
            "{} stores this in a format CORTEX can't read yet.",
            src.label
        )),
        (Status::Error, _) => Some(format!(
            "This looks like a {} source, but nothing could be read from it.",
            src.label
        )),
        _ => None,
    };
    let skipped: u64 = outline.warnings.values().sum();
    let counters = json!({
        "records": src.records + report.stats.new + report.stats.versions,
        "new": report.stats.new, "duplicates": report.stats.duplicates, "versions": report.stats.versions,
        "excluded": report.stats.excluded, "conversations": report.conversations, "empty": report.empty,
        "skipped": skipped, "unknown_types": outline.unknown_types, "warnings": outline.warnings,
    });
    let done = !matches!(status, Status::Error | Status::NotReadable);
    conn.execute(
        "UPDATE sources SET status = ?2, error = ?3, last_error_code = ?4,
                last_import_at = CASE WHEN ?5 THEN ?6 ELSE last_import_at END,
                imported_at = CASE WHEN ?5 THEN coalesce(imported_at, ?6) ELSE imported_at END,
                stats = ?7
          WHERE id = ?1",
        params![
            src.id,
            status.db(),
            text,
            outline.code,
            done,
            now,
            counters.to_string()
        ],
    )?;
    // 04 §17.3: the factors follow the real result of a first, complete import
    if status == Status::UpToDate && report.stats.new > 0 && report.stats.duplicates == 0 {
        let bytes = src
            .estimate
            .as_ref()
            .and_then(|e| e.get("bytes"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let started: Option<i64> = conn
            .query_row(
                "SELECT started_at FROM jobs WHERE id = ?1",
                [&job.id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Factors::learn(
            conn,
            &src.kind,
            bytes,
            report.stats.new,
            started.map_or(0, |s| now - s),
            now,
        )?;
    }
    Ok(status)
}

/// Run an `import_path` job. A job the hub queued (its payload names the source) moves the source
/// through `importing` to its end state — `up_to_date`, `watching`, `partial`, `not_readable` or
/// `error` with the code of 04 §18 — and a recognised source that yields nothing never ends
/// quietly (04 §0 rule 4). A job without a source is the plain import of a path, unchanged.
pub fn run_import_job(db: &Db, clock: &dyn Clock, job: &Job) -> Result<ImportEnd> {
    let text = |k: &str| {
        job.payload
            .get(k)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let path = text("path").unwrap_or_default();
    let kind = text("kind");
    let Some(source_id) = text("source_id") else {
        let report =
            registry::import_path_job(db, clock, Path::new(&path), kind.as_deref(), Some(&job.id))?;
        let v = serde_json::to_value(&report)?;
        jobs::done(&db.writer(), &job.id, &v, clock.now_ms())?;
        return Ok(ImportEnd {
            source_id: None,
            status: None,
            stored: report.stats.new + report.stats.versions > 0,
            result: v,
        });
    };
    let src = {
        let w = db.writer();
        conn_importing(&w, &source_id)?;
        get(&w, &source_id)?
    };
    let kind = kind.unwrap_or_else(|| src.kind.clone());
    // the answer to "Whose words are these?" travels with the job; kinds that are not asked keep
    // the default of their importer
    let whose = if asks_whose(&kind) {
        text("whose").as_deref().map(parse_whose).transpose()?
    } else {
        None
    };
    let fail = |code: &str, msg: &str| -> Result<ImportEnd> {
        let w = db.writer();
        jobs::fail(
            &w,
            &job.id,
            jobs::ErrorKind::Permanent,
            code,
            msg,
            None,
            clock.now_ms(),
        )?;
        w.execute(
            "UPDATE sources SET status = 'error', error = ?2, last_error_code = ?3 WHERE id = ?1",
            params![source_id, msg, code],
        )?;
        Ok(ImportEnd {
            source_id: Some(source_id.clone()),
            status: Some(Status::Error),
            result: json!({"error": code}),
            stored: false,
        })
    };
    let read = read_and_store(
        db,
        clock,
        Path::new(&path),
        &source_id,
        &kind,
        whose,
        &job.id,
    )?;
    let (report, outline) = match read {
        Ok(x) => x,
        Err(e) => {
            let (code, text) = refusal(e)?;
            return fail(&code, text);
        }
    };
    let mut v = serde_json::to_value(&report)?;
    let now = clock.now_ms();
    let mut w = db.writer();
    let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let status = finish_source(&tx, &src, job, &report, &outline, now)?;
    v["source_status"] = json!(status.as_str());
    match status {
        Status::Error | Status::NotReadable => jobs::fail(
            &tx,
            &job.id,
            jobs::ErrorKind::Permanent,
            outline.code.unwrap_or("E_FORMAT_EMPTY"),
            "nothing could be read from this source",
            None,
            now,
        )?,
        _ => jobs::done(&tx, &job.id, &v, now)?,
    }
    tx.commit()?;
    Ok(ImportEnd {
        source_id: Some(source_id),
        status: Some(status),
        stored: report.stats.new + report.stats.versions > 0,
        result: v,
    })
}

fn conn_importing(conn: &Connection, source_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE sources SET status = 'importing' WHERE id = ?1 AND status IN ('queued','found','active','up_to_date','watching','partial','error')",
        [source_id],
    )?;
    Ok(())
}

/// A job of a source starts running: the source is `importing` (04 §13.2 `queued` →).
pub fn job_started(conn: &Connection, job: &Job) -> Result<Option<String>> {
    let Some(id) = job.payload.get("source_id").and_then(Value::as_str) else {
        return Ok(None);
    };
    if !matches!(job.kind.as_str(), "import_source" | "import_path") {
        return Ok(None);
    }
    conn_importing(conn, id)?;
    Ok(Some(id.to_string()))
}

/// After a job of a source ran or failed. The Claude Code backlog job sets `watching` itself when it
/// is done: a source that is not to be watched ends `up_to_date` instead, and the estimate factors
/// follow the real result. A job that failed for good leaves its source in `error`. Returns the
/// state now, for jobs that belong to a source. Must run in a write transaction.
pub fn job_ended(conn: &Connection, job_id: &str, now: i64) -> Result<Option<(String, Status)>> {
    let job = jobs::get(conn, job_id)?;
    let Some(id) = job
        .payload
        .get("source_id")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return Ok(None);
    };
    if !matches!(job.kind.as_str(), "import_source" | "import_path") {
        return Ok(None);
    }
    let src = get(conn, &id)?;
    match (job.kind.as_str(), job.status.as_str()) {
        ("import_source", "done") => {
            conn.execute(
                "UPDATE sources SET status = CASE WHEN watch = 1 THEN 'watching' ELSE 'up_to_date' END,
                        error = NULL, last_error_code = NULL WHERE id = ?1",
                [&id],
            )?;
            let count = |k: &str| {
                job.progress_detail
                    .get(k)
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            if count("new") > 0 && count("duplicates") == 0 {
                let bytes = src
                    .estimate
                    .as_ref()
                    .and_then(|e| e.get("bytes"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let started: Option<i64> = conn
                    .query_row("SELECT started_at FROM jobs WHERE id = ?1", [job_id], |r| {
                        r.get(0)
                    })
                    .optional()?
                    .flatten();
                Factors::learn(
                    conn,
                    &src.kind,
                    bytes,
                    count("new"),
                    started.map_or(0, |s| now - s),
                    now,
                )?;
            }
        }
        (_, "failed") if !matches!(src.status, Status::Error | Status::NotReadable) => {
            conn.execute(
                "UPDATE sources SET status = 'error', error = ?2, last_error_code = ?3 WHERE id = ?1",
                params![
                    id,
                    "The import stopped with an error.",
                    job.error_code.as_deref().unwrap_or("E_JOB")
                ],
            )?;
        }
        // done `import_path`: its runner set the state. Paused or cancelled between files: the action
        // that did it set the state. Waiting for a retry: still importing.
        _ => {}
    }
    Ok(Some((id.clone(), get(conn, &id)?.status)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for s in Status::ALL {
            assert_eq!(Status::from_db(s.db()), s);
        }
        assert_eq!(Status::Discovered.db(), "found");
        assert_eq!(Status::from_db("active"), Status::UpToDate);
        for a in Action::ALL {
            assert_eq!(Action::from_name(a.name()), Some(a));
        }
        assert_eq!(Action::from_name("delete"), None);
    }

    /// Critic 8A X2: the comparison tools never stand under "Voice & files".
    #[test]
    fn tools_have_their_own_groups() {
        for k in [
            "notion",
            "tana",
            "capacities",
            "logseq",
            "roam",
            "heptabase",
            "mem",
            "reflect",
            "mymind",
            "day_one",
        ] {
            assert_eq!(group_of(k), "notes", "{k}");
        }
        for k in ["kindle", "readwise", "pocket"] {
            assert_eq!(group_of(k), "reading", "{k}");
        }
        for k in ["todoist", "things"] {
            assert_eq!(group_of(k), "tasks", "{k}");
        }
        for k in ["pdf", "docx", "image", "text", "csv", "web"] {
            assert_eq!(group_of(k), "files", "{k}");
        }
    }

    /// The table of 04 §13.2, row by row.
    #[test]
    fn transition_table() {
        use Action as A;
        use Status as S;
        let t = |s, kind| allowed(s, kind, true);
        assert_eq!(
            t(S::Discovered, "codex_cli"),
            [A::BringIn, A::KeepOut, A::Later]
        );
        assert_eq!(t(S::AwaitingAuthorship, "obsidian"), [A::Whose]);
        assert_eq!(t(S::Later, "codex_cli"), [A::BringIn, A::KeepOut]);
        assert_eq!(t(S::KeptOut, "codex_cli"), [A::BringIn]);
        assert_eq!(t(S::Queued, "codex_cli"), [A::Pause, A::Cancel]);
        assert_eq!(t(S::Importing, "codex_cli"), [A::Pause, A::Cancel]);
        assert_eq!(t(S::Paused, "codex_cli"), [A::Resume, A::Cancel]);
        assert_eq!(
            t(S::Watching, "claude_code"),
            [A::StopWatching, A::ImportAgain, A::Pause]
        );
        assert_eq!(t(S::UpToDate, "claude_code"), [A::ImportAgain, A::Watch]);
        // "Watch for changes" only where it is possible
        assert_eq!(t(S::UpToDate, "codex_cli"), [A::ImportAgain]);
        assert_eq!(t(S::Partial, "antigravity"), [A::ImportAgain]);
        assert_eq!(t(S::Error, "cursor"), [A::ImportAgain]);
        assert_eq!(t(S::Missing, "obsidian"), [A::Locate, A::Remove]);
        assert_eq!(t(S::NotReadable, "windsurf"), [A::Remove]);
        assert_eq!(t(S::RequestExpired, "chatgpt_export"), [A::Remove]);
        for s in [
            S::NeedsIdentity,
            S::NeedsPermission,
            S::ExportRequested,
            S::Removed,
        ] {
            assert_eq!(t(s, "claude_code").len(), 0);
        }
        // a row that only stands for an export request has nothing to import
        assert_eq!(allowed(S::Discovered, "chatgpt_export", false).len(), 0);
    }

    #[test]
    fn keep_out_rule_lines_parse() {
        for line in [
            keep_out_line("claude_code", Some("/Users/lena/.claude/projects")),
            keep_out_line("chatgpt_export", Some("/Users/lena/Downloads/chat gpt.zip")),
            keep_out_line("chatgpt_export", None),
        ] {
            assert!(exclude::parse(&line).is_ok(), "{line}");
        }
        assert_eq!(
            keep_out_line("claude_code", Some("/x/.claude/projects")),
            "source:claude_code"
        );
        assert_eq!(
            keep_out_line("chatgpt_export", Some("/x/Downloads/chat gpt.zip")),
            "source:chatgpt_export path:\"/x/Downloads/chat gpt.zip\""
        );
    }

    #[test]
    fn whose_answers() {
        assert_eq!(parse_whose("mine").ok(), Some(Whose::Mine));
        assert_eq!(parse_whose("someone_else").ok(), Some(Whose::Others));
        assert!(parse_whose("ours").is_err());
    }
}
