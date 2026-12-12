//! Phase 1 acceptance numbers (run with `cargo test --release -p cortex-core --test acceptance -- --ignored --nocapture`):
//! 10,000+ records imported through the real pipeline, search p95 < 150 ms, ledger verify green.
#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::many_single_char_names,
    reason = "measurement"
)]

use cortex_core::clock::SystemClock;
use cortex_core::db::Db;
use cortex_core::ingest::demo;
use cortex_core::ledger::Ledger;
use cortex_core::search::{self, Query};
use cortex_core::verify;
use std::time::Instant;

#[test]
#[ignore = "measurement, run in release"]
fn ten_thousand_records_search_and_verify() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[1u8; 32]).unwrap();
    let clock = SystemClock;
    {
        let w = db.writer();
        Ledger::load(&w, &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_BENCH", None)
            .unwrap();
    }
    let corpus =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/out/corpus.ndjson");
    let n: usize = std::env::var("CORTEX_BENCH_RECORDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(12_000);
    let t0 = Instant::now();
    let s = demo::install(&db, &clock, &corpus, n).unwrap();
    let import_s = t0.elapsed().as_secs_f64();
    let r = db.reader().unwrap();
    let records: i64 = r
        .query_row("SELECT count(*) FROM records", [], |x| x.get(0))
        .unwrap();
    assert!(records >= 10_000, "{records}");
    let queries = [
        "merge loop",
        "launch",
        "render",
        "vector clocks",
        "ending",
        "pricing",
        "tidepool crash",
        "garden",
        "invoice",
        "sleep",
        "deadline",
        "chapter",
        "atlas",
        "test",
        "build",
        "lesson",
        "ask",
        "running",
        "client",
        "plan",
    ];
    let mut times = Vec::new();
    for _ in 0..5 {
        for q in queries {
            let t = Instant::now();
            let h = search::search(
                &r,
                &Query {
                    text: q.into(),
                    limit: 50,
                    ..Query::default()
                },
            )
            .unwrap();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            assert!(h.len() <= 50);
        }
    }
    times.sort_by(f64::total_cmp);
    let p95 = times[times.len() * 95 / 100];
    let p50 = times[times.len() / 2];
    drop(r);
    let t = Instant::now();
    let w = db.writer();
    let rep = verify::verify(&w, &Ledger::load(&w, &clock).unwrap(), true).unwrap();
    let verify_s = t.elapsed().as_secs_f64();
    println!(
        "ACCEPTANCE records={records} new={} dup={} import_s={import_s:.1} rate={:.0}/s search_p50_ms={p50:.2} search_p95_ms={p95:.2} verify_s={verify_s:.2} verify={} entries={}",
        s.new, s.duplicates, f64::from(u32::try_from(records).unwrap()) / import_s, rep.result(), rep.entries_checked
    );
    assert!(p95 < 150.0, "search p95 {p95} ms");
    assert_eq!(rep.result(), "ok");
}
