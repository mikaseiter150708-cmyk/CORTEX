//! The MCP server inside the service (07 §1, §2): the service as [`cortex_mcp::Host`], the routes
//! `/mcp` and `/mcp/bridge`, the routes the app uses to answer approvals and confirmations
//! (07 §2.3, §2.5) and to make client tokens (§2.2.3), and the glue tasks (resource updates,
//! stream pings, the test stand-in for Touch ID).

use crate::api::Via;
use crate::caller::{Caller, Class};
use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_mcp::Mcp;
use cortex_tools::clients::{self, Inspector};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use subtle::ConstantTimeEq;

static RECALL: cortex_tools::recall::CoreRecall = cortex_tools::recall::CoreRecall;

impl cortex_tools::Env for State {
    fn db(&self) -> &cortex_core::db::Db {
        State::db(self)
    }
    fn clock(&self) -> &dyn cortex_core::clock::Clock {
        State::clock(self)
    }
    fn emit(&self, kind: &'static str, data: Value) {
        State::emit(self, kind, data);
    }
    fn wake_worker(&self) {
        State::wake_worker(self);
    }
    fn home(&self) -> &std::path::Path {
        State::home(self).root()
    }
    fn recall(&self) -> &dyn cortex_tools::recall::RecallEngine {
        &RECALL
    }
    fn caches(&self) -> Option<&cortex_core::cache::Caches> {
        Some(State::caches(self))
    }
}

/// The process chain of this Mac: program paths from the kernel, parents and signatures from
/// `ps` and `codesign` (cached per program).
#[derive(Debug, Default)]
pub struct SystemInspector {
    sigs: Mutex<HashMap<String, Option<(String, String)>>>,
}

impl Inspector for SystemInspector {
    fn exe(&self, pid: i32) -> Option<String> {
        crate::mem::sys::path(pid)
    }
    fn parent(&self, pid: i32) -> Option<i32> {
        // Windows: the process list (D-104)
        #[cfg(windows)]
        {
            crate::caller::sys::bsd(pid).map(|b| b.ppid)
        }
        #[cfg(not(windows))]
        {
            let out = std::process::Command::new("/bin/ps")
                .args(["-o", "ppid=", "-p", &pid.to_string()])
                .output()
                .ok()?;
            String::from_utf8_lossy(&out.stdout).trim().parse().ok()
        }
    }
    fn signature(&self, path: &str) -> Option<(String, String)> {
        let mut m = self.sigs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(s) = m.get(path) {
            return s.clone();
        }
        let sig = std::process::Command::new("/usr/bin/codesign")
            .args(["-dv", "--verbose=2", path])
            .output()
            .ok()
            .and_then(|o| {
                let t = String::from_utf8_lossy(&o.stderr).into_owned();
                let field = |k: &str| {
                    t.lines()
                        .find_map(|l| l.strip_prefix(k))
                        .map(str::trim)
                        .map(str::to_string)
                };
                let team = field("TeamIdentifier=").filter(|t| t != "not set")?;
                Some((team, field("Identifier=").unwrap_or_default()))
            });
        if m.len() > 256 {
            m.clear();
        }
        m.insert(path.to_string(), sig.clone());
        sig
    }
}

fn inspector() -> &'static SystemInspector {
    static I: OnceLock<SystemInspector> = OnceLock::new();
    I.get_or_init(SystemInspector::default)
}

impl cortex_mcp::Host for State {
    fn locked(&self) -> bool {
        self.gate().is_locked()
    }
    fn strict(&self) -> bool {
        cortex_core::lock::is_strict(self.gate().home())
    }
    fn agents_read_while_locked(&self) -> bool {
        self.db()
            .reader()
            .ok()
            .and_then(|r| {
                cortex_core::db::get_setting(&r, "security.agents_read_while_locked")
                    .ok()
                    .flatten()
            })
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
    fn approval_wait_s(&self) -> u64 {
        self.db()
            .reader()
            .ok()
            .and_then(|r| {
                cortex_core::db::get_setting(&r, "agents.approval_wait_s")
                    .ok()
                    .flatten()
            })
            .and_then(|v| v.as_u64())
            .unwrap_or(45)
            .min(600)
    }
    fn inspector(&self) -> &dyn Inspector {
        inspector()
    }
    fn ask_person(&self, panel: &Value) {
        // the app shows the panel on `agent.approval_requested`; a closed app is started in the
        // background with the request (07 §2.3 step 3)
        if let Some(tx) = self.mcp_asks().get() {
            let _ = tx.send(panel.clone());
        }
    }
    fn is_app_token(&self, token: &str) -> bool {
        bool::from(token.as_bytes().ct_eq(self.token().as_bytes()))
    }
    fn on_socket(&self, req: &axum::extract::Request) -> bool {
        req.extensions().get::<Via>() == Some(&Via::Uds)
    }
    fn detected_client(&self, req: &axum::extract::Request) -> Option<clients::Identity> {
        let c = req.extensions().get::<Caller>()?;
        match &c.class {
            Class::Agent(slug) => {
                // a name or a variable gives no approval: an unverified program is its own client
                let w = self.db().writer();
                match unverified(&w, c, slug, self.now()) {
                    Ok(Some(id)) => return Some(id),
                    Ok(None) => {}
                    // the record cannot say: fail closed, a client of its own (D-072)
                    Err(_) => {
                        return Some(clients::script_identity(&format!(
                            "unverified {slug} (its identity could not be checked)"
                        )))
                    }
                }
                let hello = clients::Hello {
                    token_client: Some(slug.clone()),
                    transport: "stdio".into(),
                    ..clients::Hello::default()
                };
                Some(clients::identify(&hello, c.program.as_ref()))
            }
            // one client per program (and per MCP client it says it is, D-069), never one bucket
            Class::Unknown | Class::Terminal => Some(clients::script_identity(
                c.script.as_deref().unwrap_or("an unknown program"),
            )),
            Class::App | Class::Window | Class::Human => None,
        }
    }
    fn http_client_ok(&self, client: &clients::Client, ext: &axum::http::Extensions) -> bool {
        // the door guard looked behind the TCP connection (only when the service looks at the
        // real processes); the token is good only for the agent found there (D-069, finding 8)
        match ext.get::<Caller>() {
            None => true,
            Some(c) => {
                matches!(&c.class, Class::Agent(slug) if *slug == client.slug)
                    && unverified(&self.db().writer(), c, &client.slug, self.now())
                        .is_ok_and(|u| u.is_none())
            }
        }
    }
}

/// A terminal asks to read (D-069): the app shows its panel like an agent's approval (the event
/// `agent.approval_requested` with the `trm_…` request), or is started in the background.
pub fn ask_terminal(state: &State, id: &str) {
    state.emit(
        "agent.approval_requested",
        json!({"request": id, "kind": "terminal"}),
    );
    if let Some(tx) = state.mcp_asks().get() {
        let _ = tx.send(json!({"request": id, "kind": "terminal"}));
    }
}

/// The identity of an agent's program (D-071): a program signed by a team is that team and its
/// signing identifier (checked against the file's signature); anything else is the hash of its
/// file. `None` when there is no program (only a variable named the agent) or it cannot be read.
fn program_identity(path: &str) -> Option<String> {
    if let Some((team, ident)) = inspector().signature(path) {
        let ok = team.chars().all(|c| c.is_ascii_alphanumeric())
            && ident
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
        let req = format!(
            "anchor apple generic and identifier \"{ident}\" and certificate leaf[subject.OU] = \"{team}\""
        );
        if ok && crate::caller::sys::file_meets(path, &req) {
            return Some(format!("team:{team}/{ident}"));
        }
    }
    crate::caller::file_hash(path).map(|h| format!("file:{h}"))
}

const PROGRAM_SETTING: &str = "security.agent_program.";
const PENDING_SETTING: &str = "security.agent_program_pending.";

/// D-071 (the second critic's finding 2): an agent's approval belongs to the program that was
/// allowed, not to its name. `None` when the caller is that program (or the first program seen
/// before / right after the approval — its identity is then recorded); else the identity of a
/// separate client "unverified <agent> (<program>)" with an approval of its own: a caller named
/// only by a variable, one with code slipped in (`BASH_ENV`, `DYLD_*` …), or another program at a
/// catalogued name.
fn unverified(
    conn: &rusqlite::Connection,
    caller: &Caller,
    slug: &str,
    now: i64,
) -> Result<Option<clients::Identity>, cortex_tools::ToolError> {
    let path = caller.program.as_ref().map(|p| p.path.clone());
    // an interpreter matched by its script: the script's content and real path are part of it
    let ident = path
        .as_deref()
        .filter(|_| !caller.tainted)
        .and_then(program_identity)
        .and_then(|i| match &caller.agent_script {
            None => Some(i),
            Some(sc) => crate::caller::file_hash(sc).map(|h| format!("{i}+script:{h}:{sc}")),
        });
    let recorded = cortex_core::db::get_setting(conn, &format!("{PROGRAM_SETTING}{slug}"))?
        .and_then(|v| v.as_str().map(str::to_string));
    if let Some(i) = &ident {
        match &recorded {
            Some(r) if r == i => return Ok(None),
            Some(_) => {}
            None => {
                // the program that asks before the approval is the one the person allows (the
                // panel names it). An approval from before D-071 has no program: it is asked
                // again instead of being pinned to whatever comes first (D-072).
                if let Some(c) = clients::by_slug(conn, slug)? {
                    if c.approval == "approved" {
                        conn.execute(
                            "UPDATE agent_clients SET approval = 'unknown', approved_at = NULL WHERE id = ?1",
                            [&c.id],
                        )?;
                        tracing::warn!(event = "security.agent_asked_again");
                    }
                }
                let shown = program_shown(path.as_deref().unwrap_or(""), i);
                cortex_core::db::set_setting(
                    conn,
                    &format!("{PENDING_SETTING}{slug}"),
                    &json!({"identity": i, "shown": shown}),
                    now,
                )?;
                return Ok(None);
            }
        }
    }
    let k = clients::known_by_slug(slug);
    let what = path.as_deref().unwrap_or("no program, only a variable");
    let tag = format!("{slug}|{}", ident.as_deref().unwrap_or(what));
    let hash = hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(tag.as_bytes())[..6]);
    Ok(Some(clients::Identity {
        slug: format!("unverified-{hash}"),
        display_name: format!(
            "unverified {} ({})",
            k.as_ref().map_or(slug, |k| k.display_name.as_str()),
            what.chars().take(80).collect::<String>()
        ),
        vendor: k.as_ref().map(|k| k.vendor.clone()),
        locality: k.map_or_else(|| "unknown".into(), |k| k.locality),
        fingerprint: format!("unverified:{tag}"),
        ui_control: false,
    }))
}

/// How the approval panel names a program: its signer, or the file.
fn program_shown(path: &str, identity: &str) -> String {
    match identity.strip_prefix("team:") {
        Some(t) => format!(
            "signed by team {} ({path})",
            t.split(['/', '+']).next().unwrap_or(t)
        ),
        None => format!("unsigned program at {path}"),
    }
}

/// The program an open approval of `slug` comes from, as the panel says it.
fn pending_program(conn: &rusqlite::Connection, slug: &str) -> Option<String> {
    cortex_core::db::get_setting(conn, &format!("{PENDING_SETTING}{slug}"))
        .ok()
        .flatten()
        .and_then(|v| v["shown"].as_str().map(str::to_string))
}

/// The panel of an agent's request, naming the program that asked (D-072).
fn with_program(conn: &rusqlite::Connection, mut panel: Value) -> Value {
    let slug = panel["client"].as_str().unwrap_or("").to_string();
    if let Some(shown) = pending_program(conn, &slug) {
        let text = panel["text"].as_str().unwrap_or("").to_string();
        panel["program"] = json!(shown);
        panel["text"] = json!(format!(
            "{text} The program that asks: {shown}. Allow it only if that is the {} you use.",
            panel["display_name"].as_str().unwrap_or("agent")
        ));
    }
    panel
}

/// After the person allowed an agent: the program that asked is the one allowed.
pub(crate) fn record_allowed_program(
    conn: &rusqlite::Connection,
    slug: &str,
    now: i64,
) -> cortex_core::Result<()> {
    let pending = cortex_core::db::get_setting(conn, &format!("{PENDING_SETTING}{slug}"))?;
    let recorded = cortex_core::db::get_setting(conn, &format!("{PROGRAM_SETTING}{slug}"))?;
    if let (Some(p), None) = (pending, recorded) {
        if let Some(i) = p["identity"].as_str() {
            cortex_core::db::set_setting(
                conn,
                &format!("{PROGRAM_SETTING}{slug}"),
                &json!(i),
                now,
            )?;
        }
    }
    Ok(())
}

/// What the approval panel shows for a terminal.
fn terminal_panel(r: &crate::caller::TermRequest) -> Value {
    let name = format!("Terminal {}", r.term.tty);
    let chain = if r.term.chain.is_empty() {
        String::new()
    } else {
        format!(" It runs {}.", r.term.chain)
    };
    json!({
        "request": r.id,
        "kind": "terminal",
        "client": "terminal",
        "code": r.code,
        "display_name": name,
        "text": format!("{name} wants to read from your record. Code: {code}. Allow it only if your terminal shows the code {code}.{chain} Allowed, everything run in that terminal tab reads like you until the tab is closed, for 12 hours at most.", code = r.code),
        "reason": format!("let {name} read your CORTEX record"),
        "created_at": r.created,
    })
}

/// The one MCP server of this service.
pub fn server(state: &Arc<State>) -> Arc<Mcp<State>> {
    state
        .mcp_cell()
        .get_or_init(|| Mcp::new(state.clone()))
        .clone()
}

/// Glue tasks: approval panels (with the `CORTEX_TEST_LA` stand-in for Touch ID in debug builds,
/// 07 test 11), lesson updates for subscribers, stream pings every 60 s.
pub fn start(state: &Arc<State>) {
    let mcp = server(state);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let _ = state.mcp_asks().set(tx);
    {
        let mcp = mcp.clone();
        let st = state.clone();
        tokio::spawn(async move {
            while let Some(panel) = rx.recv().await {
                let request = panel["request"].as_str().unwrap_or("").to_string();
                if request.starts_with("trm_") {
                    // a terminal is only ever allowed by the person, in the app (no test stand-in)
                    open_app(&st, &request);
                    continue;
                }
                // the test stand-in for Touch ID: debug builds on an invented record only
                let test =
                    if cfg!(debug_assertions) && crate::caller::invented_record(st.home().root()) {
                        std::env::var("CORTEX_TEST_LA").ok()
                    } else {
                        None
                    };
                match test.as_deref() {
                    Some("allow") => {
                        let _ = mcp
                            .decide_approval(&request, "allow", None, Some("test".into()))
                            .await;
                    }
                    Some("never") => {
                        let _ = mcp.decide_approval(&request, "never", None, None).await;
                    }
                    Some("not_now") => {
                        let _ = mcp.decide_approval(&request, "not_now", None, None).await;
                    }
                    Some(_) => {}
                    None => open_app(&st, &request),
                }
            }
        });
    }
    {
        let mcp = mcp.clone();
        let mut bus = state.subscribe();
        tokio::spawn(async move {
            loop {
                match bus.recv().await {
                    Ok(e) if e.kind == "lesson.created" => mcp.resource_changed("cortex://lessons"),
                    Ok(e) if e.kind == "settings.changed" => mcp.tools_changed(),
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
    }
    tokio::spawn(async move {
        let mut t = tokio::time::interval(std::time::Duration::from_secs(60));
        t.tick().await;
        loop {
            t.tick().await;
            mcp.ping_streams();
        }
    });
}

/// Start the app in the background on the approval request when it is not running. Only the
/// service of the person's own record does this; development and test services never start the
/// installed app.
fn open_app(state: &State, request: &str) {
    let own =
        cortex_core::paths::Home::resolve(None).is_ok_and(|h| h.root() == state.home().root());
    if cfg!(test)
        || !own
        || std::env::var("CORTEX_DEV").is_ok_and(|v| v == "1")
        || std::env::var_os("CORTEX_HOME").is_some()
    {
        return;
    }
    let ok = request
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        let _ = std::process::Command::new("/usr/bin/open")
            .args(["-g", "-j", &format!("cortex://approve?request={request}")])
            .spawn();
    }
}

/// Routes of `/mcp` (they do their own token check and answer the lock themselves).
pub fn mcp_routes(state: &Arc<State>) -> Router {
    cortex_mcp::http::routes(server(state))
}

type St = AxState<Arc<State>>;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, cortex_tools::ToolError> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(tool_err)
}

fn tool_err(e: cortex_tools::ToolError) -> ApiError {
    let mut a = ApiError::new(e.code, e.message);
    if let Some(h) = e.hint {
        a = a.hint(*h);
    }
    a
}

/// `GET /api/agents`: every client profile with its approval (Settings → AI agents).
async fn agents(AxState(s): St) -> ApiResult<Json<Value>> {
    let mcp = server(&s);
    let open = mcp.open_sessions();
    let v = blocking(move || {
        let r = s.db().reader()?;
        let list = clients::list(&r)?;
        Ok(list
            .into_iter()
            .filter(|c| !OWN.contains(&c.slug.as_str()))
            .map(|c| {
                let k = clients::known_by_slug(&c.slug);
                json!({"id": c.id, "slug": c.slug, "display_name": c.display_name, "vendor": c.vendor, "locality": c.locality,
                       "approval": c.approval, "ui_control": c.ui_control, "admin": c.admin, "outbound": c.outbound,
                       "question": k.map(|k| k.question)})
            })
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(Json(json!({"agents": v, "open_sessions": open})))
}

/// `GET /api/agents/approvals`: the open requests with their panels (the shell asks on start and
/// after an unlock).
async fn approvals_open(AxState(s): St) -> ApiResult<Json<Value>> {
    let terms: Vec<Value> = s
        .callers()
        .terminal_requests(s.now())
        .iter()
        .map(terminal_panel)
        .collect();
    Ok(Json(
        blocking(move || {
            let r = s.db().reader()?;
            let mut list = cortex_tools::approval::open_requests(&r, s.now())?
                .iter()
                .map(|id| cortex_tools::approval::panel(&r, id).map(|p| with_program(&r, p)))
                .collect::<Result<Vec<_>, _>>()?;
            list.extend(terms);
            Ok(json!({"requests": list}))
        })
        .await?,
    ))
}

/// `GET /api/agents/approvals/{id}`: what the approval panel shows.
async fn approval_get(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    if id.starts_with("trm_") {
        return s
            .callers()
            .terminal_request(&id, s.now())
            .map(|r| Json(terminal_panel(&r)))
            .ok_or_else(|| ApiError::new("NOT_FOUND", "no such request"));
    }
    Ok(Json(
        blocking(move || {
            let r = s.db().reader()?;
            cortex_tools::approval::panel(&r, &id).map(|p| with_program(&r, p))
        })
        .await?,
    ))
}

/// `POST /api/agents/approvals/{id}` (also `POST /api/approvals/{id}/decide`, 07 §7)
/// `{decision, spaces?, la_proof?}`. `allow` only from the app with a fresh Touch-ID proof
/// (`la_proof`, spec 23 §3 rule 2); "Not now" and "Never" from the person (app or terminal).
async fn approval_post(
    AxState(s): St,
    Path(id): Path<String>,
    req: axum::extract::Request,
) -> ApiResult<Json<Value>> {
    let caller = req
        .extensions()
        .get::<Caller>()
        .cloned()
        .unwrap_or_else(|| Caller::of(Class::Unknown));
    let bytes = axum::body::to_bytes(req.into_body(), 64 * 1024)
        .await
        .map_err(|_| ApiError::new("INVALID_ARGUMENT", "body too large"))?;
    let b: Value = serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::new("INVALID_ARGUMENT", "JSON body expected"))?;
    let decision = b
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !caller.is_person() {
        return Err(ApiError::new(
            "UNAUTHENTICATED",
            "only the person decides about an agent, in the CORTEX app",
        ));
    }
    if id.starts_with("trm_") {
        // a terminal: allowed only by the signed app with Touch ID's proof for this request
        let allow = decision == "allow";
        if allow {
            crate::la_proof::verify(&s, &caller, b.get("la_proof"), &format!("terminal:{id}"))
                .map_err(|_| {
                    ApiError::new(
                        "UNAUTHENTICATED",
                        "allowing a terminal needs Touch ID in the app",
                    )
                    .hint("Allow it in the CORTEX app.")
                })?;
        }
        if !s.callers().answer_terminal(&id, allow, s.now()) {
            return Err(ApiError::new("NOT_FOUND", "no such request"));
        }
        tracing::info!(event = "security.terminal_answered", allow);
        return Ok(Json(
            json!({"client": "terminal", "approval": if allow { "approved" } else { "denied" }}),
        ));
    }
    if decision == "allow" {
        crate::la_proof::verify(&s, &caller, b.get("la_proof"), &format!("approval:{id}"))
            .map_err(|_| {
                ApiError::new(
                    "UNAUTHENTICATED",
                    "allowing an agent needs Touch ID in the app",
                )
                .hint("Allow it in CORTEX → Settings → AI agents.")
            })?;
    }
    let spaces: Option<Vec<String>> = b.get("spaces").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect()
    });
    let via = b.get("via").and_then(Value::as_str).map(str::to_string);
    let c = server(&s)
        .decide_approval(&id, &decision, spaces, via)
        .await
        .map_err(tool_err)?;
    if decision == "allow" {
        let (s2, slug) = (s.clone(), c.slug.clone());
        let _ = tokio::task::spawn_blocking(move || {
            record_allowed_program(&s2.db().writer(), &slug, s2.now())
        })
        .await;
    }
    Ok(Json(json!({"client": c.slug, "approval": c.approval})))
}

/// `POST /api/agents/confirmations/{cfm}` `{run: bool}`: Run / Cancel of the banner (07 §2.5).
async fn confirm_post(
    AxState(s): St,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(b): Json<Value>,
) -> ApiResult<Json<Value>> {
    let _ = headers;
    let yes = b.get("run").and_then(Value::as_bool).unwrap_or(false);
    server(&s)
        .decide_confirmation(&id, yes)
        .await
        .map_err(tool_err)?;
    Ok(Json(
        json!({"confirm": id, "status": if yes { "approved" } else { "rejected" }}),
    ))
}

/// `POST /api/agents/{slug}/token`: a new HTTP token for a client (Copy Config, 07 §2.2.3). The
/// token is shown once; only its hash is kept.
async fn token_post(AxState(s): St, Path(slug): Path<String>) -> ApiResult<Json<Value>> {
    let port = s.api_port();
    let v = blocking(move || {
        let w = s.db().writer();
        let c = match clients::by_slug(&w, &slug)? {
            Some(c) => c,
            None => {
                let k = clients::known_by_slug(&slug)
                    .ok_or_else(|| cortex_tools::ToolError::not_found(&slug))?;
                let id = clients::Identity {
                    slug: k.slug.clone(),
                    display_name: k.display_name.clone(),
                    vendor: Some(k.vendor.clone()),
                    locality: k.locality.clone(),
                    fingerprint: format!("token:{}", k.slug),
                    ui_control: k.ui_control,
                };
                clients::upsert(&w, &id, "mcp", s.now())?
            }
        };
        let t = clients::issue_token(&w, &c.id, "Copy Config", s.now())?;
        Ok(json!({"client": c.slug, "token": t, "url": format!("http://127.0.0.1:{port}/mcp")}))
    })
    .await?;
    Ok(Json(v))
}

/// The profile of a caller of the service's own door (spec 23 §2, §3 rule 6). The rights come
/// from the class and live only in memory; nothing is approved in the table:
///
/// * `app` and `cli:human` — the person's own profiles (`app`, `cli`): read like a local, approved
///   client; outbound tools only for the app (and only behind its Touch-ID proofs);
/// * `cli:<agent>` — that agent's profile, the same one its MCP connection uses (same approval,
///   same space rights, its locality from the catalog);
/// * `cli:unknown` — the client "Scripts": an approval like an agent, locality `unknown`.
///
/// The second value says whether the call must pass the agent's approval.
fn profile_for(
    conn: &rusqlite::Connection,
    caller: &Caller,
    now: i64,
) -> Result<(clients::Client, bool), cortex_tools::ToolError> {
    match &caller.class {
        Class::App | Class::Window | Class::Human => {
            let app = matches!(caller.class, Class::App | Class::Window);
            let (slug, name, kind) = if app {
                ("app", "CORTEX app", "app")
            } else {
                ("cli", "cortex CLI", "cli")
            };
            let id = clients::Identity {
                slug: slug.into(),
                display_name: name.into(),
                vendor: None,
                locality: "local".into(),
                fingerprint: format!("local:{slug}"),
                ui_control: true,
            };
            let mut c = clients::upsert(conn, &id, kind, now)?;
            if c.approval == "approved" || c.admin || c.outbound {
                // rows of the time before spec 23 carried rights; they mean nothing any more
                conn.execute(
                    "UPDATE agent_clients SET approval = 'unknown', admin = 0, outbound = 0 WHERE id = ?1",
                    [&c.id],
                )?;
            }
            c.approval = "approved".into();
            c.locality = "local".into();
            c.ui_control = true;
            c.admin = true;
            // outbound tools only for the signed app (D-071): the window's token runs none
            // outbound tools never through this door: the ways out are their own routes, behind
            // Touch ID (D-072)
            c.outbound = false;
            Ok((c, false))
        }
        Class::Agent(slug) => {
            let known = clients::known_by_slug(slug);
            if let Some(id) = unverified(conn, caller, slug, now)? {
                // not the program that was allowed: a client of its own, approved on its own
                let mut c = match clients::by_slug(conn, &id.slug)? {
                    Some(c) => c,
                    None => clients::upsert(conn, &id, "cli", now)?,
                };
                c.locality = known.map_or_else(|| "unknown".into(), |k| k.locality);
                return Ok((c, true));
            }
            let mut c = match clients::by_slug(conn, slug)? {
                Some(c) => c,
                None => {
                    let hello = clients::Hello {
                        token_client: Some(slug.clone()),
                        transport: "cli".into(),
                        ..clients::Hello::default()
                    };
                    let id = clients::identify(&hello, caller.program.as_ref());
                    clients::upsert(conn, &id, "cli", now)?
                }
            };
            c.locality = known.map_or_else(|| "unknown".into(), |k| k.locality);
            Ok((c, true))
        }
        Class::Unknown | Class::Terminal => {
            // one client per program ("Script backup.sh"), approved like an agent (D-069)
            let id =
                clients::script_identity(caller.script.as_deref().unwrap_or("an unknown program"));
            let mut c = match clients::by_slug(conn, &id.slug)? {
                Some(c) => c,
                None => clients::upsert(conn, &id, "cli", now)?,
            };
            c.locality = "unknown".into();
            Ok((c, true))
        }
    }
}

/// The profile of an agent or a script (for the REST doors of recall and ask).
pub fn profile_of(
    conn: &rusqlite::Connection,
    caller: &Caller,
    now: i64,
) -> Result<clients::Client, ApiError> {
    profile_for(conn, caller, now)
        .map(|(c, _)| c)
        .map_err(tool_err)
}

/// The caller of a request (the door guard put it there; none = the strictest class).
pub fn caller_of(req: &axum::extract::Request) -> Caller {
    req.extensions()
        .get::<Caller>()
        .cloned()
        .unwrap_or_else(|| Caller::of(Class::Unknown))
}

/// The slugs of the person's own profiles ([`profile_for`]): not agents, so Settings → AI agents
/// does not list them. "Scripts" is listed: it needs an approval like an agent.
const OWN: [&str; 2] = ["cli", "app"];

/// `GET /api/tools`: the tool list of the caller's profile (the same entries as `tools/list`).
async fn tools_list(AxState(s): St, req: axum::extract::Request) -> ApiResult<Json<Value>> {
    let caller = caller_of(&req);
    let v = blocking(move || {
        let (c, _) = profile_for(&s.db().writer(), &caller, s.now())?;
        let r = s.db().reader()?;
        Ok(json!({"tools": cortex_tools::tools::list(&r, &c)?}))
    })
    .await?;
    Ok(Json(v))
}

/// `POST /api/tools/{name}[?format=mcp]` with the tool's input as the body (headless parity, 07
/// §4.3): the MCP dispatcher answers. The body is the tool's `structuredContent` (what `--json`
/// prints, 07 §4.1, and what the app's own AI reads); with `format=mcp` it is the whole
/// `tools/call` result (`content`, `structuredContent`, `isError`) — the CLI takes its text block
/// from there. A tool error answers with the error's HTTP status and `{"error": …}` (07 §0.2), which
/// is also the error's `structuredContent`.
async fn tool_post(
    AxState(s): St,
    Path(name): Path<String>,
    req: axum::extract::Request,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    let uds = req.extensions().get::<Via>() == Some(&Via::Uds);
    let caller = caller_of(&req);
    // a person at an interactive terminal writes as the human (07 §4.1, spec 23: fds 0 and 1)
    let human_tty = caller.class == Class::Human && caller.tty_io;
    let full = req
        .uri()
        .query()
        .is_some_and(|q| q.split('&').any(|kv| kv == "format=mcp"));
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024).await else {
        return ApiError::new("INVALID_ARGUMENT", "body too large").into_response();
    };
    let args: Value = if bytes.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&bytes) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                return ApiError::new("INVALID_ARGUMENT", "the tool input must be a JSON object")
                    .into_response()
            }
        }
    };
    let s2 = s.clone();
    let (client, gated) =
        match blocking(move || profile_for(&s2.db().writer(), &caller, s2.now())).await {
            Ok(c) => c,
            Err(e) => return e.into_response(),
        };
    let surface = match (uds, human_tty) {
        (true, true) => "cli-human",
        (true, false) => "cli",
        _ => "app",
    };
    let mcp = server(&s);
    let answer = if gated {
        // an agent or a script: its own approval, rights and locality (spec 23 §2)
        mcp.call_gated(&client, surface, &name, &args).await
    } else {
        mcp.call_direct(&client, surface, &name, &args).await
    };
    match answer {
        Err(e) => ApiError::new("NOT_FOUND", e.message).into_response(),
        Ok(mut v) => {
            let error = v["isError"] == true;
            let status = if error {
                ApiError::status_of(
                    v.pointer("/structuredContent/error/code")
                        .and_then(Value::as_str)
                        .unwrap_or("INTERNAL"),
                )
            } else {
                axum::http::StatusCode::OK
            };
            if full {
                if error {
                    v["error"] = v["structuredContent"]["error"].clone();
                }
                (status, Json(v)).into_response()
            } else {
                (status, Json(v["structuredContent"].take())).into_response()
            }
        }
    }
}

/// The app's routes for agents (behind the lock guard like every record route).
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/agents", get(agents))
        .route("/api/agents/approvals", get(approvals_open))
        .route(
            "/api/agents/approvals/{id}",
            get(approval_get).post(approval_post),
        )
        // 07 §7 names them `/api/approvals` and `/api/approvals/{id}/decide`
        .route("/api/approvals", get(approvals_open))
        .route("/api/approvals/{id}/decide", post(approval_post))
        .route("/api/agents/confirmations/{id}", post(confirm_post))
        .route("/api/agents/{slug}/token", post(token_post))
        .route("/api/tools", get(tools_list))
        .route("/api/tools/{name}", post(tool_post))
}

#[cfg(test)]
mod tests {
    //! The MCP server over a real Unix socket (stdio bridge, the shell) and 127.0.0.1 (HTTP
    //! clients), as the other route tests do; records live under `target/mc-tests/` with `dev.key`.
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::needless_pass_by_value,
        clippy::assert_is_empty,
        reason = "test code"
    )]
    use super::*;
    use crate::{api, client};
    use cortex_core::clock::SystemClock;
    use cortex_core::discover::Roots;
    use cortex_core::keys::KeySource;
    use std::io::{BufRead as _, Read as _, Write as _};
    use std::path::PathBuf;
    use std::time::Duration;

    struct Service {
        _dir: tempfile::TempDir,
        rt: tokio::runtime::Runtime,
        sock: PathBuf,
        port: u16,
        token: String,
        state: Arc<State>,
    }

    fn base() -> PathBuf {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/mc-tests");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::canonicalize(p).unwrap()
    }

    fn start() -> Service {
        let dir = tempfile::Builder::new()
            .prefix("s")
            .tempdir_in(base())
            .unwrap();
        let folder = dir.path().join("rec");
        let record =
            cortex_core::Record::open(Some(&folder), &KeySource::File, &SystemClock).unwrap();
        let uid = cortex_sys::uid();
        let token = "t".repeat(64);
        let state = Arc::new(State::new(record, token.clone(), uid, Roots::none()));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let sock = dir.path().join("s.sock");
        let inner = api::router(state.clone());
        let uds_app = inner.clone().layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::uds_guard::<State>,
        ));
        let tcp_app = inner.layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::tcp_guard::<State>,
        ));
        let port = {
            let _g = rt.enter();
            let uds = crate::local::bind(&sock).unwrap();
            let std_tcp = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            std_tcp.set_nonblocking(true).unwrap();
            let port = std_tcp.local_addr().unwrap().port();
            let tcp = tokio::net::TcpListener::from_std(std_tcp).unwrap();
            rt.spawn(async move {
                let _ = axum::serve(
                    uds,
                    uds_app.into_make_service_with_connect_info::<api::Peer>(),
                )
                .await;
            });
            rt.spawn(async move {
                let _ = axum::serve(tcp, tcp_app).await;
            });
            start_glue(&state);
            port
        };
        state.set_api_port(port);
        Service {
            _dir: dir,
            rt,
            sock,
            port,
            token,
            state,
        }
    }

    fn start_glue(state: &Arc<State>) {
        super::start(state);
    }

    struct Http {
        status: u16,
        headers: String,
        body: String,
    }

    impl Service {
        fn uds(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
            let r = client::request(
                &self.sock,
                method,
                path,
                body.as_ref(),
                false,
                Duration::from_secs(30),
            )
            .unwrap();
            (r.status, r.json())
        }
        fn http(
            &self,
            method: &str,
            path: &str,
            headers: &[(&str, &str)],
            body: Option<&Value>,
        ) -> Http {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            let payload = body.map(Value::to_string).unwrap_or_default();
            let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", self.port, payload.len());
            for (k, v) in headers {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            head.push_str("\r\n");
            s.write_all(head.as_bytes()).unwrap();
            s.write_all(payload.as_bytes()).unwrap();
            let mut raw = Vec::new();
            let _ = s.read_to_end(&mut raw);
            let text = String::from_utf8_lossy(&raw).into_owned();
            let status = text
                .split_whitespace()
                .nth(1)
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            let (h, b) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
            // chunked bodies (event streams): drop the chunk sizes
            let body = if h.to_lowercase().contains("transfer-encoding: chunked") {
                let mut out = String::new();
                let mut rest = b;
                while let Some((size, tail)) = rest.split_once("\r\n") {
                    let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
                    if n == 0 || tail.len() < n {
                        break;
                    }
                    out.push_str(&tail[..n]);
                    rest = tail[n..].trim_start_matches("\r\n");
                }
                out
            } else {
                b.to_string()
            };
            // header names in lower case, values as sent (session ids are case-sensitive)
            let headers = h
                .lines()
                .map(|l| match l.split_once(':') {
                    Some((k, v)) => format!("{}:{v}", k.to_lowercase()),
                    None => l.to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            Http {
                status,
                headers,
                body,
            }
        }
        fn token_for(&self, slug: &str) -> String {
            let (st, v) = self.uds(
                "POST",
                &format!("/api/agents/{slug}/token"),
                Some(json!({})),
            );
            assert_eq!(st, 200, "{v}");
            v["token"].as_str().unwrap().to_string()
        }
        fn rpc(&self, token: &str, session: Option<&str>, msg: &Value) -> Http {
            let auth = format!("Bearer {token}");
            let mut h = vec![
                ("Authorization", auth.as_str()),
                ("Accept", "application/json, text/event-stream"),
            ];
            if let Some(s) = session {
                h.push(("Mcp-Session-Id", s));
            }
            self.http("POST", "/mcp", &h, Some(msg))
        }
        fn init(&self, token: &str) -> String {
            let r = self.rpc(token, None, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2"}}}));
            assert_eq!(r.status, 200, "{}", r.body);
            let sid = r
                .headers
                .lines()
                .find_map(|l| l.strip_prefix("mcp-session-id: "))
                .unwrap()
                .trim()
                .to_string();
            sid
        }
        fn set(&self, key: &str, v: &Value) {
            cortex_core::db::set_setting(&self.state.db().writer(), key, v, self.state.now())
                .unwrap();
        }
    }

    /// The JSON-RPC message of a body (plain JSON or the last `data:` line of an event stream).
    fn message(body: &str) -> Value {
        if let Ok(v) = serde_json::from_str(body) {
            return v;
        }
        let last = body
            .lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .next_back()
            .unwrap_or("null");
        serde_json::from_str(last).unwrap()
    }

    fn call(name: &str, args: Value, id: i64) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args, "_meta": {"progressToken": id}}})
    }

    #[test]
    fn streamable_http_sessions_follow_the_spec() {
        let s = start();
        let tok = s.token_for("claude-code");
        assert!(tok.starts_with("ctx_"));
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "x"}}});
        let r = s.http(
            "POST",
            "/mcp",
            &[("Accept", "application/json, text/event-stream")],
            Some(&init),
        );
        assert_eq!(r.status, 401);
        assert!(r
            .headers
            .contains("www-authenticate: Bearer realm=\"cortex\""));
        let app = format!("Bearer {}", s.token);
        let r = s.http(
            "POST",
            "/mcp",
            &[("Authorization", &app), ("Accept", "application/json")],
            Some(&init),
        );
        assert_eq!(r.status, 403, "the app token is no MCP token");
        let r = s.rpc(&tok, None, &init);
        assert_eq!(r.status, 200);
        let v = message(&r.body);
        assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(v["result"]["serverInfo"]["name"], "cortex");
        for c in ["tools", "resources", "prompts", "logging", "completions"] {
            assert!(v["result"]["capabilities"][c].is_object(), "{c}");
        }
        assert!(v["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("recall"));
        let sid = r
            .headers
            .lines()
            .find_map(|l| l.strip_prefix("mcp-session-id: "))
            .unwrap()
            .trim()
            .to_string();
        assert!(sid.len() >= 22);
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        assert_eq!(s.rpc(&tok, None, &list).status, 400, "no session id");
        let r = s.rpc(&tok, Some(&sid), &list);
        let tools = message(&r.body)["result"]["tools"]
            .as_array()
            .unwrap()
            .len();
        assert!(tools >= 40, "{tools}");
        let auth = format!("Bearer {tok}");
        let bad = s.http(
            "POST",
            "/mcp",
            &[
                ("Authorization", &auth),
                ("Accept", "application/json"),
                ("Mcp-Session-Id", &sid),
                ("MCP-Protocol-Version", "1999-01-01"),
            ],
            Some(&list),
        );
        assert_eq!(bad.status, 400);
        // notifications are accepted without a body
        let n = s.rpc(
            &tok,
            Some(&sid),
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        );
        assert_eq!(n.status, 202);
        // unknown method and unknown tool are protocol errors
        assert_eq!(
            message(
                &s.rpc(
                    &tok,
                    Some(&sid),
                    &json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})
                )
                .body
            )["error"]["code"],
            -32601
        );
        assert_eq!(message(&s.rpc(&tok, Some(&sid), &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "nope"}})).body)["error"]["code"], -32602);
        // ping, resources, prompts
        assert_eq!(
            message(
                &s.rpc(
                    &tok,
                    Some(&sid),
                    &json!({"jsonrpc": "2.0", "id": 5, "method": "ping"})
                )
                .body
            )["result"],
            json!({})
        );
        assert_eq!(
            message(
                &s.rpc(
                    &tok,
                    Some(&sid),
                    &json!({"jsonrpc": "2.0", "id": 6, "method": "resources/list"})
                )
                .body
            )["result"]["resources"][0]["uri"],
            "cortex://lessons"
        );
        assert_eq!(
            message(
                &s.rpc(
                    &tok,
                    Some(&sid),
                    &json!({"jsonrpc": "2.0", "id": 7, "method": "prompts/list"})
                )
                .body
            )["result"]["prompts"]
                .as_array()
                .unwrap()
                .len(),
            4,
            "start_with_memory, review_against_lessons, wrap_up_session and continue_from (spec 25)"
        );
        // a GET stream needs the event-stream Accept
        let g = s.http(
            "GET",
            "/mcp",
            &[("Authorization", &auth), ("Mcp-Session-Id", &sid)],
            None,
        );
        assert_eq!(g.status, 405);
        // DELETE ends the session; then it is unknown
        let d = s.http(
            "DELETE",
            "/mcp",
            &[("Authorization", &auth), ("Mcp-Session-Id", &sid)],
            None,
        );
        assert_eq!(d.status, 204);
        assert_eq!(s.rpc(&tok, Some(&sid), &list).status, 404);
        // a revoked token stops working
        let c = clients::by_slug(&s.state.db().writer(), "claude-code")
            .unwrap()
            .unwrap();
        clients::revoke_tokens(&s.state.db().writer(), &c.id, s.state.now()).unwrap();
        assert_eq!(s.rpc(&tok, None, &init).status, 401);
        // `/mcp/bridge` is not on 127.0.0.1
        let app = format!("x-cortex-token: {}", s.token);
        let _ = app;
        let b = s.http(
            "POST",
            "/mcp/bridge",
            &[("x-cortex-token", &s.token), ("Upgrade", "cortex-mcp")],
            None,
        );
        assert_eq!(b.status, 404);
    }

    // the app's Touch-ID proof of spec 23 (the macOS test machinery of `sec23_tests`)
    #[cfg(target_os = "macos")]
    #[test]
    fn the_first_read_waits_for_touch_id_and_answers_in_the_same_call() {
        let s = start();
        s.set("agents.approval_wait_s", &json!(30));
        let tok = s.token_for("claude-code");
        let sid = s.init(&tok);
        // tools/list and meta tools work before the approval
        let st = message(
            &s.rpc(&tok, Some(&sid), &call("import_status", json!({}), 2))
                .body,
        );
        assert_eq!(st["result"]["isError"], false, "{st}");
        let sock = s.sock.clone();
        let db = s.state.clone();
        let approver = std::thread::spawn(move || {
            for _ in 0..200 {
                let pending: Option<String> = db
                    .db()
                    .reader()
                    .unwrap()
                    .query_row(
                        "SELECT id FROM agent_approvals WHERE decision IS NULL",
                        [],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(id) = pending {
                    std::thread::sleep(Duration::from_millis(300));
                    // the page may not allow: Touch ID happens in the shell, which signs a proof
                    // (spec 23 §3 rule 2)
                    let status = crate::sec23_tests::app_allows(&db, &sock, &id);
                    return (id, status);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("no approval request");
        });
        let r = s.rpc(
            &tok,
            Some(&sid),
            &call("recall", json!({"query": "anything"}), 3),
        );
        assert!(
            r.headers.contains("content-type: text/event-stream"),
            "{}",
            r.headers
        );
        let v = message(&r.body);
        assert_eq!(v["id"], 3);
        assert_eq!(v["result"]["isError"], false, "{v}");
        assert!(v["result"]["structuredContent"]["packed"]
            .as_str()
            .unwrap()
            .starts_with("<cortex_memory"));
        let (req, status) = approver.join().unwrap();
        assert_eq!(status, 200);
        let (st, _) = s.uds("GET", &format!("/api/agents/approvals/{req}"), None);
        assert_eq!(st, 200);
        // the page may answer Not now / Never, but never Allow
        let p = s.http(
            "POST",
            &format!("/api/agents/approvals/{req}"),
            &[("x-cortex-token", &s.token)],
            Some(&json!({"decision": "allow"})),
        );
        assert_eq!(p.status, 401);
        let (_, agents) = s.uds("GET", "/api/agents", None);
        assert_eq!(agents["agents"][0]["approval"], "approved");
    }

    #[test]
    fn pending_never_and_the_lock() {
        let s = start();
        s.set("agents.approval_wait_s", &json!(1));
        let tok = s.token_for("cursor");
        let sid = s.init(&tok);
        let t0 = std::time::Instant::now();
        let v = message(
            &s.rpc(&tok, Some(&sid), &call("search", json!({"query": "x"}), 2))
                .body,
        );
        assert!(t0.elapsed() >= Duration::from_millis(900));
        let e = &v["result"]["structuredContent"]["error"];
        assert_eq!(v["result"]["isError"], true);
        assert_eq!(
            (e["code"].as_str(), e["retryable"].as_bool()),
            (Some("APPROVAL_PENDING"), Some(true))
        );
        assert!(v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Allow"));
        let req: String = s
            .state
            .db()
            .reader()
            .unwrap()
            .query_row(
                "SELECT id FROM agent_approvals WHERE decision IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // "Never" from the page: refused at once from now on
        let p = s.http(
            "POST",
            &format!("/api/agents/approvals/{req}"),
            &[("x-cortex-token", &s.token)],
            Some(&json!({"decision": "never"})),
        );
        assert_eq!(p.status, 200, "{}", p.body);
        let t0 = std::time::Instant::now();
        let v = message(
            &s.rpc(&tok, Some(&sid), &call("search", json!({"query": "x"}), 3))
                .body,
        );
        assert_eq!(
            v["result"]["structuredContent"]["error"]["code"],
            "AGENT_NOT_APPROVED"
        );
        assert!(t0.elapsed() < Duration::from_millis(900));

        // the lock: an approved client gets CORTEX_LOCKED for reads; listing still works
        let tok2 = s.token_for("claude-code");
        let sid2 = s.init(&tok2);
        let c = clients::by_slug(&s.state.db().writer(), "claude-code")
            .unwrap()
            .unwrap();
        {
            let w = s.state.db().writer();
            let cortex_tools::approval::Standing::Pending { request, .. } =
                cortex_tools::approval::standing(&w, &c, "t", s.state.now()).unwrap()
            else {
                panic!()
            };
            cortex_tools::approval::decide(&w, &request, "allow", None, None, s.state.now())
                .unwrap();
        }
        let page =
            |m: &str, p: &str, b: Value| s.http(m, p, &[("x-cortex-token", &s.token)], Some(&b));
        assert_eq!(
            page(
                "POST",
                "/api/lock/create",
                json!({"username": "Lena", "password": "correct horse battery"})
            )
            .status,
            200
        );
        assert_eq!(page("POST", "/api/lock/lock", json!({})).status, 200);
        let v = message(
            &s.rpc(
                &tok2,
                Some(&sid2),
                &call("recall", json!({"query": "x"}), 4),
            )
            .body,
        );
        assert_eq!(
            v["result"]["structuredContent"]["error"]["code"], "CORTEX_LOCKED",
            "{v}"
        );
        let l = message(
            &s.rpc(
                &tok2,
                Some(&sid2),
                &json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list"}),
            )
            .body,
        );
        assert!(l["result"]["tools"].is_array());
        // standard mode with agents_read_while_locked: reads pass, writes stay locked
        s.set("security.agents_read_while_locked", &json!(true));
        let v = message(
            &s.rpc(
                &tok2,
                Some(&sid2),
                &call("recall", json!({"query": "x"}), 6),
            )
            .body,
        );
        assert_eq!(v["result"]["isError"], false, "{v}");
        let v = message(
            &s.rpc(
                &tok2,
                Some(&sid2),
                &call("remember", json!({"text": "x y z"}), 7),
            )
            .body,
        );
        assert_eq!(
            v["result"]["structuredContent"]["error"]["code"],
            "CORTEX_LOCKED"
        );
    }

    /// stdin of the bridge, fed line by line from the test.
    struct ChanIn(std::sync::mpsc::Receiver<Vec<u8>>, Vec<u8>);
    impl std::io::Read for ChanIn {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_empty() {
                match self.0.recv() {
                    Ok(b) => self.1 = b,
                    Err(_) => return Ok(0),
                }
            }
            let n = buf.len().min(self.1.len());
            buf[..n].copy_from_slice(&self.1[..n]);
            self.1.drain(..n);
            Ok(n)
        }
    }
    struct ChanOut(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for ChanOut {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.send(b.to_vec());
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_stdio_bridge_carries_only_json_rpc_lines() {
        let s = start();
        s.set("agents.approval_wait_s", &json!(1));
        let (in_tx, in_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (out_tx, out_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let sock = s.sock.clone();
        let bridge = std::thread::spawn(move || {
            let o = cortex_mcp::bridge::Options {
                client: Some("claude-code".into()),
                peer_pid: None,
                retries: 0,
                retry_pause: Duration::from_millis(10),
            };
            cortex_mcp::bridge::run(&sock, &o, ChanIn(in_rx, Vec::new()), ChanOut(out_tx))
        });
        let mut buf = String::new();
        let mut read_msg = |want_id: i64| -> Value {
            loop {
                if let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    let v: Value = serde_json::from_str(line.trim())
                        .expect("stdout carries only JSON-RPC lines");
                    assert_eq!(v["jsonrpc"], "2.0");
                    if v["id"] == want_id {
                        return v;
                    }
                    continue;
                }
                let chunk = out_rx
                    .recv_timeout(Duration::from_secs(20))
                    .expect("an answer");
                buf.push_str(&String::from_utf8(chunk).unwrap());
            }
        };
        let send = |v: Value| in_tx.send(format!("{v}\n").into_bytes()).unwrap();
        send(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2.0"}}}),
        );
        let v = read_msg(1);
        assert_eq!(v["result"]["protocolVersion"], "2025-11-25");
        assert!(!v["result"]["instructions"].as_str().unwrap().is_empty());
        send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
        let v = read_msg(2);
        let names: Vec<&str> = v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(
            names.contains(&"recall") && names.contains(&"show_view"),
            "claude-code may control the window"
        );
        // approval pending: the agent is told to ask the user, with progress first
        send(call("lessons_for", json!({"task": "x"}), 3));
        let v = read_msg(3);
        assert_eq!(
            v["result"]["structuredContent"]["error"]["code"],
            "APPROVAL_PENDING"
        );
        drop(in_tx);
        assert_eq!(
            bridge.join().unwrap(),
            0,
            "EOF on stdin ends the bridge with 0"
        );
        // the session closed with the connection
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(server(&s.state).open_sessions(), 0);
        let _ = &s.rt;
    }

    #[test]
    fn subscribers_hear_of_new_lessons() {
        let s = start();
        let tok = s.token_for("claude-code");
        let sid = s.init(&tok);
        let c = clients::by_slug(&s.state.db().writer(), "claude-code")
            .unwrap()
            .unwrap();
        {
            let w = s.state.db().writer();
            let cortex_tools::approval::Standing::Pending { request, .. } =
                cortex_tools::approval::standing(&w, &c, "t", s.state.now()).unwrap()
            else {
                panic!()
            };
            cortex_tools::approval::decide(&w, &request, "allow", None, None, s.state.now())
                .unwrap();
        }
        let sub = message(&s.rpc(&tok, Some(&sid), &json!({"jsonrpc": "2.0", "id": 2, "method": "resources/subscribe", "params": {"uri": "cortex://lessons"}})).body);
        assert_eq!(sub["result"], json!({}));
        let rd = message(&s.rpc(&tok, Some(&sid), &json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "cortex://lessons"}})).body);
        assert_eq!(rd["result"]["contents"][0]["mimeType"], "text/markdown");
        let v = message(
            &s.rpc(
                &tok,
                Some(&sid),
                &call(
                    "correct",
                    json!({"mistake": "Rendered without asking", "fix": "Ask first"}),
                    4,
                ),
            )
            .body,
        );
        assert_eq!(v["result"]["isError"], false, "{v}");
        // the update goes out within 3 s on the session's stream; a stream opened with
        // Last-Event-ID gets what it missed
        let auth = format!("Bearer {tok}");
        let t0 = std::time::Instant::now();
        let mut r =
            std::io::BufReader::new(std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap());
        r.get_mut()
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            r.get_mut(),
            "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: {auth}\r\nAccept: text/event-stream\r\nMcp-Session-Id: {sid}\r\nLast-Event-ID: 0\r\n\r\n",
            s.port
        )
        .unwrap();
        let mut seen = false;
        let mut line = String::new();
        while t0.elapsed() < Duration::from_secs(6) {
            line.clear();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            if line.contains("notifications/resources/updated") && line.contains("cortex://lessons")
            {
                seen = true;
                break;
            }
        }
        assert!(seen, "resources/updated within 3 s");
        assert!(t0.elapsed() < Duration::from_secs(4));
        // one stream per session
        let g = s.http(
            "GET",
            "/mcp",
            &[
                ("Authorization", &auth),
                ("Accept", "text/event-stream"),
                ("Mcp-Session-Id", &sid),
            ],
            None,
        );
        assert_eq!(g.status, 409);
    }

    // ---- REST tool parity (07 §4.3 "Headless-Parität") ----

    /// A human message in a conversation, sealed like an import would.
    fn seed_human(s: &Service, conv: &str, ext: &str, text: &str) -> String {
        use cortex_core::ingest::{store_batch, Capture, NormConversation, NormMessage};
        let mut w = s.state.db().writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let l = cortex_core::ledger::Ledger::load(&tx, &SystemClock).unwrap();
        let src = cortex_core::record::ensure_source(
            &tx,
            "quick_capture",
            "Quick capture",
            None,
            s.state.now(),
        )
        .unwrap();
        let msg = NormMessage {
            external_id: ext.into(),
            speaker: "user".into(),
            author: "human".into(),
            text: text.into(),
            ..NormMessage::default()
        };
        let c = NormConversation {
            external_id: conv.into(),
            title: Some("Desktop framework chat".into()),
            ..NormConversation::default()
        };
        let st = store_batch(
            &tx,
            &l,
            &src,
            "quick_capture",
            "capture",
            &c,
            &[msg],
            Capture::Live,
        )
        .unwrap();
        tx.commit().unwrap();
        st.ids[0].clone()
    }

    /// The same small record in a fresh service: records, a note, a direction, a dead end, a
    /// tagging run, fields and a bridge. Returns the ids the steps refer to.
    fn parity_service() -> (Service, HashMap<&'static str, String>) {
        let s = start();
        let now = s.state.now();
        let h1 = seed_human(
            &s,
            "chat-1",
            "m1",
            "We chose Tauri instead of Electron for the desktop app. See ~/Documents/plans/notes.md",
        );
        let h4 = seed_human(
            &s,
            "chat-1",
            "m4",
            "The notarization team id lives in the Tauri config",
        );
        let w = s.state.db().writer();
        let conv: String = w
            .query_row(
                "SELECT conversation_id FROM records WHERE id = ?1",
                [&h1],
                |r| r.get(0),
            )
            .unwrap();
        let seq: i64 = w
            .query_row("SELECT ledger_seq FROM records WHERE id = ?1", [&h1], |r| {
                r.get(0)
            })
            .unwrap();
        let note = cortex_core::ids::new_id("note");
        w.execute("INSERT INTO notes(id, title, slug, body_md, summary, origin, created_at, updated_at, created_by, stale) VALUES (?1, 'Unifolio planning notes', 'unifolio', 'Body about Tauri.', 'Plans.', 'generated', ?2, ?2, 'system', 1)", rusqlite::params![note, now]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('note', ?1, ?2, ?3)", rusqlite::params![note, h1, now]).unwrap();
        let d = cortex_core::ids::new_id("dir");
        w.execute("INSERT INTO directions(id, statement, kind, first_seq, first_record_id, created_at, updated_at, created_by) VALUES (?1, 'A local proxy could give every app memory', 'idea', ?2, ?3, ?4, ?4, 'system')", rusqlite::params![d, seq, h1, now]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('direction', ?1, ?2, ?3)", rusqlite::params![d, h1, now]).unwrap();
        let de = cortex_core::ids::new_id("dead");
        w.execute("INSERT INTO dead_ends(id, statement, reason, first_seq, created_at, updated_at, created_by) VALUES (?1, 'Electron for the desktop app', 'Bundle 180 MB', ?2, ?3, ?3, 'system')", rusqlite::params![de, seq, now]).unwrap();
        w.execute("INSERT INTO provenance(object_type, object_id, record_id, created_at) VALUES ('dead_end', ?1, ?2, ?3)", rusqlite::params![de, h1, now]).unwrap();
        let sch = cortex_core::ids::new_id("sch");
        w.execute("INSERT INTO schemas(id, name, created_by, created_at, updated_at) VALUES (?1, 'Mood', 'user', ?2, ?2)", rusqlite::params![sch, now]).unwrap();
        w.execute("INSERT INTO derivation_runs(id, step, agent, mode, schema_id, started_at, status) VALUES ('run_00000000000000000000000001', 'tagging', 'test', 'no_ai', ?1, ?2, 'ok')", rusqlite::params![sch, now]).unwrap();
        let tag = cortex_core::ids::new_id("tag");
        w.execute(
            "INSERT INTO tags(id, name, created_by, created_at) VALUES (?1, 'calm', 'test', ?2)",
            rusqlite::params![tag, now],
        )
        .unwrap();
        w.execute("INSERT INTO taggings(tag_id, object_type, object_id, run_id, created_by, created_at) VALUES (?1, 'record', ?2, 'run_00000000000000000000000001', 'test', ?3)", rusqlite::params![tag, h1, now]).unwrap();
        w.execute_batch(
            // the seeded taxonomy (V0036) gives way to the two fields of this record
            "DELETE FROM fields; INSERT INTO fields(id, name) VALUES (1, 'Software'), (2, 'Physics')",
        )
        .unwrap();
        w.execute("INSERT INTO record_fields(record_id, field_id, weight) VALUES (?1, 1, 0.7), (?1, 2, 0.3), (?2, 1, 1.0)", rusqlite::params![h1, h4]).unwrap();
        w.execute("INSERT INTO bridges(id, a_type, a_id, c_type, c_id, status, created_at, object_type, object_id, fields_json, strength, first_at, idea)
                   VALUES ('brg_1', 'record', ?1, 'record', ?2, 'candidate', ?3, 'note', ?4, '[\"Software\",\"Physics\"]', 0.8, ?3, 'Physics of sync')", rusqlite::params![h1, h4, now, note]).unwrap();
        let ent = cortex_core::ids::new_id("ent");
        w.execute("INSERT INTO entities(id, type, name, name_norm, created_by, created_at, updated_at) VALUES (?1, 'book', 'Dune', 'dune', 'system', ?2, ?2)", rusqlite::params![ent, now]).unwrap();
        drop(w);
        let folder = s.sock.parent().unwrap().to_path_buf();
        let dir = folder.to_string_lossy().into_owned();
        std::fs::write(folder.join("in.md"), "# Notes\n\nSomething to import.\n").unwrap();
        let ids = HashMap::from([
            ("h1", h1),
            ("conv", conv),
            ("note", note),
            ("dir", d),
            ("ent", ent),
            ("seq", seq.to_string()),
            ("base", dir),
        ]);
        (s, ids)
    }

    /// Ids (`rcl_01J…`: a prefix and a ULID) and times of day differ between two services; the
    /// folders of the two records too. Everything else must be the same.
    fn normalize(v: &Value, base: &str) -> Value {
        fn text(s: &str, base: &str) -> String {
            // a board's node keys (16 hex characters) are random on each side
            if s.len() == 16
                && s.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                return "<key>".into();
            }
            let mut s = s.replace(base, "<base>");
            // block ids: `blk_` + 10 random lower-case characters
            while let Some(i) = s.find("blk_") {
                let tail: String = s[i + 4..].chars().take(10).collect();
                if tail.len() == 10
                    && tail
                        .chars()
                        .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
                {
                    s.replace_range(i..i + 14, "blk<id>");
                } else {
                    break;
                }
            }
            // usage_summary: the tokens recalls handed over (ids tokenize differently)
            if let Some(i) = s.find("handed over ") {
                let a = i + "handed over ".len();
                let n = s[a..].chars().take_while(char::is_ascii_digit).count();
                s.replace_range(a..a + n, "<n>");
            }
            let c: Vec<char> = s.chars().collect();
            let mut out = String::with_capacity(s.len());
            let mut i = 0;
            while i < c.len() {
                // prefix_ + a ULID (26 characters) or its short form in packed text (6)
                if c[i] == '_' && i > 0 && c[i - 1].is_ascii_lowercase() {
                    let n = c[i + 1..]
                        .iter()
                        .take_while(|x| x.is_ascii_digit() || x.is_ascii_uppercase())
                        .count();
                    if n >= 6 {
                        out.push_str("_<id>");
                        i += 1 + n;
                        continue;
                    }
                }
                // hh:mm:ss
                if i + 8 <= c.len()
                    && c[i].is_ascii_digit()
                    && c[i + 1].is_ascii_digit()
                    && c[i + 2] == ':'
                    && c[i + 5] == ':'
                    && c[i + 3].is_ascii_digit()
                    && c[i + 6].is_ascii_digit()
                {
                    out.push_str("<t>");
                    i += 8;
                    continue;
                }
                // hh:mm (two services can sit on either side of a minute on a slow run)
                if i + 5 <= c.len()
                    && (i == 0 || !c[i - 1].is_ascii_digit())
                    && c[i].is_ascii_digit()
                    && c[i + 1].is_ascii_digit()
                    && c[i + 2] == ':'
                    && c[i + 3].is_ascii_digit()
                    && c[i + 4].is_ascii_digit()
                    && c.get(i + 5)
                        .is_none_or(|x| !x.is_ascii_digit() && *x != ':')
                {
                    out.push_str("<t>");
                    i += 5;
                    continue;
                }
                out.push(c[i]);
                i += 1;
            }
            out
        }
        match v {
            Value::String(s) => Value::String(text(s, base)),
            Value::Array(a) => Value::Array(a.iter().map(|x| normalize(x, base)).collect()),
            Value::Object(m) => Value::Object(
                m.iter()
                    .map(|(k, x)| {
                        // times, and token counts (ids of other lengths tokenize differently)
                        let timing = k.ends_with("_ms")
                            || k == "timings"
                            || k.ends_with("_at")
                            || k == "tokens"
                            || k == "tokens_handed_over"
                            // usage_summary's period end is the clock of each service
                            || (k == "to" && x.is_i64());
                        (
                            k.clone(),
                            if timing && !x.is_null() {
                                json!("<n>")
                            } else {
                                normalize(x, base)
                            },
                        )
                    })
                    .collect(),
            ),
            // scores carry the recency of a millisecond clock: equal to six places
            Value::Number(n) if n.is_f64() => {
                json!((n.as_f64().unwrap_or(0.0) * 1e6).round() / 1e6)
            }
            x => x.clone(),
        }
    }

    /// Order-free form: arrays and the lines of texts sorted. Two writes in the same millisecond
    /// (a decision and its record) may list in either order in two services.
    /// Removes what differs between two runs of the same council call: its call code and the times.
    fn scrub_run(v: &mut Value) {
        match v {
            Value::Object(o) => {
                o.remove("header");
                o.remove("at");
                for x in o.values_mut() {
                    scrub_run(x);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(scrub_run),
            _ => {}
        }
    }

    fn unordered(v: &Value) -> Value {
        match v {
            Value::String(s) => {
                let mut l: Vec<&str> = s.lines().collect();
                l.sort_unstable();
                Value::String(l.join("\n"))
            }
            Value::Array(a) => {
                let mut x: Vec<Value> = a.iter().map(unordered).collect();
                x.sort_by_key(Value::to_string);
                Value::Array(x)
            }
            Value::Object(m) => {
                Value::Object(m.iter().map(|(k, x)| (k.clone(), unordered(x))).collect())
            }
            x => x.clone(),
        }
    }

    type Step = (
        &'static str,
        fn(&HashMap<&'static str, String>) -> Value,
        Option<(&'static str, &'static str)>,
    );

    #[test]
    fn rest_and_cli_answer_exactly_what_mcp_answers_for_every_tool() {
        // two services with the same record: one is asked over MCP, the other over REST; both
        // with the same profile (`cli`, the person's own), so every answer must be the same
        let (a, mut ia) = parity_service();
        let (b, mut ib) = parity_service();
        let _ = a.uds("GET", "/api/tools", None); // makes the `cli` profile in A
        let tok = a.token_for("cli");
        // the person's CLI on the socket reads with the rights of its class (spec 23 §3 rule 6);
        // the same rights in the table for the MCP twin of this comparison
        a.state
            .db()
            .writer()
            .execute(
                "UPDATE agent_clients SET approval = 'approved', admin = 1, outbound = 0, locality = 'local' WHERE slug = 'cli'",
                [],
            )
            .unwrap();
        let sid = {
            let r = a.rpc(&tok, None, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "parity", "version": "1"}}}));
            r.headers
                .lines()
                .find_map(|l| l.strip_prefix("mcp-session-id: "))
                .unwrap()
                .trim()
                .to_string()
        };
        let steps: Vec<Step> = vec![
            (
                "recall",
                |_| json!({"query": "Tauri desktop", "budget_tokens": 1500}),
                Some(("rid", "/structuredContent/recall")),
            ),
            (
                "correct",
                |_| json!({"mistake": "Started a 4K render without asking", "fix": "Ask before any render over 5 minutes", "severity": "high"}),
                Some(("lesson", "/structuredContent/lesson")),
            ),
            (
                "lessons_for",
                |_| json!({"task": "render the turntable at 4K", "tool": "Bash: blender -b"}),
                None,
            ),
            ("search", |_| json!({"query": "Tauri", "limit": 5}), None),
            (
                "get_note",
                |i| json!({"id": i["note"], "include": ["body", "sources", "backlinks", "versions", "lessons", "related"]}),
                None,
            ),
            ("list_notes", |_| json!({"stale_only": true}), None),
            (
                "decide",
                |_| json!({"title": "Desktop framework", "decision": "Use Tauri, not Electron.", "reasoning": "Smaller bundle.", "alternatives": [{"option": "Electron", "why_not": "180 MB"}]}),
                Some(("dec", "/structuredContent/decision")),
            ),
            (
                "remember",
                |i| json!({"text": "The build server is called atlas.", "kind": "fact", "about": [i["dec"]]}),
                Some(("mem", "/structuredContent/ref")),
            ),
            ("graph_neighbors", |i| json!({"id": i["dec"]}), None),
            (
                "timeline",
                |_| json!({"from": "2020-01", "include": ["records", "decisions", "lessons"], "granularity": "month"}),
                None,
            ),
            (
                "feedback",
                |i| json!({"recall_id": i["rid"], "helpful": true, "items": [{"ref": i["lesson"], "helpful": true}]}),
                None,
            ),
            ("directions", |_| json!({"topic": "proxy"}), None),
            ("dead_ends", |_| json!({"topic": "electron"}), None),
            (
                "record_outcome",
                |i| json!({"direction_id": i["dir"], "result": "confirmed", "summary": "it works", "evidence": [i["h1"]]}),
                None,
            ),
            (
                "prove",
                |i| json!({"entry_id": i["seq"], "out_dir": format!("{}/proofs", i["base"])}),
                None,
            ),
            (
                "ask",
                |_| json!({"question": "Why Tauri instead of Electron?"}),
                None,
            ),
            ("find_files", |_| json!({"query": "notes"}), None),
            ("first_mention", |_| json!({"topic": "Tauri"}), None),
            ("what_next", |_| json!({}), None),
            (
                "open_entry",
                |i| json!({"id": i["h1"], "versions": true}),
                None,
            ),
            ("thread", |i| json!({"id": i["h1"]}), None),
            (
                "replies",
                |i| json!({"id": i["h1"], "scope": "everywhere"}),
                None,
            ),
            (
                "preview_file",
                |i| json!({"id": i["h1"], "max_chars": 200}),
                None,
            ),
            (
                "edit_entry",
                |i| json!({"id": i["mem"], "text": "The build server is called atlas-2."}),
                None,
            ),
            ("read_note", |i| json!({"id": i["note"]}), None),
            (
                "propose_folders",
                |_| json!({}),
                Some(("proposal", "/structuredContent/proposal")),
            ),
            (
                "make_folder",
                |i| json!({"name": "Thesis", "from_proposal": {"proposal": i["proposal"], "index": 0}}),
                None,
            ),
            ("make_folder", |_| json!({"name": "Other"}), None),
            (
                "file_entries",
                |i| json!({"ids": [i["h1"]], "folder": "Other", "mode": "add"}),
                None,
            ),
            (
                "merge_folders",
                |_| json!({"a": "Thesis", "b": "Other"}),
                None,
            ),
            ("refresh_stale_notes", |_| json!({"dry_run": true}), None),
            ("propose_schemas", |_| json!({}), None),
            (
                "run_schema",
                |_| json!({"schema": "Mood", "scope": {}}),
                None,
            ),
            (
                "compare_runs",
                |_| json!({"a": "run_00000000000000000000000001", "b": "run_00000000000000000000000001"}),
                None,
            ),
            ("coverage", |_| json!({"schema": "Mood"}), None),
            ("show_view", |_| json!({"name": "clock"}), None),
            (
                "build_table",
                |_| json!({"across": "time:month", "down": "author"}),
                None,
            ),
            ("highlight", |_| json!({"query": "Tauri"}), None),
            (
                "set_period",
                |_| json!({"from": "2026-01", "to": "2026-12"}),
                None,
            ),
            ("open_timeline", |_| json!({"date": "2026-03-04"}), None),
            ("read_window", |_| json!({}), None),
            ("undo", |_| json!({}), None),
            (
                "import",
                |i| json!({"path": format!("{}/in.md", i["base"]), "source": "markdown"}),
                None,
            ),
            (
                "add_exclusion",
                |_| json!({"rule": {"type": "keyword", "value": "payroll"}}),
                None,
            ),
            (
                "mark_not_mine",
                |i| json!({"conversation": i["conv"]}),
                None,
            ),
            (
                "check_resume",
                |_| json!({"text": "Led the migration to Tauri instead of Electron\nBuilt a quantum computer in my garage"}),
                None,
            ),
            ("bridges", |_| json!({"topic": "physics"}), None),
            ("range", |_| json!({"period": {"from": "2020-01"}}), None),
            ("usage_summary", |_| json!({"period": "month"}), None),
            // phase 6 (13 §1.4, 14 §5)
            (
                "council",
                |_| json!({"question": "Which database fits the sync feature?"}),
                None,
            ),
            ("best_model", |_| json!({"task_kind": "debugging"}), None),
            ("session_swarm", |_| json!({"session_id": "latest"}), None),
            (
                "make_cards",
                |i| json!({"source": format!("record:{}", i["h1"]), "deck": "Parity", "count": 2}),
                None,
            ),
            ("due_cards", |_| json!({}), None),
            ("review_stats", |_| json!({"period": "week"}), None),
            // Canvas board, Collections, Outliner (02 §3.5, §4.7, §5.5)
            (
                "canvas_create",
                |_| json!({"name": "Parity board"}),
                Some(("cnv", "/structuredContent/canvas_id")),
            ),
            (
                "canvas_add",
                |i| json!({"canvas_id": i["cnv"], "refs": [i["note"], i["h1"]], "group": "Parity"}),
                None,
            ),
            (
                "canvas_fill",
                |_| json!({"question": "Lay out everything about Tauri"}),
                None,
            ),
            ("collection_query", |_| json!({"filter": "type:Book"}), None),
            (
                "set_field",
                |i| json!({"entity_id": i["ent"], "field": "status", "value": "reading"}),
                None,
            ),
            (
                "append_block",
                |i| json!({"note_id": i["note"], "text": "Check the annual plan price"}),
                Some(("blk", "/structuredContent/id")),
            ),
            ("get_block", |i| json!({"id": i["blk"]}), None),
            // phase 8 (02 §6.9, §7.4, §8.5)
            (
                "studio_create",
                |_| json!({"format": "timeline", "selection": {"kind": "search", "query": "Tauri"}}),
                None,
            ),
            (
                "studio_get",
                |_| json!({"id": "std_00000000000000000000000000"}),
                None,
            ),
            (
                "research",
                |_| json!({"question": "Which desktop framework did we choose?"}),
                None,
            ),
            (
                "reader_save",
                |_| json!({"url": "https://example.org/a"}),
                None,
            ),
            ("highlights", |_| json!({"query": "tauri"}), None),
            ("backup", |_| json!({}), None),
            ("timestamp", |_| json!({}), None),
            (
                "import_status",
                |_| json!({"job": "job_00000000000000000000000000"}),
                None,
            ),
            (
                "get_note",
                |_| json!({"id": "note_00000000000000000000000000"}),
                None,
            ),
        ];
        let mut seen: Vec<&str> = Vec::new();
        for (n, (name, args, keep)) in steps.iter().enumerate() {
            seen.push(name);
            let id = i64::try_from(n).unwrap() + 10;
            let r = a.rpc(&tok, Some(&sid), &call(name, args(&ia), id));
            let mcp = message(&r.body)["result"].clone();
            assert!(mcp.is_object(), "{name}: {}", r.body);
            let (st, mut rest) = b.uds(
                "POST",
                &format!("/api/tools/{name}?format=mcp"),
                Some(args(&ib)),
            );
            if mcp["isError"] == true {
                assert_ne!(st, 200, "{name}: an error is no 200");
                assert_eq!(rest["error"], rest["structuredContent"]["error"], "{name}");
                rest.as_object_mut().unwrap().remove("error");
            } else {
                assert_eq!(st, 200, "{name}: {rest}");
            }
            let (mut m, mut r) = (normalize(&mcp, &ia["base"]), normalize(&rest, &ib["base"]));
            if *name == "council" {
                // every council run has its own call code (header) and stage times
                scrub_run(&mut m);
                scrub_run(&mut r);
            }
            if m != r {
                assert_eq!(
                    unordered(&m),
                    unordered(&r),
                    "{name}: REST differs from MCP"
                );
            }
            if let Some((k, ptr)) = keep {
                ia.insert(
                    k,
                    mcp.pointer(ptr)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                );
                ib.insert(
                    k,
                    rest.pointer(ptr)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                );
            }
        }
        let mut all: Vec<&str> = cortex_tools::registry::all()
            .iter()
            .map(|t| t.name)
            .collect();
        all.sort_unstable();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen, all, "every tool is compared");
        // the tool list of the door is the MCP tool list of the same profile
        let (_, l) = b.uds("GET", "/api/tools", None);
        let m = message(
            &a.rpc(
                &tok,
                Some(&sid),
                &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            )
            .body,
        );
        assert_eq!(l["tools"], m["result"]["tools"]);
        // the plain body is the tool's structuredContent (what `--json` prints and the app reads)
        let (st, flat) = b.uds(
            "POST",
            "/api/tools/search",
            Some(json!({"query": "Tauri", "limit": 5})),
        );
        let (_, full) = b.uds(
            "POST",
            "/api/tools/search?format=mcp",
            Some(json!({"query": "Tauri", "limit": 5})),
        );
        assert_eq!(st, 200);
        assert_eq!(
            normalize(&flat, ""),
            normalize(&full["structuredContent"], "")
        );
        // unknown tool, bad input
        let (st, v) = b.uds("POST", "/api/tools/nope", Some(json!({})));
        assert_eq!((st, v["error"]["code"].as_str()), (404, Some("NOT_FOUND")));
        let (st, v) = b.uds("POST", "/api/tools/search", Some(json!({"limit": "x"})));
        assert_eq!(
            (st, v["error"]["code"].as_str()),
            (400, Some("INVALID_ARGUMENT")),
            "{v}"
        );
        // the person's own profiles are not agents in Settings
        let (_, agents) = b.uds("GET", "/api/agents", None);
        assert!(agents["agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["slug"] != "cli"));
        // every REST call is audited like an MCP call, under its own surface
        let n: i64 = b
            .state
            .db()
            .writer()
            .query_row(
                "SELECT count(*) FROM tool_calls WHERE surface = 'cli'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(n >= 50, "{n}");
    }
}
