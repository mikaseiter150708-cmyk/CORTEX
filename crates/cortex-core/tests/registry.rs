//! One entry for every importer (04 §1.2): sniffing a path and importing it through the shared pipeline.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use cortex_core::clock::TestClock;
use cortex_core::db::Db;
use cortex_core::ingest::registry::{detect, import_path, import_path_job, importers, AUTO};
use cortex_core::ledger::Ledger;
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000;

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

fn db() -> (tempfile::TempDir, Db, TestClock) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        Ledger::with_tz("Europe/Zurich", &clock)
            .unwrap()
            .ensure_genesis(&w, "dev_TEST", None)
            .unwrap();
    }
    (dir, db, clock)
}

fn count(db: &Db, sql: &str) -> i64 {
    db.reader()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

#[test]
fn every_kind_is_registered_once_and_known_to_the_schema() {
    let (_d, db, _c) = db();
    let mut seen = std::collections::HashSet::new();
    for i in importers() {
        assert!(seen.insert(i.kind), "{} twice", i.kind);
        let n = count(
            &db,
            &format!(
                "SELECT count(*) FROM source_kinds WHERE kind = '{}'",
                i.kind
            ),
        );
        assert_eq!(n, 1, "{} missing in source_kinds", i.kind);
    }
}

#[test]
fn each_fixture_is_recognised_as_its_own_kind_first() {
    for (rel, kind) in [
        ("chatgpt_export/v1.zip", "chatgpt_export"),
        ("claude_export/data.zip", "claude_export"),
        ("gemini_takeout/Takeout", "gemini_takeout"),
        ("codex_cli/sessions", "codex_cli"),
        ("gemini_cli/tmp", "gemini_cli"),
        ("obsidian/vault", "obsidian"),
        ("markdown/notes", "markdown"),
        ("docx/tracked.docx", "docx"),
        ("pdf/text.pdf", "pdf"),
        ("image/whiteboard.png", "image"),
    ] {
        let found = detect(&fx(rel)).unwrap();
        let best = found
            .first()
            .unwrap_or_else(|| panic!("{rel}: nothing recognised"));
        assert_eq!(best.kind, kind, "{rel}: {found:?}");
        assert!(best.confidence >= AUTO, "{rel}: {found:?}");
    }
    // a table is recognised, but its columns are a question for the person (04 §15.28)
    let csv = detect(&fx("csv/semicolon_cp1252.csv")).unwrap();
    assert_eq!(csv.first().map(|d| d.kind), Some("csv"), "{csv:?}");
    assert!(csv.iter().all(|d| d.confidence < AUTO), "{csv:?}");
}

#[test]
fn a_file_no_importer_knows_is_refused_not_guessed() {
    let (d, db, clock) = db();
    let odd = d.path().join("blob.bin");
    std::fs::write(&odd, [0u8, 159, 146, 150, 0, 1, 2, 3, 255, 254, 0, 0]).unwrap();
    assert_eq!(detect(&odd).unwrap().len(), 0);
    let e = import_path(&db, &clock, &odd, None).unwrap_err();
    assert!(e.to_string().contains("E_FORMAT_UNKNOWN"), "{e}");
    assert_eq!(count(&db, "SELECT count(*) FROM records"), 0);
}

#[test]
fn a_vault_and_a_document_come_in_under_the_kinds_of_the_schema() {
    let (_d, db, clock) = db();
    let vault = import_path(&db, &clock, &fx("obsidian/vault"), None).unwrap();
    assert_eq!(vault.kind, "obsidian");
    assert!(vault.stats.new > 0, "{:?}", vault.stats);
    let doc = import_path(&db, &clock, &fx("docx/tracked.docx"), None).unwrap();
    assert_eq!(doc.kind, "docx");
    assert!(doc.stats.new > 0, "{:?}", doc.stats);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM sources s JOIN source_kinds k ON k.kind = s.kind
              WHERE (s.kind = 'obsidian' AND k.family = 'notes') OR (s.kind = 'docx' AND k.family = 'files')"
        ),
        2
    );
    // a second run of the vault adds nothing
    let again = import_path(&db, &clock, &fx("obsidian/vault"), None).unwrap();
    assert_eq!((again.stats.new, again.stats.versions), (0, 0));
}

#[test]
fn an_export_imports_once_and_a_second_run_adds_nothing() {
    let (_d, db, clock) = db();
    let first = import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    assert_eq!(first.kind, "chatgpt_export");
    assert!(first.stats.new > 0);
    assert_eq!(
        u64::try_from(count(&db, "SELECT count(*) FROM records")).unwrap(),
        first.stats.new
    );
    // the parser version of the registry is on every record
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM records WHERE json_extract(meta, '$.pv') IS NOT 1"
        ),
        0
    );
    // one source row for this path, with the family of the schema
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM sources WHERE kind = 'chatgpt_export'"
        ),
        1
    );

    let again = import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    assert_eq!((again.stats.new, again.stats.versions), (0, 0));

    // the newer export of the same account: new messages and versions, the older ones stay
    let v2 = import_path(
        &db,
        &clock,
        &fx("chatgpt_export/v2.zip"),
        Some("chatgpt_export"),
    )
    .unwrap();
    assert!(v2.stats.new > 0 && v2.stats.versions > 0, "{:?}", v2.stats);
}

// ------------------------------------------------------------------ re-exports (04 §6.4)

#[test]
fn every_export_leaves_a_dated_layer_and_an_unchanged_copy_leaves_none() {
    let (_d, db, clock) = db();
    let first = import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    let convs = first.conversations - first.empty;
    assert_eq!(
        (first.known, first.new_conversations, first.re_export),
        (0, convs, false)
    );
    // one layer per conversation, numbered 1, with the fingerprint the conversation carries
    assert_eq!(
        u64::try_from(count(
            &db,
            "SELECT count(*) FROM conversation_versions WHERE version = 1"
        ))
        .unwrap(),
        convs
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM conversations c JOIN conversation_versions v
               ON v.conversation_id = c.id AND v.version = c.latest_version
              WHERE c.fp IS NOT v.fp OR v.message_count <> c.message_count"
        ),
        0
    );
    // the same file again: recognised as a copy, nothing new, no further layer, nothing marked gone
    let again = import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    assert!(again.re_export);
    assert_eq!(
        (
            again.known,
            again.new_conversations,
            again.changed_conversations,
            again.absent_messages,
            again.absent_conversations
        ),
        (convs, 0, 0, 0, 0)
    );
    assert_eq!(
        u64::try_from(count(&db, "SELECT count(*) FROM conversation_versions")).unwrap(),
        convs
    );
}

#[test]
fn a_newer_copy_adds_a_second_layer_with_what_changed() {
    let (_d, db, clock) = db();
    import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    let records_before = count(&db, "SELECT count(*) FROM records");
    let v2 = import_path_job(
        &db,
        &clock,
        &fx("chatgpt_export/v2.zip"),
        None,
        Some("job_TEST"),
    )
    .unwrap();
    assert!(v2.re_export, "{v2:?}");
    assert!(v2.changed_conversations > 0, "{v2:?}");
    // the layers of this import carry the job and add up to what the pipeline counted
    let (layers, new, changed, absent): (i64, i64, i64, i64) = db
        .reader()
        .unwrap()
        .query_row(
            "SELECT count(*), coalesce(sum(new_count), 0), coalesce(sum(changed_count), 0),
                    coalesce(sum(absent_count), 0)
               FROM conversation_versions WHERE job_id = 'job_TEST'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        u64::try_from(layers).unwrap(),
        v2.changed_conversations + v2.new_conversations
    );
    assert_eq!(u64::try_from(new).unwrap(), v2.stats.new);
    assert_eq!(u64::try_from(changed).unwrap(), v2.stats.versions);
    assert_eq!(u64::try_from(absent).unwrap(), v2.absent_messages);
    // nothing was deleted: every record of the first import is still there
    assert!(count(&db, "SELECT count(*) FROM records") >= records_before);
    // what the newer copy lacks is only marked, with the job, and stays searchable
    assert_eq!(
        u64::try_from(count(
            &db,
            "SELECT count(*) FROM records WHERE json_extract(meta, '$.absent_since_export') = 'job_TEST'"
        ))
        .unwrap(),
        v2.absent_messages
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM records
              WHERE json_extract(meta, '$.absent_since_export') IS NOT NULL AND (hidden = 1 OR is_current = 0)"
        ),
        0
    );
}

#[test]
fn an_older_copy_imported_later_marks_nothing_as_gone() {
    let (_d, db, clock) = db();
    import_path(&db, &clock, &fx("chatgpt_export/v2.zip"), None).unwrap();
    let old = import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    assert!(old.re_export);
    // messages and conversations that only the newer export has are later than anything in the
    // older one: it cannot say they were removed
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM records r
              WHERE json_extract(r.meta, '$.absent_since_export') IS NOT NULL
                AND coalesce(r.claimed_at, r.sealed_at) >
                    (SELECT max(coalesce(x.claimed_at, 0)) FROM records x
                      WHERE x.conversation_id = r.conversation_id
                        AND json_extract(x.meta, '$.absent_since_export') IS NULL)"
        ),
        0
    );
    assert_eq!(old.absent_conversations, 0, "{old:?}");
}

#[test]
fn a_message_missing_from_a_newer_export_is_kept_and_marked() {
    use cortex_core::ingest::versions;
    let (_d, db, clock) = db();
    import_path(&db, &clock, &fx("chatgpt_export/v1.zip"), None).unwrap();
    let w = db.writer();
    let (conv, source, kind, n): (String, String, String, i64) = w
        .query_row(
            "SELECT c.id, c.source_id, s.kind, c.message_count FROM conversations c
               JOIN sources s ON s.id = c.source_id ORDER BY c.message_count DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert!(n >= 2);
    let mut ids: Vec<(String, String)> = {
        let mut st = w
            .prepare(
                "SELECT id, external_id FROM records
                  WHERE conversation_id = ?1 AND is_current = 1 ORDER BY position",
            )
            .unwrap();
        let rows = st
            .query_map([&conv], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    };
    let (gone_id, _) = ids.remove(0);
    let still: std::collections::HashSet<String> = ids.into_iter().map(|(_, e)| e).collect();
    let seen = versions::Seen {
        conv_id: &conv,
        source_id: &source,
        source_kind: &kind,
        job_id: Some("job_NEWER"),
        title: None,
        external_ids: &still,
        latest_ms: Some(i64::MAX),
        new: 0,
        changed: 0,
    };
    let layer = versions::note_export(&w, &seen, T0 + 1).unwrap();
    assert_eq!((layer.version, layer.absent), (Some(2), 1));
    let (mark, hidden, current): (String, i64, i64) = w
        .query_row(
            "SELECT json_extract(meta, '$.absent_since_export'), hidden, is_current FROM records WHERE id = ?1",
            [&gone_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((mark.as_str(), hidden, current), ("job_NEWER", 0, 1));
    let absent_count: i64 = w
        .query_row(
            "SELECT absent_count FROM conversation_versions WHERE conversation_id = ?1 AND version = 2",
            [&conv],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(absent_count, 1);
    // the same export seen again marks nothing twice and writes no third layer
    let again = versions::note_export(&w, &seen, T0 + 2).unwrap();
    assert_eq!((again.version, again.absent), (None, 0));
    // a kind that does not export whole accounts never says that something is gone
    let takeout = versions::Seen {
        source_kind: "gemini_takeout",
        ..seen
    };
    let empty = std::collections::HashSet::new();
    let none = versions::note_export(
        &w,
        &versions::Seen {
            external_ids: &empty,
            ..takeout
        },
        T0 + 3,
    )
    .unwrap();
    assert_eq!(none.absent, 0);
    // the seals of the record still verify: nothing sealed was touched
    let l = Ledger::load(&w, &clock).unwrap();
    assert_eq!(
        cortex_core::verify::verify(&w, &l, true).unwrap().result(),
        "ok"
    );
}
