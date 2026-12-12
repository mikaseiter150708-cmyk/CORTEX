//! 04 S10: the `chunk` step over stored records (rules of §5 are unit-tested in `ingest::chunk`).
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use cortex_core::chunks::{chunk_pending, chunk_record};
use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ingest::chunk::{Cl100k, Tokens, MAX};
use cortex_core::ingest::run;
use cortex_core::jobs;
use cortex_core::ledger::Ledger;
use std::path::Path;

const T0: i64 = 1_796_115_600_000;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}

/// A record with the invented Claude Code fixtures imported.
fn imported() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("projects");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ingest/claude_code/projects"),
        &root,
    );
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    let id = {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
        let id = jobs::enqueue(
            &w,
            "import_source",
            &serde_json::json!({"root": root}),
            jobs::prio::USER_IMPORT,
            Some("import:claude_code"),
            T0,
        )
        .unwrap();
        jobs::claim(&w, "test", T0).unwrap().unwrap();
        id
    };
    run::run_backlog(&db, &clock, &id).unwrap();
    (dir, db)
}

#[test]
fn every_current_record_gets_chunks_once() {
    let (_dir, db) = imported();
    let tok = Cl100k::new().unwrap();
    let w = db.writer();
    let records: i64 = w
        .query_row(
            "SELECT count(*) FROM records WHERE is_current = 1 AND hidden = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(records > 0);

    // in batches, as the job runs it
    let mut total = cortex_core::chunks::ChunkStats::default();
    loop {
        let s = chunk_pending(&w, &tok, 7).unwrap();
        total.records += s.records;
        total.chunks += s.chunks;
        total.skipped_short += s.skipped_short;
        if s.remaining == 0 {
            break;
        }
        assert!(s.records > 0, "no progress with records remaining");
    }
    assert_eq!(total.records, u64::try_from(records).unwrap());
    assert!(total.chunks >= total.records);

    // a second run writes nothing
    let again = chunk_pending(&w, &tok, 1000).unwrap();
    assert_eq!((again.records, again.chunks, again.remaining), (0, 0, 0));

    // every chunk is a real passage of its record, within the maximum, with the stored token count
    let mut st = w
        .prepare(
            "SELECT substr(r.text, c.start_char + 1, c.end_char - c.start_char), c.token_count, c.embed_status, \
                    c.idx, length(r.text), c.end_char \
               FROM chunks c JOIN records r ON r.id = c.record_id ORDER BY c.record_id, c.idx",
        )
        .unwrap();
    let rows: Vec<(String, i64, String, i64, i64, i64)> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(u64::try_from(rows.len()).unwrap(), total.chunks);
    for (text, tokens, status, _idx, len, end) in &rows {
        assert_eq!(i64::try_from(tok.count(text)).unwrap(), *tokens);
        assert!(*tokens <= i64::try_from(MAX).unwrap());
        assert!(end <= len);
        assert_eq!(status == "skipped", *tokens < 4, "{text:?}");
    }
    // the last chunk of each record ends at the record's end
    let open: i64 = w
        .query_row(
            "SELECT count(*) FROM records r WHERE r.is_current = 1 AND r.hidden = 0 AND \
               (SELECT max(c.end_char) FROM chunks c WHERE c.record_id = r.id) <> length(r.text)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open, 0);
}

#[test]
fn a_long_record_is_split_with_overlap_and_left_alone_afterwards() {
    let (_dir, db) = imported();
    let tok = Cl100k::new().unwrap();
    let w = db.writer();
    let id: String = w
        .query_row(
            "SELECT id FROM records WHERE is_current = 1 LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let para =
        "The merge queue orders changes by their vector clocks before it applies them. ".repeat(40);
    let long = format!("{para}\n\n{para}\n\n{para}");
    let (n, short) = chunk_record(&w, &id, &long, None, &tok).unwrap();
    assert!(n >= 3, "{n} chunks");
    assert_eq!(short, 0);
    let starts: Vec<(i64, i64)> = w
        .prepare("SELECT start_char, end_char FROM chunks WHERE record_id = ?1 ORDER BY idx")
        .unwrap()
        .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for pair in starts.windows(2) {
        assert!(pair[1].0 < pair[0].1, "no overlap between {pair:?}");
    }
    assert_eq!(chunk_record(&w, &id, &long, None, &tok).unwrap(), (0, 0));
}
