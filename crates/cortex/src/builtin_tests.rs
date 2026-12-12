//! The built-in AI (spec 22), the acceptance tests of §10 that need the service: `t22_NN_…` maps
//! 1:1 to test NN of the spec's list. Tests 3, 9 and 12 have their helper side in
//! `crates/cortex-llm/tests/helper.rs`; tests 4, 5, 6 and 12 their core side in
//! `crates/cortex-core/tests/builtin.rs`; the app's side of 1, 13 and 16 is in
//! `app/src/onboarding/OnboardingScreen.test.tsx` and `app/src/settings/builtin.test.ts`.
//!
//! The service runs on an invented record (the harness of the spec-23 tests). The helper is the
//! debug `cortex-llm` with its scripted stand-in engine; "installed" models are sparse files of the
//! catalogue's size with their check mark — no model is downloaded, no network is used: the
//! download runs against a stand-in [`models::Fetch`] that counts its requests.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code"
)]

use crate::builtin_api::{self, JobAi, Load};
use crate::sec23_tests::{start, Req, Service};
use crate::sec23b_tests::{fake_app, refused, run, window};
use cortex_core::llm::builtin::Memory;
use cortex_core::models::{self, Entry, Fetch, Opened};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A classify answer for the first handle, valid for the step's schema.
const CLASSIFY_REPLY: &str = r#"{"items":[{"r":"r1","kind":"decision","kind_conf":0.9,"space":null,"space_conf":0.5,"project":null,"project_conf":0.5,"lang":"en","importance":0.5}]}"#;

struct Roomy;
impl Memory for Roomy {
    fn free(&self) -> Option<u64> {
        Some(64 << 30)
    }
    fn under_pressure(&self) -> bool {
        false
    }
}

struct Tight;
impl Memory for Tight {
    fn free(&self) -> Option<u64> {
        Some(1 << 30)
    }
    fn under_pressure(&self) -> bool {
        false
    }
}

fn calm() -> Load {
    Load {
        battery: Some(90),
        on_power: true,
        cpu_other: 0.1,
    }
}

/// The debug helper of this workspace (`<target>/debug/cortex-llm`; `cargo test --workspace`
/// builds it, it is the binary of `crates/cortex-llm`).
fn helper_bin() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"),
        PathBuf::from,
    );
    let p = target.join("debug").join("cortex-llm");
    assert!(
        p.is_file(),
        "{} is missing: `cargo build -p cortex-llm` (cargo test --workspace builds it)",
        p.display()
    );
    p
}

/// The smallest model of the catalogue.
fn small() -> &'static Entry {
    models::catalog()
        .models
        .iter()
        .min_by_key(|e| e.size_bytes)
        .expect("the catalogue has models")
}

/// "Install" `e`: a sparse file of its size and the mark that its SHA-256 was checked.
fn install(s: &Service, e: &Entry) {
    let dir = s.state.models_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let f = std::fs::File::create(models::path_of(&dir, e)).unwrap();
    f.set_len(e.size_bytes).unwrap();
    std::fs::write(dir.join(format!("{}.verified", e.file)), &e.sha256).unwrap();
    assert!(models::is_installed(&dir, e));
}

/// The built-in AI chosen with `e`, every task allowed, the stand-in helper answering `reply`.
fn choose(s: &Service, e: &Entry, reply: &str) {
    let w = s.state.db().writer();
    let now = s.state.now();
    for (k, v) in [
        ("memory.mode", json!("local")),
        ("memory.local_engine", json!("builtin")),
        ("memory.builtin.model", json!(e.name)),
        ("memory.builtin.tier", json!(e.tier.as_str())),
    ] {
        cortex_core::db::set_setting(&w, k, &v, now).unwrap();
    }
    let all: serde_json::Map<String, Value> = models::TASKS
        .iter()
        .map(|t| ((*t).to_string(), json!({"quality": "full"})))
        .collect();
    cortex_core::db::set_setting(&w, "memory.builtin.quality", &Value::Object(all), now).unwrap();
    cortex_core::llm::builtin::ensure_account(&w, now).unwrap();
    drop(w);
    s.state.builtin().set_program(
        helper_bin(),
        vec!["--test-engine".into()],
        vec![("CORTEX_LLM_TEST_REPLY".into(), reply.into())],
    );
    s.state.builtin().set_memory(Arc::new(Roomy));
}

/// Serves `data` from an offset; counts requests; may end the body early once.
struct Stand {
    data: Vec<u8>,
    cut_at: Mutex<Option<usize>>,
    calls: AtomicUsize,
}

impl Stand {
    fn new(data: Vec<u8>, cut_at: Option<usize>) -> Self {
        Self {
            data,
            cut_at: Mutex::new(cut_at),
            calls: AtomicUsize::new(0),
        }
    }
}

impl Fetch for Stand {
    fn open(&self, url: &str, from: u64) -> Result<Opened, String> {
        assert!(models::allowed_url(url), "{url}");
        self.calls.fetch_add(1, Ordering::SeqCst);
        let from = usize::try_from(from).unwrap();
        let end = self
            .cut_at
            .lock()
            .unwrap()
            .take()
            .unwrap_or(self.data.len());
        Ok(Opened {
            status: if from > 0 { 206 } else { 200 },
            total: Some(u64::try_from(self.data.len()).unwrap()),
            body: Box::new(std::io::Cursor::new(self.data[from..end].to_vec())),
        })
    }
}

/// A catalogue entry with a small file of known bytes (what the stand-in serves).
fn tiny(data: &[u8]) -> Entry {
    let mut e = small().clone();
    e.sha256 = hex::encode(Sha256::digest(data));
    e.size_bytes = u64::try_from(data.len()).unwrap();
    e
}

fn download_job(s: &Service, e: &Entry) -> cortex_core::jobs::Job {
    let w = s.state.db().writer();
    let id = cortex_core::jobs::enqueue(
        &w,
        builtin_api::DOWNLOAD_JOB,
        &json!({"model": e.name}),
        1,
        None,
        s.state.now(),
    )
    .unwrap();
    w.execute("UPDATE jobs SET status = 'running' WHERE id = ?1", [&id])
        .unwrap();
    cortex_core::jobs::get(&w, &id).unwrap()
}

fn job_status(s: &Service, id: &str) -> (String, Option<String>) {
    let w = s.state.db().writer();
    let j = cortex_core::jobs::get(&w, id).unwrap();
    let code: Option<String> = w
        .query_row("SELECT error_code FROM jobs WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap();
    (j.status, code)
}

/// Spec 22 test 1: a fresh Apple-silicon Mac without a subscription is recommended the built-in AI;
/// the download shows its progress, can be interrupted and goes on from where it stopped, and its
/// SHA-256 is checked; afterwards CORTEX organises the record on this Mac with no network at all —
/// the stand-in host gets no request after the download, the helper runs in its sandbox.
#[test]
fn t22_01_fresh_apple_silicon_mac_without_subscription() {
    let s = start();
    let (st, b) = window(&s, "GET", "/api/builtin", &Value::Null);
    assert_eq!(st, 200, "{b}");
    assert_eq!(b["offer"]["offered"], "yes", "{b}");
    assert_eq!(
        b["subscription_found"], false,
        "recommended: no subscription or key"
    );
    assert!(b["choices"].as_array().is_some_and(|c| !c.is_empty()));
    // the download: interrupted at a third, then resumed, then checked
    let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let e = tiny(&data);
    let host = Stand::new(data.clone(), Some(1_000_000));
    let job = download_job(&s, &e);
    let v = builtin_api::run_download_entry(&s.state, &job, &e, &host).unwrap();
    assert_eq!(v["paused"], 1_000_000, "{v}");
    let (status, code) = job_status(&s, &job.id);
    assert_eq!(
        (status.as_str(), code.as_deref()),
        ("retry_wait", Some("E_INTERRUPTED"))
    );
    let detail = cortex_core::jobs::get(&s.state.db().writer(), &job.id)
        .unwrap()
        .progress_detail;
    assert_eq!(detail["total"], 3_000_000, "progress with size: {detail}");
    s.state
        .db()
        .writer()
        .execute(
            "UPDATE jobs SET status = 'running' WHERE id = ?1",
            [&job.id],
        )
        .unwrap();
    let v = builtin_api::run_download_entry(&s.state, &job, &e, &host).unwrap();
    assert_eq!(v["installed"], true, "{v}");
    let dir = s.state.models_dir();
    assert_eq!(std::fs::read(models::path_of(&dir, &e)).unwrap(), data);
    assert!(models::is_excluded_from_backup(&models::path_of(&dir, &e)));
    let fetched = host.calls.load(Ordering::SeqCst);
    assert_eq!(fetched, 2, "one request, one resume");
    // now the record is organised on this Mac (the shipped entry, installed like the tiny one)
    let m = small();
    install(&s, m);
    choose(&s, m, CLASSIFY_REPLY);
    let JobAi::Use(p) = builtin_api::job_ai_with(&s.state, "classify", &calm) else {
        panic!("the built-in AI does the sorting");
    };
    let tok = cortex_core::ingest::chunk::Cl100k::new().unwrap();
    let (sleeper, jitter) = (
        cortex_core::llm::call::ThreadSleeper,
        cortex_core::llm::call::RandJitter,
    );
    let pass = cortex_core::classify::ModelPass {
        route: cortex_core::llm::Route {
            provider: &*p,
            escalate: None,
            local_available: true,
        },
        sleeper: &sleeper,
        jitter: &jitter,
        tz: jiff::tz::TimeZone::UTC,
    };
    let id = {
        let w = s.state.db().writer();
        cortex_core::jobs::enqueue(&w, "classify", &json!({}), 1, None, s.state.now()).unwrap()
    };
    let v = cortex_core::classify::run_job(s.state.db(), s.state.clock(), &id, &tok, Some(&pass))
        .unwrap();
    assert_eq!(v["mode"], "local", "{v}");
    assert_eq!(v["failed"], 0, "{v}");
    if v["model_calls"].as_u64().unwrap_or(0) > 0 {
        assert!(v["answered"].as_u64().unwrap_or(0) > 0, "{v}");
    }
    // the helper answers from its sandbox: a network attempt fails there
    let (blocked, _) = p.helper().probe_network(9).unwrap();
    assert!(blocked);
    assert_eq!(
        host.calls.load(Ordering::SeqCst),
        fetched,
        "no network after the download"
    );
    p.helper().stop("test");
}

/// Spec 22 test 2: without the person's click nothing is fetched — the window's token, an agent or
/// a script cannot start a download (the route needs the signed app and a Touch-ID proof); with the
/// proof only a job is queued, and only that job ever fetches. A wrong hash deletes the file and
/// says so.
#[test]
fn t22_02_no_download_without_a_click() {
    let s = start();
    let e = small();
    let jobs = || -> i64 {
        s.state
            .db()
            .writer()
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE type = 'model_download'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    for path in ["/api/builtin", "/api/status", "/api/settings"] {
        let (st, _) = window(&s, "GET", path, &Value::Null);
        assert_eq!(st, 200, "{path}");
    }
    assert_eq!(jobs(), 0, "reading never queues a download");
    let body = json!({"model": e.name});
    let (st, b) = window(&s, "POST", "/api/builtin/download", &body);
    assert!(
        refused(st),
        "the window's token is no click in the app: {st} {b}"
    );
    assert_eq!(jobs(), 0);
    let mut with = body.clone();
    with["la_proof"] = json!("SIGN_REQUEST");
    let a = run(
        &s,
        fake_app(
            &s,
            &[
                Req::new("POST", "/api/la/key", Some(json!({"public_key": "SELF"}))),
                Req::new("POST", "/api/builtin/download", Some(with)),
            ],
        ),
    );
    assert_eq!(a.status[1], 200, "{}", a.body[1]);
    assert_eq!(jobs(), 1, "the click queues exactly one job");
    // only the download job fetches: the service's code names the real fetch nowhere else
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/builtin_api.rs"),
    )
    .unwrap();
    assert_eq!(src.matches("models::UreqFetch").count(), 1);
    // a wrong hash: deleted and reported
    let data = vec![3u8; 500_000];
    let mut bad = tiny(&data);
    bad.sha256 = "00".repeat(32);
    let host = Stand::new(data, None);
    let job = download_job(&s, &bad);
    let v = builtin_api::run_download_entry(&s.state, &job, &bad, &host).unwrap();
    assert_eq!(v["hash_mismatch"], true);
    assert_eq!(
        job_status(&s, &job.id),
        ("failed".into(), Some("E_HASH".into()))
    );
    let dir = s.state.models_dir();
    assert!(!models::path_of(&dir, &bad).exists());
    assert_eq!(models::partial(&dir, &bad), 0);
}

/// Spec 22 test 7: without a job no `cortex-llm` runs — the service starts, answers, shows the
/// built-in AI's page, and no helper exists (0 MB; the background budget of 45 MB is measured by
/// `scripts/ramcheck.mjs`, scenario `background`).
#[test]
fn t22_07_ram_without_a_job() {
    let s = start();
    let m = small();
    install(&s, m);
    choose(&s, m, "{}");
    for path in ["/api/builtin", "/api/status", "/api/memory"] {
        assert_eq!(window(&s, "GET", path, &Value::Null).0, 200);
    }
    // no provider was even made, so no process was started (other tests of this binary run helpers
    // of their own services at the same time; the ramcheck scenario `background` sees the process
    // list of a real service)
    assert!(s.state.builtin().helper_state().is_none());
    let (_, b) = window(&s, "GET", "/api/status", &Value::Null);
    assert_eq!(b["builtin_running"], false);
}

/// Spec 22 test 8: the scenario `builtin_job` of `scripts/ramcheck.mjs` holds the budget — peak
/// over the rest value ≤ model file + 350 MB, and 70 s after the end no helper and the rest value
/// again; its measured row is in docs/RAM.md.
#[test]
fn t22_08_ram_with_a_job() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = std::fs::read_to_string(root.join("scripts/ramcheck.mjs")).unwrap();
    assert!(script.contains("scenarios.builtin_job"));
    assert!(script.contains("BUILTIN_EXTRA_MB = 350"));
    assert!(script.contains("BUILTIN_GONE_S = 70"));
    let ram = std::fs::read_to_string(root.join("docs/RAM.md")).unwrap();
    let row = ram
        .lines()
        .find(|l| l.contains("Built-in AI working"))
        .expect("a measured builtin_job row in docs/RAM.md");
    assert!(row.contains("pass"), "{row}");
}

/// Spec 22 test 9 (the service's side): a job waits with "Waiting for memory" while too little is
/// free; at a pressure warning the service ends a running helper within 2 s.
#[test]
fn t22_09_memory_pressure_and_waiting_for_memory() {
    let s = start();
    let m = small();
    install(&s, m);
    choose(&s, m, CLASSIFY_REPLY);
    s.state.builtin().set_memory(Arc::new(Tight));
    match builtin_api::job_ai_with(&s.state, "classify", &calm) {
        JobAi::Wait { code, message, .. } => {
            assert_eq!(code, "E_WAIT_MEMORY");
            assert!(message.starts_with("Waiting for memory"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    s.state.builtin().set_memory(Arc::new(Roomy));
    let JobAi::Use(p) = builtin_api::job_ai_with(&s.state, "classify", &calm) else {
        panic!("enough memory now");
    };
    p.helper().ensure().unwrap();
    let pid = p.helper().pid().unwrap();
    let t = Instant::now();
    s.state.on_pressure(crate::mem::sys::Level::Warn);
    while alive(pid) && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!alive(pid), "still running 2 s after the warning");
    s.state.on_pressure(crate::mem::sys::Level::Normal);
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .map(|o| {
            let st = String::from_utf8_lossy(&o.stdout).trim().to_string();
            !st.is_empty() && !st.starts_with('Z')
        })
        .unwrap_or(false)
}

/// Spec 22 test 10: while a job runs and the window is not fluid (below 55 fps) the built-in AI is
/// throttled measurably — a pause before each request — and lets go again once the window is fluid.
/// (60 fps of the brain at rest on the M1 8 GB is measured on that device; see docs/BUILTIN_AI.md.)
#[test]
fn t22_10_window_stays_fluid() {
    let s = start();
    let m = small();
    install(&s, m);
    choose(&s, m, CLASSIFY_REPLY);
    let JobAi::Use(p) = builtin_api::job_ai_with(&s.state, "classify", &calm) else {
        panic!("built-in");
    };
    let n = std::cell::Cell::new(0u32);
    let call = || {
        // a new text each time: the answer cache must not stand in for the model
        n.set(n.get() + 1);
        let schema = cortex_core::classify::prompt::schema().unwrap();
        let records = [cortex_core::llm::payload::SourceRecord::derived(
            &format!("rec_{}", n.get()),
            "user",
            &format!("we decided on the harbour gauge, step {}", n.get()),
            cortex_core::llm::AiAccess::All,
        )];
        let conn = s.state.db().writer();
        let tok = cortex_core::ingest::chunk::Cl100k::new().unwrap();
        let llm = cortex_core::llm::Llm {
            conn: &conn,
            clock: s.state.clock(),
            tok: &tok,
            sleeper: &cortex_core::llm::call::ThreadSleeper,
            jitter: &cortex_core::llm::call::RandJitter,
            tz: jiff::tz::TimeZone::UTC,
        };
        let route = cortex_core::llm::Route {
            provider: &*p,
            escalate: None,
            local_available: true,
        };
        let spec =
            cortex_core::llm::CallSpec::new("classify", "t.v1", "t.v1", "Sort.", &schema, &records);
        let out = llm.call(&spec, &route).unwrap();
        assert!(
            matches!(out, cortex_core::llm::Outcome::Answered(_)),
            "{out:?}"
        );
    };
    call(); // started and warm
    let t = Instant::now();
    call();
    let fluid = t.elapsed();
    assert_eq!(
        window(&s, "POST", "/api/builtin/frames", &json!({"fps": 41.0})).0,
        200
    );
    let pause = s.state.builtin().pause_ms();
    assert_eq!(pause, builtin_api::PAUSE_MIN_MS);
    let t = Instant::now();
    call();
    let slowed = t.elapsed();
    assert!(
        slowed >= (fluid + Duration::from_millis(pause)).saturating_sub(Duration::from_millis(20)),
        "{slowed:?} vs {fluid:?}"
    );
    // a still stuttering window doubles it, a fluid one lets go
    assert_eq!(
        s.state.builtin().frames(40.0),
        2 * builtin_api::PAUSE_MIN_MS
    );
    assert_eq!(
        s.state.builtin().frames(56.0),
        2 * builtin_api::PAUSE_MIN_MS,
        "in between: kept"
    );
    assert_eq!(s.state.builtin().frames(60.0), builtin_api::PAUSE_MIN_MS);
    assert_eq!(s.state.builtin().frames(60.0), 0);
    p.helper().stop("test");
}

/// Spec 22 test 11: under 30 % battery off the power adapter, or with other programs' CPU load
/// above 70 %, the job pauses (05 §2.4) — it waits without using up an attempt.
#[test]
fn t22_11_battery_and_cpu() {
    let low = |on_power: bool| Load {
        battery: Some(25),
        on_power,
        cpu_other: 0.1,
    };
    assert_eq!(
        builtin_api::throttle(&low(false)).unwrap().0,
        "E_WAIT_BATTERY"
    );
    assert!(builtin_api::throttle(&low(true)).is_none(), "charging");
    assert!(builtin_api::throttle(&Load {
        battery: Some(31),
        on_power: false,
        cpu_other: 0.1
    })
    .is_none());
    assert!(builtin_api::throttle(&Load {
        battery: None,
        on_power: true,
        cpu_other: 0.2
    })
    .is_none());
    let busy = Load {
        battery: None,
        on_power: true,
        cpu_other: 0.75,
    };
    assert_eq!(builtin_api::throttle(&busy).unwrap().0, "E_WAIT_CPU");
    assert_eq!(
        builtin_api::parse_pmset(
            "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t27%; discharging; 2:10 remaining present: true"
        ),
        (Some(27), false)
    );
    assert_eq!(
        builtin_api::parse_pmset(
            "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t84%; charging;"
        ),
        (Some(84), true)
    );
    // in the service: the job waits, its attempts stay
    let s = start();
    let m = small();
    install(&s, m);
    choose(&s, m, CLASSIFY_REPLY);
    let JobAi::Wait { code, retry_ms, .. } =
        builtin_api::job_ai_with(&s.state, "classify", &|| low(false))
    else {
        panic!("paused");
    };
    assert_eq!(code, "E_WAIT_BATTERY");
    let w = s.state.db().writer();
    let id =
        cortex_core::jobs::enqueue(&w, "classify", &json!({}), 1, None, s.state.now()).unwrap();
    cortex_core::jobs::defer(&w, &id, code, "paused", retry_ms, s.state.now()).unwrap();
    let (status, attempts): (String, i64) = w
        .query_row(
            "SELECT status, attempts FROM jobs WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((status.as_str(), attempts), ("retry_wait", 0));
}

/// Spec 22 test 13: an Intel Mac is not offered the built-in AI, with the sentence of §1.
#[test]
fn t22_13_intel() {
    match models::offer(16 << 30, false) {
        models::Offer::No { reason } => assert_eq!(
            reason,
            "Built-in AI needs Apple silicon. Use a subscription, Ollama or No AI."
        ),
        other @ models::Offer::Yes { .. } => panic!("{other:?}"),
    }
    // and an Apple-silicon Mac is never offered a tier above its memory (spec 22 §2)
    if let models::Offer::Yes { choices, .. } = models::offer(8 << 30, true) {
        for c in choices {
            assert_eq!(models::entry(&c).unwrap().tier, models::Tier::Small, "{c}");
        }
    }
}

/// Spec 22 test 14: with `local_engine = ollama` everything is as before — the built-in AI is not
/// asked, the steps get no built-in provider (the Ollama tests of the core run unchanged in the
/// gate).
#[test]
fn t22_14_ollama_stays() {
    let s = start();
    let m = small();
    install(&s, m);
    choose(&s, m, CLASSIFY_REPLY);
    assert!(matches!(
        builtin_api::job_ai_with(&s.state, "classify", &calm),
        JobAi::Use(_)
    ));
    let (st, b) = window(
        &s,
        "PUT",
        "/api/settings/memory.local_engine",
        &json!({"value": "ollama"}),
    );
    assert_eq!(st, 200, "{b}");
    assert!(matches!(
        builtin_api::job_ai_with(&s.state, "classify", &calm),
        JobAi::None
    ));
    assert!(builtin_api::chosen(&s.state.db().reader().unwrap())
        .unwrap()
        .is_none());
    let (_, b) = window(&s, "GET", "/api/builtin", &Value::Null);
    assert_eq!(b["engine"], "ollama");
}

/// Spec 22 test 15: removing the model frees its space; CORTEX then runs the No-AI way until a
/// model is there again.
#[test]
fn t22_15_remove_model() {
    let s = start();
    let m = small();
    install(&s, m);
    choose(&s, m, CLASSIFY_REPLY);
    let dir = s.state.models_dir();
    let (st, b) = window(
        &s,
        "DELETE",
        &format!("/api/builtin/models/{}", m.name),
        &Value::Null,
    );
    assert_eq!(st, 200, "{b}");
    assert!(b["freed_bytes"].as_u64().unwrap() >= m.size_bytes);
    assert!(!models::path_of(&dir, m).exists());
    assert!(!models::is_installed(&dir, m));
    assert!(matches!(
        builtin_api::job_ai_with(&s.state, "classify", &calm),
        JobAi::None
    ));
    let (_, b) = window(&s, "GET", "/api/builtin", &Value::Null);
    assert_eq!(b["model"], Value::Null);
    assert!(b["quality_lines"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l.as_str().unwrap().contains("No-AI method")));
}

/// Spec 22 test 16: the model's and the runtime's licence with the notice they ask for, in the
/// catalogue and in what Settings → About → Licenses reads.
#[test]
fn t22_16_licence() {
    let c = models::catalog();
    assert_eq!(c.runtime.license, "MIT");
    assert!(c.runtime.notice.contains("ggml authors"));
    assert!(c.runtime.license_url.starts_with("https://"));
    for e in &c.models {
        assert!(
            ["Apache-2.0", "MIT"].contains(&e.license.as_str()),
            "{}: {} (another licence needs a decision, spec 22 §2)",
            e.name,
            e.license
        );
        assert!(e.license_url.starts_with("https://"), "{}", e.name);
        assert!(
            e.notice
                .contains(&e.license.replace("-2.0", " License 2.0"))
                || e.notice.contains(&e.license),
            "{}",
            e.name
        );
        assert!(
            e.url.contains(&e.revision),
            "{}: the file is pinned to its revision",
            e.name
        );
        assert_eq!(e.sha256.len(), 64, "{}", e.name);
        assert!(models::allowed_url(&e.url));
    }
    let s = start();
    let m = small();
    install(&s, m);
    let (_, b) = window(&s, "GET", "/api/builtin", &Value::Null);
    assert_eq!(b["runtime"]["license"], "MIT");
    let mine = b["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == m.name)
        .unwrap();
    assert_eq!(mine["installed"], true);
    assert_eq!(mine["license"], m.license);
    assert_eq!(mine["notice"], m.notice);
}

/// "Change model" lists the whole catalogue (spec 22 §1, §2): every model with whether this Mac may
/// run it, the models measured and not taken with a reason, and each tier without a model of its
/// own — never only the one in use.
#[test]
fn change_model_lists_the_whole_catalogue() {
    let s = start();
    let (_, b) = window(&s, "GET", "/api/builtin", &Value::Null);
    let c = &b["catalogue"];
    let cat = models::catalog();
    assert_eq!(
        c["models"].as_array().map(Vec::len),
        Some(cat.models.len()),
        "{c}"
    );
    for m in c["models"].as_array().unwrap() {
        assert!(m["allowed"].is_boolean(), "{m}");
        assert!(m["size"].is_string(), "{m}");
    }
    assert!(["small", "medium", "large"].contains(&c["this_tier"].as_str().unwrap()));
    let not = c["not_offered"].as_array().unwrap();
    assert!(
        !not.is_empty(),
        "the measured and rejected models are listed"
    );
    for n in not {
        assert!(n["reason"].as_str().is_some_and(|r| r.len() > 20), "{n}");
        assert!(
            models::entry(n["name"].as_str().unwrap()).is_none(),
            "a model not taken is not in the catalogue: {n}"
        );
    }
    // every tier has a model or a sentence why not
    for t in [
        models::Tier::Small,
        models::Tier::Medium,
        models::Tier::Large,
    ] {
        let has_model = cat.models.iter().any(|e| e.tier == t);
        let explained = cat.empty_tiers.iter().any(|e| e.tier == t);
        let served_below = cat.models.iter().any(|e| e.tier < t);
        assert!(
            has_model || explained || served_below,
            "{}: no model and no sentence",
            t.as_str()
        );
    }
    assert!(cat
        .empty_tiers
        .iter()
        .all(|e| !cat.models.iter().any(|m| m.tier == e.tier)));
}

/// The person's Ask (the window's `POST /api/ask` and a notebook's chat share the gate) runs on the
/// built-in model when it is the engine and Ask met its threshold, through `llm::call` with the
/// product's call shape (`recall::ask::call_shape`, provider `builtin`); a busy Mac makes it wait,
/// and the No-AI answer says why; with Ask on the No-AI method no model is asked at all.
#[test]
fn the_persons_ask_runs_on_the_builtin_model_under_the_job_gates() {
    use cortex_core::recall::ask::AskRequest;
    let s = start();
    let e = small();
    install(&s, e);
    choose(
        &s,
        e,
        r#"{"answer":"You chose Tauri instead of Electron for the desktop app [1]."}"#,
    );
    let req = AskRequest {
        question: "Why did we choose Tauri instead of Electron?".into(),
        ..AskRequest::default()
    };
    // another program keeps the processor busy: the model would answer but waits (05 §2.4)
    let busy = || Load {
        battery: Some(90),
        on_power: true,
        cpu_other: 0.95,
    };
    let res = crate::recall_api::ask_with(&s.state, &req, &busy).unwrap();
    assert_eq!(res.answer.mode, "extractive", "{:?}", res.answer);
    assert!(
        res.answer
            .refused
            .as_deref()
            .is_some_and(|r| r.contains("processor busy")),
        "{:?}",
        res.answer.refused
    );
    assert!(s
        .state
        .builtin()
        .helper_state()
        .is_none_or(|h| h.pid.is_none()));
    // calm: the built-in model answers, cited
    let res = crate::recall_api::ask_with(&s.state, &req, &calm).unwrap();
    assert_eq!(res.answer.mode, "generative", "{:?}", res.answer);
    assert!(res.answer.model.is_some());
    assert!(res.answer.answer.contains("Tauri"), "{}", res.answer.answer);
    assert_eq!(res.answer.citations.len(), 1, "{:?}", res.answer.citations);
    assert!(res.answer.refused.is_none());
    let calls: i64 = s
        .state
        .db()
        .writer()
        .query_row(
            "SELECT count(*) FROM ai_usage u JOIN ai_accounts a ON a.id = u.account_id \
             WHERE u.step = 'ask' AND a.provider = ?1",
            [cortex_core::llm::builtin::NAME],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        calls >= 1,
        "the call went through llm::call on the builtin account"
    );
    // Ask below its threshold (spec 22 §6): the No-AI way, and no model is asked
    {
        let w = s.state.db().writer();
        let mut q = cortex_core::db::get_setting(&w, "memory.builtin.quality")
            .unwrap()
            .unwrap();
        q["ask"] = json!({"quality": "no_ai"});
        cortex_core::db::set_setting(&w, "memory.builtin.quality", &q, s.state.now()).unwrap();
    }
    let res = crate::recall_api::ask_with(&s.state, &req, &calm).unwrap();
    assert_eq!(res.answer.mode, "extractive");
    assert!(res.answer.model.is_none());
    assert!(res.answer.refused.is_none());
    s.state.builtin().stop("test end");
}

/// A notebook's studio outputs run on the built-in model under the same gates as Ask (D-081): the
/// model writes the quiz with quotes that stand in the source; a busy Mac makes it wait and the
/// output says it was laid out by rules and why. (The source holds a few sentences, so the strict
/// rules of D-090 find content phrases to ask about.)
#[test]
fn notebook_outputs_run_on_the_builtin_model_or_say_why_not() {
    let s = start();
    let e = small();
    install(&s, e);
    let nb = {
        let w = s.state.db().writer();
        let note = cortex_core::ids::new_id("note");
        w.execute(
            "INSERT INTO notes(id, title, slug, body_md, origin, created_at, updated_at, created_by) \
             VALUES (?1, 'Sync decision', 'sync-decision', ?2, 'human', 1, 1, 'test')",
            rusqlite::params![
                note,
                "We will not use Postgres for the sync server. SQLite is enough for the sync server. \
                 The relay keeps the changes of the last 90 days. A conflict copy is a second file \
                 that holds both edits. The change log grows by 148 MB in a year."
            ],
        )
        .unwrap();
        let nb = cortex_core::notebooks::create(&w, "Sync", None, 1).unwrap();
        cortex_core::notebooks::add_source(&w, &nb.id, Some("note"), &note, 1).unwrap();
        nb.id
    };
    let reply = json!({"questions": [{
        "question": "Which database is enough for the sync server?",
        "options": ["SQLite", "Postgres", "MySQL", "Redis"], "answer": 0,
        "evidence": [{"r": "r1", "quote": "SQLite is enough for the sync server"}]}]});
    choose(&s, e, &reply.to_string());
    let busy = || Load {
        battery: Some(90),
        on_power: true,
        cpu_other: 0.95,
    };
    let o = crate::notebooks_api::make_with(&s.state, &nb, "quiz", &json!({"count": 5}), &busy)
        .unwrap();
    assert!(o.model.is_none());
    assert_eq!(o.body["made"]["by"], "rules");
    assert!(o.body["made"]["note"]
        .as_str()
        .unwrap()
        .contains("processor busy"));
    let o = crate::notebooks_api::make_with(&s.state, &nb, "quiz", &json!({"count": 5}), &calm)
        .unwrap();
    assert_eq!(o.body["made"]["by"], "model", "{}", o.body["made"]);
    assert!(o.model.is_some());
    assert_eq!(o.body["questions"][0]["answer"], "SQLite");
    assert!(o.body["footnotes"][0]["quote"]
        .as_str()
        .unwrap()
        .contains("SQLite is enough"));
    s.state.builtin().stop("test end");
}

/// The test build's switch to the built-in model (D-081): only with the feature `test-unlock`, it
/// sets the mode, the engine, the installed model and its measured quality, without Touch ID.
#[cfg(feature = "test-unlock")]
#[test]
fn test_builds_can_switch_to_the_builtin_model_without_touch_id() {
    let s = start();
    let e = small();
    let (st, _) = window(&s, "POST", "/api/builtin/test-local", &json!({}));
    assert_ne!(st, 200, "no model installed yet");
    install(&s, e);
    let (st, b) = window(&s, "POST", "/api/builtin/test-local", &json!({}));
    assert_eq!(st, 200, "{b}");
    assert_eq!(b["model"], e.name);
    let w = s.state.db().writer();
    let get = |k: &str| cortex_core::db::get_setting(&w, k).unwrap().unwrap();
    assert_eq!(get("memory.mode"), json!("local"));
    assert_eq!(get("memory.local_engine"), json!("builtin"));
    assert_eq!(get("memory.builtin.model"), json!(e.name));
    let q = get("memory.builtin.quality");
    assert_ne!(q["ask"]["quality"], "no_ai");
    // the memory jobs keep the No-AI method: no background work on the model in a test build
    for task in ["classify", "facts", "lessons", "prefs"] {
        assert_eq!(q[task]["quality"], "no_ai", "{task}");
    }
    drop(w);
    let (_, st) = window(&s, "GET", "/api/builtin", &Value::Null);
    assert_eq!(st["test_build"], true);
    assert_eq!(st["ask_on_model"], true);
}

/// Critic 8A G16: the launcher's `?` gives a real, cited answer when the built-in model may answer,
/// and an honest line with the reason when it waits.
#[test]
fn the_launchers_question_is_answered_by_the_model_with_its_source() {
    let s = start();
    let e = small();
    install(&s, e);
    choose(
        &s,
        e,
        r#"{"answer":"You chose Tauri instead of Electron for the desktop app [1]."}"#,
    );
    let a = crate::launcher_api::short_with(
        &s.state,
        "Why did we choose Tauri instead of Electron?",
        &calm,
    )
    .unwrap();
    assert_eq!(a["mode"], "generative", "{a}");
    assert!(a["answer"].as_str().unwrap().contains("Tauri"), "{a}");
    assert!(a["answer"].as_str().unwrap().contains("[1]"), "{a}");
    assert_eq!(a["citations"].as_array().unwrap().len(), 1, "{a}");
    assert_eq!(
        crate::launcher_api::no_model_line(Some("Paused: other programs keep the processor busy.")),
        "No written answer this time: Paused: other programs keep the processor busy. These passages from your record come closest:"
    );
    s.state.builtin().stop("test end");
}

/// Critic 8A G15: a long model call does not hold the single writer. While a slow scripted call
/// runs, another write lands at once; the call's own rows (usage, cache) are written after it;
/// the run shows its stage while it runs and can be cancelled, and a cancelled call saves nothing.
#[test]
fn a_slow_model_call_leaves_the_writer_free_and_can_be_cancelled() {
    use cortex_core::recall::ask::AskRequest;
    let s = start();
    let e = small();
    install(&s, e);
    let reply = r#"{"answer":"You chose Tauri instead of Electron for the desktop app because it is small and fast [1]."}"#;
    choose(&s, e, reply);
    // each word of the scripted answer takes 250 ms: the call writes for about four seconds
    s.state.builtin().set_program(
        helper_bin(),
        vec!["--test-engine".into()],
        vec![
            ("CORTEX_LLM_TEST_REPLY".into(), reply.into()),
            ("CORTEX_LLM_TEST_DELAY_MS".into(), "250".into()),
        ],
    );
    let usage = || -> i64 {
        s.state
            .db()
            .writer()
            .query_row(
                "SELECT count(*) FROM ai_usage WHERE step = 'ask'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    let before = usage();
    let writing = |phase: &str| {
        let t0 = Instant::now();
        while !s
            .state
            .builtin()
            .runs()
            .iter()
            .any(|r| r.stage.contains("is writing"))
        {
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "{phase}: the model never started writing: {:?}",
                s.state.builtin().runs()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let req = AskRequest {
        question: "Why did we choose Tauri instead of Electron?".into(),
        ..AskRequest::default()
    };
    std::thread::scope(|sc| {
        let h = sc.spawn(|| crate::recall_api::ask_with(&s.state, &req, &calm));
        writing("ask");
        // another request writes while the model writes
        let t0 = Instant::now();
        {
            let w = s.state.db().writer();
            cortex_core::db::set_setting(&w, "updates.check", &json!(true), s.state.now()).unwrap();
        }
        let waited = t0.elapsed();
        assert!(
            waited < Duration::from_millis(500),
            "the write waited {waited:?} for the model"
        );
        assert!(
            s.state
                .builtin()
                .runs()
                .iter()
                .any(|r| r.stage.contains("is writing")),
            "the call was still running when the other write landed"
        );
        let res = h.join().unwrap().unwrap();
        assert_eq!(res.answer.mode, "generative", "{:?}", res.answer);
        assert!(res.answer.answer.contains("Tauri"));
    });
    assert!(s.state.builtin().runs().is_empty(), "the run ended");
    assert!(
        usage() > before,
        "the call's usage row was written after it"
    );
    // Cancel: the request ends, nothing is saved, the call says it was cancelled (the answer cache
    // is emptied first, so the same question asks the model again)
    s.state
        .db()
        .writer()
        .execute_batch("DELETE FROM llm_cache_inputs; DELETE FROM llm_cache;")
        .unwrap();
    let before = usage();
    std::thread::scope(|sc| {
        let h = sc.spawn(|| {
            crate::launcher_api::short_with(
                &s.state,
                "Why did we choose Tauri instead of Electron?",
                &calm,
            )
        });
        writing("cancel");
        let id = s.state.builtin().runs()[0].id;
        let t0 = Instant::now();
        assert!(s.state.builtin().cancel_run(id));
        let r = h.join().unwrap();
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "cancel took {:?}",
            t0.elapsed()
        );
        let err = r.expect_err("a cancelled call gives no answer");
        assert!(err.to_string().contains("cancelled"), "{err}");
    });
    assert!(s.state.builtin().runs().is_empty());
    assert_eq!(usage(), before, "a cancelled call has no usage row");
    assert!(!s.state.builtin().cancel_run(999), "no such run");
    s.state.builtin().stop("test end");
}
