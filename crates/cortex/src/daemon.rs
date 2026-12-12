//! `cortex daemon` (07 §1.5): single instance, open the record, bind the socket and
//! 127.0.0.1, then run the job worker, the midnight seal timer, the live watcher and the heartbeat.

use crate::api;
use crate::state::State;
use cortex_core::clock::SystemClock;
use cortex_core::discover::Roots;
use cortex_core::ingest::run;
use cortex_core::keys::KeySource;
use cortex_core::ledger::Ledger;
use cortex_core::{downloads, hub, jobs, live, Record};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Default API port and fallbacks (07 §1.3).
pub const API_PORT: u16 = 7788;

/// Options of `cortex daemon`.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `--home`
    pub home: Option<PathBuf>,
    /// `--port`
    pub port: Option<u16>,
}

fn write_private(p: &Path, data: &str) -> std::io::Result<()> {
    std::fs::write(p, data)?;
    cortex_sys::rights::private_file(p)
}

/// The app token of this process (spec 23 §3 rule 5): new on every start, held only in memory. A
/// file `api.token` of an older version is deleted: any process of the user could read it and was
/// then the app. The app fetches the token over the socket after the service checked its
/// signature (`GET /api/app/token`); the CLI uses the socket only.
///
/// Debug builds with `dev-identity` started with `CORTEX_DEV=1` on an invented record (under `target/`
/// or `.dev-home`) still write it, for the development server of the page (`app/vite.config.ts`).
pub(crate) fn fresh_token(home: &cortex_core::paths::Home) -> std::io::Result<String> {
    let p = home.api_token();
    match std::fs::remove_file(&p) {
        Ok(()) => tracing::info!(event = "security.api_token_file_deleted"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    // one token per process: a strict record's relock starts the service anew inside the same
    // process, and the app's window keeps working with its token
    static TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let t = TOKEN
        .get_or_init(|| {
            use rand::RngCore;
            let mut b = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut b);
            hex::encode(b)
        })
        .clone();
    #[cfg(all(debug_assertions, feature = "dev-identity"))]
    if std::env::var("CORTEX_DEV").is_ok_and(|v| v == "1")
        && crate::caller::invented_record(home.root())
    {
        write_private(&p, &t)?;
    }
    Ok(t)
}

/// Exit code of a restart asked through `POST /api/service/restart` (`EX_TEMPFAIL`): not a
/// successful exit, so launchd (`KeepAlive = {SuccessfulExit: false}`) starts the service again.
pub const RESTART_EXIT: u8 = 75;

/// What one run of the service ended with.
enum Outcome {
    /// SIGTERM / Ctrl-C or a start-up failure: the process ends with this code.
    Exit(u8),
    /// A strict record was locked (06 §6): the service starts again sealed, with a fresh runtime,
    /// so that no key and no open connection of the record stays in memory.
    Relock,
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    // 20 §3.2: two workers, at most four blocking threads, stacks of 512 KiB
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .thread_stack_size(512 * 1024)
        .enable_all()
        .build()
}

/// Run until SIGTERM / Ctrl-C. Returns the process exit code.
pub fn run(opts: &Options) -> u8 {
    loop {
        let rt = match runtime() {
            Ok(rt) => rt,
            Err(e) => {
                tracing::error!(event = "daemon.runtime", error = %e);
                return 1;
            }
        };
        let outcome = rt.block_on(async_main(opts.clone()));
        // every task of this run ends with its runtime: the workers, the watchers, the servers
        rt.shutdown_timeout(Duration::from_secs(5));
        match outcome {
            Outcome::Exit(code) => return code,
            Outcome::Relock => tracing::info!(event = "daemon.relock"),
        }
    }
}

/// The router behind a listener can be swapped while it serves: the sealed service of strict mode
/// first, the full one after the unlock, without closing the socket in between.
#[derive(Clone)]
struct Switch(Arc<std::sync::RwLock<axum::Router>>);

impl Switch {
    fn new(r: axum::Router) -> Self {
        Self(Arc::new(std::sync::RwLock::new(r)))
    }
    fn set(&self, r: axum::Router) {
        *self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = r;
    }
}

impl tower_service::Service<axum::extract::Request> for Switch {
    type Response = axum::response::Response;
    type Error = std::convert::Infallible;
    type Future = std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>,
    >;
    fn poll_ready(
        &mut self,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn call(&mut self, req: axum::extract::Request) -> Self::Future {
        let mut r = self
            .0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        Box::pin(async move { tower_service::Service::call(&mut r, req).await })
    }
}

/// The two routers of a service: the socket's (same user, marks `Via::Uds`) and 127.0.0.1's
/// (token, Host, Origin, CORS).
fn doors<D: api::Door>(state: &Arc<D>, inner: &axum::Router) -> (axum::Router, axum::Router) {
    let uds = inner.clone().layer(axum::middleware::from_fn_with_state(
        state.clone(),
        api::uds_guard::<D>,
    ));
    let tcp = inner
        .clone()
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api::tcp_guard::<D>,
        ))
        .layer(api::cors());
    (uds, tcp)
}

/// The listeners: the local link (the Unix socket of mode 600; on Windows the named pipe of
/// [`crate::local`]) and 127.0.0.1 on the first free port from `first`.
async fn bind(
    home: &cortex_core::paths::Home,
    opts: &Options,
) -> Option<(crate::local::Listener, tokio::net::TcpListener, u16)> {
    // UDS (macOS allows at most 104 bytes in a socket path; a pipe name has no such limit)
    let sock = home.socket();
    if cfg!(unix) && sock.as_os_str().len() > 100 {
        tracing::error!(
            event = "daemon.socket_path_too_long",
            len = sock.as_os_str().len()
        );
        return None;
    }
    let uds = match crate::local::bind(&sock) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(event = "daemon.uds", error = %e);
            return None;
        }
    };
    // TCP 127.0.0.1 only (not configurable, 07 §0 rule 2)
    let first = opts
        .port
        .or_else(|| {
            std::env::var("CORTEX_API_PORT")
                .ok()
                .and_then(|p| p.parse().ok())
        })
        .unwrap_or(API_PORT);
    for p in first..=first.saturating_add(11) {
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", p)).await {
            return Some((uds, l, p));
        }
    }
    tracing::error!(event = "daemon.ports_busy");
    None
}

#[cfg(unix)]
async fn shutdown_signal() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        () = async { if let Some(t) = term.as_mut() { t.recv().await; } else { std::future::pending::<()>().await } } => {},
    }
}

/// Windows: Ctrl+C, closing the console, or the session ending.
#[cfg(windows)]
async fn shutdown_signal() {
    let mut close = tokio::signal::windows::ctrl_close().ok();
    let mut shut = tokio::signal::windows::ctrl_shutdown().ok();
    let mut logoff = tokio::signal::windows::ctrl_logoff().ok();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        () = async { if let Some(s) = close.as_mut() { s.recv().await; } else { std::future::pending::<()>().await } } => {},
        () = async { if let Some(s) = shut.as_mut() { s.recv().await; } else { std::future::pending::<()>().await } } => {},
        () = async { if let Some(s) = logoff.as_mut() { s.recv().await; } else { std::future::pending::<()>().await } } => {},
    }
}

/// Listeners that serve whatever their [`Switch`]es point at, until `stop` changes.
struct Servers {
    uds: Switch,
    tcp: Switch,
    port: u16,
    stop: tokio::sync::watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Servers {
    fn start(
        uds: crate::local::Listener,
        tcp: tokio::net::TcpListener,
        port: u16,
        first: axum::Router,
    ) -> Self {
        use axum::ServiceExt;
        let (stop, stop_rx) = tokio::sync::watch::channel(false);
        let uds_sw = Switch::new(first.clone());
        let tcp_sw = Switch::new(first);
        let mut tasks = Vec::new();
        {
            let mut rx = stop_rx.clone();
            let sw = uds_sw.clone();
            tasks.push(tokio::spawn(async move {
                let _ = axum::serve(
                    uds,
                    ServiceExt::<axum::extract::Request>::into_make_service_with_connect_info::<
                        api::Peer,
                    >(sw),
                )
                .with_graceful_shutdown(async move {
                    let _ = rx.changed().await;
                })
                .await;
            }));
        }
        {
            let mut rx = stop_rx;
            let sw = tcp_sw.clone();
            tasks.push(tokio::spawn(async move {
                // the peer address lets `/mcp` find the process behind a TCP connection (D-069)
                let _ = axum::serve(
                    tcp,
                    ServiceExt::<axum::extract::Request>::into_make_service_with_connect_info::<
                        std::net::SocketAddr,
                    >(sw),
                )
                .with_graceful_shutdown(async move {
                    let _ = rx.changed().await;
                })
                .await;
            }));
        }
        Self {
            uds: uds_sw,
            tcp: tcp_sw,
            port,
            stop,
            tasks,
        }
    }
    fn route<D: api::Door>(&self, state: &Arc<D>, inner: &axum::Router) {
        let (u, t) = doors(state, inner);
        self.uds.set(u);
        self.tcp.set(t);
    }
    async fn stop(self) {
        let _ = self.stop.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            for t in self.tasks {
                let _ = t.await;
            }
        })
        .await;
    }
}

/// Strict mode (06 §6) before the unlock: the record cannot be opened, so a sealed service answers
/// the lock's routes until the person signs in. Returns the gate holding the master key, or `None`
/// when the service was told to stop.
async fn sealed(
    home: &cortex_core::paths::Home,
    servers: &Servers,
    token: &str,
    uid: u32,
    shutdown: &mut std::pin::Pin<&mut impl std::future::Future<Output = ()>>,
) -> Option<Arc<crate::lock::Gate>> {
    use cortex_core::clock::Clock as _;
    let gate = Arc::new(crate::lock::Gate::new(
        home.root(),
        KeySource::from_env(),
        SystemClock.now_ms(),
    ));
    let s = Arc::new(crate::lock::Sealed::new(
        gate.clone(),
        token.to_string(),
        uid,
    ));
    s.set_api_port(servers.port);
    servers.route(&s, &s.router());
    tracing::info!(event = "daemon.sealed", port = servers.port);
    loop {
        tokio::select! {
            () = shutdown.as_mut() => return None,
            () = gate.unsealed.notified() => {
                if !gate.is_locked() && gate.held_key().is_some() {
                    return Some(gate);
                }
            }
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "start-up sequence of 07 §1.5 in order"
)]
async fn async_main(opts: Options) -> Outcome {
    let home = match cortex_core::paths::Home::resolve(opts.home.as_deref()) {
        Ok(h) => h,
        Err(e) => {
            tracing::error!(event = "daemon.home", error = %e);
            return Outcome::Exit(1);
        }
    };
    if let Err(e) = home.prepare() {
        tracing::error!(event = "daemon.home", error = %e);
        return Outcome::Exit(1);
    }
    // single instance: an exclusive lock on run/cortexd.pid
    let pid_path = home.pid_file();
    let Ok(pid_file) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&pid_path)
    else {
        return Outcome::Exit(1);
    };
    if pid_file.try_lock().is_err() {
        tracing::info!(event = "daemon.already_running");
        return Outcome::Exit(0);
    }
    let Ok(token) = fresh_token(&home) else {
        return Outcome::Exit(1);
    };
    let uid = cortex_sys::uid();
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    // strict mode: listen first (sealed), open the record after the unlock
    let mut servers = None;
    let mut gate = None;
    if cortex_core::lock::is_strict(home.root()) {
        let Some((uds, tcp, port)) = bind(&home, &opts).await else {
            return Outcome::Exit(1);
        };
        let _ = write_private(&home.api_port(), &port.to_string());
        let sv = Servers::start(uds, tcp, port, axum::Router::new());
        match sealed(&home, &sv, &token, uid, &mut shutdown).await {
            Some(g) => gate = Some(g),
            None => {
                sv.stop().await;
                let _ = std::fs::remove_file(home.socket());
                return Outcome::Exit(0);
            }
        }
        servers = Some(sv);
    }
    let opened = tokio::task::spawn_blocking({
        let h = home.root().to_path_buf();
        let key = gate.as_ref().and_then(|g| g.held_key());
        move || match key {
            Some(mk) => Record::open_with_key(&h, &mk, &KeySource::from_env(), &SystemClock),
            None => Record::open(Some(&h), &KeySource::from_env(), &SystemClock),
        }
    })
    .await;
    let record = match opened {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            tracing::error!(event = "daemon.open", error = %e);
            return Outcome::Exit(1);
        }
        Err(_) => return Outcome::Exit(1),
    };
    // every place discovery and the watchers may look at: `CORTEX_DISCOVERY_HOME` if set (then
    // nothing outside it), never the real home for a development service
    let roots = Roots::from_env();
    tracing::info!(
        event = "daemon.places",
        invented = roots.invented,
        places = roots.paths().len()
    );
    let state = Arc::new(match gate {
        Some(g) => State::with_gate(record, token, uid, roots, g),
        None => State::new(record, token, uid, roots),
    });
    {
        let s = state.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let w = s.db().writer();
            jobs::recover(&w, s.now())
        })
        .await;
    }
    {
        // 04 §12.2: was Record Live on while nobody was watching? Then the gap is written now.
        let s = state.clone();
        let gap = tokio::task::spawn_blocking(move || -> cortex_core::Result<Option<i64>> {
            let mut w = s.db().writer();
            let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let l = Ledger::load(&tx, s.clock())?;
            let gap = live::service_started(&tx, &l)?;
            tx.commit()?;
            Ok(gap)
        })
        .await;
        if let Ok(Ok(Some(seconds))) = gap {
            tracing::warn!(event = "live.gap", reason = "service_down", seconds);
        }
    }
    let servers = match servers {
        Some(sv) => sv,
        None => {
            let Some((uds, tcp, port)) = bind(&home, &opts).await else {
                return Outcome::Exit(1);
            };
            let _ = write_private(&home.api_port(), &port.to_string());
            Servers::start(uds, tcp, port, axum::Router::new())
        }
    };
    let port = servers.port;
    state.set_api_port(port);
    {
        // through the locked handle: on Windows the lock keeps every other handle out (D-104)
        use std::io::{Seek as _, Write as _};
        let text = json!({"pid": std::process::id(), "started_at": state.now(), "version": cortex_core::VERSION, "api_version": 3}).to_string();
        let mut f = &pid_file;
        let _ = f
            .set_len(0)
            .and_then(|()| f.seek(std::io::SeekFrom::Start(0)))
            .and_then(|_| f.write_all(text.as_bytes()));
        let _ = cortex_sys::rights::private_file(&pid_path);
    }
    servers.route(&state, &api::router(state.clone()));
    crate::mcp_host::start(&state);
    // 20 §3.6: the memory-pressure signal of macOS; its handler only passes the level on
    let (pressure_tx, mut pressure_rx) = tokio::sync::mpsc::unbounded_channel();
    if !crate::mem::sys::watch_pressure(move |level| {
        let _ = pressure_tx.send(level);
    }) {
        tracing::warn!(event = "memory.pressure_unavailable");
    }
    {
        let state = state.clone();
        tokio::spawn(async move {
            while let Some(level) = pressure_rx.recv().await {
                let s = state.clone();
                let _ = tokio::task::spawn_blocking(move || s.on_pressure(level)).await;
            }
        });
    }
    tokio::spawn(worker(state.clone()));
    tokio::spawn(idle_release(state.clone()));
    tokio::spawn(seal_timer(state.clone()));
    tokio::spawn(watcher(state.clone()));
    tokio::spawn(heartbeat(state.clone()));
    // p6-b (phase 6, items 20–21): nightly cross-check and Range detection — one marked line
    tokio::spawn(crate::p6b_api::timer(state.clone()));
    tokio::spawn(downloads_watcher(state.clone()));
    tokio::spawn(crate::lock::idle_lock(state.clone()));
    // Pulse (spec 12 §6): the minutely aggregation job, queued once a minute
    tokio::spawn(pulse_timer(state.clone()));
    // ---- phase 6a (p6-a): consolidation timer and the memory proxy (off by default) ----
    tokio::spawn(crate::p6a_api::sleep_timer(state.clone()));
    tokio::spawn(crate::p6a_proxy::start_if_enabled(state.clone()));
    // ---- end phase 6a ----
    // Learn (15 A7): the AnkiConnect-compatible listener, when switched on in the settings
    tokio::spawn(crate::learn_api::ankiconnect_task(state.clone()));
    // spec 22 §6: the quality per task comes with the catalogue of this app version
    {
        let s = state.clone();
        let _ = tokio::task::spawn_blocking(move || crate::builtin_api::refresh_quality(&s)).await;
    }
    // the first read should not pay for the recall index (05 §18.7: the mandatory share's index is
    // held in memory): built once the service is up, in the background (critic round 3: the first
    // read of a session took ~0.5 s). A locked record has nothing to build yet.
    if !state.gate().is_locked() {
        let s = state.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = crate::recall_api::warm(&s) {
                tracing::warn!(event = "recall.warm_failed", error = %e);
            }
        });
    }
    state.emit(
        "service.state",
        json!({"state": if state.gate().is_locked() { "locked" } else { "ready" }}),
    );
    tracing::info!(
        event = "daemon.ready",
        port,
        locked = state.gate().is_locked()
    );
    {
        // what opening, checking and recovering left behind goes back before the service rests
        let s = state.clone();
        let _ = tokio::task::spawn_blocking(move || s.release_memory()).await;
    }
    let outcome = tokio::select! {
        () = shutdown.as_mut() => Outcome::Exit(0),
        () = state.gate().relock.notified() => Outcome::Relock,
        () = state.gate().restart.notified() => Outcome::Exit(RESTART_EXIT),
    };
    tracing::info!(event = "daemon.stopping");
    // spec 22 §4: the helper ends with the service (quit, strict lock)
    state.builtin().stop("service stopping");
    state.emit("service.state", json!({"state": "stopping"}));
    servers.stop().await;
    // pause running jobs so they resume after restart; checkpoint the WAL
    let s = state.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let w = s.db().writer();
        let _ = w.execute("UPDATE jobs SET status = 'queued', lease_owner = NULL, lease_until = NULL WHERE status = 'running'", []);
        let _ = w.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    })
    .await;
    let _ = std::fs::remove_file(home.socket());
    drop(pid_file);
    outcome
}

async fn worker(state: Arc<State>) {
    let owner = format!("cortexd:{}", std::process::id());
    // jobs ran since memory was last given back (20 §3.2: `shrink_memory` after large jobs)
    let mut worked = false;
    loop {
        let s = state.clone();
        let o = owner.clone();
        let job = tokio::task::spawn_blocking(move || {
            let w = s.db().writer();
            // under critical memory pressure background jobs wait (20 §3.6)
            let job = jobs::claim_with(&w, &o, s.now(), s.jobs_held())?;
            // a job of a hub source: the source is `importing` from here on (04 §13.2)
            let source = match &job {
                Some(j) => hub::job_started(&w, j)?,
                None => None,
            };
            Ok::<_, cortex_core::Error>(job.map(|j| (j, source)))
        })
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
        if let Some((_, Some(source))) = &job {
            state.emit(
                "source.state",
                json!({"source_id": source, "status": "importing"}),
            );
        }
        let job = job.map(|(j, _)| j);
        let Some(job) = job else {
            if worked {
                // the queue is empty: what the jobs left in caches and sorts goes back
                worked = false;
                let s = state.clone();
                let _ = tokio::task::spawn_blocking(move || s.release_memory()).await;
            }
            tokio::select! {
                () = state.worker.notified() => {},
                () = tokio::time::sleep(Duration::from_secs(5)) => {},
            }
            continue;
        };
        worked = true;
        let s = state.clone();
        let id = job.id.clone();
        let kind = job.kind.clone();
        state.emit(
            "job.progress",
            json!({"job": id, "type": kind, "progress": 0}),
        );
        let res = tokio::task::spawn_blocking(move || -> cortex_core::Result<serde_json::Value> {
            // the writer's larger cache, for as long as this job runs
            let _work = s.db().work_cache();
            // spec 22: the built-in AI for this job's task, when it is the engine and good enough;
            // else the No-AI way as before. Waiting (memory, battery, CPU) uses up no attempt.
            let builtin = match crate::builtin_api::job_ai(&s, job.kind.as_str()) {
                crate::builtin_api::JobAi::Wait {
                    code,
                    message,
                    retry_ms,
                } => {
                    jobs::defer(&s.db().writer(), &job.id, code, &message, retry_ms, s.now())?;
                    return Ok(json!({"waiting": code}));
                }
                crate::builtin_api::JobAi::Use(p) => Some(p),
                crate::builtin_api::JobAi::None => None,
            };
            let sleeper = cortex_core::llm::call::ThreadSleeper;
            let jitter = cortex_core::llm::call::RandJitter;
            let route = || {
                builtin.as_ref().map(|p| cortex_core::llm::Route {
                    provider: &**p,
                    escalate: None,
                    local_available: true,
                })
            };
            let ai = route().map(|route| cortex_core::lessons::Ai {
                route,
                sleeper: &sleeper,
                jitter: &jitter,
                tz: jiff::tz::TimeZone::system(),
            });
            let model_pass = route().map(|route| cortex_core::classify::ModelPass {
                route,
                sleeper: &sleeper,
                jitter: &jitter,
                tz: jiff::tz::TimeZone::system(),
            });
            match job.kind.as_str() {
                // spec 22 §3: the model download the person started, and the benchmark
                "model_download" => crate::builtin_api::run_download_job(&s, &job),
                "builtin_bench" => crate::builtin_api::run_bench_job(&s, &job),
                "import_source" => {
                    let st = run::run_backlog(s.db(), s.clock(), &job.id)?;
                    // 04 S10: new records get their chunks next (one queued chunk job at a time)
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
                    }
                    Ok(json!({"new": st.new, "duplicates": st.duplicates}))
                }
                "import_path" => {
                    // a file, ZIP or folder through the importer registry (04 §1.2); a job of a hub
                    // source also moves that source to its end state
                    let end = hub::run_import_job(s.db(), s.clock(), &job)?;
                    if end.stored {
                        let w = s.db().writer();
                        jobs::enqueue(
                            &w,
                            "chunk",
                            &json!({}),
                            jobs::prio::CHUNK,
                            Some("chunk"),
                            s.now(),
                        )?;
                    }
                    Ok(end.result)
                }
                "chunk" => {
                    // batches of 500 records, the writer is free between them
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let mut total = cortex_core::chunks::ChunkStats::default();
                    loop {
                        let st = {
                            let w = s.db().writer();
                            cortex_core::chunks::chunk_pending(&w, &tok, 500)?
                        };
                        total.records += st.records;
                        total.chunks += st.chunks;
                        total.skipped_short += st.skipped_short;
                        total.remaining = st.remaining;
                        if st.remaining == 0 || st.records == 0 {
                            break;
                        }
                    }
                    let v = serde_json::to_value(total).unwrap_or_default();
                    let w = s.db().writer();
                    jobs::done(&w, &job.id, &v, s.now())?;
                    // S11: new chunks get their vectors. Without a provider the job waits as
                    // `blocked` (nothing leaves the Mac, nothing is computed); one job at a time.
                    let embed = jobs::enqueue(
                        &w,
                        "embed",
                        &json!({}),
                        cortex_core::embed::PRIORITY,
                        Some("embed"),
                        s.now(),
                    )?;
                    // an embed job that already waits for a provider will not run again for these
                    // chunks: the steps after it (rules, keywords, lexicon) must not wait with it
                    if jobs::get(&w, &embed)?.status == "blocked" {
                        cortex_core::classify::enqueue(&w, s.now())?;
                    }
                    Ok(v)
                }
                "embed" | "reembed" => {
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let provider = {
                        let w = s.db().writer();
                        cortex_core::embed::provider_from_settings(&w)?
                    };
                    let v = cortex_core::embed::run_job(
                        s.db(),
                        s.clock(),
                        &job.id,
                        provider.as_deref(),
                        &tok,
                    )?;
                    // J1 follows the vectors (05 §1.1). Without a provider the embed job waits as
                    // `blocked` and classification still runs on rules and keywords; only an embed
                    // job that will retry by itself holds it back.
                    let w = s.db().writer();
                    if jobs::get(&w, &job.id)?.status != "retry_wait" {
                        cortex_core::classify::enqueue(&w, s.now())?;
                    }
                    Ok(v)
                }
                "classify" => {
                    // rules, centroids and keywords; the model pass needs a provider the owner
                    // has chosen and is not wired here yet
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let v = cortex_core::classify::run_job(
                        s.db(),
                        s.clock(),
                        &job.id,
                        &tok,
                        model_pass.as_ref(),
                    )?;
                    // J2, J5, J7 and J8 follow classification (05 §1.1); one queued job of each kind
                    let w = s.db().writer();
                    // a session that just ended goes on at its own priority (05 §1.1, 07 §3.7)
                    crate::hooks_api::follow_session_chain(&w, &job, &v, s.now())?;
                    jobs::enqueue(
                        &w,
                        "detect_lessons",
                        &json!({}),
                        cortex_core::lessons::PRIORITY,
                        Some("detect_lessons"),
                        s.now(),
                    )?;
                    jobs::enqueue(
                        &w,
                        "extract_conv",
                        &json!({}),
                        cortex_core::facts::PRIORITY,
                        Some("extract_conv"),
                        s.now(),
                    )?;
                    cortex_core::prefs::enqueue(&w, s.now())?;
                    cortex_core::directions::enqueue_directions(&w, s.now())?;
                    jobs::enqueue(
                        &w,
                        cortex_core::folders::STEP,
                        &json!({}),
                        cortex_core::folders::PRIORITY,
                        Some(cortex_core::folders::STEP),
                        s.now(),
                    )?;
                    // spec 19 §1: fields (Range) follow classification
                    cortex_core::range::enqueue(&w, s.now())?;
                    Ok(v)
                }
                "classify_fields" => {
                    // spec 19 §1: 1–3 fields per record; No-AI path (keywords, centroids, conversation)
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    cortex_core::range::run_job(
                        s.db(),
                        s.clock(),
                        &job.id,
                        &cortex_core::range::Deps::no_ai(&tok),
                    )
                }
                "assign_folders" => {
                    // 05 J11 / §17.2: folders from the stored vectors (No-AI fallback without them)
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let deps = cortex_core::folders::Deps {
                        tokens: &tok,
                        ai: None,
                    };
                    cortex_core::folders::run_assign_job(s.db(), s.clock(), &job.id, &deps)
                }
                "run_schema" => {
                    // 05 §17.5: only when the person starts it; a large run waits for the yes
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let deps = cortex_core::folders::Deps {
                        tokens: &tok,
                        ai: None,
                    };
                    cortex_core::schemas::run_schema_job(s.db(), s.clock(), &job.id, &deps)
                }
                "extract_conv" | "resolve_entities" | "reconcile_facts" => {
                    // 05 J2 → J3 → J4: entities and facts, their resolution, contradictions. No
                    // language model in the service yet: the No-AI way (rules, patterns, Inbox).
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let embedder = {
                        let w = s.db().writer();
                        cortex_core::embed::provider_from_settings(&w)?
                    };
                    let deps = cortex_core::facts::Deps {
                        tokens: &tok,
                        ai: ai.as_ref(),
                        embedder: embedder.as_deref(),
                    };
                    let (v, next) = match job.kind.as_str() {
                        "extract_conv" => {
                            let v = cortex_core::facts::run_extract_job(
                                s.db(),
                                s.clock(),
                                &job.id,
                                &deps,
                            )?;
                            let found = v["entities"].as_u64().unwrap_or(0)
                                + v["facts"].as_u64().unwrap_or(0);
                            (v, (found > 0).then_some("resolve_entities"))
                        }
                        "resolve_entities" => (
                            cortex_core::facts::run_resolve_job(s.db(), s.clock(), &job.id, &deps)?,
                            Some("reconcile_facts"),
                        ),
                        _ => (
                            cortex_core::facts::run_reconcile_job(
                                s.db(),
                                s.clock(),
                                &job.id,
                                &deps,
                            )?,
                            None,
                        ),
                    };
                    if let Some(kind) = next {
                        let w = s.db().writer();
                        jobs::enqueue(
                            &w,
                            kind,
                            &json!({}),
                            cortex_core::facts::PRIORITY,
                            Some(kind),
                            s.now(),
                        )?;
                    }
                    Ok(v)
                }
                "write_notes" => {
                    // 05 J10: notes from what the memory holds, with evidence; the vault in the
                    // record folder unless the person chose another place
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let vault = {
                        let w = s.db().writer();
                        cortex_core::notes::vault::configured(&w)?
                    }
                    .unwrap_or_else(|| s.home().root().join("vault"));
                    let deps = cortex_core::notes::Deps {
                        tokens: &tok,
                        ai: ai.as_ref(),
                        vault: Some(&vault),
                    };
                    cortex_core::notes::run_job(s.db(), s.clock(), &job.id, &deps)
                }
                "extract_prefs_decisions" | "extract_directions" | "detect_outcomes" => {
                    // 05 J7, J8, J9: preferences and decisions, directions and dead ends, outcomes
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let embedder = {
                        let w = s.db().writer();
                        cortex_core::embed::provider_from_settings(&w)?
                    };
                    let deps = cortex_core::lessons::Deps {
                        tokens: &tok,
                        ai: ai.as_ref(),
                        embedder: embedder.as_deref(),
                    };
                    match job.kind.as_str() {
                        "extract_prefs_decisions" => {
                            cortex_core::prefs::run_job(s.db(), s.clock(), &job.id, &deps)
                        }
                        "extract_directions" => {
                            let v = cortex_core::directions::run_directions_job(
                                s.db(),
                                s.clock(),
                                &job.id,
                                &deps,
                            )?;
                            cortex_core::directions::enqueue_outcomes(&s.db().writer(), s.now())?;
                            Ok(v)
                        }
                        _ => cortex_core::directions::run_outcomes_job(
                            s.db(),
                            s.clock(),
                            &job.id,
                            &deps,
                        ),
                    }
                }
                "detect_lessons" => {
                    // 05 J5: signals, correction moments, lesson candidates. No language model is
                    // wired into the service yet (`ai: None`): every moment goes the No-AI way
                    // (template lesson, confidence <= 0.4, "unreviewed"). A local embedding
                    // provider, if set, lets repeated instructions be found by meaning too.
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let embedder = {
                        let w = s.db().writer();
                        cortex_core::embed::provider_from_settings(&w)?
                    };
                    let deps = cortex_core::lessons::Deps {
                        tokens: &tok,
                        ai: ai.as_ref(),
                        embedder: embedder.as_deref(),
                    };
                    let v =
                        cortex_core::lessons::run_detect_job(s.db(), s.clock(), &job.id, &deps)?;
                    crate::hooks_api::follow_session_chain(&s.db().writer(), &job, &v, s.now())?;
                    // J6 follows when there is something to merge (one queued merge job at a time)
                    if v["candidates"].as_u64().unwrap_or(0) > 0 {
                        let w = s.db().writer();
                        jobs::enqueue(
                            &w,
                            "merge_lessons",
                            &json!({}),
                            cortex_core::lessons::PRIORITY,
                            Some("merge_lessons"),
                            s.now(),
                        )?;
                    }
                    Ok(v)
                }
                "merge_lessons" => {
                    // 05 J6: every candidate becomes a new lesson or joins one.
                    let tok = cortex_core::ingest::chunk::Cl100k::new()?;
                    let embedder = {
                        let w = s.db().writer();
                        cortex_core::embed::provider_from_settings(&w)?
                    };
                    let deps = cortex_core::lessons::Deps {
                        tokens: &tok,
                        ai: ai.as_ref(),
                        embedder: embedder.as_deref(),
                    };
                    let v = cortex_core::lessons::run_merge_job(s.db(), s.clock(), &job.id, &deps)?;
                    // a new or reworded lesson has a pending chunk: the embed job gives it its vector
                    if v["created"].as_u64().unwrap_or(0) + v["joined"].as_u64().unwrap_or(0) > 0 {
                        let w = s.db().writer();
                        jobs::enqueue(
                            &w,
                            "embed",
                            &json!({}),
                            cortex_core::embed::PRIORITY,
                            Some("embed"),
                            s.now(),
                        )?;
                    }
                    // 05 §9.5: "Your AI broke a known rule" — one event per lesson for the banner
                    for lesson in v["violated"].as_array().into_iter().flatten() {
                        s.emit("lesson.violated", json!({"lesson": lesson}));
                    }
                    cortex_core::notes::enqueue(&s.db().writer(), s.now())?;
                    Ok(v)
                }
                "apply_exclusion" => {
                    let p = cortex_core::exclude::run_apply_job(s.db(), s.clock(), &job.id)?;
                    Ok(serde_json::to_value(p).unwrap_or_default())
                }
                "not_mine" => cortex_core::not_mine::run_job(s.db(), s.clock(), &job.id),
                // ---- Pulse (spec 12 §6): the minutely aggregate, queued by `pulse_timer` ----
                "pulse_minutely" => {
                    let r = cortex_core::pulse::minutely::run(s.db(), s.now())?;
                    let v = serde_json::to_value(&r).unwrap_or_default();
                    jobs::done(&s.db().writer(), &job.id, &v, s.now())?;
                    Ok(v)
                }
                // ---- end Pulse ----
                "stamp_block" => {
                    let day = job
                        .payload
                        .get("day")
                        .and_then(|d| d.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let w = s.db().writer();
                    let r = cortex_core::stamp::stamp_block(
                        &w,
                        &cortex_core::stamp::HttpNet,
                        s.clock(),
                        &day,
                        false,
                    )?;
                    if r.confirmed.is_empty() && r.pending.is_empty() && !r.failed.is_empty() {
                        jobs::fail(
                            &w,
                            &job.id,
                            jobs::ErrorKind::Transient,
                            "E_STAMP_OFFLINE",
                            "no stamping service answered",
                            None,
                            s.now(),
                        )?;
                    } else {
                        jobs::done(
                            &w,
                            &job.id,
                            &serde_json::to_value(&r).unwrap_or_default(),
                            s.now(),
                        )?;
                    }
                    Ok(serde_json::to_value(r).unwrap_or_default())
                }
                other => {
                    let w = s.db().writer();
                    jobs::fail(
                        &w,
                        &job.id,
                        jobs::ErrorKind::Permanent,
                        "E_UNKNOWN_JOB",
                        &format!("unknown job type {other}"),
                        None,
                        s.now(),
                    )?;
                    Ok(json!({}))
                }
            }
        })
        .await;
        let failed = !matches!(res, Ok(Ok(_)));
        match res {
            Ok(Ok(v)) => state.emit("job.done", json!({"job": id, "type": kind, "result": v})),
            Ok(Err(e)) => {
                tracing::warn!(event = "job.failed", job = %id, error_kind = "core", code = %crate::error::ApiError::from(e).code);
                let s = state.clone();
                let jid = id.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let w = s.db().writer();
                    jobs::fail(
                        &w,
                        &jid,
                        jobs::ErrorKind::Transient,
                        "E_JOB",
                        "the job stopped with an error",
                        None,
                        s.now(),
                    )
                })
                .await;
                state.emit("job.failed", json!({"job": id, "type": kind}));
            }
            Err(_) => state.emit("job.failed", json!({"job": id, "type": kind})),
        }
        // the hub source of the job: its state after the job ran, stopped or failed
        if kind == "import_source" || kind == "import_path" {
            let s = state.clone();
            let jid = id.clone();
            let end = tokio::task::spawn_blocking(move || {
                let w = s.db().writer();
                hub::job_ended(&w, &jid, s.now())
            })
            .await;
            if let Ok(Ok(Some((source, status)))) = end {
                state.emit(
                    "source.state",
                    json!({"source_id": source, "status": status, "failed": failed}),
                );
                state.live_changed();
            }
        }
    }
}

/// 20 §3.2 "give free pages back after load peaks": once requests have been answered and three
/// seconds pass without a new one, the page caches of the free connections and the allocator's
/// free pages go back. Under steady requests the same happens once a minute, so a service that is
/// always asked a little never keeps the memory of its busiest moment.
async fn idle_release(state: Arc<State>) {
    let mut seen = state.requests();
    let mut busy = false;
    let mut busy_ticks = 0u32;
    loop {
        tokio::time::sleep(Duration::from_secs(3)).await;
        // spec 22 §4: the built-in AI's helper ends 60 s after its last request
        let s = state.clone();
        let _ = tokio::task::spawn_blocking(move || s.builtin().reap_idle()).await;
        // the recall encoder goes a minute after the last recall (20 §3.2), its pages with it
        if cortex_core::recall::tokens::shared().release_idle(cortex_core::recall::tokens::IDLE) {
            let s = state.clone();
            let _ = tokio::task::spawn_blocking(move || s.release_memory()).await;
        }
        let now = state.requests();
        let quiet = now == seen;
        if !quiet {
            seen = now;
            busy = true;
            busy_ticks += 1;
        }
        if busy && (quiet || busy_ticks >= 20) {
            busy = false;
            busy_ticks = 0;
            let s = state.clone();
            let _ = tokio::task::spawn_blocking(move || s.release_memory()).await;
        }
    }
}

/// Seal at local midnight + 5 s, at start and after sleep (06 §2.3): checking every 30 s covers all.
async fn seal_timer(state: Arc<State>) {
    loop {
        let s = state.clone();
        let _ = tokio::task::spawn_blocking(move || s.seal_due()).await;
        state.wake_worker();
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

// ---- Pulse (spec 12 §6) ----
/// Queue the minutely aggregation of Pulse two seconds after every full minute (one job waits at
/// most: the job is deduplicated). The job brings `pulse_minutely` up to the last full minute.
async fn pulse_timer(state: Arc<State>) {
    loop {
        let s = state.clone();
        let queued = tokio::task::spawn_blocking(move || {
            cortex_core::pulse::minutely::enqueue(&s.db().writer(), s.now())
        })
        .await;
        if let Ok(Err(e)) = queued {
            tracing::warn!(event = "pulse.enqueue_failed", error = %e);
        }
        state.wake_worker();
        let now = state.now();
        let next = (now.div_euclid(60_000) + 1) * 60_000 + 2_000 - now;
        tokio::time::sleep(Duration::from_millis(u64::try_from(next).unwrap_or(60_000))).await;
    }
}
// ---- end Pulse ----

/// Once a minute (04 §12.2, §13.2, §14.1): the heartbeat, the check for low disk space, sources put
/// off whose time is up, export requests that waited 14 days.
async fn heartbeat(state: Arc<State>) {
    loop {
        let s = state.clone();
        let res = tokio::task::spawn_blocking(move || -> cortex_core::Result<_> {
            use cortex_core::live::Disk as _;
            let free = live::DfDisk.free_bytes(s.home().root());
            let mut w = s.db().writer();
            let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let l = Ledger::load(&tx, s.clock())?;
            live::beat(&tx, s.now())?;
            let disk = live::disk_check(&tx, &l, free)?;
            let back = hub::tick(&tx, s.now())?;
            let expired = downloads::expire(&tx, s.now())?;
            // spec 24 §5: on the check date (ledger time zone) "Did it hold?" waits in the Inbox
            let due = cortex_core::directions::predict::ask_due(&tx, &l)?;
            if !due.is_empty() {
                tracing::info!(event = "predictions.due", cards = due.len());
            }
            // 02 §7.3 rule 3: loaded web pages live 30 days unless taken into the Reader
            let purged = cortex_core::research::purge_cache(&tx, s.now())?;
            if purged > 0 {
                tracing::info!(event = "research.cache_purged", pages = purged);
            }
            tx.commit()?;
            Ok((disk, back, expired))
        })
        .await;
        if let Ok(Ok((disk, back, expired))) = res {
            if let Some(change) = disk {
                tracing::warn!(event = "live.low_disk", change = ?change);
                state.emit("live.state", json!({"low_disk": change}));
                state.live_changed();
            }
            for id in back {
                state.emit(
                    "source.state",
                    json!({"source_id": id, "status": "discovered"}),
                );
            }
            for id in expired {
                state.emit("export.expired", json!({"request": id}));
            }
        }
        tokio::time::sleep(Duration::from_millis(
            u64::try_from(live::HEARTBEAT_MS).unwrap_or(60_000),
        ))
        .await;
    }
}

/// The Downloads watcher (04 §14.3): looks at the Downloads folder every three seconds, and only
/// while an export request is open or `watch_downloads` is on.
async fn downloads_watcher(state: Arc<State>) {
    if state.roots().downloads.is_none() {
        return;
    }
    loop {
        let s = state.clone();
        let armed = tokio::task::spawn_blocking(move || downloads::armed(&*s.db().reader()?))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        if !armed {
            tokio::select! {
                () = state.hub.notified() => {},
                () = tokio::time::sleep(Duration::from_secs(60)) => {},
            }
            continue;
        }
        let s = state.clone();
        if let Ok(Ok(got)) = tokio::task::spawn_blocking(move || s.poll_downloads()).await {
            crate::hub_api::emit_arrivals(&state, &got);
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// May the watcher read the Claude Code folder right now: Record Live records, and the hub has not
/// said otherwise about this source (04 §12.1)?
async fn may_tail(state: &Arc<State>, root: &Path) -> bool {
    let s = state.clone();
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || -> cortex_core::Result<bool> {
        let r = s.db().reader()?;
        Ok(live::is_recording(&r)? && hub::may_watch(&r, "claude_code", &root)?)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(false)
}

/// Record Live watcher (04 §12.3): FSEvents through `notify`, 500 ms debounce per file, plus a
/// reconciliation scan every 5 minutes and at every switch-on.
async fn watcher(state: Arc<State>) {
    let Some(root) = state.roots().agent("claude_code").map(Path::to_path_buf) else {
        return;
    };
    loop {
        let on = may_tail(&state, &root).await;
        if !on || !root.is_dir() {
            tokio::select! {
                () = state.live.notified() => {},
                () = tokio::time::sleep(Duration::from_secs(30)) => {},
            }
            continue;
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
        let mut w = match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                for p in ev.paths {
                    let _ = tx.send(p);
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(event = "watch.failed", error = %e);
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
        };
        use notify::Watcher;
        if w.watch(&root, notify::RecursiveMode::Recursive).is_err() {
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        }
        tail_all(&state, &root).await;
        let mut scan = tokio::time::interval(Duration::from_secs(300));
        loop {
            tokio::select! {
                Some(p) = rx.recv() => {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    let mut set = std::collections::BTreeSet::from([p]);
                    while let Ok(p) = rx.try_recv() { set.insert(p); }
                    if !may_tail(&state, &root).await { break; }
                    for p in set {
                        let jsonl = p.extension().is_some_and(|x| x == "jsonl");
                        let memory = p.extension().is_some_and(|x| x == "md") && p.parent().and_then(|x| x.file_name()).is_some_and(|n| n == "memory");
                        if (jsonl || memory) && p.is_file() && !p.components().any(|c| c.as_os_str() == "tool-results") {
                            tail_one(&state, &root, &p).await;
                        }
                    }
                }
                _ = scan.tick() => {
                    if !may_tail(&state, &root).await { break; }
                    tail_all(&state, &root).await;
                }
                () = state.live.notified() => break,
            }
        }
        drop(w);
    }
}

async fn tail_one(state: &Arc<State>, root: &Path, file: &Path) {
    let s = state.clone();
    let (r, f) = (root.to_path_buf(), file.to_path_buf());
    let res = tokio::task::spawn_blocking(move || run::tail_file(s.db(), s.clock(), &r, &f)).await;
    if let Ok(Ok(st)) = res {
        if st.new + st.versions > 0 {
            // live records get their chunks too (04 S10)
            let s = state.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let w = s.db().writer();
                jobs::enqueue(
                    &w,
                    "chunk",
                    &json!({}),
                    jobs::prio::CHUNK,
                    Some("chunk"),
                    s.now(),
                )
            })
            .await;
            state.emit(
                "records.added",
                json!({"ids": st.ids, "source": "claude_code", "live": true}),
            );
        }
    }
}

async fn tail_all(state: &Arc<State>, root: &Path) {
    let files = cortex_core::ingest::claude_code::list_files(root);
    for f in files {
        tail_one(state, root, &f).await;
    }
}
