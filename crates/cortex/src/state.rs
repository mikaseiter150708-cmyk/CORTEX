//! Shared daemon state: the record, the clock, the event bus with replay (07 §1.4), event
//! tickets, and wake-ups for the background workers.

use crate::mem::sys::Level;
use cortex_core::cache::Caches;
use cortex_core::clock::{Clock, SystemClock};
use cortex_core::db::Db;
use cortex_core::discover::Roots;
use cortex_core::downloads::Watcher;
use cortex_core::ledger::Ledger;
use cortex_core::paths::Home;
use cortex_core::Record;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU16, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use tokio::sync::{broadcast, Notify};

/// Events kept for reconnects: at most this many …
const RING_EVENTS: usize = 1000;
/// … and at most this many bytes (20 §3.2: limits in bytes, not only in entries).
const RING_BYTES: usize = 1024 * 1024;

/// Rough size of a JSON value in memory.
fn weight(v: &Value) -> usize {
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => 16,
        Value::String(s) => 24 + s.len(),
        Value::Array(a) => 24 + a.iter().map(weight).sum::<usize>(),
        Value::Object(o) => {
            24 + o
                .iter()
                .map(|(k, v)| 24 + k.len() + weight(v))
                .sum::<usize>()
        }
    }
}

/// The events kept for reconnects, with their size.
#[derive(Default)]
struct Ring {
    events: VecDeque<(Event, usize)>,
    bytes: usize,
}

/// One event of the bus.
#[derive(Debug, Clone)]
pub struct Event {
    /// Monotonic id.
    pub id: u64,
    /// `records.added`, `job.progress`, `seal.block`, …
    pub kind: &'static str,
    /// JSON payload (ids and counts only).
    pub data: Value,
}

/// The daemon's state.
pub struct State {
    record: Record,
    clock: SystemClock,
    token: String,
    uid: u32,
    port: AtomicU16,
    next_event: AtomicU64,
    ring: Mutex<Ring>,
    bus: broadcast::Sender<Event>,
    tickets: Mutex<HashMap<String, i64>>,
    /// Wakes the job worker.
    pub worker: Notify,
    /// Wakes the live watcher after Record Live changed.
    pub live: Notify,
    /// Wakes the Downloads watcher after an export was requested or `watch_downloads` changed.
    pub hub: Notify,
    roots: Roots,
    downloads: Mutex<Watcher>,
    caches: Caches,
    /// The caches of the tutorial's demo record (08 §5.17), apart from the person's: switching to the
    /// tutorial and back leaves the person's index and recent results warm (critic round 3: the first
    /// read after leaving the tutorial took 475–501 ms, its index built again)
    tutorial_caches: Caches,
    /// The last memory-pressure level macOS reported (0 normal, 1 warn, 2 critical).
    pressure: AtomicU8,
    /// Requests answered since the start (the idle timer gives memory back after a busy spell).
    requests: AtomicU64,
    /// The lock (06 §6, 21 §5).
    gate: std::sync::Arc<crate::lock::Gate>,
    /// The MCP server (07 §2), made on first use.
    mcp: std::sync::OnceLock<std::sync::Arc<cortex_mcp::Mcp<State>>>,
    /// Where approval panels go (`crate::mcp_host::start`).
    mcp_asks: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<Value>>,
    /// Who is calling (spec 23 §2).
    callers: crate::caller::Callers,
    /// Open Touch-ID challenges of the app (spec 23 §3).
    proofs: crate::la_proof::Proofs,
    app_nonces: crate::app_trust::Nonces,
    /// The tutorial's demo record (08 §5.17): while it runs, `db()` and `home()` are its.
    tutorial: crate::tutorial::Tutorial,
    /// The built-in AI (spec 22): its helper process, started only by a job that needs it.
    builtin: crate::builtin_api::Builtin,
}

impl State {
    /// New state around an opened record. `roots` names every place on this Mac that discovery and
    /// the watchers may look at (04 §S0, §12.3, §14.3); nothing else is ever looked at.
    pub fn new(record: Record, token: String, uid: u32, roots: Roots) -> Self {
        let gate = crate::lock::Gate::new(
            record.home.root(),
            record.keys.clone(),
            SystemClock.now_ms(),
        );
        Self::with_gate(record, token, uid, roots, std::sync::Arc::new(gate))
    }
    /// New state with a gate that already exists (strict mode: the gate of the sealed service,
    /// which holds the master key of the unlock).
    pub fn with_gate(
        record: Record,
        token: String,
        uid: u32,
        roots: Roots,
        gate: std::sync::Arc<crate::lock::Gate>,
    ) -> Self {
        let (bus, _) = broadcast::channel(4096);
        let callers = crate::caller::Callers::for_record(record.home.root());
        let s = Self {
            record,
            clock: SystemClock,
            token,
            uid,
            port: AtomicU16::new(0),
            next_event: AtomicU64::new(1),
            ring: Mutex::new(Ring::default()),
            bus,
            tickets: Mutex::new(HashMap::new()),
            worker: Notify::new(),
            live: Notify::new(),
            hub: Notify::new(),
            roots,
            downloads: Mutex::new(Watcher::new()),
            caches: Caches::default(),
            tutorial_caches: Caches::default(),
            pressure: AtomicU8::new(0),
            requests: AtomicU64::new(0),
            gate,
            mcp: std::sync::OnceLock::new(),
            mcp_asks: std::sync::OnceLock::new(),
            callers,
            proofs: crate::la_proof::Proofs::default(),
            app_nonces: crate::app_trust::Nonces::default(),
            tutorial: crate::tutorial::Tutorial::default(),
            builtin: crate::builtin_api::Builtin::default(),
        };
        // the helper file pinned with the app (unsigned build, D-109)
        if let Ok(r) = s.db().reader() {
            let pin = cortex_core::db::get_setting(&r, crate::app_trust::HELPER_SETTING)
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(str::to_string));
            s.builtin.set_helper_pin(pin);
        }
        s
    }
    /// The built-in AI (spec 22).
    pub fn builtin(&self) -> &crate::builtin_api::Builtin {
        &self.builtin
    }
    /// Where the built-in AI's model files lie (spec 22 §3): `<home>/models` of the record the
    /// service opened (never the tutorial's), `.dev-home/models` in development.
    pub fn models_dir(&self) -> std::path::PathBuf {
        self.record.home.models()
    }
    /// The caller detection (spec 23 §2).
    pub fn callers(&self) -> &crate::caller::Callers {
        &self.callers
    }
    /// The open Touch-ID challenges (spec 23 §3).
    pub fn proofs(&self) -> &crate::la_proof::Proofs {
        &self.proofs
    }

    /// The nonces of the app's per-request proof (D-109).
    pub fn app_nonces(&self) -> &crate::app_trust::Nonces {
        &self.app_nonces
    }
    /// The cell of the MCP server (`crate::mcp_host::server`).
    pub fn mcp_cell(&self) -> &std::sync::OnceLock<std::sync::Arc<cortex_mcp::Mcp<State>>> {
        &self.mcp
    }
    /// Where approval panels go.
    pub fn mcp_asks(&self) -> &std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<Value>> {
        &self.mcp_asks
    }
    /// The lock.
    pub fn gate(&self) -> &crate::lock::Gate {
        &self.gate
    }
    /// A request arrived.
    pub fn touch(&self) {
        self.requests.fetch_add(1, Ordering::Relaxed);
    }
    /// Requests since the start.
    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }
    /// The caches of the service, each with a fixed limit in bytes (20 §3.2).
    #[allow(
        dead_code,
        reason = "filled by recall and project recognition (05) once they are built; the limits and the reaction to memory pressure exist first"
    )]
    pub fn caches(&self) -> &Caches {
        if self.tutorial.is_on() {
            &self.tutorial_caches
        } else {
            &self.caches
        }
    }
    /// The memory-pressure level macOS reported last.
    pub fn pressure(&self) -> Level {
        match self.pressure.load(Ordering::Relaxed) {
            2 => Level::Critical,
            1 => Level::Warn,
            _ => Level::Normal,
        }
    }
    /// Background jobs wait while the pressure is critical (20 §3.6).
    pub fn jobs_held(&self) -> bool {
        self.pressure() == Level::Critical
    }
    /// Give back what is not needed right now: page caches and prepared statements of every free
    /// connection, then the allocator's free pages. Returns the bytes the allocator released.
    pub fn release_memory(&self) -> u64 {
        self.db().shrink_memory();
        // the recall encoder goes after a minute without a recall (20 §3.2)
        cortex_core::recall::tokens::shared().release_idle(cortex_core::recall::tokens::IDLE);
        crate::mem::sys::release_free_memory()
    }
    /// The memory-pressure signal (20 §3.6). "warn": the caches are emptied, `SQLite` shrinks, the
    /// idle read connections close, free pages go back. "critical": background jobs also wait
    /// until the level drops. The window is told through the event `memory.pressure`.
    pub fn on_pressure(&self, level: Level) -> Value {
        let me = i32::try_from(std::process::id()).unwrap_or(0);
        let before = crate::mem::sys::footprint(me).unwrap_or(0);
        self.pressure.store(
            match level {
                Level::Normal => 0,
                Level::Warn => 1,
                Level::Critical => 2,
            },
            Ordering::Relaxed,
        );
        let mut caches = 0;
        let mut released = 0;
        if level != Level::Normal {
            // spec 22 §4: the built-in AI's helper ends at once at `warn` or higher
            self.builtin.stop("memory pressure");
            caches = self.caches.clear() + self.tutorial_caches.clear();
            cortex_core::recall::tokens::shared().release();
            self.db().close_idle_readers();
            released = self.release_memory();
        }
        let after = crate::mem::sys::footprint(me).unwrap_or(0);
        tracing::info!(
            event = "memory.pressure",
            level = level.name(),
            caches_bytes = caches,
            released_bytes = released,
            footprint_before = before,
            footprint_after = after
        );
        let out = serde_json::json!({
            "level": level.name(),
            "jobs_held": self.jobs_held(),
            "caches_bytes": caches,
            "released_bytes": released,
            "footprint_before": before,
            "footprint_after": after,
        });
        self.emit(
            "memory.pressure",
            serde_json::json!({"level": level.name(), "jobs_held": self.jobs_held()}),
        );
        // jobs that waited go on
        self.wake_worker();
        out
    }
    /// What the service itself holds (20 §3.7): `SQLite`, the heap, the caches, the event ring.
    pub fn memory(&self) -> Value {
        let (in_use, allocated) = crate::mem::sys::heap();
        let (ring_events, ring_bytes) = self
            .ring
            .lock()
            .map(|r| (r.events.len(), r.bytes))
            .unwrap_or_default();
        serde_json::json!({
            "sqlite": self.db().memory(),
            "heap_in_use_bytes": in_use,
            "heap_allocated_bytes": allocated,
            "caches": self.caches.stats(),
            "event_ring": {"events": ring_events, "bytes": ring_bytes, "limit_bytes": RING_BYTES},
            "pressure": self.pressure().name(),
            "jobs_held": self.jobs_held(),
            // the system allocator; in its space-saving mode freed pages go back to the system
            "allocator_space_saving": std::env::var(crate::mem::ALLOCATOR_SWITCH)
                .is_ok_and(|v| v == "1"),
        })
    }
    /// The places discovery and the watchers may look at.
    pub fn roots(&self) -> &Roots {
        &self.roots
    }
    /// One look of the Downloads watcher (04 §14.3). Looks at nothing unless a request is open or
    /// `watch_downloads` is on.
    pub fn poll_downloads(&self) -> cortex_core::Result<Vec<cortex_core::downloads::Arrival>> {
        if !cortex_core::downloads::armed(&*self.db().reader()?)? {
            return Ok(Vec::new());
        }
        let mut w = self
            .downloads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        w.poll(self.db(), self.clock(), &self.roots)
    }
    /// A request or the Downloads setting changed.
    pub fn hub_changed(&self) {
        self.hub.notify_one();
    }
    /// Database.
    pub fn db(&self) -> &Db {
        match self.tutorial.active() {
            Some(t) => &t.db,
            None => &self.record.db,
        }
    }
    /// Folder.
    pub fn home(&self) -> &Home {
        match self.tutorial.active() {
            Some(t) => &t.home,
            None => &self.record.home,
        }
    }
    /// The tutorial (08 §5.17).
    pub fn tutorial(&self) -> &crate::tutorial::Tutorial {
        &self.tutorial
    }
    /// Starts the tutorial: the demo record beside the person's, made on first use.
    pub fn start_tutorial(&self) -> cortex_core::Result<()> {
        self.tutorial
            .start(self.record.home.root(), &self.record.keys, &self.clock)?;
        // a fresh demo record: nothing of an earlier run may answer; the person's caches stay
        let _ = self.tutorial_caches.clear();
        Ok(())
    }
    /// Ends the tutorial: back to the person's record.
    pub fn stop_tutorial(&self) {
        self.tutorial.stop();
        // the demo record's caches go; the person's were not touched while it ran
        let _ = self.tutorial_caches.clear();
    }
    /// Clock.
    pub fn clock(&self) -> &dyn Clock {
        &self.clock
    }
    /// Now, ms.
    pub fn now(&self) -> i64 {
        self.clock.now_ms()
    }
    /// App token.
    pub fn token(&self) -> &str {
        &self.token
    }
    /// Our uid.
    pub fn uid(&self) -> u32 {
        self.uid
    }
    /// Bound API port.
    pub fn api_port(&self) -> u16 {
        self.port.load(Ordering::Relaxed)
    }
    /// Remember the bound port.
    pub fn set_api_port(&self, p: u16) {
        self.port.store(p, Ordering::Relaxed);
    }
    /// Publish an event (kept for reconnects in a ring of 1,000 events and at most 1 MB; the
    /// newest event is always kept).
    pub fn emit(&self, kind: &'static str, data: Value) {
        let e = Event {
            id: self.next_event.fetch_add(1, Ordering::Relaxed),
            kind,
            data,
        };
        if let Ok(mut r) = self.ring.lock() {
            let size = 64 + weight(&e.data);
            r.bytes += size;
            r.events.push_back((e.clone(), size));
            while r.events.len() > RING_EVENTS || (r.bytes > RING_BYTES && r.events.len() > 1) {
                if let Some((_, gone)) = r.events.pop_front() {
                    r.bytes -= gone;
                }
            }
        }
        let _ = self.bus.send(e);
    }
    /// Events after `id`.
    pub fn events_since(&self, id: u64) -> Vec<Event> {
        if id == 0 {
            return Vec::new();
        }
        self.ring
            .lock()
            .map(|r| {
                r.events
                    .iter()
                    .filter(|(e, _)| e.id > id)
                    .map(|(e, _)| e.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
    /// Subscribe to the bus.
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.bus.subscribe()
    }
    /// A one-time event ticket valid for 60 s.
    pub fn new_ticket(&self) -> String {
        use rand::RngCore;
        let mut b = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut b);
        let t = hex::encode(b);
        if let Ok(mut m) = self.tickets.lock() {
            let now = self.now();
            m.retain(|_, exp| *exp > now);
            m.insert(t.clone(), now + 60_000);
        }
        t
    }
    /// Use a ticket (once).
    pub fn take_ticket(&self, t: &str) -> bool {
        let now = self.now();
        self.tickets
            .lock()
            .ok()
            .and_then(|mut m| m.remove(t))
            .is_some_and(|exp| exp > now)
    }
    /// Wake the job worker.
    pub fn wake_worker(&self) {
        self.worker.notify_one();
    }
    /// Record Live changed.
    pub fn live_changed(&self) {
        self.live.notify_one();
    }
    /// Seal every open past day; schedule stamping with jitter when it is on (06 §4.5).
    pub fn seal_due(&self) -> cortex_core::Result<Vec<String>> {
        let mut w = self.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, self.clock())?;
        let days = l.seal_due(&tx)?;
        let stamping = cortex_core::stamp::settings(&tx)?.enabled;
        for d in &days {
            if stamping {
                use rand::Rng;
                let jitter = rand::thread_rng().gen_range(60_000..=1_800_000);
                let id = cortex_core::jobs::enqueue(
                    &tx,
                    "stamp_block",
                    &serde_json::json!({"day": d}),
                    50,
                    Some(&format!("stamp:{d}")),
                    self.now(),
                )?;
                tx.execute(
                    "UPDATE jobs SET status = 'retry_wait', next_run_at = ?2 WHERE id = ?1",
                    rusqlite::params![id, self.now() + jitter],
                )?;
            }
        }
        tx.commit()?;
        drop(w);
        for d in &days {
            self.emit("seal.block", serde_json::json!({"block": d}));
        }
        Ok(days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cortex_core::keys::KeySource;
    use std::sync::Arc;

    fn state() -> (tempfile::TempDir, State) {
        let dir = tempfile::tempdir().unwrap();
        let record = Record::open(
            Some(&dir.path().join("rec")),
            &KeySource::File,
            &SystemClock,
        )
        .unwrap();
        (dir, State::new(record, "t".repeat(64), 0, Roots::none()))
    }

    fn fill(s: &State) -> usize {
        s.caches().memory.insert(
            "les_1",
            Arc::new(serde_json::json!({"rule": "ask first"})),
            4_000,
        );
        s.caches().query_embeddings.insert(
            "what did we decide",
            Arc::from(vec![0.25f32; 384]),
            384 * 4,
        );
        s.caches()
            .projects
            .insert("/work/app", Arc::from("prj_1"), 5);
        s.caches().stats().iter().map(|c| c.used_bytes).sum()
    }

    #[test]
    fn warn_empties_the_caches_and_closes_idle_readers_but_jobs_go_on() {
        let (_dir, s) = state();
        let held = fill(&s);
        assert!(held > 5_000);
        drop(s.db().reader().unwrap());
        assert_eq!(s.db().memory().readers_open, 1);

        let out = s.on_pressure(Level::Warn);
        assert_eq!(out["level"], "warn");
        assert_eq!(out["caches_bytes"], held);
        assert_eq!(out["jobs_held"], false);
        assert!(s.caches().stats().iter().all(|c| c.used_bytes == 0));
        assert_eq!(s.db().memory().readers_open, 0);
        assert_eq!(s.pressure(), Level::Warn);
        assert!(!s.jobs_held());
        // the record still answers: a reader is opened again on demand
        let n: i64 = s
            .db()
            .reader()
            .unwrap()
            .query_row("SELECT count(*) FROM ledger_entries", [], |r| r.get(0))
            .unwrap();
        assert!(n >= 1);
    }

    #[test]
    fn critical_also_holds_background_jobs_until_the_level_drops() {
        let (_dir, s) = state();
        let job = {
            let w = s.db().writer();
            cortex_core::jobs::enqueue(
                &w,
                "chunk",
                &serde_json::json!({}),
                cortex_core::jobs::prio::CHUNK,
                Some("chunk"),
                s.now(),
            )
            .unwrap()
        };
        fill(&s);
        let out = s.on_pressure(Level::Critical);
        assert_eq!(out["jobs_held"], true);
        assert!(s.jobs_held());
        assert!(s.caches().stats().iter().all(|c| c.used_bytes == 0));
        let claim = |s: &State| {
            let w = s.db().writer();
            cortex_core::jobs::claim_with(&w, "test", s.now(), s.jobs_held()).unwrap()
        };
        assert!(
            claim(&s).is_none(),
            "a background job ran under critical pressure"
        );
        // nothing was written about the wait: the job is still queued
        assert_eq!(
            cortex_core::jobs::status(&s.db().writer(), &job).unwrap(),
            "queued"
        );

        // back to "warn": only "critical" holds jobs
        s.on_pressure(Level::Warn);
        assert!(!s.jobs_held());
        assert_eq!(claim(&s).map(|j| j.id), Some(job));

        s.on_pressure(Level::Normal);
        assert_eq!(s.pressure(), Level::Normal);
    }

    #[test]
    fn the_window_is_told_about_every_change_of_the_level() {
        let (_dir, s) = state();
        s.emit("service.state", serde_json::json!({"state": "ready"}));
        s.on_pressure(Level::Critical);
        s.on_pressure(Level::Normal);
        let seen: Vec<(&str, Value)> = s
            .events_since(1)
            .into_iter()
            .map(|e| (e.kind, e.data))
            .collect();
        assert_eq!(
            seen,
            vec![
                (
                    "memory.pressure",
                    serde_json::json!({"level": "critical", "jobs_held": true})
                ),
                (
                    "memory.pressure",
                    serde_json::json!({"level": "normal", "jobs_held": false})
                ),
            ]
        );
    }

    #[test]
    fn the_event_ring_is_bounded_in_events_and_in_bytes() {
        let (_dir, s) = state();
        for i in 0..1_500 {
            s.emit("job.progress", serde_json::json!({"job": i}));
        }
        let all = s.events_since(1);
        assert_eq!(all.len(), 1_000);
        assert_eq!(all.last().unwrap().id, 1_500);

        // forty events of 100 KB each: only as many as fit into 1 MB stay, the newest always
        let ids: Vec<String> = (0..4_000).map(|i| format!("rec_{i:026}")).collect();
        for _ in 0..40 {
            s.emit("records.added", serde_json::json!({"ids": ids}));
        }
        let m = s.memory();
        let bytes = m["event_ring"]["bytes"].as_u64().unwrap();
        assert!(bytes <= 1024 * 1024, "ring holds {bytes} bytes");
        let kept = s.events_since(1);
        assert!(
            kept.len() < 12 && !kept.is_empty(),
            "{} events kept",
            kept.len()
        );
        assert_eq!(kept.last().unwrap().id, 1_540);

        // one event larger than the whole limit is still delivered to a client that reconnects
        let huge: Vec<String> = (0..60_000).map(|i| format!("rec_{i:026}")).collect();
        s.emit("records.added", serde_json::json!({"ids": huge}));
        let kept = s.events_since(1);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, 1_541);
    }

    #[test]
    fn the_service_reports_what_it_holds() {
        let (_dir, s) = state();
        fill(&s);
        let m = s.memory();
        assert_eq!(m["pressure"], "normal");
        assert_eq!(m["sqlite"]["cache_limit_bytes"], 4 * 1024 * 1024);
        assert!(m["sqlite"]["sqlite_bytes"].as_u64().unwrap() > 0);
        let caches = m["caches"].as_array().unwrap();
        assert_eq!(caches.len(), 4);
        assert_eq!(caches[0]["name"], "memory");
        assert_eq!(caches[0]["limit_bytes"], 20 * 1024 * 1024);
        assert!(caches[0]["used_bytes"].as_u64().unwrap() >= 4_000);
    }
}
