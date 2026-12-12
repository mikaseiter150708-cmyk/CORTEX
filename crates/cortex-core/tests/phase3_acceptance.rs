//! Phase 3 acceptance (10, "Original-Worte nachweislich unverändert"): the whole job chain of the
//! brain runs over an invented record — the demo corpus (`cortex.demo/1`, D-008) through its
//! importer plus two dropped paths through the importer registry — and afterwards every record's
//! words and seal are byte-identical to what they were before, every ledger entry that existed is
//! unchanged, and the ledger verifies (the deep check recomputes every record hash from its text).
//!
//! The chain is driven the way the service's worker drives it (`crates/cortex/src/daemon.rs`): one
//! claimed job after the other, each step queuing the ones that follow it — import → chunk → embed →
//! classify → detect / merge lessons → facts (extract, resolve, reconcile) → preferences and
//! decisions → directions → outcomes → notes (with the Markdown vault) → folders. Twice: in No-AI
//! mode exactly as the service runs today (no embedding provider: `embed` waits as `blocked`), and
//! with a local fake embedding provider so the vector paths (centroids, folders, merging by meaning)
//! run too. Neither path calls a language model; none is wired into the service (D-045).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::too_many_lines,
    reason = "acceptance test"
)]

use cortex_core::clock::{Clock as _, TestClock};
use cortex_core::db::Db;
use cortex_core::embed::{Embedder, FakeEmbedder};
use cortex_core::ingest::chunk::Cl100k;
use cortex_core::ingest::demo;
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use cortex_core::verify;
use cortex_core::{
    chunks, classify, directions, embed, facts, folders, hub, lessons, notes, prefs,
};
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// 2026-12-01 10:00 Zurich, after the last day of the demo corpus.
const T0: i64 = 1_796_115_600_000;

fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!(hex::encode(b)),
    }
}

fn rows(conn: &Connection, sql: &str) -> Vec<Vec<Value>> {
    let mut st = conn.prepare(sql).unwrap();
    let n = st.column_count();
    st.query_map([], |r| {
        Ok((0..n).map(|i| cell(r.get_ref(i).unwrap())).collect())
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn num(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// What may never change after a record was sealed: its words, who said them, where they stand,
/// its times, its hash and fingerprint, its seal, its version and visibility. (Classification —
/// `kind`, `space_id`, `project_id`, `importance` — is derived and may be filled in.)
const RECORD_COLUMNS: &str = "id, conversation_id, source_id, external_id, parent_record_id, \
     position, branch, speaker, speaker_name, author, text, text_format, claimed_at, sealed_at, \
     created_at, created_tz_min, tz_source, local_day, verified, char_count, hash, text_fp, \
     redacted, hidden, hidden_reason, sealed_category, is_current, version_of, version_no, \
     ledger_seq";

/// Every column of a ledger entry.
const LEDGER_COLUMNS: &str = "seq, entry_id, record_id, object_type, object_id, object_version, \
     op, refers_to_seq, author, actor, reaction, content_hash, salt, payload_json, sealed_at, \
     claimed_at, prev_hash, entry_hash, forgotten_at";

struct Snapshot {
    records: Vec<Vec<Value>>,
    ledger: Vec<Vec<Value>>,
}

fn snapshot(conn: &Connection) -> Snapshot {
    Snapshot {
        records: rows(
            conn,
            &format!("SELECT {RECORD_COLUMNS} FROM records ORDER BY num"),
        ),
        ledger: rows(
            conn,
            &format!("SELECT {LEDGER_COLUMNS} FROM ledger_entries ORDER BY seq"),
        ),
    }
}

struct Env {
    dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

/// A fresh record with a genesis entry.
fn record() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[7u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_ACCEPT", None)
            .unwrap();
    }
    Env { dir, db, clock }
}

/// The demo corpus (fixed seed, a slice of the full size) and two paths through the importer
/// registry, queued as the hub queues a dropped path. Returns the number of corpus records.
fn import(env: &Env) -> usize {
    let corpus = cortex_demo::generate(&cortex_demo::Config {
        seed: 20_261_202,
        records: 1_200,
        conversations: 60,
    })
    .unwrap();
    let path = env.dir.path().join("corpus.ndjson");
    std::fs::write(&path, &corpus.bytes).unwrap();
    demo::install(&env.db, &env.clock, &path, usize::MAX).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest");
    let w = env.db.writer();
    for p in ["markdown/notes", "chatgpt_export/v1.zip"] {
        let p = fixtures.join(p).to_string_lossy().into_owned();
        jobs::enqueue(
            &w,
            "import_path",
            &json!({ "path": p }),
            50,
            Some(&format!("import:{p}")),
            env.clock.now_ms(),
        )
        .unwrap();
    }
    corpus.records
}

/// The service's worker (`daemon.rs`, `worker`), job by job until the queue is empty. Returns how
/// often each kind of job ran.
fn drain(env: &Env, embedder: Option<&FakeEmbedder>) -> BTreeMap<String, u32> {
    let tok = Cl100k::new().unwrap();
    let emb = embedder.map(|e| e as &dyn Embedder);
    let vault = env.dir.path().join("vault");
    let (db, clock) = (&env.db, &env.clock);
    let mut ran: BTreeMap<String, u32> = BTreeMap::new();
    for _ in 0..500 {
        let job = {
            let w = db.writer();
            let job = jobs::claim(&w, "accept", clock.now_ms()).unwrap();
            if let Some(j) = &job {
                hub::job_started(&w, j).unwrap();
            }
            job
        };
        let Some(job) = job else {
            return ran;
        };
        *ran.entry(job.kind.clone()).or_default() += 1;
        let lessons_deps = lessons::Deps {
            tokens: &tok,
            ai: None,
            embedder: emb,
        };
        let follow = |kind: &str, priority: i64| {
            let w = db.writer();
            jobs::enqueue(&w, kind, &json!({}), priority, Some(kind), clock.now_ms()).unwrap();
        };
        match job.kind.as_str() {
            "import_path" => {
                let end = hub::run_import_job(db, clock, &job).unwrap();
                assert!(end.stored, "{:?}", end.result);
                follow("chunk", jobs::prio::CHUNK);
            }
            "chunk" => {
                loop {
                    let st = chunks::chunk_pending(&db.writer(), &tok, 500).unwrap();
                    if st.remaining == 0 || st.records == 0 {
                        break;
                    }
                }
                let w = db.writer();
                jobs::done(&w, &job.id, &json!({}), clock.now_ms()).unwrap();
                let e = jobs::enqueue(
                    &w,
                    "embed",
                    &json!({}),
                    embed::PRIORITY,
                    Some("embed"),
                    clock.now_ms(),
                )
                .unwrap();
                if jobs::get(&w, &e).unwrap().status == "blocked" {
                    classify::enqueue(&w, clock.now_ms()).unwrap();
                }
            }
            "embed" => {
                embed::run_job(db, clock, &job.id, emb, &tok).unwrap();
                let w = db.writer();
                if jobs::get(&w, &job.id).unwrap().status != "retry_wait" {
                    classify::enqueue(&w, clock.now_ms()).unwrap();
                }
            }
            "classify" => {
                classify::run_job(db, clock, &job.id, &tok, None).unwrap();
                let w = db.writer();
                let now = clock.now_ms();
                for (kind, priority) in [
                    (lessons::STEP_DETECT, lessons::PRIORITY),
                    (facts::STEP_EXTRACT, facts::PRIORITY),
                    (folders::STEP, folders::PRIORITY),
                ] {
                    jobs::enqueue(&w, kind, &json!({}), priority, Some(kind), now).unwrap();
                }
                prefs::enqueue(&w, now).unwrap();
                directions::enqueue_directions(&w, now).unwrap();
            }
            "detect_lessons" => {
                let v = lessons::run_detect_job(db, clock, &job.id, &lessons_deps).unwrap();
                if v["candidates"].as_u64().unwrap_or(0) > 0 {
                    follow(lessons::STEP_MERGE, lessons::PRIORITY);
                }
            }
            "merge_lessons" => {
                let v = lessons::run_merge_job(db, clock, &job.id, &lessons_deps).unwrap();
                if v["created"].as_u64().unwrap_or(0) + v["joined"].as_u64().unwrap_or(0) > 0 {
                    follow("embed", embed::PRIORITY);
                }
                notes::enqueue(&db.writer(), clock.now_ms()).unwrap();
            }
            "extract_conv" | "resolve_entities" | "reconcile_facts" => {
                let deps = facts::Deps {
                    tokens: &tok,
                    ai: None,
                    embedder: emb,
                };
                match job.kind.as_str() {
                    "extract_conv" => {
                        let v = facts::run_extract_job(db, clock, &job.id, &deps).unwrap();
                        if v["entities"].as_u64().unwrap_or(0) + v["facts"].as_u64().unwrap_or(0)
                            > 0
                        {
                            follow(facts::STEP_RESOLVE, facts::PRIORITY);
                        }
                    }
                    "resolve_entities" => {
                        facts::run_resolve_job(db, clock, &job.id, &deps).unwrap();
                        follow(facts::STEP_RECONCILE, facts::PRIORITY);
                    }
                    _ => {
                        facts::run_reconcile_job(db, clock, &job.id, &deps).unwrap();
                    }
                }
            }
            "extract_prefs_decisions" => {
                prefs::run_job(db, clock, &job.id, &lessons_deps).unwrap();
            }
            "extract_directions" => {
                directions::run_directions_job(db, clock, &job.id, &lessons_deps).unwrap();
                directions::enqueue_outcomes(&db.writer(), clock.now_ms()).unwrap();
            }
            "detect_outcomes" => {
                directions::run_outcomes_job(db, clock, &job.id, &lessons_deps).unwrap();
            }
            "write_notes" => {
                let deps = notes::Deps {
                    tokens: &tok,
                    ai: None,
                    vault: Some(&vault),
                };
                notes::run_job(db, clock, &job.id, &deps).unwrap();
            }
            "assign_folders" => {
                let deps = folders::Deps {
                    tokens: &tok,
                    ai: None,
                };
                folders::run_assign_job(db, clock, &job.id, &deps).unwrap();
            }
            other => panic!("the chain queued a job the worker would not know: {other}"),
        }
        let status = jobs::status(&db.writer(), &job.id).unwrap();
        assert!(
            matches!(status.as_str(), "done" | "blocked"),
            "{} ended as {status}",
            job.kind
        );
    }
    panic!("the job chain did not come to rest within 500 jobs: {ran:?}");
}

fn assert_unchanged(env: &Env, before: &Snapshot, records: usize) {
    let w = env.db.writer();
    let after = snapshot(&w);
    assert_eq!(
        after.records.len(),
        before.records.len(),
        "no record came or went"
    );
    assert!(before.records.len() > records, "corpus and both paths");
    for (a, b) in before.records.iter().zip(&after.records) {
        assert_eq!(a, b, "record {} changed", a[0]);
    }
    assert!(after.ledger.len() >= before.ledger.len());
    for (a, b) in before.ledger.iter().zip(&after.ledger) {
        assert_eq!(a, b, "ledger entry {} changed", a[0]);
    }
    // the deep check: every record hash again from its text, every chain link, every seal
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

/// What the chain built (printed for the phase report, the essentials asserted).
fn built(conn: &Connection) -> BTreeMap<&'static str, i64> {
    let mut m = BTreeMap::new();
    for (name, sql) in [
        ("records", "SELECT count(*) FROM records"),
        ("chunks", "SELECT count(*) FROM chunks"),
        ("chunk vectors", "SELECT count(*) FROM chunk_vectors"),
        (
            "records with a kind",
            "SELECT count(*) FROM records WHERE kind IS NOT NULL",
        ),
        (
            "records with a space",
            "SELECT count(*) FROM records WHERE space_id IS NOT NULL",
        ),
        ("lessons", "SELECT count(*) FROM lessons"),
        ("entities", "SELECT count(*) FROM entities"),
        ("facts", "SELECT count(*) FROM facts"),
        ("preferences", "SELECT count(*) FROM preferences"),
        ("decisions", "SELECT count(*) FROM decisions"),
        (
            "memory candidates",
            "SELECT count(*) FROM memory_candidates",
        ),
        ("directions", "SELECT count(*) FROM directions"),
        ("dead ends", "SELECT count(*) FROM dead_ends"),
        ("notes", "SELECT count(*) FROM notes"),
        ("folders", "SELECT count(*) FROM folders"),
        ("inbox items", "SELECT count(*) FROM inbox_items"),
        ("derivation runs", "SELECT count(*) FROM derivation_runs"),
        ("ledger entries", "SELECT count(*) FROM ledger_entries"),
    ] {
        m.insert(name, num(conn, sql));
    }
    m
}

fn chain(embedder: Option<&FakeEmbedder>) -> BTreeMap<&'static str, i64> {
    let env = record();
    let corpus = import(&env);
    // the importer jobs run first (only they are queued); the snapshot is taken once every record
    // is stored, and the service's follow-up to an import, `chunk`, starts the rest of the chain
    let mut imported = 0;
    loop {
        let job = {
            let w = env.db.writer();
            let job = jobs::claim(&w, "accept", env.clock.now_ms()).unwrap();
            if let Some(j) = &job {
                hub::job_started(&w, j).unwrap();
            }
            job
        };
        let Some(job) = job else { break };
        assert_eq!(job.kind, "import_path");
        assert!(
            hub::run_import_job(&env.db, &env.clock, &job)
                .unwrap()
                .stored
        );
        imported += 1;
    }
    assert_eq!(imported, 2, "both dropped paths imported");
    let before = snapshot(&env.db.writer());
    jobs::enqueue(
        &env.db.writer(),
        "chunk",
        &json!({}),
        jobs::prio::CHUNK,
        Some("chunk"),
        env.clock.now_ms(),
    )
    .unwrap();
    let ran = drain(&env, embedder);
    println!("jobs run: {ran:?}");
    for kind in [
        "chunk",
        "classify",
        "detect_lessons",
        "merge_lessons",
        "extract_conv",
        "extract_prefs_decisions",
        "extract_directions",
        "detect_outcomes",
        "write_notes",
        "assign_folders",
    ] {
        assert!(ran.contains_key(kind), "{kind} never ran: {ran:?}");
    }
    assert_unchanged(&env, &before, corpus);
    let first = built(&env.db.writer());
    // a second pass over the same record (a later run of every step) changes the originals neither
    {
        let w = env.db.writer();
        jobs::enqueue(
            &w,
            "chunk",
            &json!({}),
            jobs::prio::CHUNK,
            Some("chunk"),
            env.clock.now_ms(),
        )
        .unwrap();
        classify::enqueue(&w, env.clock.now_ms()).unwrap();
    }
    drain(&env, embedder);
    assert_unchanged(&env, &before, corpus);
    first
}

#[test]
fn no_ai_chain_leaves_every_original_word_and_seal_unchanged() {
    let built = chain(None);
    println!("built, No AI (as the service runs): {built:#?}");
    assert!(built["chunks"] > 0);
    assert_eq!(built["chunk vectors"], 0, "no provider, no vectors");
    assert!(built["records with a kind"] > 0);
    assert!(built["lessons"] > 0);
    assert!(built["notes"] > 0);
    assert!(built["folders"] > 0);
}

#[test]
fn chain_with_local_vectors_leaves_every_original_word_and_seal_unchanged() {
    let fake = FakeEmbedder::new("fake-e5", 384);
    let built = chain(Some(&fake));
    println!("built, local vectors (fake provider): {built:#?}");
    assert!(built["chunk vectors"] > 0);
    // the demo importer brings no spaces, so classification has none to give; folders come from
    // the vectors
    assert!(built["folders"] > 0);
    assert!(built["lessons"] > 0);
    assert!(built["notes"] > 0);
}
