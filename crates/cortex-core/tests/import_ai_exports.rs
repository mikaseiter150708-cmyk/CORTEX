//! spec/04 Testfälle 11–15 and 17, plus the archive limits of case 50, for the export archives of
//! the chat products: `claude_export` (§15.7), `chatgpt_export` (§15.8), `gemini_takeout` (§15.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "tests"
)]

use cortex_core::clock::{Clock, TestClock};
use cortex_core::db::Db;
use cortex_core::ingest::{
    self, chatgpt_export, claude_export, gemini_takeout, Capture, NormMessage, Parsed, Sniff, Stats,
};
use cortex_core::ledger::Ledger;
use cortex_core::{record, verify};
use serde_json::{json, Value};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

const T0: i64 = 1_796_115_600_000; // 2026-12-01 10:00 Zurich, after every date in the fixtures

fn fx(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ingest")
        .join(rel)
}

struct Env {
    _dir: tempfile::TempDir,
    db: Db,
    clock: TestClock,
}

fn env() -> Env {
    env_at(T0)
}

fn env_at(now: i64) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let clock = TestClock::new(now, 10);
    {
        let w = db.writer();
        let l = Ledger::with_tz("Europe/Zurich", &clock).unwrap();
        l.ensure_genesis(&w, "dev_TEST", None).unwrap();
    }
    Env {
        _dir: dir,
        db,
        clock,
    }
}

/// Store what a parser produced, one transaction per conversation (04 §S9 batch borders).
fn store(env: &Env, kind: &str, family: &str, label: &str, parsed: &[Parsed]) -> Stats {
    let mut total = Stats::default();
    for p in parsed {
        let mut w = env.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &env.clock).unwrap();
        let src = record::ensure_source(&tx, kind, label, Some(label), env.clock.now_ms()).unwrap();
        let s = ingest::store_batch(
            &tx,
            &ledger,
            &src,
            kind,
            family,
            &p.conv,
            &p.messages,
            Capture::Import,
        )
        .unwrap();
        total.add(&s);
        tx.commit().unwrap();
    }
    total
}

fn count(env: &Env, sql: &str) -> i64 {
    env.db
        .reader()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

fn ledger_ok(env: &Env) {
    let w = env.db.writer();
    let l = Ledger::load(&w, &env.clock).unwrap();
    assert_eq!(verify::verify(&w, &l, true).unwrap().result(), "ok");
}

/// (external id, speaker, author, kind, text, reaction, confidence, by, meta, current)
type Row = (
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<f64>,
    Option<String>,
    Value,
    bool,
);

fn rows(env: &Env, conv_ext: &str) -> Vec<Row> {
    let r = env.db.reader().unwrap();
    let mut st = r
        .prepare(
            "SELECT r.external_id, r.speaker, r.author, r.kind, r.text, r.reaction, r.reaction_conf, r.reaction_by, r.meta, r.is_current
               FROM records r JOIN conversations c ON c.id = r.conversation_id
              WHERE c.external_id = ?1 ORDER BY r.position",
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
            x.get(6)?,
            x.get(7)?,
            serde_json::from_str(&x.get::<_, String>(8)?).unwrap(),
            x.get::<_, i64>(9)? == 1,
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn conv<'a>(parsed: &'a [Parsed], ext: &str) -> &'a Parsed {
    parsed
        .iter()
        .find(|p| p.conv.external_id == ext)
        .unwrap_or_else(|| panic!("no conversation {ext}"))
}

fn msg<'a>(p: &'a Parsed, ext: &str, part: u16) -> &'a NormMessage {
    p.messages
        .iter()
        .find(|m| m.external_id == ext && m.part == part)
        .unwrap_or_else(|| panic!("no message {ext}#{part}"))
}

fn ms(iso: &str) -> i64 {
    iso.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in entries {
        z.start_file(*name, opt).unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
}

fn write_json(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, serde_json::to_vec(v).unwrap()).unwrap();
    p
}

// ---------------------------------------------------------------------------------------------
// sniff

#[test]
fn sniff_says_yes_to_its_own_fixture_and_no_to_the_others() {
    let own: &[(&str, &str)] = &[
        ("claude_export/data.zip", "claude"),
        ("chatgpt_export/v1.zip", "chatgpt"),
        ("chatgpt_export/v2.zip", "chatgpt"),
        ("chatgpt_export/cycle.json", "chatgpt"),
        ("gemini_takeout", "gemini"),
        ("gemini_takeout/Takeout", "gemini"),
        (
            "gemini_takeout/Takeout/My Activity/Gemini Apps/MyActivity.json",
            "gemini",
        ),
        ("gemini_takeout/html", "gemini"),
        (
            "gemini_takeout/html/Takeout/Mi actividad/Gemini Apps/MiActividad.html",
            "gemini",
        ),
    ];
    for (rel, family) in own {
        let s = Sniff::of(&fx(rel)).unwrap();
        let got = [
            ("claude", claude_export::sniff(&s)),
            ("chatgpt", chatgpt_export::sniff(&s)),
            ("gemini", gemini_takeout::sniff(&s)),
        ];
        for (name, conf) in got {
            if name == *family {
                assert!(conf.is_some_and(|c| c >= 0.85), "{rel}: {name} {conf:?}");
            } else {
                assert_eq!(conf, None, "{rel}: {name} must not claim it");
            }
        }
    }
    // fixtures of the other families: none of the three claims them
    for rel in [
        "claude_code/projects",
        "codex_cli/sessions",
        "gemini_cli/tmp",
        "antigravity",
        "obsidian/vault",
        "google_keep",
        "google_keep/Takeout",
        "day_one/export.zip",
        "slack/export.zip",
        "telegram/full",
        "whatsapp/ios_de.zip",
        "docx/tracked.docx",
        "kindle/My Clippings.txt",
        "readwise/export.csv",
        "evernote/notebook.enex",
        "web/article.html",
        "pdf/text.pdf",
    ] {
        let s = Sniff::of(&fx(rel)).unwrap();
        assert_eq!(claude_export::sniff(&s), None, "{rel}");
        assert_eq!(chatgpt_export::sniff(&s), None, "{rel}");
        assert_eq!(gemini_takeout::sniff(&s), None, "{rel}");
    }
}

#[test]
fn sniff_goes_by_content_not_by_file_name() {
    let dir = tempfile::tempdir().unwrap();
    // a ChatGPT-shaped file under a neutral name is recognised …
    let neutral = dir.path().join("export-2026.json");
    std::fs::copy(fx("chatgpt_export/cycle.json"), &neutral).unwrap();
    let s = Sniff::of(&neutral).unwrap();
    assert!(chatgpt_export::sniff(&s).is_some());
    assert_eq!(claude_export::sniff(&s), None);
    // … and a ZIP that only has the right file names, with other content, is not
    let fake = dir.path().join("fake.zip");
    write_zip(
        &fake,
        &[("conversations.json", br#"[{"hello":"world"}]"#.as_slice())],
    );
    let s = Sniff::of(&fake).unwrap();
    assert_eq!(chatgpt_export::sniff(&s), None);
    assert_eq!(claude_export::sniff(&s), None);
    assert_eq!(gemini_takeout::sniff(&s), None);
    // a conversation whose tool input has a key named like the other product's marker
    let tricky = write_json(
        dir.path(),
        "conversations.json",
        &json!([{"uuid": "c", "name": "x", "chat_messages": [
            {"uuid": "m", "sender": "assistant", "content": [
                {"type": "tool_use", "name": "t", "input": {"mapping": {"a": 1}}}]}]}]),
    );
    let s = Sniff::of(&tricky).unwrap();
    assert!(claude_export::sniff(&s).is_some());
    assert_eq!(chatgpt_export::sniff(&s), None);
}

// ---------------------------------------------------------------------------------------------
// claude_export (case 11)

#[test]
fn claude_parse_maps_branches_attachments_tools_projects_and_memory() {
    let parsed = claude_export::parse(&fx("claude_export/data.zip")).unwrap();
    let ids: Vec<&str> = parsed.iter().map(|p| p.conv.external_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "project:p-1:instructions",
            "memories:acct-1",
            "project_doc:d-1",
            "c-branch",
            "c-attach",
            "c-tool"
        ],
        "undated first, then oldest first"
    );

    // the conversation with a branch over parent_message_uuid
    let b = conv(&parsed, "c-branch");
    assert_eq!(b.conv.title.as_deref(), Some("Tidepool pricing page"));
    assert_eq!(
        b.conv.meta["started_at"],
        json!(ms("2026-03-10T18:02:41.512Z"))
    );
    assert_eq!(b.conv.meta["account"], "acct-1");
    assert_eq!(b.conv.meta["url"], "https://claude.ai/chat/c-branch");
    let order: Vec<&str> = b.messages.iter().map(|m| m.external_id.as_str()).collect();
    assert_eq!(order, ["m1", "m2a", "m2b", "m3"]);
    let m1 = msg(b, "m1", 0);
    assert_eq!((m1.speaker.as_str(), m1.author.as_str()), ("user", "human"));
    assert_eq!(m1.claimed_at_ms, Some(ms("2026-03-10T18:02:41.900Z")));
    assert_eq!(
        m1.meta.get("parent_external_id"),
        None,
        "the root parent is no message"
    );
    let old = msg(b, "m2a", 0);
    assert_eq!(
        (old.speaker.as_str(), old.author.as_str()),
        ("assistant", "machine")
    );
    assert_eq!(old.meta["branch"], "inactive");
    assert_eq!(old.meta["branch_reason"], "regenerated");
    assert_eq!(old.meta["sibling_of"], "m2b");
    assert_eq!(old.meta["parent_external_id"], "m1");
    assert_eq!(
        old.reaction_hint,
        Some(("rejected".into(), 0.9, "rules".into()))
    );
    for id in ["m1", "m2b", "m3"] {
        let m = msg(b, id, 0);
        assert_eq!(m.meta.get("branch"), None, "{id} is on the active path");
        assert_eq!(m.reaction_hint, None);
    }

    // the conversation with an attachment that carries extracted text
    let a = conv(&parsed, "c-attach");
    let a1 = msg(a, "a1", 0);
    assert_eq!(a1.text, "Summarise the attached quote.");
    assert_eq!(a1.meta["files"], json!(["kitchen.png"]));
    assert_eq!(a1.meta["attachments"][0]["name"], "quote.txt");
    let doc = msg(a, "a1", 1000);
    assert_eq!(
        (doc.speaker.as_str(), doc.author.as_str()),
        ("user", "quoted")
    );
    assert_eq!(doc.kind_hint.as_deref(), Some("file"));
    assert_eq!(doc.text, "Countertop oak 2.4 m, 1,850 CHF incl. fitting.");
    assert_eq!(doc.meta["file_name"], "quote.txt");
    assert_eq!(a.messages.len(), 3);

    // the conversation with a tool call
    let t = conv(&parsed, "c-tool");
    assert_eq!(msg(t, "t1", 0).text, "Will it rain in Zürich tomorrow?");
    let shape: Vec<(u16, &str, &str, Option<&str>)> = t
        .messages
        .iter()
        .filter(|m| m.external_id == "t2")
        .map(|m| {
            (
                m.part,
                m.speaker.as_str(),
                m.text.as_str(),
                m.kind_hint.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (0, "assistant", "Let me check.", None),
            (1, "machine", "web_search: Zürich weather tomorrow", None),
            (2, "machine", "Rain from 14:00.", Some("log")),
            (4, "assistant", "Yes, rain from about 14:00.", None),
        ],
        "thinking (block 3) is not imported"
    );
    assert_eq!(msg(t, "t2", 1).meta["tool"], "web_search");

    // projects.json
    let p = conv(&parsed, "project:p-1:instructions");
    assert_eq!(
        p.conv.project_path.as_deref(),
        Some("/claude.ai/projects/p-1/Tidepool")
    );
    assert_eq!(p.conv.meta["project_hint"]["name"], "Tidepool");
    let rule = &p.messages[0];
    assert_eq!(
        (
            rule.speaker.as_str(),
            rule.author.as_str(),
            rule.kind_hint.as_deref()
        ),
        ("user", "human", Some("plan"))
    );
    assert_eq!(rule.text, "Answer briefly. Prices in CHF.");
    let d = conv(&parsed, "project_doc:d-1");
    assert_eq!(d.conv.title.as_deref(), Some("brief.md"));
    assert_eq!(d.conv.meta["whose_words"], "mixed");
    assert!(d.messages[0].is_file);
    assert_eq!(
        d.messages[0].claimed_at_ms,
        Some(ms("2026-03-01T10:00:00Z"))
    );

    // memories.json: written by Claude
    let mem = conv(&parsed, "memories:acct-1");
    let m = &mem.messages[0];
    assert_eq!(
        (
            m.speaker.as_str(),
            m.author.as_str(),
            m.kind_hint.as_deref()
        ),
        ("assistant", "machine", Some("fact"))
    );
    assert_eq!(m.meta["claude_memory"], true);
    assert_eq!(
        m.claimed_at_ms, None,
        "the file gives no date, none is made up"
    );

    // users.json: nothing but the account id leaves it
    let all = format!("{parsed:?}");
    assert!(!all.contains('@') && !all.contains("Ostrow"), "{all}");
}

#[test]
fn claude_end_to_end_then_again_without_new_records() {
    let env = env();
    let parsed = claude_export::parse(&fx("claude_export/data.zip")).unwrap();
    let s = store(
        &env,
        claude_export::KIND,
        claude_export::FAMILY,
        "data.zip",
        &parsed,
    );
    // 4 + 3 + 5 chat records, 1 instruction, 1 document, 1 memory
    assert_eq!(
        (s.new, s.duplicates, s.versions, s.aliases, s.empty),
        (15, 0, 0, 0, 0)
    );
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 6);

    let branch = rows(&env, "c-branch");
    let old = branch.iter().find(|r| r.0 == "m2a#0").unwrap();
    assert_eq!(old.8["branch"], "inactive");
    assert_eq!(
        (old.5.as_deref(), old.6, old.7.as_deref()),
        (Some("rejected"), Some(0.9), Some("rules"))
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries l JOIN records r ON r.id = l.record_id
              WHERE r.external_id = 'm2a#0' AND l.reaction = 'rejected'"
        ),
        1,
        "a reaction known at sealing time with confidence 0.9 is sealed too"
    );
    assert_eq!(
        branch
            .iter()
            .filter(|r| r.8.get("branch").is_none())
            .count(),
        3
    );

    let attach = rows(&env, "c-attach");
    let doc = attach.iter().find(|r| r.2 == "quoted").unwrap();
    assert_eq!(
        (doc.1.as_str(), doc.3.as_deref()),
        ("user", Some("file")),
        "{doc:?}"
    );
    assert!(doc.4.starts_with("Countertop oak"));

    let tool = rows(&env, "c-tool");
    assert_eq!(
        tool.iter()
            .map(|r| (r.1.as_str(), r.2.as_str()))
            .collect::<Vec<_>>(),
        [
            ("user", "human"),
            ("assistant", "machine"),
            ("machine", "machine"),
            ("machine", "machine"),
            ("assistant", "machine")
        ]
    );
    assert!(tool.iter().all(|r| !r.4.contains("Summarise the forecast")));

    // the project from projects.json exists and its instruction is the person's plan
    let project: String = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT p.name FROM projects p JOIN conversations c ON c.project_id = p.id
              WHERE c.external_id = 'project:p-1:instructions'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(project, "Tidepool");
    let rule = &rows(&env, "project:p-1:instructions")[0];
    assert_eq!(
        (rule.1.as_str(), rule.2.as_str(), rule.3.as_deref()),
        ("user", "human", Some("plan"))
    );
    let memory = &rows(&env, "memories:acct-1")[0];
    assert_eq!(
        (memory.1.as_str(), memory.2.as_str(), memory.3.as_deref()),
        ("assistant", "machine", Some("fact"))
    );

    // the e-mail address and the name in users.json are nowhere in the record
    for sql in [
        "SELECT count(*) FROM records WHERE text LIKE '%@%' OR meta LIKE '%@%' OR text LIKE '%Ostrow%' OR meta LIKE '%Ostrow%'",
        "SELECT count(*) FROM conversations WHERE meta LIKE '%@%' OR title LIKE '%@%' OR meta LIKE '%Ostrow%'",
        "SELECT count(*) FROM sources WHERE coalesce(account_hint, '') <> '' OR label LIKE '%@%'",
        "SELECT count(*) FROM projects WHERE name LIKE '%@%' OR coalesce(description, '') LIKE '%@%'",
    ] {
        assert_eq!(count(&env, sql), 0, "{sql}");
    }
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE verified = 1 OR ledger_seq IS NULL"
        ),
        0,
        "an export is never proven from its original date, and every record is sealed"
    );
    ledger_ok(&env);

    // the same export again: nothing new
    let again = claude_export::parse(&fx("claude_export/data.zip")).unwrap();
    let s2 = store(
        &env,
        claude_export::KIND,
        claude_export::FAMILY,
        "data.zip",
        &again,
    );
    assert_eq!((s2.new, s2.versions, s2.duplicates), (0, 0, 15));
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 15);
}

#[test]
fn claude_old_linear_export_broken_units_and_file_only_messages() {
    let dir = tempfile::tempdir().unwrap();
    let file = write_json(
        dir.path(),
        "conversations.json",
        &json!([
            {"uuid": "lin", "name": "", "created_at": "2026-02-01T09:00:00+01:00",
             "chat_messages": [
                {"uuid": "l1", "sender": "human", "text": "First line of the old format",
                 "created_at": "2026-02-01T09:00:05+01:00"},
                {"uuid": "l2", "sender": "assistant", "text": "Second line",
                 "created_at": "2026-02-01T09:00:20+01:00"},
                {"uuid": "l3", "sender": "human", "text": "", "content": [],
                 "created_at": "2026-02-01T09:01:00+01:00", "files": [{"file_name": "plan.png"}]},
                "not a message"
             ]},
            {"name": "no uuid"},
            17
        ]),
    );
    let parsed = claude_export::parse(&file).unwrap();
    assert_eq!(parsed.len(), 1);
    let c = &parsed[0];
    assert_eq!(c.conv.title, None);
    assert_eq!(
        c.conv.derived_title.as_deref(),
        Some("First line of the old format")
    );
    assert_eq!(c.conv.meta["file_warnings"]["W_PARSE_UNIT"], 2);
    assert_eq!(c.conv.meta["warnings"]["W_PARSE_UNIT"], 1);
    assert_eq!(c.conv.meta["tz"], "+01:00");
    let l1 = msg(c, "l1", 900);
    assert_eq!(l1.claimed_at_ms, Some(ms("2026-02-01T08:00:05Z")));
    assert_eq!(l1.meta["tz"], "+01:00");
    assert!(
        c.messages.iter().all(|m| m.meta.get("branch").is_none()),
        "without parent ids every message is on the one line"
    );
    assert_eq!(msg(c, "l3", 900).text, "[attachment: plan.png]");
    assert_eq!(c.messages.len(), 3);
}

// ---------------------------------------------------------------------------------------------
// chatgpt_export (cases 12–15)

#[test]
fn chatgpt_parse_rebuilds_the_active_path_and_keeps_inactive_branches() {
    let parsed = chatgpt_export::parse(&fx("chatgpt_export/v1.zip")).unwrap();
    let ids: Vec<&str> = parsed.iter().map(|p| p.conv.external_id.as_str()).collect();
    assert_eq!(
        ids,
        ["conv-a", "conv-b", "conv-c1", "conv-c2", "conv-d"],
        "oldest first"
    );

    // (a) regenerated answer
    let a = conv(&parsed, "conv-a");
    assert_eq!(a.conv.title.as_deref(), Some("Atlas sync bug"));
    assert_eq!(a.conv.model.as_deref(), Some("gpt-test-4"));
    assert_eq!(a.conv.meta["url"], "https://chatgpt.com/c/conv-a");
    assert_eq!(a.conv.meta["started_at"], json!(1_772_485_200_510_i64));
    let all: Vec<&str> = a
        .messages
        .iter()
        .map(|m| m.meta["node"].as_str().unwrap())
        .collect();
    assert_eq!(
        all,
        ["n2", "n3a", "n3b", "n4", "n5", "n6"],
        "n1 (system, hidden) is not imported"
    );
    let active: Vec<&str> = a
        .messages
        .iter()
        .filter(|m| m.meta.get("branch").is_none())
        .map(|m| m.meta["node"].as_str().unwrap())
        .collect();
    assert_eq!(active, ["n2", "n3b", "n4", "n5", "n6"]);
    let n2 = msg(a, "conv-a#n2", 0);
    assert_eq!((n2.speaker.as_str(), n2.author.as_str()), ("user", "human"));
    assert_eq!(
        n2.claimed_at_ms,
        Some(1_772_485_200_600),
        "float seconds, exact to the ms"
    );
    let n3a = msg(a, "conv-a#n3a", 0);
    assert_eq!(n3a.meta["branch"], "inactive");
    assert_eq!(n3a.meta["branch_reason"], "regenerated");
    assert_eq!(n3a.meta["sibling_of"], "conv-a#n3b");
    assert_eq!(n3a.meta["parent_external_id"], "conv-a#n2");
    assert_eq!(
        n3a.reaction_hint,
        Some(("rejected".into(), 0.9, "rules".into()))
    );
    let n3b = msg(a, "conv-a#n3b", 0);
    assert_eq!(
        (n3b.speaker.as_str(), n3b.author.as_str()),
        ("assistant", "machine")
    );
    assert_eq!(n3b.meta["model"], "gpt-test-4");
    assert_eq!(n3b.display_name.as_deref(), Some("gpt-test-4"));
    assert_eq!(n3b.reaction_hint, None);
    // thumbs up from message_feedback.json
    assert_eq!(
        msg(a, "conv-a#n5", 0).reaction_hint,
        Some(("kept".into(), 1.0, "source".into()))
    );

    // (b) edited question: the answer to the old wording was rejected
    let b = conv(&parsed, "conv-b");
    let b1 = msg(b, "conv-b#b1", 0);
    assert_eq!(b1.meta["branch_reason"], "edited");
    assert_eq!(b1.meta["sibling_of"], "conv-b#b1e");
    assert_eq!(b1.reaction_hint, None, "a reaction is only for answers");
    let b2 = msg(b, "conv-b#b2", 0);
    assert_eq!(b2.meta["branch"], "inactive");
    assert_eq!(
        b2.reaction_hint,
        Some(("rejected".into(), 0.7, "rules".into()))
    );
    assert_eq!(
        b.conv.derived_title.as_deref(),
        Some("How long should a long run be for a half marathon?"),
        "the fallback title comes from the active path, not from the abandoned wording"
    );

    // (c) custom instructions: the same record id in both conversations
    let c1 = &conv(&parsed, "conv-c1").messages[0];
    let c2 = &conv(&parsed, "conv-c2").messages[0];
    assert_eq!(c1.external_id, c2.external_id);
    assert!(c1.external_id.starts_with("custom_instructions:"));
    assert_eq!(
        (
            c1.speaker.as_str(),
            c1.author.as_str(),
            c1.kind_hint.as_deref()
        ),
        ("user", "human", Some("plan"))
    );
    assert_eq!(c1.meta["custom_instructions"], true);

    // (d) picture: placeholder in the text, the file hashed inside the ZIP
    let e1 = msg(conv(&parsed, "conv-d"), "conv-d#e1", 0);
    assert_eq!(e1.text, "What does this say?\n[image]");
    let mut bytes = Vec::new();
    zip::ZipArchive::new(std::fs::File::open(fx("chatgpt_export/v1.zip")).unwrap())
        .unwrap()
        .by_name("file-abc.png")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let att = &e1.meta["attachments"][0];
    assert_eq!(
        att["sha256"],
        hex::encode(cortex_verify::hash::sha256(&bytes))
    );
    assert_eq!(att["bytes"], bytes.len());
    assert_eq!(att["name"], "file-abc.png");
    assert_eq!(att["mime"], "image/png");
    assert_eq!(att["pointer"], "file-service://file-abc");
    assert_eq!(parsed[0].conv.meta.get("file_warnings"), None);
}

#[test]
fn chatgpt_end_to_end_reactions_custom_instructions_and_dedupe() {
    let env = env();
    let parsed = chatgpt_export::parse(&fx("chatgpt_export/v1.zip")).unwrap();
    let s = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "v1.zip",
        &parsed,
    );
    // 6 + 4 + 3 + 2 + 2 records; the custom instructions of the second conversation are the same record
    assert_eq!((s.new, s.duplicates, s.versions, s.aliases), (17, 1, 0, 0));

    // case 12
    let a = rows(&env, "conv-a");
    let active: Vec<&str> = a
        .iter()
        .filter(|r| r.8.get("branch").is_none())
        .map(|r| r.0.as_str())
        .collect();
    assert_eq!(
        active,
        [
            "conv-a#n2#0",
            "conv-a#n3b#0",
            "conv-a#n4#0",
            "conv-a#n5#0",
            "conv-a#n6#0"
        ]
    );
    let n3a = a.iter().find(|r| r.0 == "conv-a#n3a#0").unwrap();
    assert_eq!(n3a.8["branch"], "inactive");
    assert_eq!(
        (n3a.5.as_deref(), n3a.6, n3a.7.as_deref()),
        (Some("rejected"), Some(0.9), Some("rules"))
    );
    let sealed = |ext: &str| -> Option<String> {
        env.db
            .reader()
            .unwrap()
            .query_row(
                "SELECT l.reaction FROM ledger_entries l JOIN records r ON r.id = l.record_id WHERE r.external_id = ?1",
                [ext],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(sealed("conv-a#n3a#0").as_deref(), Some("rejected"));
    let n5 = a.iter().find(|r| r.0 == "conv-a#n5#0").unwrap();
    assert_eq!(
        (n5.5.as_deref(), n5.6, n5.7.as_deref()),
        (Some("kept"), Some(1.0), Some("source"))
    );
    assert_eq!(sealed("conv-a#n5#0").as_deref(), Some("kept"));
    assert!(a.iter().all(|r| r.1 != "machine"), "no system record");

    // case 13 (b): rejected with 0.7, below the 0.8 a sealed reaction needs
    let b = rows(&env, "conv-b");
    let b2 = b.iter().find(|r| r.0 == "conv-b#b2#0").unwrap();
    assert_eq!(
        (b2.5.as_deref(), b2.6, b2.7.as_deref()),
        (Some("rejected"), Some(0.7), Some("rules"))
    );
    assert_eq!(sealed("conv-b#b2#0"), None);
    // (c) exactly one custom-instructions record
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE json_extract(meta, '$.custom_instructions') = 1"
        ),
        1
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE text LIKE 'The user is a writer%' AND author = 'human' AND kind = 'plan'"
        ),
        1
    );
    // (d) the picture
    let d = rows(&env, "conv-d");
    assert!(d[0].4.contains("[image]"));
    assert_eq!(
        d[0].8["attachments"][0]["sha256"].as_str().map(str::len),
        Some(64)
    );
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE verified = 1"),
        0
    );
    ledger_ok(&env);

    // the same export again: nothing new
    let again = chatgpt_export::parse(&fx("chatgpt_export/v1.zip")).unwrap();
    let s2 = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "v1.zip",
        &again,
    );
    assert_eq!(
        (s2.new, s2.versions, s2.aliases, s2.duplicates),
        (0, 0, 0, 18)
    );
}

#[test]
fn chatgpt_cycle_skips_the_damaged_conversation_only() {
    let parsed = chatgpt_export::parse(&fx("chatgpt_export/cycle.json")).unwrap();
    assert_eq!(
        parsed.len(),
        1,
        "the conversation with the cycle is skipped"
    );
    let ok = &parsed[0];
    assert_eq!(ok.conv.external_id, "conv-ok");
    assert_eq!(ok.conv.meta["file_warnings"]["E_FORMAT_CYCLE"], 1);
    assert_eq!(
        ok.messages
            .iter()
            .map(|m| (m.speaker.as_str(), m.text.as_str()))
            .collect::<Vec<_>>(),
        [("user", "still imported"), ("assistant", "yes")]
    );
    let env = env();
    let s = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "cycle.json",
        &parsed,
    );
    assert_eq!(s.new, 2);
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 1);
}

#[test]
fn chatgpt_newer_export_adds_versions_and_keeps_what_was_removed() {
    let env = env();
    let v1 = chatgpt_export::parse(&fx("chatgpt_export/v1.zip")).unwrap();
    let s1 = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "v1.zip",
        &v1,
    );
    assert_eq!(s1.new, 17);
    let entries_v1 = count(
        &env,
        "SELECT count(*) FROM ledger_entries WHERE op IN ('add','amend')",
    );
    env.clock.advance(86_400_000);
    let v2 = chatgpt_export::parse(&fx("chatgpt_export/v2.zip")).unwrap();
    assert_eq!(v2.len(), 6);
    let s2 = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "v2.zip",
        &v2,
    );
    // new: n7 and n8 in (a), both messages of the new conversation; changed: n5
    assert_eq!((s2.new, s2.versions, s2.aliases), (4, 1, 0));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM ledger_entries WHERE op IN ('add','amend')"
        ),
        entries_v1 + 5
    );

    // the changed message: a new record, the old one stays as its earlier version
    let r = env.db.reader().unwrap();
    let (new_text, version_no, old_text, old_current, op, refers, old_seq): (
        String,
        i64,
        String,
        i64,
        String,
        i64,
        i64,
    ) = r
        .query_row(
            "SELECT n.text, n.version_no, o.text, o.is_current, l.op, l.refers_to_seq, o.ledger_seq
               FROM records n JOIN records o ON o.id = n.version_of
               JOIN ledger_entries l ON l.record_id = n.id
              WHERE n.external_id = 'conv-a#n5#0' AND n.is_current = 1",
            [],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                    x.get(6)?,
                ))
            },
        )
        .unwrap();
    drop(r);
    assert_eq!(new_text, "Use 0..=last (inclusive range).");
    assert_eq!(old_text, "Use 0..=last instead of 0..last.");
    assert_eq!((version_no, old_current), (2, 0));
    assert_eq!(op, "amend");
    assert_eq!(refers, old_seq);
    // the thumbs-up of the export stays with the newest version
    let a = rows(&env, "conv-a");
    let n5 = a.iter().find(|r| r.0 == "conv-a#n5#0" && r.9).unwrap();
    assert_eq!(n5.5.as_deref(), Some("kept"));
    // the message that is gone from the newer export stays in the record
    let gone = a.iter().find(|r| r.0 == "conv-a#n6#0").unwrap();
    assert_eq!((gone.4.as_str(), gone.9), ("Thanks.", true));
    // new messages at the end, the new title, the new conversation
    assert!(a
        .iter()
        .any(|r| r.0 == "conv-a#n8#0" && r.4.starts_with("Add merge::empty_log")));
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM conversations WHERE external_id = 'conv-a' AND title = 'Atlas sync bug (fixed)'"
        ),
        1
    );
    assert_eq!(rows(&env, "conv-e").len(), 2);
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 6);
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 22);
    ledger_ok(&env);

    // both exports once more, in either order: nothing new, no further versions
    for (label, parsed) in [("v2.zip", &v2), ("v1.zip", &v1)] {
        let s = store(
            &env,
            chatgpt_export::KIND,
            chatgpt_export::FAMILY,
            label,
            parsed,
        );
        assert_eq!((s.new, s.versions), (0, 0), "{label}");
    }
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 22);
}

/// Case 16: two messages of conversation (a) were captured live (as the browser extension will
/// deliver them), then the export arrives: the live records stay, the export only adds aliases.
#[test]
fn chatgpt_export_after_live_capture_only_adds_aliases() {
    let n2_at = 1_772_485_200_600_i64;
    let n3b_at = 1_772_485_250_000_i64;
    let env = env_at(n2_at + 1_000);
    let conv = ingest::NormConversation {
        external_id: "conv-a".into(),
        ..Default::default()
    };
    let live = |ext: &str, speaker: &str, author: &str, at: i64, text: &str| {
        env.clock.set(at + 1_000);
        let m = NormMessage {
            external_id: ext.into(),
            speaker: speaker.into(),
            author: author.into(),
            claimed_at_ms: Some(at),
            text: text.into(),
            meta: json!({}),
            ..Default::default()
        };
        let mut w = env.db.writer();
        let tx = w
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let ledger = Ledger::load(&tx, &env.clock).unwrap();
        let src = record::ensure_source(
            &tx,
            "browser_ext_chatgpt",
            "Browser: ChatGPT",
            None,
            env.clock.now_ms(),
        )
        .unwrap();
        let s = ingest::store_batch(
            &tx,
            &ledger,
            &src,
            "browser_ext_chatgpt",
            chatgpt_export::FAMILY,
            &conv,
            &[m],
            Capture::Live,
        )
        .unwrap();
        tx.commit().unwrap();
        assert_eq!(s.new, 1);
    };
    live(
        "conv-a#n2",
        "user",
        "human",
        n2_at,
        "Why does sync drop the last row?",
    );
    live(
        "conv-a#n3b",
        "assistant",
        "machine",
        n3b_at,
        "Regenerated: the merge loop stops before the last index.",
    );
    assert_eq!(
        count(&env, "SELECT count(*) FROM records WHERE verified = 1"),
        2
    );

    env.clock.set(T0);
    let parsed = chatgpt_export::parse(&fx("chatgpt_export/v1.zip")).unwrap();
    let s = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "v1.zip",
        &parsed,
    );
    assert_eq!((s.new, s.aliases, s.duplicates, s.versions), (15, 2, 1, 0));
    assert_eq!(count(&env, "SELECT count(*) FROM record_aliases"), 2);
    assert_eq!(count(&env, "SELECT count(*) FROM records"), 17);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records r JOIN sources s ON s.id = r.source_id
              WHERE r.verified = 1 AND s.kind = 'browser_ext_chatgpt'
                AND r.external_id IN ('conv-a#n2#0', 'conv-a#n3b#0')"
        ),
        2,
        "the records sealed live stay as they are"
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records r JOIN sources s ON s.id = r.source_id
              WHERE s.kind = 'chatgpt_export' AND r.verified = 1"
        ),
        0,
        "what only the export knows is not proven from its original date"
    );
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 5);
    ledger_ok(&env);
}

#[test]
fn chatgpt_content_types_tools_and_tolerant_reading() {
    let dir = tempfile::tempdir().unwrap();
    let node = |id: &str, parent: Option<&str>, message: Value| {
        (
            id.to_string(),
            json!({"id": id, "parent": parent, "children": [], "message": message}),
        )
    };
    let mapping: serde_json::Map<String, Value> = [
        node("root", None, Value::Null),
        // real exports hide the custom instructions and wrap them; the raw fields are the person's words
        node("ci", Some("root"), json!({"author": {"role": "user"}, "create_time": 1_772_000_000.0,
            "content": {"content_type": "user_editable_context",
                        "user_profile": "The user provided the following information about themselves: wrapped",
                        "user_instructions": "wrapped too"},
            "metadata": {"is_visually_hidden_from_conversation": true,
                         "user_context_message_data": {"about_user_message": "I write field guides.",
                                                       "about_model_message": "Keep it short."}}})),
        node("u1", Some("ci"), json!({"author": {"role": "user"}, "create_time": 1_772_000_010.0,
            "content": {"content_type": "text", "parts": ["Plot the tide table"]},
            "metadata": {"attachments": [{"id": "file-tides", "name": "tides.csv", "mime_type": "text/csv"}]}})),
        node("think", Some("u1"), json!({"author": {"role": "assistant"}, "create_time": 1_772_000_011.0,
            "content": {"content_type": "thoughts", "thoughts": [{"content": "secret reasoning"}]}})),
        node("call", Some("think"), json!({"author": {"role": "assistant"}, "create_time": 1_772_000_012.0,
            "recipient": "python",
            "content": {"content_type": "code", "language": "python", "text": "print(tides)"},
            "metadata": {"model_slug": "gpt-test-4"}})),
        node("out", Some("call"), json!({"author": {"role": "tool", "name": "python"},
            "content": {"content_type": "execution_output", "text": "Traceback (most recent call last): NameError"}})),
        node("err", Some("out"), json!({"author": {"role": "tool", "name": "python"}, "create_time": 1_772_000_014.0,
            "content": {"content_type": "system_error", "name": "Timeout", "text": "kernel died"}})),
        node("pic", Some("err"), json!({"author": {"role": "tool", "name": "dalle.text2im"}, "create_time": 1_772_000_015.0,
            "content": {"content_type": "multimodal_text", "parts": [
                {"content_type": "image_asset_pointer", "asset_pointer": "file-service://file-gone"}]}})),
        node("new", Some("pic"), json!({"author": {"role": "user"}, "create_time": 1_772_000_016.0,
            "content": {"content_type": "future_widget", "parts": ["injected by some new feature"]}})),
        node("a1", Some("new"), json!({"author": {"role": "assistant"}, "create_time": 1_772_000_020.0,
            "content": {"content_type": "text", "parts": ["Here is the plot."]},
            "metadata": {"model_slug": "gpt-test-4"}})),
        node("empty", Some("a1"), json!({"author": {"role": "assistant"}, "create_time": 1_772_000_021.0,
            "content": {"content_type": "text", "parts": [""]}})),
    ]
    .into_iter()
    .collect();
    write_json(
        dir.path(),
        "conversations.json",
        &json!([
            {"title": "Tides", "id": "conv-t", "create_time": 1_772_000_000.0, "is_archived": true,
             "current_node": "does-not-exist", "mapping": mapping},
            {"title": "no mapping", "id": "conv-broken"},
            "garbage"
        ]),
    );
    write_json(
        dir.path(),
        "shared_conversations.json",
        &json!([{"id": "s1", "conversation_id": "conv-t", "title": "Tides"}]),
    );
    std::fs::write(dir.path().join("file-tides-tides.csv"), "time,height\n").unwrap();
    // an unpacked export folder
    let parsed = chatgpt_export::parse(dir.path()).unwrap();
    assert_eq!(parsed.len(), 1);
    let c = &parsed[0];
    assert_eq!(c.conv.meta["file_warnings"]["W_PARSE_UNIT"], 2);
    assert_eq!(c.conv.meta["shared"], true);
    assert_eq!(c.conv.meta["archived"], true);
    assert_eq!(c.conv.meta["warnings"]["W_CONTENT_TYPE"], 1);
    assert_eq!(c.conv.model.as_deref(), Some("gpt-test-4"));
    let got: Vec<(&str, &str, &str, Option<&str>)> = c
        .messages
        .iter()
        .map(|m| {
            (
                m.meta["node"].as_str().unwrap(),
                m.speaker.as_str(),
                m.author.as_str(),
                m.kind_hint.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("ci", "user", "human", Some("plan")),
            ("u1", "user", "human", None),
            ("call", "machine", "machine", Some("code")),
            ("out", "machine", "machine", None),
            ("err", "machine", "machine", Some("error")),
            ("pic", "machine", "machine", None),
            ("new", "machine", "machine", None),
            ("a1", "assistant", "machine", None),
        ],
        "thinking and empty messages are left out; an unknown content type is never the person's words"
    );
    assert!(
        c.messages.iter().all(|m| m.meta.get("branch").is_none()),
        "without a usable current_node the latest leaf ends the active path"
    );
    let by = |n: &str| c.messages.iter().find(|m| m.meta["node"] == n).unwrap();
    assert_eq!(by("ci").text, "I write field guides.\n\nKeep it short.");
    let up = &by("u1").meta["attachments"][0];
    assert_eq!(
        (&up["name"], &up["mime"]),
        (&json!("tides.csv"), &json!("text/csv"))
    );
    assert_eq!(up["sha256"].as_str().map(str::len), Some(64));
    assert_eq!(by("call").display_name.as_deref(), Some("python"));
    assert_eq!(by("call").meta["language"], "python");
    assert_eq!(
        by("out").claimed_at_ms,
        None,
        "no time in the source, none is made up"
    );
    assert_eq!(by("err").text, "Timeout:\nkernel died");
    assert_eq!(by("pic").text, "[image generated]");
    assert_eq!(by("pic").meta["attachments"][0]["missing"], true);
    assert_eq!(by("new").meta["content_type"], "future_widget");
    assert_eq!(c.conv.derived_title.as_deref(), Some("Plot the tide table"));

    // stored: the tool output with a traceback is an error, the code call is code
    let env = env();
    let s = store(
        &env,
        chatgpt_export::KIND,
        chatgpt_export::FAMILY,
        "folder",
        &parsed,
    );
    assert_eq!((s.new, s.empty), (8, 0));
    let stored = rows(&env, "conv-t");
    let kind = |ext: &str| {
        stored
            .iter()
            .find(|r| r.0 == ext)
            .and_then(|r| r.3.clone())
            .unwrap()
    };
    assert_eq!(kind("conv-t#call#0"), "code");
    assert_eq!(kind("conv-t#out#0"), "error");
    assert_eq!(kind("conv-t#err#0"), "error");
    assert_eq!(kind("conv-t#a1#0"), "answer");
}

#[test]
fn nothing_readable_is_an_error_not_an_empty_import() {
    let dir = tempfile::tempdir().unwrap();
    let empty = write_json(dir.path(), "conversations.json", &json!([]));
    for err in [
        chatgpt_export::parse(&empty).unwrap_err().to_string(),
        claude_export::parse(&empty).unwrap_err().to_string(),
    ] {
        assert!(err.contains("E_FORMAT_EMPTY"), "{err}");
    }
    let not_a_list = dir.path().join("x.json");
    std::fs::write(&not_a_list, "{\"mapping\": {}}").unwrap();
    let err = chatgpt_export::parse(&not_a_list).unwrap_err().to_string();
    assert!(err.contains("E_FORMAT_UNKNOWN"), "{err}");
    let nothing = dir.path().join("empty-folder");
    std::fs::create_dir(&nothing).unwrap();
    for err in [
        chatgpt_export::parse(&nothing).unwrap_err().to_string(),
        claude_export::parse(&nothing).unwrap_err().to_string(),
        gemini_takeout::parse(&nothing).unwrap_err().to_string(),
    ] {
        assert!(err.contains("E_FORMAT_UNKNOWN"), "{err}");
    }
    // a file cut off in the middle keeps the conversations before the cut
    let cut = dir.path().join("cut.json");
    let whole = std::fs::read_to_string(fx("chatgpt_export/cycle.json")).unwrap();
    let at = whole.rfind("\"o2\"").unwrap();
    std::fs::write(
        &cut,
        format!(
            "[{},{}",
            r#"{"id":"conv-first","mapping":{"a":{"id":"a","parent":null,"message":{"author":{"role":"user"},"create_time":1772000000,"content":{"content_type":"text","parts":["kept"]}}}}}"#,
            &whole[1..at]
        ),
    )
    .unwrap();
    let parsed = chatgpt_export::parse(&cut).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].conv.external_id, "conv-first");
    let w = &parsed[0].conv.meta["file_warnings"];
    assert_eq!(
        (&w["E_FORMAT_CYCLE"], &w["W_PARSE_UNIT"]),
        (&json!(1), &json!(1))
    );
}

// ---------------------------------------------------------------------------------------------
// archive limits (case 50, for the exports)

#[test]
fn zip_slip_entries_are_skipped_and_a_zip_bomb_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let inner = dir.path().join("in");
    std::fs::create_dir(&inner).unwrap();
    let good = std::fs::read(fx("chatgpt_export/cycle.json")).unwrap();
    let evil = br#"[{"id":"conv-evil","mapping":{"a":{"id":"a","parent":null,"message":{"author":{"role":"user"},"content":{"content_type":"text","parts":["must not be read"]}}}}}]"#;
    let slip = inner.join("slip.zip");
    write_zip(
        &slip,
        &[
            ("../../evil/conversations.json", evil.as_slice()),
            ("/abs/conversations-9.json", evil.as_slice()),
            ("C:\\x\\conversations-8.json", evil.as_slice()),
            ("conversations.json", good.as_slice()),
        ],
    );
    let parsed = chatgpt_export::parse(&slip).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].conv.external_id, "conv-ok");
    assert_eq!(
        parsed[0].conv.meta["file_warnings"]["W_ARCHIVE_UNSAFE_PATH"],
        3
    );
    // nothing was unpacked anywhere
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["in"]);
    assert_eq!(std::fs::read_dir(&inner).unwrap().count(), 1);

    // 32 MiB of blanks pack to a few KiB: more than 200:1
    let bomb = inner.join("bomb.zip");
    write_zip(
        &bomb,
        &[(
            "conversations.json",
            vec![b' '; 32 * 1024 * 1024].as_slice(),
        )],
    );
    assert!(std::fs::metadata(&bomb).unwrap().len() < 1024 * 1024);
    for err in [
        chatgpt_export::parse(&bomb).unwrap_err().to_string(),
        claude_export::parse(&bomb).unwrap_err().to_string(),
        gemini_takeout::parse(&bomb).unwrap_err().to_string(),
    ] {
        assert!(err.contains("E_ARCHIVE_LIMIT"), "{err}");
    }
    let s = Sniff::of(&bomb).unwrap();
    assert_eq!(chatgpt_export::sniff(&s), None);
}

// ---------------------------------------------------------------------------------------------
// gemini_takeout (case 17)

#[test]
fn gemini_parse_groups_by_time_and_strips_both_prefixes() {
    let parsed = gemini_takeout::parse(&fx("gemini_takeout/Takeout")).unwrap();
    assert_eq!(parsed.len(), 3, "three groups by the 30-minute rule");
    let ids: Vec<&str> = parsed.iter().map(|p| p.conv.external_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gemini_takeout:2026-03-15T07:41:12.345Z",
            "gemini_takeout:2026-03-15T09:10:00Z",
            "gemini_takeout:2026-03-16T20:00:00Z"
        ]
    );
    assert_eq!(
        parsed
            .iter()
            .map(|p| p.conv.title.as_deref().unwrap())
            .collect::<Vec<_>>(),
        [
            "Plan a 3-day trip to Lyon",
            "Wie lange kocht Risotto?",
            "Write a haiku about tides"
        ]
    );
    assert_eq!(
        parsed.iter().map(|p| p.messages.len()).collect::<Vec<_>>(),
        [6, 5, 6]
    );
    let prompts: Vec<&str> = parsed
        .iter()
        .flat_map(|p| &p.messages)
        .filter(|m| m.speaker == "user")
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        prompts,
        [
            "Plan a 3-day trip to Lyon",
            "Add a museum on day 2",
            "Make it cheaper",
            "Wie lange kocht Risotto?",
            "Und mit Steinpilzen?",
            "Translate the recipe to English",
            "Write a haiku about tides",
            "Noch eins, kürzer",
            "One about rain"
        ],
        "the prefixes of both languages are gone"
    );
    let first = &parsed[0].messages;
    assert_eq!(
        (
            first[0].speaker.as_str(),
            first[0].author.as_str(),
            first[0].part
        ),
        ("user", "human", 0)
    );
    assert_eq!(
        (
            first[1].speaker.as_str(),
            first[1].author.as_str(),
            first[1].part
        ),
        ("assistant", "machine", 1)
    );
    assert_eq!(first[0].external_id, first[1].external_id);
    assert!(first[0]
        .external_id
        .starts_with("2026-03-15T07:41:12.345Z#"));
    assert_eq!(first[0].claimed_at_ms, Some(ms("2026-03-15T07:41:12.345Z")));
    assert_eq!(first[1].claimed_at_ms, first[0].claimed_at_ms);
    assert_eq!(
        first[1].text, "Answer 1: [source](https://example.invalid/0) and **details**.",
        "the HTML answer as Markdown, link kept"
    );
    // the entry without safeHtmlItem: only the person's record
    let lonely: Vec<&NormMessage> = parsed[1]
        .messages
        .iter()
        .filter(|m| m.claimed_at_ms == Some(ms("2026-03-15T09:31:00Z")))
        .collect();
    assert_eq!(lonely.len(), 1);
    assert_eq!(lonely[0].speaker, "user");
    assert_eq!(
        parsed[0].conv.meta["started_at"],
        json!(ms("2026-03-15T07:41:12.345Z"))
    );
    assert_eq!(
        parsed[0].conv.meta["ended_at"],
        json!(ms("2026-03-15T07:52:30Z"))
    );

    // the same result from the whole fixture folder (JSON wins over the HTML copy) and the bare file
    for rel in [
        "gemini_takeout",
        "gemini_takeout/Takeout/My Activity/Gemini Apps/MyActivity.json",
    ] {
        let again = gemini_takeout::parse(&fx(rel)).unwrap();
        assert_eq!(
            again.iter().map(|p| p.messages.len()).collect::<Vec<_>>(),
            [6, 5, 6],
            "{rel}"
        );
    }
}

#[test]
fn gemini_end_to_end_from_a_zip_then_again_without_new_records() {
    // the Takeout as Google delivers it: a ZIP
    let dir = tempfile::tempdir().unwrap();
    let zip_path = dir.path().join("takeout-20260320T101500Z-001.zip");
    let body = std::fs::read(fx(
        "gemini_takeout/Takeout/My Activity/Gemini Apps/MyActivity.json",
    ))
    .unwrap();
    write_zip(
        &zip_path,
        &[
            ("Takeout/archive_browser.html", b"<html></html>".as_slice()),
            (
                "Takeout/My Activity/Gemini Apps/MyActivity.json",
                body.as_slice(),
            ),
        ],
    );
    let s = Sniff::of(&zip_path).unwrap();
    assert!(gemini_takeout::sniff(&s).is_some_and(|c| c >= 0.9));
    let parsed = gemini_takeout::parse(&zip_path).unwrap();
    let env = env();
    let st = store(
        &env,
        gemini_takeout::KIND,
        gemini_takeout::FAMILY,
        "takeout.zip",
        &parsed,
    );
    assert_eq!((st.new, st.duplicates, st.aliases, st.empty), (17, 0, 0, 0));
    assert_eq!(count(&env, "SELECT count(*) FROM conversations"), 3);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE speaker = 'user' AND author = 'human'"
        ),
        9
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE speaker = 'assistant' AND author = 'machine' AND text LIKE '%](https://example.invalid/%'"
        ),
        8
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM records WHERE text LIKE 'Prompted %' OR text LIKE 'Eingegebener Prompt%' OR text LIKE '%<p>%'"
        ),
        0
    );
    let claimed: i64 = env
        .db
        .reader()
        .unwrap()
        .query_row(
            "SELECT claimed_at FROM records WHERE text = 'Und mit Steinpilzen?'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(claimed, ms("2026-03-15T09:20:00Z"));
    ledger_ok(&env);
    // the unpacked folder of the same Takeout brings nothing new
    let again = gemini_takeout::parse(&fx("gemini_takeout/Takeout")).unwrap();
    let st2 = store(
        &env,
        gemini_takeout::KIND,
        gemini_takeout::FAMILY,
        "Takeout",
        &again,
    );
    assert_eq!((st2.new, st2.versions, st2.duplicates), (0, 0, 17));
}

#[test]
fn gemini_html_variant_reads_english_and_german_dates() {
    let parsed = gemini_takeout::parse(&fx("gemini_takeout/html")).unwrap();
    assert_eq!(parsed.len(), 1);
    let c = &parsed[0];
    assert_eq!(c.conv.external_id, "gemini_takeout:2026-03-17T07:41:12Z");
    assert_eq!(
        c.conv.title.as_deref(),
        Some("Name three tide pool animals")
    );
    let w = &c.conv.meta["file_warnings"];
    assert_eq!(w["W_FORMAT_VARIANT"], 1);
    assert_eq!(w["W_DATE_UNPARSED"], 1);
    assert_eq!(w["unknown_types"], 1, "the cell of another Google product");
    let got: Vec<(&str, &str, Option<i64>)> = c
        .messages
        .iter()
        .map(|m| (m.speaker.as_str(), m.text.as_str(), m.claimed_at_ms))
        .collect();
    let en = Some(ms("2026-03-17T07:41:12Z"));
    let de = Some(ms("2026-03-17T07:50:00Z"));
    assert_eq!(
        got,
        [
            ("user", "Name three tide pool animals", en),
            ("assistant", "Sea stars, **anemones** & hermit crabs.", en),
            ("user", "Und in der Nordsee?", de),
            (
                "assistant",
                "Vor allem [Strandkrabben](https://example.invalid/nordsee).",
                de
            ),
            ("user", "Which one is safe to touch?", None),
            ("assistant", "Hermit crabs, gently.", None),
        ]
    );
    assert_eq!(c.messages[0].meta["tz"], "CET");
    assert_eq!(c.messages[2].meta["tz"], "MEZ");
    assert_eq!(
        c.messages[4].meta["claimed_at_raw"],
        "sometime in spring 2026, 9:05:00"
    );
    assert!(c.messages[4].external_id.starts_with("nodate#"));
}

#[test]
fn gemini_learns_an_unknown_prefix_and_skips_entries_without_a_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let entry = |title: &str, minute: u32, html: Option<&str>| {
        let mut v = json!({"header": "Gemini Apps", "title": title,
            "time": format!("2026-04-01T10:{minute:02}:00.000Z"), "products": ["Gemini Apps"]});
        if let Some(h) = html {
            v["safeHtmlItem"] = json!([{"html": h}]);
        }
        v
    };
    let file = write_json(
        dir.path(),
        "MyActivity.json",
        &json!([
            entry("Demande : Quelle heure est-il à Lyon", 0, Some("<p>Il est midi.</p>")),
            entry("Demande : Et à Zurich", 1, Some("<ul><li>Midi</li><li>aussi</li></ul>")),
            entry("Demande : Une recette de risotto", 2, None),
            entry("Demande : Plus courte", 3, None),
            entry("Demande : Merci", 4, None),
            entry("Demande : Encore une", 5, None),
            entry("Used Gemini Apps", 6, None),
            entry("Gave feedback: Good response", 7, Some("<p>Thanks for the feedback</p>")),
            {"header": "Search", "title": "Searched for tide tables", "time": "2026-04-01T10:08:00Z", "products": ["Search"]},
            {"header": "Gemini Apps", "time": "2026-04-01T10:09:00Z"},
            {"header": "Gemini Apps", "title": "Demande : Sans date"}
        ]),
    );
    let parsed = gemini_takeout::parse(&file).unwrap();
    assert_eq!(parsed.len(), 1);
    let c = &parsed[0];
    let users: Vec<&str> = c
        .messages
        .iter()
        .filter(|m| m.speaker == "user")
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(
        users,
        [
            "Quelle heure est-il à Lyon",
            "Et à Zurich",
            "Une recette de risotto",
            "Plus courte",
            "Merci",
            "Encore une",
            "Sans date"
        ]
    );
    let list = c
        .messages
        .iter()
        .find(|m| m.text.starts_with("- Midi"))
        .unwrap();
    assert_eq!(list.text, "- Midi\n- aussi");
    // feedback with content is a log line of the machine, never the person's words
    let log = c.messages.iter().find(|m| m.speaker == "machine").unwrap();
    assert_eq!(
        (log.author.as_str(), log.kind_hint.as_deref()),
        ("machine", Some("log"))
    );
    assert!(log.text.starts_with("Gave feedback: Good response"));
    let w = &c.conv.meta["file_warnings"];
    assert_eq!(
        w["unknown_types"], 2,
        "'Used Gemini Apps' and the Search entry"
    );
    assert_eq!(w["W_PARSE_UNIT"], 1, "the entry without a title");
    assert_eq!(w["W_DATE_UNPARSED"], 1);
    let undated = c.messages.iter().find(|m| m.text == "Sans date").unwrap();
    assert_eq!(undated.claimed_at_ms, None);
}

#[test]
fn html_answers_become_markdown_without_changing_the_words() {
    let md = gemini_takeout::html_to_markdown(
        "<h2>Day 1</h2><p>Walk the <em>old town</em>&nbsp;&amp; eat.<br>Then rest.</p>\
         <ol><li>Museum</li><li>Park<ul><li>north gate</li></ul></li></ol>\
         <pre><code>let x = 1;\n\n\n  let y = 2;</code></pre>\
         <table><tr><th>Stop</th><th>CHF</th></tr><tr><td>Museum</td><td>12</td></tr></table>\
         <script>alert(1)</script><!-- note --><p>Caf&#233; &lt;3 <a href=\"javascript:x\">no link</a></p>",
    );
    assert_eq!(
        md,
        "## Day 1\n\nWalk the *old town* & eat.\nThen rest.\n\n1. Museum\n2. Park\n  - north gate\n\n\
         ```\nlet x = 1;\n\n\n  let y = 2;\n```\n\n| Stop | CHF |\n|---|---|\n| Museum | 12 |\n\nCafé <3 no link"
    );
    assert_eq!(
        gemini_takeout::html_to_markdown("plain < text"),
        "plain < text"
    );
}
