//! The built-in AI in the service (spec 22): its state, the model download, removing a model, and
//! the helper process the memory jobs use.
//!
//! Routes (the person's only — none is open to agents or scripts, `api::open_to_agents`):
//! * `GET /api/builtin` — what this Mac is offered (Intel: nothing, with the sentence of §1), the
//!   catalogue entries it may choose with their measured values and licences, what is installed,
//!   the chosen model, the quality line per task (§6), the helper (running, waiting for memory), the
//!   download in progress, and the "Model download" line of "What can leave this Mac".
//! * `POST /api/builtin/download {model}` — the one way out of this feature: a guarded route
//!   (`confirm.rs`): only the signed app with a Touch-ID proof for exactly this model. It queues the
//!   job `model_download`, which also resumes a paused download.
//! * `POST /api/builtin/download/pause` — pause (turning a way out off needs nothing).
//! * `DELETE /api/builtin/models/{name}` — remove a model (the page asks first); the helper stops,
//!   the space is freed, and without a model the memory steps take the No-AI way.
//!
//! The helper (`cortex-llm`) is started only by a job that needs it ([`Builtin::provider`]) and is
//! stopped 60 s after its last request, at memory pressure `warn` or higher, at a strict lock and
//! when the service ends.

#[path = "ffi/load_sys.rs"]
mod load_sys;

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path as AxPath, State as AxState};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use cortex_core::llm::builtin::{BuiltinProvider, Helper, HelperSpec, Memory, SystemMemory};
use cortex_core::models::{self, Entry, TaskQuality};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type St = AxState<Arc<State>>;

/// Below this frame rate the window is not fluid (spec 22 §5: 60 fps in the brain at rest).
pub const FPS_LOW: f64 = 55.0;
/// From this frame rate on the throttle eases.
pub const FPS_OK: f64 = 58.0;
/// The first pause between requests.
pub const PAUSE_MIN_MS: u64 = 250;
/// The longest pause between requests.
pub const PAUSE_MAX_MS: u64 = 4_000;

/// Job type of the download.
pub const DOWNLOAD_JOB: &str = "model_download";

/// Seconds without a request after which the service stops the helper (spec 22 §4).
pub const IDLE: Duration = Duration::from_secs(60);

/// A helper program with its extra arguments and environment (tests).
type Program = (PathBuf, Vec<String>, Vec<(String, String)>);

/// What the service keeps of the built-in AI.
#[derive(Default)]
pub struct Builtin {
    running: Mutex<Option<(String, Arc<BuiltinProvider>)>>,
    /// The helper binary chosen for tests (else the one next to the service binary).
    program: Mutex<Option<Program>>,
    /// The memory the loader sees (tests: a stand-in; else this Mac's).
    memory: Mutex<Option<Arc<dyn Memory>>>,
    /// The pause between requests while the window is not fluid (spec 22 §5, test 10).
    pause_ms: Arc<std::sync::atomic::AtomicU64>,
    /// The person's model calls running now, for the progress line (critic 8A G15).
    runs: Mutex<Vec<RunInfo>>,
    next_run: std::sync::atomic::AtomicU64,
    /// Unsigned build (D-109): the SHA-256 of the helper file pinned with the app at the person's
    /// trust step.
    helper_pin: Mutex<Option<String>>,
}

/// One running model call the person started (Ask, a notebook's output, Research, the launcher's `?`):
/// what the progress line shows — its stage, since when — and whether Cancel was pressed.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RunInfo {
    /// Number of the run in this service.
    pub id: u64,
    /// The stage in plain words.
    pub stage: String,
    /// When it started (ms since the epoch, the service's clock).
    pub started_at: i64,
    /// Cancel was pressed.
    pub cancelled: bool,
}

/// The run's entry in [`Builtin`]; ends the run (event and list) when dropped.
struct RunGuard<'a> {
    s: &'a State,
    id: u64,
}

impl RunGuard<'_> {
    fn stage(&self, stage: &str) {
        let info = {
            let mut runs = self.s.builtin().runs_lock();
            let Some(r) = runs.iter_mut().find(|r| r.id == self.id) else {
                return;
            };
            stage.clone_into(&mut r.stage);
            r.clone()
        };
        self.s
            .emit("model.run", json!({"run": info, "state": "running"}));
    }
    fn cancelled(&self) -> bool {
        self.s
            .builtin()
            .runs_lock()
            .iter()
            .any(|r| r.id == self.id && r.cancelled)
    }
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        let gone = {
            let mut runs = self.s.builtin().runs_lock();
            let i = runs.iter().position(|r| r.id == self.id);
            i.map(|i| runs.remove(i))
        };
        if let Some(r) = gone {
            let state = if r.cancelled { "cancelled" } else { "done" };
            self.s.emit("model.run", json!({"run": r, "state": state}));
        }
    }
}

/// The built-in provider with the run's stage line: "The model is writing" while a request runs.
struct Staged<'a> {
    inner: &'a BuiltinProvider,
    run: &'a RunGuard<'a>,
}

impl cortex_core::llm::provider::Provider for Staged<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn model(&self) -> &str {
        self.inner.model()
    }
    fn is_remote(&self) -> bool {
        self.inner.is_remote()
    }
    fn host(&self) -> String {
        self.inner.host()
    }
    fn price(&self) -> Option<cortex_core::llm::pricing::Price> {
        self.inner.price()
    }
    fn caps(&self) -> cortex_core::llm::provider::Caps {
        self.inner.caps()
    }
    fn complete(
        &self,
        req: &cortex_core::llm::provider::LlmRequest,
    ) -> Result<cortex_core::llm::provider::LlmResponse, cortex_core::llm::provider::ProviderError>
    {
        self.run.stage("The built-in model is writing");
        let r = self.inner.complete(req);
        self.run.stage("Checking the answer against your record");
        r
    }
}

impl std::fmt::Debug for Builtin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Builtin").finish_non_exhaustive()
    }
}

impl Builtin {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(String, Arc<BuiltinProvider>)>> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Use another helper program (tests: a debug `cortex-llm --test-engine`).
    #[cfg(all(test, target_os = "macos"))]
    pub fn set_program(&self, program: PathBuf, args: Vec<String>, env: Vec<(String, String)>) {
        *self
            .program
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((program, args, env));
    }

    /// Another view of the memory (tests).
    #[cfg(all(test, target_os = "macos"))]
    pub fn set_memory(&self, m: Arc<dyn Memory>) {
        *self
            .memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(m);
        self.drop_provider();
    }

    fn memory(&self) -> Arc<dyn Memory> {
        if let Some(m) = self
            .memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            return m;
        }
        #[cfg(all(feature = "test-unlock", debug_assertions))]
        if std::env::var_os("CORTEX_TEST_CALM").is_some() {
            return Arc::new(TestMargin);
        }
        Arc::new(SystemMemory)
    }

    fn program(&self) -> Program {
        if let Some(p) = self
            .program
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            return p;
        }
        // development builds may name another helper (`scripts/ramcheck.mjs`, scenario
        // `builtin_job`: the release helper with llama.cpp next to a debug service)
        if cfg!(debug_assertions) {
            if let Some(p) = std::env::var_os("CORTEX_LLM_HELPER") {
                #[allow(unused_mut, reason = "only the test build adds an argument")]
                let mut args = Vec::new();
                // test builds only (D-081): on the shared development Mac the pressure level flips
                // to `warn` whenever other agents compile, so the shots' helper does not end itself
                // there (the measuring runs' switch); the memory margin still holds
                #[cfg(all(feature = "test-unlock", debug_assertions))]
                if std::env::var_os("CORTEX_TEST_CALM").is_some() {
                    args.push("--no-pressure-exit".to_string());
                }
                return (PathBuf::from(p), args, Vec::new());
            }
        }
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe.parent().map(PathBuf::from).unwrap_or_default();
        (dir.join("cortex-llm"), Vec::new(), Vec::new())
    }

    /// The provider for one installed model of the catalogue, whatever the engine (the benchmark).
    pub fn provider_for(
        &self,
        e: &'static Entry,
        dir: &std::path::Path,
    ) -> Option<Arc<BuiltinProvider>> {
        let (program, args, env) = self.program();
        let pin = self
            .helper_pin
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if !models::is_installed(dir, e)
            || !trusted_helper(&program, pin.as_deref())
            || !models::allowed(e, mem_bytes())
        {
            return None;
        }
        let mut g = self.lock();
        if let Some((name, p)) = g.as_ref() {
            if *name == e.name {
                return Some(p.clone());
            }
        }
        if let Some((_, old)) = g.take() {
            old.helper().stop("model changed");
        }
        let mut spec = HelperSpec::for_entry(program, dir, e);
        spec.extra_args = args;
        spec.env = env;
        let p = Arc::new(
            BuiltinProvider::new(Arc::new(Helper::new(spec, self.memory())))
                .with_pause(self.pause_ms.clone()),
        );
        *g = Some((e.name.clone(), p.clone()));
        Some(p)
    }

    /// The provider for memory jobs, when the built-in AI is the engine and its model is here:
    /// `memory.mode = local`, `memory.local_engine = builtin`, Apple silicon, the chosen model
    /// installed and allowed for this Mac's memory, the helper binary present and trusted.
    pub fn provider(
        &self,
        conn: &rusqlite::Connection,
        dir: &std::path::Path,
    ) -> Option<Arc<BuiltinProvider>> {
        let chosen = chosen(conn).ok()??;
        self.provider_for(chosen, dir)
    }

    /// The window's frame rate while the built-in AI works (spec 22 §5, test 10): below 55 fps the
    /// pause between requests doubles (from 250 ms, at most 4 s); from 58 fps it halves until it is
    /// gone. Returns the pause now.
    pub fn frames(&self, fps: f64) -> u64 {
        use std::sync::atomic::Ordering;
        let now = self.pause_ms.load(Ordering::Relaxed);
        let next = if fps < FPS_LOW {
            (now * 2).clamp(PAUSE_MIN_MS, PAUSE_MAX_MS)
        } else if fps >= FPS_OK {
            let half = now / 2;
            if half < PAUSE_MIN_MS {
                0
            } else {
                half
            }
        } else {
            now
        };
        self.pause_ms.store(next, Ordering::Relaxed);
        next
    }

    fn runs_lock(&self) -> std::sync::MutexGuard<'_, Vec<RunInfo>> {
        self.runs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The person's model calls running now (`GET /api/builtin/runs`).
    pub fn runs(&self) -> Vec<RunInfo> {
        self.runs_lock().clone()
    }

    fn start_run<'a>(&self, s: &'a State) -> RunGuard<'a> {
        let id = self
            .next_run
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        let info = RunInfo {
            id,
            stage: "Starting the built-in model".into(),
            started_at: s.now(),
            cancelled: false,
        };
        self.runs_lock().push(info.clone());
        s.emit("model.run", json!({"run": info, "state": "running"}));
        RunGuard { s, id }
    }

    /// Cancel a running call: its request ends, nothing of it is saved. False when no such run.
    pub fn cancel_run(&self, id: u64) -> bool {
        let found = {
            let mut runs = self.runs_lock();
            match runs.iter_mut().find(|r| r.id == id) {
                Some(r) => {
                    r.cancelled = true;
                    r.stage = "Cancelling".into();
                    true
                }
                None => false,
            }
        };
        if found {
            if let Some((_, p)) = self.lock().as_ref() {
                p.helper().cancel();
            }
        }
        found
    }

    /// The pause between requests now.
    pub fn pause_ms(&self) -> u64 {
        self.pause_ms.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The running helper's state, if a provider exists.
    pub fn helper_state(&self) -> Option<cortex_core::llm::builtin::HelperState> {
        self.lock().as_ref().map(|(_, p)| p.helper().state())
    }

    /// Stop the helper now.
    pub fn stop(&self, why: &str) {
        if let Some((_, p)) = self.lock().as_ref() {
            p.helper().stop(why);
        }
    }

    /// The service's side of the 60-s rule.
    pub fn reap_idle(&self) {
        let p = self.lock().as_ref().map(|(_, p)| p.clone());
        if let Some(p) = p {
            p.helper().reap_idle(IDLE);
        }
    }

    /// Forget the provider (model removed).
    pub fn drop_provider(&self) {
        if let Some((_, p)) = self.lock().take() {
            p.helper().stop("model removed");
        }
    }
}

/// Test builds only (D-081): the shared development Mac rarely has the model's size plus 1.5 GB free
/// while other agents compile, so the shots run with a margin of 0.5 GB and do not wait for the
/// pressure level (the helper runs with `--no-pressure-exit` there too).
#[cfg(all(feature = "test-unlock", debug_assertions))]
struct TestMargin;

#[cfg(all(feature = "test-unlock", debug_assertions))]
impl Memory for TestMargin {
    fn free(&self) -> Option<u64> {
        SystemMemory
            .free()
            .map(|f| f + cortex_core::models::MEMORY_MARGIN - 512 * 1024 * 1024)
    }
    fn under_pressure(&self) -> bool {
        // the pressure level flips to `warn` whenever the other agents compile; the margin above
        // decides alone in a test build
        false
    }
}

/// Is the helper binary the one that came with the app? A release build with a team id checks its
/// code signature (the owner's Developer ID, spec 22 §7). An unsigned (ad-hoc) release trusts the
/// helper the person's trust step pinned (D-109): the file next to this service, with the
/// helper's identifier, whose SHA-256 is the one taken when the person typed the password into the
/// app's window. Nothing pinned, another file, or a file elsewhere: refused (fails closed, D-066).
/// Debug builds take the sibling binary.
fn trusted_helper(program: &std::path::Path, pinned: Option<&str>) -> bool {
    if !program.is_file() {
        return false;
    }
    if cfg!(debug_assertions) {
        return true;
    }
    match helper_requirement() {
        Some(req) => crate::caller::sys::file_meets(&program.to_string_lossy(), &req),
        None => unsigned_helper_ok(program, pinned),
    }
}

/// The unsigned build's rule (D-109): a pin exists, the file is next to this service, its SHA-256 is
/// the pinned one, and it is signed as the helper.
fn unsigned_helper_ok(program: &std::path::Path, pinned: Option<&str>) -> bool {
    pinned.is_some()
        && crate::app_trust::helper_beside_me(program)
        && crate::app_trust::file_sha256(program).as_deref() == pinned
        && crate::caller::sys::file_meets(
            &program.to_string_lossy(),
            &format!("identifier \"{HELPER_ID}\""),
        )
}

impl Builtin {
    /// The helper file the person's trust step pinned (unsigned build, D-109).
    pub fn set_helper_pin(&self, sha256: Option<String>) {
        *self
            .helper_pin
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = sha256;
    }
}

/// The code requirement of the helper: the app's (Developer ID, team) with the helper's own
/// identifier. `None` without a team id built in — then no helper is trusted (fail closed, D-066).
fn helper_requirement() -> Option<String> {
    crate::caller::app_requirement().map(|r| {
        r.replace(
            &format!("identifier \"{}\"", crate::caller::APP_ID),
            &format!("identifier \"{HELPER_ID}\""),
        )
    })
}

/// The bundle identifier the helper is signed with (`app/src-tauri`, spec 22 §7).
pub const HELPER_ID: &str = "app.cortex.llm";

/// The chosen model when the built-in AI is the engine (`None`: another engine, or no model).
pub fn chosen(conn: &rusqlite::Connection) -> cortex_core::Result<Option<&'static Entry>> {
    let mode = cortex_core::db::get_setting(conn, "memory.mode")?;
    if mode.as_ref().and_then(Value::as_str) != Some("local") {
        return Ok(None);
    }
    if engine(conn)? != "builtin" {
        return Ok(None);
    }
    let name = cortex_core::db::get_setting(conn, "memory.builtin.model")?;
    let Some(e) = name
        .as_ref()
        .and_then(Value::as_str)
        .and_then(models::entry)
    else {
        return Ok(None);
    };
    let mem = mem_bytes();
    if !models::allowed(e, mem) || !models::apple_silicon() {
        return Ok(None);
    }
    Ok(Some(e))
}

/// `memory.local_engine`, `builtin` unless set.
pub fn engine(conn: &rusqlite::Connection) -> cortex_core::Result<String> {
    Ok(cortex_core::db::get_setting(conn, "memory.local_engine")?
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "builtin".into()))
}

fn mem_bytes() -> u64 {
    if let Some(v) = std::env::var("CORTEX_TEST_MEMSIZE")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|v| v.parse().ok())
    {
        return v;
    }
    models::mem_bytes().unwrap_or(0)
}

fn apple_silicon() -> bool {
    if cfg!(debug_assertions) {
        if let Ok(v) = std::env::var("CORTEX_TEST_INTEL") {
            return v != "1";
        }
    }
    models::apple_silicon()
}

/// What a memory job gets of the built-in AI.
#[derive(Debug)]
pub enum JobAi {
    /// Nothing: another engine, no model, or the task is below its threshold (the No-AI way).
    None,
    /// The provider.
    Use(Arc<BuiltinProvider>),
    /// The job waits and tries again later (spec 22 §5 "Waiting for memory", 05 §2.4 battery and
    /// CPU load); no attempt is used up.
    Wait {
        /// `E_WAIT_MEMORY`, `E_WAIT_BATTERY`, `E_WAIT_CPU`.
        code: &'static str,
        /// For Activity.
        message: String,
        /// When to look again.
        retry_ms: i64,
    },
}

/// The power and load of this Mac as the throttle sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Load {
    /// Battery charge in percent, `None` without a battery.
    pub battery: Option<u8>,
    /// On the power adapter.
    pub on_power: bool,
    /// CPU load of other processes, 0..1 of all cores.
    pub cpu_other: f64,
}

/// Battery below which the built-in AI pauses off the power adapter (05 §2.4, spec 22 test 11).
pub const BATTERY_MIN: u8 = 30;
/// CPU load of other programs above which it pauses (05 §2.4, spec 22 test 11).
pub const CPU_MAX: f64 = 0.70;
/// How long a throttled job waits before it looks again.
pub const THROTTLE_RETRY_MS: i64 = 120_000;

/// Should a built-in AI job pause now? `Some((code, sentence))` when it should.
#[must_use]
pub fn throttle(l: &Load) -> Option<(&'static str, String)> {
    if !l.on_power && l.battery.is_some_and(|b| b < BATTERY_MIN) {
        return Some((
            "E_WAIT_BATTERY",
            format!(
                "Paused: battery below {BATTERY_MIN} % (built-in AI goes on when the Mac is charging)"
            ),
        ));
    }
    if l.cpu_other > CPU_MAX {
        return Some((
            "E_WAIT_CPU",
            "Paused: other programs keep the processor busy (built-in AI goes on when it is calmer)"
                .into(),
        ));
    }
    None
}

/// This Mac's power and load: `pmset -g batt` for the battery, the 1-minute load average over the
/// cores for the CPU (the helper does not run while this is read, so the load is that of others).
#[must_use]
pub fn load_now() -> Load {
    // test builds only (phase 8, D-081): the shots of model output run on the shared development
    // Mac, whose load would always pause the built-in AI; a release build has no such switch
    #[cfg(all(feature = "test-unlock", debug_assertions))]
    if std::env::var_os("CORTEX_TEST_CALM").is_some() {
        return Load {
            battery: None,
            on_power: true,
            cpu_other: 0.0,
        };
    }
    let (battery, on_power) = std::process::Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .output()
        .ok()
        .map_or((None, true), |o| {
            parse_pmset(&String::from_utf8_lossy(&o.stdout))
        });
    Load {
        battery,
        on_power,
        cpu_other: cpu_load(),
    }
}

/// `pmset -g batt`: ("Now drawing from 'AC Power'" / "'Battery Power'", "… 84%; charging …").
#[must_use]
pub fn parse_pmset(out: &str) -> (Option<u8>, bool) {
    let on_power = !out.contains("'Battery Power'");
    let battery = out
        .split(|c: char| c.is_whitespace() || c == ';')
        .find_map(|w| w.strip_suffix('%').and_then(|n| n.parse::<u8>().ok()));
    (battery, on_power)
}

fn cpu_load() -> f64 {
    let (n, avg) = load_sys::loadavg();
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    #[allow(clippy::cast_precision_loss, reason = "a core count")]
    let cores = cores as f64;
    if n < 1 {
        return 0.0;
    }
    (avg[0] / cores).clamp(0.0, 4.0)
}

/// The built-in AI for a memory job of `kind`: only when it is the engine, its model is here, the
/// task meets its threshold (spec 22 §6), the Mac is not on a low battery or busy (05 §2.4), and
/// there is memory for the model (spec 22 §5). The helper itself starts on the first request.
pub fn job_ai(s: &State, kind: &str) -> JobAi {
    job_ai_with(s, kind, &load_now)
}

/// [`job_ai`] with another view of power and load (tests).
pub fn job_ai_with(s: &State, kind: &str, load: &dyn Fn() -> Load) -> JobAi {
    let Ok(r) = s.db().reader() else {
        return JobAi::None;
    };
    if !task_allowed(&r, kind) {
        return JobAi::None;
    }
    let Some(p) = s.builtin().provider(&r, &s.models_dir()) else {
        return JobAi::None;
    };
    drop(r);
    // a helper that runs already is working; the throttle looks before it starts
    if p.helper().pid().is_none() {
        if let Some((code, message)) = throttle(&load()) {
            return JobAi::Wait {
                code,
                message,
                retry_ms: THROTTLE_RETRY_MS,
            };
        }
        if let Err(e) = p.helper().memory_ok() {
            return JobAi::Wait {
                code: "E_WAIT_MEMORY",
                message: e.to_string(),
                retry_ms: cortex_core::llm::builtin::MEMORY_RETRY_MS,
            };
        }
    }
    JobAi::Use(p)
}

/// Run an Ask-like turn the person started (the window's Ask, a notebook's chat) on the built-in
/// model when spec 22 lets it answer, else the No-AI way: `f` gets the model or `None`.
///
/// The gates are those of a memory job of task `ask` ([`job_ai_with`]): the built-in AI is the
/// engine, the chosen model is installed and allowed for this Mac, Ask met its measured threshold
/// (§6), and there is memory for the model (§5), battery and calm (05 §2.4). The call itself goes
/// through `llm::call` with the account of the built-in AI, so the space cap and the send gate hold
/// unchanged, and `recall::ask::call_shape` gives it the built-in adaptation of D-075 — the product
/// asks exactly the way the eval measured. The second value is the sentence of a model that would
/// answer but waits (memory, battery, load); the caller shows it as the reason for the No-AI answer.
pub fn with_ask_model<T>(
    s: &State,
    load: &dyn Fn() -> Load,
    f: impl FnOnce(Option<cortex_core::recall::ask::AskModel<'_>>) -> cortex_core::Result<T>,
) -> (cortex_core::Result<T>, Option<String>) {
    let p = match job_ai_with(s, "ask", load) {
        JobAi::Use(p) => p,
        JobAi::Wait { message, .. } => return (f(None), Some(message)),
        JobAi::None => return (f(None), None),
    };
    // a call can take minutes: it runs on a reader, and the call wrapper's own rows (usage, the
    // answer cache, the egress line) are kept back and written on the one writer (03 §1.2) after the
    // model answered — other writes go on meanwhile (critic 8A G15). The helper answers one request
    // at a time (spec 22 §4). The run shows its stage and time and can be cancelled.
    let run = s.builtin().start_run(s);
    let staged = Staged {
        inner: &p,
        run: &run,
    };
    let r = match s.db().reader() {
        Ok(r) => r,
        Err(e) => return (Err(e), None),
    };
    let (out, kept) = cortex_core::llm::call::deferred(|| ask_model_on(s, &r, &staged, f));
    drop(r);
    if !kept.is_empty() {
        run.stage("Saving");
        if let Err(e) = kept.write(&s.db().writer()) {
            tracing::warn!(event = "builtin.deferred_write_failed", error = %e);
        }
    }
    if run.cancelled() {
        return (
            Err(cortex_core::Error::Invalid(
                "cancelled: the built-in model stopped and nothing was saved".into(),
            )),
            None,
        );
    }
    out
}

/// [`with_ask_model`] for a caller that already holds the writer (Studio writes its output in the
/// same transaction): the call wrapper writes usage and the cache through `conn`.
pub fn with_ask_model_on<T>(
    s: &State,
    conn: &rusqlite::Connection,
    load: &dyn Fn() -> Load,
    f: impl FnOnce(Option<cortex_core::recall::ask::AskModel<'_>>) -> cortex_core::Result<T>,
) -> (cortex_core::Result<T>, Option<String>) {
    let p = match job_ai_with(s, "ask", load) {
        JobAi::Use(p) => p,
        JobAi::Wait { message, .. } => return (f(None), Some(message)),
        JobAi::None => return (f(None), None),
    };
    ask_model_on(s, conn, &*p, f)
}

fn ask_model_on<T>(
    s: &State,
    w: &rusqlite::Connection,
    p: &dyn cortex_core::llm::provider::Provider,
    f: impl FnOnce(Option<cortex_core::recall::ask::AskModel<'_>>) -> cortex_core::Result<T>,
) -> (cortex_core::Result<T>, Option<String>) {
    let tok = match cortex_core::recall::tokens::shared().get() {
        Ok(t) => cortex_core::recall::tokens::Counter(t),
        Err(e) => return (Err(e), None),
    };
    let sleeper = cortex_core::llm::call::ThreadSleeper;
    let jitter = cortex_core::llm::call::RandJitter;
    let llm = cortex_core::llm::Llm {
        conn: w,
        clock: s.clock(),
        tok: &tok,
        sleeper: &sleeper,
        jitter: &jitter,
        tz: jiff::tz::TimeZone::system(),
    };
    let route = cortex_core::llm::Route {
        provider: p,
        escalate: None,
        local_available: true,
    };
    (
        f(Some(cortex_core::recall::ask::AskModel {
            llm: &llm,
            route,
        })),
        None,
    )
}

/// The quality of each task for the chosen model (spec 22 §6): what was measured and decided,
/// stored in `memory.builtin.quality` when the model is installed. A task without a decision runs
/// the No-AI method.
pub fn quality(
    conn: &rusqlite::Connection,
) -> cortex_core::Result<std::collections::BTreeMap<String, TaskQuality>> {
    let stored =
        cortex_core::db::get_setting(conn, "memory.builtin.quality")?.unwrap_or(Value::Null);
    let mut out = std::collections::BTreeMap::new();
    for t in models::TASKS {
        let q = stored
            .get(t)
            .and_then(|v| v.get("quality"))
            .and_then(|v| serde_json::from_value::<TaskQuality>(v.clone()).ok())
            .unwrap_or(TaskQuality::NoAi);
        out.insert(t.to_string(), q);
    }
    Ok(out)
}

/// May the built-in model do this job's task? (spec 22 §6: below the threshold, the No-AI way.)
pub fn task_allowed(conn: &rusqlite::Connection, job_kind: &str) -> bool {
    let task = match job_kind {
        "classify" => "classify",
        "extract_conv" | "resolve_entities" | "reconcile_facts" => "facts",
        "detect_lessons" | "merge_lessons" => "lessons",
        "extract_prefs_decisions" | "extract_directions" | "detect_outcomes" => "prefs",
        "write_notes" => "notes",
        "ask" => "ask",
        _ => return false,
    };
    quality(conn)
        .ok()
        .and_then(|q| q.get(task).copied())
        .is_some_and(|q| q != TaskQuality::NoAi)
}

/// "Lessons: full · Notes: draft quality · Ask: full" and, for a task on the No-AI method, why in the
/// spec's words: "no model chosen yet" without a model, else "built-in model not good enough yet"
/// (spec 22 §6). The measurement's own note ("waiting for the critic") is the team's wording, not the
/// person's (critic round 2), and stays in `docs/BUILTIN_AI.md`.
#[must_use]
pub fn quality_lines(
    q: &std::collections::BTreeMap<String, TaskQuality>,
    chosen: bool,
) -> Vec<String> {
    let label = |t: &str| {
        match t {
            "classify" => "Sorting",
            "facts" => "Facts",
            "lessons" => "Lessons",
            "prefs" => "Preferences and decisions",
            "notes" => "Notes",
            "ask" => "Ask",
            other => other,
        }
        .to_string()
    };
    models::TASKS
        .iter()
        .map(|t| {
            let l = label(t);
            match q.get(*t).copied().unwrap_or(TaskQuality::NoAi) {
                TaskQuality::Full => format!("{l}: full"),
                TaskQuality::Draft => format!("{l}: draft quality"),
                TaskQuality::NoAi => {
                    let reason = if chosen {
                        "built-in model not good enough yet"
                    } else {
                        "no model chosen yet"
                    };
                    format!("{l}: No-AI method ({reason})")
                }
            }
        })
        .collect()
}

/// At the start of the service: the chosen model's quality per task as this app version's catalogue
/// says (an update may bring new measurements), so `memory.builtin.quality` never lags behind it.
pub fn refresh_quality(s: &State) -> cortex_core::Result<()> {
    let w = s.db().writer();
    let name = cortex_core::db::get_setting(&w, "memory.builtin.model")?;
    if let Some(e) = name
        .as_ref()
        .and_then(Value::as_str)
        .and_then(models::entry)
    {
        store_quality(&w, e, s.now())?;
    }
    Ok(())
}

/// Write `memory.builtin.quality` from the catalogue's decided values of `e`.
pub fn store_quality(conn: &rusqlite::Connection, e: &Entry, now: i64) -> cortex_core::Result<()> {
    let mut v = serde_json::Map::new();
    for t in models::TASKS {
        let s = e.measured.tasks.get(t).cloned().unwrap_or_default();
        v.insert(
            t.to_string(),
            json!({"quality": s.quality.unwrap_or(TaskQuality::NoAi).as_str(), "f1": s.f1,
                   "reference_f1": s.reference_f1, "json_valid": s.json_valid,
                   "quote_fidelity": s.quote_fidelity, "note": s.note}),
        );
    }
    cortex_core::db::set_setting(conn, "memory.builtin.quality", &Value::Object(v), now)
}

/// The routes.
pub fn routes() -> Router<Arc<State>> {
    let r = Router::new()
        .route("/api/builtin", get(status))
        .route("/api/builtin/download", post(download))
        .route("/api/builtin/download/pause", post(pause))
        .route("/api/builtin/models/{name}", delete(remove))
        .route("/api/builtin/model", post(choose))
        .route("/api/builtin/bench", post(bench))
        .route("/api/builtin/frames", post(frames))
        .route("/api/builtin/runs", get(runs))
        .route("/api/builtin/runs/{id}/cancel", post(cancel_run));
    #[cfg(all(feature = "test-unlock", debug_assertions))]
    let r = r.route("/api/builtin/test-local", post(test_local));
    r
}

/// `GET /api/builtin/runs` — the person's model calls running now: stage, start, cancelled (G15).
async fn runs(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"runs": s.builtin().runs()})))
}

/// `POST /api/builtin/runs/{id}/cancel` — Cancel: the request ends, nothing of it is saved.
async fn cancel_run(AxState(s): St, AxPath(id): AxPath<u64>) -> ApiResult<Json<Value>> {
    if s.builtin().cancel_run(id) {
        Ok(Json(json!({"cancelled": id})))
    } else {
        Err(ApiError::new(
            "NOT_FOUND",
            "this model call has already ended",
        ))
    }
}

/// `POST /api/builtin/test-local` — only in debug builds with the feature `test-unlock` (D-081):
/// switches the record to `memory.mode = local` with the built-in AI and the installed model of the
/// catalogue, without the Touch-ID step the person's switch needs (spec 23 §3). It exists so the
/// phase-8 shots can show real model output from a test build; `scripts/check_no_test_unlock.sh`
/// proves a release binary has no such route.
#[cfg(all(feature = "test-unlock", debug_assertions))]
async fn test_local(AxState(s): St) -> ApiResult<Json<Value>> {
    let dir = s.models_dir();
    let Some(e) = models::catalog()
        .models
        .iter()
        .find(|e| models::is_installed(&dir, e) && models::allowed(e, mem_bytes()))
    else {
        return Err(ApiError::new(
            "FAILED_PRECONDITION",
            "no model of the catalogue is installed in this record's models folder",
        ));
    };
    let s2 = s.clone();
    blocking(move || {
        let w = s2.db().writer();
        let now = s2.now();
        for (k, v) in [
            ("memory.mode", json!("local")),
            ("memory.local_engine", json!("builtin")),
            ("memory.builtin.model", json!(e.name)),
            ("memory.builtin.tier", json!(e.tier.as_str())),
            ("memory.builtin.test_build", json!(true)),
        ] {
            cortex_core::db::set_setting(&w, k, &v, now)?;
        }
        cortex_core::llm::builtin::ensure_account(&w, now)?;
        store_quality(&w, e, now)?;
        // only the person's Ask-shaped tasks (Ask, notebooks, Studio, Research) use the model here:
        // the memory jobs keep the No-AI method, so a demo record of 50,000 entries is not sorted by
        // the model on a shared Mac (the few calls the shots need, nothing in the background)
        let mut q =
            cortex_core::db::get_setting(&w, "memory.builtin.quality")?.unwrap_or(json!({}));
        if let Some(m) = q.as_object_mut() {
            for (task, v) in m.iter_mut() {
                if task != "ask" {
                    v["quality"] = json!("no_ai");
                }
            }
        }
        cortex_core::db::set_setting(&w, "memory.builtin.quality", &q, now)
    })
    .await?;
    s.builtin().drop_provider();
    tracing::warn!(event = "builtin.test_local", model = %e.name);
    s.emit("builtin.changed", json!({"model": e.name}));
    Ok(Json(
        json!({"model": e.name, "mode": "local", "test_build": true}),
    ))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn entry_json(e: &Entry, dir: &std::path::Path) -> Value {
    json!({
        "name": e.name, "display": e.display, "version": e.version, "tier": e.tier,
        "default": e.default, "license": e.license, "license_url": e.license_url,
        "notice": e.notice, "size_bytes": e.size_bytes, "size": e.size_text(),
        "params_b": e.params_b, "context": e.context, "languages": e.languages,
        "host": e.host(), "revision": e.revision,
        "installed": models::is_installed(dir, e), "partial_bytes": models::partial(dir, e),
        "measured": e.measured,
    })
}

/// The whole state the page shows.
pub fn status_value(s: &State) -> cortex_core::Result<Value> {
    let dir = s.models_dir();
    let r = s.db().reader()?;
    let mem = mem_bytes();
    let offer = models::offer(mem, apple_silicon());
    let choices: Vec<Value> = match &offer {
        models::Offer::Yes { choices, .. } => choices
            .iter()
            .filter_map(|n| models::entry(n))
            .map(|e| entry_json(e, &dir))
            .collect(),
        models::Offer::No { .. } => Vec::new(),
    };
    let chosen_name = cortex_core::db::get_setting(&r, "memory.builtin.model")?;
    let q = quality(&r)?;
    let job = cortex_core::jobs::list(&r, false)?
        .into_iter()
        .find(|j| j.kind == DOWNLOAD_JOB);
    let last = cortex_core::db::get_setting(&r, "memory.builtin.last_download")?;
    let cat = models::catalog();
    // spec 22 §1: "Recommended" when no subscription or key was found
    let subscription: i64 = r.query_row(
        "SELECT COUNT(*) FROM ai_accounts WHERE provider_kind IN ('api','cli_subscription')",
        [],
        |row| row.get(0),
    )?;
    let bench = cortex_core::db::get_setting(&r, "memory.local_bench")?
        .filter(|b| b.get("engine").and_then(Value::as_str) == Some("builtin"));
    Ok(json!({
        "subscription_found": subscription > 0,
        "bench": bench,
        "offer": offer,
        "engine": engine(&r)?,
        "mode": cortex_core::db::get_setting(&r, "memory.mode")?.unwrap_or(json!("no_ai")),
        // the person's Ask, a notebook's outputs, Studio and Research may run on the model (D-081)
        "ask_on_model": chosen(&r)?.is_some()
            && models::installed(&dir).iter().any(|e| Some(json!(e.name)) == chosen_name)
            && task_allowed(&r, "ask"),
        // switched on by the test build's route only (never in a release build)
        "test_build": cortex_core::db::get_setting(&r, "memory.builtin.test_build")?
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        "model": chosen_name,
        "tier": cortex_core::db::get_setting(&r, "memory.builtin.tier")?,
        "choices": choices,
        // "Change model" lists the whole catalogue (spec 22 §1): every model with whether this Mac
        // may run it, the models measured and not taken, and the tiers without a model of their own
        "catalogue": {
            "this_tier": models::Tier::for_memory(mem).as_str(),
            "models": cat.models.iter().map(|e| {
                let mut v = entry_json(e, &dir);
                v["allowed"] = json!(models::allowed(e, mem));
                v
            }).collect::<Vec<_>>(),
            "not_offered": cat.not_offered,
            "empty_tiers": cat.empty_tiers,
        },
        "installed": models::installed(&dir).iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
        "quality": q,
        "quality_lines": quality_lines(&q, chosen_name.is_some()),
        "helper": s.builtin().helper_state(),
        // spec 22 §5: the pause between requests while the window is not fluid
        "pause_ms": s.builtin().pause_ms(),
        "download": job.map(|j| json!({"job": j.id, "status": j.status, "progress": j.progress,
                                       "detail": j.progress_detail,
                                       "error": j.error})),
        "leave": {"name": "Model download", "host": cat.models.first().map(Entry::host),
                  "last": last},
        "runtime": cat.runtime,
        "free_disk": models::free_disk(&dir).or_else(|| models::free_disk(s.home().root())),
    }))
}

async fn status(AxState(s): St) -> ApiResult<Json<Value>> {
    Ok(Json(blocking(move || status_value(&s)).await?))
}

async fn download(AxState(s): St, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let name = b
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(e) = models::entry(&name) else {
        return Err(ApiError::new(
            "NOT_FOUND",
            format!("no model {name} in the catalogue"),
        ));
    };
    if !apple_silicon() {
        return Err(ApiError::new(
            "FAILED_PRECONDITION",
            models::NOT_APPLE_SILICON,
        ));
    }
    if !models::allowed(e, mem_bytes()) {
        return Err(ApiError::new(
            "FAILED_PRECONDITION",
            "this model needs more memory than this Mac has",
        ));
    }
    let dir = s.models_dir();
    let need = e.size_bytes.saturating_sub(models::partial(&dir, e)) + models::DISK_MARGIN;
    let free = models::free_disk(dir.parent().unwrap_or(&dir)).unwrap_or(0);
    if free < need {
        return Err(ApiError::new(
            "FAILED_PRECONDITION",
            models::no_space_text(free, need),
        ));
    }
    let s2 = s.clone();
    let job = blocking(move || {
        let w = s2.db().writer();
        let now = s2.now();
        cortex_core::db::set_setting(&w, "memory.builtin.model", &json!(e.name), now)?;
        cortex_core::db::set_setting(&w, "memory.builtin.tier", &json!(e.tier.as_str()), now)?;
        // "Download now" is the person's choice of the built-in AI (spec 22 §1): the local mode
        // with the built-in engine. Until the model is here and checked, the steps run No AI.
        cortex_core::db::set_setting(&w, "memory.local_engine", &json!("builtin"), now)?;
        let mode = cortex_core::db::get_setting(&w, "memory.mode")?;
        if mode.as_ref().and_then(Value::as_str) != Some("api") {
            cortex_core::db::set_setting(&w, "memory.mode", &json!("local"), now)?;
        }
        cortex_core::jobs::enqueue(
            &w,
            DOWNLOAD_JOB,
            &json!({"model": e.name}),
            1,
            Some(DOWNLOAD_JOB),
            now,
        )
    })
    .await?;
    s.worker.notify_one();
    s.emit("builtin.changed", json!({"download": job}));
    Ok(Json(json!({"job": job, "model": name})))
}

async fn pause(AxState(s): St) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let paused = blocking(move || {
        let w = s2.db().writer();
        let job = cortex_core::jobs::list(&w, false)?
            .into_iter()
            .find(|j| j.kind == DOWNLOAD_JOB && j.status != "paused");
        if let Some(j) = &job {
            cortex_core::jobs::set_state(&w, &j.id, "pause")?;
        }
        Ok(job.map(|j| j.id))
    })
    .await?;
    s.emit("builtin.changed", json!({"paused": paused}));
    Ok(Json(json!({"paused": paused})))
}

async fn remove(AxState(s): St, AxPath(name): AxPath<String>) -> ApiResult<Json<Value>> {
    let Some(e) = models::entry(&name) else {
        return Err(ApiError::new("NOT_FOUND", format!("no model {name}")));
    };
    s.builtin().drop_provider();
    let s2 = s.clone();
    let freed = blocking(move || {
        let w = s2.db().writer();
        // a download of it in progress ends first
        for j in cortex_core::jobs::list(&w, false)? {
            if j.kind == DOWNLOAD_JOB
                && j.payload.get("model").and_then(Value::as_str) == Some(e.name.as_str())
            {
                let _ = cortex_core::jobs::set_state(&w, &j.id, "cancel");
            }
        }
        let freed = models::remove(&s2.models_dir(), e)?;
        let chosen = cortex_core::db::get_setting(&w, "memory.builtin.model")?;
        if chosen.as_ref().and_then(Value::as_str) == Some(e.name.as_str()) {
            cortex_core::db::set_setting(&w, "memory.builtin.model", &Value::Null, s2.now())?;
            cortex_core::db::set_setting(&w, "memory.builtin.quality", &Value::Null, s2.now())?;
        }
        tracing::info!(event = "model.removed", model = %e.name, bytes = freed);
        Ok(freed)
    })
    .await?;
    s.emit("builtin.changed", json!({"removed": name}));
    Ok(Json(json!({"removed": name, "freed_bytes": freed})))
}

/// Choose an installed model (nothing is fetched; a model that is not here needs the download).
async fn choose(AxState(s): St, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let name = b
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(e) = models::entry(&name) else {
        return Err(ApiError::new(
            "NOT_FOUND",
            format!("no model {name} in the catalogue"),
        ));
    };
    if !models::is_installed(&s.models_dir(), e) {
        return Err(ApiError::new(
            "FAILED_PRECONDITION",
            "this model is not on this Mac yet: download it first",
        ));
    }
    if !models::allowed(e, mem_bytes()) {
        return Err(ApiError::new(
            "FAILED_PRECONDITION",
            "this model needs more memory than this Mac has",
        ));
    }
    let s2 = s.clone();
    blocking(move || {
        let w = s2.db().writer();
        let now = s2.now();
        cortex_core::db::set_setting(&w, "memory.builtin.model", &json!(e.name), now)?;
        cortex_core::db::set_setting(&w, "memory.builtin.tier", &json!(e.tier.as_str()), now)?;
        // the call wrapper sends only to a provider with an account; a model that came without a
        // download of this record (an earlier record, a restore) gets it here
        cortex_core::llm::builtin::ensure_account(&w, now)?;
        store_quality(&w, e, now)
    })
    .await?;
    s.builtin().drop_provider();
    s.emit("builtin.changed", json!({"model": name}));
    Ok(Json(json!({"model": name})))
}

/// The window reports its frame rate while the built-in AI works (only the app sends it).
async fn frames(AxState(s): St, Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    let fps = b.get("fps").and_then(Value::as_f64).unwrap_or(60.0);
    if !fps.is_finite() || fps < 0.0 {
        return Err(ApiError::new("INVALID_ARGUMENT", "fps must be a number"));
    }
    Ok(Json(json!({"pause_ms": s.builtin().frames(fps)})))
}

/// Job type of the throughput benchmark (05 §2.4) of the built-in model.
pub const BENCH_JOB: &str = "builtin_bench";

/// Queue the benchmark of an installed model (the chosen one when none is named): "≈ 38 words/s on
/// this Mac" in Settings comes from it. Nothing leaves the Mac.
async fn bench(AxState(s): St, body: Option<Json<Value>>) -> ApiResult<Json<Value>> {
    let model = body.and_then(|Json(b)| b.get("model").and_then(Value::as_str).map(String::from));
    if let Some(m) = &model {
        let Some(e) = models::entry(m) else {
            return Err(ApiError::new(
                "NOT_FOUND",
                format!("no model {m} in the catalogue"),
            ));
        };
        if !models::is_installed(&s.models_dir(), e) {
            return Err(ApiError::new(
                "FAILED_PRECONDITION",
                "this model is not on this Mac",
            ));
        }
    }
    let s2 = s.clone();
    let job = blocking(move || {
        let w = s2.db().writer();
        cortex_core::jobs::enqueue(
            &w,
            BENCH_JOB,
            &json!({"model": model}),
            1,
            Some(BENCH_JOB),
            s2.now(),
        )
    })
    .await?;
    s.worker.notify_one();
    Ok(Json(json!({"job": job})))
}

/// The job `builtin_bench`: the fixed benchmark through the helper; the result goes to
/// `memory.local_bench` (`tps_in`, `tps_out`, `words_per_s`), which the estimates and Settings use.
pub fn run_bench_job(s: &State, job: &cortex_core::jobs::Job) -> cortex_core::Result<Value> {
    let named = job
        .payload
        .get("model")
        .and_then(Value::as_str)
        .and_then(models::entry);
    let p = match named {
        Some(e) => s.builtin().provider_for(e, &s.models_dir()),
        None => {
            let r = s.db().reader()?;
            s.builtin().provider(&r, &s.models_dir())
        }
    };
    let Some(p) = p else {
        let w = s.db().writer();
        cortex_core::jobs::fail(
            &w,
            &job.id,
            cortex_core::jobs::ErrorKind::NeedsUser,
            "E_NO_MODEL",
            "The built-in AI has no model on this Mac yet.",
            None,
            s.now(),
        )?;
        return Ok(json!({"error": "no model"}));
    };
    if let Err(e) = p.helper().memory_ok() {
        let w = s.db().writer();
        cortex_core::jobs::defer(
            &w,
            &job.id,
            "E_WAIT_MEMORY",
            &e.to_string(),
            cortex_core::llm::builtin::MEMORY_RETRY_MS,
            s.now(),
        )?;
        return Ok(json!({"waiting": "memory"}));
    }
    let b = cortex_core::eval_builtin::bench(&p);
    let w = s.db().writer();
    match b {
        Ok(b) => {
            let v = json!({"tps_in": b.tokens_in_per_s, "tps_out": b.tokens_out_per_s,
                           "words_per_s": b.words_per_s, "load_s": b.load_s,
                           "engine": "builtin", "model": p.helper().spec().model_name,
                           "at": s.now()});
            cortex_core::db::set_setting(&w, "memory.local_bench", &v, s.now())?;
            cortex_core::jobs::done(&w, &job.id, &v, s.now())?;
            drop(w);
            s.emit("builtin.changed", json!({"bench": v}));
            Ok(v)
        }
        Err(code) => {
            cortex_core::jobs::fail(
                &w,
                &job.id,
                cortex_core::jobs::ErrorKind::Transient,
                "E_BUILTIN",
                "The built-in AI did not answer.",
                None,
                s.now(),
            )?;
            tracing::warn!(event = "builtin.bench_failed", code = %code);
            Ok(json!({"error": "builtin"}))
        }
    }
}

/// The job `model_download` (spec 22 §3): fetch, check, put in place; progress in Activity (size,
/// speed, time left); paused when the job is paused, resumed from the `.part` on the next run.
pub fn run_download_job(s: &State, job: &cortex_core::jobs::Job) -> cortex_core::Result<Value> {
    run_download_with(s, job, &models::UreqFetch)
}

/// The same with another fetch (tests: a stand-in server).
pub fn run_download_with(
    s: &State,
    job: &cortex_core::jobs::Job,
    fetch: &dyn models::Fetch,
) -> cortex_core::Result<Value> {
    let name = job
        .payload
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(e) = models::entry(&name) else {
        cortex_core::jobs::fail(
            &s.db().writer(),
            &job.id,
            cortex_core::jobs::ErrorKind::Permanent,
            "E_MODEL",
            "unknown model",
            None,
            s.now(),
        )?;
        return Ok(json!({"error": "unknown model"}));
    };
    run_download_entry(s, job, e, fetch)
}

/// Download `e` for `job` (tests give their own entry with a small file).
pub fn run_download_entry(
    s: &State,
    job: &cortex_core::jobs::Job,
    e: &Entry,
    fetch: &dyn models::Fetch,
) -> cortex_core::Result<Value> {
    let dir = s.models_dir();
    let host = e.host();
    let started = s.now();
    let end = models::download(
        e,
        &dir,
        fetch,
        &|p| models::free_disk(p),
        &|| s.now(),
        &mut |p| {
            let w = s.db().writer();
            #[allow(clippy::cast_precision_loss, reason = "a share for the progress bar")]
            let share = p.done as f64 / p.total.max(1) as f64;
            let _ = cortex_core::jobs::checkpoint(
                &w,
                &job.id,
                share,
                &json!({"model": e.name, "done": p.done, "total": p.total,
                        "bytes_per_s": p.bytes_per_s, "eta_s": p.eta_s}),
                &json!({"done": p.done}),
                s.now(),
            );
            s.emit(
                "job.progress",
                json!({"job": job.id, "kind": DOWNLOAD_JOB, "done": p.done, "total": p.total,
                       "bytes_per_s": p.bytes_per_s, "eta_s": p.eta_s}),
            );
            // a pause or a cancel from Activity stops it; the `.part` stays
            cortex_core::jobs::status(&w, &job.id).is_ok_and(|st| st == "running")
        },
    );
    let w = s.db().writer();
    let now = s.now();
    cortex_core::db::set_setting(
        &w,
        "memory.builtin.last_download",
        &json!({"host": host, "at": started, "model": e.name}),
        now,
    )?;
    let _ = w.execute(
        "INSERT INTO egress_log(route, destination_host, bytes, outcome, created_at) VALUES ('model_download', ?1, NULL, ?2, ?3)",
        rusqlite::params![host, if end.is_ok() { "sent" } else { "failed" }, now],
    );
    match end? {
        models::DownloadEnd::Done { .. } => {
            cortex_core::llm::builtin::ensure_account(&w, now)?;
            store_quality(&w, e, now)?;
            let v = json!({"model": e.name, "installed": true});
            cortex_core::jobs::done(&w, &job.id, &v, now)?;
            drop(w);
            s.emit("builtin.changed", json!({"installed": e.name}));
            Ok(v)
        }
        models::DownloadEnd::Paused { done } => {
            // paused by the person, or the connection ended: the next run resumes
            let st = cortex_core::jobs::status(&w, &job.id)?;
            if st == "running" {
                cortex_core::jobs::fail(
                    &w,
                    &job.id,
                    cortex_core::jobs::ErrorKind::Transient,
                    "E_INTERRUPTED",
                    "the download was interrupted and continues",
                    Some(10_000),
                    now,
                )?;
            }
            Ok(json!({"model": e.name, "paused": done}))
        }
        models::DownloadEnd::HashMismatch => {
            cortex_core::jobs::fail(
                &w,
                &job.id,
                cortex_core::jobs::ErrorKind::Permanent,
                "E_HASH",
                "The model file did not match its checksum and was deleted. Try the download again.",
                None,
                now,
            )?;
            s.emit("builtin.changed", json!({"hash_mismatch": e.name}));
            Ok(json!({"model": e.name, "hash_mismatch": true}))
        }
        models::DownloadEnd::NoSpace { free, need } => {
            cortex_core::jobs::fail(
                &w,
                &job.id,
                cortex_core::jobs::ErrorKind::NeedsUser,
                "E_DISK",
                &models::no_space_text(free, need),
                None,
                now,
            )?;
            Ok(json!({"model": e.name, "no_space": true}))
        }
    }
}

#[cfg(test)]
mod quality_line_tests {
    use super::*;

    #[test]
    fn a_no_ai_task_says_why() {
        let mut q = std::collections::BTreeMap::new();
        q.insert("classify".to_string(), TaskQuality::Full);
        q.insert("notes".to_string(), TaskQuality::NoAi);
        q.insert("ask".to_string(), TaskQuality::NoAi);
        let l = quality_lines(&q, true);
        assert!(l.contains(&"Sorting: full".to_string()));
        // the spec's words, never the team's process ("waiting for the critic")
        assert!(l.contains(&"Notes: No-AI method (built-in model not good enough yet)".to_string()));
        assert!(l.contains(&"Ask: No-AI method (built-in model not good enough yet)".to_string()));
        assert!(l.iter().all(|x| !x.contains("critic")), "{l:?}");
        let none = quality_lines(&q, false);
        assert!(none.contains(&"Notes: No-AI method (no model chosen yet)".to_string()));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod helper_pin_tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::unsigned_helper_ok;

    /// D-109: the unsigned build starts only the helper the person's trust step pinned.
    #[test]
    fn the_unsigned_build_starts_only_the_pinned_helper_beside_it() {
        let me = std::env::current_exe().unwrap();
        let beside = me.parent().unwrap().join("cortex-llm-pin-test");
        std::fs::write(&beside, b"not a helper").unwrap();
        let sha = crate::app_trust::file_sha256(&beside).unwrap();
        // nothing pinned: refused
        assert!(!unsigned_helper_ok(&beside, None));
        // another file's hash pinned: refused
        assert!(!unsigned_helper_ok(&beside, Some(&"00".repeat(32))));
        // the pinned hash, but not signed as the helper: refused
        assert!(!unsigned_helper_ok(&beside, Some(&sha)));
        // a file with the pinned hash somewhere else: refused
        let elsewhere = tempfile::tempdir().unwrap();
        let copy = elsewhere.path().join("cortex-llm");
        std::fs::copy(&beside, &copy).unwrap();
        assert!(!crate::app_trust::helper_beside_me(&copy));
        assert!(!unsigned_helper_ok(&copy, Some(&sha)));
        assert!(crate::app_trust::helper_beside_me(&beside));
        // a program beside this one, signed (ad hoc) as the helper, with the pinned hash: taken
        let signed = me.parent().unwrap().join("cortex-llm-pin-test-signed");
        std::fs::copy("/usr/bin/true", &signed).unwrap();
        let ok = std::process::Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-", "--identifier", super::HELPER_ID])
            .arg(&signed)
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            let pin = crate::app_trust::file_sha256(&signed).unwrap();
            assert!(unsigned_helper_ok(&signed, Some(&pin)));
            assert!(
                !unsigned_helper_ok(&signed, Some(&sha)),
                "another file's pin"
            );
        }
        let _ = std::fs::remove_file(&signed);
        let _ = std::fs::remove_file(&beside);
    }
}
