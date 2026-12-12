//! The built-in AI through the call wrapper (spec 22): the acceptance tests of §10 that belong to
//! the core — test 4 (space rules), test 5 (JSON), test 6 (the quality eval in the gate) and test 12
//! (no texts in the service's logs). The provider is the real [`BuiltinProvider`] talking to the
//! real helper process over its socket; the helper runs its scripted stand-in engine
//! (`--test-engine`, debug builds), so no model file is needed. Test 5 and test 6 also read what
//! the eval measured with the real models (`tests/eval/builtin/results/`).
// the built-in AI's helper runs on Apple silicon only (spec 22 §1; on Windows it refuses, D-104)
#![cfg(target_os = "macos")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests"
)]

use cortex_core::clock::TestClock;
use cortex_core::db::{set_setting, Db};
use cortex_core::eval_builtin::{self, RunReport};
use cortex_core::ingest::chunk::Tokens;
use cortex_core::llm::builtin::{BuiltinProvider, Helper, HelperSpec, Memory};
use cortex_core::llm::call::{Jitter, Sleeper};
use cortex_core::llm::payload::SourceRecord;
use cortex_core::llm::{AiAccess, CallSpec, Llm, Mode, Outcome, Refusal, Route};
use cortex_core::models::{self, TaskQuality};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Words;
impl Tokens for Words {
    fn count(&self, text: &str) -> usize {
        text.split_whitespace().count()
    }
}
struct NoNap;
impl Sleeper for NoNap {
    fn sleep_ms(&self, _ms: u64) {}
}
struct Half;
impl Jitter for Half {
    fn unit(&self) -> f64 {
        0.5
    }
}

/// Plenty of memory, no pressure.
struct Roomy;
impl Memory for Roomy {
    fn free(&self) -> Option<u64> {
        Some(64 << 30)
    }
    fn under_pressure(&self) -> bool {
        false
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

fn provider(reply: &str) -> BuiltinProvider {
    let spec = HelperSpec {
        program: helper_bin(),
        model: PathBuf::from("/nonexistent/stand-in.gguf"),
        model_bytes: 1,
        model_name: "stand-in".into(),
        n_ctx: 8192,
        template: "chatml".into(),
        assistant_prefix: String::new(),
        kv_q8: false,
        batch: 512,
        idle_s: 30,
        extra_args: vec!["--test-engine".into()],
        env: vec![("CORTEX_LLM_TEST_REPLY".into(), reply.into())],
    };
    BuiltinProvider::new(Arc::new(Helper::new(spec, Arc::new(Roomy)))).with_restart_waits(vec![])
}

fn world() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[7u8; 32]).unwrap();
    {
        let w = db.writer();
        set_setting(&w, "memory.mode", &json!("local"), 1_796_288_400_000).unwrap();
        cortex_core::llm::builtin::ensure_account(&w, 1_796_288_400_000).unwrap();
    }
    (dir, db)
}

fn schema() -> Value {
    json!({
        "type": "object", "required": ["items"], "additionalProperties": false,
        "properties": {"items": {"type": "array", "items": {
            "type": "object", "required": ["r", "label"], "additionalProperties": false,
            "properties": {"r": {"type": "string", "pattern": "^r[0-9]+$"}, "label": {"type": "string"}}}}}
    })
}

fn rec(id: &str, text: &str, access: AiAccess) -> SourceRecord {
    SourceRecord::derived(id, "user", text, access)
}

/// Spec 22 test 4: `local_only` runs through the built-in AI, `none` does not; a unit that spans
/// spaces runs in the strictest mode of all of them (as 05 test 2). Every refusal sends nothing.
#[test]
fn t22_04_space_rules() {
    let (_dir, db) = world();
    let conn = db.writer();
    let clock = TestClock::new(1_796_288_400_000, 0);
    let llm = Llm {
        conn: &conn,
        clock: &clock,
        tok: &Words,
        sleeper: &NoNap,
        jitter: &Half,
        tz: jiff::tz::TimeZone::UTC,
    };
    let p = provider(r#"{"items":[{"r":"r1","label":"idea"}]}"#);
    let route = Route {
        provider: &p,
        escalate: None,
        local_available: true,
    };
    let schema = schema();
    let open = rec("rec_open", "an idea about the tide table", AiAccess::All);
    let medical = rec(
        "rec_med",
        "the knee hurts after running",
        AiAccess::LocalOnly,
    );
    let private = rec("rec_priv", "nobody reads this", AiAccess::None);
    let call = |records: &[SourceRecord]| {
        llm.call(
            &CallSpec::new(
                "classify",
                "t.v1",
                "t.v1",
                "Label every record.",
                &schema,
                records,
            ),
            &route,
        )
        .unwrap()
    };
    // local_only: the built-in AI may read it
    let out = call(std::slice::from_ref(&medical));
    assert!(matches!(out, Outcome::Answered(_)), "{out:?}");
    // mixed with an open space: the strictest is local_only, still the built-in AI
    let out = call(&[open.clone(), medical.clone()]);
    assert!(matches!(out, Outcome::Answered(_)), "{out:?}");
    // none: never, also not mixed
    let started = p.helper().state().starts;
    for records in [vec![private.clone()], vec![open.clone(), private.clone()]] {
        let out = call(&records);
        assert_eq!(
            out,
            Outcome::Refused(Refusal::SpaceCap {
                allowed: Mode::NoAi
            })
        );
    }
    assert_eq!(
        p.helper().state().starts,
        started,
        "nothing was sent for none"
    );
    p.helper().stop("test");
}

/// A tracing layer that keeps every event's text.
#[derive(Clone, Default)]
struct Keep(Arc<Mutex<String>>);
impl std::io::Write for Keep {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().push_str(&String::from_utf8_lossy(b));
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Spec 22 test 12 (the service's side): marker words of a prompt and of the answer appear in no
/// log line of the call — start, request, answer, a crash of the helper and its restart included.
///
/// The check runs alone, in a child process of this test binary ([`t22_12_in_a_process_of_its_own`]).
/// In the shared process it lost about 2 of 5 runs on "the start is logged": tracing keeps a
/// callsite's interest process-wide, and when a parallel test (`t22_04` starts a helper too) hit the
/// `builtin.start` callsite while this test's scoped subscriber was being registered, the callsite
/// was cached as "never" and the event never reached the subscriber. With one test in the process
/// there is no such race.
#[test]
fn t22_12_no_texts_in_logs_of_the_service() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "t22_12_in_a_process_of_its_own",
            "--exact",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(
        text.contains("1 passed"),
        "the check ran in the child: {text}"
    );
}

/// The body of [`t22_12_no_texts_in_logs_of_the_service`], run in a process of its own.
#[test]
#[ignore = "run by t22_12_no_texts_in_logs_of_the_service in a child process"]
fn t22_12_in_a_process_of_its_own() {
    let keep = Keep::default();
    let k2 = keep.clone();
    let sub = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || k2.clone())
        .finish();
    let marker = "BERNSTEINFALKE93";
    tracing::subscriber::with_default(sub, || {
        let (_dir, db) = world();
        let conn = db.writer();
        let clock = TestClock::new(1_796_288_400_000, 0);
        let llm = Llm {
            conn: &conn,
            clock: &clock,
            tok: &Words,
            sleeper: &NoNap,
            jitter: &Half,
            tz: jiff::tz::TimeZone::UTC,
        };
        let p = provider(&format!(r#"{{"items":[{{"r":"r1","label":"{marker}"}}]}}"#));
        let route = Route {
            provider: &p,
            escalate: None,
            local_available: true,
        };
        let schema = schema();
        let records = [rec(
            "rec_1",
            &format!("Projekt {marker} startet"),
            AiAccess::All,
        )];
        let out = llm
            .call(
                &CallSpec::new("classify", "t.v1", "t.v1", "Label.", &schema, &records),
                &route,
            )
            .unwrap();
        assert!(out.answered().is_some());
        // a helper that dies in the middle: the crash and the restart are logged, the text is not
        p.helper().stop("test crash");
        let _ = llm.call(
            &CallSpec::new("classify", "t.v2", "t.v2", "Label.", &schema, &records),
            &route,
        );
        p.helper().stop("test");
    });
    let logged = keep.0.lock().unwrap().clone();
    assert!(
        logged.contains("builtin.start"),
        "the start is logged: {logged}"
    );
    assert!(!logged.contains(marker), "{logged}");
}

fn full_runs() -> Vec<(models::Entry, RunReport)> {
    let dir = eval_builtin::default_dir().join("results");
    models::catalog()
        .models
        .iter()
        .filter_map(|e| {
            let p = dir.join(format!("{}.json", e.name));
            let text = std::fs::read_to_string(&p).ok()?;
            Some((e.clone(), serde_json::from_str(&text).unwrap()))
        })
        .collect()
}

/// Spec 22 test 5: memory calls through the grammar give no invalid JSON. Counted over every answer
/// of the catalogue models' measuring runs with the real models — the full eval run
/// (`results/<model>.json`) and, when there is one, the JSON run (`results/<model>-json.json`).
/// Every answer measured must be JSON, over at least the spec's 1,000 calls: the full run of the 4B
/// (506 answers) and its JSON run (the preference and Ask cases again, each round in a fresh scratch
/// record, `--repeat`; `docs/BUILTIN_AI.md` "Spec 22 test 5").
#[test]
fn t22_05_json_from_1000_memory_calls() {
    let runs = full_runs();
    assert!(
        !runs.is_empty(),
        "no full eval run in tests/eval/builtin/results/"
    );
    let dir = eval_builtin::default_dir().join("results");
    let (mut answers, mut parsed) = (0u64, 0u64);
    for (e, r) in &runs {
        let json_run: Option<RunReport> =
            std::fs::read_to_string(dir.join(format!("{}-json.json", e.name)))
                .ok()
                .map(|t| serde_json::from_str(&t).unwrap());
        for c in r
            .cases
            .iter()
            .chain(json_run.iter().flat_map(|j| j.cases.iter()))
        {
            answers += u64::from(c.answers);
            parsed += u64::from(c.parsed);
        }
        assert_eq!(r.who, format!("builtin:{}", e.name));
    }
    assert!(
        answers >= 1000,
        "spec 22 test 5: {answers} of 1,000 calls measured"
    );
    assert_eq!(
        parsed,
        answers,
        "invalid JSON in {} of {answers}",
        answers - parsed
    );
}

/// Spec 22 test 6: the eval set has the counts of §6; for every model of the catalogue its full run
/// is in the repository, the catalogue's values and decisions are exactly what that run gives with
/// the thresholds (D-075), every task below a threshold is on the No-AI method, and
/// `docs/BUILTIN_AI.md` names the values and the thresholds.
#[test]
fn t22_06_quality_eval_in_the_gate() {
    let all = eval_builtin::load(&eval_builtin::default_dir(), &[], None).unwrap();
    for (task, n) in [
        ("classify", 200),
        ("facts", 120),
        ("lessons", 80),
        ("prefs", 60),
        ("notes", 30),
        ("ask", 40),
    ] {
        assert_eq!(all.iter().filter(|c| c.task == task).count(), n, "{task}");
    }
    let doc = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/BUILTIN_AI.md"),
    )
    .unwrap();
    for (task, min) in eval_builtin::F1_MIN {
        assert!(
            doc.contains(&format!("| {task} | {min:.2} |")),
            "docs/BUILTIN_AI.md names the threshold of {task}"
        );
    }
    let runs = full_runs();
    assert_eq!(
        runs.len(),
        models::catalog().models.len(),
        "every catalogue model has its full run"
    );
    for (e, r) in runs {
        let mut tasks = eval_builtin::summarize(&r.cases);
        for (t, s) in &mut tasks {
            assert_eq!(
                s.cases as usize,
                all.iter().filter(|c| &c.task == t).count(),
                "{} {t}: the whole set",
                e.name
            );
            let m = e
                .measured
                .tasks
                .get(t)
                .unwrap_or_else(|| panic!("{} {t}", e.name));
            // the notes' critic score is a judgement written into the catalogue, not a value the
            // cases give: it is carried over before the decision is recomputed
            s.critic = m.critic;
            let (q, _) = eval_builtin::decide(t, s);
            assert_eq!(m.quality, q, "{} {t}", e.name);
            assert_eq!(
                m.f1.map(|f| (f * 1000.0).round()),
                s.f1.map(|f| (f * 1000.0).round()),
                "{} {t}",
                e.name
            );
            if q != Some(TaskQuality::Full) && q != Some(TaskQuality::Draft) {
                // below a threshold (or waiting for the critic): the No-AI method
                assert_ne!(m.quality, Some(TaskQuality::Full));
            }
            if let Some(f) = s.f1 {
                assert!(
                    doc.contains(&format!("{f:.3}")),
                    "docs/BUILTIN_AI.md shows F1 {f:.3} of {} {t}",
                    e.name
                );
            }
        }
        assert!(
            e.measured.device.is_some(),
            "{}: measured on a reference device",
            e.name
        );
    }
}
