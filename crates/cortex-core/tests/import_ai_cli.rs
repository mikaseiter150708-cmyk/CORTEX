//! spec/04 Testfälle 7–10 and the Windsurf importer: the AI coding tools that keep their sessions
//! on disk (`codex_cli`, `gemini_cli`, `antigravity`, `cursor`, `windsurf`, 04 §15.2–15.6).
//! Sniffing, parsing of the invented fixtures, and the way through `store_batch` into a temporary
//! encrypted record: counters, dedupe on a second run, new versions when the source changed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::panic,
    reason = "tests"
)]

#[path = "fixtures/ingest/cursor/make_fixture.rs"]
mod make_fixture;

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ingest::{
    antigravity, codex_cli, cursor, gemini_cli, store_batch, windsurf, Capture, NormMessage,
    Parsed, Sniff, Stats,
};
use cortex_core::ledger::Ledger;
use cortex_core::record;
use rusqlite::params;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich
const ATLAS: &str = "/Users/lena/code/atlas";
const GEMINI_HASH: &str = "6087c0f41fe05b303e33c6e22bd912b13d16802f2a08483557aa8bfc54dc4ab0";
const BRAIN: &str = "7e1c0d2b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";
/// 2026-03-05 12:00:00 UTC, the `mtime` given to copied fixture files that carry no time themselves.
const MTIME: i64 = 1_772_712_000_000;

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
        let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
        l.ensure_genesis(&w, "dev_TEST", None).unwrap();
    }
    Env { dir, db, clock }
}

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

fn set_mtime(path: &Path, ms: i64) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(u64::try_from(ms).unwrap()))
        .unwrap();
}

/// Copy a fixture folder; every copied file gets the fixed `mtime`.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            std::fs::copy(e.path(), &t).unwrap();
            set_mtime(&t, MTIME);
        }
    }
}

/// The family that `source_kinds` gives a kind (the importer's `FAMILY` must say the same).
fn family_of(env: &Env, kind: &str) -> String {
    env.db
        .reader()
        .unwrap()
        .query_row(
            "SELECT family FROM source_kinds WHERE kind = ?1",
            [kind],
            |r| r.get(0),
        )
        .unwrap()
}

/// Store parsed conversations the way a runner would: one transaction per conversation.
fn store(env: &Env, kind: &str, family: &str, parsed: &[Parsed]) -> Stats {
    assert_eq!(family_of(env, kind), family, "FAMILY of {kind}");
    let mut total = Stats::default();
    let mut w = env.db.writer();
    let source =
        record::ensure_source(&w, kind, kind, Some("fixture"), env.clock.now_ms()).unwrap();
    for p in parsed {
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &env.clock).unwrap();
        let s = store_batch(
            &tx,
            &ledger,
            &source,
            kind,
            family,
            &p.conv,
            &p.messages,
            Capture::Import,
        )
        .unwrap();
        tx.commit().unwrap();
        total.add(&s);
    }
    total
}

/// (speaker, author, kind, text, `claimed_at`, verified) of the current records of a conversation.
type Rec = (String, String, Option<String>, String, Option<i64>, i64);

fn records_of(env: &Env, conv_ext: &str) -> Vec<Rec> {
    let r = env.db.reader().unwrap();
    let mut st = r
        .prepare(
            "SELECT r.speaker, r.author, r.kind, r.text, r.claimed_at, r.verified FROM records r
               JOIN conversations c ON c.id = r.conversation_id
              WHERE c.external_id = ?1 AND r.is_current = 1 ORDER BY r.position",
        )
        .unwrap();
    st.query_map([conv_ext], |x| {
        Ok((
            x.get(0)?,
            x.get(1)?,
            x.get(2)?,
            x.get(3)?,
            x.get(4)?,
            x.get(5)?,
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// (title, project name, model) of a conversation.
fn conversation(env: &Env, conv_ext: &str) -> (Option<String>, Option<String>, Option<String>) {
    env.db
        .reader()
        .unwrap()
        .query_row(
            "SELECT c.title, p.name, c.model FROM conversations c
               LEFT JOIN projects p ON p.id = c.project_id WHERE c.external_id = ?1",
            [conv_ext],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

fn count(env: &Env, sql: &str) -> i64 {
    env.db
        .reader()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

/// (speaker, author, `kind_hint`) of a parsed message.
fn role(m: &NormMessage) -> (&str, &str, Option<&str>) {
    (
        m.speaker.as_str(),
        m.author.as_str(),
        m.kind_hint.as_deref(),
    )
}

fn conv<'a>(parsed: &'a [Parsed], ext: &str) -> &'a Parsed {
    parsed
        .iter()
        .find(|p| p.conv.external_id == ext)
        .unwrap_or_else(|| {
            panic!(
                "no conversation {ext} in {:?}",
                parsed
                    .iter()
                    .map(|p| &p.conv.external_id)
                    .collect::<Vec<_>>()
            )
        })
}

fn cursor_workspace(dir: &Path) -> PathBuf {
    let ws = dir.join("workspaceStorage").join("ws1");
    make_fixture::make_cursor_fixture(&ws).unwrap();
    ws
}

// ── Sniffing ────────────────────────────────────────────────────────────────────────────────

type Sniffer = fn(&Sniff) -> Option<f32>;

const SNIFFERS: [(&str, Sniffer); 5] = [
    (codex_cli::KIND, codex_cli::sniff),
    (gemini_cli::KIND, gemini_cli::sniff),
    (antigravity::KIND, antigravity::sniff),
    (cursor::KIND, cursor::sniff),
    (windsurf::KIND, windsurf::sniff),
];

/// Every sniffer on one candidate: the kinds that say yes, with their confidence.
fn verdicts(path: &Path) -> Vec<(&'static str, f32)> {
    let s = Sniff::of(path).unwrap();
    SNIFFERS
        .iter()
        .filter_map(|(kind, f)| f(&s).map(|c| (*kind, c)))
        .collect()
}

#[test]
fn kinds_are_the_names_of_the_spec() {
    assert_eq!(codex_cli::KIND, "codex_cli");
    assert_eq!(gemini_cli::KIND, "gemini_cli");
    assert_eq!(antigravity::KIND, "antigravity");
    assert_eq!(cursor::KIND, "cursor");
    assert_eq!(windsurf::KIND, "windsurf");
    let versions = [
        codex_cli::PARSER_VERSION,
        gemini_cli::PARSER_VERSION,
        antigravity::PARSER_VERSION,
        cursor::PARSER_VERSION,
        windsurf::PARSER_VERSION,
    ];
    assert_eq!(versions, [1; 5]);
}

#[test]
fn sniff_says_yes_to_its_own_fixtures_only() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = cursor_workspace(tmp.path());
    let own: Vec<(PathBuf, &str, f32)> = vec![
        (
            fx("codex_cli/sessions/2026/03/03/rollout-2026-03-03T21-14-05-0198f2a1-6c3b-7d10-9e4f-2a1b3c4d5e6f.jsonl"),
            "codex_cli",
            0.9,
        ),
        (fx("codex_cli"), "codex_cli", 0.9),
        (fx("codex_cli/sessions"), "codex_cli", 0.9),
        (
            fx("codex_cli/legacy/rollout-2025-11-20-0198a000-1111-7222-8333-444455556666.json"),
            "codex_cli",
            0.9,
        ),
        (fx("codex_cli/history.jsonl"), "codex_cli", 0.5),
        (
            fx(&format!("gemini_cli/tmp/{GEMINI_HASH}/chats/session-1.json")),
            "gemini_cli",
            0.9,
        ),
        (fx("gemini_cli"), "gemini_cli", 0.9),
        (fx(&format!("gemini_cli/tmp/{GEMINI_HASH}")), "gemini_cli", 0.9),
        (
            fx(&format!("gemini_cli/tmp/{GEMINI_HASH}/logs.json")),
            "gemini_cli",
            0.5,
        ),
        (
            fx(&format!("gemini_cli/tmp/{GEMINI_HASH}/checkpoint-before-refactor.json")),
            "gemini_cli",
            0.5,
        ),
        (fx("antigravity"), "antigravity", 0.8),
        (ws.join("state.vscdb"), "cursor", 0.9),
        (ws.clone(), "cursor", 0.9),
        (tmp.path().to_path_buf(), "cursor", 0.9),
        (fx("windsurf/codeium/windsurf"), "windsurf", 0.8),
        (fx("windsurf/project"), "windsurf", 0.5),
        (fx("windsurf/project/.windsurfrules"), "windsurf", 0.5),
        (fx("windsurf/export/Fix the tide table.md"), "windsurf", 0.5),
    ];
    for (path, kind, at_least) in &own {
        let v = verdicts(path);
        assert_eq!(v.len(), 1, "{}: {v:?}", path.display());
        assert_eq!(v[0].0, *kind, "{}", path.display());
        assert!(v[0].1 >= *at_least, "{}: {v:?}", path.display());
    }
    // The other families' fixtures, and the Claude Code sessions: nobody here claims them.
    let foreign = [
        "claude_code/projects",
        "claude_code/projects/-Users-lena-code-atlas/s1.jsonl",
        "claude_code/projects/-Users-lena-code-atlas/memory/MEMORY.md",
        "claude_export/data.zip",
        "chatgpt_export/v1.zip",
        "chatgpt_export/cycle.json",
        "gemini_takeout/Takeout/My Activity/Gemini Apps/MyActivity.json",
        "gemini_takeout",
        "obsidian/vault",
        "obsidian/vault/Atlas.md",
        "obsidian/vault/Merge queue.md",
        "kindle/My Clippings.txt",
        "evernote/notebook.enex",
        "web/article.html",
        "pdf/text.pdf",
        "csv/semicolon_cp1252.csv",
        "docx/tracked.docx",
        "image/whiteboard.png",
        "telegram/full/result.json",
        "google_keep/Takeout/Keep/Shopping.json",
        "slack/export.zip",
        "whatsapp/android_en_us.txt",
        "discord/package",
        "antigravity/brain/7e1c0d2b-5a4f-4e3d-8c2b-1a0f9e8d7c6b/plan.md",
    ];
    for rel in foreign {
        assert_eq!(verdicts(&fx(rel)), vec![], "{rel}");
    }
}

#[test]
fn a_plain_editor_state_database_is_only_a_weak_sign() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("state.vscdb");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch("CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);")
        .unwrap();
    drop(c);
    let v = verdicts(&db);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].0, "cursor");
    assert!(v[0].1 < 0.5, "needs a question, never automatic: {v:?}");
}

// ── Codex CLI (Testfall 7) ──────────────────────────────────────────────────────────────────

const CODEX_SESSION: &str = "0198f2a1-6c3b-7d10-9e4f-2a1b3c4d5e6f";

fn codex_rollout() -> PathBuf {
    fx(&format!(
        "codex_cli/sessions/2026/03/03/rollout-2026-03-03T21-14-05-{CODEX_SESSION}.jsonl"
    ))
}

#[test]
fn t7_codex_rollout_is_mapped_as_the_spec_says() {
    let scan = codex_cli::scan(&codex_rollout()).unwrap();
    assert_eq!(scan.parsed.len(), 1);
    assert_eq!(scan.warnings.len(), 0, "{:?}", scan.warnings);
    assert_eq!(scan.unknown_types, 0);
    let p = &scan.parsed[0];
    assert_eq!(p.conv.external_id, CODEX_SESSION);
    assert_eq!(p.conv.project_path.as_deref(), Some(ATLAS));
    assert_eq!(p.conv.model.as_deref(), Some("gpt-test-5"));
    assert_eq!(p.conv.title, None);
    assert_eq!(
        p.conv.derived_title.as_deref(),
        Some("Run the merge tests and tell me what fails.")
    );
    assert_eq!(p.conv.meta["cli_version"], "0.42.0");
    assert_eq!(p.conv.meta["git"]["branch"], "main");

    let got: Vec<_> = p
        .messages
        .iter()
        .map(|m| (role(m), m.external_id.as_str(), m.part, m.text.as_str()))
        .collect();
    let id = |line: u32| format!("{CODEX_SESSION}#{line}");
    let want = [
        (
            ("machine", "machine", Some("log")),
            id(3),
            10,
            "<environment_context>\n  <cwd>/Users/lena/code/atlas</cwd>\n</environment_context>",
        ),
        (
            ("user", "human", None),
            id(4),
            0,
            "Run the merge tests and tell me what fails.",
        ),
        (
            ("machine", "machine", None),
            id(7),
            0,
            "shell: cargo test merge",
        ),
        (("machine", "machine", Some("error")), id(8), 0, "1 failed"),
        (
            ("assistant", "machine", None),
            id(9),
            0,
            "One test fails: merge::empty_log expects 3 rows and gets 2.",
        ),
    ];
    assert_eq!(got.len(), want.len(), "{got:#?}");
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(*g, (w.0, w.1.as_str(), w.2, w.3));
    }
    // Times are the source's own (UTC, so no `meta.tz`).
    assert_eq!(p.messages[1].claimed_at_ms, Some(1_772_572_448_000));
    assert_eq!(p.messages[1].meta.get("tz"), None);
    assert_eq!(p.messages[3].meta["exit_code"], 1);
    assert_eq!(p.messages[2].meta["call_id"], "call_1");
    assert_eq!(p.messages[4].display_name.as_deref(), Some("gpt-test-5"));
    // `reasoning` is not imported, `event_msg` adds no doubles, the instructions stay outside.
    let dump = format!("{p:?}");
    assert!(!dump.contains("Need to run tests."));
    assert!(!dump.contains("You are a coding agent."));
    assert_eq!(
        dump.matches("Run the merge tests").count(),
        2,
        "text + derived title"
    );
}

#[test]
fn t7_codex_end_to_end_and_second_run() {
    let env = env();
    let parsed = codex_cli::parse(&codex_rollout()).unwrap();
    let s = store(&env, codex_cli::KIND, codex_cli::FAMILY, &parsed);
    assert_eq!(
        (s.new, s.duplicates, s.versions, s.aliases, s.empty),
        (5, 0, 0, 0, 0)
    );
    let recs = records_of(&env, CODEX_SESSION);
    let shape: Vec<_> = recs
        .iter()
        .map(|r| (r.0.as_str(), r.1.as_str(), r.2.as_deref().unwrap()))
        .collect();
    assert_eq!(
        shape,
        [
            ("machine", "machine", "log"),
            ("user", "human", "idea"),
            ("machine", "machine", "log"),
            ("machine", "machine", "error"),
            ("assistant", "machine", "answer"),
        ]
    );
    assert!(
        recs.iter().all(|r| r.5 == 0),
        "a backlog import is never verified"
    );
    assert_eq!(recs[1].4, Some(1_772_572_448_000));
    let (title, project, model) = conversation(&env, CODEX_SESSION);
    assert_eq!(
        title.as_deref(),
        Some("Run the merge tests and tell me what fails.")
    );
    assert_eq!(project.as_deref(), Some("atlas"));
    assert_eq!(model.as_deref(), Some("gpt-test-5"));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'add' AND record_id IS NOT NULL"
        ),
        5,
        "one ledger entry per record"
    );

    let again = store(&env, codex_cli::KIND, codex_cli::FAMILY, &parsed);
    assert_eq!((again.new, again.duplicates, again.versions), (0, 5, 0));
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 5);
}

#[test]
fn codex_appended_lines_are_the_only_new_records() {
    let env = env();
    let file = env
        .dir
        .path()
        .join(format!("rollout-2026-03-03T21-14-05-{CODEX_SESSION}.jsonl"));
    std::fs::copy(codex_rollout(), &file).unwrap();
    let first = codex_cli::parse(&file).unwrap();
    assert_eq!(
        store(&env, codex_cli::KIND, codex_cli::FAMILY, &first).new,
        5
    );
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str(
        r#"{"timestamp": "2026-03-03T21:15:00.000Z", "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Fix it."}]}}
{"timestamp": "2026-03-03T21:15:04.000Z", "type": "response_item", "payload": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Fixed: the loop now includes the last row."}]}}
{"timestamp": "2026-03-03T21:15:05.000Z", "type": "response_item", "payload": {"type": "mess"#,
    );
    std::fs::write(&file, text).unwrap();
    let scan = codex_cli::scan(&file).unwrap();
    assert_eq!(
        scan.warnings.len(),
        0,
        "an unterminated last line is not broken"
    );
    let s = store(&env, codex_cli::KIND, codex_cli::FAMILY, &scan.parsed);
    assert_eq!((s.new, s.duplicates), (2, 5));
    assert_eq!(records_of(&env, CODEX_SESSION).len(), 7);
}

#[test]
fn codex_folder_reads_rollouts_the_old_form_and_the_history() {
    let scan = codex_cli::scan(&fx("codex_cli")).unwrap();
    let ids: Vec<_> = scan
        .parsed
        .iter()
        .map(|p| p.conv.external_id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "0198a000-1111-7222-8333-444455556666",
            CODEX_SESSION,
            "0198b111-2222-7333-8444-555566667777",
        ],
        "oldest first; the session with a rollout file is not repeated from history.jsonl"
    );
    assert_eq!(scan.warnings.get("W_NO_TIMESTAMPS"), Some(&1));

    // The old single-file form: items carry no time, so they get the session's (with its offset).
    let old = &scan.parsed[0];
    let shape: Vec<_> = old
        .messages
        .iter()
        .map(|m| (role(m), m.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("user", "human", None),
                "Rename the tide table column from height to level."
            ),
            (("machine", "machine", None), "shell: rg height src/tide.rs"),
            (
                ("machine", "machine", Some("log")),
                "src/tide.rs:12: height"
            ),
            (
                ("assistant", "machine", None),
                "Renamed the column in src/tide.rs and the two queries that read it."
            ),
        ]
    );
    assert!(old
        .messages
        .iter()
        .all(|m| m.claimed_at_ms == Some(1_763_627_400_000)));
    assert_eq!(old.messages[0].meta["tz"], "+01:00");
    assert_eq!(old.messages[0].meta["claimed_at_from"], "session");
    assert_eq!(old.conv.meta["warnings"]["W_NO_TIMESTAMPS"], 1);

    // history.jsonl: what the person typed, for the session that has no rollout file.
    let hist = &scan.parsed[2];
    assert_eq!(hist.conv.meta["from"], "history");
    let shape: Vec<_> = hist
        .messages
        .iter()
        .map(|m| (role(m), m.text.as_str(), m.claimed_at_ms))
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("user", "human", None),
                "Draft the Tidepool release notes.",
                Some(1_772_658_000_000)
            ),
            (
                ("user", "human", None),
                "Shorter, three bullets.",
                Some(1_772_658_090_000)
            ),
        ]
    );

    let env = env();
    let s = store(&env, codex_cli::KIND, codex_cli::FAMILY, &scan.parsed);
    assert_eq!((s.new, s.duplicates), (11, 0));
    let again = store(
        &env,
        codex_cli::KIND,
        codex_cli::FAMILY,
        &codex_cli::parse(&fx("codex_cli")).unwrap(),
    );
    assert_eq!((again.new, again.duplicates), (0, 11));
}

#[test]
fn codex_tolerates_what_it_does_not_know() {
    let tmp = tempfile::tempdir().unwrap();
    let name = "rollout-2026-04-01T08-00-00-0198c222-3333-7444-8555-666677778888.jsonl";
    let file = tmp.path().join(name);
    let lines = [
        // No id in session_meta: the UUID of the file name is the session; credentials in the URL go.
        r#"{"timestamp":"2026-04-01T10:00:00+02:00","type":"session_meta","payload":{"cwd":"/Users/lena/code/tidepool","git":{"repository_url":"https://lena:tok123@example.invalid/lena/tidepool.git"}}}"#,
        r"{ this line is broken",
        r#"{"timestamp":"2026-04-01T10:00:01+02:00","type":"brand_new_type","payload":{}}"#,
        r#"{"timestamp":"2026-04-01T10:00:02+02:00","type":"response_item","payload":{"type":"brand_new_item"}}"#,
        r#"{"timestamp":"2026-04-01T10:00:03+02:00","type":"response_item","payload":{"type":"message","id":"msg_1","role":"user","content":[{"type":"input_text","text":"<user_instructions>\nBe brief.\n</user_instructions>"},{"type":"input_text","text":"<repo_state>\nclean\n</repo_state>"},{"type":"input_text","text":"What is the tide at noon?"},{"type":"input_image","image_url":"data:image/png;base64,AAAA"}]}}"#,
        r#"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"Sandbox: read-only."}]}}"#,
        r#"{"timestamp":"2026-04-01T10:00:05+02:00","type":"response_item","payload":{"type":"local_shell_call","call_id":"c2","action":{"type":"exec","command":["tide","--at","12:00"]}}}"#,
        r#"{"timestamp":"2026-04-01T10:00:06+02:00","type":"response_item","payload":{"type":"function_call_output","call_id":"c2","output":"Exit code: 2\nOutput:\nno such harbour"}}"#,
        r#"{"timestamp":"2026-04-01T10:00:07+02:00","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"c3","input":"*** Begin Patch"}}"#,
        r#"{"timestamp":"2026-04-01T10:00:08+02:00","type":"compacted","payload":{"message":"Summary so far: the harbour is missing."}}"#,
        r#"{"timestamp":"2026-04-01T10:00:09+02:00","type":"response_item","payload":{"type":"message","id":"msg_1","role":"assistant","content":[{"type":"output_text","text":"The harbour is not in the table."}]}}"#,
    ];
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    let scan = codex_cli::scan(&file).unwrap();
    assert_eq!(scan.warnings.get("W_PARSE_UNIT"), Some(&1));
    assert_eq!(scan.unknown_types, 2);
    let p = &scan.parsed[0];
    let sid = "0198c222-3333-7444-8555-666677778888";
    assert_eq!(p.conv.external_id, sid);
    assert_eq!(p.conv.meta["warnings"]["W_PARSE_UNIT"], 1);
    assert_eq!(p.conv.meta["unknown_types"], 2);
    assert_eq!(
        p.conv.meta["git"]["repository_url"],
        "https://example.invalid/lena/tidepool.git"
    );
    let shape: Vec<_> = p
        .messages
        .iter()
        .map(|m| (role(m), m.external_id.clone(), m.part, m.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("machine", "machine", Some("log")),
                format!("{sid}#msg_1"),
                10,
                "<user_instructions>\nBe brief.\n</user_instructions>"
            ),
            (
                ("machine", "machine", Some("log")),
                format!("{sid}#msg_1"),
                11,
                "<repo_state>\nclean\n</repo_state>"
            ),
            (
                ("user", "human", None),
                format!("{sid}#msg_1"),
                0,
                "What is the tide at noon?\n[image]"
            ),
            (
                ("machine", "machine", Some("log")),
                format!("{sid}#6"),
                0,
                "Sandbox: read-only."
            ),
            (
                ("machine", "machine", None),
                format!("{sid}#7"),
                0,
                "local_shell: tide --at 12:00"
            ),
            (
                ("machine", "machine", Some("error")),
                format!("{sid}#8"),
                0,
                "Exit code: 2\nOutput:\nno such harbour"
            ),
            (
                ("machine", "machine", None),
                format!("{sid}#9"),
                0,
                "apply_patch: *** Begin Patch"
            ),
            (
                ("machine", "machine", Some("log")),
                format!("{sid}#10"),
                0,
                "Summary so far: the harbour is missing."
            ),
            // An item id that was already used in the file falls back to the line number.
            (
                ("assistant", "machine", None),
                format!("{sid}#11"),
                0,
                "The harbour is not in the table."
            ),
        ]
    );
    // 10:00:03 +02:00 is 08:00:03 UTC; the offset is kept; a line without a time inherits the last one.
    assert_eq!(p.messages[2].claimed_at_ms, Some(1_775_030_403_000));
    assert_eq!(p.messages[2].meta["tz"], "+02:00");
    assert_eq!(p.messages[3].claimed_at_ms, Some(1_775_030_403_000));
    assert_eq!(p.messages[3].meta["claimed_at_inherited"], true);

    // An older variant without `response_item` messages: the `event_msg` texts are used instead.
    let events = tmp
        .path()
        .join("rollout-2026-04-02T08-00-00-0198d333-4444-7555-8666-777788889999.jsonl");
    std::fs::write(
        &events,
        r#"{"timestamp":"2026-04-02T08:00:00Z","type":"session_meta","payload":{"id":"ev-1","cwd":"/Users/lena/code/tidepool"}}
{"timestamp":"2026-04-02T08:00:01Z","type":"event_msg","payload":{"type":"user_message","message":"Ping?"}}
{"timestamp":"2026-04-02T08:00:02Z","type":"event_msg","payload":{"type":"agent_message","message":"Pong."}}
{"timestamp":"2026-04-02T08:00:03Z","type":"event_msg","payload":{"type":"token_count","info":{}}}
"#,
    )
    .unwrap();
    let p = &codex_cli::parse(&events).unwrap()[0];
    let shape: Vec<_> = p
        .messages
        .iter()
        .map(|m| (role(m), m.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (("user", "human", None), "Ping?"),
            (("assistant", "machine", None), "Pong."),
        ]
    );
    assert_eq!(p.conv.meta["from"], "event_msg");
}

#[test]
fn codex_skips_an_over_long_line_and_reports_format_drift() {
    let tmp = tempfile::tempdir().unwrap();
    let meta =
        r#"{"timestamp":"2026-04-03T08:00:00Z","type":"session_meta","payload":{"id":"long-1"}}"#;
    let user = r#"{"timestamp":"2026-04-03T08:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Still here."}]}}"#;
    // One line of 33 MiB (a huge tool output): skipped without being held in memory, and counted.
    let file = tmp.path().join("rollout-long.jsonl");
    let mut body = Vec::with_capacity(34 * 1024 * 1024);
    body.extend_from_slice(meta.as_bytes());
    body.extend_from_slice(b"\n{\"timestamp\":\"2026-04-03T08:00:01Z\",\"type\":\"response_item\",\"payload\":{\"output\":\"");
    body.resize(body.len() + 33 * 1024 * 1024, b'x');
    body.extend_from_slice(b"\"}}\n");
    body.extend_from_slice(user.as_bytes());
    body.push(b'\n');
    std::fs::write(&file, body).unwrap();
    let scan = codex_cli::scan(&file).unwrap();
    assert_eq!(scan.warnings.get("W_LINE_TOO_LONG"), Some(&1));
    let p = &scan.parsed[0];
    assert_eq!(p.messages.len(), 1);
    assert_eq!(
        p.messages[0].external_id, "long-1#3",
        "line numbers stay those of the file"
    );

    // More than 20 % broken units and at least 50 of them: the file is marked as drifted.
    let drift = tmp.path().join("rollout-drift.jsonl");
    let mut text = format!("{meta}\n");
    for _ in 0..60 {
        text.push_str("{ broken\n");
    }
    text.push_str(user);
    text.push('\n');
    std::fs::write(&drift, text).unwrap();
    let scan = codex_cli::scan(&drift).unwrap();
    assert_eq!(scan.warnings.get("W_PARSE_UNIT"), Some(&60));
    assert_eq!(scan.warnings.get("E_FORMAT_DRIFT"), Some(&1));
    assert_eq!(scan.parsed[0].conv.meta["warnings"]["E_FORMAT_DRIFT"], 1);
    assert_eq!(
        scan.parsed[0].messages.len(),
        1,
        "what can be read is still read"
    );
}

#[test]
fn a_secret_in_the_first_message_reaches_neither_the_record_nor_the_title() {
    // Synthetic key in the shape of rule "api_key" (as in fixtures/ingest/redaction).
    let key = "sk-ant-api03-VtVw9Hx3hUoh40ahcPKubGZbBsHXhpejB0qIg_PZ";
    let env = env();
    let file = env.dir.path().join("rollout-secret.jsonl");
    std::fs::write(
        &file,
        format!(
            r#"{{"timestamp":"2026-04-04T08:00:00Z","type":"session_meta","payload":{{"id":"sec-1"}}}}
{{"timestamp":"2026-04-04T08:00:01Z","type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"Use {key} for the call."}}]}}}}
"#
        ),
    )
    .unwrap();
    let parsed = codex_cli::parse(&file).unwrap();
    let title = parsed[0].conv.derived_title.clone().unwrap();
    assert!(!title.contains("sk-ant"), "{title}");
    assert!(
        title.starts_with("Use \u{2039}secret:api_key\u{203a}"),
        "{title}"
    );
    let s = store(&env, codex_cli::KIND, codex_cli::FAMILY, &parsed);
    assert_eq!((s.new, s.redacted), (1, 1));
    assert_eq!(
        count(
            &env,
            "SELECT (SELECT count(*) FROM records WHERE text LIKE '%sk-ant%')
                  + (SELECT count(*) FROM conversations WHERE title LIKE '%sk-ant%' OR meta LIKE '%sk-ant%')"
        ),
        0
    );
    assert_eq!(count(&env, "SELECT count(*) FROM redactions"), 1);
}

// ── Gemini CLI (Testfall 8) ─────────────────────────────────────────────────────────────────

fn gemini_session() -> PathBuf {
    fx(&format!(
        "gemini_cli/tmp/{GEMINI_HASH}/chats/session-1.json"
    ))
}

#[test]
fn t8_gemini_session_is_mapped_and_tied_to_its_project() {
    let known = vec!["/Users/lena/code/tidepool".to_string(), ATLAS.to_string()];
    let scan = gemini_cli::scan_with(&gemini_session(), &known).unwrap();
    assert_eq!(scan.parsed.len(), 1);
    assert_eq!((scan.warnings.len(), scan.unknown_types), (0, 0));
    let p = &scan.parsed[0];
    assert_eq!(p.conv.external_id, "g-sess-1");
    assert_eq!(
        p.conv.project_path.as_deref(),
        Some(ATLAS),
        "hash of the known folder matches"
    );
    assert_eq!(p.conv.meta["project_hash"], GEMINI_HASH);
    assert_eq!(p.conv.model.as_deref(), Some("gemini-test-2"));
    assert_eq!(
        p.conv.derived_title.as_deref(),
        Some("List the slowest tests in atlas.")
    );
    let shape: Vec<_> = p
        .messages
        .iter()
        .map(|m| {
            (
                role(m),
                m.external_id.as_str(),
                m.part,
                m.text.as_str(),
                m.claimed_at_ms,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("user", "human", None),
                "g-sess-1#m1",
                0,
                "List the slowest tests in atlas.",
                Some(1_772_992_800_000)
            ),
            (
                ("assistant", "machine", None),
                "g-sess-1#m2",
                0,
                "I ran the suite; merge::big_log takes 4.2 s.",
                Some(1_772_992_820_000)
            ),
            (
                ("machine", "machine", Some("log")),
                "g-sess-1#m2",
                1,
                "run_shell_command: cargo test -- --report-time\nmerge::big_log 4.2s",
                Some(1_772_992_820_000)
            ),
            (
                ("machine", "machine", Some("log")),
                "g-sess-1#m3",
                0,
                "Checkpoint saved.",
                Some(1_772_992_860_000)
            ),
            (
                ("machine", "machine", Some("error")),
                "g-sess-1#m4",
                0,
                "Quota exceeded for model gemini-test-2.",
                Some(1_772_992_980_000)
            ),
        ]
    );
    assert_eq!(p.messages[1].display_name.as_deref(), Some("gemini-test-2"));
    assert_eq!(p.messages[2].meta["tool"], "run_shell_command");

    // Without a known folder the session keeps its hash and a hint for the hub's question.
    let p = &gemini_cli::parse(&gemini_session()).unwrap()[0];
    assert_eq!(p.conv.project_path, None);
    assert_eq!(p.conv.meta["project_hint"], "Gemini 6087c0f4");
}

#[test]
fn t8_gemini_end_to_end_second_run_and_rewritten_file() {
    let env = env();
    let known = vec![ATLAS.to_string()];
    let parsed = gemini_cli::scan_with(&gemini_session(), &known)
        .unwrap()
        .parsed;
    let s = store(&env, gemini_cli::KIND, gemini_cli::FAMILY, &parsed);
    assert_eq!((s.new, s.duplicates, s.versions), (5, 0, 0));
    let shape: Vec<_> = records_of(&env, "g-sess-1")
        .into_iter()
        .map(|r| (r.0, r.1, r.2.unwrap()))
        .collect();
    let want = [
        ("user", "human", "idea"),
        ("assistant", "machine", "answer"),
        ("machine", "machine", "log"),
        ("machine", "machine", "log"),
        ("machine", "machine", "error"),
    ];
    assert_eq!(shape.len(), want.len());
    for (g, w) in shape.iter().zip(want) {
        assert_eq!((g.0.as_str(), g.1.as_str(), g.2.as_str()), w);
    }
    let (_, project, model) = conversation(&env, "g-sess-1");
    assert_eq!(project.as_deref(), Some("atlas"));
    assert_eq!(model.as_deref(), Some("gemini-test-2"));
    let again = store(&env, gemini_cli::KIND, gemini_cli::FAMILY, &parsed);
    assert_eq!((again.new, again.duplicates), (0, 5));

    // The CLI rewrites the whole file on every message: one answer changed, one message is new.
    let file = env.dir.path().join("session-1.json");
    let text = std::fs::read_to_string(gemini_session())
        .unwrap()
        .replace("takes 4.2 s.", "takes 4.2 s, far more than the rest.")
        .replace(
            "\"content\": \"Quota exceeded for model gemini-test-2.\"\n    }",
            "\"content\": \"Quota exceeded for model gemini-test-2.\"\n    },\n    {\"id\": \"m5\", \"timestamp\": \"2026-03-08T18:04:00.000Z\", \"type\": \"user\", \"content\": \"Then stop here.\"}",
        );
    std::fs::write(&file, text).unwrap();
    let parsed = gemini_cli::scan_with(&file, &known).unwrap().parsed;
    assert_eq!(parsed[0].messages.len(), 6);
    let s = store(&env, gemini_cli::KIND, gemini_cli::FAMILY, &parsed);
    assert_eq!((s.new, s.versions, s.duplicates), (1, 1, 4));
    let recs = records_of(&env, "g-sess-1");
    assert_eq!(
        recs.len(),
        6,
        "the old version is kept but no longer current"
    );
    assert!(recs
        .iter()
        .any(|r| r.3.ends_with("far more than the rest.")));
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE is_current = 0"),
        1
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend' AND refers_to_seq IS NOT NULL"
        ),
        1
    );
}

#[test]
fn gemini_folder_adds_typed_inputs_and_checkpoints() {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&fx("gemini_cli"), tmp.path());
    let scan = gemini_cli::scan(tmp.path()).unwrap();
    let ids: Vec<_> = scan
        .parsed
        .iter()
        .map(|p| p.conv.external_id.clone())
        .collect();
    let checkpoint = format!("checkpoint:{GEMINI_HASH}/before-refactor");
    assert_eq!(
        ids,
        [
            checkpoint.clone(),
            "g-sess-0".to_string(),
            "g-sess-1".to_string()
        ],
        "oldest first (the checkpoint by its mtime); g-sess-1 is not repeated from logs.json"
    );
    assert_eq!(scan.warnings.get("W_NO_TIMESTAMPS"), Some(&1));

    // logs.json: the typed inputs of a session without a session file.
    let logs = conv(&scan.parsed, "g-sess-0");
    assert_eq!(logs.conv.meta["from"], "logs");
    assert_eq!(logs.conv.meta["project_hash"], GEMINI_HASH);
    let shape: Vec<_> = logs
        .messages
        .iter()
        .map(|m| {
            (
                role(m),
                m.external_id.as_str(),
                m.text.as_str(),
                m.claimed_at_ms,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("user", "human", None),
                "g-sess-0#log0",
                "Which crates does atlas pull in for merging?",
                Some(1_772_878_500_000)
            ),
            (
                ("user", "human", None),
                "g-sess-0#log1",
                "Only the direct ones.",
                Some(1_772_878_590_000)
            ),
        ]
    );

    // A checkpoint has no times: all records get the file's mtime, and that is said.
    let cp = conv(&scan.parsed, &checkpoint);
    assert_eq!(cp.conv.title.as_deref(), Some("before-refactor"));
    assert_eq!(cp.conv.meta["warnings"]["W_NO_TIMESTAMPS"], 1);
    let shape: Vec<_> = cp
        .messages
        .iter()
        .map(|m| (role(m), m.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("machine", "machine", Some("log")),
                "This is the Gemini CLI. We are setting up the context for our chat."
            ),
            (
                ("assistant", "machine", None),
                "Got it. Thanks for the context!"
            ),
            (
                ("user", "human", None),
                "Show me the merge loop before I refactor it."
            ),
            (("assistant", "machine", None), "Reading the file."),
            (
                ("machine", "machine", None),
                "read_file: /Users/lena/code/atlas/src/merge.rs"
            ),
            (
                ("machine", "machine", None),
                "for i in 0..last { merge(i) }"
            ),
            (
                ("assistant", "machine", None),
                "The loop stops one row early: 0..last leaves out the last row."
            ),
        ]
    );
    assert!(cp.messages.iter().all(|m| m.claimed_at_ms == Some(MTIME)));
    assert!(cp
        .messages
        .iter()
        .all(|m| m.meta["claimed_at_from"] == "mtime"));

    let env = env();
    let s = store(&env, gemini_cli::KIND, gemini_cli::FAMILY, &scan.parsed);
    assert_eq!((s.new, s.duplicates), (14, 0));
    let again = store(
        &env,
        gemini_cli::KIND,
        gemini_cli::FAMILY,
        &gemini_cli::parse(tmp.path()).unwrap(),
    );
    assert_eq!((again.new, again.duplicates), (0, 14));
}

#[test]
fn gemini_tolerates_broken_and_unknown_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let chats = tmp.path().join("chats");
    std::fs::create_dir_all(&chats).unwrap();
    std::fs::write(
        chats.join("session-9.json"),
        r#"{"sessionId":"g-9","startTime":"2026-03-09T09:00:00+01:00","messages":[
            {"id":"a","timestamp":"2026-03-09T09:00:00+01:00","type":"user","content":[{"text":"Part one."},{"text":"Part two."}]},
            "not an object",
            {"id":"b","type":"hologram","content":"?"},
            {"id":"c","type":"gemini","content":"","toolCalls":[{"id":"t","name":"write_file","args":{"file_path":"notes.md"},"status":"error","result":"permission denied"}]},
            {"type":"gemini","content":"No id and no time."}
        ]}"#,
    )
    .unwrap();
    std::fs::write(chats.join("session-broken.json"), "{ not json").unwrap();
    let scan = gemini_cli::scan(tmp.path()).unwrap();
    assert_eq!(
        scan.warnings.get("W_PARSE_UNIT"),
        Some(&2),
        "one entry, one file"
    );
    assert_eq!(scan.unknown_types, 1);
    let p = conv(&scan.parsed, "g-9");
    let shape: Vec<_> = p
        .messages
        .iter()
        .map(|m| (role(m), m.external_id.as_str(), m.part, m.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (("user", "human", None), "g-9#a", 0, "Part one.\nPart two."),
            (
                ("machine", "machine", Some("error")),
                "g-9#c",
                1,
                "write_file: notes.md\npermission denied"
            ),
            (
                ("assistant", "machine", None),
                "g-9#i4",
                0,
                "No id and no time."
            ),
        ]
    );
    assert_eq!(p.messages[0].claimed_at_ms, Some(1_773_043_200_000));
    assert_eq!(p.messages[0].meta["tz"], "+01:00");
    assert_eq!(p.messages[2].meta["claimed_at_inherited"], true);
    assert_eq!(p.conv.project_path, None);
    assert_eq!(p.conv.meta.get("project_hint"), None, "no hash, no hint");
}

// ── Antigravity (Testfall 10) ───────────────────────────────────────────────────────────────

#[test]
fn t10_antigravity_brings_in_the_plans_and_says_what_it_cannot_read() {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&fx("antigravity"), tmp.path());
    let scan = antigravity::scan(tmp.path()).unwrap();
    let plan_id = format!("{BRAIN}/plan.md");
    let task_id = format!("{BRAIN}/task.md");
    let ids: Vec<_> = scan
        .parsed
        .iter()
        .map(|p| p.conv.external_id.clone())
        .collect();
    assert_eq!(ids, [plan_id.clone(), task_id.clone()]);

    let plan = conv(&scan.parsed, &plan_id);
    assert_eq!(plan.conv.title.as_deref(), Some("Plan"));
    assert_eq!(plan.conv.meta["path"], format!("brain/{plan_id}"));
    assert_eq!(plan.conv.meta["conversation_id"], BRAIN);
    assert_eq!(plan.messages.len(), 1);
    let m = &plan.messages[0];
    assert_eq!(role(m), ("assistant", "machine", Some("plan")));
    assert!(m.is_file);
    assert_eq!(
        m.text,
        "# Plan\n\n1. Reproduce the bug with an empty change log.\n2. Fix the loop bound.\n3. Run the replication test."
    );
    assert_eq!(m.claimed_at_ms, Some(MTIME));
    assert_eq!(m.meta["section_path"], serde_json::json!(["Plan"]));
    assert_eq!(m.meta["claimed_at_from"], "mtime");

    // The protobuf chats: sub-source `not_readable` with E_NOT_READABLE, the source is `partial`.
    assert_eq!(scan.status(), "partial");
    assert_eq!(scan.error_code(), None);
    let part = |name: &str| scan.parts.iter().find(|p| p.name == name).unwrap();
    assert_eq!(
        (
            part("brain").status.as_str(),
            part("brain").files,
            part("brain").readable
        ),
        ("ok", 2, 2)
    );
    let chats = part("conversations");
    assert_eq!(chats.status, "not_readable");
    assert_eq!(chats.code.as_deref(), Some("E_NOT_READABLE"));
    assert_eq!((chats.files, chats.readable), (1, 0));
    assert_eq!(
        chats.message.as_deref(),
        Some(antigravity::NOT_READABLE_TEXT)
    );
    // The plain `parse` result carries the same in every conversation's meta.
    assert_eq!(plan.conv.meta["source"]["status"], "partial");
    assert_eq!(
        plan.conv.meta["source"]["parts"]["conversations"]["code"],
        "E_NOT_READABLE"
    );

    let env = env();
    let s = store(&env, antigravity::KIND, antigravity::FAMILY, &scan.parsed);
    assert_eq!((s.new, s.duplicates), (2, 0));
    for id in [&plan_id, &task_id] {
        let recs = records_of(&env, id);
        assert_eq!(recs.len(), 1);
        assert_eq!(
            (recs[0].0.as_str(), recs[0].1.as_str(), recs[0].2.as_deref()),
            ("assistant", "machine", Some("plan"))
        );
        assert_eq!(recs[0].4, Some(MTIME));
    }
    let again = store(
        &env,
        antigravity::KIND,
        antigravity::FAMILY,
        &antigravity::parse(tmp.path()).unwrap(),
    );
    assert_eq!((again.new, again.duplicates), (0, 2));

    // The agent ticks a box: only that document gets a new version (ledger `amend`).
    let task = tmp.path().join("brain").join(BRAIN).join("task.md");
    let text = std::fs::read_to_string(&task)
        .unwrap()
        .replace("- [ ] Add", "- [x] Add");
    std::fs::write(&task, text).unwrap();
    set_mtime(&task, MTIME + 60_000);
    let s = store(
        &env,
        antigravity::KIND,
        antigravity::FAMILY,
        &antigravity::parse(tmp.path()).unwrap(),
    );
    assert_eq!((s.new, s.versions, s.duplicates), (0, 1, 1));
    let recs = records_of(&env, &task_id);
    assert_eq!(recs.len(), 1);
    assert!(recs[0].3.contains("- [x] Add a test for empty logs"));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE version_of IS NOT NULL AND version_no = 2"
        ),
        1
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend'"
        ),
        1
    );
}

fn pb_field(field: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![(field << 3) | 2, u8::try_from(payload.len()).unwrap()];
    v.extend_from_slice(payload);
    v
}

#[test]
fn antigravity_readable_protobuf_is_shown_but_not_guessed_at() {
    // A well-formed protobuf with text in it: readable, but without the schema nobody knows who
    // spoke — so no record is made of it and the case is counted.
    let msg = pb_field(
        1,
        &pb_field(2, b"Why does the merge loop skip the last row?"),
    );
    assert_eq!(
        antigravity::pb_strings(&msg),
        Some(vec![
            "Why does the merge loop skip the last row?".to_string()
        ])
    );
    let tmp = tempfile::tempdir().unwrap();
    let chats = tmp.path().join("conversations");
    std::fs::create_dir_all(&chats).unwrap();
    std::fs::write(chats.join("a.pb"), &msg).unwrap();
    let scan = antigravity::scan(tmp.path()).unwrap();
    assert_eq!(scan.parsed.len(), 0);
    assert_eq!(scan.parts[0].status, "readable_unmapped");
    assert_eq!(scan.warnings.get("W_FORMAT_VARIANT"), Some(&1));
    assert_eq!(scan.status(), "error");
    assert_eq!(scan.error_code(), Some("E_FORMAT_EMPTY"));

    // Only unreadable chats and nothing else: the source itself is E_NOT_READABLE.
    let fixture_pb = std::fs::read(fx(&format!("antigravity/conversations/{BRAIN}.pb"))).unwrap();
    assert_eq!(antigravity::pb_strings(&fixture_pb), None);
    std::fs::write(chats.join("a.pb"), &fixture_pb).unwrap();
    let scan = antigravity::scan(tmp.path()).unwrap();
    assert_eq!(
        (scan.status(), scan.error_code()),
        ("error", Some("E_NOT_READABLE"))
    );
}

// ── Cursor (Testfall 9) ─────────────────────────────────────────────────────────────────────

#[test]
fn t9_cursor_composer_and_old_chat() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = cursor_workspace(tmp.path());
    let db = ws.join("state.vscdb");
    let before = std::fs::read(&db).unwrap();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let scan = cursor::scan_in(&ws, &work).unwrap();

    // The source database is untouched, nothing was written next to it, and the copy is gone.
    assert_eq!(std::fs::read(&db).unwrap(), before);
    let mut beside: Vec<_> = std::fs::read_dir(&ws)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    beside.sort();
    assert_eq!(beside, ["state.vscdb", "workspace.json"]);
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);

    assert_eq!(scan.parsed.len(), 2);
    assert_eq!(scan.warnings.get("W_FORMAT_VARIANT"), None);
    assert_eq!(
        scan.warnings.get("W_NO_TIMESTAMPS"),
        Some(&1),
        "the old chat has no times"
    );
    assert_eq!(scan.unknown_types, 0);

    let c1 = conv(&scan.parsed, "c1");
    assert_eq!(c1.conv.title.as_deref(), Some("Fix merge loop"));
    assert_eq!(
        c1.conv.project_path.as_deref(),
        Some(ATLAS),
        "from workspace.json"
    );
    let shape: Vec<_> = c1
        .messages
        .iter()
        .map(|m| {
            (
                role(m),
                m.external_id.as_str(),
                m.part,
                m.text.as_str(),
                m.claimed_at_ms,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("user", "human", None),
                "c1#b1",
                0,
                "Why does the merge loop skip the last row?",
                Some(1_772_485_200_100)
            ),
            (
                ("assistant", "machine", None),
                "c1#b2",
                0,
                "The range is exclusive; use 0..=last.",
                Some(1_772_485_210_000)
            ),
            (
                ("machine", "machine", None),
                "c1#b3",
                1,
                "run_terminal_cmd: cargo test",
                Some(1_772_485_220_000)
            ),
            (
                ("user", "human", None),
                "c1#b4",
                0,
                "Great, that fixed it.",
                Some(1_772_485_300_000)
            ),
        ]
    );
    assert_eq!(c1.messages[2].meta["tool"], "run_terminal_cmd");

    let old = conv(&scan.parsed, "t1");
    assert_eq!(old.conv.title.as_deref(), Some("Old chat"));
    assert_eq!(old.conv.project_path.as_deref(), Some(ATLAS));
    assert_eq!(old.conv.model.as_deref(), Some("gpt-test-4"));
    let shape: Vec<_> = old
        .messages
        .iter()
        .map(|m| {
            (
                role(m),
                m.external_id.as_str(),
                m.text.as_str(),
                m.claimed_at_ms,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (("user", "human", None), "t1#0", "Explain lifetimes", None),
            (
                ("assistant", "machine", None),
                "t1#1",
                "A lifetime names how long a reference is valid.",
                None
            ),
        ]
    );
}

#[test]
fn t9_cursor_end_to_end_second_run_and_changes() {
    let env = env();
    let ws = cursor_workspace(env.dir.path());
    let parsed = cursor::parse(&ws).unwrap();
    let s = store(&env, cursor::KIND, cursor::FAMILY, &parsed);
    assert_eq!((s.new, s.duplicates, s.versions), (6, 0, 0));
    let shape: Vec<_> = records_of(&env, "c1")
        .into_iter()
        .map(|r| (r.0, r.1, r.2.unwrap()))
        .collect();
    let want = [
        ("user", "human", "question"),
        ("assistant", "machine", "answer"),
        ("machine", "machine", "log"),
        ("user", "human", "praise"),
    ];
    assert_eq!(shape.len(), want.len());
    for (g, w) in shape.iter().zip(want) {
        assert_eq!((g.0.as_str(), g.1.as_str(), g.2.as_str()), w);
    }
    let (title, project, _) = conversation(&env, "c1");
    assert_eq!(
        (title.as_deref(), project.as_deref()),
        (Some("Fix merge loop"), Some("atlas"))
    );
    let (title, project, model) = conversation(&env, "t1");
    assert_eq!(
        (title.as_deref(), project.as_deref(), model.as_deref()),
        (Some("Old chat"), Some("atlas"), Some("gpt-test-4"))
    );
    let old = records_of(&env, "t1");
    assert_eq!(old.len(), 2);
    assert!(
        old.iter().all(|r| r.4.is_none()),
        "date unknown stays unknown"
    );

    // Second run without a change: nothing new.
    let again = store(
        &env,
        cursor::KIND,
        cursor::FAMILY,
        &cursor::parse(&ws).unwrap(),
    );
    assert_eq!((again.new, again.duplicates, again.versions), (0, 6, 0));

    // Cursor rewrote an answer and the person asked on: one new version, one new record.
    let c = rusqlite::Connection::open(ws.join("state.vscdb")).unwrap();
    c.execute(
        "UPDATE cursorDiskKV SET value = ?1 WHERE key = 'bubbleId:c1:b2'",
        [r#"{"type":2,"text":"The range is exclusive; use 0..=last instead of 0..last.","createdAt":1772485210000}"#],
    )
    .unwrap();
    c.execute(
        "INSERT INTO cursorDiskKV VALUES ('bubbleId:c1:b5', ?1)",
        [r#"{"type":1,"text":"Add a test for it.","createdAt":1772485400000}"#],
    )
    .unwrap();
    let composer: String = c
        .query_row(
            "SELECT value FROM cursorDiskKV WHERE key = 'composerData:c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    c.execute(
        "UPDATE cursorDiskKV SET value = ?1 WHERE key = 'composerData:c1'",
        params![composer.replace(
            r#"{"bubbleId":"b4","type":1}"#,
            r#"{"bubbleId":"b4","type":1},{"bubbleId":"b5","type":1}"#
        )],
    )
    .unwrap();
    drop(c);
    let s = store(
        &env,
        cursor::KIND,
        cursor::FAMILY,
        &cursor::parse(&ws).unwrap(),
    );
    assert_eq!((s.new, s.versions, s.duplicates), (1, 1, 5));
    let recs = records_of(&env, "c1");
    assert_eq!(recs.len(), 5);
    assert!(recs
        .iter()
        .any(|r| r.3 == "The range is exclusive; use 0..=last instead of 0..last."));
    assert_eq!(recs[4].3, "Add a test for it.");
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend'"
        ),
        1
    );
}

#[test]
fn cursor_global_store_with_workspace_reference_and_unknown_shapes() {
    // As on a real machine: the chats live in globalStorage, a workspace store only lists the
    // composer ids and names the project folder.
    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("User");
    let global = user.join("globalStorage");
    let ws = user.join("workspaceStorage").join("a1b2");
    std::fs::create_dir_all(&global).unwrap();
    std::fs::create_dir_all(&ws).unwrap();
    let schema = "CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);
                  CREATE TABLE cursorDiskKV (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);";
    let g = rusqlite::Connection::open(global.join("state.vscdb")).unwrap();
    g.execute_batch(schema).unwrap();
    let rows: [(&str, &str); 6] = [
        // Older form: the bubbles inline; no times on them, so composer time + position.
        (
            "composerData:c7",
            r#"{"composerId":"c7","name":"Tide lookup","createdAt":1772700000000,"conversation":[
                {"bubbleId":"x1","type":1,"text":"Why is the tide a day behind?"},
                {"bubbleId":"x2","type":2,"text":"The key is the local date.","modelInfo":{"modelName":"cursor-test-1"},
                 "toolFormerData":{"name":"read_file","params":"{\"path\":\"src/tide.rs\"}","status":"error","result":"file not found"}},
                {"bubbleId":"x3","type":7,"text":"a bubble type nobody knows"}]}"#,
        ),
        // Headers only, one bubble is missing in the store.
        (
            "composerData:c8",
            r#"{"composerId":"c8","createdAt":1772800000000,"fullConversationHeadersOnly":[{"bubbleId":"y1","type":1},{"bubbleId":"gone","type":2}]}"#,
        ),
        (
            "bubbleId:c8:y1",
            r#"{"text":"Type comes from the header.","createdAt":"2026-03-06T13:00:00+01:00"}"#,
        ),
        // A composer in a shape nobody knows, a chat-like value under an unknown key, broken JSON.
        (
            "composerData:c9",
            r#"{"composerId":"c9","turns":[{"text":"hi","type":"user"}]}"#,
        ),
        (
            "aichat.v3.sessions",
            r#"[{"type":"user","text":"some new layout"}]"#,
        ),
        ("composerData:c10", "{ not json"),
    ];
    for (k, v) in rows {
        g.execute("INSERT INTO cursorDiskKV VALUES (?1, ?2)", [k, v])
            .unwrap();
    }
    drop(g);
    let w = rusqlite::Connection::open(ws.join("state.vscdb")).unwrap();
    w.execute_batch(schema).unwrap();
    w.execute(
        "INSERT INTO ItemTable VALUES ('composer.composerData', ?1)",
        [r#"{"allComposers":[{"composerId":"c7"}]}"#],
    )
    .unwrap();
    drop(w);
    std::fs::write(
        ws.join("workspace.json"),
        r#"{"folder":"file:///Users/lena/code/tide%20pool"}"#,
    )
    .unwrap();

    let scan = cursor::scan(&user).unwrap();
    assert_eq!(
        scan.warnings.get("W_FORMAT_VARIANT"),
        Some(&2),
        "{:?}",
        scan.warnings
    );
    assert_eq!(
        scan.warnings.get("W_PARSE_UNIT"),
        Some(&2),
        "missing bubble, broken composer"
    );
    assert_eq!(scan.unknown_types, 1);
    let ids: Vec<_> = scan
        .parsed
        .iter()
        .map(|p| p.conv.external_id.as_str())
        .collect();
    assert_eq!(ids, ["c7", "c8"]);

    let c7 = conv(&scan.parsed, "c7");
    assert_eq!(
        c7.conv.project_path.as_deref(),
        Some("/Users/lena/code/tide pool")
    );
    assert_eq!(c7.conv.model.as_deref(), Some("cursor-test-1"));
    assert_eq!(c7.conv.meta["unknown_types"], 1);
    let shape: Vec<_> = c7
        .messages
        .iter()
        .map(|m| {
            (
                role(m),
                m.external_id.as_str(),
                m.part,
                m.text.as_str(),
                m.claimed_at_ms,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                ("user", "human", None),
                "c7#x1",
                0,
                "Why is the tide a day behind?",
                Some(1_772_700_000_000)
            ),
            (
                ("assistant", "machine", None),
                "c7#x2",
                0,
                "The key is the local date.",
                Some(1_772_700_000_001)
            ),
            (
                ("machine", "machine", Some("error")),
                "c7#x2",
                1,
                "read_file: src/tide.rs",
                Some(1_772_700_000_001)
            ),
            (
                ("machine", "machine", Some("error")),
                "c7#x2",
                2,
                "file not found",
                Some(1_772_700_000_001)
            ),
        ]
    );
    assert_eq!(c7.messages[0].meta["claimed_at_from"], "composer");

    let c8 = conv(&scan.parsed, "c8");
    assert_eq!(
        c8.conv.project_path, None,
        "no workspace lists this composer"
    );
    assert_eq!(c8.messages.len(), 1);
    assert_eq!(role(&c8.messages[0]), ("user", "human", None));
    assert_eq!(c8.messages[0].claimed_at_ms, Some(1_772_798_400_000));
    assert_eq!(c8.messages[0].meta["tz"], "+01:00");
    assert_eq!(c8.conv.meta["warnings"]["W_PARSE_UNIT"], 1);
}

#[test]
fn cursor_refuses_what_is_not_a_database() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = tmp.path().join("state.vscdb");
    std::fs::write(&fake, "this is not SQLite").unwrap();
    assert!(cursor::parse(&fake).is_err());
    assert!(cursor::parse(&tmp.path().join("missing.vscdb")).is_err());
}

// ── Windsurf ────────────────────────────────────────────────────────────────────────────────

#[test]
fn windsurf_memories_are_the_persons_rules_and_cascade_is_not_readable() {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&fx("windsurf/codeium/windsurf"), tmp.path());
    let scan = windsurf::scan(tmp.path()).unwrap();
    let ids: Vec<_> = scan
        .parsed
        .iter()
        .map(|p| p.conv.external_id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["memories/atlas-conventions.md", "memories/global_rules.md"]
    );

    let rules = conv(&scan.parsed, "memories/global_rules.md");
    assert_eq!(rules.conv.title.as_deref(), Some("Global rules"));
    assert_eq!(rules.conv.project_path, None);
    let keys: Vec<_> = rules
        .messages
        .iter()
        .map(|m| (role(m), m.meta["section_key"].as_str().unwrap(), m.is_file))
        .collect();
    assert_eq!(
        keys,
        [
            // The short opening section merges with the next one (04 §2.1).
            (("user", "human", Some("fact")), "Global rules#1", true),
            (
                ("user", "human", Some("fact")),
                "Global rules/Reviews#1",
                true
            ),
        ]
    );
    assert!(rules.messages[0]
        .text
        .starts_with("# Global rules\n\nAnswer in short sentences."));
    assert!(rules.messages[0].text.contains("## Code style"));
    assert_eq!(
        rules.messages[1].meta["section_path"],
        serde_json::json!(["Global rules", "Reviews"])
    );
    assert_eq!(rules.messages[0].claimed_at_ms, Some(MTIME));

    assert_eq!(scan.status(), "partial");
    let cascade = scan.parts.iter().find(|p| p.name == "cascade").unwrap();
    assert_eq!(cascade.status, "not_readable");
    assert_eq!(cascade.code.as_deref(), Some("E_NOT_READABLE"));
    assert_eq!((cascade.files, cascade.readable), (1, 0));
    assert_eq!(
        cascade.message.as_deref(),
        Some(windsurf::NOT_READABLE_TEXT)
    );
    assert_eq!(
        rules.conv.meta["source"]["parts"]["cascade"]["status"],
        "not_readable"
    );

    let env = env();
    let s = store(&env, windsurf::KIND, windsurf::FAMILY, &scan.parsed);
    assert_eq!((s.new, s.duplicates), (3, 0));
    let recs = records_of(&env, "memories/global_rules.md");
    assert!(recs
        .iter()
        .all(|r| (r.0.as_str(), r.1.as_str(), r.2.as_deref()) == ("user", "human", Some("fact"))));
    let again = store(
        &env,
        windsurf::KIND,
        windsurf::FAMILY,
        &windsurf::parse(tmp.path()).unwrap(),
    );
    assert_eq!((again.new, again.duplicates), (0, 3));

    // The person edits one rule: only that section becomes a new version.
    let file = tmp.path().join("memories/global_rules.md");
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("whole test suite", "whole test suite twice");
    std::fs::write(&file, text).unwrap();
    let s = store(
        &env,
        windsurf::KIND,
        windsurf::FAMILY,
        &windsurf::parse(tmp.path()).unwrap(),
    );
    assert_eq!((s.new, s.versions, s.duplicates), (0, 1, 2));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op = 'amend'"
        ),
        1
    );
}

#[test]
fn windsurf_project_rules_belong_to_their_project() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("tidepool");
    let b = tmp.path().join("atlas");
    copy_dir(&fx("windsurf/project"), &a);
    copy_dir(&fx("windsurf/project"), &b);
    let pa = windsurf::parse(&a).unwrap();
    let pb = windsurf::parse(&b).unwrap();
    assert_eq!(pa.len(), 2);
    let abs = std::fs::canonicalize(&a).unwrap();
    let mut ids: Vec<_> = pa.iter().map(|p| p.conv.external_id.clone()).collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            format!("{}/.windsurf/rules/testing.md", abs.display()),
            format!("{}/.windsurfrules", abs.display()),
        ]
    );
    for p in &pa {
        assert_eq!(
            p.conv.project_path.as_deref(),
            Some(abs.to_string_lossy().as_ref())
        );
        assert!(p
            .messages
            .iter()
            .all(|m| role(m) == ("user", "human", Some("fact"))));
    }
    let rules = pa
        .iter()
        .find(|p| p.conv.external_id.ends_with(".windsurfrules"))
        .unwrap();
    assert_eq!(rules.conv.title.as_deref(), Some(".windsurfrules"));
    assert!(rules.messages[0]
        .text
        .starts_with("Tidepool is a tide table viewer written by Lena Hart."));
    // The same file in a single-file import is the same document.
    let single = windsurf::parse(&a.join(".windsurfrules")).unwrap();
    assert_eq!(single[0].conv.external_id, rules.conv.external_id);
    let single = windsurf::parse(&a.join(".windsurf/rules/testing.md")).unwrap();
    assert_eq!(
        single[0].conv.external_id,
        format!("{}/.windsurf/rules/testing.md", abs.display())
    );

    // Two projects with the same rules text stay two documents with their own projects.
    let env = env();
    assert_eq!(store(&env, windsurf::KIND, windsurf::FAMILY, &pa).new, 2);
    assert_eq!(store(&env, windsurf::KIND, windsurf::FAMILY, &pb).new, 2);
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 4);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM projects WHERE name IN ('tidepool', 'atlas')"
        ),
        2
    );
}

#[test]
fn windsurf_exported_conversation_changes_speaker_at_the_headings() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("Fix the tide table.md");
    std::fs::copy(fx("windsurf/export/Fix the tide table.md"), &file).unwrap();
    set_mtime(&file, MTIME);
    let scan = windsurf::scan(&file).unwrap();
    assert_eq!(scan.parsed.len(), 1);
    assert_eq!(scan.warnings.get("W_NO_TIMESTAMPS"), Some(&1));
    let p = &scan.parsed[0];
    assert!(p.conv.external_id.starts_with("export:"));
    assert_eq!(p.conv.title.as_deref(), Some("Fix the tide table"));
    let shape: Vec<_> = p
        .messages
        .iter()
        .map(|m| (role(m), m.claimed_at_ms))
        .collect();
    assert_eq!(
        shape,
        [
            (("user", "human", None), Some(MTIME)),
            (("assistant", "machine", None), Some(MTIME)),
            (("user", "human", None), Some(MTIME)),
            (("assistant", "machine", None), Some(MTIME)),
        ]
    );
    assert_eq!(
        p.messages[0].text,
        "The tide table shows yesterday's low water for today. Why?"
    );
    let answer = &p.messages[1].text;
    assert!(answer.starts_with("The lookup uses the local date"));
    assert!(answer.contains("// ## User  (a marker inside code is not a speaker change)"));
    assert!(answer.ends_with("### Summary\n\nKey the lookup by the UTC date."));
    assert_eq!(p.messages[2].text, "Great, that fixed it.");
    assert_eq!(p.messages[1].display_name.as_deref(), Some("Cascade"));

    // Bold prefixes work as well.
    let bold = tmp.path().join("bold.md");
    std::fs::write(
        &bold,
        "**User:** Is the harbour list sorted?\n\n**Cascade:** Yes, by name.\nSecond line.\n",
    )
    .unwrap();
    let b = &windsurf::parse(&bold).unwrap()[0];
    let shape: Vec<_> = b
        .messages
        .iter()
        .map(|m| (role(m), m.text.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            (("user", "human", None), "Is the harbour list sorted?"),
            (
                ("assistant", "machine", None),
                "Yes, by name.\nSecond line."
            ),
        ]
    );

    // The id comes from the content: the same export under another name is not imported twice.
    let env = env();
    let s = store(&env, windsurf::KIND, windsurf::FAMILY, &scan.parsed);
    assert_eq!((s.new, s.duplicates), (4, 0));
    let moved = tmp.path().join("copy of chat.md");
    std::fs::rename(&file, &moved).unwrap();
    let again = store(
        &env,
        windsurf::KIND,
        windsurf::FAMILY,
        &windsurf::parse(&moved).unwrap(),
    );
    assert_eq!((again.new, again.duplicates), (0, 4));
    let recs = records_of(&env, &p.conv.external_id);
    assert_eq!(recs[2].2.as_deref(), Some("praise"));
    assert!(recs.iter().all(|r| r.5 == 0));

    // A folder with exports finds them too.
    let scan = windsurf::scan(tmp.path()).unwrap();
    assert_eq!(scan.parsed.len(), 2);
    assert_eq!(
        scan.parts
            .iter()
            .find(|p| p.name == "exports")
            .unwrap()
            .files,
        2
    );
}
