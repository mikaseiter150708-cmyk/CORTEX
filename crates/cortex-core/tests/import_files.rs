//! spec/04 test cases 18–20 and 36–40 for the file and document importers: `markdown`,
//! `obsidian`, `docx`, `pdf`, `image`, `csv`, `text`, `web`. No network, no system OCR: text
//! recognition is a stand-in, pages are read from saved files.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::format_push_string,
    reason = "tests"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ingest::image::{Ocr, OcrBlock};
use cortex_core::ingest::text::{FileOptions, Whose};
use cortex_core::ingest::{
    csv, docx, image, markdown, obsidian, pdf, store_batch, text, web, Capture, Parsed, Sniff,
    Stats,
};
use cortex_core::ledger::Ledger;
use cortex_core::{record, verify};
use serde_json::{json, Value};
use std::io::Write as _;
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich

/// The kinds of 04 §15.0 (in the schema since V0018; the insert below is a no-op kept for clarity).
const KINDS: &[(&str, &str)] = &[
    (markdown::KIND, markdown::FAMILY),
    (obsidian::KIND, obsidian::FAMILY),
    (docx::KIND, docx::FAMILY),
    (pdf::KIND, pdf::FAMILY),
    (image::KIND, image::FAMILY),
    (csv::KIND, csv::FAMILY),
    (text::KIND, text::FAMILY),
    (web::KIND, web::FAMILY),
];

struct Env {
    dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

impl Env {
    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
}

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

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

fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(T0, 10);
    {
        let w = db.writer();
        let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
        l.ensure_genesis(&w, "dev_TEST", None).unwrap();
        for (kind, family) in KINDS {
            w.execute(
                "INSERT OR IGNORE INTO source_kinds(kind, family, live, label, builtin) VALUES (?1, ?2, 0, ?1, 1)",
                [kind, family],
            )
            .unwrap();
        }
    }
    Env { dir, db, clock }
}

fn store(env: &Env, kind: &str, family: &str, parsed: &[Parsed], capture: Capture) -> Stats {
    let mut w = env.db.writer();
    let tx = w
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let ledger = Ledger::load(&tx, &env.clock).unwrap();
    let src = record::ensure_source(
        &tx,
        kind,
        kind,
        Some(&format!("test:{kind}")),
        env.clock.now_ms(),
    )
    .unwrap();
    let mut total = Stats::default();
    for p in parsed {
        let s = store_batch(
            &tx,
            &ledger,
            &src,
            kind,
            family,
            &p.conv,
            &p.messages,
            capture,
        )
        .unwrap();
        total.add(&s);
        total.ids.extend(s.ids);
    }
    tx.commit().unwrap();
    total
}

fn count(env: &Env, sql: &str) -> i64 {
    env.db
        .reader()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

fn ledger_is_green(env: &Env) {
    assert_eq!(
        count(env, "SELECT count(*) FROM records WHERE ledger_seq IS NULL"),
        0
    );
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

fn zurich() -> FileOptions<'static> {
    FileOptions {
        tz: Some(jiff::tz::TimeZone::get("Europe/Zurich").unwrap()),
        ..FileOptions::default()
    }
}

fn by_title<'a>(parsed: &'a [Parsed], title: &str) -> &'a Parsed {
    parsed
        .iter()
        .find(|p| p.conv.title.as_deref() == Some(title))
        .unwrap_or_else(|| {
            let titles: Vec<_> = parsed.iter().map(|p| &p.conv.title).collect();
            unreachable!("no document titled {title:?} in {titles:?}")
        })
}

fn total(parsed: &[Parsed]) -> u64 {
    parsed.iter().map(|p| p.messages.len() as u64).sum()
}

fn span_text(text: &str, span: &Value) -> String {
    let (a, b) = (
        usize::try_from(span["start"].as_u64().unwrap()).unwrap(),
        usize::try_from(span["end"].as_u64().unwrap()).unwrap(),
    );
    text.chars().skip(a).take(b - a).collect()
}

/// Stand-in for the `cortex-vision` helper: knows the two image fixtures and the scanned PDF.
struct FakeOcr;

impl Ocr for FakeOcr {
    fn image(&self, path: &Path) -> cortex_core::Result<Vec<OcrBlock>> {
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        if !name.contains("whiteboard") {
            return Ok(Vec::new());
        }
        Ok(vec![
            OcrBlock {
                text: "14 April".into(),
                conf: 0.91,
                bbox: [0.55, 0.42, 0.25, 0.08],
                page: 1,
            },
            OcrBlock {
                text: "Atlas v2 launch".into(),
                conf: 0.95,
                bbox: [0.1, 0.41, 0.4, 0.08],
                page: 1,
            },
            OcrBlock {
                text: "~~".into(),
                conf: 0.12,
                bbox: [0.8, 0.9, 0.05, 0.02],
                page: 1,
            },
        ])
    }

    fn pdf_page(&self, _path: &Path, page: u32) -> cortex_core::Result<Vec<OcrBlock>> {
        Ok(vec![OcrBlock {
            text: "Atlas field notes - scanned copy".into(),
            conf: 0.88,
            bbox: [0.1, 0.1, 0.7, 0.05],
            page,
        }])
    }
}

// ---------------------------------------------------------------------------------------------
// sniff
// ---------------------------------------------------------------------------------------------

#[test]
fn sniff_says_yes_to_its_own_and_no_to_the_other_families() {
    let s = |rel: &str| Sniff::of(&fx(rel)).unwrap();
    let all: [(&str, fn(&Sniff) -> Option<f32>); 8] = [
        ("markdown", markdown::sniff),
        ("obsidian", obsidian::sniff),
        ("docx", docx::sniff),
        ("pdf", pdf::sniff),
        ("image", image::sniff),
        ("csv", csv::sniff),
        ("text", text::sniff),
        ("web", web::sniff),
    ];
    // own fixtures: exactly the expected kind answers with the highest confidence
    for (rel, kind) in [
        ("markdown/notes", "markdown"),
        ("markdown/notes/Tidepool.md", "markdown"),
        ("obsidian/vault", "obsidian"),
        ("docx/tracked.docx", "docx"),
        ("pdf/text.pdf", "pdf"),
        ("pdf/scanned.pdf", "pdf"),
        ("image/whiteboard.png", "image"),
        ("image/blank.png", "image"),
        ("csv/semicolon_cp1252.csv", "csv"),
        ("text/plain.txt", "text"),
        ("text/note.rtf", "text"),
        ("text/page.html", "text"),
        ("web/article.html", "web"),
    ] {
        let sn = s(rel);
        let mut answers: Vec<(&str, f32)> = all
            .iter()
            .filter_map(|(k, f)| f(&sn).map(|c| (*k, c)))
            .collect();
        answers.sort_by(|a, b| b.1.total_cmp(&a.1));
        assert_eq!(
            answers.first().map(|a| a.0),
            Some(kind),
            "{rel}: {answers:?}"
        );
        assert!(answers[0].1 >= 0.3, "{rel}: {answers:?}");
        assert!(
            answers.get(1).is_none_or(|second| second.1 < answers[0].1),
            "{rel}: a tie {answers:?}"
        );
    }
    // the AI tools and chat exports of the other two families: nobody here claims them
    for rel in [
        "claude_code/projects/-Users-lena-code-atlas/s1.jsonl",
        "claude_code/projects",
        "claude_export/data.zip",
        "chatgpt_export/v1.zip",
        "chatgpt_export/cycle.json",
        "codex_cli/sessions",
        "gemini_cli/tmp",
        "telegram/full/result.json",
        "day_one/export.zip",
        "voice/memo.m4a",
    ] {
        let sn = s(rel);
        for (kind, f) in &all {
            assert_eq!(f(&sn), None, "{kind} must not claim {rel}");
        }
    }
    // text exports of other importers are plain text at most: a low answer they can outbid
    assert_eq!(text::sniff(&s("whatsapp/android_en_us.txt")), Some(0.5));
    assert!(csv::sniff(&s("readwise/export.csv")).is_some_and(|c| c <= 0.6));
}

// ---------------------------------------------------------------------------------------------
// obsidian (04 tests 18–20)
// ---------------------------------------------------------------------------------------------

#[test]
fn t18_obsidian_vault() {
    let env = setup();
    let vault = env.path("vault");
    copy_dir(&fx("obsidian/vault"), &vault);
    std::fs::write(
        vault.join("Loose end.md"),
        "See [[Nowhere]] and [[Atlas]]. Jump [up](#top), tagged (#real).\n",
    )
    .unwrap();
    std::fs::create_dir_all(vault.join(".trash")).unwrap();
    std::fs::write(vault.join(".trash/gone.md"), "deleted in Obsidian").unwrap();
    std::fs::create_dir_all(vault.join("CORTEX")).unwrap();
    std::fs::write(vault.join("CORTEX/own note.md"), "written by CORTEX itself").unwrap();
    #[cfg(unix)]
    {
        std::fs::write(env.path("outside.md"), "not part of the vault").unwrap();
        std::os::unix::fs::symlink(env.path("outside.md"), vault.join("link.md")).unwrap();
    }
    let parsed = obsidian::parse_with(&vault, &zurich()).unwrap();
    let mut titles: Vec<&str> = parsed
        .iter()
        .filter_map(|p| p.conv.title.as_deref())
        .collect();
    titles.sort_unstable();
    assert_eq!(
        titles,
        [
            "2026-03-03",
            "Atlas",
            "Broken frontmatter",
            "Latin1",
            "Links in code",
            "Loose end",
            "Merge queue",
            "Tags edge cases"
        ],
        "Archive/ (userIgnoreFilters), .trash/, CORTEX/ and the symlink are left out"
    );

    // frontmatter: tags as a list, aliases, `created` with offset
    let atlas = by_title(&parsed, "Atlas");
    assert_eq!(atlas.conv.meta["tags"], json!(["atlas", "sync"]));
    assert_eq!(atlas.conv.meta["aliases"], json!(["Atlas engine"]));
    assert_eq!(atlas.conv.meta["claimed_from"], "frontmatter");
    assert_eq!(atlas.conv.meta["path"], "Atlas.md");
    assert_eq!(
        atlas.messages.len(),
        1,
        "two short sections merge (04 §2.1)"
    );
    let m = &atlas.messages[0];
    assert_eq!((m.speaker.as_str(), m.author.as_str()), ("user", "human"));
    assert!(m.is_file);
    assert_eq!(
        m.claimed_at_ms,
        Some(1_768_464_720_000),
        "2026-01-15T09:12:00+01:00"
    );
    assert_eq!(m.meta["tz"], "+01:00");
    assert!(m.text.starts_with("# Atlas\n\nThe sync engine."));
    assert!(m.text.contains("## Open\n\n- [ ] Test empty logs ^t1"));
    assert_eq!(m.meta["section_path"], json!(["Atlas"]));

    // all five wiki-link forms plus the note embed, resolved like Obsidian does
    let queue = by_title(&parsed, "Merge queue");
    let links = m.meta["links"].as_array().unwrap();
    let shape: Vec<(Option<&str>, Option<&str>, Option<&str>, bool)> = links
        .iter()
        .map(|l| {
            (
                l["heading"].as_str(),
                l["block"].as_str(),
                l["display"].as_str(),
                l["embed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (None, None, None, false),
            (None, None, Some("the queue"), false),
            (Some("Design"), None, None, false),
            (None, Some("q1"), None, false),
            (None, None, None, true),
            (Some("Design"), None, None, true),
        ]
    );
    for (i, l) in links.iter().enumerate() {
        if i == 4 {
            assert_eq!(
                (l["target"].as_str(), l["to_path"].as_str()),
                (Some("board.png"), Some("board.png"))
            );
            assert_eq!(l["to"], Value::Null, "an attachment, not a note");
        } else {
            assert_eq!(l["to_path"], "Merge queue.md");
            assert_eq!(l["to"].as_str(), Some(queue.conv.external_id.as_str()));
        }
        assert_eq!(l["rel"], "mentions");
    }
    assert_eq!(m.meta.get("unresolved_links"), None);
    let loose = &by_title(&parsed, "Loose end").messages[0];
    assert_eq!(loose.meta["unresolved_links"], json!(["Nowhere"]));
    assert_eq!(loose.meta["links"].as_array().unwrap().len(), 2);
    assert_eq!(
        loose.meta["tags"],
        json!(["real"]),
        "a link anchor is not a tag"
    );
    let in_code = &by_title(&parsed, "Links in code").messages[0];
    let targets: Vec<&str> = in_code.meta["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["target"].as_str().unwrap())
        .collect();
    assert_eq!(
        targets,
        ["Atlas"],
        "links inside inline and fenced code are not links"
    );

    // tags: from text and frontmatter; not from code, URLs, #123 or headings
    assert_eq!(
        by_title(&parsed, "Tags edge cases").messages[0].meta["tags"],
        json!(["idea", "tag/sub"])
    );
    assert_eq!(
        queue.messages[0].meta["tags"],
        json!(["atlas", "queue", "design/merge"])
    );
    assert_eq!(
        queue.conv.meta["tags"],
        json!(["atlas", "queue"]),
        "tags as a comma string"
    );

    // block ids and tasks
    assert_eq!(queue.messages[0].meta["block_ids"], json!(["q1"]));
    assert_eq!(m.meta["block_ids"], json!(["t1"]));
    assert_eq!(
        m.meta["tasks"],
        json!([{"text": "Test empty logs", "done": false}, {"text": "Pick Tauri", "done": true}])
    );

    // daily note: the day at 12:00 local
    let day = by_title(&parsed, "2026-03-03");
    assert_eq!(day.conv.meta["daily_note"], "2026-03-03");
    assert_eq!(day.conv.meta["claimed_from"], "daily_note");
    assert_eq!(day.conv.meta["tz_assumed"], "Europe/Zurich");
    assert_eq!(
        day.messages[0].claimed_at_ms,
        Some(1_772_535_600_000),
        "11:00 UTC"
    );

    // broken frontmatter: warned, kept as text, still imported
    let broken = by_title(&parsed, "Broken frontmatter");
    assert_eq!(broken.conv.meta["warnings"]["W_FRONTMATTER"], 1);
    assert!(broken.messages[0].text.starts_with("---\ntags: [unclosed"));
    assert!(broken.messages[0]
        .text
        .ends_with("Body survives a broken frontmatter."));

    // Latin-1 file: converted, encoding noted
    let latin = by_title(&parsed, "Latin1");
    assert_eq!(latin.conv.meta["encoding"], "windows-1252");
    assert_eq!(
        latin.messages[0].text,
        "Grüsse aus Zürich - Kaffee für 3 EUR."
    );

    // end to end, twice
    let first = store(
        &env,
        obsidian::KIND,
        obsidian::FAMILY,
        &parsed,
        Capture::Import,
    );
    assert_eq!((first.new, first.duplicates, first.versions), (8, 0, 0));
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 8);
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE kind = 'file' AND author = 'human' AND verified = 0"),
        8
    );
    let again = obsidian::parse_with(&vault, &zurich()).unwrap();
    let second = store(
        &env,
        obsidian::KIND,
        obsidian::FAMILY,
        &again,
        Capture::Import,
    );
    assert_eq!((second.new, second.duplicates, second.versions), (0, 8, 0));
    ledger_is_green(&env);
}

#[test]
fn t19_t20_changed_section_and_moved_note() {
    let env = setup();
    let vault = env.path("vault");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
    let para = |word: &str| format!("{word} ").repeat(60);
    let note = |second: &str| {
        format!(
            "# Sync\n\n{}\n\n## Queue\n\n{}\n\n## Clock\n\n{}\n",
            para("sync"),
            second,
            para("clock")
        )
    };
    std::fs::write(vault.join("Design.md"), note(&para("queue"))).unwrap();
    let v1 = obsidian::parse_with(&vault, &zurich()).unwrap();
    let keys: Vec<&str> = v1[0]
        .messages
        .iter()
        .map(|m| m.meta["section_key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["Sync#1", "Sync/Queue#1", "Sync/Clock#1"]);
    assert_eq!(
        v1[0].messages[1].meta["section_path"],
        json!(["Sync", "Queue"])
    );
    assert_eq!(
        store(&env, obsidian::KIND, obsidian::FAMILY, &v1, Capture::Import).new,
        3
    );

    // 20: one section changes -> exactly one new version (ledger amend), the others untouched
    std::fs::write(vault.join("Design.md"), note(&para("ordered"))).unwrap();
    let v2 = obsidian::parse_with(&vault, &zurich()).unwrap();
    let s = store(&env, obsidian::KIND, obsidian::FAMILY, &v2, Capture::Import);
    assert_eq!((s.new, s.versions, s.duplicates), (0, 1, 2));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend' AND refers_to_seq IS NOT NULL"
        ),
        1
    );
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE is_current = 0"),
        1
    );
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE version_of IS NOT NULL AND is_current = 1 AND text LIKE '%ordered ordered%'"),
        1
    );
    // the same content again (the write path of CORTEX itself): nothing new
    let s = store(&env, obsidian::KIND, obsidian::FAMILY, &v2, Capture::Import);
    assert_eq!((s.new, s.versions, s.duplicates), (0, 0, 3));

    // 19: the note moves; told where it was first seen, it stays the same conversation
    std::fs::create_dir_all(vault.join("Atlas")).unwrap();
    std::fs::rename(vault.join("Design.md"), vault.join("Atlas/Design notes.md")).unwrap();
    let opts = FileOptions {
        moved_from: vec![(vault.join("Atlas/Design notes.md"), vault.join("Design.md"))],
        ..zurich()
    };
    let moved = obsidian::parse_with(&vault, &opts).unwrap();
    assert_eq!(moved[0].conv.external_id, v1[0].conv.external_id);
    assert_eq!(moved[0].conv.meta["path"], "Atlas/Design notes.md");
    let s = store(
        &env,
        obsidian::KIND,
        obsidian::FAMILY,
        &moved,
        Capture::Import,
    );
    assert_eq!((s.new, s.versions, s.duplicates), (0, 0, 3));
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 1);
    ledger_is_green(&env);
}

#[test]
fn obsidian_canvas_periodic_notes_and_sync_conflicts() {
    let env = setup();
    let vault = env.path("vault");
    std::fs::create_dir_all(vault.join(".obsidian/plugins/periodic-notes")).unwrap();
    std::fs::write(
        vault.join(".obsidian/plugins/periodic-notes/data.json"),
        r#"{"daily":{"enabled":true,"folder":"Tage","format":"DD.MM.YYYY"}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(vault.join("Tage")).unwrap();
    std::fs::write(vault.join("Tage/05.03.2026.md"), "Pier walk with Ines.\n").unwrap();
    std::fs::write(
        vault.join("Atlas (conflicted copy).md"),
        "An older copy from the sync service.\n",
    )
    .unwrap();
    std::fs::write(
        vault.join("Board.canvas"),
        r#"{"nodes":[{"id":"n1","type":"text","text":"Ship Atlas v2 #launch [[Tage/05.03.2026]]"},
            {"id":"n2","type":"file","file":"Atlas.md"},{"id":"n3","type":"text","text":"Ask Ines"}],"edges":[]}"#,
    )
    .unwrap();
    assert_eq!(obsidian::sniff(&Sniff::of(&vault).unwrap()), Some(0.95));
    let parsed = obsidian::parse_with(&vault, &zurich()).unwrap();
    assert_eq!(parsed.len(), 3);

    // the daily-note format of the Periodic Notes plugin
    let day = by_title(&parsed, "05.03.2026");
    assert_eq!(day.conv.meta["daily_note"], "2026-03-05");
    assert_eq!(day.messages[0].claimed_at_ms, Some(1_772_708_400_000));
    // a conflict copy of a sync service is imported and marked
    let copy = by_title(&parsed, "Atlas (conflicted copy)");
    assert_eq!(copy.conv.meta["sync_conflict"], true);
    assert_eq!(copy.conv.meta.get("daily_note"), None);
    // the text cards of a canvas are records; file cards are not
    let board = by_title(&parsed, "Board");
    assert_eq!(board.conv.meta["canvas"], true);
    assert_eq!(board.messages.len(), 2);
    assert!(board.messages[0]
        .external_id
        .ends_with("#Board.canvas#node:n1"));
    assert_eq!(board.messages[0].meta["tags"], json!(["launch"]));
    assert_eq!(
        board.messages[0].meta["links"][0]["to_path"],
        "Tage/05.03.2026.md"
    );
    assert_eq!(board.messages[1].text, "Ask Ines");

    let s = store(
        &env,
        obsidian::KIND,
        obsidian::FAMILY,
        &parsed,
        Capture::Import,
    );
    assert_eq!((s.new, s.duplicates), (4, 0));
    // not a vault: the obsidian parser refuses, the markdown parser takes the folder
    assert!(obsidian::parse(&fx("markdown/notes")).is_err());
    ledger_is_green(&env);
}

// ---------------------------------------------------------------------------------------------
// markdown
// ---------------------------------------------------------------------------------------------

#[test]
fn markdown_folder() {
    let env = setup();
    let notes = fx("markdown/notes");
    let parsed = markdown::parse_with(&notes, &zurich()).unwrap();
    assert_eq!(parsed.len(), 5);

    let tide = by_title(&parsed, "Tidepool overview");
    assert_eq!(tide.conv.meta["path"], "Tidepool.md");
    assert_eq!(tide.conv.meta["frontmatter"], json!({"status": "draft"}));
    assert_eq!(tide.conv.meta["tags"], json!(["tidepool", "sensors"]));
    assert_eq!(tide.conv.meta["authorship"], "mine");
    assert_eq!(tide.conv.meta["authorship_by"], "default");
    let keys: Vec<&str> = tide
        .messages
        .iter()
        .map(|m| m.meta["section_key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["Goals#1", "Goals/Sensors#1", "Open questions#1"]);
    for m in &tide.messages {
        assert_eq!(
            m.claimed_at_ms,
            Some(1_770_721_200_000),
            "2026-02-10, 12:00 in Zurich"
        );
        assert_eq!(m.meta["tz_assumed"], "Europe/Zurich");
        assert_eq!((m.speaker.as_str(), m.author.as_str()), ("user", "human"));
        assert!(m.external_id.ends_with(&format!(
            "#Tidepool.md#{}",
            m.meta["section_key"].as_str().unwrap()
        )));
        assert_eq!(
            m.dedupe_extra.as_ref().map(String::len),
            Some(8),
            "sha8 of the section text"
        );
    }
    assert!(
        !tide.messages[0].text.contains("status: draft"),
        "frontmatter is not text"
    );
    // a Markdown link to another note, URL-encoded
    let link = &tide.messages[1].meta["links"][0];
    assert_eq!(
        (link["target"].as_str(), link["display"].as_str()),
        (Some("Plan B.md"), Some("fallback plan"))
    );
    assert_eq!(
        link["to"].as_str(),
        Some(by_title(&parsed, "Plan B").conv.external_id.as_str())
    );
    assert_eq!(
        tide.messages[2].meta["tags"],
        json!(["tidepool", "sensors", "budget"])
    );

    // without a vault setting the default daily-note format still applies
    let day = by_title(&parsed, "2026-03-04");
    assert_eq!(day.conv.meta["daily_note"], "2026-03-04");
    assert_eq!(day.messages[0].claimed_at_ms, Some(1_772_622_000_000));
    assert_eq!(
        by_title(&parsed, "ideas").messages[0].meta["tasks"][0]["done"],
        false
    );

    // "Mixed": a section that names its source is someone else's; "Someone else's": all of it
    let mixed = markdown::parse_with(
        &notes,
        &FileOptions {
            whose: Some(Whose::Mixed),
            ..zurich()
        },
    )
    .unwrap();
    let reading = by_title(&mixed, "reading");
    let voices: Vec<(&str, &str)> = reading
        .messages
        .iter()
        .map(|m| (m.speaker.as_str(), m.author.as_str()))
        .collect();
    assert_eq!(voices, [("user", "human"), ("other", "quoted")]);
    assert_eq!(reading.conv.meta["authorship_by"], "hub");
    let others = markdown::parse_with(
        &notes,
        &FileOptions {
            whose: Some(Whose::Others),
            ..zurich()
        },
    )
    .unwrap();
    assert!(others
        .iter()
        .flat_map(|p| &p.messages)
        .all(|m| m.speaker == "other" && m.author == "quoted"));

    // a single note parses on its own, with the same ids as in its folder
    let single = markdown::parse_with(&notes.join("Tidepool.md"), &zurich()).unwrap();
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].conv.external_id, tide.conv.external_id);
    assert_eq!(
        single[0].messages[0].external_id,
        tide.messages[0].external_id
    );
    assert_eq!(
        single[0].messages[1].meta["unresolved_links"],
        json!(["Plan B.md"]),
        "the folder is not read"
    );

    let first = store(
        &env,
        markdown::KIND,
        markdown::FAMILY,
        &parsed,
        Capture::Import,
    );
    assert_eq!(first.new, total(&parsed));
    assert_eq!(first.new, 8);
    let second = store(
        &env,
        markdown::KIND,
        markdown::FAMILY,
        &parsed,
        Capture::Import,
    );
    assert_eq!((second.new, second.duplicates), (0, 8));
    assert_eq!(
        count(&env, "SELECT count(*) FROM records r JOIN conversations c ON c.id = r.conversation_id WHERE c.title = 'Tidepool overview' AND r.claimed_at = 1770721200000"),
        3
    );
    ledger_is_green(&env);
}

#[test]
fn markdown_long_sections_split_and_large_files_are_cut() {
    let env = setup();
    let dir = env.path("notes");
    std::fs::create_dir_all(&dir).unwrap();
    let weeks: Vec<String> = (1..=7)
        .map(|week| format!("Tidepool readings, week {week}. ").repeat(190))
        .collect();
    std::fs::write(
        dir.join("long.md"),
        format!("# Log\n\n{}\n", weeks.join("\n\n")),
    )
    .unwrap();
    let parsed = markdown::parse_with(&dir.join("long.md"), &zurich()).unwrap();
    let parts: Vec<(u16, &str)> = parsed[0]
        .messages
        .iter()
        .map(|m| (m.part, m.meta["section_key"].as_str().unwrap()))
        .collect();
    assert_eq!(
        parts,
        [(0, "Log#1"), (1, "Log#1"), (2, "Log#1"), (3, "Log#1")]
    );
    assert!(parsed[0]
        .messages
        .iter()
        .all(|m| m.text.chars().count() <= 12_000));
    assert!(
        parsed[0].messages[1]
            .text
            .starts_with("Tidepool readings, week 3."),
        "cut at a paragraph"
    );
    let s = store(
        &env,
        markdown::KIND,
        markdown::FAMILY,
        &parsed,
        Capture::Import,
    );
    assert_eq!((s.new, s.aliases), (4, 0));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE json_extract(meta, '$.truncated') IS NOT NULL"
        ),
        0
    );

    // over 5 MiB: only the first 5 MiB, with a warning
    let mut big = std::fs::File::create(dir.join("big.md")).unwrap();
    let line = format!("{}\n\n", "x".repeat(1022));
    for _ in 0..5_200 {
        big.write_all(line.as_bytes()).unwrap();
    }
    drop(big);
    let parsed = markdown::parse_with(&dir.join("big.md"), &zurich()).unwrap();
    assert_eq!(parsed[0].conv.meta["warnings"]["W_FILE_TOO_LARGE"], 1);
    let chars: usize = parsed[0].messages.iter().map(|m| m.text.len()).sum();
    assert!(chars <= 5 * 1024 * 1024 && chars > 4 * 1024 * 1024);
}

// ---------------------------------------------------------------------------------------------
// docx (04 test 36)
// ---------------------------------------------------------------------------------------------

/// Build a small Word document: `(style id, text)` per paragraph.
fn make_docx(paragraphs: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    let mut body = String::new();
    for (style, text) in paragraphs {
        let ppr = if style.is_empty() {
            String::new()
        } else {
            format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>")
        };
        body.push_str(&format!(
            "<w:p>{ppr}<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>"
        ));
    }
    z.start_file("[Content_Types].xml", o).unwrap();
    z.write_all(b"<Types/>").unwrap();
    z.start_file("word/document.xml", o).unwrap();
    z.write_all(
        format!("<?xml version=\"1.0\"?><w:document><w:body>{body}</w:body></w:document>")
            .as_bytes(),
    )
    .unwrap();
    z.start_file("word/styles.xml", o).unwrap();
    z.write_all(
        b"<w:styles><w:style w:type=\"paragraph\" w:styleId=\"berschrift1\"><w:name w:val=\"heading 1\"/></w:style>\
          <w:style w:type=\"paragraph\" w:styleId=\"berschrift2\"><w:name w:val=\"heading 2\"/></w:style></w:styles>",
    )
    .unwrap();
    z.finish().unwrap().into_inner()
}

#[test]
fn t36_docx_tracked_changes_comments_and_sections() {
    let env = setup();
    let file = env.path("tracked.docx");
    std::fs::copy(fx("docx/tracked.docx"), &file).unwrap();
    let parsed = docx::parse(&file).unwrap();
    assert_eq!(parsed.len(), 1);
    let doc = &parsed[0];
    assert_eq!(doc.conv.title.as_deref(), Some("tracked"));
    assert_eq!(doc.conv.meta["creator"], "Lena Hart");
    assert_eq!(doc.conv.meta["last_modified_by"], "Max Muster");
    assert_eq!(doc.conv.meta["claimed_from"], "dcterms:created");
    assert_eq!(
        doc.messages.len(),
        2,
        "the document (short sections merge) and the comment"
    );

    let body = &doc.messages[0];
    assert_eq!(
        body.text,
        "# Atlas launch plan\n\nThe launch is planned for 14 April.\n\n## Risks\n\n\
         Main risk: replication on slow networks and the pricing page.\n\n\
         | Task | Owner |\n| --- | --- |\n| Release notes | Lena |"
    );
    assert!(!body.text.contains("the logo"), "w:del is not imported");
    assert_eq!(
        (body.speaker.as_str(), body.author.as_str()),
        ("user", "human")
    );
    assert_eq!(
        body.claimed_at_ms,
        Some(1_772_442_000_000),
        "dcterms:created 2026-03-02T09:00:00Z"
    );
    assert_eq!(body.meta["section_key"], "Atlas launch plan#1");
    let spans = body.meta["authorship_spans"].as_array().unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(
        span_text(&body.text, &spans[0]),
        "replication on slow networks "
    );
    assert_eq!(spans[0]["author"], "quoted");
    assert_eq!(spans[0]["reason"], "tracked_insert");
    assert_eq!(spans[0]["name"], "Max Muster");

    let comment = &doc.messages[1];
    assert_eq!(
        comment.text,
        "Pricing is not a launch risk, the onboarding is."
    );
    assert_eq!(
        (comment.speaker.as_str(), comment.author.as_str()),
        ("other", "quoted")
    );
    assert_eq!(comment.display_name.as_deref(), Some("Max Muster"));
    assert_eq!(comment.meta["anchor_text"], "and the pricing page.");
    assert_eq!(
        comment.claimed_at_ms,
        Some(1_772_532_120_000),
        "w:date 2026-03-03T10:02:00Z"
    );

    // the person's names decide: written under another name -> the document is someone else's,
    // and Max's own insertion and comment are his own words
    let as_max = FileOptions {
        identity_names: vec!["max muster".into()],
        ..FileOptions::default()
    };
    let theirs = &docx::parse_with(&file, &as_max).unwrap()[0];
    assert_eq!(theirs.conv.meta["authorship"], "others");
    assert_eq!(theirs.conv.meta["authorship_by"], "identity");
    assert_eq!(
        (
            theirs.messages[0].speaker.as_str(),
            theirs.messages[0].author.as_str()
        ),
        ("other", "quoted")
    );
    assert_eq!(theirs.messages[0].meta.get("authorship_spans"), None);
    assert_eq!(
        (
            theirs.messages[1].speaker.as_str(),
            theirs.messages[1].author.as_str()
        ),
        ("user", "human")
    );

    let first = store(&env, docx::KIND, docx::FAMILY, &parsed, Capture::Import);
    assert_eq!((first.new, first.duplicates), (2, 0));
    let second = store(
        &env,
        docx::KIND,
        docx::FAMILY,
        &docx::parse(&file).unwrap(),
        Capture::Import,
    );
    assert_eq!((second.new, second.duplicates), (0, 2));
    assert_eq!(count(&env, "SELECT count(*) FROM records WHERE speaker = 'other' AND author = 'quoted' AND speaker_name = 'Max Muster'"), 1);
    ledger_is_green(&env);
}

#[test]
fn docx_sections_by_heading_style_and_new_versions() {
    let env = setup();
    let file = env.path("plan.docx");
    let long = |w: &str| format!("{w} ").repeat(50);
    let (a, b, c) = (long("launch"), long("risk"), long("budget"));
    let doc = |risk: &str| {
        make_docx(&[
            ("berschrift1", "Plan"),
            ("", &a),
            ("berschrift2", "Risks"),
            ("", risk),
            ("Heading2", "Budget"),
            ("", &c),
        ])
    };
    std::fs::write(&file, doc(&b)).unwrap();
    assert_eq!(docx::sniff(&Sniff::of(&file).unwrap()), Some(0.95));
    let v1 = docx::parse(&file).unwrap();
    let keys: Vec<&str> = v1[0]
        .messages
        .iter()
        .map(|m| m.meta["section_key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        ["Plan#1", "Plan/Risks#1", "Plan/Budget#1"],
        "localized style ids resolve through styles.xml"
    );
    assert!(v1[0].messages[1].text.starts_with("## Risks\n\nrisk risk"));
    assert_eq!(
        store(&env, docx::KIND, docx::FAMILY, &v1, Capture::Import).new,
        3
    );

    // the document changes in one section: one new version, the rest is known
    std::fs::write(&file, doc(&long("delay"))).unwrap();
    let v2 = docx::parse(&file).unwrap();
    let s = store(&env, docx::KIND, docx::FAMILY, &v2, Capture::Import);
    assert_eq!((s.new, s.versions, s.aliases, s.duplicates), (0, 1, 2, 0));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend'"
        ),
        1
    );

    // a ZIP that is no document is refused, not guessed
    assert!(docx::parse(&fx("slack/export.zip")).is_err());
    ledger_is_green(&env);
}

// ---------------------------------------------------------------------------------------------
// pdf (04 test 37)
// ---------------------------------------------------------------------------------------------

/// Stand-in for page text from the `cortex-vision` helper.
struct Helper;
impl pdf::PageText for Helper {
    fn pages(&self, _path: &Path) -> cortex_core::Result<Vec<String>> {
        Ok(vec![
            "From the helper, page one.".into(),
            "From the helper, page two.".into(),
        ])
    }
}

/// A PDF with one text page per entry; `extra` goes into the trailer.
fn make_pdf(pages: &[String], extra: &str, deflate: bool) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + 2 * i))
        .collect();
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    out.extend_from_slice(
        format!("2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} /Resources << /Font << /F1 3 0 R >> >> >>\nendobj\n", kids.join(" "), pages.len()).as_bytes(),
    );
    out.extend_from_slice(b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n");
    for (i, text) in pages.iter().enumerate() {
        let mut content = String::from("BT /F1 12 Tf 72 720 Td 14 TL\n");
        for line in text.lines() {
            let escaped = line
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            content.push_str(&format!("({escaped}) Tj T*\n"));
        }
        content.push_str("ET");
        let (data, filter) = if deflate {
            let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(content.as_bytes()).unwrap();
            (e.finish().unwrap(), " /Filter /FlateDecode")
        } else {
            (content.into_bytes(), "")
        };
        out.extend_from_slice(
            format!(
                "{} 0 obj\n<< /Type /Page /Parent 2 0 R /Contents {} 0 R >>\nendobj\n",
                4 + 2 * i,
                5 + 2 * i
            )
            .as_bytes(),
        );
        out.extend_from_slice(
            format!(
                "{} 0 obj\n<< /Length {}{filter} >>\nstream\n",
                5 + 2 * i,
                data.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(&data);
        out.extend_from_slice(b"\nendstream\nendobj\n");
    }
    out.extend_from_slice(format!("trailer\n<< /Root 1 0 R {extra} >>\n%%EOF\n").as_bytes());
    out
}

#[test]
fn t37_pdf_text_pages_header_and_location() {
    let env = setup();
    let file = env.path("text.pdf");
    std::fs::copy(fx("pdf/text.pdf"), &file).unwrap();
    let parsed = pdf::parse(&file).unwrap();
    assert_eq!(parsed.len(), 1);
    let doc = &parsed[0];
    assert_eq!(doc.conv.title.as_deref(), Some("Atlas field notes"));
    assert_eq!(doc.conv.meta["author"], "Lena Hart");
    assert_eq!(doc.conv.meta["pages"], 3);
    assert_eq!(doc.conv.meta["reader"], "builtin");
    assert_eq!(
        doc.conv.meta["removed_header"],
        "Atlas field notes - internal"
    );
    assert_eq!(doc.conv.meta["claimed_from"], "pdf_creation_date");
    assert_eq!(doc.messages.len(), 1, "three short pages are one record");
    let m = &doc.messages[0];
    assert_eq!(
        m.text,
        "Page one: the merge loop drops the last row.\n\nPage two: vector clocks order the queue.\n\nPage three: launch on 14 April."
    );
    assert_eq!(m.meta["location"], json!({"page_from": 1, "page_to": 3}));
    assert_eq!(
        m.claimed_at_ms,
        Some(1_772_438_400_000),
        "D:20260302090000+01'00'"
    );
    assert_eq!(m.meta["tz"], "+01:00");
    // a single file is someone else's by default; under the person's own name it is theirs
    assert_eq!((m.speaker.as_str(), m.author.as_str()), ("other", "quoted"));
    assert_eq!(m.display_name.as_deref(), Some("Lena Hart"));
    let own = FileOptions {
        identity_names: vec!["Lena Hart".into()],
        ..FileOptions::default()
    };
    let mine = &pdf::parse_with(&file, &own).unwrap()[0];
    assert_eq!(
        (
            mine.messages[0].speaker.as_str(),
            mine.messages[0].author.as_str()
        ),
        ("user", "human")
    );
    assert_eq!(mine.conv.meta["authorship_by"], "identity");

    let first = store(&env, pdf::KIND, pdf::FAMILY, &parsed, Capture::Import);
    assert_eq!((first.new, first.duplicates), (1, 0));
    let second = store(
        &env,
        pdf::KIND,
        pdf::FAMILY,
        &pdf::parse(&file).unwrap(),
        Capture::Import,
    );
    assert_eq!((second.new, second.duplicates), (0, 1));
    assert_eq!(count(&env, "SELECT count(*) FROM records WHERE author = 'quoted' AND kind = 'file' AND claimed_at = 1772438400000"), 1);
    ledger_is_green(&env);
}

#[test]
fn t37_scanned_pdf_needs_ocr_and_is_not_guessed() {
    let env = setup();
    let file = fx("pdf/scanned.pdf");
    // without text recognition: reported, no record, no "empty" verdict
    let waiting = &pdf::parse(&file).unwrap()[0];
    assert_eq!(waiting.messages.len(), 0);
    assert_eq!(waiting.conv.meta["needs_ocr"], json!([1]));
    assert_eq!(waiting.conv.meta["pages"], 1);
    assert_eq!(waiting.conv.meta.get("error"), None);
    assert_eq!(waiting.conv.meta["claimed_from"], "pdf_creation_date");

    // with the binding: the page text comes from OCR and says so
    let ocr = FakeOcr;
    let opts = FileOptions {
        ocr: Some(&ocr),
        ..FileOptions::default()
    };
    let read = pdf::parse_with(&file, &opts).unwrap();
    assert_eq!(read[0].messages.len(), 1);
    let m = &read[0].messages[0];
    assert!(m.text.contains("Atlas"));
    assert_eq!(m.meta["ocr"], true);
    assert_eq!(m.meta["ocr_conf"], 0.88);
    assert_eq!(m.meta["location"], json!({"page_from": 1, "page_to": 1}));
    assert_eq!(read[0].conv.meta.get("needs_ocr"), None);
    assert_eq!(
        store(&env, pdf::KIND, pdf::FAMILY, &read, Capture::Import).new,
        1
    );
    ledger_is_green(&env);
}

#[test]
fn pdf_page_groups_compressed_streams_encryption_and_helper() {
    let env = setup();
    let line = "Tidepool reading for the harbour, level steady.\n";
    let names = [
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
    ];
    let page = |n: usize, lines: usize, last: &str| {
        format!("Sheet {} begins\n{}{last}", names[n], line.repeat(lines))
    };
    // six pages of about 900 characters: two per record
    let six: Vec<String> = (0..6)
        .map(|n| page(n, 18, &format!("Sheet {} ends", names[n])))
        .collect();
    std::fs::write(env.path("six.pdf"), make_pdf(&six, "", false)).unwrap();
    let parsed = pdf::parse(&env.path("six.pdf")).unwrap();
    let keys: Vec<&str> = parsed[0]
        .messages
        .iter()
        .map(|m| m.meta["section_key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["p1-2", "p3-4", "p5-6"]);
    assert_eq!(
        parsed[0].messages[2].meta["location"],
        json!({"page_from": 5, "page_to": 6})
    );
    assert!(parsed[0].messages[1]
        .text
        .starts_with("Sheet charlie begins\nTidepool reading"));
    assert!(parsed[0].messages[1].text.ends_with("Sheet delta ends"));
    assert_eq!(
        parsed[0].conv.meta.get("removed_header"),
        None,
        "first lines differ"
    );
    assert_eq!(
        parsed[0].conv.meta.get("removed_footer"),
        None,
        "last lines differ"
    );

    // ten tiny pages: never more than four pages in one record
    let ten: Vec<String> = (0..10)
        .map(|n| page(n, 1, "Tidepool harbour log - page 1"))
        .collect();
    std::fs::write(env.path("ten.pdf"), make_pdf(&ten, "", true)).unwrap();
    let parsed = pdf::parse(&env.path("ten.pdf")).unwrap();
    let keys: Vec<&str> = parsed[0]
        .messages
        .iter()
        .map(|m| m.meta["section_key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        ["p1-4", "p5-8", "p9-10"],
        "deflated content streams are read"
    );
    assert_eq!(
        parsed[0].conv.meta["removed_footer"],
        "Tidepool harbour log - page 1"
    );
    assert_eq!(parsed[0].messages[2].text, "Sheet india begins\nTidepool reading for the harbour, level steady.\n\nSheet juliet begins\nTidepool reading for the harbour, level steady.");

    // Windows-1252 text and a kerned array
    let mut odd = make_pdf(&["placeholder".to_string()], "", false);
    let content = b"BT /F1 12 Tf 72 720 Td (Gr\\374sse aus Z\\374rich) Tj 0 -14 Td [(Hel) -20 (lo) -300 (harbour)] TJ ET";
    let at = odd.windows(11).position(|w| w == b"placeholder").unwrap();
    let start = odd[..at].windows(6).rposition(|w| w == b"stream").unwrap() + 7;
    let end = odd.windows(9).position(|w| w == b"endstream").unwrap();
    odd.splice(start..end, content.iter().copied().chain(*b"\n"));
    std::fs::write(env.path("odd.pdf"), &odd).unwrap();
    assert_eq!(
        pdf::parse(&env.path("odd.pdf")).unwrap()[0].messages[0].text,
        "Grüsse aus Zürich\nHello harbour"
    );

    // encrypted: the person has to open it, nothing is read
    std::fs::write(
        env.path("locked.pdf"),
        make_pdf(&six, "/Encrypt << /Filter /Standard /V 2 >>", false),
    )
    .unwrap();
    let locked = &pdf::parse(&env.path("locked.pdf")).unwrap()[0];
    assert_eq!(locked.messages.len(), 0);
    assert_eq!(locked.conv.meta["error"]["kind"], "needs_user");

    // page text from the helper replaces the built-in reader
    let opts = FileOptions {
        pdf_text: Some(&Helper),
        ..FileOptions::default()
    };
    let helped = &pdf::parse_with(&env.path("locked.pdf"), &opts).unwrap()[0];
    assert_eq!(helped.conv.meta["reader"], "helper");
    assert_eq!(helped.conv.meta["restricted"], true);
    assert_eq!(
        helped.messages[0].text,
        "From the helper, page one.\n\nFrom the helper, page two."
    );

    // a folder of PDFs
    assert_eq!(pdf::parse(env.dir.path()).unwrap().len(), 4);
}

// ---------------------------------------------------------------------------------------------
// image (04 test 38, with a stand-in for the helper)
// ---------------------------------------------------------------------------------------------

#[test]
fn t38_images_with_and_without_text() {
    let env = setup();
    let dir = env.path("pictures");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["whiteboard.png", "blank.png"] {
        std::fs::copy(fx("image").join(name), dir.join(name)).unwrap();
    }
    std::fs::copy(
        fx("image/blank.png"),
        dir.join("Screenshot 2026-03-03 at 21.14.05.png"),
    )
    .unwrap();
    std::fs::write(dir.join("notes.txt"), "not an image").unwrap();

    // without a binding nothing is recognised and nothing is claimed
    let waiting = image::parse(&dir).unwrap();
    assert_eq!(waiting.len(), 3);
    assert!(waiting
        .iter()
        .all(|p| p.messages.is_empty() && p.conv.meta["needs_ocr"] == true));

    let ocr = FakeOcr;
    let opts = FileOptions {
        ocr: Some(&ocr),
        ..zurich()
    };
    let parsed = image::parse_with(&dir, &opts).unwrap();
    let board = &by_title(&parsed, "whiteboard").messages[0];
    assert_eq!(
        board.text, "Atlas v2 launch 14 April",
        "reading order, weak block dropped"
    );
    assert_eq!(board.meta["ocr"], true);
    assert_eq!(board.meta["ocr_conf"], 0.93);
    assert_eq!(
        (board.speaker.as_str(), board.author.as_str()),
        ("user", "human")
    );
    let raw = std::fs::read(fx("image/whiteboard.png")).unwrap();
    let attachment = &board.meta["attachments"][0];
    assert_eq!(attachment["name"], "whiteboard.png");
    assert_eq!(attachment["mime"], "image/png");
    assert_eq!(attachment["bytes"], raw.len());
    assert_eq!(
        attachment["sha256"].as_str(),
        by_title(&parsed, "whiteboard").conv.meta["content_sha256"].as_str()
    );

    let blank = &by_title(&parsed, "blank").messages[0];
    assert_eq!(blank.text, image::NO_TEXT);
    assert_eq!(blank.meta.get("ocr"), None);
    assert_eq!(blank.meta["attachments"][0]["name"], "blank.png");

    // a screenshot mostly shows other people's content
    let shot = by_title(&parsed, "Screenshot 2026-03-03 at 21.14.05");
    assert_eq!(shot.conv.meta["authorship_by"], "screenshot");
    assert_eq!(
        (
            shot.messages[0].speaker.as_str(),
            shot.messages[0].author.as_str()
        ),
        ("other", "quoted")
    );
    assert_eq!(shot.messages[0].kind_hint.as_deref(), Some("file"));

    // both kinds of picture are part of the record and sealed. The screenshot is the same file as
    // blank.png: `<file_sha256>#<section_key>` makes it a duplicate.
    let first = store(&env, image::KIND, image::FAMILY, &parsed, Capture::Import);
    assert_eq!((first.new, first.duplicates), (2, 1));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE kind = 'file' AND ledger_seq IS NOT NULL"
        ),
        2
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE text = '[image without text]'"
        ),
        1
    );
    let second = store(&env, image::KIND, image::FAMILY, &parsed, Capture::Import);
    assert_eq!((second.new, second.duplicates), (0, 3));
    ledger_is_green(&env);
}

/// A minimal JPEG that carries only an EXIF block: taken 2026-03-03 21:14:05 +01:00 in Zurich.
fn jpeg_with_exif() -> Vec<u8> {
    fn entry(tag: u16, kind: u16, count: u32, value: u32) -> Vec<u8> {
        [
            &tag.to_be_bytes()[..],
            &kind.to_be_bytes(),
            &count.to_be_bytes(),
            &value.to_be_bytes(),
        ]
        .concat()
    }
    let rational = |v: [u32; 6]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let (exif_at, gps_at, data_at) = (38_u32, 68_u32, 122_u32);
    let date = b"2026:03:03 21:14:05\0";
    let offset = b"+01:00\0";
    let mut t: Vec<u8> = b"MM\0*\0\0\0\x08".to_vec();
    t.extend_from_slice(&2_u16.to_be_bytes());
    t.extend(entry(0x8769, 4, 1, exif_at));
    t.extend(entry(0x8825, 4, 1, gps_at));
    t.extend_from_slice(&[0; 4]);
    t.extend_from_slice(&2_u16.to_be_bytes());
    t.extend(entry(0x9003, 2, 20, data_at));
    t.extend(entry(0x9011, 2, 7, data_at + 20));
    t.extend_from_slice(&[0; 4]);
    t.extend_from_slice(&4_u16.to_be_bytes());
    t.extend(entry(1, 2, 2, u32::from_be_bytes(*b"N\0\0\0")));
    t.extend(entry(2, 5, 3, data_at + 27));
    t.extend(entry(3, 2, 2, u32::from_be_bytes(*b"E\0\0\0")));
    t.extend(entry(4, 5, 3, data_at + 51));
    t.extend_from_slice(&[0; 4]);
    assert_eq!(t.len(), 122);
    t.extend_from_slice(date);
    t.extend_from_slice(offset);
    t.extend(rational([47, 1, 22, 1, 30, 1]));
    t.extend(rational([8, 1, 32, 1, 0, 1]));
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg.extend_from_slice(&u16::try_from(t.len() + 8).unwrap().to_be_bytes());
    jpeg.extend_from_slice(b"Exif\0\0");
    jpeg.extend(t);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    jpeg
}

#[test]
fn image_time_and_place_from_exif() {
    let env = setup();
    let file = env.path("pier.jpg");
    std::fs::write(&file, jpeg_with_exif()).unwrap();
    assert_eq!(image::sniff(&Sniff::of(&file).unwrap()), Some(0.9));
    let ocr = FakeOcr;
    let parsed = image::parse_with(
        &file,
        &FileOptions {
            ocr: Some(&ocr),
            ..zurich()
        },
    )
    .unwrap();
    let m = &parsed[0].messages[0];
    assert_eq!(parsed[0].conv.meta["claimed_from"], "exif");
    assert_eq!(
        m.claimed_at_ms,
        Some(1_772_568_845_000),
        "DateTimeOriginal + OffsetTimeOriginal"
    );
    assert_eq!(m.meta["tz"], "+01:00");
    assert_eq!(m.meta["location"]["lat"], 47.375);
    assert_eq!(m.meta["attachments"][0]["mime"], "image/jpeg");
}

// ---------------------------------------------------------------------------------------------
// csv (04 test 39)
// ---------------------------------------------------------------------------------------------

#[test]
fn t39_csv_delimiter_encoding_time_column_and_longer_reexport() {
    let env = setup();
    let file = env.path("ausgaben.csv");
    std::fs::copy(fx("csv/semicolon_cp1252.csv"), &file).unwrap();

    let p = csv::preview_in(&file, &zurich()).unwrap();
    assert_eq!(
        (p.delimiter, p.encoding, p.has_header),
        (';', "windows-1252", true)
    );
    assert_eq!(p.headers, ["Datum", "Beschreibung", "Betrag", "Kategorie"]);
    assert_eq!((p.total_rows, p.rows.len()), (4, 4));
    assert_eq!(
        p.rows[2][1], "Bücher; Notizen",
        "the delimiter inside quotes stays"
    );
    assert_eq!(
        p.suggestion.time,
        Some(0),
        "`Datum`, and every value is a date"
    );
    assert_eq!(p.suggestion.text, [1, 2, 3]);

    let parsed = csv::parse_with(&file, &zurich()).unwrap();
    assert_eq!(
        parsed.len(),
        1,
        "no grouping column: one conversation per file"
    );
    let table = &parsed[0];
    assert_eq!(table.conv.title.as_deref(), Some("ausgaben"));
    assert_eq!(table.conv.meta["mapping"]["time"], "Datum");
    assert_eq!(table.messages.len(), 4);
    let first = &table.messages[0];
    assert_eq!(
        first.text,
        "Beschreibung: Bäckerei Meridian \u{2013} Brötchen\nBetrag: 4.80\nKategorie: Essen"
    );
    assert_eq!(
        first.claimed_at_ms,
        Some(1_772_535_600_000),
        "03.03.2026 in Zurich"
    );
    assert_eq!(first.meta["claimed_precision"], "day");
    assert_eq!(first.meta["tz_assumed"], "Europe/Zurich");
    assert_eq!(first.meta["row"], 2);
    assert_eq!(
        (first.speaker.as_str(), first.author.as_str()),
        ("user", "human")
    );
    assert!(table.messages[1]
        .text
        .contains("Zug Zürich\u{2013}Winterthur"));

    let s1 = store(&env, csv::KIND, csv::FAMILY, &parsed, Capture::Import);
    assert_eq!((s1.new, s1.duplicates), (4, 0));
    let s2 = store(
        &env,
        csv::KIND,
        csv::FAMILY,
        &csv::parse_with(&file, &zurich()).unwrap(),
        Capture::Import,
    );
    assert_eq!((s2.new, s2.duplicates), (0, 4));

    // the same file with one more row: one new record, the old rows are recognised by their text
    let mut longer = std::fs::read(&file).unwrap();
    longer.extend_from_slice(b"07.03.2026;Kaffee f\xFCr Ines;3.00;Essen\r\n");
    std::fs::write(&file, &longer).unwrap();
    let again = csv::parse_with(&file, &zurich()).unwrap();
    assert_eq!(again[0].conv.external_id, table.conv.external_id);
    let s3 = store(&env, csv::KIND, csv::FAMILY, &again, Capture::Import);
    assert_eq!(
        (s3.new, s3.aliases, s3.duplicates, s3.versions),
        (1, 4, 0, 0)
    );
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 5);
    assert_eq!(count(&env, "SELECT count(*) FROM records WHERE text LIKE '%Kaffee für Ines%' AND claimed_at = 1772881200000"), 1);
    ledger_is_green(&env);
}

#[test]
fn csv_columns_for_speaker_and_grouping_and_ambiguous_dates() {
    let env = setup();
    let file = env.path("chat.csv");
    std::fs::write(
        &file,
        "\u{FEFF}when,who,chat,text\n\
         2026-03-03T21:14:05+01:00,Lena,Atlas,\"Ship it, then.\"\n\
         2026-03-03T21:15:00+01:00,Ines,Atlas,Tomorrow morning.\n\
         2026-03-04 08:00,bot,Tidepool,Reading stored.\n\
         ,,,\n\
         2026-03-04 08:01,Lena,Tidepool,\n",
    )
    .unwrap();
    let p = csv::preview(&file).unwrap();
    assert_eq!((p.delimiter, p.encoding, p.total_rows), (',', "utf-8", 4));
    let mapping = csv::Mapping {
        text: vec![3],
        time: Some(0),
        speaker: Some(1),
        speaker_values: [("Lena", "user"), ("bot", "assistant")]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
        group: Some(2),
        day_first: None,
    };
    let parsed = csv::parse_with(
        &file,
        &FileOptions {
            csv: Some(mapping),
            ..zurich()
        },
    )
    .unwrap();
    assert_eq!(
        parsed.len(),
        2,
        "one conversation per value of the grouping column"
    );
    let atlas = by_title(&parsed, "chat \u{B7} Atlas");
    let voices: Vec<(&str, &str, Option<&str>)> = atlas
        .messages
        .iter()
        .map(|m| {
            (
                m.speaker.as_str(),
                m.author.as_str(),
                m.display_name.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        voices,
        [("user", "human", None), ("other", "quoted", Some("Ines"))]
    );
    assert_eq!(atlas.messages[0].text, "Ship it, then.");
    assert_eq!(atlas.messages[0].claimed_at_ms, Some(1_772_568_845_000));
    assert_eq!(atlas.messages[0].meta["tz"], "+01:00");
    let tide = by_title(&parsed, "chat \u{B7} Tidepool");
    assert_eq!(tide.messages.len(), 1, "the row without text is skipped");
    assert_eq!(
        (
            tide.messages[0].speaker.as_str(),
            tide.messages[0].author.as_str()
        ),
        ("assistant", "machine")
    );
    assert_eq!(
        store(&env, csv::KIND, csv::FAMILY, &parsed, Capture::Import).new,
        3
    );

    // 03/04/2026 can be March or April: not guessed, the assistant has to ask
    let file = env.path("ambiguous.tsv");
    std::fs::write(
        &file,
        "date\tnote\n03/04/2026\tPier walk\n05/06/2026\tSensor fitted\n",
    )
    .unwrap();
    let open = &csv::parse_with(&file, &zurich()).unwrap()[0];
    assert_eq!(open.conv.meta["delimiter"], "\t");
    assert_eq!(open.conv.meta["needs_user"], "date_order");
    assert_eq!(open.conv.meta["warnings"]["W_DATE_UNPARSED"], 2);
    assert_eq!(open.messages[0].claimed_at_ms, None);
    let answered = csv::Mapping {
        text: vec![1],
        time: Some(0),
        day_first: Some(true),
        ..csv::Mapping::default()
    };
    let decided = &csv::parse_with(
        &file,
        &FileOptions {
            csv: Some(answered),
            ..zurich()
        },
    )
    .unwrap()[0];
    assert_eq!(
        decided.messages[0].claimed_at_ms,
        Some(1_775_210_400_000),
        "3 April 2026, 12:00 in Zurich"
    );
    assert_eq!(decided.messages[0].text, "Pier walk");
}

// ---------------------------------------------------------------------------------------------
// text
// ---------------------------------------------------------------------------------------------

#[test]
fn text_files_txt_rtf_html() {
    let env = setup();
    let dir = env.path("texts");
    copy_dir(&fx("text"), &dir);
    let parsed = text::parse(&dir).unwrap();
    assert_eq!(parsed.len(), 3);

    let plain = by_title(&parsed, "plain");
    assert_eq!(plain.conv.meta["format"], "txt");
    assert_eq!(plain.messages.len(), 1);
    let m = &plain.messages[0];
    assert_eq!(
        m.text,
        "Tidepool - open questions\n\nShould the tide table refresh every hour or only on demand? Lena thinks hourly is enough.\n\nCall the harbour office about the sensor on pier 3."
    );
    assert_eq!(
        (m.speaker.as_str(), m.author.as_str(), m.is_file),
        ("user", "human", true)
    );
    assert_eq!(m.meta["section_key"], "_");
    assert!(matches!(
        plain.conv.meta["claimed_from"].as_str(),
        Some("birthtime" | "mtime")
    ));
    assert_eq!(
        m.dedupe_extra.as_deref(),
        plain.conv.meta["content_sha256"].as_str()
    );

    let rtf = by_title(&parsed, "note");
    assert_eq!(rtf.conv.meta["format"], "rtf");
    assert_eq!(
        rtf.messages[0].text,
        "Tidepool \u{2013} field notes\nGrüsse aus Zürich: the sensor on pier 3 reports every 10 minutes.\nDecision: keep the raw readings for 90 days."
    );

    let html = by_title(&parsed, "Atlas retro notes");
    assert_eq!(html.conv.meta["format"], "html");
    assert_eq!(
        html.messages[0].text,
        "# Atlas retro\n\nWhat went well: the merge queue held up under load, and nobody had to restart the sync engine during the demo week.\n\n\
         ## Next steps\n\n- Write the replication test\n- Ask Ines about the pricing page\n\nLena keeps the list & updates it on Fridays."
    );

    let first = store(&env, text::KIND, text::FAMILY, &parsed, Capture::Import);
    assert_eq!((first.new, first.duplicates), (3, 0));
    let second = store(
        &env,
        text::KIND,
        text::FAMILY,
        &text::parse(&dir).unwrap(),
        Capture::Import,
    );
    assert_eq!((second.new, second.duplicates), (0, 3));

    // the file changes: its one section becomes a new version
    std::fs::write(
        dir.join("plain.txt"),
        "Tidepool - open questions\n\nHourly it is.\n",
    )
    .unwrap();
    let third = store(
        &env,
        text::KIND,
        text::FAMILY,
        &text::parse(&dir).unwrap(),
        Capture::Import,
    );
    assert_eq!((third.new, third.versions, third.duplicates), (0, 1, 2));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE is_current = 1 AND kind = 'file'"
        ),
        3
    );
    ledger_is_green(&env);
}

// ---------------------------------------------------------------------------------------------
// web (04 test 40, from a saved page; the fetch is never called)
// ---------------------------------------------------------------------------------------------

#[test]
fn t40_saved_web_page() {
    let env = setup();
    let file = fx("web/article.html");
    let fetched_at = env.clock.now_ms();
    let opts = FileOptions {
        fetched_at_ms: Some(fetched_at),
        ..FileOptions::default()
    };
    let parsed = web::parse_with(&file, &opts).unwrap();
    assert_eq!(parsed.len(), 1);
    let page = &parsed[0];
    assert_eq!(
        page.conv.external_id, "https://example.invalid/essays/slow-tools",
        "canonical, without utm_*"
    );
    assert_eq!(
        page.conv.title.as_deref(),
        Some("Slow tools, fast thinking")
    );
    assert_eq!(page.conv.meta["published_at"], "2026-02-20T08:00:00+01:00");
    assert_eq!(page.conv.meta["site_name"], "Field Notes");
    assert_eq!(page.conv.meta["author"], "Ines Varga");
    assert_eq!(page.conv.meta["claimed_from"], "fetched_at");
    assert_eq!(page.conv.meta["extraction"], "readability");
    assert_eq!(page.messages.len(), 1);
    let m = &page.messages[0];
    assert_eq!(
        m.text,
        "# Slow tools, fast thinking\n\n\
         A slow tool is one that makes you decide before it acts. Notebooks are slow; autocomplete is fast.\n\n\
         The trick is to keep the slow step where the thinking happens and to automate everything around it.\n\n\
         That is why a written plan beats a generated one: the plan is the thinking, not its by-product."
    );
    for boilerplate in [
        "Advertisement",
        "Sponsored",
        "Subscribe",
        "tracking",
        "Field Notes",
    ] {
        assert!(!m.text.contains(boilerplate), "{boilerplate}");
    }
    assert_eq!((m.speaker.as_str(), m.author.as_str()), ("other", "quoted"));
    assert_eq!(m.display_name.as_deref(), Some("Ines Varga"));
    assert_eq!(
        m.claimed_at_ms,
        Some(fetched_at),
        "the fetch time, not the publication date"
    );
    assert_eq!(m.meta["url"], "https://example.invalid/essays/slow-tools");

    // the snapshot that is kept for a later re-extraction carries no scripts
    let html = std::fs::read_to_string(&file).unwrap();
    let snapshot = web::snapshot(&html);
    assert!(!snapshot.contains("<script") && !snapshot.contains("window.tracking"));
    assert!(snapshot.contains("<h1>Slow tools, fast thinking</h1>"));
    let attachment = &page.conv.meta["attachments"][0];
    assert_eq!(attachment["role"], "html_snapshot");
    assert_eq!(attachment["bytes"], snapshot.len());

    // captured now: live and verified
    let first = store(&env, web::KIND, web::FAMILY, &parsed, Capture::Live);
    assert_eq!(first.new, 1);
    assert_eq!(count(&env, "SELECT count(*) FROM records WHERE verified = 1 AND author = 'quoted' AND speaker = 'other'"), 1);
    assert_eq!(count(&env, "SELECT count(*) FROM conversations WHERE external_id = 'https://example.invalid/essays/slow-tools'"), 1);
    let second = store(
        &env,
        web::KIND,
        web::FAMILY,
        &web::parse_with(&file, &opts).unwrap(),
        Capture::Live,
    );
    assert_eq!((second.new, second.duplicates), (0, 1));

    // without a fetch time the saved file's own time stands in
    let saved = &web::parse(&file).unwrap()[0];
    assert_eq!(saved.conv.meta["claimed_from"], "mtime");
    ledger_is_green(&env);
}

// ---------------------------------------------------------------------------------------------
// robustness
// ---------------------------------------------------------------------------------------------

fn all_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            all_files(&e.path(), out);
        } else {
            out.push(e.path());
        }
    }
}

/// Every parser gets every fixture of every family, whole and cut short at many places. The
/// answer may be an error or an empty document, but never a panic and never a hang.
#[test]
fn parsers_survive_foreign_and_broken_input() {
    let env = setup();
    let parsers: [fn(&Path) -> cortex_core::Result<Vec<Parsed>>; 7] = [
        markdown::parse,
        docx::parse,
        pdf::parse,
        image::parse,
        csv::parse,
        text::parse,
        web::parse,
    ];
    let mut files = Vec::new();
    all_files(&fx(""), &mut files);
    assert!(files.len() > 40);
    // every document names its parser version for `records.meta.pv`
    for (parse, rel) in [
        (parsers[0], "markdown/notes"),
        (parsers[1], "docx/tracked.docx"),
        (parsers[2], "pdf/text.pdf"),
        (parsers[3], "image/blank.png"),
        (parsers[4], "csv/semicolon_cp1252.csv"),
        (parsers[5], "text/plain.txt"),
        (parsers[6], "web/article.html"),
        (obsidian::parse, "obsidian/vault"),
    ] {
        let docs = parse(&fx(rel)).unwrap();
        assert!(
            !docs.is_empty() && docs.iter().all(|p| p.conv.meta["pv"] == 1),
            "{rel}"
        );
    }
    let mut runs = 0;
    for file in &files {
        for parse in &parsers {
            let _ = parse(file);
            runs += 1;
        }
    }
    let ocr = FakeOcr;
    let with_ocr = FileOptions {
        ocr: Some(&ocr),
        ..zurich()
    };
    for rel in [
        "pdf/text.pdf",
        "pdf/scanned.pdf",
        "docx/tracked.docx",
        "web/article.html",
        "text/note.rtf",
        "csv/semicolon_cp1252.csv",
        "obsidian/vault/Atlas.md",
        "image/whiteboard.png",
    ] {
        let raw = std::fs::read(fx(rel)).unwrap();
        let name = Path::new(rel).file_name().unwrap();
        let step = (raw.len() / 12).max(1);
        for cut in (0..raw.len()).step_by(step) {
            let file = env.path("cut").join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &raw[..cut]).unwrap();
            for parse in &parsers {
                let _ = parse(&file);
                runs += 1;
            }
            let _ = pdf::parse_with(&file, &with_ocr);
            let _ = image::parse_with(&file, &with_ocr);
        }
    }
    assert!(runs > 500);

    // a parser refuses what it does not read instead of making text of it
    assert!(text::parse(&fx("voice/memo.m4a")).is_err());
    assert!(markdown::parse(&fx("image/whiteboard.png")).is_err());
    assert!(csv::parse(&fx("image/blank.png")).is_err());
    assert!(pdf::parse(&fx("text/plain.txt")).is_err());
    assert!(image::parse(&fx("pdf/text.pdf")).is_err());
    assert!(web::parse(&fx("text/plain.txt")).is_err());
    assert!(docx::parse(&fx("pdf/text.pdf")).is_err());
    assert!(text::parse(&env.path("does-not-exist.txt")).is_err());
    // inside a folder one unreadable file is named with its reason and the rest is read
    let mixed = env.path("mixed");
    std::fs::create_dir_all(&mixed).unwrap();
    std::fs::copy(fx("image/blank.png"), mixed.join("real.png")).unwrap();
    std::fs::write(mixed.join("fake.png"), "not a picture").unwrap();
    std::fs::write(mixed.join("empty.txt"), "").unwrap();
    let pictures = image::parse_with(&mixed, &with_ocr).unwrap();
    assert_eq!(pictures.len(), 2);
    assert_eq!(
        by_title(&pictures, "fake").conv.meta["error"]["code"],
        "E_NOT_READABLE"
    );
    assert_eq!(by_title(&pictures, "fake").messages.len(), 0);
    assert_eq!(by_title(&pictures, "real").messages.len(), 1);
    // recognised but nothing in it: said so, never a silent zero (04 §0 rule 4)
    let empty = &text::parse(&mixed).unwrap()[0];
    assert_eq!(empty.conv.meta["error"]["code"], "E_FORMAT_EMPTY");
}
