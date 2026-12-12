//! The built-in AI as a provider (spec 22 §4): [`BuiltinProvider`] sits next to [`super::ollama`]
//! behind the same [`Provider`] interface, so the mode rules of `local` hold unchanged — the space
//! cap, the send gate of 05 §2.5, the `free_local` budget.
//!
//! The model runs in the helper process `cortex-llm`, started by [`Helper`] on the first request of
//! a job and gone 60 s after the last one:
//! - the socket is one end of a Unix socket pair handed over as the helper's standard input — no
//!   path another process could connect to, no TCP port; standard output and error go nowhere;
//! - before loading, free memory must cover the model file + 1.5 GB, and the pressure must be below
//!   `warn` (spec 22 §5); otherwise the job waits ("Waiting for memory");
//! - a helper that dies is started again after 1 s, 5 s and 30 s; after that the step takes the
//!   No-AI way (spec 22 §4);
//! - JSON answers go through a grammar made from the step's schema (`cortex_llm::grammar`), so the
//!   model cannot write invalid JSON; memory steps run at temperature 0;
//! - tokens are counted with the model's own tokenizer ([`BuiltinTokens`]); Ask can stream.
//!
//! Nothing here logs a prompt or an answer: the events carry counts and codes only.

#[path = "../ffi/builtin_sys.rs"]
mod sys;

use super::pricing::Price;
use super::provider::{Caps, LlmRequest, LlmResponse, Provider, ProviderError, Stop, Usage};
use crate::ingest::chunk::Tokens;
use cortex_llm::proto::{self, Reply, Request, StopReason, Turn};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// Provider name in `ai_accounts.provider` and `provider_kind`.
pub const NAME: &str = "builtin";

/// The account of the built-in AI (spec 22 §8): `billing = free_local`, `provider_kind = builtin`.
/// Made when a model is installed; the call wrapper sends only to providers that have one.
pub fn ensure_account(conn: &rusqlite::Connection, now_ms: i64) -> crate::Result<String> {
    if let Some(a) = super::budget::Account::for_provider(conn, NAME)? {
        return Ok(a.id);
    }
    let a = super::budget::Account::create(
        conn,
        NAME,
        super::budget::Billing::FreeLocal,
        None,
        now_ms,
    )?;
    conn.execute(
        "UPDATE ai_accounts SET provider_kind = 'builtin' WHERE id = ?1",
        [&a.id],
    )?;
    Ok(a.id)
}

/// How the helper is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperSpec {
    /// The `cortex-llm` binary (next to the service's own binary).
    pub program: PathBuf,
    /// The model file.
    pub model: PathBuf,
    /// Its size (for the memory check).
    pub model_bytes: u64,
    /// Catalogue name.
    pub model_name: String,
    /// Context length.
    pub n_ctx: u32,
    /// llama.cpp chat template.
    pub template: String,
    /// After the assistant start.
    pub assistant_prefix: String,
    /// Context cache as `q8_0`.
    pub kv_q8: bool,
    /// Prompt tokens per decode step.
    pub batch: u32,
    /// The helper's own idle limit.
    pub idle_s: u64,
    /// More arguments (tests: `--test-engine`).
    pub extra_args: Vec<String>,
    /// Environment for the helper (tests only; it inherits nothing else of interest).
    pub env: Vec<(String, String)>,
}

impl HelperSpec {
    /// The spec for a catalogue entry installed in `dir`, run by `program`.
    #[must_use]
    pub fn for_entry(program: PathBuf, dir: &std::path::Path, e: &crate::models::Entry) -> Self {
        Self {
            program,
            model: crate::models::path_of(dir, e),
            model_bytes: e.size_bytes,
            model_name: e.name.clone(),
            n_ctx: e.context,
            template: e.chat_template.clone(),
            assistant_prefix: e.assistant_prefix.clone(),
            kv_q8: e.kv_q8,
            batch: e.batch,
            idle_s: proto::IDLE_EXIT_S,
            extra_args: Vec::new(),
            env: Vec::new(),
        }
    }
}

/// Memory as the loader sees it.
pub trait Memory: Send + Sync {
    /// Free + purgeable bytes.
    fn free(&self) -> Option<u64>;
    /// Pressure at `warn` or higher.
    fn under_pressure(&self) -> bool;
}

/// The real machine.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemMemory;

impl Memory for SystemMemory {
    fn free(&self) -> Option<u64> {
        crate::models::free_memory()
    }
    fn under_pressure(&self) -> bool {
        pressure_level() >= 2
    }
}

fn pressure_level() -> i32 {
    sys::pressure_level()
}

/// Why the model could not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    /// Not enough free memory, or pressure: the job waits and tries again in 2 min (spec 22 §5).
    #[error("Waiting for memory ({free} free, {need} needed)")]
    WaitingForMemory {
        /// Bytes free + purgeable.
        free: u64,
        /// Model + 1.5 GB.
        need: u64,
    },
    /// The helper did not come up.
    #[error("the built-in AI did not start ({0})")]
    Failed(String),
}

/// How long a job waits for memory before it tries again (spec 22 §5).
pub const MEMORY_RETRY_MS: i64 = 120_000;

/// What the helper reported when it was ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct Loaded {
    /// Context.
    pub n_ctx: u32,
    /// Bytes of the weights.
    pub model_bytes: u64,
    /// Load time.
    pub load_ms: u64,
}

/// What the service writes requests to: one end of a socket pair on the Mac, the helper's
/// standard input on Windows (D-104).
#[cfg(unix)]
type ToHelper = std::os::unix::net::UnixStream;
#[cfg(windows)]
type ToHelper = std::process::ChildStdin;
/// What the service reads replies from: the same socket, or the helper's standard output.
#[cfg(unix)]
type FromHelper = std::os::unix::net::UnixStream;
#[cfg(windows)]
type FromHelper = std::process::ChildStdout;

struct Running {
    child: Child,
    writer: ToHelper,
    reader: BufReader<FromHelper>,
    next_id: u64,
    loaded: Loaded,
}

impl Running {
    fn kill(mut self) {
        let _ = self
            .writer
            .write_all(proto::line(&Request::Shutdown).as_bytes());
        #[cfg(unix)]
        let _ = self.writer.shutdown(std::net::Shutdown::Both);
        // a short grace, then the hard way
        for _ in 0..20 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Inner {
    run: Option<Running>,
    last_used: Option<Instant>,
    starts: u64,
    waiting_memory: bool,
    last_error: Option<String>,
}

/// The helper process: started on demand, one request at a time, stopped when idle, at memory
/// pressure, when the app quits or the record locks in strict mode.
pub struct Helper {
    spec: HelperSpec,
    mem: Arc<dyn Memory>,
    inner: Mutex<Inner>,
    /// The running helper's pid (0: none), readable while a request holds `inner`.
    pid_now: AtomicU32,
    /// The person pressed Cancel on the running request: it ends and is not started again.
    cancelled: AtomicBool,
}

impl std::fmt::Debug for Helper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Helper")
            .field("model", &self.spec.model_name)
            .field("running", &self.pid())
            .finish_non_exhaustive()
    }
}

/// What the status line and Settings show of the helper.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HelperState {
    /// Process id while it runs.
    pub pid: Option<u32>,
    /// Starts since the service started.
    pub starts: u64,
    /// A job waits for memory.
    pub waiting_memory: bool,
    /// The last failure, as a code.
    pub last_error: Option<String>,
}

impl Helper {
    /// A helper for `spec` (nothing starts yet).
    #[must_use]
    pub fn new(spec: HelperSpec, mem: Arc<dyn Memory>) -> Self {
        Self {
            spec,
            mem,
            inner: Mutex::new(Inner::default()),
            pid_now: AtomicU32::new(0),
            cancelled: AtomicBool::new(false),
        }
    }

    /// Cancel the request that runs now (the person's Cancel, critic 8A G15): the helper is ended and
    /// the request fails as `cancelled` instead of being sent again after a restart.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.stop("cancelled");
    }

    fn take_cancelled(&self) -> bool {
        self.cancelled.swap(false, Ordering::SeqCst)
    }

    /// The spec.
    #[must_use]
    pub fn spec(&self) -> &HelperSpec {
        &self.spec
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Process id while the helper runs.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        let mut g = match self.inner.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            // a request is running right now
            Err(TryLockError::WouldBlock) => {
                let p = self.pid_now.load(Ordering::SeqCst);
                return (p != 0).then_some(p);
            }
        };
        let r = g.run.as_mut()?;
        let gone = matches!(r.child.try_wait(), Ok(Some(_)) | Err(_));
        if gone {
            g.run = None;
            self.pid_now.store(0, Ordering::SeqCst);
            return None;
        }
        g.run.as_ref().map(|r| r.child.id())
    }

    /// State for the UI (never waits for a running request).
    #[must_use]
    pub fn state(&self) -> HelperState {
        let pid = self.pid();
        let (starts, waiting_memory, last_error) = if let Ok(g) = self.inner.try_lock() {
            (g.starts, g.waiting_memory, g.last_error.clone())
        } else {
            (0, false, None)
        };
        HelperState {
            pid,
            starts,
            waiting_memory,
            last_error,
        }
    }

    /// Stop the helper now (pressure, app quit, strict lock, model removed) — also in the middle of
    /// a request: then the process is ended by its pid and the request fails.
    pub fn stop(&self, why: &str) {
        if let Ok(mut g) = self.inner.try_lock() {
            if let Some(r) = g.run.take() {
                tracing::info!(event = "builtin.stop", why);
                r.kill();
            }
            self.pid_now.store(0, Ordering::SeqCst);
        } else {
            let pid = self.pid_now.swap(0, Ordering::SeqCst);
            if pid != 0 {
                tracing::info!(event = "builtin.stop", why, busy = true);
                terminate(pid);
            }
        }
    }

    /// Stop it when it was idle for `idle` (the service's side of the 60-s rule).
    pub fn reap_idle(&self, idle: Duration) -> bool {
        let idle_long = {
            let g = self.lock();
            g.run.is_some() && g.last_used.is_some_and(|t| t.elapsed() >= idle)
        };
        if idle_long {
            self.stop("idle");
        }
        idle_long
    }

    /// May the model load now? (spec 22 §5: free + purgeable ≥ model + 1.5 GB, pressure below warn)
    pub fn memory_ok(&self) -> Result<(), StartError> {
        let need = self.spec.model_bytes + crate::models::MEMORY_MARGIN;
        let free = self.mem.free().unwrap_or(0);
        if self.mem.under_pressure() || free < need {
            return Err(StartError::WaitingForMemory { free, need });
        }
        Ok(())
    }

    /// Start the helper if it does not run.
    pub fn ensure(&self) -> Result<Loaded, StartError> {
        let mut g = self.lock();
        if let Some(r) = g.run.as_mut() {
            if matches!(r.child.try_wait(), Ok(None)) {
                return Ok(r.loaded);
            }
            g.run = None;
        }
        if let Err(e) = self.memory_ok() {
            g.waiting_memory = true;
            return Err(e);
        }
        g.waiting_memory = false;
        let run = self.spawn()?;
        let loaded = run.loaded;
        self.pid_now.store(run.child.id(), Ordering::SeqCst);
        g.run = Some(run);
        g.starts += 1;
        g.last_used = Some(Instant::now());
        tracing::info!(event = "builtin.start", model = %self.spec.model_name, load_ms = loaded.load_ms);
        Ok(loaded)
    }

    fn spawn(&self) -> Result<Running, StartError> {
        #[cfg(unix)]
        let (ours, theirs) = std::os::unix::net::UnixStream::pair()
            .map_err(|e| StartError::Failed(e.kind().to_string()))?;
        let s = &self.spec;
        let mut cmd = Command::new(&s.program);
        cmd.arg("--model")
            .arg(&s.model)
            .arg("--ctx")
            .arg(s.n_ctx.to_string())
            .arg("--template")
            .arg(&s.template)
            .arg("--assistant-prefix")
            .arg(&s.assistant_prefix)
            .arg("--batch")
            .arg(s.batch.to_string())
            .arg("--idle-secs")
            .arg(s.idle_s.to_string());
        if s.kv_q8 {
            cmd.arg("--kv-q8");
        }
        cmd.args(&s.extra_args).env_clear();
        #[cfg(unix)]
        cmd.env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs)))
            .stdout(Stdio::null());
        #[cfg(windows)]
        {
            // the system folder only; the DLLs of Windows need SystemRoot
            if let Some(root) = std::env::var_os("SystemRoot") {
                cmd.env("PATH", std::path::Path::new(&root).join("System32"))
                    .env("SystemRoot", root);
            }
            cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
        }
        cmd.envs(s.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stderr(Stdio::null());
        #[allow(
            unused_mut,
            reason = "the Windows build takes the pipes out of the child"
        )]
        let mut child = cmd
            .spawn()
            .map_err(|e| StartError::Failed(e.kind().to_string()))?;
        #[cfg(unix)]
        let (writer, reader) = {
            let reader = ours
                .try_clone()
                .map_err(|e| StartError::Failed(e.kind().to_string()))?;
            let _ = reader.set_read_timeout(Some(Duration::from_secs(300)));
            (ours, reader)
        };
        #[cfg(windows)]
        let (writer, reader) = match (child.stdin.take(), child.stdout.take()) {
            (Some(w), Some(r)) => (w, r),
            _ => {
                let _ = child.kill();
                return Err(StartError::Failed("no_pipes".into()));
            }
        };
        let mut run = Running {
            child,
            writer,
            reader: BufReader::new(reader),
            next_id: 1,
            loaded: Loaded::default(),
        };
        match read_reply(&mut run.reader) {
            Ok(Reply::Ready {
                n_ctx,
                model_bytes,
                load_ms,
                ..
            }) => {
                run.loaded = Loaded {
                    n_ctx,
                    model_bytes,
                    load_ms,
                };
                Ok(run)
            }
            Ok(Reply::Error { code, .. }) => {
                run.kill();
                Err(StartError::Failed(code))
            }
            Ok(_) => {
                run.kill();
                Err(StartError::Failed("unexpected first line".into()))
            }
            Err(e) => {
                run.kill();
                Err(StartError::Failed(e))
            }
        }
    }

    /// Send one request and read until its final line; deltas go to `on_delta`. A broken helper is
    /// dropped (the caller decides about a restart).
    fn exchange(
        &self,
        make: impl FnOnce(u64) -> Request,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<Reply, String> {
        let mut g = self.lock();
        let Some(run) = g.run.as_mut() else {
            return Err("not_running".into());
        };
        let id = run.next_id;
        run.next_id += 1;
        let req = make(id);
        let result = (|| {
            run.writer
                .write_all(proto::line(&req).as_bytes())
                .map_err(|e| e.kind().to_string())?;
            loop {
                match read_reply(&mut run.reader)? {
                    Reply::Delta { id: rid, delta } if rid == id => on_delta(&delta),
                    r @ (Reply::Done { .. }
                    | Reply::Counted { .. }
                    | Reply::Probe { .. }
                    | Reply::Error { .. }) => return Ok(r),
                    _ => {}
                }
            }
        })();
        g.last_used = Some(Instant::now());
        if result.is_err() {
            if let Some(r) = g.run.take() {
                r.kill();
            }
            self.pid_now.store(0, Ordering::SeqCst);
        }
        result
    }

    /// Tokens of `text` with the model's tokenizer (starts the helper if needed).
    pub fn count(&self, text: &str) -> Result<u64, String> {
        self.ensure().map_err(|e| e.to_string())?;
        match self.exchange(
            |id| Request::Count {
                id,
                text: text.to_string(),
            },
            &mut |_| {},
        )? {
            Reply::Counted { tokens, .. } => Ok(tokens),
            Reply::Error { code, .. } => Err(code),
            _ => Err("unexpected".into()),
        }
    }

    /// Debug helpers: ask the helper to try a TCP connection (spec 22 test 3).
    pub fn probe_network(&self, port: u16) -> Result<(bool, i32), String> {
        self.ensure().map_err(|e| e.to_string())?;
        match self.exchange(|id| Request::ProbeNetwork { id, port }, &mut |_| {})? {
            Reply::Probe { blocked, errno, .. } => Ok((blocked, errno)),
            Reply::Error { code, .. } => Err(code),
            _ => Err("unexpected".into()),
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.stop("dropped");
    }
}

/// End a helper by pid (only while a request holds the lock).
fn terminate(pid: u32) {
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    sys::kill(pid);
}

fn read_reply(r: &mut impl BufRead) -> Result<Reply, String> {
    let mut line = String::new();
    loop {
        match r.read_line(&mut line) {
            Ok(0) => return Err("helper_gone".into()),
            Ok(_) => break,
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted) => {}
            Err(e) => return Err(e.kind().to_string()),
        }
    }
    serde_json::from_str(line.trim()).map_err(|_| "unreadable_reply".to_string())
}

/// The provider.
pub struct BuiltinProvider {
    helper: Arc<Helper>,
    /// Waits before restarting a helper that died (spec 22 §4: 1 s, 5 s, 30 s).
    restart_waits: Vec<Duration>,
    /// A pause before each request while the window is not fluid (spec 22 §5: "sonst wird die KI
    /// gedrosselt (Pause zwischen Requests)"); 0 when it is.
    pause_ms: Arc<AtomicU64>,
}

impl std::fmt::Debug for BuiltinProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuiltinProvider")
            .field("helper", &self.helper)
            .finish_non_exhaustive()
    }
}

impl BuiltinProvider {
    /// A provider over a helper.
    #[must_use]
    pub fn new(helper: Arc<Helper>) -> Self {
        Self {
            helper,
            restart_waits: vec![
                Duration::from_secs(1),
                Duration::from_secs(5),
                Duration::from_secs(30),
            ],
            pause_ms: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Share the pause with whoever measures the window (the service).
    #[must_use]
    pub fn with_pause(mut self, pause_ms: Arc<AtomicU64>) -> Self {
        self.pause_ms = pause_ms;
        self
    }

    /// Other restart waits (tests).
    #[must_use]
    pub fn with_restart_waits(mut self, w: Vec<Duration>) -> Self {
        self.restart_waits = w;
        self
    }

    /// The helper.
    #[must_use]
    pub fn helper(&self) -> &Arc<Helper> {
        &self.helper
    }

    /// Tokens of `text` with the model's own tokenizer.
    pub fn count_tokens(&self, text: &str) -> Result<u64, ProviderError> {
        self.helper.count(text).map_err(ProviderError::Network)
    }

    /// A completion whose text arrives piece by piece (Ask, 05 §19).
    pub fn complete_streaming(
        &self,
        req: &LlmRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, ProviderError> {
        self.run(req, true, on_delta)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one loop: start, ask, and the restart ladder of spec 22 §4"
    )]
    fn run(
        &self,
        req: &LlmRequest,
        stream: bool,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, ProviderError> {
        let grammar = match &req.schema {
            Some(s) => Some(cortex_llm::grammar::from_schema(&capped(s)).map_err(|e| {
                ProviderError::Http {
                    status: 400,
                    kind: format!("schema_not_expressible: {e}"),
                }
            })?),
            None => None,
        };
        let messages: Vec<Turn> = req
            .messages
            .iter()
            .map(|m| Turn {
                role: m.role.as_str().to_string(),
                content: m.content.clone(),
            })
            .collect();
        let pause = self.pause_ms.load(Ordering::Relaxed);
        if pause > 0 {
            std::thread::sleep(Duration::from_millis(pause.min(10_000)));
        }
        let mut attempt = 0usize;
        // a Cancel pressed before this request belongs to an earlier one
        self.helper.cancelled.store(false, Ordering::SeqCst);
        let cancelled = || ProviderError::Http {
            status: 499,
            kind: "cancelled".into(),
        };
        loop {
            if self.helper.take_cancelled() {
                return Err(cancelled());
            }
            match self.helper.ensure() {
                Ok(_) => {}
                Err(StartError::WaitingForMemory { .. }) => {
                    #[allow(clippy::cast_sign_loss, reason = "a positive constant")]
                    let wait = (MEMORY_RETRY_MS / 1000) as u64;
                    return Err(ProviderError::Busy {
                        status: 507,
                        retry_after_s: Some(wait),
                    });
                }
                Err(StartError::Failed(code)) => {
                    if let Some(w) = self.restart_waits.get(attempt) {
                        attempt += 1;
                        std::thread::sleep(*w);
                        continue;
                    }
                    self.helper.lock().last_error = Some(code.clone());
                    return Err(ProviderError::Http {
                        status: 500,
                        kind: format!("builtin_not_started: {code}"),
                    });
                }
            }
            let reply = self.helper.exchange(
                |id| Request::Complete {
                    id,
                    system: req.system.clone(),
                    messages: messages.clone(),
                    max_tokens: req.max_tokens,
                    temperature: req.temperature,
                    grammar: grammar.clone(),
                    stream,
                },
                on_delta,
            );
            match reply {
                Ok(Reply::Done {
                    text,
                    tokens_in,
                    tokens_out,
                    stop,
                    ..
                }) => {
                    return Ok(LlmResponse {
                        text,
                        usage: Usage {
                            tokens_in,
                            tokens_out,
                            ..Usage::default()
                        },
                        model: self.helper.spec.model_name.clone(),
                        stop: match stop {
                            StopReason::End => Stop::End,
                            StopReason::MaxTokens => Stop::MaxTokens,
                        },
                    })
                }
                Ok(Reply::Error { code, .. }) => {
                    let status = if code == "too_large" { 413 } else { 500 };
                    return Err(ProviderError::Http { status, kind: code });
                }
                Ok(_) => {
                    return Err(ProviderError::Malformed("unexpected reply".into()));
                }
                Err(code) => {
                    // ended by the person's Cancel: no restart, no second try
                    if self.helper.take_cancelled() {
                        return Err(cancelled());
                    }
                    // the helper died or the socket broke: start again after a wait
                    tracing::warn!(event = "builtin.crash", code = %code, attempt);
                    if let Some(w) = self.restart_waits.get(attempt) {
                        attempt += 1;
                        std::thread::sleep(*w);
                        continue;
                    }
                    self.helper.lock().last_error = Some(code.clone());
                    return Err(ProviderError::Http {
                        status: 500,
                        kind: format!("builtin_stopped: {code}"),
                    });
                }
            }
        }
    }
}

impl Provider for BuiltinProvider {
    fn name(&self) -> &'static str {
        NAME
    }
    fn model(&self) -> &str {
        &self.helper.spec.model_name
    }
    fn is_remote(&self) -> bool {
        false
    }
    fn host(&self) -> String {
        // the egress log's destination: the helper on this Mac
        "cortex-llm".into()
    }
    fn price(&self) -> Option<Price> {
        Some(Price::FREE)
    }
    fn caps(&self) -> Caps {
        Caps {
            json_schema: true,
            batch: false,
            prompt_cache: false,
        }
    }
    fn complete(&self, req: &LlmRequest) -> Result<LlmResponse, ProviderError> {
        self.run(req, false, &mut |_| {})
    }
}

/// Token counts with the model's own tokenizer (spec 22 §4), for the call wrapper's limits. If the
/// helper cannot answer, a cautious estimate (one token per three bytes) stands in.
pub struct BuiltinTokens<'a>(pub &'a BuiltinProvider);

impl Tokens for BuiltinTokens<'_> {
    fn count(&self, text: &str) -> usize {
        match self.0.count_tokens(text) {
            Ok(n) => usize::try_from(n).unwrap_or(usize::MAX),
            Err(_) => text.len().div_ceil(3),
        }
    }
}

/// Longest list the built-in model may write where the step's schema sets no `maxItems` (D-075).
/// A small model can run away in an open list until the token limit (the notes of the 4B's full
/// run did, to line 529); the grammar then ends it here. Only the grammar is tightened: the answer
/// is still checked against the step's own schema, which stays the spec's text.
pub const LIST_CAP: u64 = 24;

/// The step's schema with [`LIST_CAP`] on every array that has no `maxItems`.
#[must_use]
pub fn capped(schema: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match schema {
        Value::Object(m) => {
            let mut out: serde_json::Map<String, Value> =
                m.iter().map(|(k, v)| (k.clone(), capped(v))).collect();
            let is_array = match m.get("type") {
                Some(Value::String(t)) => t == "array",
                Some(Value::Array(ts)) => ts.iter().any(|t| t == "array"),
                _ => m.contains_key("items"),
            };
            if is_array && !m.contains_key("maxItems") {
                out.insert("maxItems".into(), Value::from(LIST_CAP));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(capped).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod cap_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn open_lists_get_the_cap_and_set_ones_keep_theirs() {
        let s = json!({"type":"object","properties":{
            "open":{"type":"array","items":{"type":"object","properties":{
                "inner":{"type":"array","items":{"type":"string"}}}}},
            "set":{"type":"array","maxItems":3,"items":{"type":"string"}},
            "word":{"type":"string"}}});
        let c = capped(&s);
        assert_eq!(c["properties"]["open"]["maxItems"], LIST_CAP);
        assert_eq!(
            c["properties"]["open"]["items"]["properties"]["inner"]["maxItems"],
            LIST_CAP
        );
        assert_eq!(c["properties"]["set"]["maxItems"], 3);
        assert!(c["properties"]["word"].get("maxItems").is_none());
    }

    #[test]
    fn the_notes_grammar_ends_every_list() {
        let g = cortex_llm::grammar::from_schema(&capped(&crate::notes::model::schema())).unwrap();
        // no open repetition is left in the rules made for the schema's own lists
        let own: Vec<&str> = g
            .lines()
            .filter(|l| {
                !l.starts_with("array ::=")
                    && !l.starts_with("object ::=")
                    && !l.starts_with("string ::=")
            })
            .collect();
        assert!(own.iter().all(|l| !l.contains(" )* ")), "{g}");
    }
}
