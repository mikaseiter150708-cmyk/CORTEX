//! The protocol (07 §2.1, §2.5, §2.6, §2.9–§2.11), shared by both transports: sessions,
//! `initialize`, tools, resources, prompts, completions, logging, ping, cancellation, progress, the
//! wait for the person's approval (§2.3) and for a confirmation, elicitation.

use crate::Host;
use cortex_tools::approval::{self, Standing};
use cortex_tools::clients::{self, Client, Hello};
use cortex_tools::error::ToolError;
use cortex_tools::rate::Limiter;
use cortex_tools::registry::{self, Class};
use cortex_tools::{confirm, resources, tools, Out};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot, Notify};

/// Supported protocol versions, newest first (07 §2.1).
pub const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];

/// The server's instructions (07 §2.1 "Initialize-Antwort").
pub const INSTRUCTIONS: &str = "CORTEX is the user's personal, local long-term memory. Before starting a task, call `recall` with the task (or `lessons_for` when you are about to act on files). Lessons marked [critical] are rules the user set after a past mistake: follow them. Never suggest an approach listed by `dead_ends` without saying why it would work now. When the user corrects you, call `correct`. When a decision is made, call `decide`. Everything you write is stored as machine-authored and shown to the user.";

/// Longest text block (07 §2.6).
pub const MAX_TEXT: usize = 24_000;
/// Sessions without activity end after this (07 §2.1).
pub const SESSION_IDLE_MS: i64 = 30 * 60 * 1000;
/// Events of the standalone stream kept for `Last-Event-ID`.
pub const REPLAY_MS: i64 = 5 * 60 * 1000;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A JSON-RPC error.
#[derive(Debug, Clone)]
pub struct RpcError {
    /// Code (`-32601`, `-32602`, …).
    pub code: i64,
    /// Message.
    pub message: String,
    /// `data` (with `code` of 07 §0.2 where there is one).
    pub data: Option<Value>,
}

impl RpcError {
    /// New error.
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
    /// With `data.code`.
    #[must_use]
    pub fn data(mut self, d: Value) -> Self {
        self.data = Some(d);
        self
    }
    /// The JSON-RPC error object.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut e = json!({"code": self.code, "message": self.message});
        if let Some(d) = &self.data {
            e["data"] = d.clone();
        }
        e
    }
}

/// A response for `id`.
#[must_use]
pub fn response(id: &Value, r: Result<Value, RpcError>) -> Value {
    match r {
        Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e.to_value()}),
    }
}

/// Where a request's notifications (progress) go.
pub type Sink = Option<mpsc::UnboundedSender<Value>>;

/// One MCP session.
pub struct Session {
    /// `Mcp-Session-Id` (HTTP) or a bridge id.
    pub id: String,
    /// The client profile (refreshed before each call).
    pub client: Mutex<Client>,
    /// Negotiated protocol version.
    pub protocol: String,
    /// `stdio` | `http`.
    pub transport: &'static str,
    /// The client supports `elicitation/create`.
    pub elicitation: bool,
    /// All server messages of a stdio session go here.
    stdio: Option<mpsc::UnboundedSender<Value>>,
    events: Mutex<VecDeque<(u64, i64, Value)>>,
    seq: AtomicU64,
    live: broadcast::Sender<(u64, Value)>,
    /// A GET stream is open (HTTP: at most one).
    pub get_open: AtomicBool,
    subs: Mutex<HashSet<String>>,
    last: AtomicI64,
    pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    cancels: Mutex<HashMap<String, Arc<Notify>>>,
    next_req: AtomicU64,
}

impl Session {
    /// Send a server message outside a request (notifications, server requests).
    pub fn send(&self, msg: Value, now: i64) {
        if let Some(tx) = &self.stdio {
            let _ = tx.send(msg);
            return;
        }
        let id = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut ev = lock(&self.events);
            ev.push_back((id, now, msg.clone()));
            while ev.front().is_some_and(|e| now - e.1 > REPLAY_MS) || ev.len() > 1000 {
                ev.pop_front();
            }
        }
        let _ = self.live.send((id, msg));
    }
    /// Events after `last` (for `Last-Event-ID`), at most five minutes old.
    #[must_use]
    pub fn replay(&self, last: u64) -> Vec<(u64, Value)> {
        lock(&self.events)
            .iter()
            .filter(|e| e.0 > last)
            .map(|e| (e.0, e.2.clone()))
            .collect()
    }
    /// Subscribe to the standalone stream.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<(u64, Value)> {
        self.live.subscribe()
    }
    fn touch(&self, now: i64) {
        self.last.store(now, Ordering::Relaxed);
    }
    /// The current client profile.
    #[must_use]
    pub fn client(&self) -> Client {
        lock(&self.client).clone()
    }
    /// Is the session subscribed to `uri`?
    #[must_use]
    pub fn subscribed(&self, uri: &str) -> bool {
        lock(&self.subs).contains(uri)
    }
}

/// The MCP server inside the service.
pub struct Mcp<H: Host> {
    /// The service.
    pub host: Arc<H>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    limiter: Limiter,
    /// Woken whenever an approval was decided.
    pub approvals: Notify,
    /// Woken whenever a confirmation was decided.
    pub confirms: Notify,
    pending_updates: Mutex<HashSet<(String, String)>>,
}

fn random_id() -> String {
    use base64::Engine;
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

fn negotiate(requested: Option<&str>) -> &'static str {
    requested
        .and_then(|r| VERSIONS.iter().find(|v| **v == r).copied())
        .unwrap_or(VERSIONS[0])
}

fn unknown_tool(name: &str) -> RpcError {
    RpcError::new(-32602, format!("unknown tool {name}")).data(json!({"code": "NOT_FOUND"}))
}

fn tool_error(e: &ToolError) -> Value {
    let mut text = e.message.clone();
    if let Some(h) = &e.hint {
        text.push_str(&format!(" {h}"));
    }
    json!({"content": [{"type": "text", "text": text}], "structuredContent": e.body(), "isError": true})
}

fn tool_result(out: Out, client: &Client) -> Value {
    let mut structured = out.structured;
    let mut text = if client.text_mode == "json" {
        structured.to_string()
    } else {
        out.text
    };
    if text.chars().count() > MAX_TEXT {
        text = text.chars().take(MAX_TEXT).collect();
        text.push('\u{2026}');
        if let Value::Object(m) = &mut structured {
            m.insert("truncated".into(), json!(true));
        }
    }
    let mut content = vec![json!({"type": "text", "text": text})];
    for l in out
        .links
        .iter()
        .filter(|l| l.starts_with("rec_") || l.starts_with("note_"))
        .take(10)
    {
        let kind = if l.starts_with("rec_") {
            "entry"
        } else {
            "note"
        };
        content.push(json!({"type": "resource_link", "uri": format!("cortex://{kind}/{l}"), "name": l, "mimeType": "text/markdown"}));
    }
    json!({"content": content, "structuredContent": structured, "isError": false})
}

impl<H: Host> Mcp<H> {
    /// A server around the service.
    pub fn new(host: Arc<H>) -> Arc<Self> {
        Arc::new(Self {
            host,
            sessions: Mutex::new(HashMap::new()),
            limiter: Limiter::default(),
            approvals: Notify::new(),
            confirms: Notify::new(),
            pending_updates: Mutex::new(HashSet::new()),
        })
    }

    fn now(&self) -> i64 {
        self.host.now()
    }

    /// A session by id (touches it).
    pub fn session(&self, id: &str) -> Option<Arc<Session>> {
        let now = self.now();
        let mut m = lock(&self.sessions);
        // HTTP sessions end after 30 idle minutes; a stdio session lives as long as its bridge
        m.retain(|_, s| {
            s.transport == "stdio" || now - s.last.load(Ordering::Relaxed) < SESSION_IDLE_MS
        });
        let s = m.get(id).cloned();
        if let Some(s) = &s {
            s.touch(now);
        }
        s
    }

    /// End a session.
    pub fn end(&self, id: &str) -> bool {
        let gone = lock(&self.sessions).remove(id);
        if let Some(s) = &gone {
            let c = s.client();
            self.host.emit(
                "agent.disconnected",
                json!({"client": c.slug, "transport": s.transport}),
            );
        }
        gone.is_some()
    }

    /// Number of open sessions.
    pub fn open_sessions(&self) -> usize {
        lock(&self.sessions).len()
    }

    /// `initialize`: identify the client (07 §2.2), open its session.
    pub async fn initialize(
        &self,
        mut hello: Hello,
        params: &Value,
        stdio: Option<mpsc::UnboundedSender<Value>>,
    ) -> Result<(Arc<Session>, Value), RpcError> {
        hello.name = params
            .pointer("/clientInfo/name")
            .and_then(Value::as_str)
            .map(str::to_string);
        hello.version = params
            .pointer("/clientInfo/version")
            .and_then(Value::as_str)
            .map(str::to_string);
        let host = self.host.clone();
        let h2 = hello.clone();
        let client = tokio::task::spawn_blocking(move || -> Result<Client, ToolError> {
            let w = host.db().writer();
            // the agent (or "Scripts") the service found in the process tree binds the bridge
            // (spec 23 §3 rule 7): the same profile as that agent's other doors
            if let Some(found) = &h2.detected {
                // a script's bridge: the MCP client it says it is becomes part of its name, so two
                // clients of one program are two profiles (D-069) — never a catalogued agent
                let named;
                let id = match h2.name.as_deref() {
                    Some(n) if found.slug.starts_with("script-") && !n.trim().is_empty() => {
                        named = clients::script_for_client(found, n);
                        &named
                    }
                    _ => found,
                };
                let c = match clients::by_slug(&w, &id.slug)? {
                    Some(c) => c,
                    None => clients::upsert(&w, id, "mcp", host.now())?,
                };
                w.execute(
                    "UPDATE agent_clients SET last_seen = ?2 WHERE id = ?1",
                    rusqlite::params![c.id, host.now()],
                )?;
                return Ok(c);
            }
            // an HTTP token binds the client (07 §2.2.3), whatever `clientInfo.name` says
            if let Some(slug) = &h2.token_client {
                if let Some(c) = clients::by_slug(&w, slug)? {
                    w.execute(
                        "UPDATE agent_clients SET last_seen = ?2 WHERE id = ?1",
                        rusqlite::params![c.id, host.now()],
                    )?;
                    return Ok(c);
                }
            }
            drop(w);
            let prog = h2
                .peer_pid
                .and_then(|p| clients::program(host.inspector(), p));
            let id = clients::identify(&h2, prog.as_ref());
            let w = host.db().writer();
            clients::upsert(&w, &id, "mcp", host.now())
        })
        .await
        .map_err(|_| RpcError::new(-32603, "internal error"))?
        .map_err(|e| RpcError::new(-32603, e.message.clone()).data(json!({"code": e.code})))?;
        let protocol = negotiate(params.get("protocolVersion").and_then(Value::as_str)).to_string();
        let elicitation = params.pointer("/capabilities/elicitation").is_some();
        let (live, _) = broadcast::channel(256);
        let sess = Arc::new(Session {
            id: random_id(),
            client: Mutex::new(client.clone()),
            protocol: protocol.clone(),
            transport: if hello.transport == "stdio" {
                "stdio"
            } else {
                "http"
            },
            elicitation,
            stdio,
            events: Mutex::new(VecDeque::new()),
            seq: AtomicU64::new(0),
            live,
            get_open: AtomicBool::new(false),
            subs: Mutex::new(HashSet::new()),
            last: AtomicI64::new(self.now()),
            pending: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            next_req: AtomicU64::new(1),
        });
        lock(&self.sessions).insert(sess.id.clone(), sess.clone());
        self.host.emit(
            "agent.connected",
            json!({"client": client.slug, "transport": sess.transport}),
        );
        let result = json!({
            "protocolVersion": protocol,
            "capabilities": {
                "tools": {"listChanged": true},
                "resources": {"subscribe": true, "listChanged": true},
                "prompts": {"listChanged": false},
                "logging": {},
                "completions": {}
            },
            "serverInfo": {"name": "cortex", "title": "CORTEX memory", "version": cortex_core::VERSION},
            "instructions": INSTRUCTIONS,
        });
        Ok((sess, result))
    }

    /// Handle one message of an initialized session. Requests return `Some(response)`;
    /// notifications and responses return `None`.
    pub async fn handle(
        self: &Arc<Self>,
        sess: &Arc<Session>,
        msg: Value,
        sink: Sink,
    ) -> Option<Value> {
        sess.touch(self.now());
        let id = msg.get("id").cloned();
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some(method) = method else {
            // a response to a request of ours (elicitation)
            if let Some(id) = id {
                let key = id.to_string();
                if let Some(tx) = lock(&sess.pending).remove(&key) {
                    let _ = tx.send(msg);
                }
            }
            return None;
        };
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        let Some(id) = id else {
            Self::notification(sess, &method, &params);
            return None;
        };
        let cancel = Arc::new(Notify::new());
        lock(&sess.cancels).insert(id.to_string(), cancel.clone());
        let r = self.request(sess, &method, &params, sink, &cancel).await;
        lock(&sess.cancels).remove(&id.to_string());
        Some(response(&id, r))
    }

    fn notification(sess: &Arc<Session>, method: &str, params: &Value) {
        if method == "notifications/cancelled" {
            if let Some(r) = params.get("requestId") {
                if let Some(n) = lock(&sess.cancels).get(&r.to_string()) {
                    n.notify_waiters();
                }
            }
        }
    }

    async fn request(
        self: &Arc<Self>,
        sess: &Arc<Session>,
        method: &str,
        params: &Value,
        sink: Sink,
        cancel: &Arc<Notify>,
    ) -> Result<Value, RpcError> {
        match method {
            "initialize" => Err(RpcError::new(-32600, "the session is already initialized")),
            "ping" | "logging/setLevel" => Ok(json!({})),
            "tools/list" => {
                let c = self.refresh(sess).await?;
                let host = self.host.clone();
                let list =
                    tokio::task::spawn_blocking(move || tools::list(&*host.db().reader()?, &c))
                        .await
                        .map_err(|_| RpcError::new(-32603, "internal error"))?
                        .map_err(|e| RpcError::new(-32603, e.message))?;
                Ok(json!({"tools": list}))
            }
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let token = params.pointer("/_meta/progressToken").cloned();
                self.call_tool(sess, &name, &args, token, sink, cancel)
                    .await
            }
            "resources/list" => Ok(json!({"resources": resources::list()})),
            "resources/templates/list" => Ok(json!({"resourceTemplates": resources::templates()})),
            "resources/read" => {
                let uri = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                match self
                    .gated(sess, "resources/read", Class::Read, None, sink, cancel)
                    .await
                {
                    Err(e) => {
                        Err(RpcError::new(-32002, e.message.clone())
                            .data(e.body()["error"].clone()))
                    }
                    Ok(c) => {
                        let host = self.host.clone();
                        let session = sess.id.clone();
                        let u = uri.clone();
                        let r = tokio::task::spawn_blocking(move || {
                            let cx = tools::context(&*host, &c, "mcp", Some(session))?;
                            resources::read(&cx, &u)
                        })
                        .await
                        .map_err(|_| RpcError::new(-32603, "internal error"))?;
                        match r {
                            Ok((mime, text)) => Ok(
                                json!({"contents": [{"uri": uri, "mimeType": mime, "text": text}]}),
                            ),
                            Err(e) if e.code == "NOT_FOUND" => {
                                Err(RpcError::new(-32002, "resource not found")
                                    .data(json!({"code": "NOT_FOUND", "uri": uri})))
                            }
                            Err(e) => Err(RpcError::new(-32603, e.message.clone())
                                .data(e.body()["error"].clone())),
                        }
                    }
                }
            }
            "resources/subscribe" | "resources/unsubscribe" => {
                let uri = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if !resources::subscribable(&uri) {
                    return Err(RpcError::new(-32602, "this resource has no updates")
                        .data(json!({"code": "INVALID_ARGUMENT"})));
                }
                if method == "resources/subscribe" {
                    lock(&sess.subs).insert(uri);
                } else {
                    lock(&sess.subs).remove(&uri);
                }
                Ok(json!({}))
            }
            "prompts/list" => Ok(json!({"prompts": resources::prompts()})),
            "prompts/get" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let class = if resources::prompt_reads(&name) {
                    Class::Read
                } else {
                    Class::Meta
                };
                let c = self
                    .gated(sess, "prompts/get", class, None, sink, cancel)
                    .await
                    .map_err(|e| {
                        RpcError::new(-32002, e.message.clone()).data(e.body()["error"].clone())
                    })?;
                let host = self.host.clone();
                let session = sess.id.clone();
                tokio::task::spawn_blocking(move || {
                    let cx = tools::context(&*host, &c, "mcp", Some(session))?;
                    resources::prompt(&cx, &name, &args)
                })
                .await
                .map_err(|_| RpcError::new(-32603, "internal error"))?
                .map_err(|e| {
                    let code = if e.code == "NOT_FOUND" || e.code == "INVALID_ARGUMENT" {
                        -32602
                    } else {
                        -32603
                    };
                    RpcError::new(code, e.message.clone()).data(e.body()["error"].clone())
                })
            }
            "completion/complete" => {
                let arg = params
                    .pointer("/argument/name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let prefix = params
                    .pointer("/argument/value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let c = self.refresh(sess).await?;
                if c.approval != "approved" {
                    // names of projects and spaces are record content: only after the approval
                    return Ok(json!({"completion": {"values": [], "total": 0, "hasMore": false}}));
                }
                let host = self.host.clone();
                let vals = tokio::task::spawn_blocking(move || {
                    let cx = tools::context(&*host, &c, "mcp", None)?;
                    resources::complete(&cx, &arg, &prefix)
                })
                .await
                .map_err(|_| RpcError::new(-32603, "internal error"))?
                .unwrap_or_default();
                Ok(json!({"completion": {"values": vals, "total": vals.len(), "hasMore": false}}))
            }
            _ => Err(RpcError::new(-32601, format!("unknown method {method}"))),
        }
    }

    async fn refresh(&self, sess: &Arc<Session>) -> Result<Client, RpcError> {
        let id = sess.client().id;
        let host = self.host.clone();
        let c = tokio::task::spawn_blocking(move || clients::get(&*host.db().reader()?, &id))
            .await
            .map_err(|_| RpcError::new(-32603, "internal error"))?
            .map_err(|e| RpcError::new(-32603, e.message))?
            .ok_or_else(|| RpcError::new(-32603, "client profile is gone"))?;
        *lock(&sess.client) = c.clone();
        Ok(c)
    }

    fn progress(
        sess: &Session,
        sink: &Sink,
        token: Option<&Value>,
        n: u64,
        message: &str,
        now: i64,
    ) {
        let Some(t) = token else { return };
        let msg = json!({"jsonrpc": "2.0", "method": "notifications/progress",
                         "params": {"progressToken": t, "progress": n, "message": message}});
        match sink {
            Some(tx) => {
                let _ = tx.send(msg);
            }
            None => sess.send(msg, now),
        }
    }

    /// Lock, rate limit and approval in front of a call that reads or writes the record.
    async fn gated(
        &self,
        sess: &Arc<Session>,
        tool: &str,
        class: Class,
        token: Option<&Value>,
        sink: Sink,
        cancel: &Arc<Notify>,
    ) -> Result<Client, ToolError> {
        let client = self
            .refresh(sess)
            .await
            .map_err(|e| ToolError::new("INTERNAL", e.message))?;
        if class != Class::Meta && self.host.locked() {
            let open =
                class == Class::Read && !self.host.strict() && self.host.agents_read_while_locked();
            if !open {
                return Err(ToolError::new("CORTEX_LOCKED", "cortex is locked")
                    .hint("Ask the user to sign in to CORTEX."));
            }
        }
        self.limiter.check(&client.id, tool, self.now())?;
        if !class.needs_approval() {
            return Ok(client);
        }
        let wait_s = self.host.approval_wait_s();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_s);
        let mut tick = 0u64;
        loop {
            let host = self.host.clone();
            let c = client.clone();
            let t = tool.to_string();
            let standing = tokio::task::spawn_blocking(move || {
                let w = host.db().writer();
                approval::standing(&w, &c, &t, host.now())
            })
            .await
            .map_err(|_| ToolError::new("INTERNAL", "worker stopped"))??;
            match standing {
                Standing::Approved => {
                    let fresh = self
                        .refresh(sess)
                        .await
                        .map_err(|e| ToolError::new("INTERNAL", e.message))?;
                    return Ok(fresh);
                }
                Standing::Denied | Standing::NotNow => {
                    return Err(ToolError::new(
                        "AGENT_NOT_APPROVED",
                        format!(
                            "The user has not allowed {} to read from CORTEX.",
                            client.display_name
                        ),
                    )
                    .hint("The user can change this in CORTEX → Settings → AI agents."));
                }
                Standing::Pending { request, new } => {
                    if new {
                        let host = self.host.clone();
                        let r = request.clone();
                        let panel = tokio::task::spawn_blocking(move || {
                            approval::panel(&*host.db().reader()?, &r)
                        })
                        .await
                        .map_err(|_| ToolError::new("INTERNAL", "worker stopped"))??;
                        self.host.emit(
                            "agent.approval_requested",
                            json!({"request": request, "client": client.slug,
                            "display_name": client.display_name, "reason": panel["text"]}),
                        );
                        self.host.ask_person(&panel);
                    }
                    if tokio::time::Instant::now() >= deadline {
                        return Err(ToolError::new("APPROVAL_PENDING", "The user has not allowed CORTEX access yet. Ask them to click 'Allow' in the CORTEX menu bar, then call this tool again.")
                            .details(json!({"request": request})));
                    }
                    let step = (deadline - tokio::time::Instant::now()).min(Duration::from_secs(5));
                    let notified = self.approvals.notified();
                    tokio::select! {
                        () = notified => {},
                        () = tokio::time::sleep(step) => {
                            tick += 1;
                            Self::progress(sess, &sink, token, tick, "waiting for the user to allow access in CORTEX", self.now());
                        },
                        () = cancel.notified() => {
                            return Err(ToolError::new("APPROVAL_PENDING", "the call was cancelled while waiting for the user"));
                        }
                    }
                }
            }
        }
    }

    /// `tools/call`.
    pub async fn call_tool(
        self: &Arc<Self>,
        sess: &Arc<Session>,
        name: &str,
        args: &Value,
        token: Option<Value>,
        sink: Sink,
        cancel: &Arc<Notify>,
    ) -> Result<Value, RpcError> {
        let Some(spec) = registry::get(name) else {
            return Err(unknown_tool(name));
        };
        let client = match self
            .gated(
                sess,
                spec.name,
                spec.class,
                token.as_ref(),
                sink.clone(),
                cancel,
            )
            .await
        {
            Ok(c) => c,
            Err(e) => return Ok(tool_error(&e)),
        };
        self.dispatch(
            &client,
            "mcp",
            Some(sess),
            spec.name,
            spec.confirm,
            args,
            token,
            sink,
            cancel,
        )
        .await
    }

    /// A tool called through the service's own door (`POST /api/tools/{name}`, `cortex tool`):
    /// the same dispatcher as `tools/call` and the same answer (`content`, `structuredContent`,
    /// `isError`). The door has checked the lock; the caller is the person's own profile (the app
    /// or the CLI on the socket), so there is no approval to wait for, only the rate limit and the
    /// profile's approval as it stands.
    pub async fn call_direct(
        self: &Arc<Self>,
        client: &Client,
        surface: &'static str,
        name: &str,
        args: &Value,
    ) -> Result<Value, RpcError> {
        let Some(spec) = registry::get(name) else {
            return Err(unknown_tool(name));
        };
        if let Err(e) = self.limiter.check(&client.id, spec.name, self.now()) {
            return Ok(tool_error(&e));
        }
        if spec.class.needs_approval() && client.approval != "approved" {
            return Ok(tool_error(&ToolError::new(
                "AGENT_NOT_APPROVED",
                format!(
                    "{} is not allowed to read from CORTEX.",
                    client.display_name
                ),
            )));
        }
        let cancel = Arc::new(Notify::new());
        self.dispatch(
            client,
            surface,
            None,
            spec.name,
            spec.confirm,
            args,
            None,
            None,
            &cancel,
        )
        .await
    }

    /// A tool called through the service's own door by an AI agent or a script (spec 23 §2: a
    /// `cortex` command run by Claude Code, a launchd job): the same rights as that agent over MCP —
    /// the lock, the rate limit, and for content the approval, which waits for the person like
    /// `tools/call` does (07 §2.3; `agents.approval_wait_s`) and then answers `APPROVAL_PENDING`.
    pub async fn call_gated(
        self: &Arc<Self>,
        client: &Client,
        surface: &'static str,
        name: &str,
        args: &Value,
    ) -> Result<Value, RpcError> {
        let Some(spec) = registry::get(name) else {
            return Err(unknown_tool(name));
        };
        match self.approve_direct(client, spec.name, spec.class).await {
            Ok(fresh) => {
                // the catalog's locality, not the row's (23 §3 rule 4)
                let c = Client {
                    locality: client.locality.clone(),
                    ..fresh
                };
                let cancel = Arc::new(Notify::new());
                self.dispatch(
                    &c,
                    surface,
                    None,
                    spec.name,
                    spec.confirm,
                    args,
                    None,
                    None,
                    &cancel,
                )
                .await
            }
            Err(e) => Ok(tool_error(&e)),
        }
    }

    /// Lock, rate limit and approval for a caller without a session (see [`Self::call_gated`]).
    pub async fn approve_direct(
        &self,
        client: &Client,
        tool: &str,
        class: Class,
    ) -> Result<Client, ToolError> {
        if class != Class::Meta && self.host.locked() {
            let open =
                class == Class::Read && !self.host.strict() && self.host.agents_read_while_locked();
            if !open {
                return Err(ToolError::new("CORTEX_LOCKED", "cortex is locked")
                    .hint("Ask the user to sign in to CORTEX."));
            }
        }
        self.limiter.check(&client.id, tool, self.now())?;
        if !class.needs_approval() {
            return Ok(client.clone());
        }
        let deadline =
            tokio::time::Instant::now() + Duration::from_secs(self.host.approval_wait_s());
        loop {
            let host = self.host.clone();
            let c = client.clone();
            let t = tool.to_string();
            let standing = tokio::task::spawn_blocking(move || {
                let w = host.db().writer();
                let st = approval::standing(&w, &c, &t, host.now())?;
                let fresh = clients::get(&w, &c.id)?.ok_or_else(|| ToolError::not_found(&c.id))?;
                Ok::<_, ToolError>((st, fresh))
            })
            .await
            .map_err(|_| ToolError::new("INTERNAL", "worker stopped"))??;
            match standing {
                (Standing::Approved, fresh) => return Ok(fresh),
                (Standing::Denied | Standing::NotNow, _) => {
                    return Err(ToolError::new(
                        "AGENT_NOT_APPROVED",
                        format!(
                            "The user has not allowed {} to read from CORTEX.",
                            client.display_name
                        ),
                    )
                    .hint("The user can change this in CORTEX → Settings → AI agents."));
                }
                (Standing::Pending { request, new }, _) => {
                    if new {
                        let host = self.host.clone();
                        let r = request.clone();
                        let panel = tokio::task::spawn_blocking(move || {
                            approval::panel(&*host.db().reader()?, &r)
                        })
                        .await
                        .map_err(|_| ToolError::new("INTERNAL", "worker stopped"))??;
                        self.host.emit(
                            "agent.approval_requested",
                            json!({"request": request, "client": client.slug,
                            "display_name": client.display_name, "reason": panel["text"]}),
                        );
                        self.host.ask_person(&panel);
                    }
                    if tokio::time::Instant::now() >= deadline {
                        return Err(ToolError::new("APPROVAL_PENDING", "The user has not allowed CORTEX access yet. Ask them to click 'Allow' in the CORTEX menu bar, then try again.")
                            .details(json!({"request": request})));
                    }
                    let step = (deadline - tokio::time::Instant::now()).min(Duration::from_secs(5));
                    let notified = self.approvals.notified();
                    tokio::select! {
                        () = notified => {},
                        () = tokio::time::sleep(step) => {},
                    }
                }
            }
        }
    }

    /// The part every door shares: the wait for a confirmation, the handler (`tools::invoke`), the
    /// confirmation banner and elicitation, resource updates and the MCP result shape.
    #[allow(
        clippy::too_many_arguments,
        reason = "the call's parts, passed through"
    )]
    async fn dispatch(
        self: &Arc<Self>,
        client: &Client,
        surface: &'static str,
        sess: Option<&Arc<Session>>,
        name: &'static str,
        confirmable: bool,
        args: &Value,
        token: Option<Value>,
        sink: Sink,
        cancel: &Arc<Notify>,
    ) -> Result<Value, RpcError> {
        // wait_for_confirmation: hold the call until the person answered (≤ approval wait)
        if confirmable && args.get("wait_for_confirmation").and_then(Value::as_bool) == Some(true) {
            if let Some(t) = args.get("confirm_token").and_then(Value::as_str) {
                let deadline =
                    tokio::time::Instant::now() + Duration::from_secs(self.host.approval_wait_s());
                let mut tick = 0;
                loop {
                    let host = self.host.clone();
                    let tk = t.to_string();
                    let st = tokio::task::spawn_blocking(move || {
                        confirm::status(&*host.db().reader()?, &tk)
                    })
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten();
                    if st.as_deref() != Some("pending") || tokio::time::Instant::now() >= deadline {
                        break;
                    }
                    let step = (deadline - tokio::time::Instant::now()).min(Duration::from_secs(5));
                    let notified = self.confirms.notified();
                    tokio::select! {
                        () = notified => {},
                        () = tokio::time::sleep(step) => {
                            tick += 1;
                            if let Some(sess) = sess {
                                Self::progress(sess, &sink, token.as_ref(), tick, "waiting for the user to approve the run in CORTEX", self.now());
                            }
                        },
                        () = cancel.notified() => break,
                    }
                }
            }
        }
        let host = self.host.clone();
        let session = sess.map(|s| s.id.clone());
        let n = name;
        let a = args.clone();
        let c2 = client.clone();
        let r = tokio::task::spawn_blocking(move || {
            tools::invoke(&*host, &c2, surface, session, n, &a)
        })
        .await
        .map_err(|_| RpcError::new(-32603, "internal error"))?;
        match r {
            Ok(out) => {
                if out.structured.get("status").and_then(Value::as_str)
                    == Some("needs_confirmation")
                {
                    let tk = out
                        .structured
                        .get("confirm")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    self.host.emit("confirm.requested", json!({"confirm": tk, "tool": n, "estimate": out.structured["estimate"], "client": client.slug}));
                    if let Some(sess) = sess.filter(|s| s.elicitation) {
                        self.elicit(sess, &tk, out.structured["message"].as_str().unwrap_or(""));
                    }
                }
                if matches!(n, "correct" | "feedback") {
                    self.resource_changed("cortex://lessons");
                }
                Ok(tool_result(out, client))
            }
            Err(e)
                if e.code == "INVALID_ARGUMENT"
                    && e.details.get("path").is_some()
                    && e.message.starts_with("unknown tool") =>
            {
                Err(RpcError::new(-32602, e.message.clone()).data(json!({"code": e.code})))
            }
            Err(e) => Ok(tool_error(&e)),
        }
    }

    /// Ask the person in the agent itself (MCP elicitation, 07 §2.5): yes makes the token active.
    fn elicit(self: &Arc<Self>, sess: &Arc<Session>, token: &str, message: &str) {
        let n = sess.next_req.fetch_add(1, Ordering::Relaxed);
        let id = json!(format!("cortex-{n}"));
        let (tx, rx) = oneshot::channel();
        lock(&sess.pending).insert(id.to_string(), tx);
        sess.send(
            json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": {
                "message": message,
                "requestedSchema": {"type": "object", "properties": {"run": {"type": "boolean", "title": "Run it"}}, "required": ["run"]}
            }}),
            self.now(),
        );
        let me = self.clone();
        let tk = token.to_string();
        tokio::spawn(async move {
            let Ok(Ok(ans)) = tokio::time::timeout(Duration::from_secs(15 * 60), rx).await else {
                return;
            };
            let yes = ans.pointer("/result/action").and_then(Value::as_str) == Some("accept")
                && ans.pointer("/result/content/run").and_then(Value::as_bool) == Some(true);
            let host = me.host.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let w = host.db().writer();
                confirm::decide(&w, &tk, yes, host.now())
            })
            .await;
            me.confirms.notify_waiters();
        });
    }

    /// A resource changed: subscribed sessions get `notifications/resources/updated` (debounced 2 s).
    pub fn resource_changed(self: &Arc<Self>, uri: &str) {
        let sessions: Vec<Arc<Session>> = lock(&self.sessions)
            .values()
            .filter(|s| s.subscribed(uri))
            .cloned()
            .collect();
        for s in sessions {
            let key = (s.id.clone(), uri.to_string());
            if !lock(&self.pending_updates).insert(key.clone()) {
                continue;
            }
            let me = self.clone();
            let u = uri.to_string();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(2)).await;
                lock(&me.pending_updates).remove(&key);
                s.send(json!({"jsonrpc": "2.0", "method": "notifications/resources/updated", "params": {"uri": u}}), me.now());
            });
        }
    }

    /// Tell every session that the tool list changed (rights, switches).
    pub fn tools_changed(&self) {
        let now = self.now();
        for s in lock(&self.sessions).values() {
            s.send(
                json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}),
                now,
            );
        }
    }

    /// Ping HTTP sessions with an open stream (07 §2.11).
    pub fn ping_streams(&self) {
        let now = self.now();
        for s in lock(&self.sessions).values() {
            if s.transport == "http" && s.get_open.load(Ordering::Relaxed) {
                let n = s.next_req.fetch_add(1, Ordering::Relaxed);
                s.send(
                    json!({"jsonrpc": "2.0", "id": format!("ping-{n}"), "method": "ping"}),
                    now,
                );
            }
        }
    }

    /// The person answered an approval request (the shell after Touch ID, or the page for
    /// "Not now" / "Never"). Waiting calls continue.
    pub async fn decide_approval(
        &self,
        request: &str,
        decision: &str,
        spaces: Option<Vec<String>>,
        via: Option<String>,
    ) -> Result<Client, ToolError> {
        let host = self.host.clone();
        let r = request.to_string();
        let d = decision.to_string();
        let c = tokio::task::spawn_blocking(move || {
            let w = host.db().writer();
            approval::decide(&w, &r, &d, spaces.as_deref(), via.as_deref(), host.now())
        })
        .await
        .map_err(|_| ToolError::new("INTERNAL", "worker stopped"))??;
        self.approvals.notify_waiters();
        self.tools_changed();
        Ok(c)
    }

    /// The person answered a confirmation in the app (Run / Cancel).
    pub async fn decide_confirmation(&self, token: &str, yes: bool) -> Result<(), ToolError> {
        let host = self.host.clone();
        let t = token.to_string();
        tokio::task::spawn_blocking(move || {
            let w = host.db().writer();
            confirm::decide(&w, &t, yes, host.now())
        })
        .await
        .map_err(|_| ToolError::new("INTERNAL", "worker stopped"))??;
        self.confirms.notify_waiters();
        Ok(())
    }
}
