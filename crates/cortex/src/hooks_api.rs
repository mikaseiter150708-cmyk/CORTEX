//! The service side of the Claude Code hooks (07 §3) and of their installation (07 §3.8, §7 "Hooks").
//!
//! * `POST /api/hooks/{session_start|prompt|pre_tool|stop|session_end}` — socket only. The answer is
//!   the finished stdout JSON of the hook (`{}` = print nothing). The service plans with 200 ms; a
//!   hook that would take longer answers `{}` (fail open, 07 §0 rule 5).
//! * `GET /api/hooks/status`, `POST /api/hooks/install`, `POST /api/hooks/uninstall` — the installer of
//!   `hooks_install` for the app's Set-Up screen, with a `config_installs` row per change.
//! * `POST /api/hooks/record` — the CLI reports an install it made itself (socket only).
//! * `GET /api/hooks/metrics` — p50/p95 per hook event (numbers only).
//!
//! Recall itself is the recall engine's (`POST /api/recall`, 05 §18): the hooks ask it like any
//! other client, over the service's own socket, so the lock, the agent's rights and the recall log
//! apply exactly as for MCP. While no recall route exists the hooks add nothing.

use crate::api::Via;
use crate::error::{ApiError, ApiResult};
use crate::hooks_install as inst;
use crate::state::State;
use axum::extract::{Extension, Path as AxPath, Query, State as AxState};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::jobs;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the service plans with for one hook (07 §3.1: the hook's own deadline is 250 ms).
pub const PLAN: Duration = Duration::from_millis(200);
/// The recall call inside a hook.
const RECALL_DEADLINE: Duration = Duration::from_millis(180);
/// Longest context handed to Claude Code (07 §3.4).
pub const MAX_CONTEXT_CHARS: usize = 9_000;
/// Prompts shorter than this are not recalled for (07 §3.4).
pub const MIN_PROMPT_CHARS: usize = 12;
/// Sessions remembered for deduplication: at most this many, each for 24 h (07 §3.4).
const MAX_SESSIONS: usize = 256;
const SESSION_TTL_MS: i64 = 24 * 3_600_000;
/// Refs remembered per session.
const MAX_REFS: usize = 512;
/// Project detection cache (07 §5: LRU 512).
const MAX_PROJECTS: usize = 512;
const PROJECT_TTL_MS: i64 = 600_000;
/// Latency samples kept per event.
const SAMPLES: usize = 256;
/// The client every hook speaks for.
pub const CLIENT: &str = "claude-code";
/// The note asking the person to allow Claude Code (07 §3.3).
pub const APPROVAL_NOTE: &str =
    "CORTEX: allow Claude Code in the CORTEX menu bar to use your memory.";

/// Where the recall engine is asked.
#[derive(Debug, Clone)]
pub enum RecallTarget {
    /// The service's own socket (production).
    OwnSocket,
    /// Another socket (tests).
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "tests point recall at a stand-in")
    )]
    Socket(PathBuf),
}

/// What the service remembers about one Claude Code session (in memory only).
#[derive(Debug, Default, Clone)]
struct Session {
    seen_at: i64,
    brief_at: Option<i64>,
    last_prompt: Option<String>,
    /// ref → given by the session start (`true`) or by a prompt (`false`)
    refs: HashMap<String, bool>,
}

/// The hooks' in-memory state: bounded (20 §3.2), lost on restart (nothing in it is a record).
pub struct Hooks {
    target: RecallTarget,
    sessions: Mutex<HashMap<String, Session>>,
    projects: Mutex<HashMap<PathBuf, (i64, Project)>>,
    nagged_on: Mutex<Option<String>>,
    latency: Mutex<HashMap<&'static str, VecDeque<u32>>>,
}

/// A detected project (07 §3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Project {
    /// The Git root, or the folder itself.
    pub root: Option<PathBuf>,
    /// `prj_…` when the folder is a known project.
    pub id: Option<String>,
    /// Its name.
    pub name: Option<String>,
}

impl Project {
    /// The hint for recall: the project id, else the folder.
    #[must_use]
    pub fn hint(&self) -> Option<String> {
        self.id
            .clone()
            .or_else(|| self.root.as_ref().map(|r| r.to_string_lossy().into_owned()))
    }
    fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| {
            self.root
                .as_ref()
                .and_then(|r| r.file_name())
                .map_or_else(|| "none".into(), |n| n.to_string_lossy().into_owned())
        })
    }
}

impl Hooks {
    fn new(target: RecallTarget) -> Self {
        Self {
            target,
            sessions: Mutex::new(HashMap::new()),
            projects: Mutex::new(HashMap::new()),
            nagged_on: Mutex::new(None),
            latency: Mutex::new(HashMap::new()),
        }
    }
    fn session(&self, id: &str, now: i64) -> Session {
        let mut m = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        m.retain(|_, s| now - s.seen_at < SESSION_TTL_MS);
        m.get(id).cloned().unwrap_or_default()
    }
    fn save(&self, id: &str, mut s: Session, now: i64) {
        if id.is_empty() {
            return;
        }
        s.seen_at = now;
        if s.refs.len() > MAX_REFS {
            s.refs.clear(); // repeating a few lines is better than growing without end
        }
        let mut m = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if m.len() >= MAX_SESSIONS && !m.contains_key(id) {
            if let Some(oldest) = m
                .iter()
                .min_by_key(|(_, s)| s.seen_at)
                .map(|(k, _)| k.clone())
            {
                m.remove(&oldest);
            }
        }
        m.insert(id.to_string(), s);
    }
    fn forget(&self, id: &str) {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
    }
    fn sample(&self, event: &'static str, ms: u32) {
        let mut m = self
            .latency
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let q = m.entry(event).or_default();
        if q.len() >= SAMPLES {
            q.pop_front();
        }
        q.push_back(ms);
    }
}

/// The routes with recall over the service's own socket.
pub fn routes() -> Router<Arc<State>> {
    routes_with(RecallTarget::OwnSocket)
}

/// The routes with a given recall target.
pub fn routes_with(target: RecallTarget) -> Router<Arc<State>> {
    let h = Arc::new(Hooks::new(target));
    Router::new()
        .route("/api/hooks/status", get(status_route))
        .route("/api/hooks/metrics", get(metrics_route))
        .route("/api/hooks/install", post(install_route))
        .route("/api/hooks/uninstall", post(uninstall_route))
        .route("/api/hooks/record", post(record_route))
        .route("/api/hooks/{event}", post(hook_route))
        .layer(Extension(h))
}

/// The input of every hook (07 §3.2), tolerant: unknown fields are ignored, missing ones empty.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct HookInput {
    /// Claude Code's session.
    pub session_id: String,
    /// The transcript file of the session.
    pub transcript_path: String,
    /// Working directory.
    pub cwd: String,
    /// `SessionStart`, …
    pub hook_event_name: String,
    /// Permission mode.
    pub permission_mode: String,
    /// `SessionStart`: `startup|resume|clear|compact`.
    pub source: String,
    /// `UserPromptSubmit`: the prompt.
    pub prompt: String,
    /// `PreToolUse`: the tool.
    pub tool_name: String,
    /// `PreToolUse`: its input.
    pub tool_input: Value,
    /// `PreToolUse`: its id.
    pub tool_use_id: String,
    /// `Stop`: a stop hook is already running.
    pub stop_hook_active: bool,
    /// `SessionEnd`: `clear|logout|prompt_input_exit|other`.
    pub reason: String,
    /// `CLAUDE_PROJECT_DIR`, when the hook saw it.
    pub claude_project_dir: String,
}

async fn hook_route(
    AxState(s): AxState<Arc<State>>,
    Extension(h): Extension<Arc<Hooks>>,
    via: Option<Extension<Via>>,
    caller: Option<Extension<crate::caller::Caller>>,
    AxPath(event): AxPath<String>,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    if via.map(|Extension(v)| v) != Some(Via::Uds) {
        return Err(ApiError::new(
            "NOT_FOUND",
            "the hooks answer on the Unix socket only",
        ));
    }
    // The hooks are Claude Code's and read with Claude Code's approval: only Claude Code (as the
    // service sees it, spec 23 §2) or the person may call them, not another agent or a script.
    let ok = caller.is_some_and(|Extension(c)| {
        c.is_person() || c.class == crate::caller::Class::Agent(CLIENT.into())
    });
    if !ok {
        return Ok(Json(json!({})));
    }
    let ev: &'static str = match event.as_str() {
        "session_start" => "session_start",
        "prompt" => "prompt",
        "pre_tool" => "pre_tool",
        "stop" => "stop",
        "session_end" => "session_end",
        _ => return Err(ApiError::new("NOT_FOUND", "no such hook")),
    };
    let input: HookInput = if body.iter().all(u8::is_ascii_whitespace) {
        HookInput::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|_| ApiError::new("INVALID_ARGUMENT", "the hook input is not JSON"))?
    };
    let start = Instant::now();
    let work = async {
        match ev {
            "session_start" => session_start(&s, &h, &input).await,
            "prompt" => prompt(&s, &h, &input).await,
            "pre_tool" => pre_tool(&s, &h, &input).await,
            "stop" => {
                stop(&s, &input);
                json!({})
            }
            _ => {
                session_end(&s, &h, &input);
                json!({})
            }
        }
    };
    let out = tokio::time::timeout(PLAN, work).await.unwrap_or_else(|_| {
        tracing::warn!(event = "hooks.over_plan", hook = ev);
        json!({})
    });
    h.sample(
        ev,
        u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX),
    );
    Ok(Json(out))
}

async fn read<T: Send + 'static>(
    s: &Arc<State>,
    f: impl FnOnce(&rusqlite::Connection) -> cortex_core::Result<T> + Send + 'static,
) -> Option<T> {
    let s = s.clone();
    tokio::task::spawn_blocking(move || {
        let r = s.db().reader()?;
        f(&r)
    })
    .await
    .ok()
    .and_then(Result::ok)
}

/// Has the person allowed Claude Code (07 §2.3)? Unknown counts as no (fail closed).
pub fn approved(conn: &rusqlite::Connection) -> cortex_core::Result<bool> {
    let a: Option<String> = conn
        .query_row(
            "SELECT approval FROM agent_clients WHERE slug = ?1",
            [CLIENT],
            |r| r.get(0),
        )
        .optional()?;
    Ok(a.as_deref() == Some("approved"))
}

fn setting_u64(conn: &rusqlite::Connection, key: &str, default: u64) -> u64 {
    cortex_core::db::get_setting(conn, key)
        .ok()
        .flatten()
        .and_then(|v| v.as_u64())
        .unwrap_or(default)
}

fn setting_str(conn: &rusqlite::Connection, key: &str, default: &str) -> String {
    cortex_core::db::get_setting(conn, key)
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| default.to_string())
}

/// The Git root of a folder: `.git` searched upwards, at most 8 levels (07 §3.2).
#[must_use]
pub fn git_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .take(9)
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Project of a hook (07 §3.2): `cwd` (or `CLAUDE_PROJECT_DIR`) → Git root → `projects.path`.
async fn detect_project(s: &Arc<State>, h: &Hooks, input: &HookInput) -> Project {
    let base = if input.claude_project_dir.is_empty() {
        &input.cwd
    } else {
        &input.claude_project_dir
    };
    if base.is_empty() {
        return Project::default();
    }
    let base = PathBuf::from(base);
    let now = s.now();
    if let Some((at, p)) = h
        .projects
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&base)
    {
        if now - at < PROJECT_TTL_MS {
            return p.clone();
        }
    }
    let root = git_root(&base).unwrap_or_else(|| base.clone());
    let (r2, b2) = (
        root.to_string_lossy().into_owned(),
        base.to_string_lossy().into_owned(),
    );
    let known = read(s, move |c| {
        Ok(c.query_row(
            "SELECT id, name FROM projects WHERE path IN (?1, ?2) ORDER BY path = ?1 DESC LIMIT 1",
            params![r2, b2],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?)
    })
    .await
    .flatten();
    let p = Project {
        root: Some(root),
        id: known.as_ref().map(|k| k.0.clone()),
        name: known.map(|k| k.1),
    };
    let mut m = h
        .projects
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if m.len() >= MAX_PROJECTS {
        if let Some(oldest) = m
            .iter()
            .min_by_key(|(_, (at, _))| *at)
            .map(|(k, _)| k.clone())
        {
            m.remove(&oldest);
        }
    }
    m.insert(base, (now, p.clone()));
    p
}

/// Ask the recall engine. `None` when there is none, it failed, or it was too slow.
async fn recall(s: &Arc<State>, h: &Hooks, body: Value) -> Option<String> {
    let sock = match &h.target {
        RecallTarget::OwnSocket => s.home().socket(),
        RecallTarget::Socket(p) => p.clone(),
    };
    let res = tokio::task::spawn_blocking(move || {
        crate::hook::request(&sock, "/api/recall", &body, RECALL_DEADLINE)
    })
    .await
    .ok()?;
    match res {
        Ok((200, b)) => {
            let v: Value = serde_json::from_slice(&b).ok()?;
            let text = v
                .get("packed")
                .or_else(|| v.get("text"))
                .and_then(Value::as_str)?
                .trim()
                .to_string();
            (!text.is_empty()).then_some(text)
        }
        Ok((st, _)) => {
            tracing::debug!(event = "hooks.recall_status", status = st);
            None
        }
        Err(kind) => {
            tracing::debug!(event = "hooks.recall_failed", kind = %kind);
            None
        }
    }
}

/// The conversation key of a Claude Code session (`claude_code:<session>`, 04 §6.1).
fn conv_key(session: &str) -> Option<String> {
    (!session.is_empty()).then(|| format!("claude_code:{session}"))
}

fn context(event: &str, text: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}})
}

fn today(s: &State) -> String {
    jiff::Timestamp::from_millisecond(s.now()).map_or_else(
        |_| String::new(),
        |t| {
            jiff::tz::TimeZone::system()
                .to_datetime(t)
                .strftime("%Y-%m-%d")
                .to_string()
        },
    )
}

/// Not allowed yet: once a day a line for the person and a request to the app (07 §3.3). The
/// request is a real one (`agent_approvals`, like the first read of an MCP client, 07 §2.3), so the
/// shell can show its panel and allow Claude Code with Touch ID. "Never" stays silent.
async fn nag_once_a_day(s: &Arc<State>, h: &Hooks) -> Value {
    let day = today(s);
    {
        let last = h
            .nagged_on
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.as_deref() == Some(day.as_str()) {
            return json!({});
        }
    }
    let s2 = s.clone();
    let standing = tokio::task::spawn_blocking(move || open_request(&s2))
        .await
        .ok()
        .and_then(Result::ok);
    let request = match standing {
        Some(cortex_tools::approval::Standing::Denied) => return json!({}),
        Some(cortex_tools::approval::Standing::Pending { request, .. }) => Some(request),
        _ => None,
    };
    *h.nagged_on
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(day);
    s.emit(
        "agent.approval_requested",
        json!({"request": request, "client": CLIENT, "display_name": "Claude Code", "reason": "hooks"}),
    );
    if let (Some(r), Some(tx)) = (&request, s.mcp_asks().get()) {
        // a closed app is started in the background with the request (07 §2.3 step 3)
        let _ = tx.send(json!({"request": r, "client": CLIENT}));
    }
    json!({ "systemMessage": APPROVAL_NOTE })
}

/// The Claude Code profile (the MCP one when it exists, else one for the hooks) and its open
/// approval request.
fn open_request(s: &State) -> Result<cortex_tools::approval::Standing, cortex_tools::ToolError> {
    use cortex_tools::clients;
    let w = s.db().writer();
    let c = match clients::by_slug(&w, CLIENT)? {
        Some(c) => c,
        None => {
            let k = clients::known_by_slug(CLIENT);
            let id = clients::Identity {
                slug: CLIENT.into(),
                display_name: "Claude Code".into(),
                vendor: k.map(|k| k.vendor).or_else(|| Some("Anthropic".into())),
                locality: "cloud".into(),
                fingerprint: format!("hook:{CLIENT}"),
                ui_control: false,
            };
            clients::upsert(&w, &id, "hook", s.now())?
        }
    };
    cortex_tools::approval::standing(&w, &c, "hook", s.now())
}

async fn session_start(s: &Arc<State>, h: &Arc<Hooks>, input: &HookInput) -> Value {
    if !read(s, approved).await.unwrap_or(false) {
        return nag_once_a_day(s, h).await;
    }
    let now = s.now();
    let mut sess = h.session(&input.session_id, now);
    let source = if input.source.is_empty() {
        "startup"
    } else {
        input.source.as_str()
    };
    if source == "resume" {
        // 07 §3.3: on resume only when critical lessons came in since this session's brief
        if let Some(at) = sess.brief_at {
            let fresh = read(s, move |c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM lessons WHERE status = 'active' AND severity = 'critical' AND max(created_at, updated_at) > ?1",
                    [at],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .await
            .unwrap_or(0);
            if fresh == 0 {
                return json!({});
            }
        }
    }
    let project = detect_project(s, h, input).await;
    let budget = read(s, |c| {
        Ok(setting_u64(c, "hooks.session_start.budget_tokens", 1_500))
    })
    .await
    .unwrap_or(1_500);
    let body = json!({
        "query": format!("project brief: {}", project.label()),
        "project": project.hint(),
        "budget_tokens": budget,
        "mode": "brief",
        "format": "cortex_memory",
        "client": CLIENT,
        "session_id": input.session_id,
        "conv_key": conv_key(&input.session_id),
        "channel": "hook",
        "tool": "hook:SessionStart",
    });
    let Some(text) = recall(s, h, body).await else {
        return json!({});
    };
    if blank(&text) {
        // nothing for this project: no empty block (as for prompts, 07 §3.4)
        return json!({});
    }
    let text = cap(&text, MAX_CONTEXT_CHARS);
    for r in item_refs(&text) {
        sess.refs.insert(r, true);
    }
    sess.brief_at = Some(now);
    h.save(&input.session_id, sess, now);
    context("SessionStart", &text)
}

/// A `<cortex_memory>` block with nothing between its tags.
#[must_use]
pub fn blank(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .all(|l| l.starts_with("<cortex_memory") || l.starts_with("</cortex_memory"))
}

/// Should a prompt be recalled for (07 §3.4)?
#[must_use]
pub fn worth_recalling(prompt: &str) -> bool {
    let p = prompt.trim();
    p.chars().count() >= MIN_PROMPT_CHARS && !p.starts_with('/') && !p.starts_with('#')
}

async fn prompt(s: &Arc<State>, h: &Arc<Hooks>, input: &HookInput) -> Value {
    let p = input.prompt.trim().to_string();
    if !worth_recalling(&p) {
        return json!({});
    }
    let now = s.now();
    let mut sess = h.session(&input.session_id, now);
    if sess.last_prompt.as_deref() == Some(p.as_str()) {
        return json!({});
    }
    sess.last_prompt = Some(p.clone());
    h.save(&input.session_id, sess.clone(), now);
    if !read(s, approved).await.unwrap_or(false) {
        return json!({});
    }
    let project = detect_project(s, h, input).await;
    let budget = read(s, |c| {
        Ok(setting_u64(c, "hooks.prompt.budget_tokens", 1_200))
    })
    .await
    .unwrap_or(1_200);
    let body = json!({
        "query": p,
        "project": project.hint(),
        "budget_tokens": budget,
        "format": "cortex_memory",
        "client": CLIENT,
        "session_id": input.session_id,
        "conv_key": conv_key(&input.session_id),
        "channel": "hook",
        "tool": "hook:UserPromptSubmit",
    });
    let Some(text) = recall(s, h, body).await else {
        return json!({});
    };
    let Some(text) = dedupe(&text, &sess.refs) else {
        return json!({});
    };
    let text = cap(&text, MAX_CONTEXT_CHARS);
    let mut sess = h.session(&input.session_id, now);
    for r in item_refs(&text) {
        sess.refs.entry(r).or_insert(false);
    }
    h.save(&input.session_id, sess, now);
    context("UserPromptSubmit", &text)
}

/// The sections whose lines are not repeated within a session (07 §3.4).
const ONCE: [(&str, &str, &str); 4] = [
    ("LESSONS", "lesson", "lessons"),
    ("PREFERENCES", "preference", "preferences"),
    ("DECISIONS", "decision", "decisions"),
    ("DEAD ENDS", "dead end", "dead ends"),
];

fn section_of(line: &str) -> Option<&'static str> {
    let l = line.trim();
    if l.starts_with("- ") || !l.contains(':') || l.starts_with('<') {
        return None;
    }
    let head = l.split([':', '(']).next().unwrap_or("").trim();
    if head.is_empty() || head.chars().any(char::is_lowercase) {
        return None;
    }
    Some(
        ONCE.iter()
            .find(|(h, _, _)| head == *h)
            .map_or("OTHER", |(h, _, _)| *h),
    )
}

/// The ref at the end of an item line (`- … [L:K2M9QX]`, `- … [les_4]`).
#[must_use]
pub fn line_ref(line: &str) -> Option<String> {
    let l = line.trim_end();
    if !l.trim_start().starts_with("- ") || !l.ends_with(']') {
        return None;
    }
    let open = l.rfind('[')?;
    let r = &l[open + 1..l.len() - 1];
    (!r.is_empty() && !r.contains(' ')).then(|| r.to_string())
}

/// The refs of the item lines of the sections given once per session.
#[must_use]
pub fn item_refs(text: &str) -> Vec<String> {
    let mut sec = "OTHER";
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(s) = section_of(line) {
            sec = s;
            continue;
        }
        if ONCE.iter().any(|(h, _, _)| *h == sec) {
            if let Some(r) = line_ref(line) {
                out.push(r);
            }
        }
    }
    out
}

/// Leave out lessons, preferences, decisions and dead ends this session already got, say so in one
/// line, and drop headings left without lines. `None` when nothing new is left (07 §3.4).
#[must_use]
pub fn dedupe(text: &str, given: &HashMap<String, bool>) -> Option<String> {
    let mut sec = "OTHER";
    let mut kept: Vec<(Option<&'static str>, &str)> = Vec::new(); // (heading of, line)
    let mut dropped: Vec<(&'static str, bool)> = Vec::new();
    let mut items = 0usize;
    for line in text.lines() {
        if let Some(s) = section_of(line) {
            sec = s;
            kept.push((Some(s), line));
            continue;
        }
        let once = ONCE.iter().any(|(h, _, _)| *h == sec);
        if let (true, Some(r)) = (once, line_ref(line)) {
            if let Some(from_start) = given.get(&r) {
                dropped.push((sec, *from_start));
                continue;
            }
        }
        if line.trim_start().starts_with("- ") {
            items += 1;
        }
        kept.push((None, line));
    }
    if items == 0 {
        return None;
    }
    // headings without a line under them go
    let mut out: Vec<&str> = Vec::new();
    for (i, (head, line)) in kept.iter().enumerate() {
        if head.is_some() {
            let has_items = kept[i + 1..]
                .iter()
                .take_while(|(h, _)| h.is_none())
                .any(|(_, l)| l.trim_start().starts_with("- "));
            if !has_items {
                continue;
            }
        }
        out.push(line);
    }
    let mut text = out.join("\n");
    if !dropped.is_empty() {
        let mut parts = Vec::new();
        for (h, one, many) in ONCE {
            let n = dropped.iter().filter(|(s, _)| *s == h).count();
            match n {
                0 => {}
                1 => parts.push(format!("1 {one}")),
                n => parts.push(format!("{n} {many}")),
            }
        }
        let from = if dropped.iter().all(|(_, start)| *start) {
            "from session start"
        } else {
            "from earlier in this session"
        };
        let note = format!("({} {from} still apply)", parts.join(", "));
        match text.rfind("</cortex_memory>") {
            Some(i) => text.insert_str(i, &format!("{note}\n")),
            None => {
                text.push('\n');
                text.push_str(&note);
            }
        }
    }
    Some(text)
}

/// At most `max` characters, cut at a line end, the closing tag kept (07 §3.4).
#[must_use]
pub fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let close = "</cortex_memory>";
    let tagged = text.trim_start().starts_with("<cortex_memory");
    let room = max.saturating_sub(if tagged { close.len() + 1 } else { 0 });
    let mut out = String::new();
    for line in text.lines() {
        if line.trim() == close {
            continue;
        }
        if out.chars().count() + line.chars().count() + 1 > room {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    if tagged {
        out.push_str(close);
    } else if out.ends_with('\n') {
        out.pop();
    }
    out
}

/// Severity rank (low 0 … critical 3).
fn rank(sev: &str) -> u8 {
    match sev {
        "critical" => 3,
        "high" => 2,
        "med" | "medium" => 1,
        _ => 0,
    }
}

/// `*` and `?` glob over the whole subject.
#[must_use]
pub fn glob(pattern: &str, subject: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = subject.chars().collect();
    let (mut pi, mut si) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// What a tool call is about: `Bash:<command>` or `Edit:<path>`, at most 500 characters (07 §3.5).
#[must_use]
pub fn tool_subject(tool: &str, input: &Value) -> String {
    let arg = ["command", "file_path", "notebook_path", "path"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .unwrap_or("");
    let arg: String = arg.chars().take(500).collect();
    format!("{tool}:{arg}")
}

/// Does a lesson's tool pattern (`Bash:rm -rf *`, or a pattern without a tool for any tool) match?
#[must_use]
pub fn pattern_matches(pattern: &str, tool: &str, subject: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return false;
    }
    let arg = subject.split_once(':').map_or("", |(_, a)| a);
    match pattern.split_once(':') {
        Some((t, _))
            if !t.is_empty()
                && !t.contains(' ')
                && t.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '*' || c == '|') =>
        {
            glob(pattern, subject)
                || (t.contains('|') && {
                    let rest = &pattern[t.len() + 1..];
                    t.split('|').any(|x| x == tool) && glob(rest, arg)
                })
        }
        _ => glob(pattern, arg) || glob(&format!("*{pattern}*"), arg),
    }
}

async fn pre_tool(s: &Arc<State>, h: &Arc<Hooks>, input: &HookInput) -> Value {
    if input.tool_name.is_empty() || !read(s, approved).await.unwrap_or(false) {
        return json!({});
    }
    let project = detect_project(s, h, input).await.id;
    let subject = tool_subject(&input.tool_name, &input.tool_input);
    let tool = input.tool_name.clone();
    let (subj, proj) = (subject.clone(), project.clone());
    let found = read(s, move |c| {
        let min = rank(&setting_str(c, "hooks.pre_tool.min_severity", "high"));
        let mode = setting_str(c, "hooks.pre_tool.mode", "context");
        let mut st = c.prepare_cached(
            "SELECT l.id, l.rule, l.severity, l.tool_patterns FROM lessons l
               LEFT JOIN spaces sp ON sp.id = l.space_id
              WHERE l.status = 'active' AND l.tool_patterns <> '[]'
                AND (l.space_id IS NULL OR (sp.ai_access = 'all' AND sp.sealed = 0))
                AND (l.project_id IS NULL OR l.project_id = ?1)
              ORDER BY CASE l.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'med' THEN 2 ELSE 3 END,
                       l.strength DESC
              LIMIT 500",
        )?;
        let rows = st.query_map([proj], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (id, rule, sev, pats) = row?;
            if rank(&sev) < min {
                continue;
            }
            let pats: Vec<String> = serde_json::from_str(&pats).unwrap_or_default();
            if pats.iter().any(|p| pattern_matches(p, &tool, &subj)) {
                hits.push((id, rule, sev));
                if hits.len() == 3 {
                    break;
                }
            }
        }
        Ok((hits, mode))
    })
    .await;
    let Some((hits, mode)) = found else {
        return json!({});
    };
    if hits.is_empty() {
        return json!({});
    }
    let lines: Vec<String> = hits
        .iter()
        .map(|(id, rule, sev)| format!("CORTEX lesson [{sev}]: {rule} [{id}]"))
        .collect();
    let text = lines.join("\n");
    // count the triggers and log the recall after answering (the hook does not wait for writes)
    {
        let s2 = s.clone();
        let ids: Vec<String> = hits.iter().map(|(id, ..)| id.clone()).collect();
        let (q, t2) = (subject, text.clone());
        tokio::task::spawn_blocking(move || {
            if let Err(e) = log_triggers(&s2, &ids, &q, project.as_deref(), &t2) {
                tracing::warn!(event = "hooks.pre_tool_log", error = %e);
            }
        });
    }
    if mode == "ask" && hits.iter().any(|(_, _, sev)| sev == "critical") {
        // a question to the person in Claude Code, never a block (07 §3.5)
        return json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "ask",
            "permissionDecisionReason": text,
        }});
    }
    context("PreToolUse", &text)
}

fn log_triggers(
    s: &State,
    ids: &[String],
    query: &str,
    project: Option<&str>,
    text: &str,
) -> cortex_core::Result<()> {
    let now = s.now();
    let mut w = s.db().writer();
    let tx = w.transaction()?;
    let rid = cortex_core::ids::new_id("rcl");
    let returned: Vec<Value> = ids
        .iter()
        .map(|i| json!({"t": "lesson", "id": i, "sec": "LESSONS"}))
        .collect();
    tx.execute(
        "INSERT INTO recall_log(id, client, channel, tool, query, project_id, returned, packed_text, tokens, latency_ms, created_at)
         VALUES (?1, ?2, 'hook', 'hook:PreToolUse', ?3, ?4, ?5, ?6, ?7, 0, ?8)",
        params![
            rid,
            CLIENT,
            query.chars().take(500).collect::<String>(),
            project,
            Value::Array(returned).to_string(),
            text,
            i64::try_from(text.len() / 4).unwrap_or(0),
            now
        ],
    )?;
    for id in ids {
        tx.execute(
            "UPDATE lessons SET times_triggered = times_triggered + 1, last_triggered_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        tx.execute(
            "INSERT INTO lesson_events(lesson_id, event, recall_id, client, at) VALUES (?1, 'triggered', ?2, ?3, ?4)",
            params![id, rid, CLIENT, now],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Read the session's transcript up to its end when Record Live may read the Claude Code folder and
/// the file lies inside it (never another path a hook names). Returns the conversation.
fn catch_up(s: &State, input: &HookInput) -> cortex_core::Result<Option<String>> {
    if !input.transcript_path.is_empty() {
        let file = PathBuf::from(&input.transcript_path);
        if let Some(root) = s.roots().agent("claude_code").map(Path::to_path_buf) {
            let inside = match (file.canonicalize(), root.canonicalize()) {
                (Ok(f), Ok(r)) => f.starts_with(&r),
                _ => false,
            };
            let may = {
                let r = s.db().reader()?;
                cortex_core::live::is_recording(&r)?
                    && cortex_core::hub::may_watch(&r, "claude_code", &root)?
            };
            if inside && may && file.extension().is_some_and(|x| x == "jsonl") {
                let st = cortex_core::ingest::run::tail_file(s.db(), s.clock(), &root, &file)?;
                if st.new + st.versions > 0 {
                    let w = s.db().writer();
                    jobs::enqueue(
                        &w,
                        "chunk",
                        &json!({}),
                        jobs::prio::CHUNK,
                        Some("chunk"),
                        s.now(),
                    )?;
                    drop(w);
                    s.emit(
                        "records.added",
                        json!({"ids": st.ids, "source": "claude_code", "live": true}),
                    );
                }
            }
        }
    }
    if input.session_id.is_empty() {
        return Ok(None);
    }
    let r = s.db().reader()?;
    Ok(r.query_row(
        "SELECT id FROM conversations WHERE conv_key = ?1 AND not_mine = 0",
        [format!("claude_code:{}", input.session_id)],
        |r| r.get(0),
    )
    .optional()?)
}

/// `Stop` (07 §3.6): answered at once; afterwards the transcript is read on and lesson detection for
/// the conversation is queued at its normal priority.
fn stop(s: &Arc<State>, input: &HookInput) {
    if input.stop_hook_active {
        return;
    }
    let (s, input) = (s.clone(), clone_input(input));
    tokio::task::spawn_blocking(move || {
        let res = (|| -> cortex_core::Result<()> {
            let Some(conv) = catch_up(&s, &input)? else {
                return Ok(());
            };
            let w = s.db().writer();
            jobs::enqueue(
                &w,
                cortex_core::lessons::STEP_DETECT,
                &json!({ "conversation": conv }),
                cortex_core::lessons::PRIORITY,
                Some(&format!("hook:detect_lessons:{conv}")),
                s.now(),
            )?;
            Ok(())
        })();
        match res {
            Ok(()) => s.wake_worker(),
            Err(e) => tracing::warn!(event = "hooks.stop_failed", error = %e),
        }
    });
}

/// `SessionEnd` (07 §3.7, 05 §1.1): the transcript is read to its end, the conversation rests, and
/// classify → detect_lessons → merge_lessons are queued for it at the session priority (rank 1), plus
/// directions. Answered at once.
fn session_end(s: &Arc<State>, h: &Hooks, input: &HookInput) {
    h.forget(&input.session_id);
    let (s, input) = (s.clone(), clone_input(input));
    tokio::task::spawn_blocking(move || {
        let res = (|| -> cortex_core::Result<Option<String>> {
            let Some(conv) = catch_up(&s, &input)? else {
                return Ok(None);
            };
            let w = s.db().writer();
            queue_session_end(&w, &conv, s.now())?;
            Ok(Some(conv))
        })();
        match res {
            Ok(Some(conv)) => {
                tracing::info!(event = "hooks.session_end", conversation = %conv, reason = %input.reason);
                s.wake_worker();
            }
            Ok(None) => {}
            Err(e) => tracing::warn!(event = "hooks.session_end_failed", error = %e),
        }
    });
}

/// Queue the work of a session that ended (05 §1.1).
pub fn queue_session_end(
    conn: &rusqlite::Connection,
    conversation: &str,
    now: i64,
) -> cortex_core::Result<String> {
    conn.execute(
        "UPDATE conversations SET resting = 1 WHERE id = ?1",
        [conversation],
    )?;
    let job = jobs::enqueue(
        conn,
        "classify",
        &json!({"conversation_id": conversation, "session_end": true}),
        cortex_core::lessons::PRIORITY_SESSION,
        Some(&format!("session_end:classify:{conversation}")),
        now,
    )?;
    cortex_core::directions::enqueue_directions(conn, now)?;
    Ok(job)
}

/// The rest of the chain of a session that ended, called by the job worker after `classify` and
/// `detect_lessons` (05 §1.1: J1 → J5 → J6 at priority rank 1). Other jobs pass through.
pub fn follow_session_chain(
    conn: &rusqlite::Connection,
    job: &jobs::Job,
    result: &Value,
    now: i64,
) -> cortex_core::Result<()> {
    if job.payload.get("session_end").and_then(Value::as_bool) != Some(true) {
        return Ok(());
    }
    let conversation = job
        .payload
        .get("conversation_id")
        .or_else(|| job.payload.get("conversation"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    match job.kind.as_str() {
        "classify" if !conversation.is_empty() => {
            jobs::enqueue(
                conn,
                cortex_core::lessons::STEP_DETECT,
                &json!({"conversation": conversation, "session_end": true}),
                cortex_core::lessons::PRIORITY_SESSION,
                Some(&format!("session_end:detect_lessons:{conversation}")),
                now,
            )?;
        }
        "detect_lessons" if result["candidates"].as_u64().unwrap_or(0) > 0 => {
            // one merge job at a time: an existing queued one is moved up instead of a second one
            let id = jobs::enqueue(
                conn,
                cortex_core::lessons::STEP_MERGE,
                &json!({}),
                cortex_core::lessons::PRIORITY_SESSION,
                Some(cortex_core::lessons::STEP_MERGE),
                now,
            )?;
            conn.execute(
                "UPDATE jobs SET priority = max(priority, ?2) WHERE id = ?1",
                params![id, cortex_core::lessons::PRIORITY_SESSION],
            )?;
        }
        _ => {}
    }
    Ok(())
}

fn clone_input(i: &HookInput) -> HookInput {
    HookInput {
        session_id: i.session_id.clone(),
        transcript_path: i.transcript_path.clone(),
        cwd: i.cwd.clone(),
        reason: i.reason.clone(),
        stop_hook_active: i.stop_hook_active,
        ..HookInput::default()
    }
}

// ---- installation for the app (07 §3.8, §7) ----

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct InstallBody {
    events: Option<Vec<String>>,
    scope: Option<String>,
    settings: Option<PathBuf>,
    dry_run: bool,
}

fn settings_path(s: &State, settings: Option<&Path>, scope: Option<&str>) -> ApiResult<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| s.home().root().to_path_buf());
    let roots = s.roots();
    let own = roots.base.is_some() && !roots.invented;
    let user = scope.unwrap_or("user") == "user";
    // the user scope lies in the home the service may look at (the discovery roots): a
    // development or test service never reaches the person's real ~/.claude
    let derived = match (settings, user, &roots.base) {
        (None, true, Some(base)) => Some(
            roots
                .agents
                .iter()
                .find(|a| a.kind == "claude_code")
                .and_then(|a| a.path.parent().map(|p| p.join("settings.json")))
                .unwrap_or_else(|| base.join(".claude/settings.json")),
        ),
        (None, true, None) => {
            return Err(ApiError::new(
                "FEATURE_DISABLED",
                "this service has no home folder with Claude Code settings",
            )
            .hint("A development service looks only at CORTEX_DISCOVERY_HOME."))
        }
        _ => None,
    };
    let p = match derived {
        Some(p) => p,
        None => inst::resolve_settings(settings, None, scope.unwrap_or("user"), &cwd)
            .map_err(|e| ApiError::new(e.code, e.message))?,
    };
    if !own && !roots.base.as_ref().is_some_and(|b| p.starts_with(b)) {
        return Err(ApiError::new(
            "PATH_NOT_ALLOWED",
            "a development or test service changes settings only inside its invented home",
        ));
    }
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !matches!(name, "settings.json" | "settings.local.json") || !p.is_absolute() {
        return Err(ApiError::new(
            "PATH_NOT_ALLOWED",
            "only a Claude Code settings.json (absolute path) can be changed",
        ));
    }
    Ok(p)
}

fn install_err(e: inst::InstallError) -> ApiError {
    ApiError::new(e.code, e.message)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct StatusQuery {
    settings: Option<PathBuf>,
    scope: Option<String>,
}

async fn status_route(
    AxState(s): AxState<Arc<State>>,
    Query(q): Query<StatusQuery>,
) -> ApiResult<Json<Value>> {
    let path = settings_path(&s, q.settings.as_deref(), q.scope.as_deref())?;
    let bin = inst::default_bin(s.home());
    let (_, v) = inst::read(&path).map_err(install_err)?;
    Ok(Json(status_json(&path, &bin, &v)))
}

/// The status as JSON (shared with the CLI).
#[must_use]
pub fn status_json(path: &Path, bin: &Path, v: &Value) -> Value {
    let st = inst::status(v, bin);
    json!({
        "settings": path,
        "bin": bin,
        "exists": path.exists(),
        "events": st.iter().map(|(e, s)| json!({"event": e, "state": s.word(), "optional": *e == "pre-tool"})).collect::<Vec<_>>(),
        "ok": st.iter().all(|(e, s)| *s == inst::EventState::Installed || (*e == "pre-tool" && *s == inst::EventState::Missing)),
        "warnings": inst::warnings(v),
        "block": inst::block(bin, &inst::DEFAULT_EVENTS),
    })
}

async fn install_route(
    AxState(s): AxState<Arc<State>>,
    Json(b): Json<InstallBody>,
) -> ApiResult<Json<Value>> {
    let path = settings_path(&s, b.settings.as_deref(), b.scope.as_deref())?;
    let events: Vec<&'static str> = match &b.events {
        Some(list) => inst::parse_events(&list.join(",")).map_err(install_err)?,
        None => inst::DEFAULT_EVENTS.to_vec(),
    };
    change(&s, &path, Some(&events), b.dry_run).await
}

async fn uninstall_route(
    AxState(s): AxState<Arc<State>>,
    Json(b): Json<InstallBody>,
) -> ApiResult<Json<Value>> {
    let path = settings_path(&s, b.settings.as_deref(), b.scope.as_deref())?;
    change(&s, &path, None, b.dry_run).await
}

async fn change(
    s: &Arc<State>,
    path: &Path,
    events: Option<&[&'static str]>,
    dry_run: bool,
) -> ApiResult<Json<Value>> {
    let bin = inst::default_bin(s.home());
    let (text, before, next) = inst::plan(path, &bin, events).map_err(install_err)?;
    let diff = inst::diff(&text, &inst::render(&next), &path.display().to_string());
    let warnings = inst::warnings(&before);
    if dry_run {
        return Ok(Json(
            json!({"settings": path, "changed": before != next, "diff": diff, "warnings": warnings, "applied": false}),
        ));
    }
    let a = inst::apply(
        path,
        &text,
        &before,
        &next,
        &inst::backup_dir(s.home()),
        s.now(),
    )
    .map_err(install_err)?;
    if a.changed {
        let s2 = s.clone();
        let (p, h, b) = (a.path.clone(), a.block_hash, a.backup.clone());
        let removed = events.is_none();
        let _ =
            tokio::task::spawn_blocking(move || record_install(&s2, &p, &h, b.as_deref(), removed))
                .await;
    }
    Ok(Json(json!({
        "settings": path, "changed": a.changed, "diff": a.diff, "backup": a.backup,
        "warnings": warnings, "applied": true, "note": if a.changed { inst::RESTART_NOTE } else { "" },
    })))
}

/// A `config_installs` row for an install, or `removed_at` for an uninstall (07 §2.12 step 7).
pub fn record_install(
    s: &State,
    path: &Path,
    hash: &[u8; 32],
    backup: Option<&Path>,
    removed: bool,
) -> cortex_core::Result<()> {
    let w = s.db().writer();
    let target = path.to_string_lossy();
    w.execute(
        "UPDATE config_installs SET removed_at = ?2 WHERE client_slug = ?3 AND kind = 'hooks' AND target_path = ?1 AND removed_at IS NULL",
        params![target, s.now(), CLIENT],
    )?;
    if !removed {
        w.execute(
            "INSERT INTO config_installs(client_slug, kind, target_path, block_hash, backup_path, installed_at) VALUES (?1, 'hooks', ?2, ?3, ?4, ?5)",
            params![CLIENT, target, hash.as_slice(), backup.map(|b| b.to_string_lossy().into_owned()), s.now()],
        )?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct RecordBody {
    settings: PathBuf,
    block_hash: String,
    backup: Option<PathBuf>,
    #[serde(default)]
    removed: bool,
}

async fn record_route(
    AxState(s): AxState<Arc<State>>,
    via: Option<Extension<Via>>,
    caller: Option<Extension<crate::caller::Caller>>,
    Json(b): Json<RecordBody>,
) -> ApiResult<Json<Value>> {
    if via.map(|Extension(v)| v) != Some(Via::Uds) {
        return Err(ApiError::new("NOT_FOUND", "socket only"));
    }
    // the install record is the person's (`cortex hooks install` at an allowed terminal, or the
    // app), never an agent's or a script's (D-069, finding 10)
    if !caller.is_some_and(|Extension(c)| c.is_person()) {
        return Err(ApiError::new(
            "AGENT_NOT_APPROVED",
            "This is only for the person in CORTEX, not for an AI agent or a script.",
        )
        .hint("Install the hooks in the CORTEX app or at a terminal you confirmed there."));
    }
    let mut hash = [0u8; 32];
    hex::decode_to_slice(&b.block_hash, &mut hash)
        .map_err(|_| ApiError::new("INVALID_ARGUMENT", "block_hash is 64 hex characters"))?;
    let s2 = s.clone();
    tokio::task::spawn_blocking(move || {
        record_install(&s2, &b.settings, &hash, b.backup.as_deref(), b.removed)
    })
    .await
    .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))??;
    Ok(Json(json!({"ok": true})))
}

async fn metrics_route(Extension(h): Extension<Arc<Hooks>>) -> Json<Value> {
    let m = h
        .latency
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut out = serde_json::Map::new();
    for (ev, q) in m.iter() {
        let mut v: Vec<u32> = q.iter().copied().collect();
        v.sort_unstable();
        let pct = |p: f64| -> u32 {
            if v.is_empty() {
                return 0;
            }
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "an index into at most 256 samples"
            )]
            let i = ((v.len() as f64 - 1.0) * p).round() as usize;
            v[i.min(v.len() - 1)]
        };
        out.insert(
            (*ev).to_string(),
            json!({"count": v.len(), "p50_ms": pct(0.5), "p95_ms": pct(0.95)}),
        );
    }
    Json(Value::Object(out))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]
mod tests {
    //! The hooks over a real Unix socket against a real record (key file, temporary folders), with
    //! a stand-in recall engine on a socket of its own.
    use super::*;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use cortex_core::keys::KeySource;
    use std::os::unix::fs::MetadataExt;

    struct Service {
        dir: tempfile::TempDir,
        rt: tokio::runtime::Runtime,
        sock: PathBuf,
        plain: PathBuf,
        state: Arc<State>,
        recall_calls: Arc<Mutex<Vec<Value>>>,
    }

    /// What the stand-in recall answers: `packed` text, after `delay`.
    type Answer = Arc<Mutex<(String, Duration)>>;

    fn start(answer: &Answer) -> Service {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("rec");
        let fake_home = dir.path().join("home");
        std::fs::create_dir_all(fake_home.join(".claude/projects")).unwrap();
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let uid = std::fs::metadata(&folder).unwrap().uid();
        let state = Arc::new(State::new(
            record,
            "t".repeat(64),
            uid,
            Roots::under(&fake_home),
        ));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let recall_sock = dir.path().join("recall.sock");
        let calls: Arc<Mutex<Vec<Value>>> = Arc::default();
        let inner: axum::Router = Router::new()
            .merge(routes_with(RecallTarget::Socket(recall_sock.clone())))
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                crate::lock::guard,
            ))
            .with_state(state.clone());
        let uds_app = inner.clone().layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::uds_guard::<State>,
        ));
        let sock = dir.path().join("s.sock");
        let plain = dir.path().join("plain.sock");
        {
            let _g = rt.enter();
            let uds = tokio::net::UnixListener::bind(&sock).unwrap();
            rt.spawn(async move {
                let _ = axum::serve(
                    uds,
                    uds_app.into_make_service_with_connect_info::<api::Peer>(),
                )
                .await;
            });
            // the same routes without the socket's mark: like a request that came over TCP
            let p = tokio::net::UnixListener::bind(&plain).unwrap();
            rt.spawn(async move {
                let _ = axum::serve(p, inner).await;
            });
            let ans = answer.clone();
            let c2 = calls.clone();
            let fake = Router::new().route(
                "/api/recall",
                post(move |Json(b): Json<Value>| {
                    let ans = ans.clone();
                    let c2 = c2.clone();
                    async move {
                        c2.lock().unwrap().push(b);
                        let (text, delay) = ans.lock().unwrap().clone();
                        tokio::time::sleep(delay).await;
                        Json(json!({"recall": "recall_1", "packed": text, "tokens": 40}))
                    }
                }),
            );
            let r = tokio::net::UnixListener::bind(&recall_sock).unwrap();
            rt.spawn(async move {
                let _ = axum::serve(r, fake).await;
            });
        }
        Service {
            dir,
            rt,
            sock,
            plain,
            state,
            recall_calls: calls,
        }
    }

    impl Service {
        fn hook(&self, event: &str, body: &Value) -> (u16, Value) {
            let r = client::request(
                &self.sock,
                "POST",
                &format!("/api/hooks/{event}"),
                Some(body),
                false,
                Duration::from_secs(5),
            )
            .unwrap();
            (r.status, r.json())
        }
        fn approve(&self) {
            let w = self.state.db().writer();
            w.execute(
                "INSERT INTO agent_clients(id, slug, display_name, kind, locality, approval, first_seen) VALUES (?1, 'claude-code', 'Claude Code', 'hook', 'cloud', 'approved', 0)",
                [cortex_core::ids::new_id("agt")],
            )
            .unwrap();
        }
        fn sql(&self, q: &str) {
            self.state.db().writer().execute_batch(q).unwrap();
        }
    }

    fn answer(text: &str) -> Answer {
        Arc::new(Mutex::new((text.to_string(), Duration::ZERO)))
    }

    const BRIEF: &str = "<cortex_memory project=\"atlas\" generated=\"2026-12-02T19:04:11+01:00\" source=\"session_start\">\nLESSONS (must follow):\n- [critical] Before long renders, ask first. (corrected 3×, last 2026-11-28) [les_4]\n- [high] Use pnpm, not npm. [les_19]\nDECISIONS (do not reopen unless asked):\n- 2026-03-04 Shell: Tauri 2 instead of Electron [dec_7]\n</cortex_memory>";

    const PROMPT_ANSWER: &str = "<cortex_memory project=\"atlas\" generated=\"2026-12-02T19:05:00+01:00\" recall_id=\"rcl_1\">\nLESSONS (must follow):\n- [critical] Before long renders, ask first. (corrected 3×, last 2026-11-28) [les_4]\n- [med] Render previews at half size. [les_23]\nDECISIONS (do not reopen unless asked):\n- 2026-03-04 Shell: Tauri 2 instead of Electron [dec_7]\nCONTEXT:\n- The turntable is rendered with Cycles at 64 samples.  [src: rec_88]\n</cortex_memory>";

    fn ctx(v: &Value) -> &str {
        v.pointer("/hookSpecificOutput/additionalContext")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    #[test]
    fn session_start_gives_the_brief_and_prompts_do_not_repeat_it() {
        let a = answer(BRIEF);
        let s = start(&a);
        s.approve();
        let t = Instant::now();
        let (st, v) = s.hook(
            "session_start",
            &json!({"session_id": "S1", "cwd": s.dir.path(), "hook_event_name": "SessionStart", "source": "startup", "unknown_field": 1}),
        );
        assert!(t.elapsed() < PLAN, "{:?}", t.elapsed());
        assert_eq!(st, 200, "{v}");
        assert_eq!(
            v["hookSpecificOutput"]["hookEventName"],
            "SessionStart",
            "{v} {:?}",
            s.recall_calls.lock().unwrap()
        );
        assert_eq!(ctx(&v), BRIEF);
        {
            let calls = s.recall_calls.lock().unwrap();
            assert_eq!(calls[0]["mode"], "brief");
            assert_eq!(calls[0]["budget_tokens"], 1500);
            assert_eq!(calls[0]["client"], "claude-code");
            assert_eq!(calls[0]["session_id"], "S1");
            assert_eq!(calls[0]["channel"], "hook");
            assert_eq!(calls[0]["tool"], "hook:SessionStart");
            assert_eq!(calls[0]["conv_key"], "claude_code:S1");
        }
        // the prompt gets only what is new; the rest is named in one line
        *a.lock().unwrap() = (PROMPT_ANSWER.into(), Duration::ZERO);
        let (_, v) = s.hook(
            "prompt",
            &json!({"session_id": "S1", "cwd": s.dir.path(), "prompt": "render the turntable at 4K please"}),
        );
        let c = ctx(&v);
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "UserPromptSubmit");
        assert!(c.contains("[les_23]"), "{c}");
        assert!(c.contains("CONTEXT:"), "{c}");
        assert!(!c.contains("[les_4]"), "{c}");
        assert!(!c.contains("DECISIONS"), "{c}");
        assert!(
            c.contains("(1 lesson, 1 decision from session start still apply)\n</cortex_memory>"),
            "{c}"
        );
        assert_eq!(s.recall_calls.lock().unwrap()[1]["budget_tokens"], 1200);
        // the same prompt again: nothing (07 §3.4)
        let (_, v) = s.hook(
            "prompt",
            &json!({"session_id": "S1", "prompt": "render the turntable at 4K please"}),
        );
        assert_eq!(v, json!({}));
        assert_eq!(s.recall_calls.lock().unwrap().len(), 2);
        // everything already given: nothing at all, not an empty block
        *a.lock().unwrap() = (BRIEF.into(), Duration::ZERO);
        let (_, v) = s.hook(
            "prompt",
            &json!({"session_id": "S1", "prompt": "and now the second turntable"}),
        );
        assert_eq!(v, json!({}));
        // another session gets everything
        let (_, v) = s.hook(
            "prompt",
            &json!({"session_id": "S2", "prompt": "and now the second turntable"}),
        );
        assert_eq!(ctx(&v), BRIEF);
        // resume without new critical lessons: no second brief; compact: the brief again
        let (_, v) = s.hook(
            "session_start",
            &json!({"session_id": "S1", "source": "resume"}),
        );
        assert_eq!(v, json!({}));
        let (_, v) = s.hook(
            "session_start",
            &json!({"session_id": "S1", "source": "compact"}),
        );
        assert_eq!(ctx(&v), BRIEF);
    }

    #[test]
    fn the_hook_process_prints_the_answer_as_claude_code_expects_it() {
        let a = answer(PROMPT_ANSWER);
        let s = start(&a);
        s.approve();
        let stdin = json!({"session_id": "E", "transcript_path": "/x.jsonl", "cwd": "/tmp", "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit", "prompt": "render the turntable at 4K"})
        .to_string();
        // a warm service (the first read of a fresh record opens its connections); the deadline
        // of 250 ms is the hook's and is not widened for a test machine under load
        let _ = s.hook(
            "prompt",
            &json!({"session_id": "warm", "prompt": "a prompt to warm the service up"}),
        );
        let (out, outcome) = crate::hook::run("prompt", &s.sock, &mut stdin.as_bytes());
        let out = out.unwrap_or_else(|| panic!("{outcome:?}"));
        assert_eq!(outcome, crate::hook::Outcome::Context(out.len()));
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            v,
            json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": PROMPT_ANSWER}})
        );
        assert_eq!(crate::cli::valid_hook_output(&out).map(|t| t > 0), Ok(true));
        // nothing to add: nothing on stdout
        let (out, outcome) = crate::hook::run("prompt", &s.sock, &mut stdin.as_bytes());
        assert_eq!((out, outcome), (None, crate::hook::Outcome::Empty));
    }

    #[test]
    fn short_slash_and_hash_prompts_are_not_recalled_for() {
        let a = answer(BRIEF);
        let s = start(&a);
        s.approve();
        for p in [
            "fix it",
            "/compact now please",
            "# remember this rule",
            "   ",
        ] {
            let (st, v) = s.hook("prompt", &json!({"session_id": "S", "prompt": p}));
            assert_eq!((st, v), (200, json!({})), "{p}");
        }
        assert!(s.recall_calls.lock().unwrap().is_empty());
        assert!(worth_recalling("render the turntable"));
        assert!(!worth_recalling("eleven char"));
    }

    #[test]
    fn without_approval_no_memory_leaves_and_the_person_is_asked_once_a_day() {
        let a = answer(BRIEF);
        let s = start(&a);
        let mut events = s.state.subscribe();
        let (_, v) = s.hook(
            "session_start",
            &json!({"session_id": "S", "source": "startup"}),
        );
        assert_eq!(v, json!({"systemMessage": APPROVAL_NOTE}));
        let (_, v) = s.hook(
            "session_start",
            &json!({"session_id": "T", "source": "startup"}),
        );
        assert_eq!(v, json!({}));
        let (_, v) = s.hook(
            "prompt",
            &json!({"session_id": "S", "prompt": "render the turntable at 4K"}),
        );
        assert_eq!(v, json!({}));
        let (_, v) = s.hook(
            "pre_tool",
            &json!({"session_id": "S", "tool_name": "Bash", "tool_input": {"command": "rm -rf x"}}),
        );
        assert_eq!(v, json!({}));
        assert!(s.recall_calls.lock().unwrap().is_empty());
        let e = events.try_recv().unwrap();
        assert_eq!(e.kind, "agent.approval_requested");
        // a real request the shell can answer with Touch ID (07 §2.3)
        let req = e.data["request"].as_str().unwrap().to_string();
        assert!(req.starts_with("apv_"), "{req}");
        let panel = cortex_tools::approval::panel(&s.state.db().writer(), &req).unwrap();
        assert_eq!(panel["client"], "claude-code");
        assert!(panel["text"]
            .as_str()
            .unwrap()
            .starts_with("Claude Code wants to read"));
        // "Never": no line for the person any more, no new request
        cortex_tools::approval::decide(&s.state.db().writer(), &req, "never", None, None, 0)
            .unwrap();
        let fresh = Arc::new(Hooks::new(RecallTarget::Socket(
            s.dir.path().join("none.sock"),
        )));
        let input = HookInput {
            session_id: "U".into(),
            ..HookInput::default()
        };
        let v = s.rt.block_on(session_start(&s.state, &fresh, &input));
        assert_eq!(v, json!({}), "after Never the person is not asked again");
    }

    #[test]
    fn no_recall_engine_or_a_slow_one_means_no_context_within_the_plan() {
        // no route at all (a service before the recall engine): the socket answers 404
        let a = answer(BRIEF);
        let s = start(&a);
        s.approve();
        let dead = s.dir.path().join("nothing.sock");
        let _ = std::fs::remove_file(&dead);
        let h = Hooks::new(RecallTarget::Socket(dead));
        let input = HookInput {
            session_id: "S".into(),
            prompt: "render the turntable at 4K".into(),
            ..HookInput::default()
        };
        let v = s.rt.block_on(prompt(&s.state, &Arc::new(h), &input));
        assert_eq!(v, json!({}));
        // a recall that takes 400 ms: the hook answers {} after the plan, not after 400 ms
        *a.lock().unwrap() = (BRIEF.into(), Duration::from_millis(400));
        let t = Instant::now();
        let (st, v) = s.hook(
            "prompt",
            &json!({"session_id": "S", "prompt": "render the turntable at 4K"}),
        );
        assert_eq!((st, v), (200, json!({})));
        assert!(
            t.elapsed() < Duration::from_millis(260),
            "{:?}",
            t.elapsed()
        );
    }

    #[test]
    fn hooks_answer_on_the_socket_only_and_refuse_unknown_events() {
        let a = answer(BRIEF);
        let s = start(&a);
        let r = client::request(
            &s.plain,
            "POST",
            "/api/hooks/prompt",
            Some(&json!({})),
            false,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(r.status, 404);
        let (st, _) = s.hook("boot", &json!({}));
        assert_eq!(st, 404);
        let r = client::request(
            &s.sock,
            "POST",
            "/api/hooks/prompt",
            None,
            false,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!((r.status, r.json()), (200, json!({})));
    }

    #[test]
    fn pre_tool_names_a_matching_lesson_and_asks_only_for_critical_ones() {
        let a = answer(BRIEF);
        let s = start(&a);
        s.approve();
        s.sql(
            "INSERT INTO lessons(id, title, rule, severity, confidence, tool_patterns, created_at, updated_at, created_by)
             VALUES ('les_00000000000000000000000001', 'rm', 'Never run rm -rf without asking first.', 'critical', 0.9, '[\"Bash:rm -rf *\"]', 0, 0, 'test'),
                    ('les_00000000000000000000000002', 'low', 'Prefer trash over rm.', 'low', 0.9, '[\"Bash:rm *\"]', 0, 0, 'test');",
        );
        let call = json!({"session_id": "S", "tool_name": "Bash", "tool_input": {"command": "rm -rf build"}, "tool_use_id": "t1"});
        let (_, v) = s.hook("pre_tool", &call);
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(
            ctx(&v),
            "CORTEX lesson [critical]: Never run rm -rf without asking first. [les_00000000000000000000000001]"
        );
        assert!(v["hookSpecificOutput"].get("permissionDecision").is_none());
        let (_, v) = s.hook(
            "pre_tool",
            &json!({"session_id": "S", "tool_name": "Bash", "tool_input": {"command": "ls -la"}}),
        );
        assert_eq!(v, json!({}));
        s.sql("INSERT INTO settings(key, value, updated_at) VALUES ('hooks.pre_tool.mode', '\"ask\"', 0)");
        let (_, v) = s.hook("pre_tool", &call);
        assert_eq!(v["hookSpecificOutput"]["permissionDecision"], "ask");
        assert_ne!(v["hookSpecificOutput"]["permissionDecision"], "deny");
        // the triggers are counted after the answer
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let n: i64 = s
                .state
                .db()
                .reader()
                .unwrap()
                .query_row(
                    "SELECT times_triggered FROM lessons WHERE id = 'les_00000000000000000000000001'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            if n == 2 {
                break;
            }
            assert!(Instant::now() < deadline, "times_triggered = {n}");
            std::thread::sleep(Duration::from_millis(20));
        }
        let logged: i64 = s
            .state
            .db()
            .reader()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM recall_log WHERE channel = 'hook' AND tool = 'hook:PreToolUse'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 2);
    }

    #[test]
    fn session_end_reads_the_transcript_and_queues_the_session_chain() {
        let a = answer(BRIEF);
        let s = start(&a);
        // Record Live on, the transcript inside the Claude Code folder of the (invented) home
        {
            let mut w = s.state.db().writer();
            let tx = w
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            let l = cortex_core::ledger::Ledger::load(&tx, s.state.clock()).unwrap();
            cortex_core::live::set(&tx, &l, true, "test").unwrap();
            tx.commit().unwrap();
        }
        let proj = s
            .dir
            .path()
            .join("home/.claude/projects/-Users-lena-code-atlas");
        std::fs::create_dir_all(&proj).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../cortex-core/tests/fixtures/ingest/claude_code/projects/-Users-lena-code-atlas/s1.jsonl",
        );
        let file = proj.join("s1.jsonl");
        std::fs::copy(&fixture, &file).unwrap();
        let session = "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01";
        // a path outside the Claude Code folder is never read
        let outside = s.dir.path().join("elsewhere.jsonl");
        std::fs::copy(&fixture, &outside).unwrap();
        let (st, v) = s.hook(
            "session_end",
            &json!({"session_id": "other", "transcript_path": outside, "reason": "other"}),
        );
        assert_eq!((st, v), (200, json!({})));
        let t = Instant::now();
        let (st, v) = s.hook(
            "session_end",
            &json!({"session_id": session, "transcript_path": file, "reason": "prompt_input_exit"}),
        );
        assert_eq!((st, v), (200, json!({})));
        assert!(t.elapsed() < Duration::from_millis(100), "answered at once");
        let deadline = Instant::now() + Duration::from_secs(5);
        let (conv, prio) = loop {
            let r = s.state.db().reader().unwrap();
            let got: Option<(String, i64)> = r
                .query_row(
                    "SELECT json_extract(payload, '$.conversation_id'), priority FROM jobs WHERE type = 'classify' AND json_extract(payload, '$.session_end') = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .unwrap();
            if let Some(g) = got {
                break g;
            }
            assert!(Instant::now() < deadline, "no classify job");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(prio, cortex_core::lessons::PRIORITY_SESSION);
        let r = s.state.db().reader().unwrap();
        let (ext, resting): (String, i64) = r
            .query_row(
                "SELECT external_id, resting FROM conversations WHERE id = ?1",
                [&conv],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((ext.as_str(), resting), (session, 1));
        let n: i64 = r
            .query_row("SELECT count(*) FROM conversations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "the file outside was not read");
        drop(r);
        // the worker's follow-ups: classify → detect_lessons → merge_lessons, all at rank 1
        let w = s.state.db().writer();
        let id: String = w
            .query_row("SELECT id FROM jobs WHERE type = 'classify'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let job = jobs::get(&w, &id).unwrap();
        follow_session_chain(&w, &job, &json!({}), 1).unwrap();
        let (p, prio): (Value, i64) = w
            .query_row(
                "SELECT payload, priority FROM jobs WHERE type = 'detect_lessons'",
                [],
                |r| {
                    Ok((
                        serde_json::from_str::<Value>(&r.get::<_, String>(0)?).unwrap(),
                        r.get(1)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(p["conversation"], conv);
        assert_eq!(prio, cortex_core::lessons::PRIORITY_SESSION);
        // an existing merge job at the normal priority is moved up, not doubled
        jobs::enqueue(
            &w,
            "merge_lessons",
            &json!({}),
            cortex_core::lessons::PRIORITY,
            Some("merge_lessons"),
            1,
        )
        .unwrap();
        let det = jobs::Job {
            kind: "detect_lessons".into(),
            payload: p,
            ..job
        };
        follow_session_chain(&w, &det, &json!({"candidates": 2}), 2).unwrap();
        let (n, prio): (i64, i64) = w
            .query_row(
                "SELECT count(*), max(priority) FROM jobs WHERE type = 'merge_lessons'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((n, prio), (1, cortex_core::lessons::PRIORITY_SESSION));
        // jobs without the mark pass through
        let plain = jobs::Job {
            payload: json!({}),
            ..det
        };
        follow_session_chain(&w, &plain, &json!({"candidates": 2}), 3).unwrap();
    }

    #[test]
    fn stop_with_an_active_stop_hook_does_nothing_and_answers_at_once() {
        let a = answer(BRIEF);
        let s = start(&a);
        let t = Instant::now();
        let (st, v) = s.hook(
            "stop",
            &json!({"session_id": "S", "stop_hook_active": true}),
        );
        assert_eq!((st, v), (200, json!({})));
        let (st, v) = s.hook(
            "stop",
            &json!({"session_id": "S", "transcript_path": "/etc/passwd"}),
        );
        assert_eq!((st, v), (200, json!({})));
        assert!(t.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn an_empty_brief_is_no_block() {
        assert!(blank(
            "<cortex_memory project=\"none\" generated=\"x\">\n</cortex_memory>"
        ));
        assert!(blank(""));
        assert!(!blank(BRIEF));
    }

    #[test]
    fn dedupe_cap_and_refs() {
        let given: HashMap<String, bool> = [("les_4".to_string(), false)].into();
        let t = dedupe(PROMPT_ANSWER, &given).unwrap();
        assert!(t.contains("(1 lesson from earlier in this session still apply)"));
        assert_eq!(
            item_refs(PROMPT_ANSWER),
            ["les_4", "les_23", "dec_7"],
            "context lines are not remembered"
        );
        assert_eq!(line_ref("- a rule [L:K2M9QX]").as_deref(), Some("L:K2M9QX"));
        assert_eq!(line_ref("- context  [src: rec_1, rec_2]"), None);
        let long = format!(
            "<cortex_memory>\nCONTEXT:\n{}</cortex_memory>",
            "- a line of context that is long enough\n".repeat(400)
        );
        let c = cap(&long, MAX_CONTEXT_CHARS);
        assert!(c.chars().count() <= MAX_CONTEXT_CHARS);
        assert!(c.ends_with("</cortex_memory>"));
        assert!(c.lines().all(|l| l == "</cortex_memory>"
            || l.starts_with('<')
            || l.starts_with("- a line")
            || l == "CONTEXT:"));
    }

    #[test]
    fn tool_patterns_match_like_globs() {
        assert!(glob("Bash:rm -rf *", "Bash:rm -rf build"));
        assert!(!glob("Bash:rm -rf *", "Bash:ls"));
        assert!(glob("a?c", "abc"));
        assert!(pattern_matches(
            "Bash:blender -b *",
            "Bash",
            "Bash:blender -b scene.blend"
        ));
        assert!(pattern_matches(
            "Edit|Write:*.env",
            "Write",
            "Write:/x/.env"
        ));
        assert!(pattern_matches("rm -rf", "Bash", "Bash:sudo rm -rf /tmp/x"));
        assert!(!pattern_matches("", "Bash", "Bash:x"));
        assert_eq!(
            tool_subject("Edit", &json!({"file_path": "/a/b.rs"})),
            "Edit:/a/b.rs"
        );
        assert_eq!(
            tool_subject("Bash", &json!({"command": "x".repeat(900)})).len(),
            505
        );
    }

    #[test]
    fn the_project_is_the_git_root_of_the_working_folder() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("repo/a/b/c");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(dir.path().join("repo/.git")).unwrap();
        assert_eq!(git_root(&deep).unwrap(), dir.path().join("repo"));
        let far = dir.path().join("x/1/2/3/4/5/6/7/8/9");
        std::fs::create_dir_all(&far).unwrap();
        std::fs::create_dir_all(dir.path().join("x/.git")).unwrap();
        assert_eq!(git_root(&far), None, "at most 8 levels up");
    }
}
