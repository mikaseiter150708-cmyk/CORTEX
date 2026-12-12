//! Recall < 300 ms p95 (phase 4 acceptance, 05 §18.10) measured on the demo record: the 50 000
//! entries of `demo/out/corpus.ndjson` in an invented record, the 50 queries of
//! `scripts/recall_bench.py`, three rounds, the results cache emptied before every call (the
//! in-memory index stays warm, as in a running service). Both the recall an agent gets and the Ask
//! behind Your AI (No AI) are timed. Run in release:
//!
//! `CORTEX_DEMO_CORPUS=$PWD/demo/out/corpus.ndjson cargo test --release -p cortex-core --test recall_p95 -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "a benchmark")]

use cortex_core::cache::Caches;
use cortex_core::clock::{Clock, SystemClock};
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::recall::ask::{self, AskRequest};
use cortex_core::recall::{self, RecallRequest};

fn queries() -> Vec<String> {
    let src = include_str!("../../../scripts/recall_bench.py");
    let start = src.find("QUERIES = [").unwrap();
    let end = start + src[start..].find("\n]").unwrap();
    src[start..end]
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            l.strip_prefix('"')
                .and_then(|r| r.strip_suffix("\","))
                .map(str::to_string)
        })
        .collect()
}

fn pct(xs: &[u32], p: f64) -> u32 {
    let mut v = xs.to_vec();
    v.sort_unstable();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "an index into a short list"
    )]
    let k = ((p / 100.0 * v.len() as f64 + 0.5).round() as usize).clamp(1, v.len()) - 1;
    v[k]
}

#[test]
#[ignore = "needs CORTEX_DEMO_CORPUS (50 000 entries); a benchmark, run in release"]
fn recall_and_ask_p95_under_300_ms_on_the_demo_record() {
    let Ok(corpus) = std::env::var("CORTEX_DEMO_CORPUS") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let rec = cortex_core::Record::open(
        Some(&dir.path().join("rec")),
        &cortex_core::keys::KeySource::File,
        &SystemClock,
    )
    .unwrap();
    let st = cortex_core::ingest::demo::install(
        &rec.db,
        &SystemClock,
        std::path::Path::new(&corpus),
        usize::MAX,
    )
    .unwrap();
    assert!(st.new >= 49_000, "{st:?}");
    let qs = queries();
    assert_eq!(qs.len(), 50);
    let tok = Cl100k::new().unwrap();
    let caches = Caches::default();
    let (mut rl, mut al) = (Vec::new(), Vec::new());
    for _round in 0..3 {
        for q in &qs {
            let r = rec.db.reader().unwrap();
            let env = recall::Env {
                now_ms: SystemClock.now_ms(),
                caches: Some(&caches),
                embedder: None,
                tokens: &tok,
            };
            caches.results.clear();
            let a = recall::recall(&r, &env, &RecallRequest::new(q, "claude-code")).unwrap();
            assert!(!a.cache_hit);
            rl.push(a.latency_ms);
            caches.results.clear();
            let req = AskRequest {
                question: q.clone(),
                ..AskRequest::default()
            };
            let x = ask::ask(&r, &env, &req, None).unwrap();
            al.push(x.answer.latency_ms);
        }
    }
    let line = |name: &str, v: &[u32]| {
        format!(
            "{name}: n {} · p50 {} ms · p95 {} ms · max {} ms",
            v.len(),
            pct(v, 50.0),
            pct(v, 95.0),
            v.iter().max().unwrap()
        )
    };
    println!("{}", line("recall", &rl));
    println!("{}", line("ask", &al));
    assert!(pct(&rl, 95.0) < 300, "{}", line("recall", &rl));
    assert!(pct(&al, 95.0) < 300, "{}", line("ask", &al));
}
