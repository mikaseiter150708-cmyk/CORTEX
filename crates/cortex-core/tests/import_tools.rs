//! Importers of the comparison tools (02 §1 "Import:" lines, 04 §15.12, §15.17, §15.19, §15.20;
//! D-079): Notion, Tana, Capacities, Logseq, Roam, Heptabase, Mem, Reflect, mymind, Kindle,
//! Readwise, Pocket, Todoist, Things, Day One. Every fixture is an invented export under
//! `tests/fixtures/ingest/<kind>/` (made by `scripts/make_import_fixtures.py`); everything goes
//! through the shared pipeline (recognition, dedupe, claimed dates, seal, ledger). 04 tests 23, 34
//! and 35 are here; the echo rule for these kinds is in `echo_rule.rs`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::panic,
    clippy::items_after_statements,
    reason = "tests"
)]

use cortex_core::clock::{Clock as _, TestClock};
use cortex_core::db::Db;
use cortex_core::ingest::registry::{self, ImportReport};
use cortex_core::ingest::text::FileOptions;
use cortex_core::ingest::{day_one, kindle, readwise, Parsed};
use cortex_core::ledger::Ledger;
use cortex_core::{record, verify};
use serde_json::Value;
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich

struct Env {
    dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn env() -> Env {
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
    Env { dir, db, clock }
}

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            copy(&e.path(), &to.join(e.file_name()));
        }
    } else {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
    }
}

/// A copy of the fixture, recognised without a question and imported through the registry.
fn import(env: &Env, fixture: &str, kind: &str) -> ImportReport {
    let src = fx(fixture);
    let at = env.dir.path().join("in").join(fixture);
    copy(&src, &at);
    assert_eq!(
        registry::sure_kind(&at).unwrap(),
        kind,
        "{fixture} is recognised by content as {kind}: {:?}",
        registry::detect(&at).unwrap()
    );
    registry::import_path(&env.db, &env.clock, &at, None).unwrap()
}

fn zurich() -> FileOptions<'static> {
    FileOptions {
        tz: jiff::tz::TimeZone::get("Europe/Zurich").ok(),
        ..FileOptions::default()
    }
}

fn store(env: &Env, kind: &str, parsed: Vec<Parsed>) -> ImportReport {
    let src = {
        let w = env.db.writer();
        record::ensure_source(&w, kind, kind, Some("fixture"), env.clock.now_ms()).unwrap()
    };
    registry::store_parsed(&env.db, &env.clock, &src, kind, parsed, None).unwrap()
}

/// `(text, speaker, author, claimed_at, meta)` of the current records of a kind, in order.
fn rows(env: &Env, kind: &str) -> Vec<(String, String, String, Option<i64>, Value)> {
    let r = env.db.reader().unwrap();
    let mut st = r
        .prepare(
            "SELECT r.text, r.speaker, r.author, r.claimed_at, r.meta FROM records r
               JOIN sources s ON s.id = r.source_id
              WHERE s.kind = ?1 AND r.is_current = 1 ORDER BY r.num",
        )
        .unwrap();
    st.query_map([kind], |x| {
        Ok((
            x.get(0)?,
            x.get(1)?,
            x.get(2)?,
            x.get(3)?,
            serde_json::from_str::<Value>(&x.get::<_, String>(4)?).unwrap(),
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn one(env: &Env, sql: &str) -> i64 {
    env.db
        .reader()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

fn ms(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn find<'a>(
    rows: &'a [(String, String, String, Option<i64>, Value)],
    needle: &str,
) -> &'a (String, String, String, Option<i64>, Value) {
    rows.iter()
        .find(|r| r.0.contains(needle))
        .unwrap_or_else(|| panic!("a record holds {needle:?}"))
}

/// Every new kind is recognised by content, imports, seals, and a second import of the same
/// export adds nothing (dedupe).
#[test]
fn every_tool_imports_and_reimports_without_duplicates() {
    let cases = [
        ("notion/export.zip", "notion"),
        ("tana/workspace.json", "tana"),
        ("capacities", "capacities"),
        ("logseq", "logseq"),
        ("roam/lena-graph.json", "roam"),
        ("heptabase", "heptabase"),
        ("mem/mems.json", "mem"),
        ("reflect/reflect-export.json", "reflect"),
        ("mymind", "mymind"),
        ("kindle/My Clippings.txt", "kindle"),
        ("readwise/export.csv", "readwise"),
        ("pocket/ril_export.html", "pocket"),
        ("pocket/part_000000.csv", "pocket"),
        ("todoist/Atlas.csv", "todoist"),
        ("things/main.sqlite", "things"),
        ("day_one/export.zip", "day_one"),
    ];
    for (fixture, kind) in cases {
        let env = env();
        let first = import(&env, fixture, kind);
        assert!(first.stats.new > 0, "{kind}: records came in: {first:?}");
        let again = registry::import_path(
            &env.db,
            &env.clock,
            &env.dir.path().join("in").join(fixture),
            Some(kind),
        )
        .unwrap();
        assert_eq!(again.stats.new, 0, "{kind}: nothing new the second time");
        assert_eq!(again.stats.versions, 0, "{kind}");
        assert!(again.re_export, "{kind}: the same export again");
        let unsealed = one(
            &env,
            "SELECT count(*) FROM records WHERE ledger_seq IS NULL AND hidden = 0",
        );
        assert_eq!(unsealed, 0, "{kind}: every record has its ledger entry");
        let w = env.db.writer();
        let l = Ledger::load(&w, &env.clock).unwrap();
        assert_eq!(
            verify::verify(&w, &l, true).unwrap().result(),
            "ok",
            "{kind}: ledger verifies"
        );
    }
}

#[test]
fn notion_pages_properties_links_and_databases() {
    let env = env();
    let parsed =
        cortex_core::ingest::notion::parse_with(&fx("notion/export.zip"), &zurich()).unwrap();
    store(&env, "notion", parsed);
    let rs = rows(&env, "notion");
    let atlas = find(&rs, "offline mode ships before");
    assert!(
        !atlas.0.contains("Status: Active"),
        "property lines leave the text"
    );
    assert!(
        atlas
            .0
            .contains("notion://1b2c3d4e5f60718293a4b5c6d7e8f90a"),
        "{}",
        atlas.0
    );
    assert_eq!(
        atlas.3,
        Some(ms("2026-03-03T08:12:00Z")),
        "Created: 9:12 AM Zurich"
    );
    assert_eq!((atlas.1.as_str(), atlas.2.as_str()), ("user", "human"));
    // no Created property: the date stays unknown, never the time of the ZIP entry
    let plan = find(&rs, "private beta with twelve testers");
    assert_eq!(plan.3, None, "Notion exports no creation date");
    // the database: the _all.csv wins, one record per row with its Created column
    let row = find(&rs, "Name: Deep Focus");
    assert!(row.0.contains("Notes: Chapter four"), "{}", row.0);
    assert_eq!(row.3, Some(ms("2026-03-01T19:00:00Z")));
    assert_eq!(
        rs.iter().filter(|r| r.0.starts_with("Name: ")).count(),
        3,
        "2 reading rows + 1 project row"
    );
    assert!(
        plan.0.contains("Week one: private beta"),
        "a page outside a database has no properties"
    );
    let props: String = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT json_extract(meta, '$.properties.Status') FROM conversations WHERE external_id = 'page:0a1b2c3d4e5f60718293a4b5c6d7e8f9'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(props, "Active");
}

#[test]
fn tana_nodes_become_outlines_with_supertag_types() {
    let env = env();
    import(&env, "tana/workspace.json", "tana");
    let rs = rows(&env, "tana");
    let kickoff = find(&rs, "Atlas kickoff");
    assert!(
        kickoff
            .0
            .contains("- Offline mode ships before the share sheet\n  - Sync conflicts"),
        "{}",
        kickoff.0
    );
    assert_eq!(kickoff.3, Some(ms("2026-03-03T09:00:00Z")));
    let (ty, conv_n): (String, i64) = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT json_extract(meta, '$.type'), (SELECT count(*) FROM conversations c JOIN sources s ON s.id = c.source_id WHERE s.kind = 'tana')
               FROM conversations WHERE external_id = 'node:d1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(ty, "meeting", "supertag → type");
    assert_eq!(
        conv_n, 2,
        "two top-level nodes; metanodes, tuples and tag definitions are no documents"
    );
    assert!(!rs.iter().any(|r| r.0.contains("SYS_A13")));
}

#[test]
fn logseq_graph_reads_pages_and_journals_not_backups() {
    let env = env();
    let parsed = cortex_core::ingest::logseq::parse_with(&fx("logseq"), &zurich()).unwrap();
    store(&env, "logseq", parsed);
    let rs = rows(&env, "logseq");
    assert!(
        !rs.iter().any(|r| r.0.contains("old backup copy")),
        "logseq/bak/ is never read"
    );
    let atlas = find(&rs, "Offline mode ships before the share sheet");
    assert!(!atlas.0.contains("id::"), "block ids leave the text");
    let refs: String = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT json_extract(meta, '$.block_refs[0]') FROM conversations WHERE external_id = 'page:pages/Atlas.md'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(refs, "6650a1b2-0000-4000-8000-000000000001");
    let journal = find(&rs, "Talked with Ines");
    assert_eq!(
        journal.3,
        Some(ms("2026-03-03T11:00:00Z")),
        "journal date, noon Zurich"
    );
    assert_eq!(journal.4["day_only"], Value::Null);
}

#[test]
fn roam_capacities_heptabase_mem_reflect_keep_their_dates() {
    let env = env();
    import(&env, "roam/lena-graph.json", "roam");
    import(&env, "capacities", "capacities");
    import(&env, "heptabase", "heptabase");
    import(&env, "mem/mems.json", "mem");
    import(&env, "reflect/reflect-export.json", "reflect");
    let roam = rows(&env, "roam");
    let a = find(&roam, "Offline mode ships before");
    assert_eq!(a.3, Some(ms("2026-03-03T08:30:00Z")));
    let cap = rows(&env, "capacities");
    let ines = find(&cap, "prefers written feedback");
    assert_eq!(ines.3, Some(ms("2026-03-02T17:00:00Z")));
    let ty: String = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT json_extract(c.meta, '$.type') FROM conversations c JOIN sources s ON s.id = c.source_id
              WHERE s.kind = 'capacities' AND c.title = 'Ines Varga'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ty, "Person", "the object type from the frontmatter");
    let hb = rows(&env, "heptabase");
    let card = find(
        &hb,
        "Everything the person writes must work without a network",
    );
    assert_eq!(card.3, Some(ms("2026-03-02T16:00:00Z")));
    let wb: String = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT json_extract(meta, '$.whiteboards[0].whiteboard') || ':' || json_extract(meta, '$.whiteboards[0].x') || ':' || json_extract(meta, '$.connected_to[0]')
               FROM conversations WHERE external_id = 'card:c-0001'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        wb, "Atlas launch:120:Share sheet",
        "whiteboard place and connection"
    );
    let mem = rows(&env, "mem");
    assert_eq!(
        find(&mem, "One price for everyone").3,
        Some(ms("2026-03-02T19:40:00Z"))
    );
    let rf = rows(&env, "reflect");
    assert_eq!(
        find(&rf, "beta stays private").3,
        Some(ms("2026-03-03T20:10:00Z"))
    );
    for kind in ["roam", "capacities", "heptabase", "mem", "reflect"] {
        assert!(
            rows(&env, kind).iter().all(|r| r.2 == "human"),
            "{kind}: notes are the person's by default (04 §13.3)"
        );
    }
}

#[test]
fn mymind_pocket_todoist_things_split_whose_words() {
    let env = env();
    import(&env, "mymind", "mymind");
    import(&env, "pocket/ril_export.html", "pocket");
    import(&env, "todoist/Atlas.csv", "todoist");
    import(&env, "things/main.sqlite", "things");
    let mm = rows(&env, "mymind");
    assert_eq!(
        find(&mm, "forces thinking").2,
        "quoted",
        "an article is someone else's"
    );
    assert_eq!(
        find(&mm, "Fits the essay").2,
        "human",
        "the note on it is the person's"
    );
    assert_eq!(
        find(&mm, "Ask Ines whether").2,
        "human",
        "a Note card is the person's"
    );
    let pocket = rows(&env, "pocket");
    let slow = find(&pocket, "Slow tools");
    assert_eq!(slow.2, "quoted");
    assert!(
        !slow.0.contains("utm_source"),
        "tracking parameters go: {}",
        slow.0
    );
    assert_eq!(slow.3, Some(1_772_395_200_000));
    assert_eq!(find(&pocket, "Calm software").4["status"], "archive");
    let todo = rows(&env, "todoist");
    let invoice = find(&todo, "Send the invoice");
    assert_eq!(invoice.3, None, "Todoist's CSV has no creation date");
    assert_eq!(invoice.4["section"], "Launch");
    assert_eq!(invoice.4["due"], "every friday");
    let kinds: i64 = one(
        &env,
        "SELECT count(*) FROM records r JOIN sources s ON s.id = r.source_id WHERE s.kind IN ('todoist','things') AND r.kind = 'plan'",
    );
    assert_eq!(kinds, 5, "3 Todoist tasks and 2 Things tasks are plans");
    let comment_link = one(
        &env,
        "SELECT count(*) FROM links l JOIN records a ON a.id = l.from_id JOIN records b ON b.id = l.to_id
          WHERE l.rel = 'relates_to' AND a.text = 'Remember the new address' AND b.text LIKE 'Send the invoice%'",
    );
    assert_eq!(comment_link, 1, "a comment is linked to its task");
    let things = rows(&env, "things");
    assert!(
        !things.iter().any(|r| r.0.contains("in the trash")),
        "trashed tasks stay out"
    );
    let sync = find(&things, "Fix the sync conflicts");
    assert_eq!(sync.3, Some(ms("2026-03-03T08:01:00Z")));
    assert_eq!(sync.4["tags"][0], "atlas");
    assert_eq!(find(&things, "Book the room").4["state"], "done");
}

/// 04 test 34: BOM gone; en and de meta lines; of the extended highlight only the longer; the note
/// `human` with a `relates_to` link to its highlight; the bookmark missing.
#[test]
fn t34_kindle_clippings() {
    let env = env();
    let parsed = kindle::parse_with(&fx("kindle/My Clippings.txt"), &zurich()).unwrap();
    store(&env, "kindle", parsed);
    let rs = rows(&env, "kindle");
    assert_eq!(
        rs.len(),
        4,
        "2 highlights + 2 notes; the shorter highlight and the bookmark are not there: {rs:?}"
    );
    assert!(rs.iter().all(|r| !r.0.starts_with('\u{feff}')));
    let long = find(&rs, "Protect the morning");
    assert_eq!((long.1.as_str(), long.2.as_str()), ("other", "quoted"));
    assert_eq!(
        long.3,
        Some(ms("2026-03-02T20:16:30Z")),
        "en: Added on Monday, 2 March 2026 21:16:30 (Zurich)"
    );
    let de = find(&rs, "Denken erzwingt");
    assert_eq!(
        de.3,
        Some(ms("2026-03-03T07:05:11Z")),
        "de: Hinzugefügt am Dienstag, 3. März 2026 08:05:11"
    );
    let note = find(&rs, "Atlas focus blocks");
    assert_eq!((note.1.as_str(), note.2.as_str()), ("user", "human"));
    let linked = one(
        &env,
        "SELECT count(*) FROM links l JOIN records a ON a.id = l.from_id JOIN records b ON b.id = l.to_id
          WHERE l.rel = 'relates_to' AND a.text LIKE 'Use this for the Atlas%' AND b.text LIKE '%Protect the morning.'",
    );
    assert_eq!(
        linked, 1,
        "the note relates to the highlight whose range holds it"
    );
    let de_link = one(
        &env,
        "SELECT count(*) FROM links l JOIN records a ON a.id = l.from_id WHERE l.rel = 'relates_to' AND a.text LIKE 'Passt zum Essay%'",
    );
    assert_eq!(de_link, 1);
}

/// 04 test 35: Readwise after Kindle — the duplicate highlight is only a `record_aliases` row,
/// no new record.
#[test]
fn t35_readwise_after_kindle_is_an_alias() {
    let env = env();
    store(
        &env,
        "kindle",
        kindle::parse_with(&fx("kindle/My Clippings.txt"), &zurich()).unwrap(),
    );
    let before = one(
        &env,
        "SELECT count(*) FROM records WHERE text LIKE '%Protect the morning.'",
    );
    assert_eq!(before, 1);
    let rep = store(
        &env,
        "readwise",
        readwise::parse_with(&fx("readwise/export.csv"), &zurich()).unwrap(),
    );
    let after = one(
        &env,
        "SELECT count(*) FROM records WHERE text LIKE '%Protect the morning.'",
    );
    assert_eq!(after, 1, "no second record of the same highlight");
    assert_eq!(rep.stats.aliases, 1, "{rep:?}");
    let alias = one(
        &env,
        "SELECT count(*) FROM record_aliases a JOIN records r ON r.id = a.record_id JOIN sources s ON s.id = a.source_id
          WHERE s.kind = 'readwise' AND r.text LIKE '%Protect the morning.'",
    );
    assert_eq!(alias, 1);
    // the other five highlights and two notes are new
    assert_eq!(rep.stats.new, 7, "{rep:?}");
    let note = one(
        &env,
        "SELECT count(*) FROM links l JOIN records a ON a.id = l.from_id WHERE l.rel = 'relates_to' AND a.text = 'rename the merge queue'",
    );
    assert_eq!(note, 1, "a Readwise note is linked to its highlight");
}

/// 04 test 23: two conversations (days in Europe/Zurich, not UTC); the photo attached;
/// `meta.location` there and not in what Recall hands to an AI.
#[test]
fn t23_day_one() {
    let env = env();
    store(
        &env,
        "day_one",
        day_one::parse_with(&fx("day_one/export.zip"), &zurich()).unwrap(),
    );
    let days: Vec<String> = {
        let r = env.db.reader().unwrap();
        let mut st = r
            .prepare("SELECT json_extract(c.meta, '$.day') FROM conversations c JOIN sources s ON s.id = c.source_id WHERE s.kind = 'day_one' ORDER BY 1")
            .unwrap();
        st.query_map([], |x| x.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(
        days,
        ["2026-03-03", "2026-03-04"],
        "23:40 UTC is already 4 March in Zurich"
    );
    let rs = rows(&env, "day_one");
    assert_eq!(rs.len(), 3);
    let run = find(&rs, "Morning run by the lake");
    assert!(run.0.contains("lake. Cold-ish."), "escapes gone: {}", run.0);
    assert!(run.0.contains("[photo]"));
    assert_eq!(
        run.4["attachments"][0]["path"],
        "photos/d4703b0dbc8ab64984f9a742174e1fb6.jpeg"
    );
    assert_eq!(run.4["attachments"][0]["present"], true);
    assert_eq!(run.4["location"]["latitude"], 47.37);
    assert!(rs.iter().all(|r| r.2 == "human"));
    // Recall and every AI payload read record text and the chunks made from it (04 S10), never
    // `meta`: the place is in neither
    struct Words;
    impl cortex_core::ingest::chunk::Tokens for Words {
        fn count(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }
    for r in &rs {
        let chunks = cortex_core::ingest::chunk::chunk(&r.0, &Words);
        assert_ne!(chunks.len(), 0);
        for c in chunks {
            let t: String =
                r.0.chars()
                    .skip(c.start_char)
                    .take(c.end_char - c.start_char)
                    .collect();
            assert!(!t.contains("47.37") && !t.contains("8.54"), "{t}");
        }
        assert!(!r.0.contains("47.37") && !r.0.contains("Switzerland"));
    }
}
